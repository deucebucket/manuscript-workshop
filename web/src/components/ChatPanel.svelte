<script lang="ts">
  import { feat } from '../lib/featurestore.svelte';
  import { chatLabel } from '../lib/features';
  import Icon from './ui/Icon.svelte';
  import { readLastManuscript } from '../lib/route';
  import { onMount, tick } from 'svelte';
  import { api, ApiError, type ChatConversation, type ChatJob, type ChatMessage } from '../lib/api';
  import { CHAT_CHANNEL, newConversationId, openChatStream, queuePosition, type ChatSync } from '../lib/chat';
  import { renderMarkdown } from '../lib/markdown';
  import { autogrow } from '../lib/autogrow';
  import { assistantState } from '../lib/assistantcrop.svelte';
  import { extras, type SearchHit } from '../lib/extras';
  import { normalizeSymbolSvg, svgUrl, thumbSvg, type SymbolItem } from '../lib/lab';

  let { pageId = null, popout = false, onClose, onPopOut, composition = null, equation = null }: {
    pageId?: string | null; popout?: boolean; onClose?: () => void; onPopOut?: () => void;
    /** `manuscript/key` of a symbol composition that can be attached. */
    composition?: string | null;
    /** `manuscript/key` of a symbol equation that can be attached. */
    equation?: string | null;
  } = $props();
  let mode = $state<string>('chat');
  // Tabs an extra adds (see `chatModes` in extras.ts).
  const modes = $derived(extras.chatModes.filter((x) => x.when()));
  const extraMode = $derived(modes.find((x) => x.id === mode) ?? null);
  let attachEq = $state(true);
  let attachComp = $state(true);
  let attachCrop = $state(true);

  // ---- In-browser search: symbols, this page's transcription, and what an extra adds
  let searchQuery = $state('');
  let searchBusy = $state(false);
  let searchResults = $state<{
    symbols: SymbolItem[];
    groups: SearchHit[];
    lines: { page: string; n: string; text: string }[];
  }>({ symbols: [], groups: [], lines: [] });

  async function runInBrowserSearch() {
    const q = searchQuery.trim().toLowerCase();
    if (!q) return;
    searchBusy = true;
    const ms = (page ?? '').split('/')[0] || readLastManuscript() || '';
    try {
      let sets = assistantState.symbolCache.get(ms);
      if (!sets) {
        sets = await api.symbols(ms).catch(() => []);
        if (sets.length) assistantState.symbolCache.set(ms, sets);
      }
      const symbols = sets
        .flatMap((s) => s.items)
        .filter((it) => `${it.id} ${it.name} ${it.key} ${(it.tags ?? []).join(' ')}`.toLowerCase().includes(q))
        .slice(0, 24);
      const groups = extras.search ? await extras.search.run(ms, q).catch(() => []) : [];
      const lines: { page: string; n: string; text: string }[] = [];
      if (page) {
        const [m0, p0] = page.split('/');
        const tl = await api.pageText(m0, p0).catch(() => []);
        for (const layer of tl.slice(0, 1)) {
          for (const ln of layer.lines ?? []) {
            if (ln.text.toLowerCase().includes(q)) {
              lines.push({ page: p0, n: ln.n, text: ln.text });
            }
          }
        }
      }
      searchResults = { symbols, groups, lines: lines.slice(0, 15) };
    } finally {
      searchBusy = false;
    }
  }

  const STORE_KEY = 'ws-chat-conversation';
  const load = (k: string) => { try { return localStorage.getItem(k); } catch { return null; } };
  const save = (k: string, v: string) => { try { localStorage.setItem(k, v); } catch { /* private mode */ } };

  let conversations = $state<ChatConversation[]>([]);
  let conv = $state<string>(load(STORE_KEY) ?? newConversationId());
  let messages = $state<ChatMessage[]>([]);
  let queue = $state<ChatJob[]>([]);
  let myJob = $state<number | null>(null);
  let streaming = $state('');
  let text = $state('');
  let attachPage = $state(true);
  let sources = $state<string[]>([]);
  let source = $state('');
  let error = $state<string | null>(null);
  let notice = $state<string | null>(null);
  let connected = $state(true);
  let showList = $state(false);
  let remotePage = $state<string | null>(null);
  let scroller: HTMLElement | undefined = $state();
  let channel: BroadcastChannel | null = null;

  // In the pop-out, the page comes from the main window.
  const page = $derived(popout ? remotePage : pageId);
  const pos = $derived(queuePosition(queue, myJob));
  const busy = $derived(myJob !== null);
  const convJobs = $derived(queue.filter((j) => j.conversation === conv));

  async function refresh() {
    const id = conv;
    try {
      const m = await api.chatMessages(id);
      if (id === conv) messages = m;
    } catch (e) { error = errText(e); }
    scrollDown();
  }
  async function refreshList() { conversations = await api.chatList().catch(() => conversations); }
  const errText = (e: unknown) => (e instanceof ApiError ? e.message : String(e));
  const scrollDown = () => tick().then(() => scroller?.scrollTo({ top: scroller.scrollHeight }));

  function switchTo(id: string, broadcast = true) {
    if (id === conv && messages.length) return;
    conv = id; messages = []; streaming = ''; myJob = null; showList = false; error = null;
    save(STORE_KEY, id);
    if (broadcast) channel?.postMessage({ type: 'conversation', id } satisfies ChatSync);
    refresh();
  }

  const CHECK_COUNTS = 'Check my counts on this page. Compare each count, its per-item values or sequence, and its note with the rest of the page data given (transcription, notes, findings). List possible inconsistencies, for example sub-items that do not add up, a count that disagrees with a note, or a sequence whose length does not match a related count. Phrase each point as a suggestion to re-check, not as a fact. If nothing looks inconsistent, say so.';
  function checkCounts() { attachPage = true; text = CHECK_COUNTS; send(); }

  async function send() {
    const t = text.trim();
    if (!t || busy) return;
    error = null; notice = null;
    let payloadText = t;
    const ac = assistantState.aiCrop;
    if (ac && attachCrop) {
      const boxPct = `${Math.round(ac.box.x * 100)}%,${Math.round(ac.box.y * 100)}% (${Math.round(ac.box.w * 100)}%x${Math.round(ac.box.h * 100)}%)`;
      const orient = [
        `rotation=${ac.rotation}°`,
        ac.mirror ? 'mirrored-H' : null,
        ac.flipV ? 'flipped-V' : null,
        ac.invert ? 'inverted' : null,
        `filter=${ac.filter}`,
        `contrast=${ac.contrast.toFixed(1)}x`,
      ].filter(Boolean).join(', ');
      const glyphStr = ac.glyphs.length ? `Located glyphs in crop: ${ac.glyphs.join(', ')}` : 'Located glyphs in crop: none indexed';
      const lineStr = ac.lines.length ? `Overlapping transcription lines:\n${ac.lines.join('\n')}` : '';
      payloadText = `[User Attached Oriented Page Crop: page=${ac.m}/${ac.page}, box=${boxPct}, view=(${orient})]\n${glyphStr}\n${lineStr}\n\n${t}`.trim();
    }
    try {
      const r = await api.chatSend(conv, { text: payloadText, page_id: page, attach_page: attachPage && !!page, source: source || null,
                                           composition: attachComp && composition ? composition : null,
                                           equation: attachEq && equation ? equation : null });
      text = '';
      myJob = r.job;
      messages = [...messages.filter((m) => m.id !== r.message.id), r.message];
      streaming = '';
      scrollDown();
      refreshList();
    } catch (e) {
      error = e instanceof ApiError && e.status === 503 ? 'The assistant queue is full. Try again in a bit.' : errText(e);
    }
  }

  async function copy(m: ChatMessage) {
    try { await navigator.clipboard.writeText(m.content); notice = 'Copied.'; } catch { notice = 'Copy failed: select the text instead.'; }
  }
  async function saveNote(m: ChatMessage) {
    if (!page) return;
    const [ms, p] = [page.slice(0, page.indexOf('/')), page.slice(page.indexOf('/') + 1)];
    try {
      await api.create(ms, p, { kind: 'note', body: m.content, tags: ['assistant'] });
      notice = `Saved as a note on ${p}.`;
    } catch (e) { error = errText(e); }
  }

  onMount(() => {
    api.chatSources().then((s) => (sources = s), () => {});
    refresh(); refreshList();
    api.chatStatus().then((s) => (queue = s.queue), () => {});
    try {
      channel = new BroadcastChannel(CHAT_CHANNEL);
      channel.onmessage = (e: MessageEvent<ChatSync>) => {
        if (e.data.type === 'conversation') switchTo(e.data.id, false);
        else if (e.data.type === 'page' && e.data.pageId !== '?') remotePage = e.data.pageId;
      };
      if (popout) channel.postMessage({ type: 'page', pageId: '?' } as ChatSync); // ask the main window
    } catch { /* no BroadcastChannel */ }
    const s = openChatStream((u) => {
      if (u.type === 'queue') {
        // A turn another window of ours queued in this conversation: show its question.
        if (u.jobs.some((j) => j.conversation === conv && j.job !== myJob && !queue.some((q) => q.job === j.job))) {
          myJob = u.jobs.find((j) => j.conversation === conv)!.job;
          streaming = '';
          refresh();
        }
        queue = u.jobs;
      } else if (u.type === 'delta' && u.conversation === conv) {
        if (myJob === null) myJob = u.job;
        streaming += u.text;
        scrollDown();
      } else if (u.type === 'done') {
        if (u.conversation === conv) { streaming = ''; myJob = null; refresh(); }
        refreshList();
      }
    }, (up) => (connected = up));
    return () => { s.close(); channel?.close(); };
  });

  // The main window tells pop-outs which page it shows.
  $effect(() => {
    if (popout || !channel) return;
    channel.postMessage({ type: 'page', pageId } satisfies ChatSync);
    const reply = (e: MessageEvent<ChatSync>) => { if (e.data.type === 'page' && e.data.pageId === '?') channel?.postMessage({ type: 'page', pageId } satisfies ChatSync); };
    channel.addEventListener('message', reply);
    return () => channel?.removeEventListener('message', reply);
  });

  const time = (ms: number) => new Date(ms).toLocaleString([], { dateStyle: 'short', timeStyle: 'short' });
</script>

<!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
<section class="chat" aria-label="Assistant chat" onkeydown={(e) => e.key === 'Escape' && !popout && onClose?.()}>
  <header>
    <button type="button" class="hbtn" aria-label="Conversations" aria-expanded={showList} onclick={() => { showList = !showList; if (showList) refreshList(); }}>&#9776;</button>
    <h2>Assistant <span class="live" class:off={!connected} aria-label={connected ? 'connected' : 'reconnecting'}></span></h2>
    <button type="button" class="hbtn" aria-label="New conversation" title="New conversation" onclick={() => switchTo(newConversationId())}>+</button>
    {#if !popout && onPopOut}<button type="button" class="hbtn" aria-label="Pop out into its own window" title="Pop out" onclick={onPopOut}>&#x2197;</button>{/if}
    {#if !popout && onClose}<button type="button" class="hbtn close" aria-label="Close chat" onclick={onClose}>&times;</button>{/if}
  </header>

  <div class="modes" role="tablist" aria-label="Assistant mode">
    <button type="button" role="tab" aria-selected={mode === 'chat'} class:on={mode === 'chat'} onclick={() => (mode = 'chat')}>Chat ({chatLabel(feat.f)})</button>
    <button type="button" role="tab" data-test="chat-tab-search" aria-selected={mode === 'search'} class:on={mode === 'search'} onclick={() => (mode = 'search')}>🔍 Search symbols &amp; text</button>
    {#each modes as x (x.id)}
      <button type="button" role="tab" aria-selected={mode === x.id} class:on={mode === x.id} onclick={() => (mode = x.id)}>{x.label}</button>
    {/each}
  </div>
  {#if extraMode}
    {#await extraMode.load() then { default: Mode }}<Mode />{/await}
  {:else if mode === 'search'}
    <div class="log search-log" data-test="chat-search-pane">
      <form class="sform" onsubmit={(e) => { e.preventDefault(); runInBrowserSearch(); }}>
        <input type="search" data-test="chat-search-input" placeholder={extras.search ? `Search symbols, ${extras.search.title.toLowerCase()}, words…` : 'Search symbols and words…'} bind:value={searchQuery} />
        <button type="submit" disabled={searchBusy}>{searchBusy ? '…' : 'Search'}</button>
      </form>
      {#if !searchResults.symbols.length && !searchResults.groups.length && !searchResults.lines.length}
        <p class="muted">Search the manuscript's symbol sets{extras.search ? `, ${extras.search.title.toLowerCase()}` : ''} and this page's transcription.</p>
      {/if}
      {#if searchResults.symbols.length}
        <h4>Symbols ({searchResults.symbols.length})</h4>
        <div class="sgrid">
          {#each searchResults.symbols as sym (sym.key)}
            <div class="scard">
              <img src={svgUrl(thumbSvg(sym))} alt={sym.name} width="44" height="44" />
              <div class="smeta">
                <strong>{sym.name}</strong>
                <small class="muted">{sym.key}</small>
              </div>
              <div class="sacts">
                {#if extras.repair}<button type="button" title="Repair in place" onclick={() => extras.repair?.open({ m: (page ?? '').split('/')[0] || readLastManuscript() || '', key: sym.key, glyph: sym.id, label: sym.name, svg: sym.svg })}>✏</button>{/if}
                <button type="button" title={`Ask ${chatLabel(feat.f)} about this glyph`} onclick={() => { mode = 'chat'; text = `Tell me what the records and findings say about the symbol ${sym.name} (${sym.key}).`; }}><Icon name="chat-circle-text" size={16} /></button>
              </div>
            </div>
          {/each}
        </div>
      {/if}
      {#if searchResults.groups.length}
        <h4>{extras.search?.title} ({searchResults.groups.length})</h4>
        <div class="sgrid">
          {#each searchResults.groups as grp (grp.key)}
            <div class="scard">
              {#if grp.crop}<img src={grp.crop} alt={grp.label} width="44" height="44" />{/if}
              <div class="smeta">
                <strong>{grp.label}</strong>
                <small class="muted">{grp.detail}</small>
              </div>
              <div class="sacts">
                {#if extras.repair}<button type="button" title="Repair in place" onclick={() => extras.repair?.open({ m: (page ?? '').split('/')[0] || readLastManuscript() || '', glyph: grp.glyph, label: grp.label, cropUrl: grp.crop })}>✏</button>{/if}
                <button type="button" title={`Ask ${chatLabel(feat.f)}`} onclick={() => { mode = 'chat'; text = grp.ask; }}><Icon name="chat-circle-text" size={16} /></button>
              </div>
            </div>
          {/each}
        </div>
      {/if}
      {#if searchResults.lines.length}
        <h4>Lines on current page ({searchResults.lines.length})</h4>
        <ul class="slines">
          {#each searchResults.lines as ln}
            <li><code>{ln.n}</code>: {ln.text}</li>
          {/each}
        </ul>
      {/if}
    </div>
  {:else}
  {#if showList}
    <div class="convs">
      {#if conversations.length === 0}<p class="muted">No conversations yet.</p>{/if}
      {#each conversations as c (c.id)}
        <button type="button" class="conv" class:current={c.id === conv} onclick={() => switchTo(c.id)}>
          <span class="t">{c.title || '(untitled)'}</span><span class="muted">{c.messages} msgs · {time(c.updated_ms)}</span>
        </button>
      {/each}
    </div>
  {/if}

  <div class="log" bind:this={scroller} aria-live="polite">
    {#if messages.length === 0 && !streaming}
      <p class="muted intro">Ask about the page you are looking at. With "attach page" on, its transcription, notes and findings go along; pick a report to ground the answer in it. Follow-up questions keep the conversation.</p>
    {/if}
    {#each messages as m (m.id)}
      <article class="msg {m.role}">
        {#if m.role === 'assistant'}
          <div class="md">{@html renderMarkdown(m.content)}</div>
          {#if m.meta?.looped}<p class="warn">Stopped early: the answer began repeating.</p>{/if}
          <div class="actions">
            <button type="button" onclick={() => copy(m)}>Copy</button>
            <button type="button" disabled={!page} title={page ? `Save on ${page}` : 'Open a page first'} onclick={() => saveNote(m)}>Save as note on this page</button>
          </div>
        {:else if m.role === 'notice'}
          <p class="warn">{m.content}</p>
        {:else}
          <p class="q">{m.content}</p>
          <p class="meta muted">{m.meta?.attached ? `with ${[m.meta?.page_id && 'page ' + m.meta.page_id, m.meta?.source].filter(Boolean).join(' + ')}` : ''}</p>
        {/if}
      </article>
    {/each}
    {#if busy || convJobs.length}
      <article class="msg assistant pending" role="status">
        {#if streaming}
          <div class="md">{@html renderMarkdown(streaming)}</div>
        {:else if pos > 0}
          <p class="muted"><span class="spinner"></span> Waiting in line: {pos} question{pos === 1 ? '' : 's'} ahead.</p>
        {:else}
          <p class="muted"><span class="spinner"></span> Thinking. The first words can take a minute while the model loads.</p>
        {/if}
      </article>
    {/if}
  </div>

  {#if error}<p class="error" role="alert">{error}</p>{/if}
  {#if notice}<p class="ok" role="status">{notice}</p>{/if}

  <form onsubmit={(e) => { e.preventDefault(); send(); }}>
    {#if assistantState.aiCrop}
      {@const ac = assistantState.aiCrop}
      <div class="aicrop-card" data-test="ai-crop-card">
        <div class="aicrop-top">
          {#if ac.dataUrl}<img class="aicrop-img" src={ac.dataUrl} alt="Oriented page crop" />{/if}
          <div class="aicrop-info">
            <strong>📐 Oriented View Crop · {ac.page}</strong>
            <small class="muted">Rot {ac.rotation}°{ac.mirror ? ' · Mirror H' : ''}{ac.flipV ? ' · Flip V' : ''}{ac.invert ? ' · Inverted' : ''} · Filter: {ac.filter}</small>
            {#if ac.glyphs.length}<small class="aicrop-glyphs">Glyphs in crop: {ac.glyphs.slice(0, 12).join(', ')}</small>{/if}
            <label class="check"><input type="checkbox" bind:checked={attachCrop} /> Send this crop (as shown) and its glyphs to {chatLabel(feat.f)}</label>
          </div>
          <button type="button" class="hbtn tiny" aria-label="Remove crop" onclick={() => (assistantState.aiCrop = null)}>✕</button>
        </div>
        <div class="aicrop-prompts">
          <button type="button" onclick={() => { text = 'Analyze the glyphs, stroke primitives, and any unusual morphology in this oriented crop.'; send(); }}>Analyze glyphs in crop</button>
          <button type="button" onclick={() => { text = 'Find similar glyphs elsewhere in the manuscript that match the glyphs in this crop.'; send(); }}>Find similar glyphs</button>
          {#if extras.repair}<button type="button" onclick={() => extras.repair?.open({ m: ac.m, glyph: ac.glyphs[0]?.replace(/\s*\(.*\)/, '') || 'crop', label: `Crop from ${ac.page}`, cropUrl: ac.dataUrl, page: ac.page })}>✏ Trace / Repair crop</button>{/if}
        </div>
      </div>
    {/if}
    <div class="opts">
      <label class="check"><input type="checkbox" bind:checked={attachPage} disabled={!page} /> Attach page{page ? ` (${page.split('/').pop()})` : ''}</label>
      {#if equation}<label class="check"><input type="checkbox" bind:checked={attachEq} /> Attach equation ({equation.split('/').pop()})</label>{/if}
      {#if composition}<label class="check"><input type="checkbox" bind:checked={attachComp} /> Attach composition ({composition.split('/').pop()})</label>{/if}
      <button type="button" class="quick" disabled={!page || busy} title="Ask the model to cross-check this page's counts and notes" onclick={checkCounts}>Check my counts</button>
      <select bind:value={source} aria-label="Attach a source file">
        <option value="">No source file</option>
        {#each sources as s}<option value={s}>{s}</option>{/each}
      </select>
    </div>
    <div class="row">
      <textarea bind:value={text} rows="2" placeholder="Ask a question" aria-label="Message" use:autogrow={220}
                onkeydown={(e) => { if (e.key === 'Enter' && !e.shiftKey) { e.preventDefault(); send(); } }}></textarea>
      <button class="send" type="submit" disabled={busy || !text.trim()}>{busy ? '…' : 'Send'}</button>
    </div>
    <p class="muted foot">Answers come from the configured assistant program. Check numbers against the source.</p>
  </form>
  {/if}
</section>

<style>
  .modes { display: flex; gap: 6px; padding: 6px 8px; border-bottom: 1px solid var(--line); }
  .modes button { flex: 1; min-height: 38px; border-radius: 10px; border: 1px solid var(--line); background: var(--panel-2); color: var(--text); font: inherit; font-size: 0.82rem; cursor: pointer; padding: 0 6px; }
  .modes button.on { background: var(--accent); color: var(--on-accent); border-color: var(--accent); font-weight: 700; }
  .search-log { padding: 10px; display: grid; gap: 10px; align-content: start; }
  .sform { display: flex; gap: 6px; }
  .sform input { flex: 1; min-height: 40px; border-radius: 10px; border: 1px solid var(--line); background: var(--bg); color: var(--text); padding: 0 10px; font: inherit; min-width: 0; }
  .sform button { min-height: 40px; padding: 0 14px; border-radius: 10px; border: 0; background: var(--accent); color: var(--on-accent); font-weight: 700; cursor: pointer; }
  .sgrid { display: grid; gap: 6px; }
  .scard { display: flex; align-items: center; gap: 8px; padding: 6px 8px; border-radius: 10px; border: 1px solid var(--line); background: var(--panel-2); }
  .scard img { width: 42px; height: 42px; object-fit: contain; background: #fbf6ea; border-radius: 6px; flex: none; }
  .smeta { flex: 1; min-width: 0; display: grid; }
  .smeta strong, .smeta small { white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .sacts { display: flex; gap: 4px; flex: none; }
  .sacts button { width: 34px; height: 34px; border-radius: 8px; border: 1px solid var(--line); background: var(--panel); color: var(--text); cursor: pointer; }
  .slines { margin: 0; padding-left: 16px; font-size: 0.82rem; display: grid; gap: 4px; }
  .aicrop-card { margin: 0 0 6px; padding: 8px; border-radius: 10px; border: 1px solid var(--accent); background: var(--panel-2); display: grid; gap: 6px; }
  .aicrop-top { display: flex; gap: 8px; align-items: flex-start; }
  .aicrop-img { width: 72px; height: 72px; object-fit: contain; background: #14100c; border-radius: 8px; border: 1px solid var(--line); flex: none; }
  .aicrop-info { flex: 1; min-width: 0; display: grid; gap: 2px; font-size: 0.8rem; }
  .aicrop-glyphs { color: var(--accent); font-weight: 600; }
  .aicrop-prompts { display: flex; gap: 4px; flex-wrap: wrap; }
  .aicrop-prompts button { min-height: 30px; padding: 0 8px; border-radius: 8px; border: 1px solid var(--line); background: var(--panel); color: var(--text); font: inherit; font-size: 0.75rem; cursor: pointer; }
  .hbtn.tiny { width: 28px; height: 28px; font-size: 0.9rem; }
  .chat { display: flex; flex-direction: column; height: 100%; min-height: 0; min-width: 0; overflow: hidden; background: var(--panel); color: var(--text); }
  header { display: flex; align-items: center; gap: 4px; padding: 4px 6px; padding-top: max(4px, env(safe-area-inset-top)); border-bottom: 1px solid var(--line); }
  h2 { flex: 1; margin: 0 0 0 6px; font-size: 1.05rem; display: flex; align-items: center; gap: 8px; }
  .hbtn { width: 44px; height: 44px; border-radius: 10px; border: 1px solid var(--line); background: var(--panel-2); color: var(--text); font-size: 1.2rem; cursor: pointer; }
  .close { font-size: 1.6rem; }
  .live { width: 8px; height: 8px; border-radius: 50%; background: #5fd38d; display: inline-block; }
  .live.off { background: #e0644f; }
  .convs { max-height: 40%; overflow-y: auto; border-bottom: 1px solid var(--line); padding: 6px; display: grid; gap: 4px; }
  .conv { display: grid; text-align: left; gap: 2px; padding: 8px 10px; min-height: 44px; border-radius: 10px; border: 1px solid transparent; background: none; color: var(--text); cursor: pointer; }
  .conv.current { border-color: var(--accent); background: var(--panel-2); }
  .conv .t { white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .log { flex: 1; overflow-y: auto; padding: 10px 12px; overscroll-behavior: contain; display: grid; align-content: start; gap: 10px; }
  .msg { border-radius: 12px; padding: 8px 12px; max-width: 100%; overflow-wrap: anywhere; }
  .msg.user { background: var(--panel-2); justify-self: end; max-width: 88%; }
  .msg.assistant { background: color-mix(in srgb, var(--model) 10%, var(--bg)); border: 1px solid color-mix(in srgb, var(--model) 30%, transparent); }
  .msg.notice { background: #3a2a14; }
  .q { margin: 0; white-space: pre-wrap; }
  .meta { margin: 4px 0 0; font-size: 0.75rem; }
  .actions { display: flex; gap: 6px; flex-wrap: wrap; margin-top: 6px; }
  .actions button { min-height: 36px; padding: 0 10px; border-radius: 8px; border: 1px solid var(--line); background: var(--panel); color: var(--text); font-size: 0.8rem; cursor: pointer; }
  .actions button:disabled { opacity: 0.4; cursor: default; }
  .md :global(p) { margin: 0.4em 0; line-height: 1.5; }
  .md :global(pre) { overflow-x: auto; background: var(--bg); padding: 8px; border-radius: 8px; }
  .md :global(.md-table) { overflow-x: auto; }
  .md :global(table) { border-collapse: collapse; font-size: 0.85rem; }
  .md :global(td), .md :global(th) { border: 1px solid var(--line); padding: 3px 6px; }
  .md :global(a) { color: var(--focus); }
  .warn { color: #ffd6a8; margin: 4px 0 0; }
  .muted { color: var(--muted); }
  .intro { font-size: 0.9rem; }
  .error { margin: 0 12px; background: #4a1d17; color: #ffd6cf; padding: 8px 10px; border-radius: 10px; }
  .ok { margin: 0 12px; color: #9be3b4; font-size: 0.85rem; }
  form { border-top: 1px solid var(--line); padding: 8px 10px max(8px, env(safe-area-inset-bottom)); display: grid; gap: 6px; }
  .opts { display: flex; gap: 8px; align-items: center; flex-wrap: wrap; }
  .check { display: flex; align-items: center; gap: 6px; font-size: 0.85rem; min-height: 36px; }
  .check input { width: 20px; height: 20px; accent-color: var(--accent); }
  select { flex: 1 1 120px; min-width: 0; max-width: 100%; width: 0; font: inherit; font-size: 0.85rem; color: var(--text); background: var(--bg); border: 1px solid var(--line); border-radius: 8px; min-height: 36px; }
  .row { display: flex; gap: 6px; }
  .quick { min-height: 36px; padding: 0 10px; border-radius: 8px; border: 1px solid var(--accent); background: none; color: var(--accent); font-size: 0.8rem; cursor: pointer; }
  .quick:disabled { opacity: 0.4; cursor: default; }
  textarea { flex: 1; min-width: 0; font: inherit; color: var(--text); background: var(--bg); border: 1px solid var(--line); border-radius: 10px; padding: 8px 10px; resize: none; min-height: 48px; overflow-wrap: anywhere; }
  .send { min-width: 72px; border-radius: 10px; border: 0; background: var(--accent); color: var(--on-accent); font-weight: 700; cursor: pointer; }
  .send:disabled { opacity: 0.5; cursor: default; }
  .foot { font-size: 0.72rem; margin: 0; }
  .spinner { display: inline-block; width: 14px; height: 14px; border: 2px solid var(--line); border-top-color: var(--accent); border-radius: 50%; animation: spin 0.8s linear infinite; vertical-align: -2px; margin-right: 6px; }
  @keyframes spin { to { transform: rotate(360deg); } }
  button:focus-visible, textarea:focus-visible, select:focus-visible, input:focus-visible { outline: 3px solid var(--focus); outline-offset: 2px; }
</style>

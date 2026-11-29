// The web app's commands, registered once (see commands.ts). Ids match the native app where both
// have the command. `when` hides what does not apply (wrong view, feature off, nothing to show).
import type { Command } from './commands';
import { extras } from './extras';
import { chatLabel, type Features, viewEnabled } from './features';
import type { IconName } from './icons';
import type { View } from './route';
import type { ThemePref } from './theme';

export type SidePanel = 'findings' | 'items' | 'counts' | null;

export interface AppCtx {
  view: View;
  m: string | null;
  features: Features;
  /** The page view with a page loaded. */
  pageOpen: boolean;
  canPrev: boolean;
  canNext: boolean;
  placing: boolean;
  panel: SidePanel;
  tagsOpen: boolean;
  textToolsOpen: boolean;
  chatOpen: boolean;
  hasCounts: boolean;
  findings: number;
  items: number;
  navShown: boolean;
  installable: boolean;
  theme: ThemePref;
  dark: boolean;
  /** The page has text lines with positions (the context cone needs them). */
  hasLines: boolean;
  tools: { mirror: boolean; flipV: boolean; invert: boolean; rotation: number; loupe: boolean; cone: boolean; measure: boolean; lines: boolean; symbols: boolean; aiCrop: boolean; itemCrop: boolean; transformed: boolean };
}

export interface Actions {
  turn(delta: number): void;
  edge(last: boolean): void;
  toggleNav(): void;
  addNote(): void;
  setPanel(p: SidePanel): void;
  toggleTags(): void;
  toggleTextTools(): void;
  toggleChat(): void;
  openFilters(): void;
  openView(v: View): void;
  addManuscript(): void;
  addText(): void;
  removeManuscript(): void;
  install(): void;
  palette(): void;
  theme(t: ThemePref | 'toggle'): void;
  viewer(req: 'zoom-in' | 'zoom-out' | 'fit' | 'send-view'): void;
  tool(name: 'mirror' | 'flipV' | 'invert' | 'loupe' | 'cone' | 'measure' | 'lines' | 'symbols' | 'aiCrop' | 'itemCrop' | 'angle'): void;
  rotate(deg: number | 'flip'): void;
  reset(): void;
}

const page = (c: AppCtx) => c.view === 'page' && !!c.m;
const open = (c: AppCtx) => c.pageOpen;
const ms = (c: AppCtx) => !!c.m;
const chat = (c: AppCtx) => c.features.views.chat;
const hasTool = (id: string) => extras.pageTools.some((t) => t.id === id);

/** The other views of a manuscript, in the order the Tools list shows them. */
export const VIEWS: { view: View; label: string; icon: IconName; keywords: string }[] = [
  { view: 'compare', label: 'Side by side', icon: 'columns', keywords: 'compare two pages items' },
  { view: 'findings', label: 'Findings', icon: 'lightbulb', keywords: 'findings notes records' },
  // Views an extra adds (see extras.ts), in their order.
  ...[...extras.views].sort((a, b) => (a.order ?? 99) - (b.order ?? 99)).map(({ view, label, icon, keywords }) => ({ view, label, icon, keywords })),
];

export function buildCommands(a: Actions): Command<AppCtx>[] {
  const tool = (id: string, label: string, icon: IconName, name: Parameters<Actions['tool']>[0], checked: (c: AppCtx) => boolean, extra: Partial<Command<AppCtx>> = {}): Command<AppCtx> =>
    ({ id, label, icon, group: 'Image', when: open, checked, places: ['viewer'], run: () => a.tool(name), ...extra });
  return [
    // File
    { id: 'library.add', label: 'Add manuscript…', icon: 'upload-simple', group: 'File', keywords: 'import new folder link manifest pdf zip drop', when: (c) => c.features.views.import, run: () => a.addManuscript() },
    { id: 'library.add_text', label: 'Add transcription…', icon: 'file-text', group: 'File', keywords: 'text import tei alto hocr', when: (c) => ms(c) && c.features.views.import, run: () => a.addText() },
    { id: 'library.remove', label: 'Remove manuscript…', icon: 'trash', group: 'File', keywords: 'delete undo import', when: (c) => ms(c) && c.features.views.import, run: () => a.removeManuscript() },
    { id: 'app.install', label: 'Install as an app', icon: 'download-simple', group: 'File', keywords: 'pwa home screen offline', when: (c) => c.installable, run: () => a.install() },
    // Page
    { id: 'page.prev', label: 'Previous page', icon: 'caret-left', group: 'Page', shortcuts: ['ArrowLeft', 'PageUp'], keywords: 'back turn', when: page, enabled: (c) => c.canPrev, run: () => a.turn(-1) },
    { id: 'page.next', label: 'Next page', icon: 'caret-right', group: 'Page', shortcuts: ['ArrowRight', 'PageDown'], keywords: 'forward turn', when: page, enabled: (c) => c.canNext, run: () => a.turn(1) },
    { id: 'page.first', label: 'First page', icon: 'caret-left', group: 'Page', shortcuts: ['Mod+Home'], when: page, enabled: (c) => c.canPrev, run: () => a.edge(false) },
    { id: 'page.last', label: 'Last page', icon: 'caret-right', group: 'Page', shortcuts: ['Mod+End'], when: page, enabled: (c) => c.canNext, run: () => a.edge(true) },
    { id: 'note.add', label: 'Add a note', icon: 'map-pin-plus', group: 'Page', shortcuts: ['N'], keywords: 'pin annotate comment', when: page, enabled: open, checked: (c) => c.placing, places: ['top'], run: () => a.addNote() },
    // Panels (top bar)
    { id: 'view.show.findings', label: 'Findings of this page', icon: 'lightbulb', group: 'Panels', keywords: 'findings records', when: (c) => page(c) && (c.features.views.findings || extras.pageParts.some((x) => c.features.views[x.id])), checked: (c) => c.panel === 'findings', badge: (c) => c.findings || null, places: ['top'], run: (c) => a.setPanel(c.panel === 'findings' ? null : 'findings') },
    { id: 'view.show.items', label: 'Saved items shelf', icon: 'bookmarks-simple', group: 'Panels', keywords: 'crops shelf links compare', when: (c) => (page(c) || c.view === 'compare') && !!c.m, checked: (c) => c.panel === 'items', badge: (c) => c.items || null, places: ['top'], run: (c) => a.setPanel(c.panel === 'items' ? null : 'items') },
    { id: 'view.show.tags', label: 'Tag palette', icon: 'tag', group: 'Panels', keywords: 'stamp presets labels', when: page, checked: (c) => c.tagsOpen, places: ['top'], run: () => a.toggleTags() },
    { id: 'view.show.text', label: 'Text and layers', icon: 'text-aa', group: 'Panels', shortcuts: ['T'], keywords: 'transcription overlay font layers opacity', when: page, enabled: open, checked: (c) => c.textToolsOpen, places: ['top'], run: () => a.toggleTextTools() },
    { id: 'view.show.counts', label: 'Counts', icon: 'hash', group: 'Panels', keywords: 'tally fields', when: (c) => page(c) && c.features.views.counts && c.hasCounts, checked: (c) => c.panel === 'counts', places: ['top'], run: (c) => a.setPanel(c.panel === 'counts' ? null : 'counts') },
    { id: 'view.show.chat', label: 'Assistant', icon: 'chat-circle-text', group: 'Panels', keywords: 'ask model question', when: chat, checked: (c) => c.chatOpen, places: ['top'], run: () => a.toggleChat() },
    { id: 'view.show.library', label: 'Library', icon: 'sidebar-simple', group: 'Panels', shortcuts: ['Mod+B'], keywords: 'pages list sidebar manuscripts', checked: (c) => c.navShown, run: () => a.toggleNav() },
    // Viewer toolbar: zoom and orientation
    { id: 'view.zoom_out', label: 'Zoom out', icon: 'magnifying-glass-minus', group: 'View', shortcuts: ['-'], keywords: 'smaller', when: open, places: ['viewer'], run: () => a.viewer('zoom-out') },
    { id: 'view.zoom_in', label: 'Zoom in', icon: 'magnifying-glass-plus', group: 'View', shortcuts: ['=', 'Plus'], keywords: 'bigger magnify', when: open, places: ['viewer'], run: () => a.viewer('zoom-in') },
    { id: 'view.fit', label: 'Fit page', icon: 'frame-corners', group: 'View', shortcuts: ['0'], keywords: 'zoom whole reset home', when: open, places: ['viewer'], run: () => a.viewer('fit') },
    { id: 'view.rotate_left', label: 'Rotate left 90°', icon: 'arrow-counter-clockwise', group: 'View', shortcuts: ['['], keywords: 'turn anticlockwise', when: open, places: ['viewer'], run: (c) => a.rotate(c.tools.rotation - 90) },
    { id: 'view.rotate_right', label: 'Rotate right 90°', icon: 'arrow-clockwise', group: 'View', shortcuts: [']'], keywords: 'turn clockwise', when: open, places: ['viewer'], run: (c) => a.rotate(c.tools.rotation + 90) },
    { id: 'view.rotate_reset', label: 'Upright (no rotation)', icon: 'compass', group: 'View', keywords: 'rotate zero level straight', when: open, places: ['viewer'], run: () => a.rotate(0) },
    tool('view.rotate_free', 'Rotate by any angle…', 'angle', 'angle', (c) => c.tools.rotation % 90 !== 0, { keywords: 'angle slider free rotation degrees' }),
    { id: 'view.upside_down', label: 'Turn upside down', icon: 'arrows-clockwise', group: 'View', keywords: 'rotate 180', when: open, checked: (c) => Math.abs(c.tools.rotation) === 180, run: () => a.rotate('flip') },
    tool('view.mirror', 'Mirror (left-right)', 'flip-horizontal', 'mirror', (c) => c.tools.mirror, { shortcuts: ['M'], keywords: 'flip reverse horizontal' }),
    tool('view.flip_v', 'Flip top to bottom', 'flip-vertical', 'flipV', (c) => c.tools.flipV, { keywords: 'flip vertical upside' }),
    tool('view.invert', 'Invert colours', 'circle-half-tilt', 'invert', (c) => c.tools.invert, { shortcuts: ['I'], keywords: 'negative' }),
    tool('view.loupe', 'Magnifier under the pointer', 'magnifying-glass', 'loupe', (c) => c.tools.loupe, { shortcuts: ['L'], keywords: 'loupe lens zoom glass' }),
    { id: 'view.reset', label: 'Reset orientation and filter', icon: 'arrow-u-up-left', group: 'View', keywords: 'undo rotation mirror flip invert', when: (c) => open(c) && c.tools.transformed, places: ['viewer'], run: () => a.reset() },
    { id: 'view.filters', label: 'Compare filter layers', icon: 'stack', group: 'View', shortcuts: ['F'], keywords: 'filters layers multispectral enhance', when: (c) => open(c) && c.features.views.filters, places: ['viewer'], run: () => a.openFilters() },
    // Tools (folded into the viewer toolbar's overflow first)
    tool('tools.lines', 'Check text line positions', 'rows', 'lines', (c) => c.tools.lines, { group: 'Tools', keywords: 'line map repair boxes', when: (c) => open(c) && c.hasLines && hasTool('lines') }),
    tool('tools.cone', 'Context cone', 'triangle', 'cone', (c) => c.tools.cone, { group: 'Tools', keywords: 'spatial neighbours context', when: (c) => open(c) && c.hasLines }),
    tool('tools.symbols', 'Symbol library on the page', 'shapes', 'symbols', (c) => c.tools.symbols, { group: 'Tools', keywords: 'symbols place glyphs', when: (c) => open(c) && c.features.views.lab }),
    tool('tools.measure', 'Measure distance and angle', 'ruler', 'measure', (c) => c.tools.measure, { group: 'Tools', keywords: 'ruler length angle protractor line' }),
    tool('items.crop', 'Crop an item to the shelf', 'crop', 'itemCrop', (c) => c.tools.itemCrop, { group: 'Tools', keywords: 'save motif object shelf' }),
    tool('chat.crop', 'Ask about a region…', 'selection-plus', 'aiCrop', (c) => c.tools.aiCrop, { group: 'Tools', keywords: 'assistant crop region question', when: (c) => open(c) && chat(c) }),
    { id: 'chat.send_view', label: 'Ask about this view', icon: 'paper-plane-tilt', group: 'Tools', keywords: 'assistant send screen', when: (c) => open(c) && chat(c), places: ['viewer'], run: () => a.viewer('send-view') },
    // Views of the manuscript
    ...VIEWS.map((v): Command<AppCtx> => ({
      id: `view.open.${v.view}`, label: v.label, icon: v.icon, group: 'Tools', keywords: v.keywords, places: ['views'],
      when: (c) => ms(c) && viewEnabled(c.features, v.view), checked: (c) => c.view === v.view, run: () => a.openView(v.view),
    })),
    { id: 'view.open.page', label: 'Back to the page', icon: 'image', group: 'Page', keywords: 'reading viewer', when: (c) => ms(c) && c.view !== 'page', run: () => a.openView('page') },
    // Theme and help
    { id: 'theme.toggle', label: 'Switch light and dark', icon: 'circle-half', group: 'Theme', shortcuts: ['Mod+Shift+L'], keywords: 'theme dark light mode appearance', checked: (c) => c.dark, run: () => a.theme('toggle') },
    { id: 'theme.system', label: 'Follow system theme', icon: 'desktop', group: 'Theme', keywords: 'appearance auto', checked: (c) => c.theme === 'system', run: () => a.theme('system') },
    { id: 'theme.light', label: 'Light theme', icon: 'sun', group: 'Theme', keywords: 'appearance', checked: (c) => c.theme === 'light', run: () => a.theme('light') },
    { id: 'theme.dark', label: 'Dark theme', icon: 'moon', group: 'Theme', keywords: 'appearance night', checked: (c) => c.theme === 'dark', run: () => a.theme('dark') },
    { id: 'palette.open', label: 'Command palette…', icon: 'command', group: 'Help', shortcuts: ['Mod+K', 'Mod+Shift+P'], keywords: 'search run action find', palette: false, run: () => a.palette() },
    { id: 'help.shortcuts', label: 'Keyboard shortcuts', icon: 'keyboard', group: 'Help', shortcuts: ['?'], keywords: 'help keys cheat sheet', palette: false, run: () => a.palette() },
  ];
}

/** The chat button names the configured assistant, never a hard-coded model. */
export const chatButtonLabel = (c: AppCtx) => `Ask ${chatLabel(c.features)}`;

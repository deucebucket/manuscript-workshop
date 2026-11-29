/** Turning an idea into a plain-words preregistration stub. */
import type { Idea, Prereg } from './types';

/** First sentence (or first 100 characters) of the idea, as a title. */
export function ideaTitle(text: string): string {
  const t = text.trim().replace(/\s+/g, ' ');
  const first = t.split(/(?<=[.!?])\s/)[0] ?? t;
  return first.length > 100 ? `${first.slice(0, 97).trimEnd()}…` : first;
}

/**
 * A first draft in plain words. It only frames the idea; the person edits every field.
 * The controls follow the house rules: a planted version of the effect must be found
 * (positive), and a shuffled or unrelated version must not be (negative).
 */
export function draftPrereg(text: string, page?: string | null): Prereg {
  const idea = ideaTitle(text).replace(/[.!?…]+$/, '');
  const where = page ? ` (starting from ${page})` : '';
  return {
    question: `Is it true that ${idea.charAt(0).toLowerCase()}${idea.slice(1)}${where}?`,
    prediction: 'If the idea is right, we should see … (say what you would count or measure, and roughly how much).',
    positive_control: 'Plant the effect on purpose in a copy of the data (or in a text where we know it is there) and check the test finds it.',
    negative_control: 'Run the same test on a shuffled copy (words shuffled within each page) and on a known language text; it should find nothing there.',
    falsify: 'The idea is not supported if the result on the manuscript is no different from the shuffled copies (for example, within 2 standard deviations of them).',
  };
}

export function slug(s: string): string {
  return s.toLowerCase().replace(/[^a-z0-9]+/g, '-').replace(/^-|-$/g, '').slice(0, 48) || 'idea';
}

/** File name under the research repo's ideas folder. */
export function ideaFileName(idea: Pick<Idea, 'ts_ms' | 'data'>): string {
  const d = new Date(idea.ts_ms);
  const day = `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, '0')}-${String(d.getDate()).padStart(2, '0')}`;
  return `${day}-${slug(idea.data.title || ideaTitle(idea.data.text))}.md`;
}

/** The idea as a markdown file: the author's words verbatim, then the draft test. */
export function ideaMarkdown(idea: Pick<Idea, 'key' | 'author' | 'ts_ms' | 'data'>, manuscript: string): string {
  const d = idea.data;
  const lines = [
    `# Idea: ${d.title || ideaTitle(d.text)} (${idea.author}, ${new Date(idea.ts_ms).toISOString().slice(0, 10)})`,
    '',
    `Workshop record: \`${manuscript}/explore/ideas/${idea.key}\``,
    '',
    '## In his words (verbatim)',
    '',
    ...d.text.trim().split('\n').map((l) => `> ${l}`),
    '',
  ];
  if (d.crop) lines.push(`Page crop: ${d.crop.page} at x ${d.crop.x.toFixed(3)}, y ${d.crop.y.toFixed(3)}, w ${d.crop.w.toFixed(3)}, h ${d.crop.h.toFixed(3)} (fractions of the page image).`, '');
  if (d.composition) lines.push(`Symbol Lab composition: \`${d.composition}\``, '');
  if (d.checked?.hits.length) {
    lines.push('## Already looked at (from the knowledge base)', '');
    for (const h of d.checked.hits) lines.push(`- ${h.title}${h.status ? ` (${h.status})` : ''}${h.source ? `: ${h.source}` : ''}`);
    lines.push('');
  }
  if (d.prereg) {
    const p = d.prereg;
    lines.push('## Draft preregistration (plain words, not yet reviewed)', '',
      `**Question.** ${p.question}`, '', `**Prediction.** ${p.prediction}`, '',
      `**Positive control.** ${p.positive_control}`, '', `**Negative control.** ${p.negative_control}`, '',
      `**What would show it is wrong.** ${p.falsify}`, '');
  }
  return lines.join('\n');
}

import { describe, expect, it } from 'vitest';
import { renderMarkdown } from './markdown';

describe('renderMarkdown', () => {
  it('escapes HTML before anything else', () => {
    const html = renderMarkdown('<img src=x onerror=alert(1)> **b**');
    expect(html).not.toContain('<img');
    expect(html).toContain('&lt;img');
    expect(html).toContain('<strong>b</strong>');
  });
  it('allows only safe links', () => {
    expect(renderMarkdown('[a](https://x.org/r)')).toContain('href="https://x.org/r"');
    expect(renderMarkdown('[a](javascript:alert(1))')).not.toContain('href');
    expect(renderMarkdown('[a](//evil.com)')).not.toContain('href');
  });
  it('renders lists, headers, code and tables', () => {
    const html = renderMarkdown('# T\n\n- one\n- two `x<y`\n\n| a | b |\n|---|---|\n| 1 | 2 |');
    expect(html).toContain('<h3>T</h3>');
    expect(html).toContain('<li>one</li>');
    expect(html).toContain('<code>x&lt;y</code>');
    expect(html).toContain('<td>2</td>');
  });
});

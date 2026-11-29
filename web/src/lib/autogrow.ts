/** Svelte action: a textarea grows with its text up to `max` px, then scrolls. Text wraps. */
export function autogrow(node: HTMLTextAreaElement, max = 320) {
  const fit = () => {
    node.style.height = 'auto';
    node.style.height = `${Math.min(node.scrollHeight + 2, max)}px`;
    node.style.overflowY = node.scrollHeight + 2 > max ? 'auto' : 'hidden';
  };
  node.addEventListener('input', fit);
  queueMicrotask(fit);
  return {
    update(m: number) { max = m; fit(); },
    destroy() { node.removeEventListener('input', fit); },
  };
}

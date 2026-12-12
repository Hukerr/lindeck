/**
 * Svelte action that teleports an element (typically a `fixed inset-0` modal overlay)
 * directly to `document.body` so ancestor `backdrop-filter` / `overflow-y-auto` containers
 * (such as `.ld-main-glass`) can NEVER hijack its containing block or clip it out of view.
 */
export function portal(node: HTMLElement) {
  if (typeof document !== "undefined" && document.body) {
    document.body.appendChild(node);
  }
  return {
    destroy() {
      if (node.parentNode) {
        node.parentNode.removeChild(node);
      }
    },
  };
}

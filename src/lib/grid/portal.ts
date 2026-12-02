/** Moves the node to document.body so position:fixed is not trapped by transformed ancestors. */
export function portal(node: HTMLElement) {
  document.body.appendChild(node);
  return { destroy() { node.remove(); } };
}

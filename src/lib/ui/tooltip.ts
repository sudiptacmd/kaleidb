import { formatShortcut } from '../state/commands.svelte';

export type TooltipOptions = string | { text: string; shortcut?: string } | null | undefined;

let el: HTMLDivElement | null = null;
let timer: ReturnType<typeof setTimeout> | undefined;
let current: HTMLElement | null = null;

function ensure() {
  if (el) return el;
  el = document.createElement('div');
  el.setAttribute('role', 'tooltip');
  el.className = 'kb-tooltip';
  document.body.appendChild(el);
  return el;
}

function show(node: HTMLElement, opts: TooltipOptions) {
  const o = typeof opts === 'string' ? { text: opts } : opts;
  if (!o?.text) return;
  const t = ensure();
  t.textContent = '';
  const span = document.createElement('span');
  span.textContent = o.text;
  t.appendChild(span);
  if (o.shortcut) {
    for (const k of formatShortcut(o.shortcut)) {
      const kb = document.createElement('kbd');
      kb.textContent = k;
      t.appendChild(kb);
    }
  }
  t.dataset.show = '1';
  const r = node.getBoundingClientRect();
  const tr = t.getBoundingClientRect();
  let x = r.left + r.width / 2 - tr.width / 2;
  let y = r.bottom + 6;
  if (y + tr.height > innerHeight - 4) y = r.top - tr.height - 6;
  x = Math.max(4, Math.min(x, innerWidth - tr.width - 4));
  t.style.transform = `translate(${Math.round(x)}px, ${Math.round(y)}px)`;
  current = node;
}

function hide() {
  clearTimeout(timer);
  if (el) delete el.dataset.show;
  current = null;
}

/** `use:tooltip={'Close tab'}` or `use:tooltip={{ text: 'Close tab', shortcut: 'Mod+W' }}`. */
export function tooltip(node: HTMLElement, initial: TooltipOptions) {
  let opts = initial;
  const enter = () => {
    clearTimeout(timer);
    timer = setTimeout(() => show(node, opts), 450);
  };
  const focus = () => {
    if (node.matches(':focus-visible')) show(node, opts);
  };
  node.addEventListener('pointerenter', enter);
  node.addEventListener('pointerleave', hide);
  node.addEventListener('pointerdown', hide);
  node.addEventListener('focus', focus);
  node.addEventListener('blur', hide);
  return {
    update(next: TooltipOptions) {
      opts = next;
      if (current === node) show(node, opts);
    },
    destroy() {
      node.removeEventListener('pointerenter', enter);
      node.removeEventListener('pointerleave', hide);
      node.removeEventListener('pointerdown', hide);
      node.removeEventListener('focus', focus);
      node.removeEventListener('blur', hide);
      if (current === node) hide();
    },
  };
}

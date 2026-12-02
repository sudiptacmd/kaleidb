<script lang="ts">
  import { onMount, onDestroy } from 'svelte';
  import { EditorState, Compartment, StateEffect, StateField, type Extension } from '@codemirror/state';
  import { EditorView, keymap, lineNumbers, highlightActiveLine, highlightActiveLineGutter, drawSelection, dropCursor, rectangularSelection,
    crosshairCursor, placeholder, Decoration, type DecorationSet, ViewPlugin, type ViewUpdate } from '@codemirror/view';
  import { defaultKeymap, history, historyKeymap, toggleComment, indentWithTab } from '@codemirror/commands';
  import { bracketMatching, indentOnInput } from '@codemirror/language';
  import { autocompletion, completionKeymap, closeBrackets, closeBracketsKeymap } from '@codemirror/autocomplete';
  import { search, searchKeymap, highlightSelectionMatches } from '@codemirror/search';
  import type { DbKind } from '../api';
  import { PARADIGM } from '../api';
  import { kaleidbTheme, kaleidbHighlight, languageFor, sqlCompletionSource, mongoCompletionSource, redisCompletionSource, type SchemaIndex } from './editorSupport';
  import { splitStatements, statementAt, paradigmOf } from './sqlutil';

  interface Props {
    value: string;
    kind?: DbKind;
    index?: SchemaIndex | null;
    placeholderText?: string;
    onChange?: (text: string) => void;
    onRun?: () => void;
    onRunAll?: () => void;
    onSave?: () => void;
    onFormat?: () => void;
    onAsk?: () => void;
  }
  let { value, kind, index = null, placeholderText = '', onChange, onRun, onRunAll, onSave, onFormat, onAsk }: Props = $props();

  let host: HTMLDivElement;
  let view: EditorView | null = null;
  const langC = new Compartment();
  const completeC = new Compartment();

  const setError = StateEffect.define<{ from: number; to: number } | null>();
  const errorField = StateField.define<DecorationSet>({
    create: () => Decoration.none,
    update(deco, tr) {
      if (tr.docChanged) deco = Decoration.none;
      for (const e of tr.effects) if (e.is(setError)) {
        deco = e.value && e.value.to > e.value.from && e.value.to <= tr.state.doc.length
          ? Decoration.set([Decoration.mark({ class: 'cm-error-range' }).range(e.value.from, e.value.to)]) : Decoration.none;
      }
      return deco;
    },
    provide: (f) => EditorView.decorations.from(f),
  });

  /** Tints the lines of the statement that Run will execute (only when there is more than one). */
  const activeStatement = ViewPlugin.fromClass(class {
    decorations: DecorationSet = Decoration.none;
    constructor(v: EditorView) { this.decorations = this.build(v); }
    update(u: ViewUpdate) { if (u.docChanged || u.selectionSet || u.focusChanged) this.decorations = this.build(u.view); }
    build(v: EditorView): DecorationSet {
      const doc = v.state.doc;
      if (doc.length > 200_000) return Decoration.none;
      const sel = v.state.selection.main;
      if (!sel.empty) return Decoration.none;
      const stmts = splitStatements(doc.toString(), paradigmOf(kind));
      if (stmts.length < 2) return Decoration.none;
      const s = statementAt(stmts, sel.head);
      if (!s) return Decoration.none;
      const a = doc.lineAt(s.from).number, b = doc.lineAt(s.to).number;
      const ranges = [];
      for (let n = a; n <= b; n++) ranges.push(Decoration.line({ class: 'cm-active-stmt' }).range(doc.line(n).from));
      return Decoration.set(ranges);
    }
  }, { decorations: (p) => p.decorations });

  function currentIndex() { return index; }
  function langExtensions(): Extension {
    return languageFor(kind).ext;
  }
  function completionExtension(): Extension {
    const source = PARADIGM[kind ?? 'postgres'] === 'document' ? mongoCompletionSource(currentIndex)
      : kind === 'redis' ? redisCompletionSource() : sqlCompletionSource(currentIndex, () => kind);
    return autocompletion({ override: [source], activateOnTyping: true, icons: false, maxRenderedOptions: 60 });
  }

  const bind = (key: string, fn: () => void) => ({ key, run: () => { fn(); return true; }, preventDefault: true, stopPropagation: true });

  onMount(() => {
    view = new EditorView({
      parent: host,
      state: EditorState.create({
        doc: value,
        extensions: [
          keymap.of([
            bind('Mod-Enter', () => onRun?.()),
            bind('Shift-Mod-Enter', () => onRunAll?.()),
            bind('Mod-s', () => onSave?.()),
            bind('Shift-Mod-f', () => onFormat?.()),
            bind('Mod-j', () => onAsk?.()),
            { key: 'Mod-/', run: toggleComment, preventDefault: true, stopPropagation: true },
          ]),
          lineNumbers(), highlightActiveLineGutter(), highlightActiveLine(), history(), drawSelection(), dropCursor(),
          EditorState.allowMultipleSelections.of(true), rectangularSelection(), crosshairCursor(),
          indentOnInput(), bracketMatching(), closeBrackets(), highlightSelectionMatches(),
          search({ top: true }),
          keymap.of([...closeBracketsKeymap, ...completionKeymap, ...searchKeymap, ...historyKeymap, ...defaultKeymap, indentWithTab]),
          EditorView.lineWrapping,
          kaleidbTheme, kaleidbHighlight,
          errorField, activeStatement,
          langC.of(langExtensions()),
          completeC.of(completionExtension()),
          placeholder(placeholderText),
          EditorView.contentAttributes.of({ 'aria-label': 'Query editor', spellcheck: 'false', autocapitalize: 'off', autocorrect: 'off' }),
          EditorView.updateListener.of((u) => { if (u.docChanged) onChange?.(u.state.doc.toString()); }),
        ],
      }),
    });
  });
  onDestroy(() => view?.destroy());

  let lastKind: DbKind | undefined = kind;
  $effect(() => {
    const k = kind;
    if (!view || k === lastKind) return;
    lastKind = k;
    view.dispatch({ effects: [langC.reconfigure(langExtensions()), completeC.reconfigure(completionExtension())] });
  });
  // keep the placeholder honest if the prop changes: cheap to ignore, it is static per kind.

  export function getText(): string { return view?.state.doc.toString() ?? ''; }
  export function setText(text: string) {
    if (!view) return;
    view.dispatch({ changes: { from: 0, to: view.state.doc.length, insert: text }, selection: { anchor: text.length } });
  }
  export function focus() { view?.focus(); }
  export function insertAtCursor(text: string) {
    if (!view) return;
    const r = view.state.selection.main;
    view.dispatch({ changes: { from: r.from, to: r.to, insert: text }, selection: { anchor: r.from + text.length }, scrollIntoView: true });
    view.focus();
  }
  /** Appends a statement on a new paragraph (or fills an empty editor) and selects it. */
  export function appendStatement(text: string) {
    if (!view) return;
    const cur = view.state.doc.toString();
    if (!cur.trim()) { setText(text); view.focus(); return; }
    const sep = cur.endsWith('\n\n') ? '' : cur.endsWith('\n') ? '\n' : '\n\n';
    const from = cur.length + sep.length;
    view.dispatch({ changes: { from: cur.length, insert: sep + text }, selection: { anchor: from, head: from + text.length }, scrollIntoView: true });
    view.focus();
  }
  export function replaceRange(from: number, to: number, text: string) {
    view?.dispatch({ changes: { from, to, insert: text }, selection: { anchor: from + text.length } });
    view?.focus();
  }
  export function getSelection(): { from: number; to: number; text: string } | null {
    if (!view) return null;
    const r = view.state.selection.main;
    return r.empty ? null : { from: r.from, to: r.to, text: view.state.sliceDoc(r.from, r.to) };
  }
  /** What Run would execute: the selection, else the statement under the cursor. */
  export function getRunTarget(): { text: string; from: number; to: number; source: 'selection' | 'statement' | 'all' } | null {
    if (!view) return null;
    const sel = getSelection();
    if (sel && sel.text.trim()) return { ...sel, source: 'selection' };
    const doc = view.state.doc.toString();
    const stmts = splitStatements(doc, paradigmOf(kind));
    const s = statementAt(stmts, view.state.selection.main.head);
    return s ? { text: s.text, from: s.from, to: s.to, source: 'statement' } : null;
  }
  export function getAllTarget(): { text: string; from: number; to: number; source: 'all' } | null {
    if (!view) return null;
    const sel = getSelection();
    if (sel && sel.text.trim()) return { ...sel, source: 'all' };
    const text = view.state.doc.toString();
    return text.trim() ? { text, from: 0, to: text.length, source: 'all' } : null;
  }
  export function markError(range: { from: number; to: number } | null) {
    if (!view) return;
    const effects: StateEffect<any>[] = [setError.of(range)];
    if (range) effects.push(EditorView.scrollIntoView(range.from, { y: 'center' }));
    view.dispatch({ effects });
  }
</script>

<div class="editor" bind:this={host}></div>

<style>
  .editor { height: 100%; min-height: 0; overflow: hidden; }
  .editor :global(.cm-editor) { height: 100%; }
</style>

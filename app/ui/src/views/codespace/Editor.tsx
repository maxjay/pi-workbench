// An editor, one for each group of tabs in a codespace: the file you are on,
// editable. A file opened from its changes has them marked in place, or shows
// beside it as it was; any other is just the file. Ctrl S
// saves. A file that changes on disk while yours has nothing unsaved just
// shows the new text. When yours has unsaved changes, a bar asks which to keep.
// A file open in two groups is one text: what you type in one shows in the other.

import { defaultKeymap, history, historyKeymap, indentWithTab } from '@codemirror/commands';
import { bracketMatching, HighlightStyle, indentOnInput, syntaxHighlighting } from '@codemirror/language';
import { unifiedMergeView } from '@codemirror/merge';
import { highlightSelectionMatches, searchKeymap } from '@codemirror/search';
import {
  Annotation,
  type ChangeSet,
  Compartment,
  EditorState,
  type Extension,
  Transaction,
  type TransactionSpec,
} from '@codemirror/state';
import {
  drawSelection,
  EditorView,
  highlightActiveLine,
  highlightActiveLineGutter,
  highlightSpecialChars,
  keymap,
  lineNumbers,
} from '@codemirror/view';
import { tags as t } from '@lezer/highlight';
import { createEffect, createSignal, on, onCleanup, onMount, Show } from 'solid-js';
import { createStore } from 'solid-js/store';
import { createAction } from '../../components/action';
import { languages } from '../../components/languages';
import { buffers, keepMine, load, save, setBuffers, takeTheirs } from '../../state/editor';
import { persisted } from '../../state/persisted';
import { original } from '../../state/repo';
import { text } from '../../state/text';
import { type Rows, rowsIn, showRows, splitLeft, splitRight } from './split';

/** How a file's changes are shown: in place, or beside it as it was. Every editor shows them alike. */
const [layout, setLayout] = persisted<'unified' | 'split'>('diff-layout', 'unified');

// The colours are theme.css's tokens, so none is written twice.
const colours = HighlightStyle.define([
  { tag: [t.keyword, t.modifier, t.controlKeyword, t.operatorKeyword], color: 'var(--syn-keyword)' },
  { tag: [t.string, t.special(t.string), t.regexp], color: 'var(--syn-string)' },
  { tag: [t.number, t.bool, t.null, t.atom], color: 'var(--syn-number)' },
  { tag: [t.comment, t.lineComment, t.blockComment], color: 'var(--dim)', fontStyle: 'italic' },
  { tag: [t.typeName, t.className, t.namespace], color: 'var(--syn-type)' },
  { tag: [t.function(t.variableName), t.function(t.propertyName)], color: 'var(--syn-function)' },
  { tag: [t.heading], fontWeight: '600' },
  { tag: [t.link, t.url], textDecoration: 'underline' },
  { tag: [t.meta, t.annotation], color: 'var(--syn-number)' },
  { tag: t.invalid, color: 'var(--failed)' },
]);

const look = EditorView.theme(
  {
    '&': { height: '100%', backgroundColor: 'transparent', color: 'var(--ink)' },
    '.cm-scroller': { fontFamily: 'var(--mono)' },
    '.cm-content': { caretColor: 'var(--ink)', padding: '16px 0 24px' },
    '.cm-cursor': { borderLeftColor: 'var(--ink)' },
    '.cm-gutters': { backgroundColor: 'transparent', border: 'none', color: 'var(--dim)' },
    '.cm-lineNumbers .cm-gutterElement': { padding: '0 14px 0 20px', minWidth: '56px' },
    '.cm-activeLine': { backgroundColor: 'var(--hover)' },
    '.cm-activeLineGutter': { backgroundColor: 'transparent', color: 'var(--ink)' },
    '&.cm-focused .cm-selectionBackground, .cm-selectionBackground, ::selection': {
      backgroundColor: 'color-mix(in srgb, var(--ink) 18%, transparent) !important',
    },
    '.cm-selectionMatch': { backgroundColor: 'var(--picked)' },
    '&.cm-focused': { outline: 'none' },
    '.cm-panels': {
      backgroundColor: 'var(--paper)',
      color: 'var(--ink)',
      borderTop: '1px solid var(--line)',
    },
    '.cm-searchMatch': { outline: '1px solid var(--working)' },
    // Since the last commit: added lines tinted, removed ones struck through.
    '.cm-changedLine': { backgroundColor: 'var(--hover)' },
    '.cm-changedText': { backgroundColor: 'transparent' },
    '.cm-deletedChunk': {
      backgroundColor: 'transparent',
      color: 'var(--dim)',
      textDecoration: 'line-through',
    },
    '.cm-deletedChunk .cm-deletedText': { backgroundColor: 'transparent' },
    '.cm-changeGutter': { width: '4px', paddingLeft: '0' },
    '.cm-changedLineGutter': { backgroundColor: 'var(--ok)' },
    '.cm-deletedLineGutter': { backgroundColor: 'var(--failed)' },
    // Side by side: what went tinted on the left, what came on the right.
    '.cm-split-added': { backgroundColor: 'var(--added)' },
    '.cm-split-removed': { backgroundColor: 'var(--removed)' },
    '.cm-split-room': { backgroundColor: 'var(--hover)' },
  },
  { dark: true },
);

const ext = (path: string) => path.split('/').pop()?.split('.').pop()?.toLowerCase() ?? '';

interface Parts {
  language: Compartment;
  changes: Compartment;
  size: Compartment;
}

/**
 * How big its text is, as the editor's own setting: changed, the editor measures its lines again.
 * Through the page's `--text` alone, the line numbers would stay where the old lines were.
 */
const sized = (scale: number) =>
  EditorView.theme({ '.cm-scroller': { fontSize: `${13 * scale}px`, lineHeight: `${22 * scale}px` } });

/** An editor as the others of its codespace know it. */
interface Peer {
  /** A file's text as it has it, if it has the file open. */
  textOf: (path: string) => string | undefined;
  /** Takes in what was typed in the same file in another editor. */
  follow: (path: string, changes: ChangeSet) => void;
}

/** The editors of one codespace, which keep a file open in more than one the same. */
export type Peers = Set<Peer>;

/** How a file's changes are shown: since `at`, where its branch began, or since the last commit. */
export interface Diff {
  at?: string;
  /** The branch `at` is on. */
  name?: string;
}

/** Marks a change that came from another editor, or from the disk: it is not passed on again. */
const passedOn = Annotation.define<boolean>();

export function createEditor(props: {
  /** The file shown, as an absolute path. Undefined when the tab shown isn't a file. */
  path: () => string | undefined;
  /** Changes when git does, so changes are marked again. */
  gitKey: () => string;
  /**
   * Whether the shown tab is the file's changes: since `at`, the commit its branch began at,
   * named `name`; or since the last commit, without them. Undefined, the file is just edited.
   */
  diff: () => Diff | undefined;
  /** Shows the file's changes since another commit instead, or, with undefined, opens the file. */
  onDiff: (diff: Diff | undefined) => void;
  onSaved: () => void;
  /** The codespace's other editors. */
  peers: Peers;
  /** Text of tabs on their way from another group, unsaved changes and all, by path. Taken once. */
  carried: Map<string, string>;
}) {
  let host!: HTMLDivElement;
  let view: EditorView | undefined;
  /** The file as it was, beside it, when changes are shown side by side. */
  let wasHost!: HTMLDivElement;
  let wasView: EditorView | undefined;
  /** Each open file as it was, or null where git has none. */
  const originals = new Map<string, string | null>();
  /** Whether each open file is not as it was, when last asked. */
  const [differs, setDiffers] = createStore<Record<string, boolean>>({});
  /** Each open file's editor state, and the parts of it that change later. */
  const states = new Map<string, EditorState>();
  const parts = new Map<string, Parts>();
  const [loading, setLoading] = createSignal(false);
  const saving = createAction((path: string, text: string) => save(path, text));
  let shown: string | undefined;

  /** Changes a file's editor: the one on screen, or the state kept for later. */
  const apply = (path: string, spec: TransactionSpec) => {
    if (view && shown === path) view.dispatch(spec);
    else {
      const state = states.get(path);
      if (state) states.set(path, state.update(spec).state);
    }
  };

  const extensionsFor = (path: string): Extension[] => {
    const part = { language: new Compartment(), changes: new Compartment(), size: new Compartment() };
    parts.set(path, part);
    return [
      lineNumbers(),
      highlightActiveLineGutter(),
      highlightSpecialChars(),
      history(),
      drawSelection(),
      indentOnInput(),
      bracketMatching(),
      highlightActiveLine(),
      highlightSelectionMatches(),
      syntaxHighlighting(colours),
      keymap.of([
        {
          key: 'Mod-s',
          preventDefault: true,
          run: (v) => {
            void saving.run(path, v.state.doc.toString()).then(() => props.onSaved());
            return true;
          },
        },
        ...defaultKeymap,
        ...historyKeymap,
        ...searchKeymap,
        indentWithTab,
      ]),
      look,
      part.language.of([]),
      part.changes.of([]),
      part.size.of(sized(text())),
    ];
  };

  /** Puts new text in a file's editor, keeping its history. Each editor is told for itself. */
  const replace = (path: string, text: string) => {
    const state = states.get(path);
    if (state)
      apply(path, {
        changes: { from: 0, to: state.doc.length, insert: text },
        annotations: passedOn.of(true),
      });
  };

  const self: Peer = {
    textOf: (path) => states.get(path)?.doc.toString(),
    follow: (path, changes) => {
      if (!states.has(path)) return;
      apply(path, { changes, annotations: [passedOn.of(true), Transaction.addToHistory.of(false)] });
    },
  };
  props.peers.add(self);
  onCleanup(() => props.peers.delete(self));

  /** The changes shown for a file: only the shown one's, when its tab is its changes. */
  const diffFor = (path: string) => (path === props.path() ? props.diff() : undefined);

  /** Marks the changes since the last commit, or since the branch began, against the file as it has it. */
  const markChanges = async (path: string) => {
    const diff = diffFor(path);
    const was = diff ? await original(path, diff.at).catch(() => null) : null;
    const part = parts.get(path);
    if (!part) return;
    originals.set(path, was);
    setDiffers(path, was !== null && was !== states.get(path)?.doc.toString());
    const marked =
      was === null
        ? []
        : layout() === 'split'
          ? splitRight(was, (rows) => shown === path && wasView?.dispatch({ effects: showRows.of(rows) }))
          : unifiedMergeView({
              original: was,
              mergeControls: false,
              highlightChanges: false,
              gutter: true,
              syntaxHighlightDeletions: true,
            });
    apply(path, { effects: part.changes.reconfigure(marked) });
    if (path === shown) showWas();
  };

  /** Puts the shown file as it was on the left, when changes are shown side by side. */
  const showWas = () => {
    const path = shown;
    const was = path ? originals.get(path) : null;
    if (!wasView || layout() !== 'split' || !path || was == null) return;
    const language = new Compartment();
    wasView.setState(
      EditorState.create({
        doc: was,
        extensions: [
          lineNumbers(),
          highlightSpecialChars(),
          syntaxHighlighting(colours),
          look,
          EditorState.readOnly.of(true),
          EditorView.editable.of(false),
          language.of([]),
          wasSize.of(sized(text())),
          splitLeft,
        ],
      }),
    );
    void languages[ext(path)]?.().then((support) => {
      if (shown === path) wasView?.dispatch({ effects: language.reconfigure(support) });
    });
    const state = states.get(path);
    const rows: Rows | undefined = state && rowsIn(state);
    if (rows) wasView.dispatch({ effects: showRows.of(rows) });
    if (view) wasView.scrollDOM.scrollTop = view.scrollDOM.scrollTop;
  };
  const wasSize = new Compartment();

  const open = async (path: string) => {
    let buffer = buffers[path];
    if (!buffer) {
      setLoading(true);
      try {
        buffer = await load(path);
      } finally {
        setLoading(false);
      }
    }
    if (buffer.content.kind !== 'text' || props.path() !== path) return;
    let state = states.get(path);
    if (!state) {
      // Brought from another group, or open in one already, it starts as it is there, with what
      // you haven't saved.
      const carried = props.carried.get(path);
      props.carried.delete(path);
      const there =
        carried ?? [...props.peers].map((peer) => peer.textOf(path)).find((text) => text !== undefined);
      state = EditorState.create({
        doc: there ?? buffer.disk,
        extensions: [extensionsFor(path), EditorState.readOnly.of(buffer.content.truncated)],
      });
      states.set(path, state);
      void languages[ext(path)]?.().then((support) => {
        const part = parts.get(path);
        if (part) apply(path, { effects: part.language.reconfigure(support) });
      });
      void markChanges(path);
    }
    if (!view) return;
    shown = path;
    view.setState(states.get(path) ?? state);
    view.focus();
    showWas();
  };

  onMount(() => {
    view = new EditorView({
      parent: host,
      dispatchTransactions(transactions, v) {
        v.update(transactions);
        if (!shown) return;
        const path = shown;
        states.set(path, v.state);
        if (transactions.some((tr) => tr.docChanged) && buffers[path])
          setBuffers(path, 'dirty', v.state.doc.toString() !== buffers[path].disk);
        // What you typed goes to the other editors that have the file.
        for (const tr of transactions) {
          if (!tr.docChanged || tr.annotation(passedOn)) continue;
          for (const peer of props.peers) if (peer !== self) peer.follow(path, tr.changes);
        }
      },
    });
    onCleanup(() => view?.destroy());
    wasView = new EditorView({ parent: wasHost });
    onCleanup(() => wasView?.destroy());
    // Side by side, the two scroll as one.
    const follow = (from: EditorView, to: EditorView) =>
      from.scrollDOM.addEventListener('scroll', () => {
        if (Math.abs(to.scrollDOM.scrollTop - from.scrollDOM.scrollTop) > 1)
          to.scrollDOM.scrollTop = from.scrollDOM.scrollTop;
      });
    follow(view, wasView);
    follow(wasView, view);
    const first = props.path();
    if (first) void open(first);
  });

  createEffect(
    on(
      () => props.path(),
      (path) => {
        if (path && view) void open(path);
        if (!path) shown = undefined;
      },
      { defer: true },
    ),
  );

  // Text got bigger or smaller: every open file's editor takes the new size.
  createEffect(
    on(
      text,
      (scale) => {
        for (const [path, part] of parts) apply(path, { effects: part.size.reconfigure(sized(scale)) });
        wasView?.dispatch({ effects: wasSize.reconfigure(sized(scale)) });
      },
      { defer: true },
    ),
  );

  // A file is marked against another commit than before.
  createEffect(
    on(
      () => {
        const path = props.path();
        const diff = props.diff();
        return path && `${path}\n${diff ? (diff.at ?? 'last') : 'none'}`;
      },
      () => {
        const path = props.path();
        if (path && states.has(path)) void markChanges(path);
      },
      { defer: true },
    ),
  );

  // Changes are shown the other way: every open file is marked again.
  createEffect(
    on(
      layout,
      () => {
        for (const path of states.keys()) void markChanges(path);
      },
      { defer: true },
    ),
  );

  // Git moved on, or a file was saved: mark changes against the commit again.
  createEffect(
    on(
      () => props.gitKey(),
      () => {
        for (const path of states.keys()) void markChanges(path);
      },
      { defer: true },
    ),
  );

  const buffer = () => {
    const path = props.path();
    return path ? buffers[path] : undefined;
  };
  const kind = () => buffer()?.content.kind;
  const diff = () => props.diff();
  /** Whether the shown file is not as it was, so how its changes are shown can be picked. */
  const showsChanges = () => {
    const path = props.path();
    return path !== undefined && kind() === 'text' && diff() !== undefined;
  };
  const truncated = () => {
    const content = buffer()?.content;
    return content?.kind === 'text' && content.truncated;
  };

  return {
    replace,
    /** A file's text as it has it, if it has the file open. */
    textOf: self.textOf,
    /** A closed file lets go of its editor. */
    drop: (path: string) => {
      states.delete(path);
      parts.delete(path);
    },
    view: (
      <div class="editor" hidden={props.path() === undefined}>
        <Show when={buffer()?.changedOnDisk != null}>
          <div class="editor-note" role="alert">
            <span>This file changed on disk while yours had unsaved changes.</span>
            <button
              type="button"
              class="button"
              onClick={() => {
                const path = props.path();
                const text = path ? takeTheirs(path) : undefined;
                if (path && text !== undefined) replace(path, text);
              }}
            >
              Take the new one
            </button>
            <button
              type="button"
              class="button"
              onClick={() => {
                const path = props.path();
                if (path) keepMine(path);
              }}
            >
              Keep mine
            </button>
          </div>
        </Show>
        <Show when={showsChanges()}>
          <div class="editor-bar">
            <Show
              when={diff()?.name}
              fallback={
                <span class="dim">
                  {differs[props.path() ?? '']
                    ? 'Changes since the last commit'
                    : 'No changes since the last commit'}
                </span>
              }
            >
              {(name) => (
                <span>
                  <span class="dim">Changes since this branch left </span>
                  {name()}
                  <button type="button" class="link editor-bar-back" onClick={() => props.onDiff({})}>
                    since the last commit instead
                  </button>
                </span>
              )}
            </Show>
            <span class="top-gap" />
            <fieldset class="editor-layout" aria-label="How changes are shown">
              <button
                type="button"
                aria-pressed={layout() === 'unified'}
                onClick={() => setLayout('unified')}
              >
                Unified
              </button>
              <button type="button" aria-pressed={layout() === 'split'} onClick={() => setLayout('split')}>
                Split
              </button>
            </fieldset>
            <button
              type="button"
              class="quiet"
              title="The file itself, in a tab of its own"
              onClick={() => props.onDiff(undefined)}
            >
              Edit file
            </button>
          </div>
        </Show>
        <Show when={saving.error()}>
          {(error) => (
            <div class="editor-note note-failed" role="alert">
              Couldn't save: {error()}
            </div>
          )}
        </Show>
        <Show when={truncated()}>
          <div class="editor-note">This file is too long to edit here. The start of it is shown.</div>
        </Show>
        <Show when={kind() === 'binary'}>
          <p class="editor-empty">Not a text file.</p>
        </Show>
        <Show when={kind() === 'missing'}>
          <p class="editor-empty">This file is not there any more.</p>
        </Show>
        <Show when={loading()}>
          <p class="editor-empty">Opening</p>
        </Show>
        <div class="editor-sides" data-hidden={kind() !== 'text'}>
          <div
            class="editor-host editor-was"
            ref={wasHost}
            hidden={!(layout() === 'split' && showsChanges())}
          />
          <div class="editor-host" ref={host} />
        </div>
      </div>
    ),
  };
}

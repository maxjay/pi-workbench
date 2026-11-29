// A file's changes side by side: what it was on the left, read only, and the file on the right,
// each with its changed lines tinted. Where one side has more lines than the other, the other
// is given room, so the lines that are the same stay level and the two scroll as one.

import { Chunk } from '@codemirror/merge';
import {
  type EditorState,
  type Extension,
  Facet,
  type Range,
  StateEffect,
  StateField,
  Text,
} from '@codemirror/state';
import { Decoration, type DecorationSet, EditorView, WidgetType } from '@codemirror/view';

/** What changed, and how many lines each change has on each side. */
export interface Rows {
  chunks: readonly Chunk[];
  a: number[];
  b: number[];
}

const linesIn = (doc: Text, from: number, to: number, end: number) =>
  to > from ? doc.lineAt(end).number - doc.lineAt(from).number + 1 : 0;

function rowsOf(a: Text, b: Text, chunks: readonly Chunk[]): Rows {
  return {
    chunks,
    a: chunks.map((c) => linesIn(a, c.fromA, c.toA, c.endA)),
    b: chunks.map((c) => linesIn(b, c.fromB, c.toB, c.endB)),
  };
}

/** Room for lines the other side has and this one does not. */
class Room extends WidgetType {
  constructor(readonly lines: number) {
    super();
  }
  eq(other: Room) {
    return other.lines === this.lines;
  }
  // In lines of the editor's own height, so it stays right when the text is made bigger.
  toDOM() {
    const room = document.createElement('div');
    room.className = 'cm-split-room';
    room.style.height = `${this.lines}lh`;
    return room;
  }
  updateDOM(room: HTMLElement) {
    room.style.height = `${this.lines}lh`;
    return true;
  }
}

const tint = {
  a: Decoration.line({ class: 'cm-split-removed' }),
  b: Decoration.line({ class: 'cm-split-added' }),
};

/** One side's changed lines tinted, and room where the other side has more. */
function decorate(doc: Text, rows: Rows, side: 'a' | 'b'): DecorationSet {
  const out: Range<Decoration>[] = [];
  rows.chunks.forEach((chunk, i) => {
    const [from, end] = side === 'a' ? [chunk.fromA, chunk.endA] : [chunk.fromB, chunk.endB];
    const mine = rows[side][i];
    const theirs = rows[side === 'a' ? 'b' : 'a'][i];
    const first = doc.lineAt(Math.min(from, doc.length)).number;
    for (let n = 0; n < mine; n++) {
      const line = doc.line(first + n);
      out.push(tint[side].range(line.from));
    }
    if (theirs <= mine) return;
    const at = Math.min(mine ? end : from, doc.length);
    // Before the line the change comes at, or after the last line it has.
    const before = !mine && at === doc.lineAt(at).from;
    out.push(
      Decoration.widget({ widget: new Room(theirs - mine), block: true, side: before ? -1 : 1 }).range(at),
    );
  });
  return Decoration.set(out, true);
}

/** The file as it was, for the right side to be compared with. */
const was = Facet.define<Text, Text | null>({ combine: (all) => all[0] ?? null });

const right = StateField.define<{ rows: Rows; marks: DecorationSet }>({
  create(state) {
    const a = state.facet(was);
    const rows = rowsOf(a ?? Text.empty, state.doc, a ? Chunk.build(a, state.doc) : []);
    return { rows, marks: decorate(state.doc, rows, 'b') };
  },
  update(value, tr) {
    const a = tr.state.facet(was);
    if (!a || !tr.docChanged) return value;
    const chunks = Chunk.updateB(value.rows.chunks, a, tr.state.doc, tr.changes);
    const rows = rowsOf(a, tr.state.doc, chunks);
    return { rows, marks: decorate(tr.state.doc, rows, 'b') };
  },
  provide: (field) => EditorView.decorations.from(field, (value) => value.marks),
});

/** The right side: the file, compared with `original`. `onRows` hears each time what changed does. */
export function splitRight(original: string, onRows: (rows: Rows) => void): Extension {
  return [
    was.of(Text.of(original.split(/\r\n?|\n/))),
    right,
    EditorView.updateListener.of((update) => {
      const rows = update.state.field(right, false)?.rows;
      if (rows && rows !== update.startState.field(right, false)?.rows) onRows(rows);
    }),
  ];
}

/** What changed in a file on the right side, if it is one. */
export const rowsIn = (state: EditorState) => state.field(right, false)?.rows;

/** Tells the left side what changed. */
export const showRows = StateEffect.define<Rows>();

/** The left side: the file as it was, marked as `showRows` tells it. */
export const splitLeft = StateField.define<DecorationSet>({
  create: () => Decoration.none,
  update(marks, tr) {
    for (const effect of tr.effects)
      if (effect.is(showRows)) return decorate(tr.state.doc, effect.value, 'a');
    return marks;
  },
  provide: (field) => EditorView.decorations.from(field),
});

// What each open codespace's tab is showing: which list is on the left,
// which folders are open in the tree, and the middle: groups of tabs, split
// side by side or one above the other as many times as you like. Kept while
// the app runs. How wide the frames are is kept for good, for every codespace.
//
// A middle tab is a file's absolute path, which always starts with `/`.

import { createSignal } from 'solid-js';
import { createStore, reconcile, unwrap } from 'solid-js/store';
import { persisted } from '../../state/persisted';

type Left = 'files' | 'changes';

/** Tabs, one of them shown. */
export interface Group {
  kind: 'group';
  id: string;
  tabs: string[];
  current: string | undefined;
}

/** Groups or splits side by side (`row`) or one above the other (`column`), each with its share of the room. */
export interface Split {
  kind: 'split';
  id: string;
  dir: 'row' | 'column';
  parts: Pane[];
  /** Each part's share, adding up to 1. */
  sizes: number[];
}

export type Pane = Group | Split;

interface CodespaceUi {
  left: Left;
  /** Folders open in the tree, as paths relative to the codespace. */
  expanded: string[];
  layout: Pane;
  /** The group a file opens in: the one last used. */
  focused: string;
  /** The conversation with the agent that is shown. Undefined for a new one. */
  conversation: string | undefined;
}

const [uis, setUis] = createStore<Record<string, CodespaceUi>>({});

let made = 0;
const fresh = (kind: string) => `${kind}${++made}`;
const group = (tabs: string[] = []): Group => ({ kind: 'group', id: fresh('g'), tabs, current: tabs[0] });

export function uiOf(id: string): CodespaceUi {
  if (!uis[id]) {
    const first = group();
    setUis(id, { left: 'files', expanded: [], layout: first, focused: first.id, conversation: undefined });
  }
  return uis[id];
}

/** Every group, in order. */
export const groupsOf = (pane: Pane): Group[] =>
  pane.kind === 'group' ? [pane] : pane.parts.flatMap(groupsOf);

/** Every tab open in any group, once each. */
export const allTabs = (pane: Pane) => [...new Set(groupsOf(pane).flatMap((g) => g.tabs))];

/** The split a pane is in, and where. */
function parentOf(pane: Pane, id: string): { split: Split; at: number } | undefined {
  if (pane.kind === 'group') return undefined;
  const at = pane.parts.findIndex((part) => part.id === id);
  if (at >= 0) return { split: pane, at };
  for (const part of pane.parts) {
    const found = parentOf(part, id);
    if (found) return found;
  }
  return undefined;
}

/**
 * Changes a codespace's middle: `change` gets a copy of it to change as it likes. Merged back by
 * id, so a group that stays where it was stays the same on screen.
 */
function reshape(id: string, change: (ui: { layout: Pane; focused: string }) => void) {
  const ui = uiOf(id);
  const copy = structuredClone({ layout: unwrap(ui.layout), focused: ui.focused });
  change(copy);
  setUis(id, 'layout', reconcile(copy.layout, { key: 'id', merge: true }));
  setUis(id, 'focused', copy.focused);
}

/** The group a file opens in. */
const target = (layout: Pane, wanted: string) => {
  const all = groupsOf(layout);
  return all.find((g) => g.id === wanted) ?? all[0];
};

export const isFile = (tab: string) => tab.startsWith('/');

/**
 * A tab that shows a file's changes, beside the tab that is the file: since the last commit,
 * or since `at`, the commit branch `name` began at.
 */
export interface DiffTab {
  path: string;
  at?: string;
  name?: string;
}

const DIFF = 'diff:';

/** The tab for a file's changes. */
export const diffTab = (diff: DiffTab) =>
  DIFF + JSON.stringify([diff.path, diff.at ?? null, diff.name ?? null]);

/** The changes a tab shows, if it shows a file's changes. */
export function diffOf(tab: string): DiffTab | undefined {
  if (!tab.startsWith(DIFF)) return undefined;
  try {
    const [path, at, name] = JSON.parse(tab.slice(DIFF.length));
    return typeof path === 'string' ? { path, at: at ?? undefined, name: name ?? undefined } : undefined;
  } catch {
    return undefined;
  }
}

/** The file a tab shows, itself or its changes. */
export const pathOf = (tab: string) => (isFile(tab) ? tab : diffOf(tab)?.path);

/** A folder's path with the home folder as `~`. */
export const shortPath = (path: string) => path.replace(/^\/home\/[^/]+/, '~');

/** The last part of a path. */
export const nameOf = (path: string) => path.split('/').pop() ?? path;

/** What a middle tab is called on its tab. */
export const labelOf = (tab: string) => {
  const diff = diffOf(tab);
  return diff ? `${nameOf(diff.path)} (changes)` : nameOf(tab);
};

export function setLeft(id: string, left: Left) {
  setUis(id, 'left', left);
}

export function toggleFolder(id: string, folder: string) {
  const open = uiOf(id).expanded;
  setUis(id, 'expanded', open.includes(folder) ? open.filter((f) => f !== folder) : [...open, folder]);
}

/** Makes a group the one files open in. */
export function focus(id: string, groupId: string) {
  if (uiOf(id).focused !== groupId) setUis(id, 'focused', groupId);
}

/** Opens a tab in a group, the one last used unless one is named, or goes to it if it is open there. */
export function openTab(id: string, tab: string, groupId?: string) {
  reshape(id, (ui) => {
    const g = target(ui.layout, groupId ?? ui.focused);
    if (!g.tabs.includes(tab)) g.tabs.push(tab);
    g.current = tab;
    ui.focused = g.id;
  });
}

/** Takes a tab out of a group. A group left with none goes, and its room goes to the one beside it. */
function takeOut(ui: { layout: Pane; focused: string }, groupId: string, tab: string) {
  const g = groupsOf(ui.layout).find((one) => one.id === groupId);
  const at = g?.tabs.indexOf(tab) ?? -1;
  if (!g || at < 0) return;
  g.tabs.splice(at, 1);
  if (g.current === tab) g.current = g.tabs[Math.min(at, g.tabs.length - 1)];
  if (g.tabs.length > 0) return;
  const found = parentOf(ui.layout, g.id);
  if (!found) return;
  const { split } = found;
  split.parts.splice(found.at, 1);
  const [room] = split.sizes.splice(found.at, 1);
  split.sizes[Math.min(found.at, split.sizes.length - 1)] += room;
  // Files go on opening beside where it was: in what took its room.
  if (ui.focused === g.id)
    ui.focused = groupsOf(split.parts[Math.min(found.at, split.parts.length - 1)])[0].id;
  // A split of one is just that one.
  if (split.parts.length === 1) {
    const only = split.parts[0];
    const above = parentOf(ui.layout, split.id);
    if (above) above.split.parts[above.at] = only;
    else ui.layout = only;
  }
}

/** Where on a group a tab is dropped: an edge splits it there, the middle puts the tab in it. */
export type Edge = 'left' | 'right' | 'top' | 'bottom' | 'middle';

/** Puts a tab in a new group on an edge of a group. */
function splitAt(
  ui: { layout: Pane; focused: string },
  groupId: string,
  edge: Exclude<Edge, 'middle'>,
  tab: string,
) {
  const dir: Split['dir'] = edge === 'left' || edge === 'right' ? 'row' : 'column';
  const before = edge === 'left' || edge === 'top';
  const beside = group([tab]);
  const found = parentOf(ui.layout, groupId);
  if (found && found.split.dir === dir) {
    // In the same row or column: they share its room.
    const { split, at } = found;
    const half = split.sizes[at] / 2;
    split.sizes[at] = half;
    split.parts.splice(before ? at : at + 1, 0, beside);
    split.sizes.splice(before ? at : at + 1, 0, half);
  } else {
    const g = groupsOf(ui.layout).find((one) => one.id === groupId);
    if (!g) return;
    const parts = before ? [beside, g] : [g, beside];
    const wrap: Split = { kind: 'split', id: fresh('s'), dir, parts, sizes: [0.5, 0.5] };
    if (found) found.split.parts[found.at] = wrap;
    else ui.layout = wrap;
  }
  ui.focused = beside.id;
}

/** Closes a tab. A group left with none goes, and its room goes to the one beside it. */
export function closeTab(id: string, groupId: string, tab: string) {
  reshape(id, (ui) => takeOut(ui, groupId, tab));
}

/**
 * Moves a tab from one group to another, or to an edge of one, which splits it there. A group it
 * leaves with nothing goes: that is how a split is undone. A group's only tab dropped on that
 * group stays where it is.
 */
export function moveTab(id: string, from: string, tab: string, to: string, edge: Edge) {
  if (
    from === to &&
    (edge === 'middle' || groupsOf(uiOf(id).layout).find((g) => g.id === from)?.tabs.length === 1)
  )
    return;
  reshape(id, (ui) => {
    // In the group it goes to already, it is just shown there.
    const there = groupsOf(ui.layout).find((g) => g.id === to);
    if (!there) return;
    if (edge === 'middle' && there.tabs.includes(tab)) {
      takeOut(ui, from, tab);
      there.current = tab;
      ui.focused = there.id;
      return;
    }
    takeOut(ui, from, tab);
    if (edge === 'middle') {
      there.tabs.push(tab);
      there.current = tab;
      ui.focused = there.id;
    } else splitAt(ui, to, edge, tab);
  });
}

/** Sets the shares of a split's parts. */
export function resizeSplit(id: string, splitId: string, sizes: number[]) {
  reshape(id, (ui) => {
    const find = (pane: Pane): Split | undefined =>
      pane.kind === 'group' ? undefined : pane.id === splitId ? pane : pane.parts.map(find).find(Boolean);
    const split = find(ui.layout);
    if (split) split.sizes = sizes;
  });
}

export function setConversation(id: string, conversation: string | undefined) {
  // Home sets this for a scratchpad before its tab has ever been shown.
  uiOf(id);
  setUis(id, 'conversation', conversation);
}

/** How wide the list and the agent are, and how tall the terminals, in px. */
const FRAMES = { left: 320, chat: 400, terms: 220 };
type Frames = typeof FRAMES;
const [kept, keep] = persisted<Frames>('frames', FRAMES);
const [frames, setFrames] = createSignal<Frames>(kept());

export { frames };

/** Sets one frame's size while it is dragged. */
export const setFrame = (frame: keyof Frames, px: number) =>
  setFrames({ ...frames(), [frame]: Math.round(px) });
/** Keeps the sizes, when a drag ends. */
export const keepFrames = () => keep(frames());
/** Puts a frame back as it was at first. */
export function resetFrame(frame: keyof Frames) {
  setFrame(frame, FRAMES[frame]);
  keepFrames();
}

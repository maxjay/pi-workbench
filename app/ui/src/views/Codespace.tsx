// A codespace's tab. On the left a list: Files or Changes. In the middle what
// you opened, in groups of tabs split side by side or one above the other,
// with the terminals under them. On the right the agent. While nothing is open
// in the middle, the agent has the middle. Each line between them is dragged.
// A tab dragged to the edge of a group splits it there; dragged into a group
// it moves there, and a group it leaves empty goes.
//
// A codespace is one repo, or a folder that holds several: each a folder
// inside it, a worktree of one of your clones on a branch of its own. Changes
// then lists each repo by itself, and Add repo puts one more in.

import {
  createEffect,
  createMemo,
  createResource,
  createRoot,
  createSignal,
  For,
  type JSX,
  Match,
  on,
  onCleanup,
  onMount,
  Show,
  Switch,
} from 'solid-js';
import { createAction } from '../components/action';
import { Divider } from '../components/Divider';
import { openPalette } from '../components/Palette';
import { ask, onEvent } from '../daemon';
import type { CodespaceView } from '../protocol/CodespaceView';
import type { GitFile } from '../protocol/GitFile';
import type { GitMark } from '../protocol/GitMark';
import { codespaceById, forget } from '../state/codespaces';
import { buffers, checkDisk, forgetBuffer } from '../state/editor';
import { allFiles, readFolders, refreshGit, refreshRepo, repos } from '../state/repo';
import { active, codespaceOf } from '../state/tabs';
import { unwatch, watch } from '../state/watch';
import { Chat } from './codespace/Chat';
import { createEditor, type Peers } from './codespace/Editor';
import { Terminals } from './codespace/Terminals';
import { marks, Tree } from './codespace/Tree';
import {
  allTabs,
  closeTab,
  diffOf,
  diffTab,
  type Edge,
  focus,
  frames,
  type Group,
  groupsOf,
  keepFrames,
  labelOf,
  moveTab,
  nameOf,
  openTab,
  type Pane,
  pathOf,
  resetFrame,
  resizeSplit,
  setConversation,
  setFrame,
  setLeft,
  shortPath,
  toggleFolder,
  uiOf,
} from './codespace/ui';

export function CodespacePage(props: { id: string }) {
  return (
    // Not keyed: the list is asked again when a codespace is named, and what is open in this
    // one stays as it is then.
    <Show when={codespaceById(props.id)}>
      {(view) => (
        <Show when={view().exists} fallback={<Missing view={view()} />}>
          <Page view={view()} />
        </Show>
      )}
    </Show>
  );
}

function Missing(props: { view: CodespaceView }) {
  return (
    <div class="gone">
      <h1>{props.view.codespace.name} is not there any more</h1>
      <p class="dim">{props.view.codespace.path}</p>
      <p>The folder was moved or deleted.</p>
      <button type="button" class="button" onClick={() => void forget(props.view.codespace.id)}>
        Take it off the list
      </button>
    </div>
  );
}

function Page(props: { view: CodespaceView }) {
  const id = props.view.codespace.id;
  const root = props.view.codespace.path;
  const ui = () => uiOf(id);
  const repo = () => repos[root];
  /** The codespace's own folder, as last read. */
  const top = () => repo()?.folders[''];
  const absolute = (relative: string) => `${root}/${relative}`;
  const relative = (path: string) => path.slice(root.length + 1);

  // A codespace that is not a repo itself takes repos: the folders directly inside it that
  // are one. They are looked for again whenever the folders in it change.
  const takes = props.view.branch === null;
  const [inside] = createResource(
    () => (takes ? `in:${top()?.folders.join('/') ?? ''}` : undefined),
    async () => (await ask({ method: 'codespace.repos', params: { dir: root } }, 'folders')).folders,
  );
  /** Where git is asked: each repo inside, or the codespace's own folder. */
  const parts = createMemo(() => {
    const found = inside.latest ?? [];
    return found.length > 0
      ? found.map((repo) => ({ name: repo.name, path: repo.path }))
      : [{ name: '', path: root }];
  });
  const refresh = () => {
    for (const part of parts()) if (part.name) void refreshGit(part.path);
    return refreshRepo(root, ui().expanded);
  };

  const adding = createAction(async (clone: string) => {
    await ask({ method: 'codespace.add', params: { dir: root, clone } }, 'done');
    await refresh();
  });
  /** Lists your clones, to pick the one to put in. */
  const pickRepo = createAction(async () => {
    const { dir, folders } = await ask({ method: 'repos.list' }, 'folders');
    const here = new Set(parts().map((part) => part.name));
    openPalette(
      folders
        .filter((clone) => !here.has(clone.name))
        .map((clone) => ({
          group: 'Repo',
          title: clone.name,
          detail: shortPath(clone.path),
          run: () => void adding.run(clone.path),
        })),
      `Add a repo from ${shortPath(dir)}`,
    );
  });

  /** A group by its id, while it is there. */
  const groupById = (groupId: string) => groupsOf(ui().layout).find((g) => g.id === groupId);
  /** The file a group shows, when the tab it shows is a file. */
  const fileOf = (groupId: string) => {
    const tab = groupById(groupId)?.current;
    return tab ? pathOf(tab) : undefined;
  };
  /** The file shown in the group files open in: the one the lists mark. */
  const file = () => fileOf(ui().focused);
  /** Each changed file by its path in the codespace, in whichever repo it is. */
  const changed = createMemo(() => {
    const all = new Map<string, GitMark>();
    for (const part of parts())
      for (const f of [...(repos[part.path]?.git?.staged ?? []), ...(repos[part.path]?.git?.files ?? [])])
        all.set(part.name ? `${part.name}/${f.path}` : f.path, f.mark);
    return all;
  });

  /** Opens a file to edit. Its changes open in a tab of their own, from the changes list. */
  const openFile = (path: string) => openTab(id, path);
  /** Whether a group has another tab than `tab` for the same file. */
  const keeps = (groupId: string, tab: string) =>
    groupById(groupId)?.tabs.some((other) => other !== tab && pathOf(other) === pathOf(tab)) ?? false;

  // Each group has an editor of its own, kept by the group's id and not by where it is: a group
  // that moves, when the one beside it closes or it is split, keeps its editor and what is in it.
  const peers: Peers = new Set();
  /** A moved tab's text, unsaved changes and all, until the group it goes to has it. */
  const carried = new Map<string, string>();
  const editors = new Map<string, { editor: ReturnType<typeof createEditor>; dispose: () => void }>();
  const editorOf = (groupId: string) => {
    let made = editors.get(groupId);
    if (!made) {
      made = createRoot((dispose) => ({
        editor: createEditor({
          path: () => fileOf(groupId),
          gitKey: () => JSON.stringify(parts().map((part) => repos[part.path]?.git?.summary ?? null)),
          diff: () => {
            const tab = groupById(groupId)?.current;
            return tab ? diffOf(tab) : undefined;
          },
          onDiff: (next) => {
            const tab = groupById(groupId)?.current;
            const shown = tab && diffOf(tab);
            if (!tab || !shown) return;
            if (!next) return openTab(id, shown.path, groupId);
            // The same file's changes since another commit take this tab's place.
            openTab(id, diffTab({ ...next, path: shown.path }), groupId);
            closeTab(id, groupId, tab);
          },
          onSaved: () => void refresh(),
          peers,
          carried,
        }),
        dispose,
      }));
      editors.set(groupId, made);
    }
    return made.editor;
  };
  // A group that is gone lets go of its editor.
  createEffect(() => {
    const there = new Set(groupsOf(ui().layout).map((g) => g.id));
    for (const [groupId, made] of editors)
      if (!there.has(groupId)) {
        made.dispose();
        editors.delete(groupId);
      }
  });
  onCleanup(() => {
    for (const made of editors.values()) made.dispose();
  });

  const close = (groupId: string, tab: string) => {
    const path = pathOf(tab);
    const kept = keeps(groupId, tab);
    closeTab(id, groupId, tab);
    if (!path) return;
    // The file, or its changes, still has a tab here: its text stays.
    if (!kept) editors.get(groupId)?.editor.drop(path);
    // Open in no group any more, nothing is kept of it.
    if (!allTabs(ui().layout).some((other) => pathOf(other) === path)) forgetBuffer(path);
  };

  /** Opens a folder in the tree and reads it at once, or shuts it. */
  const toggle = (folder: string) => {
    toggleFolder(id, folder);
    if (ui().expanded.includes(folder)) void readFolders(root, [folder]);
  };

  // Ctrl P asks for every file only now: in a large repository that is a long list.
  const onKey = async (e: KeyboardEvent) => {
    if (!(e.ctrlKey || e.metaKey) || e.key !== 'p') return;
    e.preventDefault();
    const { files, truncated } = await allFiles(root);
    openPalette(
      files.map((path) => ({
        group: 'Files',
        title: nameOf(path),
        detail: path,
        run: () => openFile(absolute(path)),
      })),
      truncated ? `Find a file (the first ${files.length.toLocaleString('en-US')})` : 'Find a file',
    );
  };

  onMount(() => {
    window.addEventListener('keydown', onKey);
    onCleanup(() => window.removeEventListener('keydown', onKey));
  });

  /** Whether this codespace's tab is the one shown. */
  const shown = () => codespaceOf(active()) === id;
  /** The files open in its editor. */
  const openFiles = () => [...new Set(allTabs(ui().layout).flatMap((tab) => pathOf(tab) ?? []))];
  /** Puts what is on disk in each open file that changed there and holds nothing unsaved. */
  const takeFromDisk = async (paths: string[]) => {
    const fresh = await checkDisk(paths).catch(() => new Map<string, string>());
    for (const [path, text] of fresh) for (const made of editors.values()) made.editor.replace(path, text);
  };

  // Shown, it is read once, then again only where wbd says something changed on disk. What
  // changed while another tab was shown is read when this one is shown again.
  createEffect(
    on(shown, (now) => {
      if (!now) return;
      void refresh();
      void takeFromDisk(openFiles());
    }),
  );
  /** What wbd watches while this codespace is shown. Its repos are known first, or it would be watched twice. */
  const watched = createMemo(() => {
    if (takes && (inside.state === 'unresolved' || inside.state === 'pending')) return undefined;
    return {
      dir: root,
      repos: parts().map((part) => part.path),
      folders: [root, ...ui().expanded.map(absolute)],
      files: openFiles(),
    };
  });
  createEffect(() => {
    const now = watched();
    if (shown() && now) watch(id, now);
    else unwatch(id);
  });
  onCleanup(() => unwatch(id));
  onCleanup(
    onEvent((event) => {
      if (event.event !== 'changed' || !shown()) return;
      const inHere = (dir: string) =>
        dir === root ? [''] : dir.startsWith(`${root}/`) ? [relative(dir)] : [];
      const folders = event.folders.flatMap(inHere);
      if (folders.length > 0) void readFolders(root, folders);
      for (const repo of event.repos) void refreshGit(repo);
      if (event.files.length > 0) void takeFromDisk(event.files);
    }),
  );

  /** A frame's size when a drag began. */
  let from = 0;
  const chatAside = () => allTabs(ui().layout).length > 0;

  /** The tab being dragged, and the group it is from. */
  const [dragging, setDragging] = createSignal<{ from: string; tab: string }>();

  /** Drops the dragged tab on a group, in the middle or on an edge. */
  const drop = (to: string, edge: Edge) => {
    const moving = dragging();
    setDragging();
    if (!moving) return;
    const { from, tab } = moving;
    const path = pathOf(tab);
    // Its text goes with it, unless the group it goes to has the file open already.
    const text = path && editors.get(from)?.editor.textOf(path);
    if (path && text !== undefined && editors.get(to)?.editor.textOf(path) === undefined) {
      carried.set(path, text);
      setTimeout(() => carried.delete(path), 2000);
    }
    const kept = keeps(from, tab);
    moveTab(id, from, tab, to, edge);
    // The group it left, if it is still there and has no other tab for the file, lets go of it.
    const left = groupById(from);
    if (path && left && !kept && !left.tabs.includes(tab)) editors.get(from)?.editor.drop(path);
  };

  /** Where on a group's box the pointer is: near an edge, or in the middle. Its strip is the middle. */
  const edgeAt = (box: HTMLElement, strip: number, e: DragEvent): Edge => {
    const r = box.getBoundingClientRect();
    const y0 = r.top + strip;
    if (e.clientY < y0) return 'middle';
    const x = (e.clientX - r.left) / r.width;
    const y = (e.clientY - y0) / (r.bottom - y0);
    const near = Math.min(x, 1 - x, y, 1 - y);
    if (near > 0.25) return 'middle';
    if (near === x) return 'left';
    if (near === 1 - x) return 'right';
    return near === y ? 'top' : 'bottom';
  };

  /** A group of tabs: its strip, and what its tab shown is. */
  const GroupView = (props: { group: Group }) => {
    const g = () => props.group;
    const editor = editorOf(g().id);
    let box!: HTMLDivElement;
    let strip: HTMLDivElement | undefined;
    const [edge, setEdge] = createSignal<Edge>();
    return (
      <div
        class="group"
        ref={box}
        data-focused={ui().focused === g().id && groupsOf(ui().layout).length > 1}
        onPointerDown={() => focus(id, g().id)}
      >
        <Show when={g().tabs.length > 0}>
          <div class="bar strip" ref={strip}>
            <For each={g().tabs}>
              {(tab) => (
                // biome-ignore lint/a11y/noStaticElementInteractions: dragging a tab is for the pointer; its buttons are what the keyboard uses
                <span
                  class="strip-tab strip-tab-closable"
                  data-current={g().current === tab}
                  draggable="true"
                  onDragStart={(e) => {
                    e.dataTransfer?.setData('text/plain', tab);
                    if (e.dataTransfer) e.dataTransfer.effectAllowed = 'move';
                    // Once the drag has its picture: the drop places show from then on.
                    requestAnimationFrame(() => setDragging({ from: g().id, tab }));
                  }}
                  onDragEnd={() => setDragging()}
                >
                  <button
                    type="button"
                    class="strip-open"
                    title={pathOf(tab)}
                    onClick={() => openTab(id, tab, g().id)}
                  >
                    {labelOf(tab)}
                    <Show when={buffers[pathOf(tab) ?? '']?.dirty}>
                      <span role="img" aria-label="Not saved">
                        {' '}
                        •
                      </span>
                    </Show>
                  </button>
                  <button
                    type="button"
                    class="strip-close"
                    aria-label={`Close ${labelOf(tab)}`}
                    onClick={() => close(g().id, tab)}
                  >
                    ×
                  </button>
                </span>
              )}
            </For>
          </div>
        </Show>
        {/* While a tab is dragged, the group shows where it would go. */}
        <Show when={dragging()}>
          {/* biome-ignore lint/a11y/noStaticElementInteractions: only a dragged tab is dropped here */}
          <div
            class="drop"
            onDragOver={(e) => {
              e.preventDefault();
              if (e.dataTransfer) e.dataTransfer.dropEffect = 'move';
              setEdge(edgeAt(box, strip?.offsetHeight ?? 0, e));
            }}
            onDragLeave={() => setEdge()}
            onDrop={(e) => {
              e.preventDefault();
              const at = edgeAt(box, strip?.offsetHeight ?? 0, e);
              setEdge();
              drop(g().id, at);
            }}
          >
            <Show when={edge()}>{(at) => <div class="drop-zone" data-edge={at()} />}</Show>
          </div>
        </Show>
        {editor.view}
      </div>
    );
  };

  /** Groups and the splits between them, as deep as they go. */
  const PaneView = (props: { pane: Pane }): JSX.Element => (
    <Switch>
      {/* Keyed: a pane that turns from a group into a split, or back, starts again as what it is now. */}
      <Match when={props.pane.kind === 'group' && props.pane} keyed>
        {(g) => <GroupView group={g} />}
      </Match>
      <Match when={props.pane.kind === 'split' && props.pane} keyed>
        {(split) => {
          let box!: HTMLDivElement;
          let start: number[] = [];
          return (
            <div class="split" data-dir={split.dir} ref={box}>
              <For each={split.parts}>
                {(part, at) => (
                  <>
                    <Show when={at() > 0}>
                      <Divider
                        axis={split.dir === 'row' ? 'x' : 'y'}
                        onStart={() => {
                          start = [...split.sizes];
                        }}
                        onMove={(moved) => {
                          const whole = split.dir === 'row' ? box.clientWidth : box.clientHeight;
                          const [a, b] = [at() - 1, at()];
                          // Neither gets smaller than a tenth of the room they share.
                          const least = (start[a] + start[b]) / 10;
                          const shift = Math.max(least - start[a], Math.min(start[b] - least, moved / whole));
                          const sizes = [...start];
                          sizes[a] = start[a] + shift;
                          sizes[b] = start[b] - shift;
                          resizeSplit(id, split.id, sizes);
                        }}
                        onReset={() => {
                          const both = (split.sizes[at() - 1] + split.sizes[at()]) / 2;
                          const sizes = [...split.sizes];
                          sizes[at() - 1] = both;
                          sizes[at()] = both;
                          resizeSplit(id, split.id, sizes);
                        }}
                      />
                    </Show>
                    <div class="split-part" style={{ flex: `${split.sizes[at()] ?? 1} 1 0` }}>
                      <PaneView pane={part} />
                    </div>
                  </>
                )}
              </For>
            </div>
          );
        }}
      </Match>
    </Switch>
  );

  return (
    <div
      class="columns"
      data-chat={chatAside() ? 'right' : 'middle'}
      style={{
        '--left': `${frames().left}px`,
        '--chat': `${frames().chat}px`,
        '--terms': `${frames().terms}px`,
      }}
    >
      <Divider
        axis="x"
        class="divider-left"
        onStart={() => {
          from = frames().left;
        }}
        onMove={(moved) => setFrame('left', Math.max(160, Math.min(720, from + moved)))}
        onEnd={keepFrames}
        onReset={() => resetFrame('left')}
      />
      <Show when={chatAside()}>
        <Divider
          axis="x"
          class="divider-chat"
          onStart={() => {
            from = frames().chat;
          }}
          onMove={(moved) => setFrame('chat', Math.max(260, Math.min(960, from - moved)))}
          onEnd={keepFrames}
          onReset={() => resetFrame('chat')}
        />
      </Show>
      <aside class="left" aria-label="Lists">
        <div class="bar strip">
          <button
            type="button"
            class="strip-tab"
            aria-pressed={ui().left === 'files'}
            onClick={() => setLeft(id, 'files')}
          >
            Files
          </button>
          <button
            type="button"
            class="strip-tab"
            aria-pressed={ui().left === 'changes'}
            onClick={() => setLeft(id, 'changes')}
          >
            Changes
            <Show when={changed().size}>{(n) => <span class="dim">{n()}</span>}</Show>
          </button>
          <Show when={takes}>
            <span class="top-gap" />
            <button
              type="button"
              class="strip-tab"
              title="Puts a worktree of one of your clones into this codespace, on a branch of its own"
              onClick={() => void pickRepo.run()}
            >
              Add repo
            </button>
          </Show>
        </div>
        <div class="left-body">
          <Show when={adding.busy()}>
            <p class="left-note dim">Adding the repo</p>
          </Show>
          <Show when={adding.error() ?? pickRepo.error()}>
            {(error) => <p class="left-note note-failed">{error()}</p>}
          </Show>
          <Show when={ui().left === 'files'}>
            <Show when={repo()} fallback={<p class="left-note dim">Reading the folder</p>}>
              {(r) => (
                <>
                  <Tree
                    folders={r().folders}
                    expanded={ui().expanded}
                    changed={changed()}
                    current={file() ? relative(file() as string) : undefined}
                    onOpen={(path) => openFile(absolute(path))}
                    onToggle={toggle}
                  />
                  <Show when={!top()}>
                    <p class="left-note dim">This folder could not be read.</p>
                  </Show>
                  <Show when={top()?.folders.length === 0 && top()?.files.length === 0}>
                    <p class="left-note dim">This folder is empty.</p>
                  </Show>
                </>
              )}
            </Show>
          </Show>
          <Show when={ui().left === 'changes'}>
            <For each={parts()}>
              {(part) => (
                <>
                  <Show when={part.name}>
                    <p class="left-group">{part.name}</p>
                  </Show>
                  <Show
                    when={repos[part.path]?.git}
                    fallback={
                      <p class="left-note dim">
                        {repos[part.path]?.git === undefined
                          ? 'Asking git'
                          : takes
                            ? 'No repo in this codespace yet.'
                            : 'Not a git folder.'}
                      </p>
                    }
                  >
                    {(git) => {
                      /** Opens a file marked since `since`, or since the last commit. */
                      const section = (
                        name: string,
                        files: GitFile[],
                        detail?: string,
                        since?: { at: string; name: string },
                      ) => (
                        <ChangeSection
                          name={name}
                          detail={detail}
                          files={files}
                          dir={part.path}
                          open={file()}
                          onOpen={(path) => openTab(id, diffTab({ path, ...since }))}
                        />
                      );
                      return (
                        <>
                          <p class="left-note dim">
                            {git().summary.branch} · +{git().summary.added} -{git().summary.removed}
                          </p>
                          <Show when={git().staged.length > 0}>{section('Staged', git().staged)}</Show>
                          {section('Changes', git().files)}
                          <Show when={git().base}>
                            {(base) =>
                              section(
                                `Since ${base().name}`,
                                base().files,
                                `${base().commits} ${base().commits === 1 ? 'commit' : 'commits'}`,
                                { at: base().fork, name: base().name },
                              )
                            }
                          </Show>
                        </>
                      );
                    }}
                  </Show>
                </>
              )}
            </For>
          </Show>
        </div>
      </aside>

      <section class="middle" aria-label="Open files">
        <PaneView pane={ui().layout} />
      </section>
      <Terminals
        dir={root}
        divider={
          <Divider
            axis="y"
            class="divider-terms"
            onStart={() => {
              from = frames().terms;
            }}
            onMove={(moved) =>
              setFrame('terms', Math.max(80, Math.min(window.innerHeight - 160, from - moved)))
            }
            onEnd={keepFrames}
            onReset={() => resetFrame('terms')}
          />
        }
      />
      <Chat
        cwd={root}
        under={{
          folder: root.replace(/^\/home\/[^/]+/, '~'),
          branch:
            parts()
              .map((part) => {
                const branch = repos[part.path]?.git?.summary.branch;
                return branch && (part.name ? `${part.name}: ${branch}` : branch);
              })
              .filter(Boolean)
              .join('  ·  ') || undefined,
        }}
        shown={ui().conversation}
        onShow={(conversation) => setConversation(id, conversation)}
        onOpenFile={openFile}
      />
    </div>
  );
}

/**
 * One kind of change in a repo, as source control lists them: what is staged, what is not, or
 * what the branch's commits changed. Its name folds it away.
 */
function ChangeSection(props: {
  name: string;
  detail?: string;
  files: GitFile[];
  /** The repo's folder: each file is in it. */
  dir: string;
  /** The file shown now, which is marked. */
  open: string | undefined;
  onOpen: (path: string) => void;
}) {
  const [shut, setShut] = createSignal(false);
  return (
    <section class="changes">
      <button type="button" class="row changes-head" aria-expanded={!shut()} onClick={() => setShut(!shut())}>
        <svg
          class="changes-arrow"
          aria-hidden="true"
          width="10"
          height="10"
          viewBox="0 0 10 10"
          fill="none"
          stroke="currentColor"
          stroke-width="1.5"
        >
          <path d="M3.5 2l3 3-3 3" />
        </svg>
        <span class="changes-name">{props.name}</span>
        <Show when={props.detail}>{(detail) => <span class="dim">{detail()}</span>}</Show>
        <span class="changes-count">{props.files.length}</span>
      </button>
      <Show when={!shut()}>
        <For each={props.files} fallback={<p class="left-note dim">Nothing.</p>}>
          {(f) => (
            <button
              type="button"
              class="row tree-row changes-row"
              aria-current={props.open === `${props.dir}/${f.path}` ? 'true' : undefined}
              title={f.path}
              onClick={() => props.onOpen(`${props.dir}/${f.path}`)}
            >
              <span class="tree-name">
                {f.path.slice(f.path.lastIndexOf('/') + 1)}
                <Show when={f.path.includes('/')}>
                  <span class="changes-dir">{f.path.slice(0, f.path.lastIndexOf('/'))}</span>
                </Show>
              </span>
              <span class="mark" data-state={marks[f.mark].state}>
                {marks[f.mark].letter}
              </span>
            </button>
          )}
        </For>
      </Show>
    </section>
  );
}

// The agent, beside a codespace: the conversation, and where you write.
// When the agent asks something, its question takes the place of the box
// you write in. The same parts whichever agent it is.

import { createEffect, createMemo, createSignal, For, type JSX, on, onMount, Show } from 'solid-js';
import { createAction } from '../../components/action';
import type { Agent } from '../../protocol/Agent';
import type { AgentCommand } from '../../protocol/AgentCommand';
import type { Ask } from '../../protocol/Ask';
import type { Offer } from '../../protocol/Offer';
import type { Picture } from '../../protocol/Picture';
import {
  agentName,
  answer,
  askOffer,
  defaultAgent,
  lists,
  offers,
  open,
  type Picked,
  pick,
  picks,
  refreshList,
  send,
  setPicked,
  show,
  start,
  stop,
} from '../../state/conversations';
import { allFiles } from '../../state/repo';
import { type Dress, Log } from './Log';

export type { Dress };

export function Chat(props: {
  cwd: string;
  /** The conversation shown, or undefined for a new one. */
  shown: string | undefined;
  onShow: (id: string | undefined) => void;
  /** Opens a file the agent touched. */
  onOpenFile: (path: string) => void;
  /** What a new conversation here tells the agent before anything you write. */
  brief?: string;
  /**
   * Called before a new conversation starts here, where the folder has to be made first. It
   * gives the folder and what the agent is told, in place of `cwd` and `brief`.
   */
  prepare?: () => Promise<{ cwd: string; brief: string }>;
  /** No title and no list of conversations: where it is says what it is about. */
  plain?: boolean;
  /** Hides the agent's column, where it can be hidden. */
  onHide?: () => void;
  /** It has a conversation of its own: don't start on the folder's latest one. */
  own?: boolean;
  dress?: Dress;
  /** The agent a new conversation starts with, when where this is keeps it. */
  agent?: Agent;
  onAgent?: (agent: Agent) => void;
  /** Shown before the conversation. */
  top?: JSX.Element;
  /** Where the agent works, shown under the box: the folder, and the branch it is on. */
  under?: { folder: string; branch?: string };
  /** Shown over the box you write in. */
  above?: JSX.Element;
  /** What it says while nothing was asked. */
  empty?: string;
  /** What the box you write in says while it is empty. */
  hint?: string;
  /** Gets the box you write in, to put the cursor in it. */
  box?: (el: HTMLTextAreaElement) => void;
}) {
  const conversation = () => (props.shown ? open[props.shown] : undefined);
  const [ownAgent, setOwnAgent] = createSignal<Agent>(defaultAgent());
  const agent = () => props.agent ?? ownAgent();
  const setAgent = (next: Agent) => {
    setOwnAgent(next);
    props.onAgent?.(next);
  };
  const [listing, setListing] = createSignal(false);
  const reading = createAction(show);
  // A conversation that is shown and is not in the page is being read, or could not be read.
  // Why it could not is said over the box you write in.
  const empty = () => {
    if (!props.shown || conversation()) return props.empty;
    return reading.error() ? 'This conversation could not be read.' : 'Reading the conversation.';
  };

  onMount(async () => {
    await refreshList(props.cwd).catch(() => {});
    // Something is shown from the start: the latest conversation here, if there is one.
    const latest = lists[props.cwd]?.[0];
    if (!props.shown && latest && !props.own) props.onShow(latest.id);
  });
  createEffect(
    on(
      () => props.shown,
      (id) => id && void reading.run(id),
    ),
  );

  // The agent talked to: this conversation's, or the one picked for a new one.
  const talkingTo = () => conversation()?.state.agent ?? agent();
  createEffect(() => {
    const to = talkingTo();
    if (!offers[to]) void askOffer(to).catch(() => {});
  });
  const picked = (): Picked => {
    const state = conversation()?.state;
    return state ? { model: state.model, effort: state.effort } : picks[agent()];
  };
  const picking = createAction(async (next: Picked) => {
    if (props.shown) return setPicked(props.shown, talkingTo(), next);
    pick(agent(), next);
  });

  const say = createAction(async (text: string, pictures: Picture[]) => {
    const id = props.shown;
    const words = props.dress ? props.dress.wrap(text) : text;
    if (id) return send(id, words, pictures);
    const at = props.prepare ? await props.prepare() : { cwd: props.cwd, brief: props.brief };
    props.onShow(await start(agent(), at.cwd, words, at.brief ?? null, pictures));
  });

  return (
    <section class="chat" aria-label="The agent">
      <div class="bar chat-head">
        <span class="chat-agent">{agentName[conversation()?.state.agent ?? agent()]}</span>
        <Show
          when={!props.plain}
          fallback={
            <>
              <span class="top-gap" />
              <Show when={conversation()?.state.busy}>
                <span class="chat-busy">working</span>
              </Show>
            </>
          }
        >
          <button
            type="button"
            class="chat-title"
            aria-expanded={listing()}
            onClick={() => setListing(!listing())}
          >
            {conversation()?.state.title ?? 'New conversation'}
          </button>
        </Show>
        <button type="button" class="strip-tab" onClick={() => props.onShow(undefined)}>
          New
        </button>
        <Show when={props.onHide}>
          {(hide) => (
            <button type="button" class="strip-tab" onClick={() => hide()()}>
              Hide
            </button>
          )}
        </Show>
      </div>
      <Show when={listing()}>
        <div class="chat-list">
          <For each={lists[props.cwd]} fallback={<p class="left-note dim">No conversations here yet.</p>}>
            {(c) => (
              <button
                type="button"
                class="row chat-list-row"
                aria-current={props.shown === c.id ? 'true' : undefined}
                onClick={() => {
                  props.onShow(c.id);
                  setListing(false);
                }}
              >
                <span class="tree-name">{c.title}</span>
                <span class="dim">{agentName[c.agent]}</span>
              </button>
            )}
          </For>
        </div>
      </Show>

      <Log
        entries={conversation()?.entries ?? []}
        agent={agentName[talkingTo()]}
        cwd={props.cwd}
        onOpenFile={props.onOpenFile}
        dress={props.dress}
        top={props.top}
        empty={empty()}
      />

      <div class="chat-foot">
        <Show when={reading.error() ?? say.error() ?? picking.error()}>
          {(error) => <p class="note-failed">{error()}</p>}
        </Show>
        <Show when={conversation()?.state.stopped}>{(why) => <p class="note-failed">{why()}</p>}</Show>
        <Show
          when={conversation()?.state.ask}
          fallback={
            <Composer
              above={props.above}
              hint={props.hint}
              box={props.box}
              busy={conversation()?.state.busy ?? false}
              sending={say.busy()}
              agent={props.shown ? undefined : agent()}
              onAgent={setAgent}
              offer={offers[talkingTo()]}
              picked={picked()}
              onPick={(next) => void picking.run(next)}
              onSend={(text, pictures) => void say.run(text, pictures)}
              commands={offers[talkingTo()]?.commands ?? []}
              files={() => allFiles(props.cwd).then((found) => found.files)}
              onStop={() => props.shown && void stop(props.shown)}
            />
          }
        >
          {(asked) => (
            <AskCard ask={asked()} onAnswer={(a) => props.shown && void answer(props.shown, asked().id, a)} />
          )}
        </Show>
        <Show when={props.under}>
          {(under) => (
            <p class="chat-under">
              <span title={props.cwd}>{under().folder}</span>
              <Show when={under().branch}>
                {(branch) => (
                  <span class="chat-branch" title={branch()}>
                    <svg
                      aria-hidden="true"
                      width="11"
                      height="11"
                      viewBox="0 0 16 16"
                      fill="none"
                      stroke="currentColor"
                      stroke-width="1.5"
                    >
                      <circle cx="4.5" cy="3.5" r="1.75" />
                      <circle cx="4.5" cy="12.5" r="1.75" />
                      <circle cx="11.5" cy="5" r="1.75" />
                      <path d="M4.5 5.25v5.5M11.5 6.75c0 3-7 2.5-7 4" />
                    </svg>
                    {branch()}
                  </span>
                )}
              </Show>
            </p>
          )}
        </Show>
      </div>
    </section>
  );
}

/** The agent's question, where the box you write in was. */
function AskCard(props: { ask: Ask; onAnswer: (answer: string | null) => void }) {
  const [text, setText] = createSignal('');
  return (
    <form
      class="ask"
      onSubmit={(e) => {
        e.preventDefault();
        if (text().trim()) props.onAnswer(text().trim());
      }}
    >
      <span class="ask-label">The agent asks</span>
      <span>{props.ask.title}</span>
      <Show when={props.ask.message}>{(message) => <span class="ask-message">{message()}</span>}</Show>
      <Show when={props.ask.input}>
        <input
          class="ask-input"
          aria-label="Your answer"
          value={text()}
          onInput={(e) => setText(e.currentTarget.value)}
          ref={(el) => requestAnimationFrame(() => el.focus())}
        />
      </Show>
      <div class="ask-buttons">
        <For each={props.ask.options}>
          {(option, i) => (
            <button
              type="button"
              class="button"
              classList={{ 'button-primary': i() === 0 }}
              onClick={() => props.onAnswer(option)}
            >
              {option}
            </button>
          )}
        </For>
        <Show when={props.ask.input}>
          <button type="submit" class="button button-primary" disabled={!text().trim()}>
            Answer
          </button>
        </Show>
        <Show when={props.ask.input || props.ask.options.length === 0}>
          <button type="button" class="button" onClick={() => props.onAnswer(null)}>
            Dismiss
          </button>
        </Show>
      </div>
    </form>
  );
}

/** The pictures an agent can look at, and the most one may weigh: what the models take. */
const PICTURES = ['image/png', 'image/jpeg', 'image/gif', 'image/webp'];
const HEAVIEST = 3.75 * 1024 * 1024;

/** A picture file as it is sent: its kind, and its bytes in base64. */
async function pictureOf(file: File): Promise<Picture> {
  if (!PICTURES.includes(file.type))
    throw new Error(`${file.name || 'That'} is not a picture the agent can look at.`);
  if (file.size > HEAVIEST) throw new Error(`${file.name || 'That picture'} is bigger than 3.75 MB.`);
  const url = await new Promise<string>((done, failed) => {
    const reader = new FileReader();
    reader.onload = () => done(String(reader.result));
    reader.onerror = () => failed(new Error(`${file.name || 'That picture'} could not be read.`));
    reader.readAsDataURL(file);
  });
  return { mime: file.type, data: url.slice(url.indexOf(',') + 1) };
}

/** What can be picked as you write: after `/` at the start, the agent's commands; after `@`, a file. */
interface Suggesting {
  /** Where the `/` or `@` is. */
  at: number;
  /** What it is followed by, which picks. */
  rows: { value: string; label: string; detail?: string }[];
  current: number;
}

/** The most that are listed at once. */
const LISTED = 8;

/**
 * Where you write. Enter sends, Shift Enter makes a new line. A picture is pasted, dropped or
 * picked in. `/` at the start lists the agent's commands, and `@` the folder's files: what is
 * picked is written in, and goes to the agent as it is.
 */
function Composer(props: {
  above?: JSX.Element;
  hint?: string;
  box?: (el: HTMLTextAreaElement) => void;
  busy: boolean;
  sending: boolean;
  /** The agent picked for a new conversation. Undefined once it has started. */
  agent: Agent | undefined;
  onAgent: (agent: Agent) => void;
  /** What the agent talked to offers, once it has said. */
  offer: Offer | undefined;
  picked: Picked;
  onPick: (picked: Picked) => void;
  onSend: (text: string, pictures: Picture[]) => void;
  onStop: () => void;
  /** What the agent does after `/`. */
  commands: AgentCommand[];
  /** The folder's files, by their paths in it: asked for the first time `@` is written. */
  files: () => Promise<string[]>;
}) {
  let area!: HTMLTextAreaElement;
  let mirror!: HTMLDivElement;
  let files: Promise<string[]> | undefined;
  const [suggesting, setSuggesting] = createSignal<Suggesting>();
  /** The folder's files, once asked for: an `@` that names one is drawn as one. */
  const [known, setKnown] = createSignal<ReadonlySet<string>>(new Set());
  const folderFiles = () => {
    files ??= props.files().then(
      (all) => {
        setKnown(new Set([...known(), ...all]));
        return all;
      },
      () => [],
    );
    return files;
  };
  /** Lists what fits what is written up to the cursor, or nothing. */
  const suggest = async () => {
    const before = text().slice(0, area.selectionStart);
    const word = before.match(/(?:^|\s)([/@])([^\s]*)$/);
    // Commands only at the very start, where the agent reads them as one.
    if (!word || (word[1] === '/' && before.length !== word[0].length)) return setSuggesting();
    const [trigger, typed] = [word[1], word[2].toLowerCase()];
    const at = before.length - typed.length - 1;
    const rank = (name: string) => (name.toLowerCase().startsWith(typed) ? 0 : 1);
    let rows: Suggesting['rows'];
    if (trigger === '/') {
      rows = props.commands
        .filter((c) => c.name.toLowerCase().includes(typed))
        .sort((a, b) => rank(a.name) - rank(b.name))
        .map((c) => ({
          value: `/${c.name} `,
          label: `/${c.name}`,
          detail: c.hint ?? c.description ?? undefined,
        }));
    } else {
      const all = await folderFiles();
      const fileName = (path: string) => path.slice(path.lastIndexOf('/') + 1);
      rows = all
        .filter((path) => path.toLowerCase().includes(typed))
        .sort((a, b) => rank(fileName(a)) - rank(fileName(b)) || a.length - b.length)
        .map((path) => ({ value: `@${path} `, label: path }));
    }
    rows = rows.slice(0, LISTED);
    setSuggesting(rows.length ? { at, rows, current: 0 } : undefined);
  };
  /** Writes in what was picked, in place of what was typed for it. */
  const accept = (row: Suggesting['rows'][number]) => {
    const now = suggesting();
    if (!now) return;
    const end = area.selectionStart;
    if (row.value.startsWith('@')) setKnown(new Set([...known(), row.value.slice(1).trim()]));
    const next = text().slice(0, now.at) + row.value + text().slice(end);
    setText(next);
    setSuggesting();
    const caret = now.at + row.value.length;
    requestAnimationFrame(() => {
      area.focus();
      area.setSelectionRange(caret, caret);
    });
  };
  const [text, setText] = createSignal('');
  /**
   * What is written, cut where a file or a command is named: each is drawn as a chip behind the
   * box. Only a file in the folder, and only a command the agent has, at the very start.
   */
  const pieces = createMemo(() => {
    const out: { text: string; chip: boolean }[] = [];
    const all = text();
    let last = 0;
    for (const found of all.matchAll(/(^|\s)([@/])(\S+)/g)) {
      const [whole, space, trigger, name] = found;
      const start = (found.index ?? 0) + space.length;
      const chip =
        trigger === '@' ? known().has(name) : start === 0 && props.commands.some((c) => c.name === name);
      if (!chip) continue;
      out.push(
        { text: all.slice(last, start), chip: false },
        { text: whole.slice(space.length), chip: true },
      );
      last = start + whole.length - space.length;
    }
    out.push({ text: all.slice(last), chip: false });
    return out;
  });
  const [pictures, setPictures] = createSignal<Picture[]>([]);
  const [refused, setRefused] = createSignal<string>();
  const [over, setOver] = createSignal(false);
  let picker!: HTMLInputElement;
  const ready = () => !props.busy && !props.sending && (text().trim() !== '' || pictures().length > 0);
  const sendIt = () => {
    if (!ready()) return;
    props.onSend(text().trim(), pictures());
    setText('');
    setPictures([]);
    setRefused();
  };
  /** Puts the pictures among `files` with the message. What isn't one is said, and left out. */
  const take = async (files: Iterable<File>) => {
    setRefused();
    for (const file of files) {
      try {
        const picture = await pictureOf(file);
        setPictures([...pictures(), picture]);
      } catch (err) {
        setRefused(err instanceof Error ? err.message : String(err));
      }
    }
  };
  return (
    // biome-ignore lint/a11y/noStaticElementInteractions: dropping pictures is for the pointer; the picker is for the keyboard
    <div
      class="composer"
      data-over={over() || undefined}
      onDragOver={(e) => {
        if (![...(e.dataTransfer?.types ?? [])].includes('Files')) return;
        e.preventDefault();
        setOver(true);
      }}
      onDragLeave={() => setOver(false)}
      onDrop={(e) => {
        const files = e.dataTransfer?.files;
        if (!files?.length) return;
        e.preventDefault();
        setOver(false);
        void take(files);
      }}
    >
      {props.above}
      <Show when={pictures().length > 0}>
        <div class="composer-pictures">
          <For each={pictures()}>
            {(picture, at) => (
              <span class="composer-picture">
                <img src={`data:${picture.mime};base64,${picture.data}`} alt="" />
                <button
                  type="button"
                  class="composer-picture-drop"
                  aria-label="Take the picture out"
                  onClick={() => setPictures(pictures().filter((_, i) => i !== at()))}
                >
                  ×
                </button>
              </span>
            )}
          </For>
        </div>
      </Show>
      <Show when={refused()}>{(why) => <p class="note-failed">{why()}</p>}</Show>
      <Show when={suggesting()}>
        {(now) => (
          <div class="suggest" role="listbox" aria-label="Pick one">
            <For each={now().rows}>
              {(row, i) => (
                <button
                  type="button"
                  role="option"
                  class="row suggest-row"
                  aria-selected={i() === now().current}
                  // Picked before the box loses the cursor.
                  onMouseDown={(e) => {
                    e.preventDefault();
                    accept(row);
                  }}
                >
                  <span class="suggest-label">{row.label}</span>
                  <Show when={row.detail}>{(detail) => <span class="suggest-detail">{detail()}</span>}</Show>
                </button>
              )}
            </For>
          </div>
        )}
      </Show>
      <div class="composer-field">
        {/* The words again, behind the box, with what is named drawn as chips. */}
        <div class="composer-mirror" aria-hidden="true" ref={mirror}>
          <For each={pieces()}>
            {(piece) => (piece.chip ? <span class="composer-chip">{piece.text}</span> : piece.text)}
          </For>
          {/* A last line that ends in a line break still takes its height. */}
          {'\n'}
        </div>
        <textarea
          class="composer-text"
          rows={2}
          ref={(el) => {
            area = el;
            props.box?.(el);
          }}
          placeholder={props.hint ?? (props.agent ? `Ask ${agentName[props.agent]}` : 'Write to the agent')}
          aria-label="Write to the agent"
          value={text()}
          onInput={(e) => {
            setText(e.currentTarget.value);
            void suggest();
          }}
          onClick={() => void suggest()}
          onBlur={() => setSuggesting()}
          onPaste={(e) => {
            const files = [...(e.clipboardData?.files ?? [])];
            if (files.length === 0) return;
            e.preventDefault();
            void take(files);
          }}
          onKeyDown={(e) => {
            const now = suggesting();
            if (now) {
              const by = { ArrowDown: 1, ArrowUp: -1 }[e.key];
              if (by !== undefined) {
                e.preventDefault();
                return setSuggesting({
                  ...now,
                  current: (now.current + by + now.rows.length) % now.rows.length,
                });
              }
              if (e.key === 'Escape') {
                e.preventDefault();
                return setSuggesting();
              }
              if (e.key === 'Tab' || (e.key === 'Enter' && !e.shiftKey)) {
                e.preventDefault();
                return accept(now.rows[now.current]);
              }
            }
            if (e.key !== 'Enter' || e.shiftKey) return;
            e.preventDefault();
            sendIt();
          }}
          onKeyUp={(e) => {
            // The cursor moved along the line: what is listed follows it.
            if (e.key === 'ArrowLeft' || e.key === 'ArrowRight' || e.key === 'Home' || e.key === 'End')
              void suggest();
          }}
          onScroll={() => {
            mirror.scrollTop = area.scrollTop;
          }}
        />
      </div>
      <div class="composer-foot">
        <input
          ref={picker}
          type="file"
          accept={PICTURES.join(',')}
          multiple
          hidden
          onChange={(e) => {
            void take([...(e.currentTarget.files ?? [])]);
            e.currentTarget.value = '';
          }}
        />
        <button
          type="button"
          class="quiet composer-attach"
          title="Put a picture with what you write. You can also paste or drop one."
          aria-label="Put a picture with what you write"
          onClick={() => picker.click()}
        >
          <svg
            aria-hidden="true"
            width="15"
            height="15"
            viewBox="0 0 16 16"
            fill="none"
            stroke="currentColor"
          >
            <rect x="1.5" y="2.5" width="13" height="11" rx="1" />
            <circle cx="5.5" cy="6" r="1.2" />
            <path d="M2 12l4-4 3 3 2-2 3 3" />
          </svg>
        </button>
        {/* The agent a new conversation starts with: a click flips to the other. */}
        <Show when={props.agent}>
          {(picked) => {
            const other = (): Agent => (picked() === 'pi' ? 'claude' : 'pi');
            return (
              <button
                type="button"
                class="composer-agent"
                title={`Talk to ${agentName[other()]} instead`}
                aria-label={`Agent: ${agentName[picked()]}. Switch to ${agentName[other()]}`}
                onClick={() => props.onAgent(other())}
              >
                {agentName[picked()]}
                <svg
                  aria-hidden="true"
                  width="12"
                  height="12"
                  viewBox="0 0 16 16"
                  fill="none"
                  stroke="currentColor"
                >
                  <path d="M3 5.5h10M10.5 3l2.5 2.5L10.5 8M13 10.5H3M5.5 8L3 10.5 5.5 13" />
                </svg>
              </button>
            );
          }}
        </Show>
        <Picks offer={props.offer} picked={props.picked} disabled={props.busy} onPick={props.onPick} />
        <span class="top-gap" />
        <Show
          when={props.busy}
          fallback={
            <button type="button" class="soft" data-tone="agent" disabled={!ready()} onClick={sendIt}>
              Send
            </button>
          }
        >
          <span class="dim">Working</span>
          <button type="button" class="soft" data-tone="failed" onClick={props.onStop}>
            Stop
          </button>
        </Show>
      </div>
    </div>
  );
}

/** The model and the effort, from what the agent offers. Shown as the agent's own until you pick. */
function Picks(props: {
  offer: Offer | undefined;
  picked: Picked;
  disabled: boolean;
  onPick: (picked: Picked) => void;
}) {
  const models = () => props.offer?.models ?? [];
  const model = () => props.picked.model ?? props.offer?.model ?? null;
  const efforts = () => models().find((m) => m.id === model())?.efforts ?? [];
  const effort = () => props.picked.effort ?? props.offer?.effort ?? null;
  return (
    <Show when={models().length > 0}>
      <select
        class="pick"
        aria-label="Model"
        disabled={props.disabled}
        onChange={(e) => {
          const next = e.currentTarget.value;
          // An effort the new model doesn't take goes back to the agent's own.
          const takes = models().find((m) => m.id === next)?.efforts ?? [];
          const kept =
            props.picked.effort && takes.includes(props.picked.effort) ? props.picked.effort : null;
          props.onPick({ model: next, effort: kept });
        }}
      >
        <Show when={!models().some((m) => m.id === model())}>
          <option selected disabled>
            Model
          </option>
        </Show>
        <For each={models()}>
          {(m) => (
            <option value={m.id} selected={m.id === model()}>
              {m.name}
            </option>
          )}
        </For>
      </select>
      <Show when={efforts().length > 0}>
        <select
          class="pick"
          aria-label="Effort"
          disabled={props.disabled}
          onChange={(e) => props.onPick({ model: props.picked.model, effort: e.currentTarget.value })}
        >
          <Show when={!efforts().includes(effort() ?? '')}>
            <option selected disabled>
              Effort
            </option>
          </Show>
          <For each={efforts()}>
            {(level) => (
              <option value={level} selected={level === effort()}>
                {level}
              </option>
            )}
          </For>
        </select>
      </Show>
    </Show>
  );
}

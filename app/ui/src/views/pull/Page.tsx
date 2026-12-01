// A pull request's tab: where you read it, talk about it and decide on it
// without going to Azure DevOps. A bar on top: what it is, your vote, and
// what becomes of it. On the left the overview, the checks and the changed
// files. In the middle the one you picked. On the right the agent, in a
// conversation of this pull request's own: it is told the pull request
// before you write anything, works in a separate checkout of its branch,
// and is told what you are on. Nothing said to it is posted.

import { batch, createEffect, createResource, createSignal, For, onCleanup, Show } from 'solid-js';
import { createStore, reconcile, unwrap } from 'solid-js/store';
import { createAction } from '../../components/action';
import { shutOnAway } from '../../components/shut';
import { onEvent } from '../../daemon';
import type { Event } from '../../protocol/Event';
import type { Place } from '../../protocol/Place';
import type { PullTo } from '../../protocol/PullTo';
import type { Review } from '../../protocol/Review';
import type { Thread } from '../../protocol/Thread';
import { dirOf } from '../../state/codespaces';
import {
  addTalk,
  checks,
  closeReview,
  dropTalks,
  loadFiles,
  openReview,
  patchTalk,
  pullPlace,
  say,
  session,
  setPull,
  setTitle,
  settle,
  type Talk,
  talksOf,
  vote,
} from '../../state/review';
import { active, markTab, open, type TabId } from '../../state/tabs';
import { Chat, type Dress } from '../codespace/Chat';
import {
  code,
  DRAFT_COMMENT,
  DRAFT_REPLY,
  header,
  readReview,
  reviewPrompt,
  shown as shownText,
  threadText,
  withoutFindings,
} from './agent';
import { Checks, outcome } from './Checks';
import { Diff } from './Diff';
import { Overview } from './Overview';
import { type About, type Pull, placeName, pullHue, voteWord } from './parts';
import { Tree } from './Tree';
import { createTalker, why } from './talker';

/** How many files' changes are asked for in one call. */
const FILES_AT_ONCE = 20;

/** What wbd says about an opened pull request. */
type LiveEvent = Extract<Event, { event: 'review' | 'reviewGone' }>;

/** What the middle shows. */
type Shown = { kind: 'overview' } | { kind: 'checks' } | { kind: 'file'; path: string; at?: number };

export function PullPage(props: { tab: TabId; codespace: string; pr: number }) {
  return (
    <Show
      when={dirOf(props.codespace)}
      keyed
      fallback={
        <p class="pr-pad dim">The folder this pull request was opened from is not on the list any more.</p>
      }
    >
      {(dir) => <Page tab={props.tab} codespace={props.codespace} dir={dir} pr={props.pr} />}
    </Show>
  );
}

function Page(props: { tab: TabId; codespace: string; dir: string; pr: number }) {
  const { dir, pr } = props;
  const key = `${dir}#${pr}`;
  // Opened once and kept up to date by dova: each change to the pull request comes as an event,
  // with the parts of it that changed. Nothing is asked again on a timer. Kept in a store and
  // merged into, so a line that didn't change stays the same line on screen.
  const [data, setData] = createStore<{ review?: Review }>({});
  const [failure, setFailure] = createSignal<string>();
  // The runs are asked for once, and again when Azure DevOps says the checks changed.
  const [runs, { refetch: recheck }] = createResource(() => checks(dir, pr));
  let subscription: string | undefined;
  let closed = false;
  /** While it is being opened, what wbd says about pull requests waits: it can come before the answer. */
  let opening = false;
  const early: LiveEvent[] = [];
  /** Who waits for the pull request to show something, each asked again at every change. */
  const waiters = new Set<() => void>();

  const take = (fresh: Review) => {
    const had = data.review;
    if (had && had.head === fresh.head && had.base === fresh.base) {
      // What changed in a file, asked for since its last push, is kept.
      const here = new Map(had.files.filter((file) => file.loaded).map((file) => [file.path, unwrap(file)]));
      fresh.files = fresh.files.map((file) => (file.loaded ? file : (here.get(file.path) ?? file)));
    } else {
      // Another push: what was asked of the last one is not waited for.
      asking.clear();
    }
    setData('review', reconcile(fresh, { merge: true }));
    setTitle(props.tab, fresh.pr.title);
    setFailure();
    for (const check of [...waiters]) check();
    void fill();
  };
  const heard = (event: LiveEvent) => {
    if (event.subscription !== subscription) return;
    if (event.event === 'review') {
      take(event.review);
      if (event.sections.some((part) => part === 'checks' || part === 'statuses' || part === 'files'))
        void recheck();
    } else {
      // dova stopped keeping it up to date. Opening it again reads it whole.
      subscription = undefined;
      void load();
    }
  };
  async function load() {
    opening = true;
    try {
      const opened = await openReview(dir, pr);
      if (closed) return void closeReview(opened.subscription).catch(() => {});
      subscription = opened.subscription;
      take(opened.review);
      for (const event of early.splice(0)) heard(event);
    } catch (err) {
      setFailure(why(err));
    } finally {
      opening = false;
      early.length = 0;
    }
  }
  onCleanup(
    onEvent((event) => {
      if (event.event !== 'review' && event.event !== 'reviewGone') return;
      if (opening && subscription === undefined) early.push(event);
      else heard(event);
    }),
  );
  onCleanup(() => {
    closed = true;
    if (subscription) void closeReview(subscription).catch(() => {});
  });
  /**
   * Waits until the pull request shows what was just written, as dova tells of it. False if it
   * hasn't after a while.
   */
  const arrived = (shows: (review: Review) => boolean) =>
    new Promise<boolean>((done) => {
      const timer = setTimeout(() => {
        waiters.delete(check);
        done(false);
      }, 30_000);
      const check = () => {
        if (!data.review || !shows(data.review)) return;
        clearTimeout(timer);
        waiters.delete(check);
        done(true);
      };
      waiters.add(check);
    });

  // The pull request comes with the names of its files. What changed in them is asked for
  // after it is on screen: at once for a file you open, and for the rest some at a time while
  // this tab is the one shown. A push changes the names, and they are asked for again.
  const asking = new Map<string, Promise<void>>();
  const fetchFiles = (paths: string[]) => {
    const head = data.review?.head;
    const work = loadFiles(dir, pr, paths)
      .then((files) => {
        // Of a push that is not the latest any more.
        if (data.review?.head !== head) return;
        batch(() => {
          for (const file of files) setData('review', 'files', (known) => known.path === file.path, file);
        });
      })
      .finally(() => {
        for (const path of paths) if (asking.get(path) === work) asking.delete(path);
      });
    for (const path of paths) asking.set(path, work);
    return work;
  };
  const loadFile = (path: string) => asking.get(path) ?? fetchFiles([path]);
  let filling = false;
  async function fill() {
    if (filling) return;
    filling = true;
    try {
      while (!closed && active() === props.tab) {
        const rest = (data.review?.files ?? []).filter((file) => !file.loaded && !asking.has(file.path));
        if (rest.length === 0) break;
        await fetchFiles(rest.slice(0, FILES_AT_ONCE).map((file) => file.path));
      }
    } catch {
      // The next change to the pull request, or showing its tab again, asks for the rest.
    } finally {
      filling = false;
    }
  }
  createEffect(() => active() === props.tab && void fill());
  void load();
  const [shown, setShown] = createSignal<Shown>({ kind: 'overview' });
  const [about, setAbout] = createSignal<About>();
  const [opened, setOpened] = createStore<Record<string, boolean>>({});

  // The agent: its own folder, what it is told about the pull request, and its one conversation.
  // Where the folder is, is asked now, so a conversation that is already in it shows.
  const [place, { refetch: placeAgain }] = createResource(() => pullPlace(dir, pr));
  const placed = () => place.latest?.cwd;
  let made: Promise<{ cwd: string; brief: string }> | undefined;
  let madeAt = 0;
  const prepare = (clone = false) => {
    // What the agent is told is of the moment it was made, so one made a while ago is made
    // again. wbd makes it from what it last read of the pull request, if that was lately.
    if (!made || Date.now() - madeAt > 60_000) {
      madeAt = Date.now();
      made = session(dir, pr, clone).catch((err) => {
        made = undefined;
        throw err;
      });
    }
    return made;
  };
  // With a clone of the repo here, the folder is a checkout of the pull request. It is made while
  // you read, so the agent has all the code by the time you ask. A failure shows when you ask.
  createEffect(() => {
    if (place.latest?.checkout && data.review) prepare().catch(() => {});
  });
  const talker = createTalker(() => prepare());
  // With no clone the agent reads only what the pull request changes. A thorough review clones
  // the repo into your repos folder and checks the pull request out. That is another folder,
  // so the conversation starts again there.
  const cloning = createAction(async () => {
    made = undefined;
    await prepare(true);
    talker.setConversation(undefined);
    await placeAgain();
  });
  const [cloningFor, setCloningFor] = createSignal(0);
  createEffect(() => {
    if (!cloning.busy()) return;
    const from = Date.now();
    setCloningFor(0);
    const timer = setInterval(() => setCloningFor(Math.floor((Date.now() - from) / 1000)), 1000);
    onCleanup(() => clearInterval(timer));
  });
  // The tab says when the agent is working, or waiting on you.
  createEffect(() => markTab(props.tab, { standing: talker.standing() }));
  onCleanup(() => markTab(props.tab, { standing: undefined }));
  const { conversation, setConversation, agent, setAgent, tell } = talker;
  const talkingTo = talker.name;

  const threadOf = (id: number | undefined) =>
    id === undefined ? undefined : data.review?.threads.find((thread) => thread.id === id);
  /** Where lines are, written so it can be read back: the whole path, then the lines. */
  const linesMark = (at: Place) =>
    `lines:${at.file}:${at.from ?? at.line ?? 0}-${at.line ?? 0}${at.old ? ':old' : ''}`;
  const linesContext = (at: Place) =>
    `${at.file}, ${at.line === null ? 'no line' : `lines ${at.from ?? at.line} to ${at.line}`}${at.old ? ' of the old file' : ''}.\n${data.review ? code(data.review, at) : ''}`;
  const threadContext = (thread: Thread) =>
    `${thread.place ? `${linesContext(thread.place)}\n\n` : 'It is about the whole pull request.\n\n'}${threadText(thread)}`;
  /** A talk's subject, for the agent: where it is, and what is there. */
  const subject = (talk: Talk) => {
    const thread = threadOf(talk.thread);
    if (thread) return { where: `thread:${thread.id}`, context: threadContext(thread) };
    if (talk.place) return { where: linesMark(talk.place), context: linesContext(talk.place) };
    return { where: 'pull', context: 'The whole pull request.' };
  };

  const ask: Pull['ask'] = (id, question) => {
    const talk = talksOf(key).find((t) => t.id === id);
    if (!talk) return;
    const about = subject(talk);
    say(key, id, { who: 'you', text: question });
    const answer = say(key, id, { who: 'agent' });
    tell(header(about.where, about.context, true) + question).then(
      (text) =>
        settle(key, id, answer, { text: text || 'The agent ended its turn without saying anything.' }),
      (err) => settle(key, id, answer, { failed: why(err) }),
    );
  };
  const draft: Pull['draft'] = (id) => {
    const talk = talksOf(key).find((t) => t.id === id);
    if (!talk) return;
    const about = subject(talk);
    const between = talk.said
      .filter((s) => s.text)
      .map((s) => `- ${s.who === 'agent' ? 'You' : 'Me'}: ${s.text}`)
      .join('\n');
    const context = between
      ? `${about.context}\n\nWhat you and I said about it, which nobody else sees:\n${between}`
      : about.context;
    patchTalk(key, id, { draft: { text: '', writing: true } });
    tell(header(about.where, context, true) + (talk.thread !== undefined ? DRAFT_REPLY : DRAFT_COMMENT)).then(
      (text) => patchTalk(key, id, { draft: { text: text.trim(), writing: false } }),
      (err) => {
        patchTalk(key, id, { draft: undefined });
        say(key, id, { who: 'agent', failed: why(err) });
      },
    );
  };

  /** The agent's review of the whole pull request: a summary in the chat, and what it found under the lines. */
  const reviewing = createAction(async () => {
    const review = data.review;
    if (!review) return;
    const answer = await tell(`${header('review', reviewPrompt(review), false)}Review this pull request.`);
    // A new review takes the place of what the last one found and you left alone.
    dropTalks(key, (talk) => Boolean(talk.finding) && !talk.resolved && talk.said.length <= 1 && !talk.draft);
    for (const found of readReview(answer).findings) {
      addTalk(key, {
        place: found.place,
        finding: true,
        said: [{ id: crypto.randomUUID(), who: 'agent', at: Date.now(), text: found.text }],
      });
    }
  });

  const showFile = (path: string, at?: number) => setShown({ kind: 'file', path, at });
  /** Goes to something said: its file, or the overview, with it open. */
  const goTo = (card: string, at: Place | null | undefined) => {
    setOpened(card, true);
    if (at && data.review?.files.some((f) => f.path === at.file)) showFile(at.file);
    else setShown({ kind: 'overview' });
  };
  let composer: HTMLTextAreaElement | undefined;
  const pull = (review: Review): Pull => ({
    dir,
    pr,
    key,
    review,
    agent: talkingTo,
    ask,
    draft,
    about,
    setAbout,
    toChat: (at) => {
      setAbout({ kind: 'lines', place: at });
      composer?.focus();
    },
    opened: (card) => Boolean(opened[card]),
    setOpened,
    showFile,
    openTicket: (id) => open(`wi:${props.codespace}:${id}`),
    arrived,
    loadFile,
  });

  /** What the chat is told you are on, as the words on its chip. */
  const aboutLabel = (on: About) => {
    if (on.kind === 'lines') return placeName(on.place);
    if (on.kind === 'run') return on.name;
    const thread = threadOf(on.thread);
    return thread?.place ? `${placeName(thread.place)} · thread` : 'a thread';
  };
  const aboutGo = (on: About) => {
    if (on.kind === 'lines')
      return showFile(on.place.file, on.place.old ? undefined : (on.place.line ?? undefined));
    if (on.kind === 'run') return setShown({ kind: 'checks' });
    goTo(`t${on.thread}`, threadOf(on.thread)?.place);
  };
  const dress: Dress = {
    wrap: (text) => {
      const on = about();
      if (!on) return text;
      if (on.kind === 'lines') return header(linesMark(on.place), linesContext(on.place), false) + text;
      if (on.kind === 'run') return header(`run:${on.run}:${on.name}`, on.context, false) + text;
      const thread = threadOf(on.thread);
      return thread ? header(`thread:${thread.id}`, threadContext(thread), false) + text : text;
    },
    you: (text) => {
      const said = shownText(text);
      const where = said.where ?? '';
      const lines = where.match(/^lines:(.*):(\d+)-(\d+)(:old)?$/);
      const thread = where.match(/^thread:(\d+)$/);
      const run = where.match(/^run:(\d+):(.*)$/);
      let on: About | undefined;
      if (lines) {
        const at = { file: lines[1], from: Number(lines[2]), line: Number(lines[3]), old: Boolean(lines[4]) };
        on = { kind: 'lines', place: { ...at, outdated: false } };
      } else if (thread) on = { kind: 'thread', thread: Number(thread[1]) };
      else if (run) on = { kind: 'run', run: Number(run[1]), name: run[2], context: '' };
      const tagged = on;
      return {
        text: said.text,
        hidden: said.under,
        where: tagged && { label: aboutLabel(tagged), go: () => aboutGo(tagged) },
      };
    },
    // The list of what a review found is for the app. It is not shown, not even while it is being written.
    agent: (text) => withoutFindings(text).replace(/\n*```findings[\s\S]*$/, ''),
  };

  /** What was asked under lines and in threads, for the top of the chat: each goes to where it is. */
  const small = () =>
    talksOf(key)
      .filter((talk) => talk.said.length > 0 && !talk.resolved)
      .flatMap((talk) => {
        const thread = threadOf(talk.thread);
        if (talk.thread !== undefined && !thread) return [];
        const at = thread ? thread.place : talk.place;
        return [
          {
            card: thread ? `t${thread.id}` : `k${talk.id}`,
            place: at,
            label: at ? placeName(at) : 'overview',
            text: talk.said[0]?.text ?? talk.said[0]?.failed ?? 'working',
          },
        ];
      });

  const latest = () => runs.latest?.[0];
  const shownFile = () => {
    const s = shown();
    return s.kind === 'file' ? s : undefined;
  };
  const openGeneral = (review: Review) => review.threads.filter((t) => !t.place && t.unresolved).length;

  return (
    <Show
      when={data.review}
      fallback={
        <p class="pr-pad" classList={{ dim: !failure(), 'note-failed': Boolean(failure()) }}>
          {failure() ?? 'Asking dova'}
        </p>
      }
    >
      {(review) => {
        // The store keeps the review the same object while it is merged into, so this is made once.
        const p = pull(review());
        return (
          <div class="pr" style={{ '--accent': pullHue(pr) }}>
            <div class="pr-bar">
              <div class="pr-name">
                <h1>{review().pr.title}</h1>
                <span class="pr-meta">
                  <span class="pr-id">#{review().pr.id}</span> ·{' '}
                  <span data-status={stateOf(review())}>{stateOf(review())}</span> · {review().author} ·{' '}
                  {review().pr.sourceBranch} into {review().pr.targetBranch}
                  <Show when={review().merge === 'conflicts'}>
                    <span class="note-failed"> · conflicts with {review().pr.targetBranch}</span>
                  </Show>
                </span>
              </div>
              <span class="top-gap" />
              <Show when={failure() ?? reviewing.error()}>
                {(reason) => <span class="note-failed pr-late">{reason()}</span>}
              </Show>
              <Show when={reviewing.busy()}>
                <span class="pr-working">reviewing</span>
              </Show>
              <button
                type="button"
                class="quiet pr-review"
                title={`${talkingTo()} reviews the whole pull request. What it finds is for you alone.`}
                disabled={reviewing.busy()}
                onClick={() => void reviewing.run()}
              >
                Review
              </button>
              <Decide review={review()} dir={dir} pr={pr} />
            </div>

            <div class="pr-cols">
              <aside class="pr-left" aria-label="Contents">
                <button
                  type="button"
                  class="row pr-part"
                  aria-current={shown().kind === 'overview' ? 'true' : undefined}
                  onClick={() => setShown({ kind: 'overview' })}
                >
                  <span>Overview</span>
                  <span class="pr-part-word" data-tone="people">
                    {openGeneral(review()) ? `${openGeneral(review())} open` : ''}
                  </span>
                </button>
                <button
                  type="button"
                  class="row pr-part"
                  aria-current={shown().kind === 'checks' ? 'true' : undefined}
                  onClick={() => setShown({ kind: 'checks' })}
                >
                  <span>Checks</span>
                  <Show
                    when={latest()}
                    fallback={<span class="pr-part-word">{runs.loading ? '' : 'none'}</span>}
                  >
                    {(run) => (
                      <span class="pr-part-word" data-state={outcome(run().result, run().status).state}>
                        {run().result === 'succeeded' ? '' : outcome(run().result, run().status).words}
                      </span>
                    )}
                  </Show>
                </button>
                <Tree p={p} current={shownFile()?.path} onPick={(path) => showFile(path)} />
              </aside>

              <section class="pr-middle" aria-label="What you are reading">
                <Show when={shown().kind === 'overview'}>
                  <Overview p={p} />
                </Show>
                <Show when={shown().kind === 'checks'}>
                  <Checks p={p} runs={runs.latest} onChanged={() => void recheck()} />
                </Show>
                <Show when={shownFile()?.path} keyed>
                  {(path) => <Diff p={p} path={path} at={shownFile()?.at} />}
                </Show>
              </section>

              <Show
                when={placed()}
                keyed
                fallback={
                  <section class="chat pr-nochat" aria-label="The agent">
                    <p classList={{ dim: !place.error, 'note-failed': Boolean(place.error) }}>
                      {place.error ? why(place.error) : 'Asking where its folder is'}
                    </p>
                  </section>
                }
              >
                {(cwd) => (
                  <Chat
                    cwd={cwd}
                    prepare={() => prepare()}
                    plain
                    shown={conversation()}
                    onShow={setConversation}
                    agent={agent()}
                    onAgent={setAgent}
                    dress={dress}
                    box={(el) => {
                      composer = el;
                    }}
                    hint={
                      !about()
                        ? 'Ask about the pull request'
                        : about()?.kind === 'thread'
                          ? 'Ask about this thread'
                          : about()?.kind === 'run'
                            ? 'Ask about this run'
                            : 'Ask about these lines'
                    }
                    empty="It already has this pull request: the description, the tickets, the diff, the threads and the checks. Click a line, a thread or a run, and it is told about that too. Right-click a line to ask about it there."
                    top={
                      <>
                        <Show when={place.latest?.checkout === false}>
                          <div class="chat-quick">
                            <Show
                              when={!cloning.busy()}
                              fallback={
                                <p class="dim">
                                  Cloning {review().pr.repo} into your repos folder, {cloningFor()} s
                                </p>
                              }
                            >
                              <p class="dim">
                                Quick review. There is no clone of {review().pr.repo} here, so the agent reads
                                only what the pull request changes.
                              </p>
                              <button
                                type="button"
                                class="button"
                                title="Clones the repo into your repos folder and checks the pull request out, so the agent has all the code"
                                onClick={() => void cloning.run()}
                              >
                                Thorough
                              </button>
                            </Show>
                            <Show when={cloning.error()}>
                              {(error) => <p class="note-failed">{error()}</p>}
                            </Show>
                          </div>
                        </Show>
                        <Show when={small().length > 0}>
                          <div class="chat-small">
                            <span class="chat-small-label">Under the lines</span>
                            <For each={small()}>
                              {(one) => (
                                <button type="button" class="row" onClick={() => goTo(one.card, one.place)}>
                                  <span class="sq" data-tone="agent" />
                                  <span class="chat-small-place">{one.label}</span>
                                  <span class="chat-small-text">{one.text}</span>
                                </button>
                              )}
                            </For>
                          </div>
                        </Show>
                      </>
                    }
                    above={
                      <Show when={about()}>
                        {(on) => (
                          <div class="chat-on">
                            <span>on</span>
                            <button type="button" class="chat-on-what" onClick={() => aboutGo(on())}>
                              {aboutLabel(on())}
                            </button>
                            <button
                              type="button"
                              class="quiet chat-on-drop"
                              aria-label="Ask about the whole pull request instead"
                              onClick={() => setAbout()}
                            >
                              ×
                            </button>
                          </div>
                        )}
                      </Show>
                    }
                    onOpenFile={(path) => {
                      // A file the agent touched is in its own checkout. If the pull request changes it, show its diff.
                      const relative = path.startsWith(`${cwd}/`) ? path.slice(cwd.length + 1) : path;
                      if (review().files.some((f) => f.path === relative)) showFile(relative);
                    }}
                  />
                )}
              </Show>
            </div>
          </div>
        );
      }}
    </Show>
  );
}

/** Where a pull request stands, in a word. */
function stateOf(review: Review) {
  if (review.pr.isDraft && review.pr.status === 'active') return 'draft';
  return review.pr.status;
}

/** One thing a button's list offers. Its square has the colour of what it does. */
interface Choice {
  label: string;
  tone: string;
  /** It can't be undone: it is clicked twice. */
  sure?: boolean;
  run: () => unknown;
}

/** A block of colour that does one thing, with a list of the others behind its arrow. */
function Soft(props: {
  label: string;
  tone: string;
  /** How much of its colour it has: a wash, more of it, or all of it. */
  weight?: 'soft' | 'strong' | 'solid';
  title?: string;
  more: string;
  busy: boolean;
  choices: Choice[];
  onMain: () => void;
}) {
  const [listed, setListed] = createSignal(false);
  const [armed, setArmed] = createSignal<string>();
  let box!: HTMLDivElement;
  shutOnAway(
    listed,
    () => box,
    () => setListed(false),
  );
  createEffect(() => listed() || setArmed());
  return (
    <div class="softs" data-tone={props.tone} data-weight={props.weight ?? 'soft'} ref={box}>
      <button
        type="button"
        class="softs-main"
        data-alone={props.choices.length === 0 || undefined}
        title={props.title}
        disabled={props.busy}
        onClick={props.onMain}
      >
        {props.label}
      </button>
      <Show when={props.choices.length > 0}>
        <button
          type="button"
          class="softs-more"
          aria-label={props.more}
          aria-expanded={listed()}
          disabled={props.busy}
          onClick={() => setListed(!listed())}
        >
          <svg
            aria-hidden="true"
            width="11"
            height="11"
            viewBox="0 0 24 24"
            fill="none"
            stroke="currentColor"
            stroke-width="2.5"
          >
            <path d="M6 9l6 6 6-6" />
          </svg>
        </button>
      </Show>
      <Show when={listed()}>
        <div class="softs-list">
          <For each={props.choices}>
            {(choice) => (
              <button
                type="button"
                class="row"
                onClick={() => {
                  if (choice.sure && armed() !== choice.label) return setArmed(choice.label);
                  setListed(false);
                  void choice.run();
                }}
              >
                <span class="sq" data-tone={choice.tone} />
                <span classList={{ 'note-failed': armed() === choice.label }}>
                  {armed() === choice.label ? 'Sure?' : choice.label}
                </span>
              </button>
            )}
          </For>
        </div>
      </Show>
    </div>
  );
}

/** The two decisions: your vote, and what becomes of the pull request. Azure DevOps says who may do which. */
function Decide(props: { review: Review; dir: string; pr: number }) {
  const voting = createAction((value: number) => vote(props.dir, props.pr, value));
  const setting = createAction((to: PullTo) => setPull(props.dir, props.pr, to));
  const review = () => props.review;
  const mine = () => review().vote;
  const live = () => review().pr.status === 'active';
  const [sure, setSure] = createSignal(false);

  const votes = (): Choice[] => [
    { label: 'Approve with suggestions', tone: 'ok', run: () => voting.run(5) },
    { label: 'Wait for the author', tone: 'working', run: () => voting.run(-5) },
    { label: 'Reject', tone: 'failed', run: () => voting.run(-10) },
  ];
  const auto: Choice = {
    label: 'Auto-complete',
    tone: 'accent',
    run: () => setting.run('autoComplete'),
  };
  const noAuto: Choice = {
    label: 'Cancel auto-complete',
    tone: 'accent',
    run: () => setting.run('cancelAutoComplete'),
  };
  const toDraft: Choice = { label: 'Draft', tone: 'faint', run: () => setting.run('draft') };
  const abandon: Choice = { label: 'Abandon', tone: 'failed', sure: true, run: () => setting.run('abandon') };

  return (
    <>
      <Show when={voting.error() ?? setting.error()}>
        {(error) => <span class="note-failed pr-late">{error()}</span>}
      </Show>
      <Show when={live()}>
        <Soft
          label={voteWord(mine()).word}
          tone={mine() === 0 ? 'ok' : voteWord(mine()).tone}
          weight={mine() >= 10 ? 'solid' : mine() === 0 ? 'soft' : 'strong'}
          title={mine() === 0 ? undefined : 'Click to take your vote back'}
          more="Other votes"
          busy={voting.busy()}
          choices={votes()}
          onMain={() => void voting.run(mine() === 0 ? 10 : 0)}
        />
      </Show>
      <Show when={live() && !review().pr.isDraft}>
        <Soft
          label={sure() ? 'Sure?' : 'Complete'}
          tone={sure() ? 'failed' : 'accent'}
          weight={sure() ? 'strong' : 'solid'}
          title={`Squash into ${review().pr.targetBranch}, delete the branch, close the tickets`}
          more="More"
          busy={setting.busy()}
          choices={[auto, noAuto, toDraft, abandon]}
          onMain={() => {
            // What can't be undone is clicked twice.
            if (!sure()) {
              setSure(true);
              setTimeout(() => setSure(false), 4000);
              return;
            }
            setSure(false);
            void setting.run('complete');
          }}
        />
      </Show>
      <Show when={live() && review().pr.isDraft}>
        <Soft
          label="Ready"
          tone="accent"
          title="Takes it out of draft"
          more="More"
          busy={setting.busy()}
          choices={[abandon]}
          onMain={() => void setting.run('ready')}
        />
      </Show>
      <Show when={review().pr.status === 'abandoned'}>
        <Soft
          label="Reactivate"
          tone="accent"
          more="More"
          busy={setting.busy()}
          choices={[]}
          onMain={() => void setting.run('reactivate')}
        />
      </Show>
    </>
  );
}

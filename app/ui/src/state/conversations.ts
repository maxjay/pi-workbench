// Conversations with an agent: the ones open in the page, kept up to date
// from wbd's events, and each folder's list of them.

import { createStore } from 'solid-js/store';
import { ask, onEvent } from '../daemon';
import type { Agent } from '../protocol/Agent';
import type { Conversation } from '../protocol/Conversation';
import type { Entry } from '../protocol/Entry';
import type { Offer } from '../protocol/Offer';
import type { Picture } from '../protocol/Picture';
import { persisted, persistedStore } from './persisted';

interface Open {
  state: Conversation;
  entries: Entry[];
}

/** The conversations the page has opened, by id. */
const [open, setOpen] = createStore<Record<string, Open>>({});
/** Each folder's conversations, the latest first, as last listed. */
const [lists, setLists] = createStore<Record<string, Conversation[]>>({});

export { lists, open };

onEvent((event) => {
  if (event.event === 'ready') {
    // The page was away, or wbd started again: each open conversation is read as it is now.
    for (const id of Object.keys(open)) {
      ask({ method: 'conversation.open', params: { id } }, 'conversation')
        .then((view) => setOpen(id, { state: view.state, entries: view.entries }))
        .catch(() => setOpen(id, 'state', { busy: false, ask: null }));
    }
    return;
  }
  if (event.event !== 'conversation') return;
  for (const change of event.changes) {
    if (change.kind === 'entry') {
      if (open[event.id]) setOpen(event.id, 'entries', change.index, change.entry);
      continue;
    }
    if (open[event.id]) setOpen(event.id, 'state', change.state);
    const list = lists[change.state.cwd];
    const at = list?.findIndex((c) => c.id === event.id) ?? -1;
    if (at >= 0) setLists(change.state.cwd, at, change.state);
  }
});

/** Asks wbd for a folder's conversations again. */
export async function refreshList(cwd: string) {
  const { list } = await ask({ method: 'conversations.list', params: { cwd } }, 'conversations');
  setLists(cwd, list);
}

/**
 * Starts a conversation with what you wrote, on the model and effort last picked. Returns its id.
 * `brief` is what the agent is told before anything you write.
 */
export async function start(
  agent: Agent,
  cwd: string,
  text: string,
  brief: string | null = null,
  pictures: Picture[] = [],
) {
  const params = { agent, cwd, text, ...picks[agent], brief, pictures };
  const view = await ask({ method: 'conversation.start', params }, 'conversation');
  setOpen(view.state.id, { state: view.state, entries: view.entries });
  setLists(cwd, [view.state, ...(lists[cwd] ?? [])]);
  return view.state.id;
}

/** Reads a conversation into the page, unless it is there already. */
export async function show(id: string) {
  if (open[id]) return;
  const view = await ask({ method: 'conversation.open', params: { id } }, 'conversation');
  setOpen(id, { state: view.state, entries: view.entries });
}

export const send = (id: string, text: string, pictures: Picture[] = []) =>
  ask({ method: 'conversation.send', params: { id, text, pictures } }, 'done');

/**
 * What the agent ends its turn with: the last thing it wrote after entry `from`.
 * Resolves when the turn is over. Rejects if the agent stopped.
 */
export function turnEnd(id: string, from: number): Promise<string> {
  const last = () =>
    open[id]?.entries
      .slice(from)
      .filter((entry) => entry.kind === 'text')
      .at(-1)?.text ?? '';
  return new Promise((resolve, reject) => {
    // The turn may have started, or even ended, before this listens.
    let started = open[id]?.state.busy ?? false;
    if (!started && last()) return resolve(last());
    const off = onEvent((event) => {
      if (event.event !== 'conversation' || event.id !== id) return;
      const state = open[id]?.state;
      if (!state) return;
      started ||= state.busy;
      if (state.stopped) {
        off();
        reject(new Error(state.stopped));
      } else if (started && !state.busy && !state.ask) {
        off();
        resolve(last());
      }
    });
  });
}

export const stop = (id: string) => ask({ method: 'conversation.stop', params: { id } }, 'done');

/** Answers what the agent asked. `answer` is null when you dismiss the question. */
export const answer = (id: string, question: string, answer: string | null) =>
  ask({ method: 'conversation.answer', params: { id, ask: question, answer } }, 'done');

export const agentName: Record<Agent, string> = { pi: 'Pi', claude: 'Claude Code' };

/** The agent a new conversation starts with. Kept in the window's own storage. */
const [defaultAgent, setDefaultAgent] = persisted<Agent>('agent', 'pi');

export { defaultAgent, setDefaultAgent };

/** Where a folder's conversations stand, for its tab: asking beats working. */
export function standing(cwd: string): 'asking' | 'working' | undefined {
  const here = [...(lists[cwd] ?? []), ...Object.values(open).map((o) => o.state)].filter(
    (c) => c.cwd === cwd,
  );
  if (here.some((c) => c.ask)) return 'asking';
  return here.some((c) => c.busy) ? 'working' : undefined;
}

/** A model and an effort. Null is the agent's own. */
export interface Picked {
  model: string | null;
  effort: string | null;
}

/** What each agent offers, as last asked. */
const [offers, setOffers] = createStore<Partial<Record<Agent, Offer>>>({});
/** Why an agent could not be asked, when it was last asked. */
const [offerFailed, setOfferFailed] = createStore<Partial<Record<Agent, string>>>({});
/** Each agent being asked now, so two askers share one answer. */
const offering = new Map<Agent, Promise<Offer>>();

export { offerFailed, offers };

/**
 * Asks an agent what it offers: its models, their efforts, whether it is signed in. The agent
 * is started to be asked, which is slow, so this is for when it was never asked, or you say to.
 */
export function askOffer(agent: Agent) {
  const going = offering.get(agent);
  if (going) return going;
  const asked = ask({ method: 'agent.offer', params: { agent } }, 'offer')
    .then((offer) => {
      setOffers(agent, offer);
      setOfferFailed(agent, undefined);
      return offer;
    })
    .catch((err: unknown) => {
      setOfferFailed(agent, err instanceof Error ? err.message : String(err));
      throw err;
    })
    .finally(() => offering.delete(agent));
  offering.set(agent, asked);
  return asked;
}

/** Asks an agent what it offers if it was never asked. One that failed is asked again only when you say. */
export function knowOffer(agent: Agent) {
  if (!offers[agent] && offerFailed[agent] === undefined) void askOffer(agent).catch(() => {});
}

/** What a new conversation with each agent starts on: what you last picked. Kept in the window's own storage. */
const [picks, setPicks] = persistedStore<Record<Agent, Picked>>('picks', {
  pi: { model: null, effort: null },
  claude: { model: null, effort: null },
});

export { picks };

export const pick = (agent: Agent, picked: Picked) => setPicks(agent, picked);

/** Changes a conversation's model and effort. New conversations with its agent start on them too. */
export async function setPicked(id: string, agent: Agent, picked: Picked) {
  await ask({ method: 'conversation.set', params: { id, ...picked } }, 'done');
  if (open[id]) setOpen(id, 'state', picked);
  pick(agent, picked);
}

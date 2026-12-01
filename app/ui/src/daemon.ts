// The one connection to wbd. Everything the page knows comes through here:
// `ask` sends a call and resolves with its answer, `onEvent` hears what wbd
// says on its own. JSON-RPC 2.0, one object per WebSocket message.
//
// wbd is a daemon in WSL, run by systemd, on 127.0.0.1:7140. The app's page
// talks to it there. In a plain browser (`npm run dev`) the dev server passes
// the messages through. While wbd isn't there, the page tries again now and
// then, and carries on when it is.

import { createSignal } from 'solid-js';
import { desktop } from './host';
import type { Answer } from './protocol/Answer';
import type { Call } from './protocol/Call';
import type { Event } from './protocol/Event';
import type { Failure } from './protocol/Failure';
import type { FailureKind } from './protocol/FailureKind';

type Status = 'connecting' | 'ready' | 'down';

/** A call that got no answer: wbd refused it (then `kind` says why), or wbd went away. */
export class DaemonError extends Error {
  constructor(
    message: string,
    readonly kind?: FailureKind,
  ) {
    super(message);
  }
}

/** One line from wbd: an answer, a refusal, or an event. */
interface Line {
  id?: number | null;
  result?: Answer;
  error?: Failure;
  method?: string;
  params?: Event;
}

const [status, setStatus] = createSignal<Status>('connecting');
/** Why wbd is down, while it is. */
const [stopReason, setStopReason] = createSignal<string>();

export { status, stopReason };

const waiting = new Map<number, { resolve: (answer: Answer) => void; reject: (err: DaemonError) => void }>();
const listeners = new Set<(event: Event) => void>();
let nextId = 1;
/** Sends one line, once there is a way to. Until then lines wait in `unsent`. */
let send: ((line: string) => void) | undefined;
const unsent: string[] = [];

/** Sends a call and resolves with the answer of the kind it expects. */
export async function ask<K extends Answer['kind']>(
  call: Call,
  kind: K,
): Promise<Extract<Answer, { kind: K }>> {
  const id = nextId++;
  const line = JSON.stringify({ jsonrpc: '2.0', id, ...call });
  const answer = await new Promise<Answer>((resolve, reject) => {
    waiting.set(id, { resolve, reject });
    if (send) send(line);
    else unsent.push(line);
  });
  if (answer.kind !== kind) throw new DaemonError(`expected ${kind}, got ${answer.kind}`);
  return answer as Extract<Answer, { kind: K }>;
}

export function onEvent(listener: (event: Event) => void): () => void {
  listeners.add(listener);
  return () => listeners.delete(listener);
}

/** Counts the times the page connected: something that missed what wbd said while away asks again. */
const [connection, setConnection] = createSignal(0);

export { connection };

/** Where wbd listens. */
const PORT = 7140;
/** How long the page waits before it tries again, while wbd isn't there. */
const AGAIN = 2000;
let again: ReturnType<typeof setTimeout> | undefined;

/** Connects to wbd. While it isn't there, it tries again every few seconds. */
export async function connect() {
  clearTimeout(again);
  // Trying again while down says nothing new: the page stays down until wbd answers.
  if (status() !== 'down') setStatus('connecting');
  try {
    send = await open(desktop ? `ws://127.0.0.1:${PORT}/` : `ws://${location.host}/wbd`);
    for (const line of unsent.splice(0)) send(line);
  } catch (err) {
    down(err instanceof Error ? err.message : String(err));
  }
}

function receive(text: string) {
  const line = JSON.parse(text) as Line;
  if (line.method === 'event' && line.params) {
    if (line.params.event === 'ready') {
      setStatus('ready');
      setStopReason();
      setConnection((n) => n + 1);
    }
    for (const listener of listeners) listener(line.params);
    return;
  }
  if (typeof line.id !== 'number') return;
  const call = waiting.get(line.id);
  waiting.delete(line.id);
  if (line.error) call?.reject(new DaemonError(line.error.message, line.error.data.kind));
  else if (line.result) call?.resolve(line.result);
}

/** wbd isn't there: nothing asked will be answered until it is. */
function down(reason: string) {
  send = undefined;
  setStatus('down');
  setStopReason(reason);
  for (const call of waiting.values()) call.reject(new DaemonError(reason));
  waiting.clear();
  unsent.length = 0;
  clearTimeout(again);
  again = setTimeout(() => void connect(), AGAIN);
}

/** Opens the WebSocket. Resolves with how to send, once it is open. */
function open(url: string) {
  return new Promise<(line: string) => void>((resolve, reject) => {
    const socket = new WebSocket(url);
    let opened = false;
    socket.onopen = () => {
      opened = true;
      resolve((line) => socket.send(line));
    };
    socket.onmessage = (e) => receive(String(e.data));
    socket.onclose = (e) => {
      if (!opened) return reject(new Error(e.reason || "wbd isn't running in WSL"));
      down(e.reason || 'wbd stopped');
    };
  });
}

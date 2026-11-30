// The one connection to wbd. Everything the page knows comes through here:
// `ask` sends a call and resolves with its answer, `onEvent` hears what wbd
// says on its own. JSON-RPC 2.0, one object per WebSocket message.
//
// wbd is a daemon in WSL, and the page talks to it directly. In the app, the
// window starts it (`wbd start`) and says where it listens. In a plain browser
// (`npm run dev`), the dev server does that and passes the messages through.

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

/** Starts wbd, unless it runs, and connects to it. Call it again to start over. */
export async function connect() {
  setStatus('connecting');
  setStopReason();
  try {
    const url = desktop ? await addressFromApp(desktop) : `ws://${location.host}/wbd`;
    send = await reach(url);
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

/** wbd stopped: nothing asked will be answered. */
function down(reason: string) {
  send = undefined;
  setStatus('down');
  setStopReason(reason);
  for (const call of waiting.values()) call.reject(new DaemonError(reason));
  waiting.clear();
  unsent.length = 0;
}

/**
 * Opens the WebSocket, trying again for a few seconds: WSL makes a port that was just opened
 * reachable from Windows a moment after it opens.
 */
async function reach(url: string) {
  const until = Date.now() + 5000;
  for (;;) {
    try {
      return await open(url);
    } catch (err) {
      if (Date.now() > until) throw err;
      await new Promise((wait) => setTimeout(wait, 250));
    }
  }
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
      if (!opened) return reject(new Error(e.reason || "couldn't reach wbd"));
      // A page that was working connects again at once: wbd may only have been replaced.
      const was = status() === 'ready';
      down(e.reason || 'wbd stopped');
      if (was) setTimeout(() => void connect(), 500);
    };
  });
}

/** Where wbd listens, as `wbd start` printed it. */
interface Address {
  port: number;
  token: string;
}

/** The app's answer to `start`, while the page waits for it. */
let starting: { resolve: (address: Address) => void; reject: (err: Error) => void } | undefined;
/** The app's messages are listened for once, however often wbd is started. */
let hearing = false;

/** Asks the window to start wbd, unless it runs. Resolves with where to connect. */
async function addressFromApp(host: NonNullable<typeof desktop>) {
  if (!hearing) {
    host.addEventListener('message', ({ data }) => {
      const waiting = starting;
      starting = undefined;
      if (data.startsWith('address:')) waiting?.resolve(JSON.parse(data.slice(8)) as Address);
      else if (data.startsWith('exit:')) waiting?.reject(new Error(data.slice(5)));
    });
    hearing = true;
  }
  const address = await new Promise<Address>((resolve, reject) => {
    starting = { resolve, reject };
    host.postMessage('start');
  });
  return `ws://127.0.0.1:${address.port}/?token=${encodeURIComponent(address.token)}`;
}

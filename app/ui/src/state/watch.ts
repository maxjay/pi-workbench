// What wbd watches on disk: the codespace on screen, its repos, the folders open in its tree and
// the files open in its editor. wbd says when any of it changes, with a `changed` event, so
// nothing is asked again on a timer. One codespace at a time: the one whose tab is shown.

import { ask, onEvent } from '../daemon';
import type { Call } from '../protocol/Call';

type Watched = Extract<Call, { method: 'watch' }>['params'];

/** The codespace watched, and what of it. */
let current: { owner: string; watched: Watched } | undefined;
/** What wbd was last told, so the same is not told twice. */
let told = '';

function tell(watched: Watched) {
  const line = JSON.stringify(watched);
  if (line === told) return;
  told = line;
  void ask({ method: 'watch', params: watched }, 'done').catch(() => {
    told = '';
  });
}

/** Watches what codespace `owner` shows, instead of what was watched. */
export function watch(owner: string, watched: Watched) {
  current = { owner, watched };
  tell(watched);
}

/** Stops watching, if what is watched is `owner`'s. */
export function unwatch(owner: string) {
  if (current?.owner !== owner) return;
  current = undefined;
  tell({ dir: null, repos: [], folders: [], files: [] });
}

// A wbd that started again knows nothing of what was watched.
onEvent((event) => {
  if (event.event !== 'ready') return;
  told = '';
  if (current) tell(current.watched);
});

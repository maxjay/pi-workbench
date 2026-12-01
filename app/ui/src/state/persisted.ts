// What the window keeps for itself across restarts, in its own storage.
// What is not there, or will not read, is the empty one's, so a missing
// field or a broken entry never stops the page.

import { createSignal } from 'solid-js';
import { createStore, type SetStoreFunction } from 'solid-js/store';

function kept<T>(key: string, empty: T): T {
  try {
    const raw = localStorage.getItem(key);
    if (raw === null) return empty;
    let saved: unknown;
    try {
      saved = JSON.parse(raw);
    } catch {
      // A word kept as it is, from before what is kept was JSON.
      saved = raw;
    }
    if (saved === null || typeof saved !== typeof empty || Array.isArray(saved) !== Array.isArray(empty))
      return empty;
    return typeof empty === 'object' && !Array.isArray(empty) ? { ...empty, ...saved } : (saved as T);
  } catch {
    return empty;
  }
}

const keep = (key: string, value: unknown) => localStorage.setItem(key, JSON.stringify(value));

/** A signal kept under `key`. */
export function persisted<T>(key: string, empty: T): [() => T, (next: T) => void] {
  const [value, setValue] = createSignal<T>(kept(key, empty));
  return [
    value,
    (next) => {
      keep(key, next);
      setValue(() => next);
    },
  ];
}

/** A store kept under `key`: each change to it is kept. `tidy` mends what was kept as it is read. */
export function persistedStore<T extends object>(
  key: string,
  empty: T,
  tidy = (saved: T) => saved,
): [T, SetStoreFunction<T>] {
  const [store, setStore] = createStore<T>(tidy(kept(key, empty)));
  const set = (...args: unknown[]) => {
    (setStore as (...args: unknown[]) => void)(...args);
    keep(key, store);
  };
  return [store, set as SetStoreFunction<T>];
}

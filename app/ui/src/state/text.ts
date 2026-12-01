// How big text is drawn, everywhere: in the lists, the chat, the editor and
// the terminals. Ctrl with the wheel, or Ctrl = and Ctrl -, makes it bigger
// or smaller, and Ctrl 0 puts it back. What is around the text stays as it
// is. Kept for good.

import { persisted } from './persisted';

const LEAST = 0.7;
const MOST = 2;
/** One step of the keys. */
const STEP = 0.1;

const [text, keep] = persisted('text-size', 1);

/** How big text is, against how it was drawn first: 1 is as it was. */
export { text };

function set(next: number) {
  const size = Math.round(Math.min(MOST, Math.max(LEAST, next)) * 100) / 100;
  if (size !== text()) keep(size);
  document.documentElement.style.setProperty('--text', String(size));
}

/** Puts the kept size on the page, and listens for the wheel and the keys. */
export function showText() {
  set(text());
  // The wheel: a notch of a mouse is about a tenth, and a touchpad's pinch, in many small
  // moves, as much as it moves.
  window.addEventListener(
    'wheel',
    (e) => {
      if (!e.ctrlKey) return;
      e.preventDefault();
      set(text() * Math.exp(-e.deltaY / 1000));
    },
    { passive: false },
  );
  window.addEventListener('keydown', (e) => {
    if (!(e.ctrlKey || e.metaKey) || e.altKey) return;
    if (e.key === '=' || e.key === '+') set(text() + STEP);
    else if (e.key === '-') set(text() - STEP);
    else if (e.key === '0') set(1);
    else return;
    e.preventDefault();
  });
}

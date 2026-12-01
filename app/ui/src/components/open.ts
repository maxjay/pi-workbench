// Opens a link in your own browser. The workbench has none of its own.

import { desktop } from '../host';

export function openUrl(url: string) {
  if (!url.startsWith('https://')) return;
  if (desktop) {
    desktop.postMessage(`open:${url}`);
  } else {
    window.open(url, '_blank', 'noopener');
  }
}

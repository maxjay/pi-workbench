// Development only: lets the page run in a plain browser, outside the app.
// `npm run dev` starts the wbd daemon unless it runs (`wbd start`), and passes
// the page's WebSocket at /wbd through to it, the way the app's page talks to
// it directly.
//
// It runs the same wbd the app does: the one on your PATH, in WSL on Windows.
// WBD names another one (on Windows, a path inside WSL).

import { execFile } from 'node:child_process';
import type { Plugin } from 'vite';
import { WebSocket, WebSocketServer } from 'ws';

/** Where the daemon listens, as `wbd start` prints it. */
interface Address {
  port: number;
  token: string;
}

function start(): Promise<Address> {
  const path = process.env.WBD;
  // A login shell, so wbd gets the PATH your terminal has.
  const [file, args] =
    process.platform === 'win32'
      ? ['wsl.exe', ['-e', 'sh', '-lc', 'exec "$0" start', path ?? 'wbd']]
      : [path ?? 'wbd', ['start']];
  return new Promise((resolve, reject) => {
    execFile(file, args, (err, stdout, stderr) => {
      if (err) return reject(new Error(stderr.trim().split('\n').at(-1) || err.message));
      resolve(JSON.parse(stdout) as Address);
    });
  });
}

/** Connects, passing what wbd says to `hear` from the start: it says `ready` the moment it opens. */
function open(address: Address, hear: (line: string) => void): Promise<WebSocket> {
  return new Promise((resolve, reject) => {
    const wbd = new WebSocket(`ws://127.0.0.1:${address.port}/?token=${address.token}`);
    wbd.on('message', (data) => hear(data.toString()));
    wbd.once('open', () => resolve(wbd));
    wbd.once('error', reject);
  });
}

/** Connects, trying again for a few seconds: WSL makes a port that was just opened reachable from Windows a moment after. */
async function reach(address: Address, hear: (line: string) => void) {
  const until = Date.now() + 5000;
  for (;;) {
    try {
      return await open(address, hear);
    } catch (err) {
      if (Date.now() > until) throw err;
      await new Promise((wait) => setTimeout(wait, 250));
    }
  }
}

/** A close reason fits in a control frame. */
const reason = (text: string) => text.slice(0, 120);

export function bridge(): Plugin {
  return {
    name: 'wbd-bridge',
    apply: 'serve',
    configureServer(server) {
      const sockets = new WebSocketServer({ noServer: true });
      server.httpServer?.on('upgrade', (req, socket, head) => {
        if (req.url !== '/wbd') return;
        sockets.handleUpgrade(req, socket, head, async (page) => {
          // What the page says before wbd is reached waits.
          const waiting: string[] = [];
          let wbd: WebSocket | undefined;
          page.on('message', (data) => {
            if (wbd) wbd.send(data.toString());
            else waiting.push(data.toString());
          });
          page.on('close', () => wbd?.close());
          try {
            wbd = await reach(await start(), (line) => page.send(line));
          } catch (err) {
            page.close(1011, reason(`couldn't reach wbd: ${(err as Error).message}`));
            return;
          }
          for (const line of waiting.splice(0)) wbd.send(line);
          wbd.on('error', (err) => console.error(`wbd: ${err.message}`));
          wbd.on('close', () => page.close(1000, 'wbd stopped'));
          if (page.readyState !== WebSocket.OPEN) wbd.close();
        });
      });
    },
  };
}

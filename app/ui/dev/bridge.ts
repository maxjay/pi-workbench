// Development only: lets the page run in a plain browser, outside the app.
// `npm run dev` passes the page's WebSocket at /wbd through to the wbd daemon
// on 127.0.0.1:7140 (WBD_PORT moves it), the way the app's page talks to it
// directly. wbd runs on its own, in WSL: `scripts/wbd.sh` builds and restarts it.

import type { Plugin } from 'vite';
import { WebSocket, WebSocketServer } from 'ws';

const PORT = Number(process.env.WBD_PORT ?? 7140);

/** Connects, passing what wbd says to `hear` from the start: it says `ready` the moment it opens. */
function open(hear: (line: string) => void): Promise<WebSocket> {
  return new Promise((resolve, reject) => {
    const wbd = new WebSocket(`ws://127.0.0.1:${PORT}/`);
    wbd.on('message', (data) => hear(data.toString()));
    wbd.once('open', () => resolve(wbd));
    wbd.once('error', reject);
  });
}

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
            wbd = await open((line) => page.send(line));
          } catch {
            page.close(1011, "wbd isn't running in WSL");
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

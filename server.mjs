#!/usr/bin/env node
// Untether: a website on this laptop only (127.0.0.1) that shows and controls an Android phone over Wi-Fi.
//   npm start            then open http://127.0.0.1:4190/
//   PORT=4191 npm start  another port (drag the bookmark again: it carries the address)
import { createServer } from 'node:http';
import { readFileSync } from 'node:fs';
import { fileURLToPath } from 'node:url';
import { WebSocketServer } from 'ws';
import { Adb, findAdb } from './lib/adb.mjs';
import { Session } from './lib/session.mjs';

const PORT = Number(process.env.PORT ?? 4190);
const HOSTS = [`127.0.0.1:${PORT}`, `localhost:${PORT}`];
const file = (name) => readFileSync(fileURLToPath(new URL(`./public/${name}`, import.meta.url)));
const FILES = { '/': ['index.html', 'text/html'], '/app.js': ['app.js', 'text/javascript'], '/pace.js': ['pace.js', 'text/javascript'], '/h264.js': ['h264.js', 'text/javascript'], '/style.css': ['style.css', 'text/css'] };

const path = findAdb();
const adb = path ? new Adb(path, Number(process.env.UNTETHER_ADB_PORT ?? 5047)) : null;

const web = createServer((req, res) => {
  const hit = HOSTS.includes(req.headers.host ?? '') && req.method === 'GET' && FILES[(req.url ?? '').split('?')[0]];
  if (!hit) return res.writeHead(404).end();
  res.writeHead(200, {
    'content-type': `${hit[1]}; charset=utf-8`,
    'cache-control': 'no-store',
    'x-content-type-options': 'nosniff',
    'content-security-policy': `default-src 'none'; script-src 'self'; style-src 'self'; connect-src ${HOSTS.map((h) => `ws://${h}`).join(' ')}; base-uri 'none'; form-action 'none'; frame-ancestors 'none'`,
  });
  res.end(file(hit[0]));
});

// Only this website's own page may talk to the helper: another site in the browser has another Origin and is refused.
const sockets = new WebSocketServer({ noServer: true, maxPayload: 4096 });
web.on('upgrade', (req, socket, head) => {
  const host = req.headers.host ?? '';
  if (req.url !== '/link' || !HOSTS.includes(host) || req.headers.origin !== `http://${host}`) return socket.end('HTTP/1.1 403 Forbidden\r\n\r\n');
  sockets.handleUpgrade(req, socket, head, (ws) => join(ws));
});

let current = null;
async function join(ws) {
  const before = current;
  const session = new Session(adb, {
    send: (m) => ws.readyState === 1 && ws.send(JSON.stringify(m)),
    sendVideo: (d) => {
      if (ws.readyState !== 1) return;
      if (ws.bufferedAmount > 6e6) return session.restartVideo('page far behind'); // the page is far behind: start again from a fresh picture
      ws.send(d);
    },
    idleMs: Number(process.env.UNTETHER_IDLE_MS ?? 5 * 60_000),
  });
  session.log = (text) => console.log(`${new Date().toTimeString().slice(0, 8)}  ${text}`);
  current = { ws, session };
  ws.on('message', (data, binary) => {
    if (binary) return;
    let m;
    try {
      m = JSON.parse(String(data));
    } catch {
      return;
    }
    if (current?.ws === ws) void session.handle(m);
  });
  ws.on('close', () => {
    void session.stop();
    if (current?.ws === ws) current = null;
  });
  ws.on('error', () => {});
  if (before) {
    before.ws.close(4001, 'opened somewhere else');
    await before.session.stop(); // one window at a time holds the phone
  }
  session.tell();
}

web.on('error', (e) => {
  console.error(e.code === 'EADDRINUSE' ? `Port ${PORT} is in use. Untether may already be running: open http://127.0.0.1:${PORT}/` : e.message);
  process.exit(1);
});
web.listen(PORT, '127.0.0.1', () => {
  console.log(`Untether is ready: http://127.0.0.1:${PORT}/`);
  console.log(path ? `Using adb at ${path}` : 'adb was not found. The page says how to get it.');
  console.log('Press Ctrl+C to stop.');
});

let ending = false;
async function end() {
  if (ending) process.exit(0);
  ending = true;
  if (current) await current.session.stop();
  if (adb) await adb.run(['kill-server'], 4000); // only our own adb service, on our own port
  process.exit(0);
}
process.on('SIGINT', end);
process.on('SIGTERM', end);

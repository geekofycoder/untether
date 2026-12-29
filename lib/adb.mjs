// Runs Google's `adb`, which does the pairing and the encrypted Wi-Fi link. It gets its own background service on its own
// port, so an adb that is already running for something else is never touched.
import { execFile, spawn } from 'node:child_process';
import { existsSync } from 'node:fs';
import { homedir } from 'node:os';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { parseGateway } from './rules.mjs';

const exe = process.platform === 'win32' ? 'adb.exe' : 'adb';

export function findAdb() {
  if (process.env.UNTETHER_ADB) return process.env.UNTETHER_ADB;
  const places = [
    fileURLToPath(new URL(`../platform-tools/${exe}`, import.meta.url)),
    ...(process.env.PATH ?? '').split(process.platform === 'win32' ? ';' : ':').filter(Boolean).map((p) => join(p, exe)),
    join('/opt/homebrew/bin', exe),
    join(homedir(), 'Library/Android/sdk/platform-tools', exe),
    join(process.env.LOCALAPPDATA ?? homedir(), 'Android/Sdk/platform-tools', exe),
  ];
  return places.find((p) => existsSync(p)) ?? null;
}

export class Adb {
  constructor(path, port) {
    this.path = path;
    this.base = ['-P', String(port)];
    this.env = { ...process.env, ADB_MDNS_AUTO_CONNECT: '0' };
  }
  /** Runs one command to its end. Never throws: {ok, text}. */
  run(args, timeout = 15_000) {
    return new Promise((resolve) => {
      execFile(this.path, [...this.base, ...args], { timeout, env: this.env, windowsHide: true, maxBuffer: 8e6 }, (error, out, err) => resolve({ ok: !error, late: !!error?.killed, text: `${out}${err}`.trim() }));
    });
  }
  /** Starts a command that keeps running. */
  start(args) {
    return spawn(this.path, [...this.base, ...args], { env: this.env, windowsHide: true });
  }
}

/** Only reads this laptop's own network settings; nothing is sent to that address. */
export function gateway() {
  const [cmd, args] = process.platform === 'darwin' ? ['/sbin/route', ['-n', 'get', 'default']] : process.platform === 'win32' ? ['route', ['print', '-4', '0.0.0.0']] : ['ip', ['route', 'show', 'default']];
  return new Promise((resolve) => execFile(cmd, args, { timeout: 3000, windowsHide: true }, (error, out) => resolve(error ? '' : parseGateway(out))));
}

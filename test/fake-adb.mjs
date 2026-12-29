#!/usr/bin/env node
// Stands in for adb and a phone. State lives in files in $FAKE: log (every command), hands (what the phone's shell was told),
// size (1080x2400), mode (ok | gone | norecord | noinject), portrait.h264 / landscape.h264 (real video).
import { appendFileSync, existsSync, readFileSync } from 'node:fs';
const F = process.env.FAKE;
const get = (n, d = '') => (existsSync(`${F}/${n}`) ? readFileSync(`${F}/${n}`, 'utf8').trim() : d);
let a = process.argv.slice(2);
appendFileSync(`${F}/log`, a.join(' ') + '\n');
if (a[0] === '-P') a = a.slice(2);
if (a[0] === '-s') a = a.slice(2);
const mode = get('mode', 'ok');
const out = (s, code = 0) => { console.log(s); process.exit(code); };
const cmd = a.join(' ');
if (a[0] === 'mdns') await new Promise((r) => setTimeout(r, Number(get('slow', '0'))));
if (a[0] === 'mdns') out('List of discovered mdns services\nadb-TEST-x\t_adb-tls-connect._tcp\t192.168.1.25:37123');
if (a[0] === 'pair') out(a[2] === '123456' ? `Successfully paired to ${a[1]} [guid=adb-TEST-x]` : 'Failed: Wrong password or connection was dropped.', a[2] === '123456' ? 0 : 1);
if (a[0] === 'connect') out(a[1] === '192.168.1.25:37123' ? `connected to ${a[1]}` : `failed to connect to ${a[1]}`);
if (a[0] === 'disconnect' || a[0] === 'kill-server') out('');
if (mode === 'gone') out('error: device offline', 1);
if (cmd === 'shell') {
  process.stdin.on('data', (d) => {
    appendFileSync(`${F}/hands`, d);
    if (get('mode') === 'noinject') console.error('java.lang.SecurityException: Injecting input events requires the caller to have the INJECT_EVENTS permission.');
  });
  process.stdin.on('end', () => process.exit(0));
} else if (cmd.includes('dumpsys')) out(`  Display: mDisplayId=0\n    init=1080x2400 420dpi cur=${get('size', '1080x2400')} app=1080x2300`);
else if (cmd.includes('getprop')) out('Pixel Test\n35');
else if (a[0] === 'exec-out' && mode === 'wifi') {
  // 60 pictures a second that never stop, over a Wi-Fi link that hangs for a moment again and again, often in the middle of a picture
  const pics = JSON.parse(readFileSync(`${F}/wifi.json`)).map((b) => Buffer.from(b, 'base64'));
  const HANGS = [0, 0, 60, 0, 130, 0, 0, 180, 0, 90, 0, 0, 0, 320, 0, 70];
  const t0 = Date.now();
  let i = 0, turn = 0, rest = Buffer.alloc(0);
  const step = () => {
    const due = Math.min(pics.length, Math.floor((Date.now() - t0) * 0.06));
    const now = Buffer.concat([rest, ...pics.slice(i, due)]);
    i = due;
    const hang = HANGS[turn++ % HANGS.length];
    const cut = hang && now.length > 40 ? Math.floor(now.length * 0.6) : now.length;
    process.stdout.write(now.subarray(0, cut));
    rest = now.subarray(cut);
    if (i >= pics.length && !rest.length) process.exit(0);
    setTimeout(step, 30 + hang);
  };
  step();
} else if (a[0] === 'exec-out') {
  if (mode === 'norecord') out('ERROR: unable to configure video/avc codec', 1);
  const [w, h] = get('size', '1080x2400').split('x').map(Number);
  process.stdout.write(readFileSync(`${F}/${w > h ? 'landscape' : 'portrait'}.h264`));
  setInterval(() => {}, 1000);
} else out('');

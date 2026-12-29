// How the picture holds up on uneven Wi-Fi: 60 moving pictures a second, hanging for up to 0.3 s again and again, for 15 seconds.
// Prints how long the picture stood still at worst, how far behind it was, and how often the recording had to be started again.
import { spawn } from 'node:child_process';
import { mkdtempSync, readFileSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { chromium } from 'playwright-core';
const F = mkdtempSync(join(tmpdir(), 'untether-wifi-'));
const PORT = 4194;
const root = fileURLToPath(new URL('..', import.meta.url));
const h = spawn(process.execPath, ['server.mjs'], { cwd: root, env: { ...process.env, PORT, FAKE: F, UNTETHER_ADB: join(root, 'test/fake-adb.mjs') } });
await new Promise((r) => h.stdout.on('data', (d) => /ready/.test(d) && r()));
const b = await chromium.launch({ executablePath: process.env.CHROME ?? '/Applications/Google Chrome.app/Contents/MacOS/Google Chrome', headless: true });
let bad = true;
try {
  const page = await b.newPage({ viewport: { width: 420, height: 860 } });
  await page.goto(`http://127.0.0.1:${PORT}/`);
  // one complete picture at the start and then none for 20 s, as a phone's recorder does (it sends one every 10 s). The picture's number is a row of 12 black or white boxes.
  const pics = await page.evaluate(async () => {
    const w = 464, h = 1024, c = new OffscreenCanvas(w, h), x = c.getContext('2d', { willReadFrequently: true }), out = [];
    const enc = new VideoEncoder({ output: (k) => { const b = new Uint8Array(k.byteLength); k.copyTo(b); let s = ''; for (const n of b) s += String.fromCharCode(n); out.push(btoa(s)); }, error: (e) => { throw e; } });
    enc.configure({ codec: 'avc1.42001f', width: w, height: h, bitrate: 4e6, framerate: 60, avc: { format: 'annexb' }, latencyMode: 'realtime' });
    for (let i = 0; i < 1200; i++) {
      x.fillStyle = '#345'; x.fillRect(0, 0, w, h);
      for (let k = 0; k < 40; k++) { x.fillStyle = `hsl(${k * 37} 70% 50%)`; x.fillRect((k * 53) % w, (k * 90 + i * 14) % h, 90, 50); }
      for (let k = 0; k < 12; k++) { x.fillStyle = (i >> k) & 1 ? '#fff' : '#000'; x.fillRect(k * 32, 0, 32, 64); }
      const f = new VideoFrame(c, { timestamp: i * 16666 }); enc.encode(f, { keyFrame: !i }); f.close();
      while (enc.encodeQueueSize > 8) await new Promise((r) => setTimeout(r, 2));
    }
    await enc.flush();
    return out;
  });
  writeFileSync(join(F, 'wifi.json'), JSON.stringify(pics));
  writeFileSync(join(F, 'mode'), 'wifi');
  if (process.argv[2] === 'second') { // a later session on the same Wi-Fi
    await page.evaluate(() => localStorage.setItem('untether:quiet', '500'));
    await page.reload();
    await page.waitForTimeout(500);
  }
  await page.fill('#addr', '192.168.1.25:37123');
  await page.click('#connectForm .main');
  await page.waitForFunction(() => !document.getElementById('screen').classList.contains('off'), null, { timeout: 15000 });
  const r = await page.evaluate(async () => {
    const c = document.getElementById('screen'), x = c.getContext('2d'), t0 = performance.now(), changes = [];
    let last = -1, at = t0, worst = 0;
    const gaps = [];
    while (performance.now() - t0 < 15000) {
      await new Promise(requestAnimationFrame);
      const d = x.getImageData(0, 32, 384, 1).data;
      let n = 0;
      for (let k = 0; k < 12; k++) if (d[(k * 32 + 16) * 4] > 128) n |= 1 << k;
      if (n !== last) { const now = performance.now(); gaps.push(now - at); worst = Math.max(worst, now - at); at = now; last = n; changes.push([now - t0, n]); }
    }
    worst = Math.max(worst, performance.now() - at);
    return { shown: changes.length, worst: Math.round(worst), still: Math.round(gaps.filter((g) => g > 500).reduce((a, g) => a + g, 0)) };
  });
  const starts = readFileSync(join(F, 'log'), 'utf8').split('\n').filter((l) => /exec-out/.test(l)).length;
  console.log(`different pictures shown in 15 s: ${r.shown}   longest freeze: ${r.worst} ms   time frozen for over half a second: ${r.still} ms   recordings started: ${starts}`);
  bad = r.worst > 1500 || starts > 3;
} finally {
  h.kill(); await b.close();
}
console.log(bad ? 'FAIL  the picture freezes on uneven Wi-Fi' : 'PASS  the picture keeps moving on uneven Wi-Fi');
process.exit(bad ? 1 : 0);

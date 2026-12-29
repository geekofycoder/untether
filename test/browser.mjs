// The real helper and the real page in Chrome, against the stand-in phone (fake-adb.mjs) sending real H.264 video.
import { spawn } from 'node:child_process';
import { createServer } from 'node:http';
import { existsSync, mkdtempSync, readFileSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { chromium } from 'playwright-core';
import WebSocket from 'ws';
let failed = 0;
const check = (name, ok, detail = '') => { if (!ok) failed++; console.log(`${ok ? 'PASS' : 'FAIL'}  ${name} ${ok ? '' : detail}`); };
const F = mkdtempSync(join(tmpdir(), 'untether-'));
const read = (n) => (existsSync(join(F, n)) ? readFileSync(join(F, n), 'utf8') : '');
const put = (n, s) => writeFileSync(join(F, n), s);
const until = async (fn, ms = 8000) => { for (const end = Date.now() + ms; Date.now() < end; await new Promise((r) => setTimeout(r, 60))) if (await fn()) return true; return false; };
const PORT = 4193;
const URL_ = `http://127.0.0.1:${PORT}/`;
const SHOTS = process.env.SHOTS;
const root = fileURLToPath(new URL('..', import.meta.url));
const startHelper = async (env = {}) => {
  const h = spawn(process.execPath, ['server.mjs'], { cwd: root, env: { ...process.env, PORT, FAKE: F, UNTETHER_ADB: join(root, 'test/fake-adb.mjs'), UNTETHER_IDLE_MS: '2500', ...env } });
  await new Promise((r) => h.stdout.on('data', (d) => /ready/.test(d) && r()));
  return h;
};
let helper = await startHelper();
const browser = await chromium.launch({ executablePath: process.env.CHROME ?? '/Applications/Google Chrome.app/Contents/MacOS/Google Chrome', headless: true });
const other = createServer((q, r) => r.end('<p>another site')).listen(0, '127.0.0.1');
try {
  const context = await browser.newContext({ viewport: { width: 420, height: 860 } });
  const page = await context.newPage();
  const problems = [];
  page.on('pageerror', (e) => problems.push(String(e)));
  page.on('console', (m) => m.type() === 'error' && !/ERR_CONNECTION_REFUSED/.test(m.text()) && problems.push(m.text()));
  await page.goto(URL_);
  // the phone's video: red top left, blue bottom right, so a flipped or turned picture is seen
  for (const [name, w, h] of [['portrait', 576, 1280], ['landscape', 1280, 576]]) {
    const b64 = await page.evaluate(async ([w, h]) => {
      const c = new OffscreenCanvas(w, h), x = c.getContext('2d'), parts = [];
      const enc = new VideoEncoder({ output: (k) => { const b = new Uint8Array(k.byteLength); k.copyTo(b); parts.push(...b); }, error: (e) => { throw e; } });
      enc.configure({ codec: 'avc1.42001f', width: w, height: h, avc: { format: 'annexb' }, latencyMode: 'realtime' });
      for (let i = 0; i < 4; i++) {
        x.fillStyle = '#ddd'; x.fillRect(0, 0, w, h); x.fillStyle = 'red'; x.fillRect(0, 0, w / 2, h / 2); x.fillStyle = 'blue'; x.fillRect(w / 2, h / 2, w / 2, h / 2);
        const f = new VideoFrame(c, { timestamp: i * 33000 }); enc.encode(f, { keyFrame: !i }); f.close();
      }
      await enc.flush();
      return btoa(parts.map((n) => String.fromCharCode(n)).join(''));
    }, [w, h]);
    writeFileSync(join(F, `${name}.h264`), Buffer.from(b64, 'base64'));
  }
  const said = () => page.locator('#say').innerText().catch(() => '');
  const px = (x, y) => page.evaluate(([x, y]) => { const c = document.getElementById('screen'); return [...c.getContext('2d').getImageData(c.width * x, c.height * y, 1, 1).data.slice(0, 3)]; }, [x, y]);
  const red = (p) => p[0] > 180 && p[2] < 90, blue = (p) => p[2] > 180 && p[0] < 90;
  const live = () => page.locator('#live').isVisible();
  const at = async (x, y) => { const b = await page.locator('#screen').boundingBox(); return [b.x + b.width * x, b.y + b.height * y]; };

  if (await until(() => page.locator('#hotspot').isVisible(), 5000)) {
    put('slow', '4000');
    const t0 = Date.now();
    await page.reload();
    await until(() => page.locator('#hotspot').isVisible());
    const ms = Date.now() - t0;
    console.log(`      hotspot button after ${ms} ms, with a phone search that takes 4 s`);
    check('hotspot: the button does not wait for the search for phones', ms < 1000, `${ms} ms`);
    put('slow', '0');
  }
  check('start: the phone on this Wi-Fi is offered by itself', await until(() => page.locator('#found button').isVisible(), 10000));
  if (SHOTS) { await page.locator('#pairBox summary').click(); await page.screenshot({ path: `${SHOTS}/start.png` }); await page.locator('#pairBox summary').click(); }
  await page.fill('#addr', '8.8.8.8:5555'); await page.click('#connectForm .main');
  check('connect: an address on the internet is refused, and adb is never asked', await until(async () => /own network/.test(await said())) && !/8\.8\.8\.8/.test(read('log')));
  if (await page.locator('#hotspot').isVisible()) { // (only when this computer is on a network)
    await page.click('#hotspot');
    check('hotspot: a fixed port 5555 is kept', /^(10|172|192)[\d.]+:5555$/.test(await page.inputValue('#addr')));
    await page.fill('#addr', '');
    await page.click('#hotspot');
    check('hotspot: one press fills in the address and asks for the port', /^[\d.]+:$/.test(await page.inputValue('#addr')) && /port/.test(await said()));
  }
  await page.locator('#pairBox summary').click();
  await page.fill('#pairAddr', '192.168.1.25:41234'); await page.fill('#code', '111111'); await page.click('#pairForm .main');
  check('pair: a wrong code is explained', await until(async () => /new code/.test(await said())), await said());
  await page.fill('#code', '123456'); await page.click('#pairForm .main');
  check('pair: the right code pairs, finds the phone and connects, with nothing else to type', await until(live));
  check('screen: the picture shows the right way round, in the phone\'s shape', await until(async () => red(await px(0.2, 0.2)) && blue(await px(0.8, 0.8))) && await page.evaluate(() => Math.abs(document.getElementById('screen').clientWidth / document.getElementById('screen').clientHeight - 0.45) < 0.01));
  const fits = () => page.evaluate(() => document.documentElement.scrollWidth <= innerWidth && document.documentElement.scrollHeight <= innerHeight && (() => { const a = document.getElementById('screen').getBoundingClientRect(), b = document.getElementById('stage').getBoundingClientRect(); return a.top >= b.top - 1 && a.bottom <= b.bottom + 1 && a.left >= b.left - 1 && a.right <= b.right + 1; })());
  check('screen: everything fits the window', await fits());
  if (SHOTS) await page.screenshot({ path: `${SHOTS}/view.png` });

  await page.mouse.click(...(await at(0.5, 0.5)));
  await page.evaluate(() => 0);
  check('guard: control starts off: a click does nothing and says why', /only viewing/.test(await said()) && read('hands') === '' && await page.locator('#keys button').first().isDisabled());
  await page.click('#control');
  await until(() => page.locator('#control[aria-pressed=true]').isVisible());
  if (SHOTS) await page.screenshot({ path: `${SHOTS}/control.png` });
  await page.mouse.click(...(await at(0.25, 0.5)));
  check('tap: lands on the same place of the phone', await until(() => /input tap (26\d|27\d) 1(19|20)\d\n/.test(read('hands'))), read('hands'));
  await page.mouse.move(...(await at(0.5, 0.8))); await page.mouse.down(); await page.mouse.move(...(await at(0.5, 0.3)), { steps: 5 }); await page.mouse.up();
  check('swipe', await until(() => /input swipe 5\d\d 19\d\d 5\d\d 7\d\d \d+\n/.test(read('hands'))), read('hands'));
  await page.mouse.move(...(await at(0.5, 0.5))); await page.mouse.down(); await page.waitForTimeout(600); await page.mouse.up();
  check('long press', await until(() => / 700\n/.test(read('hands'))));
  await page.mouse.wheel(0, 200);
  check('wheel: scrolls the phone', await until(() => / 180\n/.test(read('hands'))));
  await page.keyboard.type("it's $(ok)"); await page.keyboard.press('Enter');
  check('typing: goes in as plain text, then Enter, in order', await until(() => /input keyevent 66/.test(read('hands'))) && /'\\''s%s\$\(ok\)'\ninput keyevent 66\n$/.test(read('hands')), read('hands'));
  await page.click('[data-key=home]');
  check('buttons: Home', await until(() => /input keyevent 3\n$/.test(read('hands'))));
  put('size', '2400x1080');
  check('turning the phone: the picture turns too', await until(() => page.evaluate(() => document.getElementById('screen').width > document.getElementById('screen').height)));
  check('turning the phone: it still fits the window', await fits());
  check('guard: control turns itself off when nothing is pressed', await until(async () => /turned itself off/.test(await said())) && !(await page.locator('#control[aria-pressed=true]').isVisible()));

  put('mode', 'noinject'); await page.click('#control'); await until(() => page.locator('#control[aria-pressed=true]').isVisible()); await page.mouse.click(...(await at(0.5, 0.5)));
  check('a phone that blocks control: says which setting', await until(async () => /Security settings/.test(await said())));
  put('mode', 'ok');

  // who may talk to the helper
  const attempt = (origin, host) => new Promise((r) => { const w = new WebSocket(`ws://127.0.0.1:${PORT}/link`, { origin, headers: host ? { host } : {} }); w.on('open', () => { w.close(); r('open'); }); w.on('error', () => r('refused')); });
  check('guard: another website, or no website, cannot reach the helper', (await attempt('https://evil.example')) === 'refused' && (await attempt(undefined)) === 'refused' && (await attempt(URL_.slice(0, -1), 'evil.example')) === 'refused' && await live());

  await page.click('#stop');
  check('stop: back to the start, and the phone is let go', await until(async () => !(await live())) && await until(() => /disconnect$/m.test(read('log'))));
  check('the last address is remembered or the phone is offered again', await until(() => page.locator('#found button').isVisible()));

  put('mode', 'norecord'); await page.locator('#found button').click();
  check('a phone that will not share its screen: gives up with the phone\'s own words', await until(async () => /unable to configure/.test(await said()), 12000), await said());
  put('mode', 'ok'); await page.locator('#found button').click(); await until(live);
  put('mode', 'gone');
  check('the phone leaves the Wi-Fi: it says so and goes back to the start', await until(async () => /went away/.test(await said()) && !(await live()), 15000), await said());
  put('mode', 'ok');

  // the bookmark, from another site
  const code = await page.getAttribute('#bookmark', 'href');
  const site = await context.newPage();
  await site.goto(`http://localhost:${other.address().port}/`);
  const [popup] = await Promise.all([context.waitForEvent('page'), site.evaluate((c) => { (0, eval)(c.replace('javascript:', '')); }, code)]);
  check('bookmark: opens Untether from any page', await until(() => popup.url() === URL_) && await until(() => popup.locator('#found button').isVisible(), 10000));
  check('one window at a time: the older one says so', await until(async () => /another window/.test(await said())));
  await popup.locator('#found button').click(); await until(() => popup.locator('#live').isVisible());

  helper.kill('SIGINT');
  await new Promise((r) => helper.on('exit', r));
  check('Ctrl+C: lets the phone go and stops only its own adb service', /-P 5047 kill-server/.test(read('log').trim().split('\n').at(-1)) && read('log').trim().split('\n').every((l) => l.startsWith('-P 5047 ')));
  check('the page says the helper stopped', await until(async () => /helper on this laptop stopped/.test(await popup.locator('#say').innerText())));
  helper = await startHelper({ UNTETHER_ADB: '', PATH: '/nonexistent', HOME: F });
  const missing = await until(() => popup.locator('#noadb').isVisible());
  check('and reconnects; with no adb it says how to get it', missing || existsSync('/opt/homebrew/bin/adb'));
  check('no errors in the page from start to finish', problems.length === 0, problems.join('\n'));
} finally {
  helper.kill(); other.close(); await browser.close();
}
console.log(failed ? `\n${failed} FAILED` : '\nall passed');
process.exit(failed ? 1 : 0);

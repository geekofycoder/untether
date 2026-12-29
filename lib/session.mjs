// One page, one phone. The page says what it wants; this pairs, connects, streams the screen and sends the allowed actions.
// The guardrails live here, not in the page: control is off until it is switched on, and goes off by itself.
import { gateway } from './adb.mjs';
import { localAddress, parseScreen, parseServices, phoneCommand, recorderWords } from './rules.mjs';

const GONE = 'The phone went away. It may have left the Wi-Fi or turned Wireless debugging off.';
const QUICK_MS = 3000;
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

export class Session {
  constructor(adb, { send, sendVideo, idleMs = 5 * 60_000 }) {
    this.adb = adb;
    this.send = send;
    this.sendVideo = sendVideo;
    this.idleMs = idleMs;
    this.gen = 0; // goes up on every connect and stop, so late answers are dropped
    this.serial = null;
    this.state = { phase: adb ? 'idle' : 'no-adb', say: '', error: '', name: '', control: false, found: [], hotspot: '' };
  }

  tell(patch = {}) {
    Object.assign(this.state, patch);
    this.send({ t: 'state', ...this.state });
  }

  async handle(m) {
    if (!this.adb) return this.tell();
    if (m?.t === 'scan') return this.scan();
    if (m?.t === 'pair') return this.pair(m);
    if (m?.t === 'connect') return this.connect(m.addr);
    if (m?.t === 'stop') return this.stop();
    if (m?.t === 'fresh') return this.restartVideo(String(m.why ?? '').replace(/[^a-z ]/g, '').slice(0, 40));
    if (m?.t === 'control') return this.setControl(m.on === true);
    this.act(m);
  }

  // ---- finding, pairing, connecting

  /** Is there a hotspot address to offer? Quick, so it never waits for the search for phones. */
  async findHotspot() {
    const hotspot = await gateway();
    if (this.state.phase === 'idle' && hotspot !== this.state.hotspot) this.tell({ hotspot });
  }

  async scan() {
    void this.findHotspot();
    if (this.scanning || this.state.phase !== 'idle') return;
    this.scanning = true;
    const { text } = await this.adb.run(['mdns', 'services'], 8000);
    this.scanning = false;
    const found = parseServices(text);
    if (this.state.phase === 'idle' && JSON.stringify(found) !== JSON.stringify(this.state.found)) this.tell({ found });
  }

  async pair({ addr, code }) {
    if (this.state.phase !== 'idle') return;
    const to = localAddress(addr);
    if (!to) return this.tell({ error: 'Type the address as the phone shows it, for example 192.168.1.25:41234. Only phones on your own network work.' });
    if (!/^\d{6}$/.test(String(code))) return this.tell({ error: 'The pairing code has 6 digits.' });
    this.tell({ phase: 'busy', say: 'Pairing…', error: '' });
    const gen = ++this.gen;
    const r = await this.adb.run(['pair', to, String(code)], 20_000);
    if (gen !== this.gen) return;
    if (!/successfully paired/i.test(r.text)) {
      return this.tell({ phase: 'idle', say: '', error: !/wrong password/i.test(r.text) && (r.late || /unable to start|protocol fault|connect|timed out|route/i.test(r.text)) ? 'The phone did not answer. Keep its pairing screen open, and check that both devices are on the same Wi-Fi.' : 'Pairing failed. The code changes each time, so open the pairing screen again and use the new code and address.' });
    }
    // paired: the phone listens for the real connection on another port, which it announces on the Wi-Fi
    this.tell({ say: 'Paired. Finding the phone…' });
    const ip = to.split(':')[0];
    for (let i = 0; i < 6; i++) {
      const hit = parseServices((await this.adb.run(['mdns', 'services'], 8000)).text).find((s) => s.kind === 'connect' && s.addr.startsWith(`${ip}:`));
      if (gen !== this.gen) return;
      if (hit) {
        this.state.phase = 'idle';
        return this.connect(hit.addr);
      }
      await sleep(700);
    }
    if (gen === this.gen) this.tell({ phase: 'idle', say: 'Paired. Now type the address shown on the main Wireless debugging screen. Its port is different.', error: '', paired: ip });
  }

  async connect(addr) {
    if (this.state.phase !== 'idle') return;
    const to = localAddress(addr);
    if (!to) return this.tell({ error: 'Type the address as the phone shows it, for example 192.168.1.25:37123. Only phones on your own network work.' });
    const gen = ++this.gen;
    this.tell({ phase: 'busy', say: 'Connecting…', error: '' });
    const r = await this.adb.run(['connect', to]);
    if (gen !== this.gen) return void this.adb.run(['disconnect', to]);
    if (!/^(already )?connected to/im.test(r.text)) {
      return this.tell({ phase: 'idle', say: '', error: /auth/i.test(r.text) ? 'This laptop is not paired with that phone yet. Pair it first.' : 'Could not connect. Check that Wireless debugging is on, the address is the current one, and this laptop is paired with the phone.' });
    }
    this.serial = to;
    const screen = await this.readScreen();
    const [model = '', sdk] = (await this.shell('getprop ro.product.model; getprop ro.build.version.sdk')).text.split(/\r?\n/);
    this.sdk = Number(sdk) || 0;
    if (gen !== this.gen) return;
    if (!screen) {
      this.stop();
      return this.tell({ error: 'The phone connected but did not answer. Unlock it and try again.' });
    }
    this.screen = screen;
    this.tell({ phase: 'live', say: '', error: '', name: model.slice(0, 60) || 'Android phone', control: false, paired: undefined });
    this.openHands();
    void this.stream(gen);
    void this.watch(gen);
  }

  shell(command, timeout = 6000) {
    return this.adb.run(['-s', this.serial, 'shell', command], timeout);
  }

  async readScreen() {
    return parseScreen((await this.shell('dumpsys window displays | grep -m1 cur=')).text) ?? parseScreen((await this.shell('wm size')).text);
  }

  /** Notices the phone being turned, and the phone going away. */
  async watch(gen) {
    let missed = 0;
    for (;;) {
      await sleep(2000);
      if (gen !== this.gen) return;
      const now = await this.readScreen();
      if (gen !== this.gen) return;
      if (!now) {
        if (++missed >= 3) return this.lost(GONE);
        continue;
      }
      missed = 0;
      if (now.w !== this.screen.w || now.h !== this.screen.h) {
        this.screen = now;
        this.restartVideo();
      }
    }
  }

  // ---- the screen

  /** Keeps the phone's own recorder running. It stops by itself after three minutes, and is simply started again. */
  async stream(gen) {
    let attempt = 0;
    while (gen === this.gen) {
      const began = Date.now();
      const rec = (this.recorder = this.adb.start(['-s', this.serial, 'exec-out', `pkill -2 screenrecord; exec ${recorderWords(attempt, this.screen, this.sdk).join(' ')}`]));
      // (one left over from before would hold the phone's video encoder, so it is stopped in the same breath)
      this.send({ t: 'video' }); // what follows is a new recording
      let head = Buffer.alloc(0);
      rec.stdout.on('data', (d) => {
        if (gen !== this.gen || rec !== this.recorder) return;
        if (head.length < 300) head = Buffer.concat([head, d.subarray(0, 300)]);
        this.sendVideo(d);
        this.measure(d.length);
      });
      rec.stderr.on('data', (d) => (head = Buffer.concat([head, d.subarray(0, 300)])));
      await new Promise((r) => {
        rec.on('close', r);
        rec.on('error', r);
      });
      if (gen !== this.gen) return;
      if (rec.wanted) continue; // ended on purpose
      if (Date.now() - began > QUICK_MS) continue;
      if (++attempt > 3) {
        const said = head.toString('latin1').replace(/[^\x20-\x7e]+/g, ' ').trim().slice(0, 160);
        if (/device .*(offline|not found)/.test(said)) return this.lost(GONE);
        return this.lost(`The phone will not share its screen.${/[a-z]{4}/i.test(said) ? ` It said: ${said}` : ''} Unlock it, close other screen recorders, and connect again.`);
      }
      await sleep(500);
    }
  }

  /** One line in the terminal every 10 seconds while the picture moves: how much came, and the longest wait between two pieces. */
  measure(bytes) {
    const now = Date.now();
    const m = (this.m ??= { from: now, last: now, bytes: 0, gap: 0 });
    m.bytes += bytes;
    if (now - m.last < 1000) m.gap = Math.max(m.gap, now - m.last); // longer is most likely a still screen
    m.last = now;
    if (now - m.from < 10_000) return;
    this.log?.(`video ${Math.round((m.bytes * 8) / (now - m.from))} kbit/s, longest pause ${m.gap} ms`);
    this.m = null;
  }

  restartVideo(why = 'the phone was turned') {
    if (!this.recorder || Date.now() - (this.lastRestart ?? 0) < 1000) return;
    this.lastRestart = Date.now();
    this.log?.(`video started again: ${why}`);
    this.recorder.wanted = true;
    this.recorder.kill();
  }

  // ---- control

  setControl(on) {
    if (this.state.phase !== 'live') return;
    clearTimeout(this.idle);
    if (on) this.touchIdle();
    this.tell({ control: on, say: '', error: '' });
  }

  touchIdle() {
    clearTimeout(this.idle);
    this.idle = setTimeout(() => {
      if (this.state.control) this.tell({ control: false, say: 'Control turned itself off because nothing was pressed for a while.' });
    }, this.idleMs);
    this.idle.unref?.();
  }

  /** One phone shell stays open for the actions, so a tap does not wait for a new connection. */
  openHands() {
    const hands = (this.hands = this.adb.start(['-s', this.serial, 'shell']));
    const said = (d) => {
      if (hands === this.hands && /INJECT_EVENTS|SecurityException/.test(String(d))) this.tell({ control: false, error: 'This phone blocks control from a computer. On Xiaomi, Redmi and POCO phones, turn on “USB debugging (Security settings)” in Developer options.' });
    };
    hands.stdout.on('data', said);
    hands.stderr.on('data', said);
    hands.stdin.on('error', () => {});
    hands.on('error', () => {});
    hands.on('close', () => {
      if (hands === this.hands) this.hands = null;
    });
  }

  act(m) {
    if (this.state.phase !== 'live' || !this.state.control) return;
    const command = phoneCommand(m, this.screen);
    if (!command) return;
    if (!this.hands) this.openHands();
    this.touchIdle();
    this.hands.stdin.write(`${command}\n`);
  }

  // ---- ending

  lost(error) {
    this.stop();
    this.tell({ error });
  }

  stop() {
    this.gen++;
    clearTimeout(this.idle);
    const { serial, recorder, hands } = this;
    this.serial = this.recorder = this.hands = null;
    recorder?.kill();
    hands?.kill();
    this.tell({ phase: this.adb ? 'idle' : 'no-adb', say: '', error: '', name: '', control: false });
    // with no name it ends every link of our own adb service: after pairing adb also opens one by itself, under another name
    return serial ? this.adb.run(['disconnect'], 4000) : Promise.resolve();
  }
}

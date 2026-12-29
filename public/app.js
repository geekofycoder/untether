// The page: connect, show the phone's screen (H.264 decoded by the browser), and turn mouse and keys into the few actions the
// helper allows. The helper checks everything again, so nothing here is a safety rule.
import { codecOf, sameBytes } from './h264.js';
import { PatientReader } from './pace.js';

const $ = (id) => document.getElementById(id);
const screen = $('screen');
const ctx = screen.getContext('2d');
let ws = null;
let state = { phase: 'loading' };
let replaced = false;
let asked = false;

const send = (m) => ws?.readyState === 1 && ws.send(JSON.stringify(m));

// ---------------------------------------------------------------- what is on screen

function say(text, bad) {
  $('say').hidden = !text;
  $('say').textContent = text;
  $('say').classList.toggle('bad', !!bad);
}

function show(s) {
  const before = state;
  state = s;
  const live = s.phase === 'live';
  $('setup').hidden = live;
  $('live').hidden = !live;
  $('noadb').hidden = s.phase !== 'no-adb';
  $('connect').hidden = s.phase === 'no-adb';
  document.body.dataset.control = s.control ? 'on' : 'off';
  for (const b of document.querySelectorAll('#setup button')) b.disabled = s.phase !== 'idle';
  say(s.error || s.say || '', !!s.error);
  if (live) {
    $('name').textContent = s.name;
    document.title = `${s.name} · Untether`;
    $('control').setAttribute('aria-pressed', String(s.control));
    $('control').textContent = s.control ? 'Control is on' : 'Control';
    for (const b of document.querySelectorAll('#keys button')) b.disabled = !s.control;
    if (before.phase !== 'live') {
      screen.classList.add('off');
      $('wait').hidden = false;
      if (asked) localStorage.setItem('untether:last', asked);
    }
  } else {
    document.title = 'Untether';
    closeDecoder();
  }
  if (before.phase === 'live' && !live) localStorage.setItem('untether:quiet', String(Math.round(reader.quiet)));
  if (s.phase === 'idle') {
    $('hotspot').hidden = !s.hotspot;
    const near = s.found.filter((f) => f.kind === 'connect');
    $('near').hidden = !near.length;
    $('found').replaceChildren(...near.map((f) => {
      const b = document.createElement('button');
      const addr = document.createElement('span');
      addr.textContent = f.addr;
      b.append('Connect', addr);
      b.onclick = () => connectTo(f.addr);
      return b;
    }));
    const pairing = s.found.find((f) => f.kind === 'pair');
    if (pairing) {
      $('pairBox').open = true;
      if (!$('pairAddr').value) $('pairAddr').value = pairing.addr;
    }
    if (s.paired && before.phase === 'busy') {
      $('addr').value = `${s.paired}:`;
      $('addr').focus();
    }
  }
}

const connectTo = (addr) => {
  asked = addr;
  send({ t: 'connect', addr });
};
$('connectForm').onsubmit = (e) => {
  e.preventDefault();
  connectTo($('addr').value.trim());
};
$('pairForm').onsubmit = (e) => {
  e.preventDefault();
  asked = false;
  send({ t: 'pair', addr: $('pairAddr').value.trim(), code: $('code').value.trim() });
};
// On the phone's hotspot the phone's address is known; only the port is on its screen. A fixed port (5555) is filled in too.
$('hotspot').onclick = () => {
  const port = /:5555$/.test($('addr').value) ? '5555' : '';
  $('addr').value = `${state.hotspot}:${port}`;
  $('addr').focus();
  say(port ? '' : 'Now type the port from the phone’s Wireless debugging screen: the number after the “:”.');
};
$('addr').value = localStorage.getItem('untether:last') ?? '';
$('bookmark').href = `javascript:void window.open('${location.origin}/','untether','popup,width=420,height=860')`;
$('bookmark').onclick = (e) => e.preventDefault();
$('stop').onclick = () => send({ t: 'stop' });
$('control').onclick = () => {
  send({ t: 'control', on: !state.control });
  screen.focus();
};
for (const b of document.querySelectorAll('#keys button')) b.onclick = () => send({ t: 'key', k: b.dataset.key });

// ---------------------------------------------------------------- the picture

const reader = new PatientReader();
reader.quiet = Math.max(250, Math.min(500, Number(localStorage.getItem('untether:quiet')) || 0)); // what the last session learned about this Wi-Fi
let skippingSince = 0; // pictures are being skipped until a complete one comes
let decoder = null;
let sps = null;
let needKey = true;
let flushTimer = 0;
let lastDraw = 0;
let lastFresh = -1e9;
let freshTimer = 0;

function closeDecoder() {
  try {
    decoder?.close();
  } catch { /* closed already */ }
  decoder = null;
  sps = null;
  needKey = true;
  skippingSince = 0;
}

/** Asks for a new recording: the phone sends a complete picture only every 10 seconds, and a new recording starts with one. */
function fresh(why) {
  closeDecoder();
  skippingSince = performance.now();
  const wait = lastFresh + 1500 - performance.now();
  clearTimeout(freshTimer);
  if (wait > 0) freshTimer = setTimeout(() => skippingSince && fresh(why), wait);
  else {
    lastFresh = performance.now();
    send({ t: 'fresh', why });
  }
}

function draw(frame) {
  const now = performance.now();
  // in a burst only every 16 ms is drawn, but the newest picture always is
  if (!decoder?.decodeQueueSize || now - lastDraw >= 16) {
    lastDraw = now;
    if (screen.width !== frame.displayWidth || screen.height !== frame.displayHeight) {
      screen.width = frame.displayWidth;
      screen.height = frame.displayHeight;
    }
    ctx.drawImage(frame, 0, 0);
    screen.classList.remove('off');
    $('wait').hidden = true;
  }
  frame.close();
}

function decode(pic) {
  if (pic.sps && !sameBytes(pic.sps, sps)) {
    closeDecoder();
    sps = pic.sps;
    const d = new VideoDecoder({ output: draw, error: () => d === decoder && fresh('decoder') });
    decoder = d;
    d.configure({ codec: codecOf(sps), optimizeForLatency: true });
  }
  if (!decoder || decoder.state !== 'configured' || (needKey && !pic.key)) {
    skippingSince ||= performance.now();
    if (performance.now() - skippingSince > 1500) fresh('no complete picture');
    return;
  }
  if (decoder.decodeQueueSize > 90) return fresh('slow computer');
  needKey = false;
  skippingSince = 0;
  try {
    decoder.decode(new EncodedVideoChunk({ type: pic.key ? 'key' : 'delta', timestamp: Math.round(performance.now() * 1000), data: pic.data }));
  } catch {
    fresh('decoder');
  }
}

function video(bytes) {
  clearTimeout(flushTimer);
  const { pictures, broken } = reader.push(bytes);
  if (broken) return fresh('half a picture');
  for (const pic of pictures) decode(pic);
  flushTimer = setTimeout(() => reader.settle().forEach(decode), reader.quiet);
}

// ---------------------------------------------------------------- mouse and keys

const clamp = (n) => Math.max(0, Math.min(1, n));
const place = (e) => {
  const r = screen.getBoundingClientRect();
  return { x: clamp((e.clientX - r.left) / r.width), y: clamp((e.clientY - r.top) / r.height) };
};
let press = null;
function ring(e) {
  const r = $('stage').getBoundingClientRect();
  $('touch').hidden = !e;
  if (e) {
    $('touch').style.left = `${e.clientX - r.left}px`;
    $('touch').style.top = `${e.clientY - r.top}px`;
  }
}
screen.onpointerdown = (e) => {
  if (e.button !== 0) return;
  screen.focus();
  if (!state.control) return say('You are only viewing. Press Control to click on the phone.');
  screen.setPointerCapture(e.pointerId);
  press = { ...place(e), cx: e.clientX, cy: e.clientY, at: performance.now() };
  ring(e);
};
screen.onpointermove = (e) => press && ring(e);
screen.onpointercancel = () => {
  press = null;
  ring(null);
};
screen.onpointerup = (e) => {
  if (!press) return;
  const ms = performance.now() - press.at;
  const to = place(e);
  if (Math.hypot(e.clientX - press.cx, e.clientY - press.cy) > 8) send({ t: 'swipe', x0: press.x, y0: press.y, x1: to.x, y1: to.y, ms });
  else send({ t: ms > 500 ? 'hold' : 'tap', x: press.x, y: press.y });
  press = null;
  ring(null);
};

let wheel = 0;
let wheelTimer = 0;
screen.addEventListener('wheel', (e) => {
  if (!state.control) return;
  e.preventDefault();
  wheel += e.deltaY * (e.deltaMode ? 30 : 1);
  if (wheelTimer) return;
  const from = place(e);
  wheelTimer = setTimeout(() => {
    wheelTimer = 0;
    const move = Math.max(-0.4, Math.min(0.4, wheel / 700));
    wheel = 0;
    const y0 = Math.max(0.25, Math.min(0.75, from.y));
    if (Math.abs(move) > 0.01) send({ t: 'swipe', x0: from.x, y0, x1: from.x, y1: clamp(y0 - move), ms: 180 });
  }, 160);
}, { passive: false });

let typed = '';
let typeTimer = 0;
function flushText() {
  clearTimeout(typeTimer);
  if (typed) send({ t: 'text', s: typed });
  typed = '';
}
function type(text) {
  const plain = text.replace(/[\r\n\t]+/g, ' ').replace(/[^\x20-\x7e]/g, '');
  if (plain.length < text.length && /[^\x00-\x7e]/.test(text)) say('Only plain English letters, numbers and signs can be typed on the phone.', true);
  typed = (typed + plain).slice(0, 500);
  clearTimeout(typeTimer);
  typeTimer = setTimeout(flushText, 80);
}
const KEY = { Enter: 'enter', Backspace: 'delete', ArrowUp: 'up', ArrowDown: 'down', ArrowLeft: 'left', ArrowRight: 'right', Escape: 'back' };
screen.onkeydown = (e) => {
  if (!state.control || e.metaKey || e.ctrlKey || e.isComposing) return;
  if (KEY[e.key]) {
    flushText();
    send({ t: 'key', k: KEY[e.key] });
  } else if (e.key.length === 1) type(e.key);
  else return;
  e.preventDefault();
};
document.addEventListener('paste', (e) => {
  if (state.control && document.activeElement === screen) type(e.clipboardData?.getData('text') ?? '');
});

// ---------------------------------------------------------------- the helper

function link() {
  ws = new WebSocket(`ws://${location.host}/link`);
  ws.binaryType = 'arraybuffer';
  ws.onopen = () => send({ t: 'scan' }); // look at once, then every 3 seconds
  ws.onmessage = ({ data }) => {
    if (typeof data !== 'string') return video(new Uint8Array(data));
    const m = JSON.parse(data);
    if (m.t === 'state') show(m);
    if (m.t === 'video') {
      clearTimeout(flushTimer);
      reader.restart();
      closeDecoder();
    }
  };
  ws.onclose = (e) => {
    replaced = e.code === 4001;
    show({ phase: 'off', found: [], control: false, error: replaced ? 'Untether is open in another window. Reload to use it here.' : 'The helper on this laptop stopped. Start it again and this page reconnects.' });
    if (!replaced) setTimeout(link, 1500);
  };
}
link();
setInterval(() => state.phase === 'idle' && send({ t: 'scan' }), 3000);
if (typeof VideoDecoder === 'undefined') say('This browser cannot show the phone’s video. Use a current Chrome or Edge.', true);

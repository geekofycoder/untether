// Everything that decides what may reach the phone. Pure, so test/check.mjs covers it.
// The page can only ask for the actions below. It can never send a command of its own: each action is turned into a
// fixed command here, with whole numbers or quoted plain text in it.

export const KEYS = { back: 4, home: 3, recents: 187, enter: 66, delete: 67, tab: 61, up: 19, down: 20, left: 21, right: 22, volup: 24, voldown: 25, wake: 224 };

const share = (n) => typeof n === 'number' && Number.isFinite(n) && n >= 0 && n <= 1;

/** A phone on the same local network, as "a.b.c.d:port", or null. Addresses on the internet are refused on purpose. */
export function localAddress(text) {
  const m = /^\s*(\d{1,3})\.(\d{1,3})\.(\d{1,3})\.(\d{1,3}):(\d{1,5})\s*$/.exec(String(text ?? ''));
  if (!m) return null;
  const [a, b, c, d, port] = m.slice(1).map(Number);
  if ([a, b, c, d].some((n) => n > 255) || port < 1 || port > 65535) return null;
  const local = a === 10 || (a === 192 && b === 168) || (a === 172 && b >= 16 && b <= 31) || (a === 169 && b === 254);
  return local ? `${a}.${b}.${c}.${d}:${port}` : null;
}

/** The address of whatever gives this laptop its network, from `route -n get default` (Mac), `ip route` (Linux) or `route print` (Windows). On a phone's hotspot that is the phone. */
export function parseGateway(text) {
  const m = /gateway:\s*([\d.]+)/.exec(text) ?? /default via ([\d.]+)/.exec(text) ?? /^\s*0\.0\.0\.0\s+0\.0\.0\.0\s+([\d.]+)/m.exec(text);
  return m && localAddress(`${m[1]}:1`) ? m[1] : '';
}

/** One word for the phone's shell, whatever is in it. */
export const quote = (s) => `'${s.replaceAll("'", `'\\''`)}'`;

/** The phone command for an action from the page, or null if it is not one of the allowed ones. `screen` is {w, h}. */
export function phoneCommand(m, screen) {
  const px = (v, size) => Math.min(size - 1, Math.round(v * size));
  const at = (x, y) => `${px(x, screen.w)} ${px(y, screen.h)}`;
  switch (m?.t) {
    case 'tap':
      return share(m.x) && share(m.y) ? `input tap ${at(m.x, m.y)}` : null;
    case 'hold':
      return share(m.x) && share(m.y) ? `input swipe ${at(m.x, m.y)} ${at(m.x, m.y)} 700` : null;
    case 'swipe': {
      if (![m.x0, m.y0, m.x1, m.y1].every(share) || !Number.isFinite(m.ms)) return null;
      return `input swipe ${at(m.x0, m.y0)} ${at(m.x1, m.y1)} ${Math.round(Math.max(60, Math.min(1500, m.ms)))}`;
    }
    case 'key':
      return Object.hasOwn(KEYS, m.k) ? `input keyevent ${KEYS[m.k]}` : null;
    case 'text':
      // Android's `input text` takes plain English letters, digits and signs only; it reads %s as a space
      return typeof m.s === 'string' && /^[\x20-\x7e]{1,500}$/.test(m.s) ? `input text ${quote(m.s.replaceAll(' ', '%s'))}` : null;
    default:
      return null;
  }
}

/** `adb mdns services`: the phones on this Wi-Fi with wireless debugging on. kind: "connect" or "pair". */
export function parseServices(text) {
  const out = [];
  for (const line of text.split(/\r?\n/)) {
    const m = /^(\S+)\s+_adb-tls-(connect|pairing)\._tcp\.?\s+(\S+)/.exec(line.trim());
    const addr = m && localAddress(m[3]);
    if (addr) out.push({ id: m[1], kind: m[2] === 'connect' ? 'connect' : 'pair', addr });
  }
  return out;
}

/** The screen's size the way the phone is held now, from `dumpsys window displays`. */
export function parseScreen(text) {
  const m = /\bcur=(\d+)x(\d+)/.exec(text) ?? /(?:Override|Physical) size:\s*(\d+)x(\d+)/.exec(text);
  return m && +m[1] > 0 && +m[2] > 0 ? { w: +m[1], h: +m[2] } : null;
}

/** Sizes to ask the phone's recorder for: the first is the best picture, later ones are for phones that refuse it. */
// (Lighter than over a cable: what Wi-Fi cannot carry in time shows up as lag.)
const LADDER = [[1024, 3_000_000], [1024, 2_000_000], [720, 2_000_000]];
/** `sdk`: Android's version number. From 34 on the recorder can run without its three-minute limit. */
export function recorderWords(attempt, screen, sdk = 0) {
  const [long, rate] = LADDER[Math.min(attempt, LADDER.length - 1)];
  const k = Math.min(1, long / Math.max(screen.w, screen.h));
  const side = (n) => Math.max(16, Math.floor((n * k) / 16) * 16);
  return ['screenrecord', '--output-format=h264', '--bit-rate', String(rate), '--time-limit', sdk >= 34 && !attempt ? '0' : '180', '--size', `${side(screen.w)}x${side(screen.h)}`, '-'];
}

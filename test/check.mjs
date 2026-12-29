// Offline checks of the rules: what may reach the phone, and how its answers are read.
import { PatientReader } from '../public/pace.js';
import { execFileSync } from 'node:child_process';
import { localAddress, parseGateway, parseScreen, parseServices, phoneCommand, quote, recorderWords } from '../lib/rules.mjs';
let failed = 0;
const check = (name, ok, detail = '') => { if (!ok) failed++; console.log(`${ok ? 'PASS' : 'FAIL'}  ${name} ${ok ? '' : detail}`); };
const S = { w: 1080, h: 2400 };

check('address: local networks are allowed', ['192.168.1.25:37123', '10.0.0.4:5555', '172.16.3.9:40000', ' 192.168.0.2:1 '].every(localAddress));
check('address: the internet, names, bad numbers and options are refused', ['8.8.8.8:5555', '172.32.0.1:5555', 'phone.local:5555', '192.168.1.300:1', '192.168.1.2', '192.168.1.2:70000', '-s 192.168.1.2:5', '', null, '127.0.0.1:5555'].every((a) => localAddress(a) === null));
check('tap: shares become pixels, and stay on the screen', phoneCommand({ t: 'tap', x: 0.5, y: 0.25 }, S) === 'input tap 540 600' && phoneCommand({ t: 'tap', x: 1, y: 1 }, S) === 'input tap 1079 2399');
check('swipe and hold', phoneCommand({ t: 'swipe', x0: 0.5, y0: 0.75, x1: 0.5, y1: 0.25, ms: 9e9 }, S) === 'input swipe 540 1800 540 600 1500' && phoneCommand({ t: 'hold', x: 0, y: 0 }, S) === 'input swipe 0 0 0 0 700');
check('keys: only the listed ones', phoneCommand({ t: 'key', k: 'back' }, S) === 'input keyevent 4' && ['power', 'constructor', '__proto__', '4; reboot', 4].every((k) => phoneCommand({ t: 'key', k }, S) === null));
check('refused: anything else', [null, {}, { t: 'shell', s: 'ls' }, { t: 'tap', x: '1; reboot', y: 0 }, { t: 'tap', x: NaN, y: 0 }, { t: 'tap', x: 2, y: 0 }, { t: 'text', s: 'a\nreboot' }, { t: 'text', s: 'é' }, { t: 'text', s: '' }, { t: 'swipe', x0: 0, y0: 0, x1: 0, y1: 0, ms: '1;ls' }].every((m) => phoneCommand(m, S) === null));
const nasty = ["it's", '$(reboot)', '`id`', 'a;b|c&d', '"x" \\ y', "'; reboot; '", '*?~#!<>'];
check('text: a real shell sees one plain word, whatever is typed', nasty.every((s) => execFileSync('/bin/sh', ['-c', `printf '[%s]' ${quote(s)}`]).toString() === `[${s}]`));
check('text: spaces are sent the way Android wants', phoneCommand({ t: 'text', s: 'hi you' }, S) === "input text 'hi%syou'");
const found = parseServices('List of discovered mdns services\nadb-A-b\t_adb-tls-connect._tcp\t192.168.1.25:37123\nstudio-x\t_adb-tls-pairing._tcp.\t192.168.1.25:41234\nadb-C\t_adb._tcp\t192.168.1.9:5555\n');
check('finding phones on the Wi-Fi', found.length === 2 && found[0].kind === 'connect' && found[1].kind === 'pair', JSON.stringify(found));
check('screen size: the way it is held now', parseScreen(' init=1080x2400 420dpi cur=2400x1080 app=..').w === 2400 && parseScreen('Physical size: 720x1600').h === 1600 && parseScreen('error') === null);
check('recorder: fits the encoder, smaller each try', recorderWords(0, S).includes('448x1024') && recorderWords(2, S).includes('320x720') && recorderWords(9, S).includes('320x720'));
check('recorder: no three-minute stop where Android allows it, and the plain limit if that is refused', recorderWords(0, S, 35).join(' ').includes('--time-limit 0') && recorderWords(1, S, 35).join(' ').includes('--time-limit 180') && recorderWords(0, S, 33).join(' ').includes('--time-limit 180'));
{
  const pic = (n) => Uint8Array.from([0, 0, 0, 1, 0x41, 0x80, ...Array(30).fill(n)]);
  const r = new PatientReader();
  r.push(pic(5));
  const whole = r.settle();
  const next = r.push(pic(6));
  check('quiet after a whole picture: it is shown, and the next is fine', whole.length === 1 && !next.broken && r.quiet === 250);
  r.settle();
  r.push(pic(7).subarray(0, 20));
  r.settle();
  const rest = r.push(pic(7).subarray(20));
  check('quiet in the middle of a picture: noticed at once, and it waits longer from then on', rest.broken && r.quiet > 250);
  const l = new PatientReader();
  l.push(pic(1).subarray(0, 20), 1000);
  l.push(pic(1).subarray(20), 1200);
  check('a pause inside a picture that did no harm still teaches it to wait longer', l.quiet === 300);
  r.restart();
  r.push(Uint8Array.from([...pic(8), 0, 0]));
  r.settle();
  check('quiet inside the mark between two pictures is not mistaken for that', !r.push(Uint8Array.from([0, 1, 0x41, 0x80, 9, 9, 9])).broken);
}
check('hotspot: the phone\'s address on Mac, Linux and Windows; nothing for an internet address', parseGateway('  gateway: 192.168.43.7\n') === '192.168.43.7' && parseGateway('default via 192.168.43.1 dev wlan0') === '192.168.43.1' && parseGateway('  Network Destination\n          0.0.0.0          0.0.0.0   192.168.43.1   192.168.43.20   55\n') === '192.168.43.1' && parseGateway('gateway: 8.8.8.8') === '');
console.log(failed ? `\n${failed} FAILED` : '\nall passed');
process.exit(failed ? 1 : 0);

# Untether

**New: the [desktop app](https://github.com/geekofycoder/untether/releases/latest)** for Linux, Windows and Mac. Nothing else to install. Its code is in `desktop/`. The rest of this page is about the first, web version.

See and control your Android phone from your laptop, over Wi-Fi. No cable, and no app on the phone.

Untether is a small website that runs only on your own laptop. A bookmark opens it in a phone-shaped window from any page.

**Site and bookmark:** https://geekofycoder.github.io/untether/

## You need

- An Android 11 or newer phone, on the same Wi-Fi as the laptop, or sharing its hotspot with it
- Chrome or Edge
- Node.js 22 or newer
- Google's `adb`
  - Mac: `brew install --cask android-platform-tools`
  - Windows: `winget install Google.PlatformTools`

## Start

The [site](https://geekofycoder.github.io/untether/) has the steps for Mac, Windows and Linux. On a Mac or Linux, with Node.js and adb installed:

```
mkdir -p ~/untether
curl -L https://geekofycoder.github.io/untether/untether-0.1.0.tgz | tar xz -C ~/untether --strip-components 1
node ~/untether/server.mjs
```

(From a copy of this repository: `npm install`, then `npm start`.)

Open http://127.0.0.1:4190/ and drag **Untether** to your bookmarks bar. Press Ctrl+C in the terminal to stop.

## First time with a phone

1. On the phone, open Settings > About phone and tap Build number 7 times.
2. Open Developer options > Wireless debugging and turn it on.
3. Tap **Pair device with pairing code** and keep that screen open.
4. In Untether, open **First time? Pair the phone**, type the address and the code, and press **Pair and connect**.

Next time, turn on Wireless debugging and press **Connect** in Untether.

## No shared Wi-Fi: use the phone's hotspot

1. Turn on the phone's hotspot and join it from the laptop.
2. Turn on Wireless debugging and read the port, the number after the `:`.
3. In Untether press **Laptop is on the phone's hotspot**, type the port, and press **Connect**.

Some phones turn Wireless debugging off without Wi-Fi. On those, connect once on a shared Wi-Fi and run `adb tcpip 5555`; the port is then 5555
until the phone restarts. That link is not encrypted and stays open on every network the phone joins, so restart the phone when you finish.

## Use

Press **Control**, then click to tap, hold to long-press, drag to swipe, scroll with the wheel, and type. Esc is Back.
To show the phone in a call, share the Untether window.

## Guardrails

- The phone's owner must pair the laptop with a code.
- Control starts off, and turns itself off after 5 minutes without use.
- The page can only tap, swipe, type and press the listed buttons. It cannot run commands or read files.
- Only addresses on your own network are accepted, and the website is not reachable from other computers.
- Other websites cannot talk to it.
- Stop, closing the window, or Ctrl+C lets the phone go.

Pairing itself gives this laptop wide access to the phone. Pair only a laptop you trust, and turn Wireless debugging off when you finish.
To remove a laptop: Wireless debugging > Paired devices > Forget.

## Limits

- Not for iPhone.
- Some office and guest Wi-Fi stops devices from reaching each other.
- Protected screens, such as banking apps, may be black.
- Typing takes plain English letters, numbers and signs only.
- No sound.

## The site

GitHub Pages serves `docs/` from `main`. `npm run build` puts the helper package there. The bookmark opens `http://127.0.0.1:4190/`, so it
works only while the helper runs, and it changes only if that address does. Raise the version when the helper changes, here and in `docs/index.html`.

## Tests

`npm test` checks the rules. `npm run test:browser` runs the real helper and page in Chrome with a stand-in phone.

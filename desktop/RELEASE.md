See and control your Android phone from your computer over Wi-Fi. Record a task once, play it again, or turn it into a guide with pictures.
Nothing else to install: no Node.js, no cable, no app on the phone.

## Linux

Paste this in a terminal. It downloads Untether and opens it:

```
curl -L https://github.com/geekofycoder/untether/releases/latest/download/Untether-Linux.tar.gz | tar xz && ./Untether/untether
```

Next time: `./Untether/untether`

## Windows

Download **Untether-Windows.zip**, unpack it, and open **Untether.exe**. Windows may warn that the publisher is unknown.

## Mac (Apple silicon)

Download **Untether-Mac.zip**, unpack it, and open **Untether**. The first time, macOS blocks it: allow it in System Settings > Privacy & Security.

## The phone, once

1. **Settings > About phone:** tap **Build number** 7 times.
2. **Developer options > Wireless debugging:** turn it on.
3. Tap **Pair device with pairing code**, and type the address and code in Untether under **First time? Pair the phone**.

Next time, turn on Wireless debugging and press **Connect**. The phone and computer must be on the same network, or the computer on the phone's hotspot.
When you finish testing, turn Wireless debugging off.

## This is a test version

Needs Android 11 or newer. The Linux app starts on Ubuntu 22.04, and recording and playing were tested on an Android 15 emulator from a Mac.
The Windows app has not been run yet. Linux needs a 64-bit Intel or AMD computer.

Untether uses [scrcpy](https://github.com/Genymobile/scrcpy) 5.2 (Apache License 2.0), unchanged.

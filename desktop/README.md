# Untether (desktop)

See and control an Android phone from your laptop over Wi-Fi, and teach it routines. scrcpy shows the phone; a small window beside it does the rest.
No Node.js, no cable, and no app on the phone.

- **Show once:** press Record and do a task, with the mouse or with your finger on the phone.
- **Play:** the same task again. Buttons are found by name, so they may have moved. If one is missing it stops and says so; it never guesses.
- **Guide:** a web page with every step and its picture.

Passwords are never kept, and screens that ask for one are not pictured. It asks before buttons such as Send, Pay or Delete (English names).
Routines, their pictures and typed text are plain files in `~/Untether` on this laptop. Look through a guide before you share it: the pictures show your screen.

Limits: games and some apps do not tell Android which button was pressed, so those presses are not recorded. Back gestures are not seen either: use the
Back, Home and Enter buttons in Untether while recording. Not for iPhone.

## Build

`tools/scrcpy` holds the unpacked official scrcpy download for this system. Then `cargo run`, `cargo test`, or `./package-mac.sh`.
`phone/build.sh` rebuilds the phone's part (Android SDK and a JDK). The test on a real Android is described at `on_android` in `src/engine.rs`.

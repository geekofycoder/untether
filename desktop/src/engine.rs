//! Everything that is not the window: one worker thread that owns the phone. The window sends it `Do` and shows its `State`.
use crate::adb::{Tools, gateway, local, services};
use crate::routine::{Act, BACK, ENTER, HOME, Routine, Shelf, Step};
use crate::view::{Miss, Target, View, risky};
use anyhow::{Context, Result, bail};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use std::io::{BufRead, BufReader, Write};
use std::path::PathBuf;
use std::process::{Child, Stdio};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const PHONE_JAR: &[u8] = include_bytes!("../phone/phone.jar");
const ON_PHONE: &str = concat!("/data/local/tmp/untether-", env!("CARGO_PKG_VERSION"), ".jar");
const MAX_STEPS: usize = 100;

fn ms(n: u64) -> Duration {
    Duration::from_millis(n)
}

#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub enum Phase {
    #[default]
    Idle,
    Busy,
    Live,
}
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub enum Mode {
    #[default]
    Off,
    Rec,
    Draft,
    Play,
}
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Ask {
    Confirm,
    Text,
    Secret,
}

#[derive(Clone, Default)]
pub struct State {
    pub phase: Phase,
    pub mode: Mode,
    pub say: String,
    pub error: String,
    pub found: Vec<(bool, String)>,
    pub hotspot: String,
    pub last: String,
    pub name: String,
    pub screen_open: bool,
    pub draft: Routine,
    pub at: usize,
    pub question: Option<(Ask, String)>,
    pub list: Vec<Routine>,
}

#[derive(Debug)]
pub enum Do {
    Pair(String, String),
    Connect(String),
    Disconnect,
    Screen(bool),
    Record,
    StopRecord,
    Key(u32),
    Save(String),
    Discard,
    Drop(usize),
    AskFirst(usize, bool),
    Edit(String),
    Forget(String),
    Play(String),
    StopPlay,
    /// None is "no".
    Answer(Option<String>),
    Guide(String),
    Quit,
    // from the helper threads
    Line(u32, String),
    Gone(u32),
    Near(Vec<(bool, String)>, String),
}

pub struct Engine {
    pub state: Arc<Mutex<State>>,
    pub tx: Sender<Do>,
    worker: Option<std::thread::JoinHandle<()>>,
}

impl Engine {
    pub fn start(tools: Tools, shelf: Shelf, wake: impl Fn() + Send + Sync + 'static) -> Engine {
        let state = Arc::new(Mutex::new(State { list: shelf.all(), last: std::fs::read_to_string(shelf.0.join("last-phone")).unwrap_or_default(), ..Default::default() }));
        let (tx, rx) = channel();
        let wake = Arc::new(wake);
        let mut w = Worker { state: state.clone(), tx: tx.clone(), rx, wake, tools: Arc::new(tools), shelf, phone: None, gen_: 0, reads: 0 };
        let worker = std::thread::spawn(move || w.run());
        Engine { state, tx, worker: Some(worker) }
    }
    pub fn send(&self, d: Do) {
        let _ = self.tx.send(d);
    }
}
impl Drop for Engine {
    fn drop(&mut self) {
        self.send(Do::Quit);
        if let Some(w) = self.worker.take() {
            let _ = w.join();
        }
    }
}

struct Phone {
    serial: String,
    hands: Child,
    scrcpy: Option<Child>,
    /// The phone's home screen app.
    home: String,
    // while recording
    /// The last two screens and when the phone began to read them (its own clock).
    views: Vec<(u64, View)>,
    shot: Option<Vec<u8>>,
    shots: Vec<(String, Vec<u8>)>,
    from_home: Option<Instant>,
}

/// Why a routine stopped: in plain words, or because the person stopped it.
enum Stop {
    Why(String),
    User,
}
type Played<T> = std::result::Result<T, Stop>;
fn why<T>(s: impl Into<String>) -> Played<T> {
    Err(Stop::Why(s.into()))
}

struct Worker {
    state: Arc<Mutex<State>>,
    tx: Sender<Do>,
    rx: Receiver<Do>,
    wake: Arc<dyn Fn() + Send + Sync>,
    tools: Arc<Tools>,
    shelf: Shelf,
    phone: Option<Phone>,
    /// Goes up with every phone link, so late lines of an old one are dropped.
    gen_: u32,
    reads: u32,
}

impl Worker {
    fn set(&self, f: impl FnOnce(&mut State)) {
        f(&mut self.state.lock().unwrap());
        (self.wake)();
    }
    fn get<T>(&self, f: impl FnOnce(&State) -> T) -> T {
        f(&self.state.lock().unwrap())
    }
    fn fail(&self, e: impl ToString) {
        self.set(|s| (s.error, s.say) = (e.to_string(), String::new()));
    }

    fn run(&mut self) {
        let mut looked = None::<Instant>;
        loop {
            if self.get(|s| s.phase) == Phase::Idle && looked.is_none_or(|t| t.elapsed() > ms(3000)) {
                looked = Some(Instant::now());
                let (tools, tx) = (self.tools.clone(), self.tx.clone());
                std::thread::spawn(move || {
                    let hotspot = gateway();
                    let near = tools.run(&["mdns", "services"], ms(8000)).map(|t| services(&t)).unwrap_or_default();
                    let _ = tx.send(Do::Near(near, hotspot));
                });
            }
            match self.rx.recv_timeout(ms(400)) {
                Ok(Do::Quit) | Err(RecvTimeoutError::Disconnected) => break,
                Ok(d) => self.act(d),
                Err(RecvTimeoutError::Timeout) => {}
            }
            self.check_screen();
        }
        self.let_go();
        let _ = self.tools.run(&["kill-server"], ms(3000)); // only our own adb, on our own port
    }

    fn check_screen(&mut self) {
        let open = self.phone.as_mut().is_some_and(|p| {
            if p.scrcpy.as_mut().is_some_and(|c| !matches!(c.try_wait(), Ok(None))) {
                p.scrcpy = None;
            }
            p.scrcpy.is_some()
        });
        if open != self.get(|s| s.screen_open) {
            self.set(|s| s.screen_open = open);
        }
    }

    fn act(&mut self, d: Do) {
        let mode = self.get(|s| s.mode);
        match d {
            Do::Near(found, hotspot) => {
                if self.get(|s| s.found != found || s.hotspot != hotspot) {
                    self.set(|s| (s.found, s.hotspot) = (found, hotspot));
                }
            }
            Do::Pair(addr, code) if self.phone.is_none() => self.pair(&addr, &code),
            Do::Connect(addr) if self.phone.is_none() => match local(&addr) {
                Some(a) => self.connect(&a, false),
                None => self.fail("Type the address as the phone shows it, for example 192.168.1.25:37123. Only phones on your own network work."),
            },
            Do::Disconnect => {
                self.let_go();
                self.set(|s| s.say = String::new());
            }
            Do::Screen(sound) => self.show(sound),
            Do::Line(g, l) if g == self.gen_ && mode == Mode::Rec => self.noticed(&l),
            Do::Gone(g) if g == self.gen_ => self.lost(),
            Do::Record if mode == Mode::Off && self.phone.is_some() => self.record(),
            Do::StopRecord if mode == Mode::Rec => self.stop_record(),
            Do::Key(code) if self.phone.is_some() && mode != Mode::Play => {
                self.tell(&format!("k {code}"));
            }
            Do::Drop(i) if mode == Mode::Draft => self.set(|s| {
                if i < s.draft.steps.len() {
                    s.draft.steps.remove(i);
                }
            }),
            Do::AskFirst(i, on) if mode == Mode::Draft => self.set(|s| {
                if let Some(x) = s.draft.steps.get_mut(i) {
                    x.ask = on;
                }
            }),
            Do::Discard if mode == Mode::Draft => self.set(|s| (s.mode, s.draft, s.say, s.error) = Default::default()),
            Do::Save(name) if mode == Mode::Draft => self.save(name),
            Do::Edit(id) if mode == Mode::Off => self.set(|s| {
                if let Some(r) = s.list.iter().find(|r| r.id == id) {
                    (s.draft, s.mode) = (r.clone(), Mode::Draft);
                    (s.say, s.error) = Default::default();
                }
            }),
            Do::Forget(id) if mode == Mode::Off => {
                if let Err(e) = self.shelf.forget(&id) {
                    self.fail(format!("It could not be deleted: {e}"));
                }
                self.set(|s| s.list = self.shelf.all());
            }
            Do::Guide(id) => {
                let r = self.get(|s| s.list.iter().find(|r| r.id == id).cloned());
                match r.map(|r| self.shelf.guide(&r)) {
                    Some(Ok(path)) => {
                        self.set(|s| (s.say, s.error) = (format!("Guide saved: {}", path.display()), String::new()));
                        #[cfg(not(test))]
                        open(&path);
                    }
                    Some(Err(e)) => self.fail(format!("The guide could not be made: {e}")),
                    None => {}
                }
            }
            Do::Play(id) if mode == Mode::Off && self.phone.is_some() => self.play(&id),
            _ => {}
        }
    }

    // ---- connecting

    fn pair(&mut self, addr: &str, code: &str) {
        let Some(to) = local(addr) else { return self.fail("Type the address from the phone’s pairing screen, for example 192.168.1.25:41234.") };
        let code = code.trim();
        if code.len() != 6 || !code.bytes().all(|b| b.is_ascii_digit()) {
            return self.fail("The pairing code has 6 digits.");
        }
        self.set(|s| (s.phase, s.say, s.error) = (Phase::Busy, "Pairing…".into(), String::new()));
        let said = self.tools.run(&["pair", &to, code], ms(20_000)).unwrap_or_default();
        if !said.to_lowercase().contains("successfully paired") {
            self.set(|s| s.phase = Phase::Idle);
            return self.fail(if said.contains("Wrong password") { "Pairing failed. The code changes each time, so use the one on the phone now." } else { "The phone did not answer. Keep its pairing screen open, and check that both are on the same network." });
        }
        // the phone listens for the real link on another port, which it announces
        self.set(|s| s.say = "Paired. Finding the phone…".into());
        let ip = to.split(':').next().unwrap_or("").to_string() + ":";
        for _ in 0..6 {
            let near = self.tools.run(&["mdns", "services"], ms(6000)).map(|t| services(&t)).unwrap_or_default();
            if let Some((_, a)) = near.into_iter().find(|(pair, a)| !pair && a.starts_with(&ip)) {
                return self.connect(&a, false);
            }
            std::thread::sleep(ms(700));
        }
        self.set(|s| (s.phase, s.last, s.say) = (Phase::Idle, ip, "Paired. Now type the port from the main Wireless debugging screen. It is a different number.".into()));
    }

    /// `known`: adb already has this phone (the emulator in the tests).
    fn connect(&mut self, addr: &str, known: bool) {
        self.set(|s| (s.phase, s.say, s.error) = (Phase::Busy, "Connecting…".into(), String::new()));
        match self.link(addr, known) {
            Ok(name) => {
                self.set(|s| (s.phase, s.name, s.last, s.say) = (Phase::Live, name, addr.into(), String::new()));
                let _ = std::fs::create_dir_all(&self.shelf.0).and_then(|()| std::fs::write(self.shelf.0.join("last-phone"), addr));
                if !known {
                    self.show(false);
                }
            }
            Err(e) => {
                let _ = self.tools.run(&["disconnect"], ms(3000));
                self.set(|s| s.phase = Phase::Idle);
                self.fail(e);
            }
        }
    }

    fn shell(&self, serial: &str, command: &str) -> Result<String> {
        self.tools.run(&["-s", serial, "shell", command], ms(10_000))
    }

    fn link(&mut self, addr: &str, known: bool) -> Result<String> {
        if !known {
            let said = self.tools.run(&["connect", addr], ms(12_000)).unwrap_or_default();
            if !said.contains("connected to") || said.contains("failed") || said.contains("cannot") {
                bail!(if said.contains("auth") { "This laptop is not paired with that phone yet. Pair it first." } else { "Could not connect. Check that Wireless debugging is on, the port is the current one, and this laptop is paired." });
            }
        }
        let maker = self.shell(addr, "getprop ro.product.model")?;
        let home = self.shell(addr, "cmd package resolve-activity --brief -a android.intent.action.MAIN -c android.intent.category.HOME | tail -n 1")?;
        let jar = std::env::temp_dir().join(format!("untether-{}.jar", std::process::id()));
        std::fs::write(&jar, PHONE_JAR)?;
        let pushed = self.tools.run(&["-s", addr, "push", &jar.to_string_lossy(), ON_PHONE], ms(15_000));
        let _ = std::fs::remove_file(&jar);
        if !pushed?.contains("pushed") {
            bail!("The phone did not take Untether’s small helper file.");
        }
        let mut hands = self.tools.command(&["-s", addr, "shell", &format!("CLASSPATH={ON_PHONE} app_process / untether.Phone")]).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn()?;
        self.gen_ += 1;
        let (g, tx) = (self.gen_, self.tx.clone());
        let out = hands.stdout.take().context("no output")?;
        std::thread::spawn(move || {
            for l in BufReader::new(out).split(b'\n').map_while(|l| l.ok()) {
                let _ = tx.send(Do::Line(g, String::from_utf8_lossy(&l).trim_end().into()));
            }
            let _ = tx.send(Do::Gone(g));
        });
        self.phone = Some(Phone { serial: addr.into(), hands, scrcpy: None, home: home.split('/').next().unwrap_or("").trim().into(), views: vec![], shot: None, shots: vec![], from_home: None });
        let ready = self.wait_line(ms(10_000), |l| (l == "ready").then_some(()));
        let _ = self.shell(addr, &format!("rm -f {ON_PHONE}")); // it is running from memory now: nothing stays behind on the phone
        if ready.is_err() {
            self.drop_phone();
            bail!("Untether’s helper did not start on this phone.");
        }
        Ok(maker)
    }

    fn show(&mut self, sound: bool) {
        let Some(p) = &mut self.phone else { return };
        if let Some(mut c) = p.scrcpy.take() {
            let _ = c.kill();
            let _ = c.wait();
        }
        let title = self.state.lock().unwrap().name.clone();
        match self.tools.show(&p.serial, &title, sound) {
            Ok(c) => p.scrcpy = Some(c),
            Err(e) => self.fail(format!("The phone’s screen could not be opened: {e}")),
        }
        self.check_screen();
    }

    fn drop_phone(&mut self) {
        self.gen_ += 1;
        if let Some(mut p) = self.phone.take() {
            drop(p.hands.stdin.take()); // it ends by itself when this closes
            for c in [Some(&mut p.hands), p.scrcpy.as_mut()].into_iter().flatten() {
                let _ = c.kill();
                let _ = c.wait();
            }
            let _ = self.tools.run(&["disconnect"], ms(3000));
        }
    }
    fn let_go(&mut self) {
        self.drop_phone();
        self.set(|s| {
            // what was recorded is kept, to be saved
            let keep = matches!(s.mode, Mode::Rec | Mode::Draft) && !s.draft.steps.is_empty();
            s.mode = if keep { Mode::Draft } else { Mode::Off };
            (s.phase, s.screen_open, s.question) = (Phase::Idle, false, None);
        });
    }
    fn lost(&mut self) {
        self.let_go();
        self.fail("The phone went away. It may have left the network, or Wireless debugging was turned off.");
    }

    fn tell(&mut self, line: &str) {
        if let Some(i) = self.phone.as_mut().and_then(|p| p.hands.stdin.as_mut()) {
            let _ = writeln!(i, "{line}").and_then(|()| i.flush());
        }
    }

    // ---- recording: the phone says what was pressed, wherever it was pressed

    fn record(&mut self) {
        if let Some(p) = &mut self.phone {
            (p.shot, p.from_home) = (None, None);
            p.views.clear();
            p.shots.clear();
        }
        self.tell(&format!("k {HOME}"));
        self.tell("w");
        self.set(|s| (s.mode, s.draft, s.say, s.error) = (Mode::Rec, Routine::default(), "Do the task on the phone, or in its window.".into(), String::new()));
    }

    fn push(&mut self, step: Step) {
        self.set(|s| {
            if s.draft.steps.len() < MAX_STEPS {
                s.draft.steps.push(step);
                s.error.clear();
            } else {
                s.error = format!("A routine can have {MAX_STEPS} steps.");
            }
        });
    }

    fn noticed(&mut self, line: &str) {
        let Some(p) = &mut self.phone else { return };
        let (kind, rest) = line.split_once(' ').unwrap_or((line, ""));
        match kind {
            "screen" => {
                let (at, xml) = timed(rest);
                if let Some(v) = View::parse(xml) {
                    #[cfg(test)]
                    (*tests::SCREEN.lock().unwrap() = Some(v.clone()));
                    p.views.push((at, v));
                    if p.views.len() > 2 {
                        p.views.remove(0);
                    }
                }
            }
            "shot" => p.shot = STANDARD.decode(rest).ok(),
            "front" => {
                // an app opened from the home screen is remembered as the app, and starts at its first screen, as it will when played
                let fresh = p.from_home.is_some_and(|t| t.elapsed() < ms(5000));
                if !fresh || rest == p.home || rest == "com.android.systemui" {
                    return;
                }
                p.from_home = None;
                let serial = p.serial.clone();
                // an app may have been left on a page that belongs to another app (Settings on its search page): the app that owns the
                // task is the one that was opened
                let owner = self.shell(&serial, "dumpsys activity recents | grep -m 1 -E 'mActivityComponent|realActivity'").unwrap_or_default();
                let pkg = owner.split_once('=').and_then(|(_, r)| r.trim_start_matches('{').split('/').next()).filter(|p| open_command(p).is_some()).unwrap_or(rest).to_string();
                let Some(cmd) = open_command(&pkg) else { return };
                self.set(|s| {
                    if let Some(last) = s.draft.steps.last_mut() {
                        let name = if let Act::Tap { target, .. } = &last.act { target.label.clone() } else { String::new() };
                        last.act = Act::Open { name: if name.is_empty() { pkg.clone() } else { name }, pkg };
                        last.ask = false;
                    }
                });
                let _ = self.shell(&serial, &cmd);
            }
            "key" => {
                let typed = self.get(|s| matches!(s.draft.steps.last(), Some(Step { act: Act::Text { .. }, .. })));
                if let Ok(code) = rest.parse() {
                    let mut s = Step::new(Act::Key { code });
                    s.ask = code == ENTER && typed; // Enter after typing may send a message
                    self.push(s);
                }
            }
            "click" | "hold" => {
                let (at, xml) = timed(rest);
                let Some(pressed) = View::parse(xml) else { return };
                let n = &pressed.nodes[0];
                if n.pkg == "com.android.systemui" {
                    // the phone's own Back and Home buttons
                    let code = if n.id.ends_with("/back") { BACK } else if n.id.contains("/home") { HOME } else { return };
                    return self.push(Step::new(Act::Key { code }));
                }
                let empty = View::default();
                // the screen as it was before this press
                let before = p.views.iter().rev().find(|v| v.0 <= at).or(p.views.last()).map(|v| &v.1).unwrap_or(&empty);
                let size = before.nodes.first().map(|_| before.size());
                let Some((target, at)) = before.describe(&pressed) else {
                    return self.set(|s| s.error = "That button has no name, so it was not recorded.".into());
                };
                p.from_home = (n.pkg == p.home).then(Instant::now);
                let mut step = Step::new(Act::Tap { long: kind == "hold", target: target.clone() });
                step.ask = risky(&target.label);
                if let (Some(jpg), Some((w, h))) = (p.shot.take(), size) {
                    let name = format!("{}.jpg", new_id());
                    step.spot = (at[2] > at[0]).then(|| [at[0] as f32 / w as f32, at[1] as f32 / h as f32, (at[2] - at[0]) as f32 / w as f32, (at[3] - at[1]) as f32 / h as f32]);
                    p.shots.push((name.clone(), jpg));
                    step.shot = Some(name);
                }
                self.push(step);
            }
            "text" => {
                let mut w = rest.splitn(3, ' ');
                let (secret, words, node) = (w.next() == Some("1"), w.next().unwrap_or(""), w.next().unwrap_or(""));
                if secret {
                    if self.get(|s| s.draft.steps.last().map(|x| &x.act) != Some(&Act::Secret)) {
                        self.push(Step::new(Act::Secret));
                    }
                    return;
                }
                let Some(field) = View::parse(node) else { return };
                if !field.nodes[0].focused {
                    return; // the app wrote this, not the person
                }
                let text = STANDARD.decode(words).ok().and_then(|b| String::from_utf8(b).ok()).unwrap_or_default();
                let target = p.views.last().map(|v| &v.1).unwrap_or(&field).describe(&field).map(|d| d.0).unwrap_or(Target { label: String::new(), id: String::new(), cls: "EditText".into(), pkg: field.nodes[0].pkg.clone(), nth: 0, of: 1 });
                let old = self.get(|s| s.draft.steps.iter().rposition(|x| matches!(&x.act, Act::Text { target: t, .. } if t.id == target.id && t.nth == target.nth)).filter(|&i| i + 1 == s.draft.steps.len()));
                match old {
                    Some(i) if text.is_empty() => self.set(|s| drop(s.draft.steps.remove(i))),
                    Some(i) => self.set(|s| s.draft.steps[i].act = Act::Text { target, text }),
                    None if text.is_empty() => {}
                    None => self.push(Step::new(Act::Text { target, text })),
                }
            }
            _ => {}
        }
    }

    fn stop_record(&mut self) {
        // what the phone already said but was not read yet
        std::thread::sleep(ms(250));
        while let Ok(d) = self.rx.try_recv() {
            if matches!(&d, Do::Line(..) | Do::Gone(_)) {
                self.act(d);
            }
        }
        self.tell("q");
        self.set(|s| {
            let any = !s.draft.steps.is_empty();
            s.mode = if any { Mode::Draft } else { Mode::Off };
            s.say = if any { "Check the steps, then save." } else { "Nothing was recorded." }.into();
        });
    }

    fn save(&mut self, name: String) {
        let name: String = name.trim().chars().take(60).collect();
        let mut r = self.get(|s| s.draft.clone());
        if name.is_empty() || r.steps.is_empty() {
            return self.fail(if name.is_empty() { "Give it a name." } else { "There are no steps to save." });
        }
        r.name = name;
        if r.id.is_empty() {
            r.id = new_id();
        }
        let shots: Vec<_> = self.phone.as_mut().map(|p| p.shots.iter().filter(|(n, _)| r.steps.iter().any(|s| s.shot.as_ref() == Some(n))).cloned().collect()).unwrap_or_default();
        // the link may be gone: then the pictures are too, and the guide simply has fewer
        if let Err(e) = self.shelf.save(&r, &shots) {
            return self.fail(format!("It could not be saved: {e}"));
        }
        self.set(|s| {
            (s.mode, s.draft, s.error) = Default::default();
            s.say = format!("Saved “{}”.", r.name);
            s.list = self.shelf.all();
        });
    }

    // ---- playing

    fn play(&mut self, id: &str) {
        let Some(r) = self.get(|s| s.list.iter().find(|r| r.id == id).cloned()) else { return };
        self.set(|s| (s.mode, s.draft, s.at, s.say, s.error) = (Mode::Play, r.clone(), 0, String::new(), String::new()));
        let done = self.play_all(&r);
        self.tell("q");
        let at = self.get(|s| s.at);
        if self.phone.is_none() {
            return; // lost() has already said so
        }
        self.set(|s| {
            (s.mode, s.draft, s.question) = (Mode::Off, Routine::default(), None);
            match done {
                Ok(()) => s.say = format!("Finished “{}”.", r.name),
                Err(Stop::User) => s.say = "Stopped.".into(),
                Err(Stop::Why(w)) => s.error = format!("Stopped at step {}, {}. {w}", at + 1, r.steps[at].say()),
            }
        });
    }

    fn play_all(&mut self, r: &Routine) -> Played<()> {
        self.tell(&format!("k {HOME}"));
        self.pause(ms(700))?;
        for (i, step) in r.steps.iter().enumerate() {
            self.set(|s| s.at = i);
            self.play_one(step)?;
            self.pause(ms(350))?;
        }
        Ok(())
    }

    fn play_one(&mut self, step: &Step) -> Played<()> {
        match &step.act {
            Act::Open { pkg, .. } => {
                let serial = self.phone.as_ref().map(|p| p.serial.clone()).unwrap_or_default();
                let said = open_command(pkg).and_then(|c| self.shell(&serial, &c).ok()).unwrap_or("error".into()).to_lowercase();
                if said.contains("error") || said.contains("no activities") {
                    return why("This app could not be opened. Is it on this phone?");
                }
            }
            Act::Key { code } => {
                if step.ask {
                    self.ask(Ask::Confirm, format!("{}?", step.say()))?;
                }
                self.tell(&format!("k {code}"));
            }
            Act::Secret => {
                self.ask(Ask::Secret, "Type the password on the phone, then press Continue. It is not saved.".into())?;
            }
            Act::Text { target, text } => {
                let text = if step.ask { self.ask(Ask::Text, "What should be typed?".into())? } else { text.clone() };
                let (x, y) = self.seek(target)?;
                self.tell(&format!("f {x} {y} {}", STANDARD.encode(text)));
                if !self.wait_line(ms(6000), |l| l.strip_prefix("ok ").map(|r| r == "true"))? {
                    return why("The phone would not take text there.");
                }
            }
            Act::Tap { target, long } => {
                let mut at = self.seek(target)?;
                if step.ask {
                    self.ask(Ask::Confirm, format!("{}?", step.say()))?;
                    at = self.seek(target)?; // the screen may have changed meanwhile
                }
                self.tell(&format!("d {} {}", at.0, at.1));
                self.pause(ms(if *long { 750 } else { 60 }))?;
                self.tell(&format!("u {} {}", at.0, at.1));
            }
        }
        Ok(())
    }

    fn read(&mut self) -> Played<Option<View>> {
        self.reads += 1;
        let head = format!("view {} ", self.reads);
        self.tell(&format!("r {}", self.reads));
        let v = self.wait_line(ms(8000), |l| l.strip_prefix(&head).map(View::parse).or(l.starts_with("error").then_some(None)));
        match v {
            Err(Stop::Why(_)) => Ok(None), // a busy phone: seek() tries again
            v => v,
        }
    }

    /// Where the button is, once it stands still. Waits for a screen that is loading, then scrolls on to look further down.
    fn seek(&mut self, t: &Target) -> Played<(i32, i32)> {
        let began = Instant::now();
        let mut last = None;
        let mut pages = 0;
        let mut turned = Instant::now();
        let mut any = Instant::now();
        loop {
            if any.elapsed() > ms(25_000) {
                return why("The phone’s screen could not be read.");
            }
            if let Some(v) = self.read()? {
                any = Instant::now();
                match v.find(t) {
                    Ok(n) => {
                        if last == Some(n.at) {
                            return Ok(n.middle());
                        }
                        last = Some(n.at);
                    }
                    Err(Miss::Several) if began.elapsed() > ms(3000) => return why("More than one thing on the screen has this name, and it is not clear which one is meant."),
                    Err(_) => {
                        last = None;
                        if turned.elapsed() > ms(if pages == 0 { 3000 } else { 500 }) {
                            let list = v.list().map(|l| l.middle()).filter(|_| pages < 15 && v.front == t.pkg);
                            let more = match list {
                                Some((x, y)) => {
                                    self.tell(&format!("n {x} {y}"));
                                    self.wait_line(ms(6000), |l| l.strip_prefix("ok ").map(|r| r == "true"))?
                                }
                                None => false,
                            };
                            if !more && began.elapsed() > ms(7000) {
                                return why("It is not on the screen.");
                            }
                            pages += 1;
                            turned = Instant::now();
                        }
                    }
                }
            }
            self.pause(ms(110))?;
        }
    }

    fn ask(&mut self, kind: Ask, say: String) -> Played<String> {
        self.set(|s| s.question = Some((kind, say)));
        let a = loop {
            match self.next(ms(500))? {
                Some(Do::Answer(a)) => break a,
                _ => continue,
            }
        };
        self.set(|s| s.question = None);
        a.map_or_else(|| why("You said no."), Ok)
    }

    fn pause(&mut self, d: Duration) -> Played<()> {
        let end = Instant::now() + d;
        while let Some(left) = end.checked_duration_since(Instant::now()).filter(|l| !l.is_zero()) {
            self.next(left)?;
        }
        Ok(())
    }

    /// Waits for a line the phone says.
    fn wait_line<T>(&mut self, limit: Duration, f: impl Fn(&str) -> Option<T>) -> Played<T> {
        let end = Instant::now() + limit;
        while let Some(left) = end.checked_duration_since(Instant::now()) {
            if let Some(Do::Line(g, l)) = self.next(left)?
                && g == self.gen_
                && let Some(t) = f(&l)
            {
                return Ok(t);
            }
        }
        why("The phone did not answer.")
    }

    /// The next message while a routine plays. Stop, Disconnect and a lost phone end it; other requests wait for another time.
    fn next(&mut self, left: Duration) -> Played<Option<Do>> {
        let d = match self.rx.recv_timeout(left) {
            Ok(d) => d,
            Err(_) => return Ok(None),
        };
        match d {
            Do::StopPlay => Err(Stop::User),
            Do::Disconnect | Do::Quit => {
                let _ = self.tx.send(d); // dealt with as soon as the routine has ended
                Err(Stop::User)
            }
            Do::Gone(g) if g == self.gen_ => {
                self.lost();
                Err(Stop::User)
            }
            d => Ok(Some(d)),
        }
    }
}

/// "TIME SCREEN" as the phone sends it.
fn timed(s: &str) -> (u64, &str) {
    s.split_once(' ').map_or((0, s), |(t, r)| (t.parse().unwrap_or(0), r))
}

/// Opens an app at its first screen. The name goes into a command on the phone, so it is checked.
fn open_command(pkg: &str) -> Option<String> {
    let ok = pkg.contains('.') && pkg.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'.' || b == b'_');
    ok.then(|| format!("c=$(cmd package resolve-activity --brief -a android.intent.action.MAIN -c android.intent.category.LAUNCHER {pkg} | tail -n 1); case \"$c\" in {pkg}/*) am start -n \"$c\" -f 0x10008000;; *) monkey -p {pkg} -c android.intent.category.LAUNCHER 1;; esac"))
}

fn new_id() -> String {
    use std::sync::atomic::{AtomicU32, Ordering};
    static N: AtomicU32 = AtomicU32::new(0);
    let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_millis();
    format!("{t:x}-{:x}", N.fetch_add(1, Ordering::Relaxed))
}

#[cfg_attr(test, allow(dead_code))]
fn open(path: &PathBuf) {
    let mut c = if cfg!(target_os = "macos") { std::process::Command::new("open") } else if cfg!(windows) { std::process::Command::new("explorer") } else { std::process::Command::new("xdg-open") };
    let _ = crate::adb::quiet(c.arg(path)).spawn();
}

#[cfg(test)]
impl Worker {
    fn for_test(tools: Tools, shelf: Shelf) -> (Arc<Mutex<State>>, Sender<Do>, std::thread::JoinHandle<()>) {
        let serial = std::env::var("UNTETHER_SERIAL").unwrap();
        let state = Arc::new(Mutex::new(State::default()));
        let (tx, rx) = channel();
        let mut w = Worker { state: state.clone(), tx: tx.clone(), rx, wake: Arc::new(|| {}), tools: Arc::new(tools), shelf, phone: None, gen_: 0, reads: 0 };
        let h = std::thread::spawn(move || {
            w.connect(&serial, true);
            w.run()
        });
        (state, tx, h)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    pub static SCREEN: Mutex<Option<View>> = Mutex::new(None);

    #[test]
    fn only_app_names_go_into_commands() {
        assert!(open_command("com.android.settings").is_some());
        assert!(["x; reboot", "a.b$(id)", "settings", ""].iter().all(|p| open_command(p).is_none()));
    }

    /// On a real Android (an emulator). UNTETHER_SERIAL=emulator-5554 UNTETHER_ADB_PORT=5048 UNTETHER_TOOLS=... cargo test -- --ignored --nocapture
    #[test]
    #[ignore]
    fn on_android() {
        let shelf = Shelf(std::env::temp_dir().join(format!("untether-emu-{}", std::process::id())));
        let root = shelf.0.clone();
        let t = Tools::find().expect("UNTETHER_TOOLS");
        let serial = std::env::var("UNTETHER_SERIAL").unwrap();
        let sh = |c: &str| t.run(&["-s", &serial, "shell", c], ms(20_000)).unwrap();
        let (state, tx, h) = Worker::for_test(Tools::find().unwrap(), shelf);
        let until = |what: &str, f: &dyn Fn(&State) -> bool| {
            let end = Instant::now() + ms(40_000);
            while !f(&state.lock().unwrap()) {
                let s = state.lock().unwrap();
                assert!(Instant::now() < end, "waiting for: {what}. mode {:?} say {:?} error {:?} steps {:?} question {:?}", s.mode, s.say, s.error, s.draft.steps.iter().map(|x| format!("{} {:?}", x.say(), x.act).chars().take(120).collect::<String>()).collect::<Vec<_>>(), s.question);
                drop(s);
                std::thread::sleep(ms(50));
            }
            println!("ok  {what}");
        };
        let steps = || state.lock().unwrap().draft.steps.iter().map(Step::say).collect::<Vec<_>>();
        // a person's finger: Android's own `input`, not our program
        let tap = |name: &str| {
            for _ in 0..12 {
                let v = SCREEN.lock().unwrap().clone();
                if let Some(n) = v.as_ref().and_then(|v| v.nodes.iter().find(|n| n.text == name && n.at[3] < 2380)) {
                    let (x, y) = n.middle();
                    sh(&format!("input tap {x} {y}"));
                    return;
                }
                std::thread::sleep(ms(400));
            }
            panic!("no {name} on the screen: {:?}", SCREEN.lock().unwrap().as_ref().map(|v| (v.front.clone(), v.nodes.iter().filter(|n| !n.text.is_empty()).map(|n| (n.text.clone(), n.at)).collect::<Vec<_>>())));
        };
        until("connected", &|s| s.phase == Phase::Live);
        assert!(!sh("ls /data/local/tmp").contains("untether-"), "nothing is left on the phone");
        sh("am force-stop com.android.settings");
        tx.send(Do::Record).unwrap();
        until("recording", &|s| s.mode == Mode::Rec);
        std::thread::sleep(ms(1500));
        sh("input swipe 500 1800 500 400 250"); // the app list
        std::thread::sleep(ms(1500));
        tap("Settings");
        until("an app opened from home is remembered as the app", &|s| matches!(s.draft.steps.last().map(|x| &x.act), Some(Act::Open { pkg, .. }) if pkg == "com.android.settings"));
        std::thread::sleep(ms(2500));
        tap("Apps");
        std::thread::sleep(ms(2500));
        println!("steps {:?}", steps());
        tx.send(Do::Key(BACK)).unwrap();
        std::thread::sleep(ms(1500));
        tap("Search settings");
        std::thread::sleep(ms(3000));
        sh("input text wallpaper");
        until("typing is one step with the whole text", &|s| matches!(s.draft.steps.last().map(|x| &x.act), Some(Act::Text { text, .. }) if text.ends_with("allpaper")));
        tx.send(Do::StopRecord).unwrap();
        until("the steps to check", &|s| s.mode == Mode::Draft);
        println!("steps {:?}", steps());
        assert_eq!(steps()[..4], ["Open Settings", "Tap “Apps”", "Press Back", "Tap “Search settings”"]);
        tx.send(Do::Save("Wallpaper search".into())).unwrap();
        until("saved, with pictures", &|s| s.list.len() == 1 && s.list[0].steps.iter().any(|x| x.shot.is_some() && x.spot.is_some()));
        let id = state.lock().unwrap().list[0].id.clone();
        tx.send(Do::Guide(id.clone())).unwrap();
        until("a guide", &|s| s.say.starts_with("Guide saved"));
        let guide = state.lock().unwrap().say.replace("Guide saved: ", "");
        std::fs::copy(guide, std::env::temp_dir().join("untether-guide.html")).unwrap();

        sh("am force-stop com.android.settings");
        let t0 = Instant::now();
        tx.send(Do::Play(id)).unwrap();
        until("playing", &|s| s.mode == Mode::Play);
        until("it plays to the end", &|s| s.mode == Mode::Off);
        let (say, error) = { let s = state.lock().unwrap(); (s.say.clone(), s.error.clone()) };
        println!("played 5 steps in {:.1} s: {say:?} {error:?}", t0.elapsed().as_secs_f32());
        assert!(error.is_empty());
        assert!(sh("dumpsys activity top | grep -c -i search").trim() != "0", "the phone shows the search");

        // a button far down a list, and one that is not there
        let shelf = Shelf(root.clone());
        let mk = |id: &str, label: &str, ask| {
            let mut s = Step::new(Act::Tap { long: false, target: Target { label: label.into(), id: String::new(), cls: "LinearLayout".into(), pkg: "com.android.settings".into(), nth: 0, of: 1 } });
            s.ask = ask;
            Routine { id: id.into(), name: id.into(), steps: vec![Step::new(Act::Open { pkg: "com.android.settings".into(), name: "Settings".into() }), s] }
        };
        shelf.save(&mk("far", "System", true), &[]).unwrap();
        shelf.save(&mk("none", "No such thing", false), &[]).unwrap();
        tx.send(Do::Forget("nothing".into())).unwrap(); // reads the folder again
        until("the two more", &|s| s.list.len() == 3);
        tx.send(Do::Play("far".into())).unwrap();
        until("it scrolls to a button further down, and asks first", &|s| s.question.is_some());
        tx.send(Do::Answer(Some(String::new()))).unwrap();
        until("then presses it", &|s| s.mode == Mode::Off && s.say.starts_with("Finished"));
        tx.send(Do::Play("none".into())).unwrap();
        until("a button that is not there: it stops and says so", &|s| s.mode == Mode::Off && s.error.contains("It is not on the screen"));
        println!("    {}", state.lock().unwrap().error);
        tx.send(Do::Play("far".into())).unwrap();
        until("asking again", &|s| s.question.is_some());
        tx.send(Do::StopPlay).unwrap();
        until("Stop ends it", &|s| s.mode == Mode::Off && s.say == "Stopped.");
        tx.send(Do::Disconnect).unwrap();
        until("disconnected", &|s| s.phase == Phase::Idle);
        std::thread::sleep(ms(1500));
        assert!(!sh("ps -A -o ARGS").contains("untether.Phone"), "nothing keeps running on the phone");
        println!("ok  nothing keeps running on the phone");
        std::mem::forget(tx.send(Do::Quit));
        let _ = h;
        std::fs::remove_dir_all(root).unwrap();
    }
}

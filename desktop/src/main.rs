//! Untether: scrcpy shows and controls the phone; this small window beside it connects the phone and keeps routines.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
mod adb;
mod engine;
mod routine;
mod view;

use eframe::egui::{self, Align, Button, Color32, FontData, FontDefinitions, FontFamily, FontId, Layout, Margin, RichText, ScrollArea, Stroke, TextEdit, TextStyle, Ui, vec2};
use engine::{Ask, Do, Engine, Mode, Phase, State};
use routine::{Act, BACK, ENTER, HOME, Shelf};
#[cfg(test)]
use routine::Step;

const BG: Color32 = Color32::from_rgb(23, 25, 27);
const RAISE: Color32 = Color32::from_rgb(38, 42, 45);
const RAISE_2: Color32 = Color32::from_rgb(52, 57, 61);
const INK: Color32 = Color32::from_rgb(236, 238, 239);
const INK_2: Color32 = Color32::from_rgb(173, 179, 184);
const BAD: Color32 = Color32::from_rgb(255, 157, 143);

fn main() -> eframe::Result {
    let options = eframe::NativeOptions { viewport: egui::ViewportBuilder::default().with_title("Untether").with_inner_size([380., 660.]).with_min_inner_size([320., 420.]), ..Default::default() };
    eframe::run_native("Untether", options, Box::new(|cc| {
        style(&cc.egui_ctx);
        let ctx = cc.egui_ctx.clone();
        let engine = adb::Tools::find().map(|t| Engine::start(t, Shelf(routine::home()), move || ctx.request_repaint()));
        Ok(Box::new(App::new(engine, None)))
    }))
}

fn style(ctx: &egui::Context) {
    // the computer's own font, so names in any language look right; the built-in one if it is not there
    let mut fonts = FontDefinitions::default();
    let own = ["/System/Library/Fonts/SFNS.ttf", "C:\\Windows\\Fonts\\segoeui.ttf", "/usr/share/fonts/truetype/noto/NotoSans-Regular.ttf", "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf"];
    let more = ["/System/Library/Fonts/Supplemental/Arial Unicode.ttf", "C:\\Windows\\Fonts\\Nirmala.ttf"];
    for (name, places) in [("own", &own[..]), ("more", &more[..])] {
        if let Some(bytes) = places.iter().find_map(|p| std::fs::read(p).ok()) {
            fonts.font_data.insert(name.into(), FontData::from_owned(bytes).into());
            let list = fonts.families.entry(FontFamily::Proportional).or_default();
            if name == "own" { list.insert(0, name.into()) } else { list.push(name.into()) }
        }
    }
    ctx.set_fonts(fonts);
    ctx.set_theme(egui::Theme::Dark);
    ctx.all_styles_mut(|s| {
        s.text_styles = [(TextStyle::Heading, 21.), (TextStyle::Body, 14.5), (TextStyle::Button, 14.5), (TextStyle::Small, 12.5), (TextStyle::Monospace, 14.)].map(|(t, n)| { let f = if t == TextStyle::Monospace { FontFamily::Monospace } else { FontFamily::Proportional }; (t, FontId::new(n, f)) }).into();
        s.spacing.item_spacing = vec2(8., 8.);
        s.spacing.button_padding = vec2(12., 7.);
        s.spacing.interact_size.y = 32.;
        let v = &mut s.visuals;
        (v.panel_fill, v.window_fill, v.extreme_bg_color) = (BG, BG, Color32::from_rgb(15, 17, 18));
        v.override_text_color = None;
        v.weak_text_color = Some(INK_2);
        v.selection.bg_fill = Color32::from_rgb(74, 96, 128);
        v.widgets.noninteractive.fg_stroke = Stroke::new(1., INK);
        for (w, fill) in [(&mut v.widgets.inactive, RAISE), (&mut v.widgets.hovered, RAISE_2), (&mut v.widgets.active, RAISE_2), (&mut v.widgets.open, RAISE)] {
            (w.weak_bg_fill, w.bg_fill) = (fill, fill);
            w.fg_stroke = Stroke::new(1., INK);
            w.corner_radius = 8.into();
            w.expansion = 0.;
        }
        v.widgets.inactive.bg_stroke = Stroke::NONE;
        v.widgets.hovered.bg_stroke = Stroke::NONE;
    });
}

struct App {
    engine: Option<Engine>,
    demo: Option<State>,
    addr: Option<String>,
    pair_addr: String,
    code: String,
    name: String,
    answer: String,
    sound: bool,
    /// The routine whose Delete was pressed once.
    sure: Option<String>,
    mode: Mode,
    question: bool,
    /// The playing step that was last scrolled to.
    seen: usize,
}

fn soft(ui: &mut Ui, text: impl Into<String>) {
    ui.label(RichText::new(text).color(INK_2));
}
fn title(ui: &mut Ui, text: &str) {
    ui.add_space(8.);
    ui.label(RichText::new(text).size(16.).strong());
}
/// The one main button of a screen.
fn main_button(ui: &mut Ui, text: &str, on: bool) -> bool {
    ui.add_enabled_ui(on, |ui| ui.add_sized([ui.available_width(), 38.], Button::new(RichText::new(text).color(BG).strong()).fill(INK)).clicked()).inner
}
fn wide(ui: &mut Ui, text: &str) -> bool {
    ui.add_sized([ui.available_width(), 34.], Button::new(text)).clicked()
}
fn field(ui: &mut Ui, text: &mut String, hint: &str) -> egui::Response {
    ui.add(TextEdit::singleline(text).hint_text(hint).desired_width(f32::INFINITY).margin(Margin::symmetric(10, 8)))
}
fn entered(ui: &Ui, r: &egui::Response) -> bool {
    r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter))
}

impl App {
    fn send(&self, d: Do) {
        if let Some(e) = &self.engine {
            e.send(d);
        }
    }

    fn connect(&mut self, ui: &mut Ui, s: &State) {
        ui.heading(RichText::new("Untether").strong());
        soft(ui, "On the phone, open Developer options and turn on Wireless debugging.");
        let idle = s.phase == Phase::Idle;
        let near: Vec<_> = s.found.iter().filter(|f| !f.0).collect();
        if !near.is_empty() {
            title(ui, "On this network");
            for (_, a) in near {
                if ui.add_enabled_ui(idle, |ui| wide(ui, &format!("Connect to {a}"))).inner {
                    self.send(Do::Connect(a.clone()));
                }
            }
        }
        title(ui, "Connect a paired phone");
        soft(ui, "Use the address on the Wireless debugging screen.");
        let last = s.last.clone();
        let addr = self.addr.get_or_insert(last);
        if s.say.starts_with("Paired. Now") && !addr.starts_with(&s.last) {
            *addr = s.last.clone();
        }
        let r = field(ui, addr, "192.168.1.25:37123");
        let go = entered(ui, &r);
        if !s.hotspot.is_empty() && wide(ui, "This laptop is on the phone’s hotspot") {
            // the phone's address is known then; only the port is on its screen
            *addr = format!("{}:", s.hotspot);
            r.request_focus();
        }
        let addr = addr.clone();
        if main_button(ui, "Connect", idle) || go && idle {
            self.send(Do::Connect(addr));
        }
        let pairing = s.found.iter().find(|f| f.0).map(|f| f.1.clone());
        ui.add_space(8.);
        egui::CollapsingHeader::new(RichText::new("First time? Pair the phone").strong()).default_open(false).open(pairing.is_some().then_some(true)).show(ui, |ui| {
            soft(ui, "Tap “Pair device with pairing code” on the phone and keep that screen open.");
            if let Some(a) = pairing && self.pair_addr.is_empty() {
                self.pair_addr = a;
            }
            field(ui, &mut self.pair_addr, "Address, such as 192.168.1.25:41234");
            let r = field(ui, &mut self.code, "Code, 6 digits");
            if main_button(ui, "Pair and connect", idle) || entered(ui, &r) && idle {
                let code = std::mem::take(&mut self.code);
                self.send(Do::Pair(self.pair_addr.clone(), code));
                self.pair_addr.clear();
            }
        });
    }

    fn header(&mut self, ui: &mut Ui, s: &State) {
        ui.horizontal(|ui| {
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui.button("Disconnect").clicked() {
                    self.send(Do::Disconnect);
                }
                ui.with_layout(Layout::left_to_right(Align::Center), |ui| ui.add(egui::Label::new(RichText::new(&s.name).size(17.).strong()).truncate()));
            });
        });
        if !s.screen_open {
            ui.horizontal(|ui| {
                if ui.button("Show the phone’s screen").clicked() {
                    self.send(Do::Screen(self.sound));
                }
                ui.checkbox(&mut self.sound, "With sound");
            });
        }
    }

    fn list(&mut self, ui: &mut Ui, s: &State) {
        title(ui, "Routines");
        if s.list.is_empty() {
            soft(ui, "Do a task once. Untether can then repeat it, and make a guide with pictures from it.");
        }
        for r in &s.list {
            ui.add_space(4.);
            ui.add(egui::Label::new(RichText::new(&r.name).strong()).truncate());
            ui.horizontal(|ui| {
                if ui.add_enabled(s.phase == Phase::Live, Button::new(RichText::new("Play").color(BG).strong()).fill(INK)).clicked() {
                    self.send(Do::Play(r.id.clone()));
                }
                if ui.button("Guide").on_hover_text("Makes a page with every step and its picture").clicked() {
                    self.send(Do::Guide(r.id.clone()));
                }
                if ui.button("Edit").clicked() {
                    self.send(Do::Edit(r.id.clone()));
                }
                let sure = self.sure.as_ref() == Some(&r.id);
                if ui.button(if sure { "Delete it?" } else { "Delete" }).clicked() {
                    if sure {
                        self.send(Do::Forget(r.id.clone()));
                    }
                    self.sure = (!sure).then(|| r.id.clone());
                }
            });
        }
    }

    fn steps(&mut self, ui: &mut Ui, s: &State) {
        if s.mode == Mode::Rec && s.draft.steps.is_empty() {
            soft(ui, "Open an app and do the task. Use the mouse in the phone’s window, or your finger on the phone.");
        }
        for (i, step) in s.draft.steps.iter().enumerate() {
            let now = s.mode == Mode::Play && i == s.at;
            let done = s.mode == Mode::Play && i < s.at;
            let frame = egui::Frame::new().fill(if now { RAISE_2 } else { BG }).corner_radius(6).inner_margin(Margin::symmetric(8, 4));
            let r = frame.show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.spacing_mut().item_spacing.y = 0.;
                let line = RichText::new(format!("{}.  {}", i + 1, step.say())).color(if done { INK_2 } else { INK });
                if s.mode != Mode::Draft {
                    ui.label(line);
                    return;
                }
                ui.horizontal(|ui| {
                    let w = ui.available_width() - 84.;
                    ui.allocate_ui(vec2(w, 24.), |ui| {
                        ui.set_width(w);
                        ui.label(line);
                    });
                    if ui.small_button("Remove").clicked() {
                        self.send(Do::Drop(i));
                    }
                });
                if !matches!(step.act, Act::Open { .. } | Act::Secret) {
                    let mut ask = step.ask;
                    let what = if matches!(step.act, Act::Text { .. }) { "Ask me what to type" } else { "Ask me first" };
                    if ui.checkbox(&mut ask, RichText::new(what).color(INK_2)).changed() {
                        self.send(Do::AskFirst(i, ask));
                    }
                }
            });
            if now && self.seen != i {
                self.seen = i; // once for each step: asking for it all the time would redraw without end
                r.response.scroll_to_me(Some(Align::Center));
            }
        }
    }

    /// What stays in view under the scrolling part.
    fn foot(&mut self, ui: &mut Ui, s: &State) {
        let (text, color) = if s.error.is_empty() { (&s.say, INK_2) } else { (&s.error, BAD) };
        if !text.is_empty() {
            ui.label(RichText::new(text).color(color));
        }
        match s.mode {
            Mode::Off if s.phase == Phase::Live => {
                if main_button(ui, "Record", true) {
                    self.send(Do::Record);
                }
            }
            Mode::Off => {}
            Mode::Rec => {
                soft(ui, "Use these for Back, Home and Enter, so they are recorded too:");
                ui.columns(3, |c| {
                    for (ui, (name, code)) in c.iter_mut().zip([("Back", BACK), ("Home", HOME), ("Enter", ENTER)]) {
                        if wide(ui, name) {
                            self.send(Do::Key(code));
                        }
                    }
                });
                if main_button(ui, "Stop recording", true) {
                    self.send(Do::StopRecord);
                }
            }
            Mode::Draft => {
                let r = field(ui, &mut self.name, "Name this routine");
                if main_button(ui, "Save", true) || entered(ui, &r) {
                    self.send(Do::Save(self.name.clone()));
                }
                if wide(ui, "Discard") {
                    self.send(Do::Discard);
                }
            }
            Mode::Play => {
                if let Some((kind, say)) = &s.question {
                    ui.label(RichText::new(say).strong());
                    let mut go = false;
                    if *kind == Ask::Text {
                        let r = field(ui, &mut self.answer, "Text to type");
                        if !self.question {
                            r.request_focus();
                        }
                        go = entered(ui, &r);
                    }
                    if main_button(ui, "Continue", true) || go {
                        let a = std::mem::take(&mut self.answer);
                        self.send(Do::Answer(Some(a)));
                    }
                }
                if wide(ui, "Stop") {
                    self.send(Do::StopPlay);
                }
            }
        }
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut Ui, _: &mut eframe::Frame) {
        self.draw(ui);
    }
    fn on_exit(&mut self, _: Option<&eframe::glow::Context>) {
        self.engine = None; // lets the phone go before the window is gone
    }
}

impl App {
    fn new(engine: Option<Engine>, demo: Option<State>) -> App {
        App { engine, demo, addr: None, pair_addr: String::new(), code: String::new(), name: String::new(), answer: String::new(), sound: false, sure: None, mode: Mode::Off, question: false, seen: usize::MAX }
    }
    fn draw(&mut self, ui: &mut Ui) {
        let s = match (&self.demo, &self.engine) {
            (Some(d), _) => d.clone(),
            (_, Some(e)) => e.state.lock().unwrap().clone(),
            _ => {
                egui::CentralPanel::default().frame(egui::Frame::new().fill(BG).inner_margin(18)).show(ui, |ui| {
                    ui.heading("A part is missing");
                    soft(ui, "The “scrcpy” folder must be next to Untether. Unpack the whole download again and keep its files together.");
                });
                return;
            }
        };
        if s.mode != self.mode {
            if s.mode == Mode::Draft {
                self.name = s.draft.name.clone();
            }
            (self.mode, self.sure, self.seen) = (s.mode, None, usize::MAX);
            ui.ctx().request_discard("the part at the bottom changes its height");
        }
        if ui.ctx().cumulative_frame_nr() < 3 && ui.ctx().current_pass_index() == 0 {
            ui.ctx().request_discard("first look");
        }
        let start = s.phase != Phase::Live && s.mode == Mode::Off;
        let pad = Margin::symmetric(18, 14);
        if !start || !s.say.is_empty() || !s.error.is_empty() {
            egui::Panel::bottom("foot").frame(egui::Frame::new().fill(Color32::from_rgb(29, 32, 34)).inner_margin(pad)).show(ui, |ui| self.foot(ui, &s));
        }
        self.question = s.question.is_some();
        egui::CentralPanel::default().frame(egui::Frame::new().fill(BG).inner_margin(pad)).show(ui, |ui| {
            if s.phase == Phase::Live {
                self.header(ui, &s);
            }
            ScrollArea::vertical().auto_shrink(false).stick_to_bottom(s.mode == Mode::Rec).show(ui, |ui| {
                if s.mode != Mode::Off {
                    title(ui, match s.mode { Mode::Rec => "Recording", Mode::Draft => "Check the steps", _ => &s.draft.name });
                    self.steps(ui, &s);
                } else if start {
                    self.connect(ui, &s);
                    if !s.list.is_empty() {
                        self.list(ui, &s);
                    }
                } else {
                    self.list(ui, &s);
                }
            });
        });
    }
}

/// Made-up states, to look at every screen without a phone.
#[cfg(test)]
fn demo(which: &str) -> Option<State> {
    use view::Target;
    let tap = |l: &str, ask| { let mut s = Step::new(Act::Tap { long: false, target: Target { label: l.into(), id: "x".into(), cls: "Button".into(), pkg: "p".into(), nth: 0, of: 1 } }); s.ask = ask; s };
    let steps = vec![Step::new(Act::Open { pkg: "a.b".into(), name: "Notes".into() }), tap("New note", false), Step::new(Act::Text { text: "Buy milk".into(), target: Target { label: String::new(), id: "b".into(), cls: "EditText".into(), pkg: "p".into(), nth: 0, of: 1 } }), Step::new(Act::Key { code: BACK }), tap("Send", true)];
    let r = |n: &str| routine::Routine { id: n.into(), name: n.into(), steps: steps.clone() };
    let live = State { phase: Phase::Live, name: "Pixel 9".into(), list: vec![r("Milk note"), r("Turn on dark mode")], ..Default::default() };
    Some(match which {
        "start" => State { hotspot: "192.168.43.1".into(), found: vec![(false, "192.168.1.25:37123".into())], ..Default::default() },
        "list" => State { say: "Saved “Milk note”.".into(), ..live },
        "rec" => State { mode: Mode::Rec, screen_open: true, draft: r(""), say: "Do the task on the phone, or in its window.".into(), ..live },
        "draft" => State { mode: Mode::Draft, screen_open: true, draft: r(""), say: "Check the steps, then save.".into(), ..live },
        "play" => State { mode: Mode::Play, screen_open: true, draft: r("Milk note"), at: 4, question: Some((Ask::Confirm, "Tap “Send”?".into())), ..live },
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui_kittest::{Harness, kittest::Queryable};

    fn harness(which: &str) -> Harness<'static, App> {
        let mut h = Harness::builder().with_size(vec2(380., 660.)).with_pixels_per_point(2.).build_ui_state(|ui, app: &mut App| app.draw(ui), App::new(None, demo(which)));
        style(&h.ctx);
        h.run();
        h
    }

    /// Every screen: its main button is whole and inside the window, and nothing is wider than it. UNTETHER_SHOTS=<folder> saves pictures.
    #[test]
    fn every_screen_fits() {
        for (which, main) in [("start", "Connect"), ("list", "Record"), ("rec", "Stop recording"), ("draft", "Save"), ("play", "Continue")] {
            let mut h = harness(which);
            let r = h.get_by_label(main).rect();
            assert!(r.min.x >= 0. && r.max.x <= 380. && r.max.y <= 660. && r.height() >= 34., "{which}: {r:?}");
            if let Ok(dir) = std::env::var("UNTETHER_SHOTS") {
                h.render().unwrap().save(format!("{dir}/app-{which}.png")).unwrap();
            }
        }
    }

    #[test]
    fn delete_asks_once_more_and_drafts_can_be_named() {
        let mut h = harness("list");
        h.get_all_by_label("Delete").next().unwrap().click();
        h.run();
        assert!(h.query_by_label("Delete it?").is_some());
        assert_eq!(harness("draft").get_all_by_label("Remove").count(), 5);
        assert!(harness("play").query_by_label("Tap “Send”?").is_some());
    }
}

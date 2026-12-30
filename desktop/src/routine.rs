//! A routine: its steps in plain words, its file, and the guide with pictures made from it.
use crate::view::Target;
use anyhow::{Context, Result};
use base64::Engine;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "do", rename_all = "lowercase")]
pub enum Act {
    Open { pkg: String, name: String },
    Tap { target: Target, long: bool },
    /// Text for the field it was typed in.
    Text { target: Target, text: String },
    Secret,
    Key { code: u32 },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Step {
    #[serde(flatten)]
    pub act: Act,
    /// Tap and key: ask before doing it. Text: ask what to type.
    #[serde(default)]
    pub ask: bool,
    /// Where it was on the picture, as shares of its width and height.
    #[serde(default)]
    pub spot: Option<[f32; 4]>,
    /// The picture's file name.
    #[serde(default)]
    pub shot: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Routine {
    pub id: String,
    pub name: String,
    pub steps: Vec<Step>,
}

pub const BACK: u32 = 4;
pub const HOME: u32 = 3;
pub const ENTER: u32 = 66;

impl Step {
    pub fn new(act: Act) -> Step {
        Step { act, ask: false, spot: None, shot: None }
    }
    pub fn say(&self) -> String {
        match &self.act {
            Act::Open { name, .. } => format!("Open {name}"),
            Act::Tap { target: t, long } => {
                let what = if !t.label.is_empty() { format!("“{}”", t.label) } else if t.cls == "EditText" { "the text field".into() } else { format!("the {} button", t.id.rsplit('/').next().unwrap_or("").replace('_', " ")) };
                format!("{} {what}", if *long { "Press and hold" } else { "Tap" })
            }
            Act::Text { .. } if self.ask => "Type something (asks each time)".into(),
            Act::Text { text, .. } => format!("Type “{text}”"),
            Act::Secret => "Type the password yourself".into(),
            Act::Key { code: BACK } => "Press Back".into(),
            Act::Key { code: ENTER } => "Press Enter".into(),
            Act::Key { .. } => "Press Home".into(),
        }
    }
}

/// ~/Untether, or $UNTETHER_HOME.
pub fn home() -> PathBuf {
    std::env::var_os("UNTETHER_HOME").map(PathBuf::from).unwrap_or_else(|| PathBuf::from(std::env::var_os("HOME").or(std::env::var_os("USERPROFILE")).unwrap_or_default()).join("Untether"))
}

/// Each routine is a folder: steps.json and its pictures. Only this user can read it (Mac and Linux).
pub struct Shelf(pub PathBuf);

impl Shelf {
    fn dir(&self, id: &str) -> PathBuf {
        self.0.join("routines").join(id)
    }
    pub fn all(&self) -> Vec<Routine> {
        let mut list: Vec<Routine> = fs::read_dir(self.0.join("routines")).into_iter().flatten().flatten().filter_map(|d| {
            let mut r: Routine = serde_json::from_slice(&fs::read(d.path().join("steps.json")).ok()?).ok()?;
            r.id = d.file_name().into_string().ok()?; // the folder is the name that counts
            Some(r)
        }).collect();
        list.sort_by_key(|r| r.name.to_lowercase());
        list
    }
    pub fn save(&self, r: &Routine, shots: &[(String, Vec<u8>)]) -> Result<()> {
        let dir = self.dir(&r.id);
        fs::create_dir_all(&dir)?;
        #[cfg(unix)]
        fs::set_permissions(&self.0, std::os::unix::fs::PermissionsExt::from_mode(0o700))?;
        for (name, jpg) in shots {
            fs::write(dir.join(name), jpg)?;
        }
        // pictures of steps that were removed go too
        for f in fs::read_dir(&dir)?.flatten() {
            let n = f.file_name().to_string_lossy().into_owned();
            if n.ends_with(".jpg") && !r.steps.iter().any(|s| s.shot.as_deref() == Some(&n)) {
                fs::remove_file(f.path())?;
            }
        }
        fs::write(dir.join("steps.new"), serde_json::to_vec_pretty(r)?)?;
        fs::rename(dir.join("steps.new"), dir.join("steps.json")).context("could not save")
    }
    pub fn forget(&self, id: &str) -> Result<()> {
        Ok(fs::remove_dir_all(self.dir(id))?)
    }

    /// One web page with everything in it: numbered steps, each with its picture and a ring round the button.
    pub fn guide(&self, r: &Routine) -> Result<PathBuf> {
        let esc = |s: &str| s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;");
        let mut b = format!("<!doctype html><html lang=\"en\"><meta charset=\"utf-8\"><meta name=\"viewport\" content=\"width=device-width\"><title>{0}</title><style>{GUIDE_CSS}</style><main><h1>{0}</h1><ol>", esc(&r.name));
        for s in &r.steps {
            // typed words may be private: a guide says what to do, not what was typed
            let say = if matches!(s.act, Act::Text { .. }) { "Type your text".into() } else { s.say() };
            b += &format!("<li><p>{}</p>", esc(&say));
            if let Some(jpg) = s.shot.as_ref().and_then(|n| fs::read(self.dir(&r.id).join(Path::new(n).file_name()?)).ok()) {
                b += &format!("<div class=\"shot\"><img alt=\"\" src=\"data:image/jpeg;base64,{}\">", base64::engine::general_purpose::STANDARD.encode(jpg));
                if let Some([x, y, w, h]) = s.spot {
                    b += &format!("<i style=\"left:{:.2}%;top:{:.2}%;width:{:.2}%;height:{:.2}%\"></i>", x * 100., y * 100., w * 100., h * 100.);
                }
                b += "</div>";
            }
            b += "</li>";
        }
        b += "</ol></main></html>";
        let dir = self.0.join("guides");
        fs::create_dir_all(&dir)?;
        let safe: String = r.name.chars().map(|c| if c.is_alphanumeric() || c == ' ' || c == '-' { c } else { '_' }).collect();
        let path = dir.join(format!("{}.html", safe.trim()));
        fs::write(&path, b)?;
        Ok(path)
    }
}

const GUIDE_CSS: &str = "body{margin:0;background:#fff;color:#1b1d1f;font:17px/1.5 system-ui,sans-serif}main{max-width:920px;margin:0 auto;padding:48px 24px}h1{font-size:32px;line-height:1.2;margin:0 0 28px}ol{list-style:none;counter-reset:s;margin:0;padding:0;display:grid;grid-template-columns:repeat(auto-fill,minmax(230px,1fr));gap:36px 28px}li{counter-increment:s;break-inside:avoid}p{margin:0 0 10px;font-weight:600}p:before{content:counter(s) \". \"}.shot{position:relative;border:1px solid #cfd4d8;border-radius:12px;overflow:hidden}img{display:block;width:100%}i{position:absolute;box-sizing:border-box;border:3px solid #d9480f;border-radius:8px}";

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn saves_reads_and_makes_a_guide() {
        let shelf = Shelf(std::env::temp_dir().join(format!("untether-test-{}", std::process::id())));
        let t = Target { label: "A <b>".into(), id: "x".into(), cls: "Button".into(), pkg: "p".into(), nth: 0, of: 1 };
        let mut tap = Step::new(Act::Tap { target: t.clone(), long: false });
        (tap.shot, tap.spot) = (Some("1.jpg".into()), Some([0.1, 0.2, 0.3, 0.1]));
        let mut r = Routine { id: "one".into(), name: "My/routine".into(), steps: vec![tap, Step::new(Act::Text { target: t, text: "private words".into() })] };
        shelf.save(&r, &[("1.jpg".into(), vec![1, 2, 3])]).unwrap();
        assert_eq!(shelf.all()[0].steps, r.steps);
        let page = fs::read_to_string(shelf.guide(&r).unwrap()).unwrap();
        assert!(page.contains("A &lt;b&gt;") && page.contains("AQID") && !page.contains("private words"));
        r.steps.remove(0);
        shelf.save(&r, &[]).unwrap();
        assert!(!shelf.0.join("routines/one/1.jpg").exists());
        shelf.forget("one").unwrap();
        assert!(shelf.all().is_empty());
        fs::remove_dir_all(&shelf.0).unwrap();
    }
}

//! The phone's screen as a list of named things. A routine remembers WHICH button was pressed (its name, id and kind), not where it was.
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Default)]
pub struct Node {
    pub text: String,
    pub id: String,
    pub cls: String,
    pub pkg: String,
    pub press: bool,
    pub enabled: bool,
    pub focused: bool,
    pub password: bool,
    pub scroll: bool,
    pub at: [i32; 4],
    pub kids: Vec<usize>,
}

#[derive(Debug, Clone, Default)]
pub struct View {
    pub nodes: Vec<Node>,
    pub front: String,
    pub keyboard: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Target {
    pub label: String,
    pub id: String,
    pub cls: String,
    pub pkg: String,
    /// Which one, when several look the same (0 is the first), and how many there were.
    pub nth: usize,
    pub of: usize,
}

#[derive(Debug, PartialEq)]
pub enum Miss {
    Missing,
    Several,
}

fn unescape(s: &str) -> String {
    s.replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").replace("&amp;", "&")
}

fn attr<'a>(tag: &'a str, name: &str) -> &'a str {
    let key = format!(" {name}=\"");
    tag.find(&key).map(|i| &tag[i + key.len()..]).and_then(|r| r.find('"').map(|e| &r[..e])).unwrap_or("")
}

impl Node {
    fn area(&self) -> i64 {
        i64::from(self.at[2] - self.at[0]) * i64::from(self.at[3] - self.at[1])
    }
    pub fn middle(&self) -> (i32, i32) {
        ((self.at[0] + self.at[2]) / 2, (self.at[1] + self.at[3]) / 2)
    }
}

impl View {
    /// Reads one line from the phone. None when it holds no screen.
    pub fn parse(line: &str) -> Option<View> {
        let mut v = View::default();
        let mut open: Vec<usize> = vec![];
        let mut rest = line;
        while let Some(i) = rest.find('<') {
            rest = &rest[i..];
            let end = rest.find('>')?;
            let tag = &rest[..end];
            rest = &rest[end + 1..];
            if tag.starts_with("</") {
                open.pop();
                continue;
            }
            let name = |k| unescape(attr(tag, k)).split_whitespace().collect::<Vec<_>>().join(" ");
            let mut text = name("text");
            if text.is_empty() {
                text = name("content-desc");
            }
            let nums: Vec<i32> = attr(tag, "bounds").split(|c: char| !(c.is_ascii_digit() || c == '-')).filter_map(|n| n.parse().ok()).collect();
            let yes = |k| attr(tag, k) == "true";
            let n = Node {
                text: text.chars().take(80).collect(),
                id: attr(tag, "resource-id").into(),
                cls: attr(tag, "class").rsplit('.').next().unwrap_or("").into(),
                pkg: attr(tag, "package").into(),
                press: yes("clickable") || yes("long-clickable") || yes("checkable"),
                enabled: attr(tag, "enabled") != "false",
                focused: yes("focused"),
                password: yes("password"),
                scroll: yes("scrollable"),
                at: nums.try_into().unwrap_or([0; 4]),
                kids: vec![],
            };
            let me = v.nodes.len();
            if let Some(&p) = open.last() {
                v.nodes[p].kids.push(me);
            }
            v.nodes.push(n);
            open.push(me);
        }
        if v.nodes.is_empty() {
            return None;
        }
        v.keyboard = rest.contains("mInputShown=true");
        v.front = rest.split("mCurrentFocus= ").nth(1).and_then(|r| r.split('/').next()).unwrap_or(&v.nodes[0].pkg).into();
        Some(v)
    }

    /// A row often has no name itself: the name is on the text inside it. What is typed in a field is never its name.
    pub fn label(&self, i: usize) -> String {
        let n = &self.nodes[i];
        if n.password {
            return "password".into();
        }
        if n.cls == "EditText" {
            return String::new();
        }
        if !n.text.is_empty() {
            return n.text.clone();
        }
        n.kids.iter().filter(|&&k| !self.nodes[k].press).map(|&k| self.label(k)).find(|l| !l.is_empty()).unwrap_or_default()
    }

    fn same(&self, i: usize, t: &Target, id: bool) -> bool {
        let n = &self.nodes[i];
        n.enabled && n.area() > 0 && n.pkg == t.pkg && n.cls == t.cls && (!id || n.id == t.id) && self.label(i) == t.label
    }

    fn all(&self, t: &Target, id: bool) -> Vec<usize> {
        (0..self.nodes.len()).filter(|&i| self.same(i, t, id)).collect()
    }

    /// Describes the pressed thing (`pressed` is the piece of screen the phone sent with the press), looking at the screen before the press.
    pub fn describe(&self, pressed: &View) -> Option<(Target, [i32; 4])> {
        let p = &pressed.nodes[0];
        let mut t = Target { label: pressed.label(0), id: p.id.clone(), cls: p.cls.clone(), pkg: p.pkg.clone(), nth: 0, of: 1 };
        let all = self.all(&t, true);
        let hit = all.iter().position(|&i| self.nodes[i].at == p.at).or(if all.len() == 1 { Some(0) } else { None });
        if t.label.is_empty() && t.id.is_empty() && hit.is_none() {
            return None;
        }
        if let Some(k) = hit {
            (t.nth, t.of) = (k, all.len());
            return Some((t, self.nodes[all[k]].at));
        }
        Some((t, p.at))
    }

    /// Finds it again. It never picks something merely similar.
    pub fn find(&self, t: &Target) -> Result<&Node, Miss> {
        let all = self.all(t, true);
        match all.len() {
            1 => return Ok(&self.nodes[all[0]]),
            0 => {}
            n if n == t.of && t.nth < n => return Ok(&self.nodes[all[t.nth]]),
            _ => return Err(Miss::Several),
        }
        // an app update often renames ids: the same name on the same kind of thing will do, if there is exactly one
        if t.label.is_empty() {
            return Err(Miss::Missing);
        }
        let named = self.all(t, false);
        match named.len() {
            0 => Err(Miss::Missing),
            1 => Ok(&self.nodes[named[0]]),
            _ => Err(Miss::Several),
        }
    }

    /// The biggest list on the screen, to scroll on when a button is not in view.
    pub fn list(&self) -> Option<&Node> {
        self.nodes.iter().filter(|n| n.scroll && n.area() > 0).max_by_key(|n| n.area())
    }

    pub fn size(&self) -> (i32, i32) {
        (self.nodes[0].at[2].max(1), self.nodes[0].at[3].max(1))
    }
}

/// Names that may do something that cannot be taken back (English names only).
pub fn risky(label: &str) -> bool {
    const WORDS: &[&str] = &["send", "pay", "buy", "purchase", "order", "checkout", "delete", "remove", "erase", "uninstall", "reset", "transfer", "post", "publish", "share", "submit", "confirm", "subscribe", "call", "donate", "withdraw", "logout", "allow", "accept", "agree"];
    let l = label.to_lowercase();
    l.contains("sign out") || l.contains("log out") || l.split(|c: char| !c.is_alphanumeric()).any(|w| WORDS.contains(&w))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn n(a: &str, b: [i32; 4], kids: &str) -> String {
        format!(r#"<node {a} package="p" enabled="true" bounds="[{},{}][{},{}]">{kids}</node>"#, b[0], b[1], b[2], b[3]).replace("<node ", "<node  ")
    }
    fn row(y: i32, name: &str) -> String {
        n(r#"text="" class="a.LinearLayout" clickable="true" resource-id="row""#, [0, y, 100, y + 50], &n(&format!(r#"text="{name}" class="a.TextView""#), [5, y + 5, 60, y + 40], ""))
    }
    fn page(kids: &str) -> View {
        View::parse(&(n(r#"text="" class="a.FrameLayout""#, [0, 0, 100, 1000], kids) + " mInputShown=true keyboardTop=5 mCurrentFocus= com.x/")).unwrap()
    }
    #[test]
    fn reads_names_inside_rows() {
        let v = page(&(row(0, "A &amp; B") + &row(50, "C")));
        assert_eq!((v.label(1).as_str(), v.front.as_str(), v.keyboard, v.nodes.len()), ("A & B", "com.x", true, 5));
        assert!(View::parse("nothing").is_none());
    }
    #[test]
    fn finds_a_moved_button_and_never_guesses() {
        let before = page(&(row(0, "New note") + &row(50, "Sign in")));
        let (t, _) = before.describe(&View::parse(&row(0, "New note")).unwrap()).unwrap();
        assert_eq!(page(&(row(0, "Sign in") + &row(700, "New note"))).find(&t).unwrap().at[1], 700);
        assert_eq!(page(&row(0, "Sign in")).find(&t).unwrap_err(), Miss::Missing);
        assert_eq!(page(&(row(0, "New note") + &row(50, "New note"))).find(&t).unwrap_err(), Miss::Several);
        let twins = page(&(row(0, "Edit") + &row(50, "Edit")));
        let (t, _) = twins.describe(&View::parse(&row(50, "Edit")).unwrap()).unwrap();
        assert_eq!((t.nth, twins.find(&t).unwrap().at[1]), (1, 50));
    }
    #[test]
    fn typed_words_are_never_a_name() {
        let f = n(r#"text="my secret" class="a.EditText" clickable="true" resource-id="body""#, [0, 0, 100, 50], "");
        let (t, _) = page(&f).describe(&View::parse(&f).unwrap()).unwrap();
        assert_eq!((t.label.as_str(), t.id.as_str()), ("", "body"));
    }
    #[test]
    fn asks_before_risky_names() {
        assert!(["Send", "Pay ₹500", "Delete chat", "LOG OUT"].iter().all(|w| risky(w)));
        assert!(["Display", "Senders", "Reorder list"].iter().all(|w| !risky(w)));
    }
}

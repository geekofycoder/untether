//! Runs Google's `adb` (it comes with scrcpy) on a port of its own, so another adb on this computer is never touched.
use anyhow::{Result, bail};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

pub struct Tools {
    pub adb: PathBuf,
    pub scrcpy: PathBuf,
    pub port: String,
}

fn exe(name: &str) -> String {
    format!("{name}{}", std::env::consts::EXE_SUFFIX)
}

/// No black console window flashes up on Windows.
pub fn quiet(c: &mut Command) -> &mut Command {
    #[cfg(windows)]
    std::os::windows::process::CommandExt::creation_flags(c, 0x0800_0000);
    c
}

impl Tools {
    /// The folder `scrcpy` next to the app (or in the Mac app's Resources), else $UNTETHER_TOOLS.
    pub fn find() -> Option<Tools> {
        let mut places: Vec<PathBuf> = std::env::var_os("UNTETHER_TOOLS").into_iter().map(PathBuf::from).collect();
        if let Ok(me) = std::env::current_exe().and_then(|p| p.canonicalize()) {
            let dir = me.parent().unwrap_or(Path::new(".")).to_path_buf();
            places.extend([dir.join("scrcpy"), dir.join("../Resources/scrcpy"), dir.join("../../tools/scrcpy")]);
        }
        let dir = places.into_iter().find(|d| d.join(exe("adb")).is_file() && d.join(exe("scrcpy")).is_file())?;
        let port = std::env::var("UNTETHER_ADB_PORT").unwrap_or("5057".into());
        Some(Tools { adb: dir.join(exe("adb")), scrcpy: dir.join(exe("scrcpy")), port })
    }

    pub fn command(&self, args: &[&str]) -> Command {
        let mut c = Command::new(&self.adb);
        // after pairing, adb would otherwise open links by itself
        c.arg("-P").arg(&self.port).args(args).env("ADB_MDNS_AUTO_CONNECT", "0");
        quiet(&mut c);
        c
    }

    /// Runs one command to its end and gives back what it said. Too long is an error.
    pub fn run(&self, args: &[&str], limit: Duration) -> Result<String> {
        use std::io::Read;
        let mut child = self.command(args).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn()?;
        let read = |s: Option<Box<dyn Read + Send>>| std::thread::spawn(move || { let mut b = vec![]; if let Some(mut s) = s { let _ = s.read_to_end(&mut b); } String::from_utf8_lossy(&b).into_owned() });
        let out = read(child.stdout.take().map(|s| Box::new(s) as _));
        let err = read(child.stderr.take().map(|s| Box::new(s) as _));
        let end = Instant::now() + limit;
        while child.try_wait()?.is_none() {
            if Instant::now() > end {
                let _ = child.kill();
                let _ = child.wait();
                bail!("no answer");
            }
            std::thread::sleep(Duration::from_millis(15));
        }
        Ok((out.join().unwrap_or_default() + &err.join().unwrap_or_default()).trim().to_string())
    }

    pub fn show(&self, serial: &str, title: &str, sound: bool) -> Result<Child> {
        let mut c = Command::new(&self.scrcpy);
        c.args(["-s", serial, "--window-title", title, "--max-size", "1280", "--max-fps", "60", "--video-bit-rate", "4M"]);
        if !sound {
            c.arg("--no-audio");
        }
        c.env("ADB", &self.adb).env("ANDROID_ADB_SERVER_PORT", &self.port);
        Ok(quiet(&mut c).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn()?)
    }
}

/// A phone on the local network, as "a.b.c.d:port". Addresses on the internet are refused on purpose.
pub fn local(text: &str) -> Option<String> {
    let a: std::net::SocketAddrV4 = text.trim().parse().ok()?;
    ((a.ip().is_private() || a.ip().is_link_local()) && a.port() > 0).then(|| a.to_string())
}

/// `adb mdns services`: (is it a pairing screen, address) of phones on this network with wireless debugging on.
pub fn services(text: &str) -> Vec<(bool, String)> {
    text.lines()
        .filter_map(|l| {
            let mut p = l.split_whitespace().skip(1);
            let kind = p.next()?;
            let pair = kind.starts_with("_adb-tls-pairing");
            (pair || kind.starts_with("_adb-tls-connect")).then_some((pair, local(p.next()?)?))
        })
        .collect()
}

/// The address of whatever gives this computer its network. On a phone's hotspot that is the phone. Only reads this computer's settings.
pub fn gateway() -> String {
    let (cmd, args): (_, &[&str]) = if cfg!(target_os = "macos") { ("/sbin/route", &["-n", "get", "default"]) } else if cfg!(windows) { ("route", &["print", "-4", "0.0.0.0"]) } else { ("ip", &["route", "show", "default"]) };
    let out = quiet(Command::new(cmd).args(args)).output().map(|o| String::from_utf8_lossy(&o.stdout).into_owned()).unwrap_or_default();
    parse_gateway(&out)
}

fn parse_gateway(out: &str) -> String {
    let ip = out.lines().find_map(|l| {
        let w: Vec<&str> = l.split_whitespace().collect();
        match w[..] {
            ["gateway:", ip, ..] | ["default", "via", ip, ..] | ["0.0.0.0", "0.0.0.0", ip, ..] => Some(ip),
            _ => None,
        }
    });
    ip.filter(|ip| local(&format!("{ip}:1")).is_some()).unwrap_or("").into()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_local_addresses() {
        assert!(["192.168.1.25:37123", " 10.0.0.4:5555 ", "172.16.3.9:1"].iter().all(|a| local(a).is_some()));
        assert!(["8.8.8.8:5555", "172.32.0.1:5", "phone:5", "192.168.1.2", "192.168.1.2:70000", "-s 192.168.1.2:5", "127.0.0.1:5"].iter().all(|a| local(a).is_none()));
    }
    #[test]
    fn reads_the_network() {
        assert_eq!(parse_gateway("   gateway: 192.168.43.7\n"), "192.168.43.7");
        assert_eq!(parse_gateway("default via 192.168.43.1 dev wlan0"), "192.168.43.1");
        assert_eq!(parse_gateway("  0.0.0.0   0.0.0.0   192.168.43.1   192.168.43.20  55"), "192.168.43.1");
        assert_eq!(parse_gateway("gateway: 8.8.8.8"), "");
        let s = services("List of discovered mdns services\nadb-A\t_adb-tls-connect._tcp\t192.168.1.5:1\nx\t_adb-tls-pairing._tcp.\t192.168.1.5:2\ny\t_adb._tcp\t192.168.1.5:3");
        assert_eq!(s, vec![(false, "192.168.1.5:1".to_string()), (true, "192.168.1.5:2".to_string())]);
    }
}

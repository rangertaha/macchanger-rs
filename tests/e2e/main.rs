//! End to end tests that run the built binary. Nothing here changes an interface:
//! changes use --dry-run, and the one real change attempt only runs unprivileged.

mod change;
mod compat;
mod list;
mod output;
mod privileges;
mod show;

use std::path::PathBuf;
use std::process::Command;

pub struct Out {
    pub code: i32,
    pub stdout: String,
    pub stderr: String,
}

impl Out {
    pub fn lines(&self) -> Vec<&str> {
        self.stdout.lines().collect()
    }

    pub fn ok(&self) -> &Self {
        assert_eq!(self.code, 0, "stderr: {}", self.stderr);
        self
    }
}

pub fn run(args: &[&str]) -> Out {
    let home = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("e2e-empty-home");
    let o = Command::new(env!("CARGO_BIN_EXE_macchanger-rs"))
        .args(args)
        .env_remove("MACCHANGER_OUI_FILE")
        .env("XDG_DATA_HOME", &home)
        .env("HOME", &home)
        .output()
        .expect("run macchanger-rs");
    Out {
        code: o.status.code().unwrap_or(-1),
        stdout: String::from_utf8_lossy(&o.stdout).into_owned(),
        stderr: String::from_utf8_lossy(&o.stderr).into_owned(),
    }
}

pub fn fixture(name: &str) -> String {
    format!("{}/tests/e2e/fixtures/{name}", env!("CARGO_MANIFEST_DIR"))
}

pub fn is_mac(s: &str) -> bool {
    let parts: Vec<&str> = s.split(':').collect();
    parts.len() == 6
        && parts
            .iter()
            .all(|p| p.len() == 2 && p.chars().all(|c| matches!(c, '0'..='9' | 'a'..='f')))
}

pub fn octet0(mac: &str) -> u8 {
    u8::from_str_radix(&mac[..2], 16).unwrap()
}

/// Splits "Label:   aa:bb:cc:dd:ee:ff (note) rest" into (mac, note, rest).
/// The label column is 15 characters wide.
pub fn addr_line<'a>(line: &'a str, label: &str) -> (&'a str, &'a str, &'a str) {
    let head = format!("{label:<15}");
    let rest = line
        .strip_prefix(&head)
        .unwrap_or_else(|| panic!("expected '{head}' at start of {line:?}"));
    if rest == "none" {
        return ("none", "", "");
    }
    let (mac, rest) = rest
        .split_once(" (")
        .unwrap_or_else(|| panic!("no note in {line:?}"));
    assert!(is_mac(mac), "bad MAC in {line:?}");
    // Vendor names can contain parentheses, so the note ends at the last one.
    let end = rest
        .rfind(')')
        .unwrap_or_else(|| panic!("unclosed note in {line:?}"));
    (mac, &rest[..end], &rest[end + 1..])
}

pub fn privileged() -> bool {
    std::fs::read_to_string("/proc/self/status")
        .ok()
        .and_then(|s| {
            let line = s.lines().find(|l| l.starts_with("CapEff:"))?.to_string();
            u64::from_str_radix(line["CapEff:".len()..].trim(), 16).ok()
        })
        .is_some_and(|caps| caps & (1 << 12) != 0)
}

//! Opt-in comparison with the original macchanger: `cargo test --test compare -- --ignored`.
//! Skipped when macchanger isn't installed. macchanger is only run with -s and --list,
//! which don't change anything.

use std::process::Command;

fn macchanger(args: &[&str]) -> Option<String> {
    let o = Command::new("macchanger").args(args).output().ok()?;
    o.status
        .success()
        .then(|| String::from_utf8_lossy(&o.stdout).into_owned())
}

fn ours(args: &[&str]) -> String {
    let o = Command::new(env!("CARGO_BIN_EXE_macchanger-rs"))
        .args(args)
        .env_remove("MACCHANGER_OUI_FILE")
        .env("XDG_DATA_HOME", env!("CARGO_TARGET_TMPDIR"))
        .output()
        .unwrap();
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    String::from_utf8_lossy(&o.stdout).into_owned()
}

/// Address after "Label:", with "none" read as all zeros.
fn address(out: &str, label: &str) -> String {
    let line = out.lines().find(|l| l.starts_with(label)).unwrap();
    let addr = line[label.len()..].split_whitespace().next().unwrap();
    if addr == "none" {
        "00:00:00:00:00:00".into()
    } else {
        addr.into()
    }
}

fn installed() -> bool {
    let ok = macchanger(&["--version"]).is_some();
    if !ok {
        eprintln!("skipped: macchanger is not installed");
    }
    ok
}

#[test]
#[ignore = "needs macchanger installed"]
fn show_matches_on_every_interface() {
    if !installed() {
        return;
    }
    let mut checked = 0;
    for entry in std::fs::read_dir("/sys/class/net").unwrap().flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        // Tunnels like tunl0 and gre0 have 4 byte addresses. macchanger reads 6 bytes
        // there and prints whatever follows, macchanger-rs prints none.
        let addr_len = std::fs::read_to_string(entry.path().join("addr_len")).unwrap_or_default();
        if addr_len.trim() != "6" {
            continue;
        }
        let Some(theirs) = macchanger(&["-s", &name]) else {
            continue;
        };
        let mine = ours(&[&name]);
        for label in ["Current MAC:", "Permanent MAC:"] {
            assert_eq!(
                address(&theirs, label),
                address(&mine, label),
                "{name} {label}"
            );
        }
        checked += 1;
    }
    assert!(checked > 0);
}

#[test]
#[ignore = "needs macchanger installed"]
fn vmware_search_matches() {
    if !installed() {
        return;
    }
    let theirs: Vec<String> = macchanger(&["--list=VMware"])
        .unwrap()
        .lines()
        .filter_map(|l| l.split(" - ").nth(1).map(str::to_string))
        .collect();
    let mine: Vec<String> = ours(&["-l", "VMware"])
        .lines()
        .map(|l| l[..8].to_string())
        .collect();
    assert!(!theirs.is_empty());
    assert_eq!(theirs, mine);
}

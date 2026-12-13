//! Opt-in comparison with the original macchanger: `cargo test --test compare -- --ignored`.
//! Skipped when macchanger isn't installed. On the host macchanger is only run with -s
//! and --list, which don't change anything. Changes are only compared on a dummy
//! interface inside a new user and network namespace (`unshare -rn`).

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

/// Runs each invocation with macchanger and with macchanger-rs on a dummy d0 in a new
/// user and network namespace, d0 reset to 00:50:56:01:02:03 before every run.
/// Returns (macchanger, macchanger-rs) as (exit status, stdout lines) per invocation.
#[allow(clippy::type_complexity)]
fn in_namespace(cases: &[&str]) -> Option<Vec<((i32, Vec<String>), (i32, Vec<String>))>> {
    let probe = Command::new("unshare")
        .args(["-rn", "ip", "link", "show", "lo"])
        .output();
    if !probe.is_ok_and(|o| o.status.success()) {
        eprintln!("skipped: can't create a user and network namespace with unshare and ip");
        return None;
    }
    let mut script = String::from("ip link add d0 type dummy\n");
    for (i, args) in cases.iter().enumerate() {
        for tool in ["macchanger", "\"$BIN\""] {
            script.push_str(&format!(
                "ip link set d0 down; ip link set d0 address 00:50:56:01:02:03 up
                 echo '@@ {i}'; {tool} {args} 2>/dev/null; echo \"@@ rc=$?\"\n"
            ));
        }
    }
    let o = Command::new("unshare")
        .args(["-rn", "sh", "-c", &script])
        .env("BIN", env!("CARGO_BIN_EXE_macchanger-rs"))
        .env_remove("MACCHANGER_OUI_FILE")
        .env("XDG_DATA_HOME", env!("CARGO_TARGET_TMPDIR"))
        .output()
        .unwrap();
    let stdout = String::from_utf8_lossy(&o.stdout);
    let mut runs = Vec::new();
    let mut lines = Vec::new();
    for line in stdout.lines() {
        if let Some(rc) = line.strip_prefix("@@ rc=") {
            runs.push((rc.parse().unwrap(), std::mem::take(&mut lines)));
        } else if !line.starts_with("@@ ") && !line.is_empty() {
            lines.push(line.to_string());
        }
    }
    assert_eq!(runs.len(), cases.len() * 2, "{stdout}");
    let mut it = runs.into_iter();
    Some(std::iter::from_fn(|| Some((it.next()?, it.next()?))).collect())
}

/// "Label:   aa:bb:cc:dd:ee:ff (note)" split into label column, address and note.
fn split(line: &str) -> (&str, &str, &str) {
    let (label, rest) = line.split_at(15);
    let (mac, note) = rest.split_once(' ').unwrap_or((rest, ""));
    (label, mac, note)
}

#[test]
#[ignore = "needs macchanger, unshare and ip"]
fn change_output_matches_in_a_namespace() {
    if !installed() {
        return;
    }
    let cases = [
        "-s d0",
        "d0",
        "-m 00:50:56:aa:bb:cc d0",
        "--mac=00:50:56:aa:bb:cc d0",
        "-e d0",
        "--endding d0",
        "-r d0",
        "-r -b d0",
        "-a d0",
        "-A d0",
        "--another_any d0",
        "-s nosuch0",
        "-r nosuch0",
    ];
    let Some(results) = in_namespace(&cases) else {
        return;
    };
    for (args, ((their_rc, theirs), (our_rc, ours))) in cases.iter().zip(results) {
        assert_eq!(their_rc, our_rc, "{args}: exit status");
        // macchanger-rs adds an Interface line after the two address lines of show.
        let ours: Vec<&String> = ours
            .iter()
            .filter(|l| !l.starts_with("Interface:"))
            .collect();
        assert_eq!(theirs.len(), ours.len(), "{args}:\n{theirs:?}\n{ours:?}");
        for (t, o) in theirs.iter().zip(ours) {
            let (tl, tm, tn) = split(t);
            let (ol, om, on) = split(o);
            assert_eq!(tl, ol, "{args}: label");
            match tl.trim_end() {
                "Current MAC:" => assert_eq!(t, o, "{args}"),
                // No permanent address: macchanger prints all zeros, we print none.
                "Permanent MAC:" => assert_eq!((tm, om), ("00:00:00:00:00:00", "none")),
                "New MAC:" => {
                    assert_eq!(tm.len(), om.len(), "{args}");
                    if args.contains("-m") || args.contains("--mac") {
                        assert_eq!(t, o, "{args}");
                    } else if args.contains("-e") || args.contains("--endd") {
                        assert_eq!((&tm[..9], tn), (&om[..9], on), "{args}");
                    }
                    // -r: macchanger looks the random OUI up, we say locally administered.
                }
                other => panic!("{args}: unexpected line {other:?}"),
            }
        }
    }
}

use crate::{Out, addr_line, octet0, privileged, run};

/// Checks the dry run layout and returns (new MAC, note).
fn dry_run(o: &Out, iface: &str) -> (String, String) {
    o.ok();
    let lines = o.lines();
    addr_line(lines[0], "Current MAC:");
    addr_line(lines[1], "Permanent MAC:");
    let (mac, note, rest) = addr_line(lines[2], "New MAC:");
    assert_eq!(rest, " [dry run, not applied]");
    let mut extra = lines[3..].to_vec();
    if extra.first().is_some_and(|l| l.starts_with(iface)) {
        assert_eq!(
            extra.remove(0),
            format!(
                "{iface} is up. If the driver refuses a live change it would be brought down and back up."
            )
        );
    }
    if privileged() {
        assert!(extra.is_empty(), "{extra:?}");
    } else {
        assert_eq!(extra, ["Note: applying this needs root or CAP_NET_ADMIN."]);
    }
    assert!(o.stderr.is_empty(), "{}", o.stderr);
    (mac.to_string(), note.to_string())
}

#[test]
fn random() {
    let mut seen = std::collections::HashSet::new();
    for _ in 0..5 {
        let (mac, note) = dry_run(&run(&["-r", "--dry-run", "lo"]), "lo");
        assert_eq!(octet0(&mac) & 0b11, 0b10, "{mac}");
        assert_eq!(note, "locally administered");
        seen.insert(mac);
    }
    assert!(seen.len() > 1);
}

#[test]
fn random_bia() {
    for _ in 0..5 {
        let (mac, note) = dry_run(&run(&["-r", "-b", "-n", "lo"]), "lo");
        assert_eq!(octet0(&mac) & 0b11, 0, "{mac}");
        assert_ne!(note, "locally administered");
    }
}

#[test]
fn ending() {
    let (mac, _) = dry_run(&run(&["-e", "-n", "lo"]), "lo");
    assert!(mac.starts_with("00:00:00:"), "{mac}");
    assert_ne!(mac, "00:00:00:00:00:00");
}

#[test]
fn another_and_any_pick_known_vendors() {
    for flag in ["-a", "-A", "--another", "--any"] {
        let (mac, note) = dry_run(&run(&[flag, "-n", "lo"]), "lo");
        assert_eq!(octet0(&mac) & 0b11, 0, "{mac}");
        assert!(
            note != "unknown vendor" && note != "locally administered",
            "{flag}: {note}"
        );
    }
}

#[test]
fn another_uses_fixture_vendors() {
    let path = crate::fixture("oui.csv");
    let names: Vec<String> = (0..40)
        .map(|_| dry_run(&run(&["--oui-file", &path, "-A", "-n", "lo"]), "lo").1)
        .collect();
    assert!(names.iter().all(|n| n != "unknown vendor"));
}

#[test]
fn specific_mac() {
    for input in [
        "02:11:22:33:44:55",
        "02-11-22-33-44-55",
        "0211.2233.4455",
        "021122334455",
    ] {
        let (mac, note) = dry_run(&run(&["-m", input, "-n", "lo"]), "lo");
        assert_eq!(mac, "02:11:22:33:44:55");
        assert_eq!(note, "locally administered");
    }
    let (_, note) = dry_run(&run(&["--mac=00:50:56:00:00:01", "-n", "lo"]), "lo");
    assert_eq!(note, "VMware, Inc.");
}

#[test]
fn permanent_on_loopback_fails() {
    let o = run(&["-p", "-n", "lo"]);
    assert_eq!(o.code, 1);
    assert!(o.stdout.is_empty());
    assert_eq!(
        o.stderr,
        "error: no permanent address is known for this interface\n"
    );
}

/// Dry run only, on the first interface that reports a permanent address.
#[test]
fn permanent_dry_run() {
    let Ok(entries) = std::fs::read_dir("/sys/class/net") else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        let show = run(&["--json", &name]);
        let Ok(v) = serde_json::from_str::<serde_json::Value>(&show.stdout) else {
            continue;
        };
        let Some(perm) = v["permanent"]["address"].as_str() else {
            continue;
        };
        let o = run(&["-p", "--dry-run", &name]);
        if v["current"]["address"] == perm {
            o.ok();
            assert!(o.lines()[2].ends_with("(already set, nothing to do)"));
        } else {
            assert_eq!(dry_run(&o, &name).0, perm);
        }
        return;
    }
    eprintln!("skipped: no interface with a permanent address");
}

#[test]
fn refuses_bad_addresses() {
    let cases = [
        (
            "01:00:5e:00:00:01",
            "error: 01:00:5e:00:00:01 is a multicast address and can't be used on an interface\n",
        ),
        (
            "ff:ff:ff:ff:ff:ff",
            "error: ff:ff:ff:ff:ff:ff is a multicast address and can't be used on an interface\n",
        ),
        (
            "00:00:00:00:00:00",
            "error: 00:00:00:00:00:00 is all zeros\n",
        ),
    ];
    for (mac, want) in cases {
        let o = run(&["-m", mac, "-n", "lo"]);
        assert_eq!(o.code, 1, "{mac}");
        assert!(o.stdout.is_empty());
        assert_eq!(o.stderr, want);
    }
    for bad in ["00:11:22:33:44", "00:11:22:33:44:gg", "hello"] {
        let o = run(&["-m", bad, "-n", "lo"]);
        assert_eq!(o.code, 2, "{bad}");
        assert!(o.stderr.contains("invalid MAC address"), "{}", o.stderr);
    }
}

#[test]
fn one_action_at_a_time() {
    for args in [["-r", "-e"], ["-a", "-A"], ["-p", "-r"], ["-l", "-r"]] {
        let mut full = args.to_vec();
        full.extend(["-n", "lo"]);
        let o = run(&full);
        assert_eq!(o.code, 2, "{args:?}");
        assert!(o.stderr.contains("cannot be used with"), "{}", o.stderr);
    }
    let o = run(&["-b", "-n", "lo"]);
    assert_eq!(o.code, 2);
}

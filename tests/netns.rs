//! Real changes on dummy, veth and ifb interfaces inside a throwaway user and network
//! namespace (`unshare -rn`), so no interface of the host is touched and no root is
//! needed. Opt-in: `cargo test --test netns -- --ignored` or `make netns`.
//! Needs unshare and ip (iproute2), unprivileged user namespaces, and cc for the
//! EBUSY tests. Tests skip themselves when the namespace can't be created.

use std::process::Command;

struct Out {
    code: i32,
    stdout: String,
    stderr: String,
}

/// Runs `script` with sh in a new user and network namespace. $BIN is macchanger-rs.
/// Returns None (and the test is skipped) when the namespace can't be created.
fn ns(script: &str) -> Option<Out> {
    let probe = Command::new("unshare")
        .args(["-rn", "ip", "link", "show", "lo"])
        .output();
    if !probe.is_ok_and(|o| o.status.success()) {
        eprintln!("skipped: can't create a user and network namespace with unshare and ip");
        return None;
    }
    let o = Command::new("unshare")
        .args(["-rn", "sh", "-c", script])
        .env("BIN", env!("CARGO_BIN_EXE_macchanger-rs"))
        .env_remove("MACCHANGER_OUI_FILE")
        .env("XDG_DATA_HOME", env!("CARGO_TARGET_TMPDIR"))
        .output()
        .expect("run unshare");
    Some(Out {
        code: o.status.code().unwrap_or(-1),
        stdout: String::from_utf8_lossy(&o.stdout).into_owned(),
        stderr: String::from_utf8_lossy(&o.stderr).into_owned(),
    })
}

/// Value of the first "key=value" line in `out`.
fn value<'a>(out: &'a str, key: &str) -> &'a str {
    let prefix = format!("{key}=");
    out.lines()
        .find_map(|l| l.strip_prefix(&prefix))
        .unwrap_or_else(|| panic!("no {key}= in:\n{out}"))
}

/// Address printed after "New MAC:".
fn new_mac(out: &str) -> &str {
    out.lines()
        .find_map(|l| l.strip_prefix("New MAC:"))
        .and_then(|l| l.split_whitespace().next())
        .unwrap_or_else(|| panic!("no New MAC in:\n{out}"))
}

fn octet0(mac: &str) -> u8 {
    u8::from_str_radix(&mac[..2], 16).unwrap()
}

/// Shell helpers: `addr IF` prints the address, `show IF` prints "addr=<mac>" and
/// "up=<0|1>". Only ip is used, since /sys still shows the host's interfaces.
const SHOW: &str = r#"
addr() { ip -br link show "$1" | awk '{print $3}'; }
show() {
    echo "addr=$(addr "$1")"
    if ip -o link show "$1" | grep -Eq '[<,]UP[,>]'; then echo up=1; else echo up=0; fi
}
"#;

#[test]
#[ignore = "needs unshare and ip"]
fn every_change_mode_on_an_up_dummy() {
    type Check = fn(&str) -> bool;
    let modes: [(&str, Check); 6] = [
        ("-r", |m| octet0(m) & 0b11 == 0b10),
        ("-r -b", |m| octet0(m) & 0b11 == 0),
        ("-e", |_| true),
        ("-a", |m| octet0(m) & 0b11 == 0),
        ("-A", |m| octet0(m) & 0b11 == 0),
        ("-m 02:11:22:33:44:55", |m| m == "02:11:22:33:44:55"),
    ];
    for (flags, check) in modes {
        let script = format!(
            "{SHOW}set -e
             ip link add d0 type dummy
             ip link set d0 address 00:1b:21:01:02:03 up
             \"$BIN\" {flags} d0
             echo after=$(addr d0)
             show d0"
        );
        let Some(o) = ns(&script) else { return };
        assert_eq!(o.code, 0, "{flags}: {}", o.stderr);
        assert!(o.stderr.is_empty(), "{flags}: {}", o.stderr);
        let new = new_mac(&o.stdout);
        assert_eq!(value(&o.stdout, "after"), new, "{flags}");
        assert_ne!(new, "00:1b:21:01:02:03", "{flags}");
        assert!(check(new), "{flags}: {new}");
        if flags == "-e" {
            assert!(new.starts_with("00:1b:21:"), "{new}");
        }
        assert_eq!(value(&o.stdout, "up"), "1", "{flags}: link went down");
        assert!(!o.stdout.contains("bringing it down"), "{flags}");
    }
}

#[test]
#[ignore = "needs unshare and ip"]
fn down_link_stays_down() {
    let Some(o) = ns(&format!(
        "{SHOW}set -e
         ip link add d0 type dummy
         \"$BIN\" -r d0
         show d0"
    )) else {
        return;
    };
    assert_eq!(o.code, 0, "{}", o.stderr);
    assert_eq!(value(&o.stdout, "addr"), new_mac(&o.stdout));
    assert_eq!(value(&o.stdout, "up"), "0");
}

#[test]
#[ignore = "needs unshare and ip"]
fn veth_change_leaves_the_peer_alone() {
    let Some(o) = ns(&format!(
        "{SHOW}set -e
         ip link add v0 type veth peer name v1
         ip link set v1 address 02:00:00:00:00:11
         ip link set v0 up
         ip link set v1 up
         \"$BIN\" -A v0
         show v0
         echo peer=$(addr v1)"
    )) else {
        return;
    };
    assert_eq!(o.code, 0, "{}", o.stderr);
    assert_eq!(value(&o.stdout, "addr"), new_mac(&o.stdout));
    assert_eq!(value(&o.stdout, "up"), "1");
    assert_eq!(value(&o.stdout, "peer"), "02:00:00:00:00:11");
}

#[test]
#[ignore = "needs unshare and ip"]
fn already_set_and_no_permanent_address() {
    let Some(o) = ns(&format!(
        "{SHOW}
         ip link add d0 type dummy
         ip link set d0 address 02:00:00:00:00:22 up
         \"$BIN\" -m 02-00-00-00-00-22 d0; echo same_rc=$?
         \"$BIN\" -p d0; echo perm_rc=$?
         show d0"
    )) else {
        return;
    };
    assert!(
        o.stdout.contains(
            "New MAC:       02:00:00:00:00:22 (locally administered) (already set, nothing to do)"
        ),
        "{}",
        o.stdout
    );
    assert_eq!(value(&o.stdout, "same_rc"), "0");
    assert_eq!(value(&o.stdout, "perm_rc"), "1");
    assert_eq!(
        o.stderr,
        "error: no permanent address is known for this interface\n"
    );
    assert_eq!(value(&o.stdout, "addr"), "02:00:00:00:00:22");
}

#[test]
#[ignore = "needs unshare and ip"]
fn driver_that_refuses_changes() {
    // ifb has no way to set the address, the kernel answers EOPNOTSUPP.
    let Some(o) = ns(&format!(
        "{SHOW}
         ip link add i0 type ifb 2>/dev/null || {{ echo noifb=1; exit 0; }}
         ip link set i0 address 02:00:00:00:00:33 2>/dev/null && echo settable=1
         ip link set i0 up
         echo before=$(addr i0)
         \"$BIN\" -r i0; echo rc=$?
         show i0"
    )) else {
        return;
    };
    if o.stdout.contains("noifb=1") || o.stdout.contains("settable=1") {
        eprintln!("skipped: no ifb interface that refuses address changes");
        return;
    }
    assert_eq!(value(&o.stdout, "rc"), "1");
    assert_eq!(
        o.stderr,
        "error: the driver for i0 doesn't support changing the MAC\n"
    );
    assert_eq!(value(&o.stdout, "addr"), value(&o.stdout, "before"));
    assert_eq!(value(&o.stdout, "up"), "1");
    assert!(!o.stdout.contains("bringing it down"));
}

#[test]
#[ignore = "needs unshare and ip"]
fn large_netlink_reply() {
    // 400 long altnames make the RTM_NEWLINK reply bigger than 32 KiB.
    let Some(o) = ns(&format!(
        "{SHOW}set -e
         ip link add d0 type dummy
         i=0
         while [ $i -lt 400 ]; do
             ip link property add dev d0 altname \"$(printf 'a%03d%0120d' $i 0)\"
             i=$((i + 1))
         done
         timeout 10 \"$BIN\" -r d0
         show d0"
    )) else {
        return;
    };
    assert_eq!(o.code, 0, "{}", o.stderr);
    assert_eq!(value(&o.stdout, "addr"), new_mac(&o.stdout));
}

#[test]
#[ignore = "needs unshare and ip"]
fn long_altname() {
    // Altnames can be up to 127 characters, longer than an interface name.
    let Some(o) = ns(&format!(
        "{SHOW}
         ip link add d0 type dummy
         ip link property add dev d0 altname a-rather-long-alternative-name || {{ echo noalt=1; exit 0; }}
         \"$BIN\" a-rather-long-alternative-name; echo show_rc=$?
         \"$BIN\" -m 02:00:00:00:00:44 a-rather-long-alternative-name; echo set_rc=$?
         show d0"
    )) else {
        return;
    };
    if o.stdout.contains("noalt=1") {
        eprintln!("skipped: no altname support");
        return;
    }
    assert_eq!(value(&o.stdout, "show_rc"), "0", "{}", o.stderr);
    assert!(
        o.stdout.starts_with("Interface:     d0 (index "),
        "{}",
        o.stdout
    );
    assert_eq!(value(&o.stdout, "set_rc"), "0", "{}", o.stderr);
    assert_eq!(value(&o.stdout, "addr"), "02:00:00:00:00:44");
}

/// Builds tests/fixtures/ebusy.c, which makes the first address change answer EBUSY.
/// Returns None (and the test is skipped) without a C compiler. Built once, since
/// tests run in parallel and must not load a half written library.
fn ebusy_lib() -> Option<String> {
    static LIB: std::sync::OnceLock<Option<String>> = std::sync::OnceLock::new();
    LIB.get_or_init(|| {
        let src = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/ebusy.c");
        let lib = concat!(env!("CARGO_TARGET_TMPDIR"), "/ebusy.so");
        let built = Command::new("cc")
            .args(["-shared", "-fPIC", "-o", lib, src, "-ldl"])
            .status();
        if !built.is_ok_and(|s| s.success()) {
            eprintln!("skipped: can't build {src} with cc");
            return None;
        }
        Some(lib.to_string())
    })
    .clone()
}

#[test]
#[ignore = "needs unshare, ip and cc"]
fn busy_link_goes_down_and_back_up() {
    let Some(lib) = ebusy_lib() else { return };
    let Some(o) = ns(&format!(
        "{SHOW}set -e
         ip link add d0 type dummy
         ip link set d0 address 00:1b:21:01:02:03 up
         LD_PRELOAD={lib} \"$BIN\" -m 02:11:22:33:44:55 d0
         show d0"
    )) else {
        return;
    };
    assert_eq!(o.code, 0, "{}", o.stderr);
    assert!(
        o.stdout
            .contains("d0 refused a live change, bringing it down\nd0 is back up\n"),
        "{}",
        o.stdout
    );
    assert_eq!(value(&o.stdout, "addr"), "02:11:22:33:44:55");
    assert_eq!(value(&o.stdout, "up"), "1");
}

#[test]
#[ignore = "needs unshare, ip and cc"]
fn signal_while_down_brings_the_link_back_up() {
    let Some(lib) = ebusy_lib() else { return };
    let mark = concat!(env!("CARGO_TARGET_TMPDIR"), "/ebusy-mark");
    for (sig, num) in [("INT", 2), ("TERM", 15), ("HUP", 1)] {
        let _ = std::fs::remove_file(mark);
        // env --default-signal undoes the SIGINT ignore sh gives background jobs.
        let Some(o) = ns(&format!(
            "{SHOW}
             ip link add d0 type dummy
             ip link set d0 address 00:1b:21:01:02:03 up
             env --default-signal LD_PRELOAD={lib} EBUSY_MARK={mark} EBUSY_DELAY=1 \
                 \"$BIN\" -m 02:11:22:33:44:55 d0 2>{mark}.err &
             pid=$!
             while [ ! -e {mark} ]; do sleep 0.02; done
             kill -{sig} $pid
             wait $pid; echo rc=$?
             show d0"
        )) else {
            return;
        };
        let stderr = std::fs::read_to_string(format!("{mark}.err")).unwrap();
        assert_eq!(value(&o.stdout, "up"), "1", "SIG{sig}: link left down");
        assert_eq!(value(&o.stdout, "rc"), (128 + num).to_string(), "SIG{sig}");
        assert_eq!(value(&o.stdout, "addr"), "02:11:22:33:44:55", "SIG{sig}");
        assert!(o.stdout.contains("d0 is back up"), "SIG{sig}: {}", o.stdout);
        assert!(!o.stdout.contains("New MAC:"), "SIG{sig}: {}", o.stdout);
        assert_eq!(
            stderr,
            format!("error: interrupted by SIG{sig}, stopped after the change of d0 finished\n"),
            "SIG{sig}"
        );
    }
}

#[test]
#[ignore = "needs unshare, ip and cc"]
fn signal_while_down_after_a_failed_change() {
    let Some(lib) = ebusy_lib() else { return };
    let mark = concat!(env!("CARGO_TARGET_TMPDIR"), "/ebusy-mark-failed");
    let _ = std::fs::remove_file(mark);
    // The change made while down fails with EADDRNOTAVAIL (99).
    let Some(o) = ns(&format!(
        "{SHOW}
         ip link add d0 type dummy
         ip link set d0 address 00:1b:21:01:02:03 up
         env --default-signal LD_PRELOAD={lib} EBUSY_MARK={mark} EBUSY_DELAY=1 EBUSY_SECOND=99 \
             \"$BIN\" -m 02:11:22:33:44:55 d0 2>{mark}.err &
         pid=$!
         while [ ! -e {mark} ]; do sleep 0.02; done
         kill -TERM $pid
         wait $pid; echo rc=$?
         show d0"
    )) else {
        return;
    };
    let stderr = std::fs::read_to_string(format!("{mark}.err")).unwrap();
    assert_eq!(value(&o.stdout, "rc"), "143");
    assert_eq!(value(&o.stdout, "up"), "1", "link left down");
    assert_eq!(value(&o.stdout, "addr"), "00:1b:21:01:02:03");
    assert!(o.stdout.contains("d0 is back up"), "{}", o.stdout);
    // The error comes first, then why it stopped.
    assert_eq!(
        stderr,
        "error: d0 rejected the address\n\
         error: interrupted by SIGTERM, stopped after the change of d0 finished\n"
    );
}

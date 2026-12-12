use std::process::{Command, Output};

fn run(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_macchanger-rs"))
        .args(args)
        .env_remove("MACCHANGER_OUI_FILE")
        .env("XDG_DATA_HOME", env!("CARGO_TARGET_TMPDIR"))
        .output()
        .expect("run binary")
}

fn stdout(o: &Output) -> String {
    String::from_utf8_lossy(&o.stdout).into_owned()
}

fn stderr(o: &Output) -> String {
    String::from_utf8_lossy(&o.stderr).into_owned()
}

fn privileged() -> bool {
    std::fs::read_to_string("/proc/self/status")
        .ok()
        .and_then(|s| {
            let line = s.lines().find(|l| l.starts_with("CapEff:"))?.to_string();
            u64::from_str_radix(line[7..].trim(), 16).ok()
        })
        .is_some_and(|caps| caps & (1 << 12) != 0)
}

#[test]
fn help_lists_options() {
    let o = run(&["--help"]);
    assert!(o.status.success());
    let out = stdout(&o);
    for flag in [
        "--random",
        "--ending",
        "--another",
        "--any",
        "--permanent",
        "--mac",
        "--list",
        "--dry-run",
        "--json",
    ] {
        assert!(out.contains(flag), "missing {flag}");
    }
}

#[test]
fn interface_is_required() {
    let o = run(&[]);
    assert!(!o.status.success());
}

#[test]
fn actions_conflict() {
    let o = run(&["-r", "-e", "lo"]);
    assert!(!o.status.success());
    assert!(stderr(&o).contains("cannot be used with"));
}

#[test]
fn list_searches_vendors() {
    let o = run(&["-l", "vmware"]);
    assert!(o.status.success());
    let out = stdout(&o);
    assert!(out.contains("00:50:56"));
    assert!(out.lines().all(|l| l.contains("VMware")));
    assert!(stderr(&o).contains("built-in subset"));
}

#[test]
fn list_without_keyword_lists_all() {
    let o = run(&["-l"]);
    assert!(o.status.success());
    assert!(stdout(&o).lines().count() > 50);
}

#[test]
fn oui_file_is_loaded() {
    let path = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join("test-oui.csv");
    std::fs::write(
        &path,
        "Registry,Assignment,Organization Name,Organization Address\n\
         MA-L,ACDE48,\"Example Vendor, Inc.\",Somewhere\n",
    )
    .unwrap();
    let o = run(&["--oui-file", path.to_str().unwrap(), "-l", "ac:de:48"]);
    assert!(o.status.success(), "{}", stderr(&o));
    assert!(stdout(&o).contains("Example Vendor, Inc."));
}

#[test]
fn bad_oui_file_errors() {
    let o = run(&["--oui-file", "/nonexistent/oui.csv", "-l"]);
    assert!(!o.status.success());
    assert!(stderr(&o).contains("can't read OUI file"));
}

#[test]
fn show_loopback() {
    let o = run(&["lo"]);
    assert!(o.status.success(), "{}", stderr(&o));
    let out = stdout(&o);
    assert!(out.contains("Interface:     lo"));
    assert!(out.contains("Current MAC:   00:00:00:00:00:00"));
}

#[test]
fn show_json() {
    let o = run(&["--json", "lo"]);
    assert!(o.status.success(), "{}", stderr(&o));
    let v: serde_json::Value = serde_json::from_slice(&o.stdout).unwrap();
    assert_eq!(v["interface"], "lo");
    assert_eq!(v["current"]["address"], "00:00:00:00:00:00");
    assert!(v["index"].as_i64().unwrap() > 0);
}

#[test]
fn unknown_interface() {
    let o = run(&["nosuchif0"]);
    assert!(!o.status.success());
    assert!(stderr(&o).contains("no such interface: nosuchif0"));
}

#[test]
fn dry_run_random() {
    let o = run(&["-r", "--dry-run", "lo"]);
    assert!(o.status.success(), "{}", stderr(&o));
    let out = stdout(&o);
    let line = out.lines().find(|l| l.starts_with("New MAC:")).unwrap();
    assert!(line.contains("locally administered"));
    assert!(line.contains("dry run"));
}

#[test]
fn dry_run_specific_mac() {
    let o = run(&["-m", "02-11-22-33-44-55", "-n", "lo"]);
    assert!(o.status.success(), "{}", stderr(&o));
    assert!(stdout(&o).contains("New MAC:       02:11:22:33:44:55"));
}

#[test]
fn dry_run_vendor() {
    let o = run(&["-A", "-n", "lo"]);
    assert!(o.status.success(), "{}", stderr(&o));
    let out = stdout(&o);
    let line = out.lines().find(|l| l.starts_with("New MAC:")).unwrap();
    assert!(
        !line.contains("unknown vendor") && !line.contains("locally administered"),
        "{line}"
    );
}

#[test]
fn refuses_multicast() {
    let o = run(&["-m", "01:00:5e:00:00:01", "-n", "lo"]);
    assert!(!o.status.success());
    assert!(stderr(&o).contains("multicast"));
}

#[test]
fn refuses_invalid_mac() {
    let o = run(&["-m", "00:11:22:33:44", "-n", "lo"]);
    assert!(!o.status.success());
    assert!(stderr(&o).contains("invalid MAC address"));
}

#[test]
fn permanent_missing_on_loopback() {
    let o = run(&["-p", "-n", "lo"]);
    assert!(!o.status.success());
    assert!(stderr(&o).contains("no permanent address"));
}

#[test]
fn bia_requires_random() {
    let o = run(&["-b", "-n", "lo"]);
    assert!(!o.status.success());
}

#[test]
fn change_without_privileges_is_refused() {
    if privileged() {
        eprintln!("skipped: running with CAP_NET_ADMIN, would really change lo");
        return;
    }
    let o = run(&["-m", "02:00:00:00:00:01", "lo"]);
    assert!(!o.status.success());
    let err = stderr(&o);
    assert!(err.contains("root or CAP_NET_ADMIN"), "{err}");
    assert!(err.contains("setcap"));
    assert!(o.stdout.is_empty());
}

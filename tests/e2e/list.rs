use crate::{fixture, run};

/// Checks "aa:bb:cc  kind      name" and returns (oui, kind, name).
fn row(line: &str) -> (&str, &str, &str) {
    let (oui, rest) = line.split_at(8);
    assert!(
        crate::is_mac(&format!("{oui}:00:00:00")),
        "bad OUI in {line:?}"
    );
    let rest = rest.strip_prefix("  ").unwrap();
    let (kind, name) = rest.split_at(8);
    let kind = kind.trim_end();
    assert!(
        ["wired", "wireless", "any"].contains(&kind),
        "bad kind in {line:?}"
    );
    let name = name.strip_prefix("  ").unwrap();
    assert!(!name.is_empty());
    (oui, kind, name)
}

fn summary(stderr: &str) -> (usize, usize, String) {
    let line = stderr.trim_end();
    let (found, rest) = line.split_once(" of ").unwrap();
    let (total, rest) = rest.split_once(" vendors (").unwrap();
    let source = rest.strip_suffix(')').unwrap();
    (
        found.parse().unwrap(),
        total.parse().unwrap(),
        source.to_string(),
    )
}

#[test]
fn search_by_name_is_case_insensitive() {
    let o = run(&["-l", "vMwArE"]);
    o.ok();
    let rows: Vec<_> = o.lines().into_iter().map(row).collect();
    assert_eq!(
        rows.iter().map(|r| r.0).collect::<Vec<_>>(),
        ["00:05:69", "00:0c:29", "00:1c:14", "00:50:56"]
    );
    assert!(rows.iter().all(|r| r.1 == "wired" && r.2 == "VMware, Inc."));
    let (found, total, source) = summary(&o.stderr);
    assert_eq!(found, 4);
    assert!(total > 50);
    assert_eq!(source, "built-in subset");
}

#[test]
fn search_by_oui() {
    for term in ["00:50:56", "00-50-56", "005056"] {
        let o = run(&["--list", term]);
        o.ok();
        assert_eq!(o.stdout, "00:50:56  wired     VMware, Inc.\n", "{term}");
    }
}

#[test]
fn search_by_oui_prefix() {
    let o = run(&["-l", "00:0c"]);
    o.ok();
    assert!(!o.stdout.is_empty());
    assert!(
        o.lines()
            .into_iter()
            .map(row)
            .all(|r| r.0.starts_with("00:0c"))
    );
}

#[test]
fn oui_prefix_with_any_separator() {
    let want = run(&["-l", "00:0c"]).stdout;
    assert!(!want.is_empty());
    for term in ["000c", "000C", "00-0C", "00.0c", "00:0C"] {
        assert_eq!(run(&["-l", term]).stdout, want, "{term}");
    }
}

#[test]
fn list_all_is_sorted() {
    let o = run(&["-l"]);
    o.ok();
    let ouis: Vec<&str> = o.lines().into_iter().map(|l| row(l).0).collect();
    let mut sorted = ouis.clone();
    sorted.sort();
    assert_eq!(ouis, sorted);
    let (found, total, _) = summary(&o.stderr);
    assert_eq!(found, total);
    assert_eq!(found, ouis.len());
}

#[test]
fn no_match() {
    let o = run(&["-l", "no such vendor anywhere"]);
    o.ok();
    assert!(o.stdout.is_empty());
    assert_eq!(summary(&o.stderr).0, 0);
}

#[test]
fn oui_file_adds_and_renames() {
    let path = fixture("oui.csv");
    let builtin = summary(&run(&["-l"]).stderr).1;

    let o = run(&["--oui-file", &path, "-l", "example"]);
    o.ok();
    assert_eq!(
        o.stdout,
        "ac:00:01  any       Example Radio, Inc.\nac:de:48  any       Example Wired Corp\n"
    );
    let (_, total, source) = summary(&o.stderr);
    // 2 new OUIs and 2 blocks; the CID row isn't an address block.
    assert_eq!(total, builtin + 4);
    assert_eq!(source, path);

    // Names from the file win, the built-in kind is kept.
    let o = run(&["--oui-file", &path, "-l", "00:50:56"]);
    assert_eq!(o.stdout, "00:50:56  wired     Renamed \"VMware\" Entry\n");

    let o = run(&["-l", "ignored cid", "--oui-file", &path]);
    assert!(o.stdout.is_empty());
}

#[test]
fn oui_file_ma_m_and_ma_s_blocks() {
    let path = fixture("oui.csv");
    // Each block follows the OUI it belongs to, with the columns lined up.
    let o = run(&["--oui-file", &path, "-l", "ac:de:48"]);
    o.ok();
    assert_eq!(
        o.stdout,
        "ac:de:48       any       Example Wired Corp
\
         ac:de:48:a     any       Block Vendor GmbH
\
         ac:de:48:a1:2  any       Small Block Ltd
"
    );
    let o = run(&["--oui-file", &path, "-l", "acde48a12"]);
    assert_eq!(
        o.stdout,
        "ac:de:48:a1:2  any       Small Block Ltd
"
    );
    let o = run(&["--oui-file", &path, "-l", "block"]);
    assert_eq!(o.stdout.lines().count(), 2);
}

#[test]
fn oui_file_from_env() {
    let o = std::process::Command::new(env!("CARGO_BIN_EXE_macchanger-rs"))
        .args(["-l", "example wired"])
        .env("MACCHANGER_OUI_FILE", fixture("oui.csv"))
        .output()
        .unwrap();
    assert!(o.status.success());
    assert_eq!(
        String::from_utf8_lossy(&o.stdout),
        "ac:de:48  any       Example Wired Corp\n"
    );
}

#[test]
fn empty_oui_file_env_is_unset() {
    // `MACCHANGER_OUI_FILE= macchanger-rs ...` is the usual way to unset it for one run.
    let o = std::process::Command::new(env!("CARGO_BIN_EXE_macchanger-rs"))
        .args(["-l", "vmware"])
        .env("MACCHANGER_OUI_FILE", "")
        .env("XDG_DATA_HOME", env!("CARGO_TARGET_TMPDIR"))
        .output()
        .unwrap();
    let stderr = String::from_utf8_lossy(&o.stderr);
    assert!(o.status.success(), "{stderr}");
    assert!(stderr.ends_with("(built-in subset)\n"), "{stderr}");
}

#[test]
fn bad_oui_files() {
    let o = run(&["--oui-file", "/nonexistent/oui.csv", "-l"]);
    assert_eq!(o.code, 1);
    assert!(
        o.stderr
            .starts_with("error: can't read OUI file /nonexistent/oui.csv")
    );

    let not_ieee = fixture("../main.rs");
    let o = run(&["--oui-file", &not_ieee, "-l"]);
    assert_eq!(o.code, 1);
    assert!(
        o.stderr.contains("not an IEEE registry CSV"),
        "{}",
        o.stderr
    );
}

#[test]
fn user_oui_file_is_loaded_and_oui_file_wins() {
    let data = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join("e2e-xdg-data");
    let dir = data.join("macchanger-rs");
    std::fs::create_dir_all(&dir).unwrap();
    let user = dir.join("oui.csv");
    std::fs::write(
        &user,
        "Registry,Assignment,Organization Name,Organization Address\nMA-L,ACDE49,User File Vendor,US\n",
    )
    .unwrap();
    let list = |extra: &[&str]| {
        std::process::Command::new(env!("CARGO_BIN_EXE_macchanger-rs"))
            .args(["-l", "vendor"])
            .args(extra)
            .env_remove("MACCHANGER_OUI_FILE")
            .env("XDG_DATA_HOME", &data)
            .output()
            .unwrap()
    };
    let o = list(&[]);
    assert!(o.status.success());
    assert_eq!(
        String::from_utf8_lossy(&o.stdout),
        "ac:de:49  any       User File Vendor\n"
    );
    assert_eq!(
        summary(&String::from_utf8_lossy(&o.stderr)).2,
        user.to_string_lossy()
    );

    let path = fixture("oui.csv");
    let o = list(&["--oui-file", &path]);
    assert!(!String::from_utf8_lossy(&o.stdout).contains("User File Vendor"));
    assert_eq!(summary(&String::from_utf8_lossy(&o.stderr)).2, path);
}

#[test]
fn broken_user_oui_file_is_a_runtime_error() {
    let data = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join("e2e-xdg-broken");
    std::fs::create_dir_all(data.join("macchanger-rs")).unwrap();
    std::fs::write(data.join("macchanger-rs/oui.csv"), "<html></html>\n").unwrap();
    let o = std::process::Command::new(env!("CARGO_BIN_EXE_macchanger-rs"))
        .arg("lo")
        .env_remove("MACCHANGER_OUI_FILE")
        .env("XDG_DATA_HOME", &data)
        .output()
        .unwrap();
    assert_eq!(o.status.code(), Some(1));
    let stderr = String::from_utf8_lossy(&o.stderr);
    assert!(
        stderr.starts_with("error: can't parse OUI file "),
        "{stderr}"
    );
    assert!(stderr.contains("not an IEEE registry CSV"), "{stderr}");
}

use crate::{addr_line, run};

#[test]
fn text_on_loopback() {
    let o = run(&["lo"]);
    o.ok();
    let lines = o.lines();
    assert_eq!(lines.len(), 3, "{}", o.stdout);
    // The first two lines are macchanger's, so `head -n 1` still gives the current MAC.
    assert_eq!(
        addr_line(lines[0], "Current MAC:"),
        ("00:00:00:00:00:00", "no address", "")
    );
    assert_eq!(addr_line(lines[1], "Permanent MAC:"), ("none", "", ""));
    let iface = lines[2].strip_prefix("Interface:     lo (index ").unwrap();
    let (index, rest) = iface.split_once(", ").unwrap();
    assert!(index.parse::<u32>().unwrap() > 0);
    assert!(rest == "up, other)" || rest == "down, other)", "{rest}");
    assert!(o.stderr.is_empty());
}

#[test]
fn show_flag_is_the_default() {
    assert_eq!(run(&["-s", "lo"]).stdout, run(&["lo"]).stdout);
}

#[test]
fn json_on_loopback() {
    let o = run(&["--json", "lo"]);
    o.ok();
    let v: serde_json::Value = serde_json::from_str(&o.stdout).unwrap();
    let obj = v.as_object().unwrap();
    let mut keys: Vec<&str> = obj.keys().map(String::as_str).collect();
    keys.sort();
    assert_eq!(
        keys,
        ["current", "index", "interface", "kind", "permanent", "up"]
    );
    assert_eq!(v["interface"], "lo");
    assert_eq!(v["kind"], "other");
    assert!(v["index"].as_u64().unwrap() > 0);
    assert!(v["up"].is_boolean());
    assert_eq!(
        v["current"],
        serde_json::json!({"address": "00:00:00:00:00:00", "vendor": null, "local": false})
    );
    assert!(v["permanent"].is_null());
}

#[test]
fn unknown_interface() {
    let o = run(&["nosuchif0"]);
    assert_eq!(o.code, 1);
    assert!(o.stdout.is_empty());
    assert_eq!(o.stderr, "error: no such interface: nosuchif0\n");
}

#[test]
fn bad_interface_names() {
    let long = "x".repeat(40);
    let too_long = "x".repeat(200);
    for name in ["a/b", "", &long, &too_long] {
        let o = run(&[name]);
        assert_eq!(o.code, 1, "{name}");
        assert!(o.stdout.is_empty());
        assert_eq!(o.stderr, format!("error: no such interface: {name}\n"));
    }
}

#[test]
fn json_is_only_for_show() {
    // With a change mode --json is ignored and the normal text is printed.
    let o = run(&["--json", "-m", "02:00:00:00:00:01", "-n", "lo"]);
    o.ok();
    assert!(o.stdout.starts_with("Current MAC:   "), "{}", o.stdout);
}

#[test]
fn interface_is_required() {
    let o = run(&[]);
    assert_eq!(o.code, 2);
    assert!(o.stderr.contains("<INTERFACE>"), "{}", o.stderr);
}

#[test]
fn version() {
    let o = run(&["--version"]);
    o.ok();
    assert_eq!(
        o.stdout,
        format!("macchanger-rs {}\n", env!("CARGO_PKG_VERSION"))
    );
}

#[test]
fn json_has_no_vendor_for_an_all_zero_address() {
    // 00:00:00 is a real MA-L assignment, but an all-zero address means no address.
    let path = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join("e2e-xerox-oui.csv");
    std::fs::write(
        &path,
        "Registry,Assignment,Organization Name,Organization Address\nMA-L,000000,XEROX CORPORATION,US\n",
    )
    .unwrap();
    let path = path.to_string_lossy();
    let o = run(&["--oui-file", &path, "--json", "lo"]);
    o.ok();
    let v: serde_json::Value = serde_json::from_str(&o.stdout).unwrap();
    assert_eq!(
        v["current"]["vendor"],
        serde_json::Value::Null,
        "{}",
        o.stdout
    );
    let o = run(&["--oui-file", &path, "lo"]);
    assert_eq!(
        addr_line(o.lines()[0], "Current MAC:"),
        ("00:00:00:00:00:00", "no address", "")
    );
}

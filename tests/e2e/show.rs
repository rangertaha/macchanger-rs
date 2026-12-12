use crate::{addr_line, run};

#[test]
fn text_on_loopback() {
    let o = run(&["lo"]);
    o.ok();
    let lines = o.lines();
    assert_eq!(lines.len(), 3, "{}", o.stdout);
    let iface = lines[0].strip_prefix("Interface:     lo (index ").unwrap();
    let (index, rest) = iface.split_once(", ").unwrap();
    assert!(index.parse::<u32>().unwrap() > 0);
    assert!(rest == "up, other)" || rest == "down, other)", "{rest}");
    assert_eq!(
        addr_line(lines[1], "Current MAC:"),
        ("00:00:00:00:00:00", "no address", "")
    );
    assert_eq!(addr_line(lines[2], "Permanent MAC:"), ("none", "", ""));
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

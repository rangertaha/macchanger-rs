use crate::{privileged, run};

const REFUSED: &str = "error: changing the MAC needs root or CAP_NET_ADMIN. Run with sudo, or grant the \
capability with `sudo setcap cap_net_admin+ep <path to macchanger-rs>`. Use --dry-run to preview.\n";

/// Without privileges every change mode stops before touching the interface.
/// Skipped when the tests have CAP_NET_ADMIN, since lo would really be changed.
#[test]
fn changes_are_refused_without_cap_net_admin() {
    if privileged() {
        eprintln!("skipped: running with CAP_NET_ADMIN");
        return;
    }
    for args in [
        vec!["-r", "lo"],
        vec!["-r", "-b", "lo"],
        vec!["-e", "lo"],
        vec!["-a", "lo"],
        vec!["-A", "lo"],
        vec!["-m", "02:00:00:00:00:01", "lo"],
    ] {
        let o = run(&args);
        assert_eq!(o.code, 1, "{args:?}");
        assert!(o.stdout.is_empty(), "{args:?}: {}", o.stdout);
        assert_eq!(o.stderr, REFUSED, "{args:?}");
    }
}

#[test]
fn read_only_commands_work_without_privileges() {
    for args in [
        vec!["lo"],
        vec!["--json", "lo"],
        vec!["-l", "intel"],
        vec!["-r", "-n", "lo"],
    ] {
        assert_eq!(run(&args).code, 0, "{args:?}");
    }
}

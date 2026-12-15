//! Option spellings of the original macchanger that scripts may use.

use crate::{addr_line, run};

#[test]
fn endding_is_an_alias_of_ending() {
    // macchanger 1.7.0 spells the long option --endding and also takes --ending.
    for flag in ["--endding", "--ending", "-e"] {
        let o = run(&[flag, "-n", "lo"]);
        o.ok();
        let (mac, _, rest) = addr_line(o.lines()[2], "New MAC:");
        assert!(mac.starts_with("00:00:00:"), "{flag}: {mac}");
        assert_eq!(rest, " [dry run, not applied]", "{flag}");
    }
    let o = run(&["--endding", "-r", "-n", "lo"]);
    assert_eq!(o.code, 2);
    assert!(o.stderr.contains("cannot be used with"), "{}", o.stderr);
}

#[test]
fn long_options_can_be_abbreviated() {
    // macchanger uses getopt_long, which takes any unambiguous prefix.
    assert_eq!(run(&["--sh", "lo"]).ok().stdout, run(&["lo"]).stdout);
    for flag in ["--rand", "--ran", "--end", "--endd"] {
        let o = run(&[flag, "--dry", "lo"]);
        o.ok();
        assert!(o.lines()[2].starts_with("New MAC:"), "{flag}: {}", o.stdout);
    }
    let o = run(&["--ma=02:00:00:00:00:01", "--dry", "lo"]);
    o.ok();
    assert_eq!(addr_line(o.lines()[2], "New MAC:").0, "02:00:00:00:00:01");
    assert_eq!(
        run(&["--li=vmware"]).ok().stdout,
        run(&["-l", "vmware"]).stdout
    );
}

#[test]
fn ambiguous_abbreviations_are_refused() {
    // --an could be --another or --any.
    let o = run(&["--an", "-n", "lo"]);
    assert_eq!(o.code, 2);
    assert!(o.stderr.contains("'--an'"), "{}", o.stderr);
}

#[test]
fn bia_without_random_is_ignored_with_a_warning() {
    // macchanger warns and goes on, so `-b -e` or `-b` alone still work.
    let warning = "warning: --bia only works with --random and is ignored\n";
    let o = run(&["-b", "lo"]);
    o.ok();
    assert_eq!(o.stdout, run(&["lo"]).stdout);
    assert_eq!(o.stderr, warning);
    let o = run(&["--bia", "-m", "02:00:00:00:00:01", "-n", "lo"]);
    o.ok();
    assert_eq!(addr_line(o.lines()[2], "New MAC:").0, "02:00:00:00:00:01");
    assert_eq!(o.stderr, warning);
    let o = run(&["-b", "-r", "-n", "lo"]);
    o.ok();
    assert!(o.stderr.is_empty(), "{}", o.stderr);
}

#[test]
fn another_any_is_an_alias_of_any() {
    // macchanger's long option for -A is --another_any. Its help doesn't list it.
    for flag in ["--another_any", "--another_a", "-A", "--any"] {
        let o = run(&[flag, "--oui-file", &crate::fixture("oui.csv"), "-n", "lo"]);
        o.ok();
        let (_, note, _) = addr_line(o.lines()[2], "New MAC:");
        assert_ne!(note, "unknown", "{flag}");
    }
    // An exact name still wins over a longer one it is a prefix of.
    let o = run(&["--another", "-r", "-n", "lo"]);
    assert!(o.stderr.contains("'--another'"), "{}", o.stderr);
}

#[test]
fn repeated_options_are_accepted() {
    // macchanger takes an option more than once, and the last value wins.
    for args in [
        vec!["-r", "-r", "-n", "lo"],
        vec!["-rr", "-n", "lo"],
        vec!["-b", "-b", "-r", "-n", "-n", "lo"],
    ] {
        let o = run(&args);
        o.ok();
        assert!(
            o.lines()[2].starts_with("New MAC:"),
            "{args:?}: {}",
            o.stdout
        );
    }
    assert_eq!(run(&["-s", "-s", "lo"]).ok().stdout, run(&["lo"]).stdout);
    let o = run(&[
        "-m",
        "02:00:00:00:00:01",
        "-m",
        "02:00:00:00:00:02",
        "-n",
        "lo",
    ]);
    o.ok();
    assert_eq!(addr_line(o.lines()[2], "New MAC:").0, "02:00:00:00:00:02");
    assert_eq!(
        run(&["-l", "intel", "-l", "vmware"]).ok().stdout,
        run(&["-l", "vmware"]).stdout
    );
    // Two different actions, or a second interface, are still refused.
    assert_eq!(run(&["-r", "-r", "-e", "-n", "lo"]).code, 2);
    assert_eq!(run(&["-n", "lo", "lo"]).code, 2);
}

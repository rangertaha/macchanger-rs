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

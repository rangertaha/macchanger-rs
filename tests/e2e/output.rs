use std::io::Read;
use std::os::unix::process::ExitStatusExt;
use std::process::{Command, Stdio};

/// An IEEE file with enough entries that `-l` writes more than a pipe buffer.
fn big_oui_file() -> String {
    let path = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join("e2e-big-oui.csv");
    let mut text = String::from("Registry,Assignment,Organization Name,Organization Address\n");
    for i in 0..5000u32 {
        text.push_str(&format!(
            "MA-L,{:06X},Vendor {i},Somewhere\n",
            0xa0_0000 + i * 4
        ));
    }
    std::fs::write(&path, text).unwrap();
    path.to_string_lossy().into_owned()
}

fn command(args: &[&str]) -> Command {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_macchanger-rs"));
    cmd.args(args)
        .env_remove("MACCHANGER_OUI_FILE")
        .env("XDG_DATA_HOME", env!("CARGO_TARGET_TMPDIR"));
    cmd
}

#[test]
fn closed_pipe_is_not_a_panic() {
    let path = big_oui_file();
    let mut child = command(&["--oui-file", &path, "-l"])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut first = [0u8; 16];
    child.stdout.take().unwrap().read_exact(&mut first).unwrap();
    // The reader is gone now, like `macchanger-rs -l | head -n 1`.
    let out = child.wait_with_output().unwrap();
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(!stderr.contains("panicked"), "{stderr}");
    assert!(
        out.status.signal() == Some(libc::SIGPIPE) || out.status.success(),
        "{:?}",
        out.status
    );
}

#[test]
fn full_disk_is_a_runtime_error() {
    for args in [&["lo"][..], &["-l"], &["--json", "lo"], &["-r", "-n", "lo"]] {
        let out = command(args)
            .stdout(std::fs::File::create("/dev/full").unwrap())
            .output()
            .unwrap();
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert_eq!(out.status.code(), Some(1), "{args:?}: {stderr}");
        assert!(
            stderr.starts_with("error: can't write to stdout"),
            "{args:?}: {stderr}"
        );
    }
}

#[test]
fn full_stderr_is_not_a_panic() {
    let full = || std::fs::File::create("/dev/full").unwrap();
    // The summary line of -l goes to stderr, the listing itself still works.
    let out = command(&["-l", "vmware"]).stderr(full()).output().unwrap();
    assert_eq!(out.status.code(), Some(0), "{out:?}");
    assert!(String::from_utf8_lossy(&out.stdout).contains("VMware"));
    // An error still gives exit status 1, not 101 from a panic.
    let out = command(&["nosuchif0"]).stderr(full()).output().unwrap();
    assert_eq!(out.status.code(), Some(1), "{out:?}");
}

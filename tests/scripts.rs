//! Tests for scripts/update-oui.sh with a fake curl, so nothing is downloaded.

use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;

const HEADER: &str = "Registry,Assignment,Organization Name,Organization Address\n";

/// A fresh directory with a fake `curl` that writes `body` to its -o path and exits `rc`.
fn setup(name: &str, body: &str, rc: i32) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("update-oui-{name}"));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("bin")).unwrap();
    std::fs::create_dir_all(dir.join("out")).unwrap();
    std::fs::write(dir.join("body"), body).unwrap();
    let curl = dir.join("bin/curl");
    std::fs::write(
        &curl,
        format!(
            "#!/bin/sh\nwhile [ $# -gt 0 ]; do [ \"$1\" = -o ] && {{ shift; out=$1; }}; shift; done\n\
             cat '{}' > \"$out\"\nexit {rc}\n",
            dir.join("body").display()
        ),
    )
    .unwrap();
    std::fs::set_permissions(&curl, std::fs::Permissions::from_mode(0o755)).unwrap();
    dir
}

fn update(dir: &Path) -> (i32, String) {
    let path = format!(
        "{}:{}",
        dir.join("bin").display(),
        std::env::var("PATH").unwrap_or_default()
    );
    let o = Command::new("sh")
        .arg(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/scripts/update-oui.sh"
        ))
        .arg(dir.join("out/oui.csv"))
        .env("PATH", path)
        .output()
        .unwrap();
    (
        o.status.code().unwrap_or(-1),
        String::from_utf8_lossy(&o.stderr).into_owned(),
    )
}

fn files(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(dir.join("out"))
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

#[test]
fn saves_a_good_download() {
    let dir = setup("good", &format!("{HEADER}MA-L,001B21,Intel,US\n"), 0);
    let (rc, stderr) = update(&dir);
    assert_eq!(rc, 0, "{stderr}");
    assert_eq!(files(&dir), ["oui.csv"]);
    let out = dir.join("out/oui.csv");
    assert!(
        std::fs::read_to_string(&out)
            .unwrap()
            .ends_with("Intel,US\n")
    );
    // Readable by everyone, since the system wide copy is read by normal users.
    let mode = std::fs::metadata(&out).unwrap().permissions().mode();
    assert_eq!(mode & 0o644, 0o644, "{mode:o}");
}

#[test]
fn failed_download_leaves_nothing_behind() {
    let dir = setup("partial", &format!("{HEADER}MA-L,0000"), 18);
    std::fs::write(dir.join("out/oui.csv"), "old").unwrap();
    let (rc, _) = update(&dir);
    assert_ne!(rc, 0);
    assert_eq!(files(&dir), ["oui.csv"]);
    assert_eq!(
        std::fs::read_to_string(dir.join("out/oui.csv")).unwrap(),
        "old"
    );
}

#[test]
fn unexpected_response_leaves_nothing_behind() {
    let dir = setup("html", "<html>maintenance</html>\n", 0);
    let (rc, stderr) = update(&dir);
    assert_eq!(rc, 1);
    assert!(stderr.contains("unexpected response"), "{stderr}");
    assert!(files(&dir).is_empty(), "{:?}", files(&dir));
}

#[test]
fn interrupted_download_leaves_nothing_behind() {
    use std::os::unix::process::{CommandExt, ExitStatusExt};
    for (sig, name) in [(libc::SIGINT, "int"), (libc::SIGTERM, "term")] {
        let dir = setup(&format!("signal-{name}"), "", 0);
        // A curl that has written part of the file and is still downloading.
        std::fs::write(
            dir.join("bin/curl"),
            format!(
                "#!/bin/sh\nwhile [ $# -gt 0 ]; do [ \"$1\" = -o ] && {{ shift; out=$1; }}; shift; done\n\
                 printf '{}MA-L,00' > \"$out\"\ntouch '{}'\nexec sleep 10\n",
                HEADER.trim_end(),
                dir.join("started").display()
            ),
        )
        .unwrap();
        std::fs::write(dir.join("out/oui.csv"), "old").unwrap();
        let mut child = Command::new("sh")
            .arg(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/scripts/update-oui.sh"
            ))
            .arg(dir.join("out/oui.csv"))
            .env(
                "PATH",
                format!(
                    "{}:{}",
                    dir.join("bin").display(),
                    std::env::var("PATH").unwrap_or_default()
                ),
            )
            .process_group(0)
            .spawn()
            .unwrap();
        while !dir.join("started").exists() {
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        // Like Ctrl-C in a terminal: the whole process group gets the signal.
        assert_eq!(unsafe { libc::kill(-(child.id() as i32), sig) }, 0);
        let status = child.wait().unwrap();
        assert_eq!(status.signal(), Some(sig), "{name}: {status}");
        assert_eq!(files(&dir), ["oui.csv"], "{name}");
        assert_eq!(
            std::fs::read_to_string(dir.join("out/oui.csv")).unwrap(),
            "old"
        );
    }
}

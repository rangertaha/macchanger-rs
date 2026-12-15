//! Tests for scripts/update-oui.sh with a fake curl, so nothing is downloaded.

use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;

const HEADER: &str = "Registry,Assignment,Organization Name,Organization Address\n";

/// A fresh directory with a fake `curl` that writes `body` to its -o path and exits `rc`.
/// A file `body-NAME` next to `body` is served instead for a URL ending in NAME
/// (oui.csv, mam.csv, oui36.csv).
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
            "#!/bin/sh\nwhile [ $# -gt 0 ]; do case $1 in -o) shift; out=$1;; -*) ;; *) url=$1;; esac; shift; done\n\
             body='{dir}/body'; [ -f \"$body-${{url##*/}}\" ] && body=\"$body-${{url##*/}}\"\n\
             echo \"$url\" >> '{dir}/urls'\n\
             cat \"$body\" > \"$out\"\nexit {rc}\n",
            dir = dir.display()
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
fn merges_the_three_registries() {
    let dir = setup("merge", "", 0);
    std::fs::write(
        dir.join("body-oui.csv"),
        format!("{HEADER}MA-L,70B3D5,IEEE RA,US\n"),
    )
    .unwrap();
    // No newline at the end: the next file's rows must still start on a line of their own.
    std::fs::write(
        dir.join("body-mam.csv"),
        format!("{HEADER}MA-M,70B3D51,Block M,DE"),
    )
    .unwrap();
    std::fs::write(
        dir.join("body-oui36.csv"),
        format!("{HEADER}MA-S,70B3D5123,Block S,FR\r\n"),
    )
    .unwrap();
    let (rc, stderr) = update(&dir);
    assert_eq!(rc, 0, "{stderr}");
    assert_eq!(files(&dir), ["oui.csv"]);
    assert_eq!(
        std::fs::read_to_string(dir.join("out/oui.csv")).unwrap(),
        format!(
            "{HEADER}MA-L,70B3D5,IEEE RA,US\nMA-M,70B3D51,Block M,DE\nMA-S,70B3D5123,Block S,FR\r\n"
        )
    );
    assert_eq!(
        std::fs::read_to_string(dir.join("urls")).unwrap(),
        "https://standards-oui.ieee.org/oui/oui.csv\n\
         https://standards-oui.ieee.org/oui28/mam.csv\n\
         https://standards-oui.ieee.org/oui36/oui36.csv\n"
    );
}

#[test]
fn a_bad_second_registry_keeps_the_old_file() {
    let dir = setup("bad-mam", &format!("{HEADER}MA-L,001B21,Intel,US\n"), 0);
    std::fs::write(dir.join("body-mam.csv"), "<html>maintenance</html>\n").unwrap();
    std::fs::write(dir.join("out/oui.csv"), "old").unwrap();
    let (rc, stderr) = update(&dir);
    assert_eq!(rc, 1);
    assert!(
        stderr.contains("unexpected response from https://standards-oui.ieee.org/oui28/mam.csv"),
        "{stderr}"
    );
    assert_eq!(files(&dir), ["oui.csv"]);
    assert_eq!(
        std::fs::read_to_string(dir.join("out/oui.csv")).unwrap(),
        "old"
    );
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
fn a_directory_as_output_is_refused() {
    let dir = setup("dir", &format!("{HEADER}MA-L,001B21,Intel,US\n"), 0);
    std::fs::create_dir(dir.join("out/oui.csv")).unwrap();
    let (rc, stderr) = update(&dir);
    assert_eq!(rc, 1);
    assert!(stderr.contains("is a directory"), "{stderr}");
    assert_eq!(files(&dir), ["oui.csv"]);
    assert_eq!(
        std::fs::read_dir(dir.join("out/oui.csv")).unwrap().count(),
        0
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

#[test]
fn compare_loads_an_oui_file_with_a_space_in_its_path() {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("compare space");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("bin")).unwrap();
    std::fs::write(
        dir.join("oui.csv"),
        format!("{HEADER}MA-L,ACDE48,Spacey Vendor,US\n"),
    )
    .unwrap();
    // A stand-in for macchanger, which may not be installed.
    let fake = dir.join("bin/macchanger");
    std::fs::write(
        &fake,
        "#!/bin/sh\ncase $1 in\n-s) printf 'Current MAC:   00:00:00:00:00:00 (unknown)\\nPermanent MAC: 00:00:00:00:00:00 (unknown)\\n';;\n\
         *) echo '0001 - ac:de:48 Spacey Vendor';;\nesac\n",
    )
    .unwrap();
    std::fs::set_permissions(&fake, std::fs::Permissions::from_mode(0o755)).unwrap();
    let o = Command::new("sh")
        .arg(concat!(env!("CARGO_MANIFEST_DIR"), "/scripts/compare.sh"))
        .arg("lo")
        .env("BIN", env!("CARGO_BIN_EXE_macchanger-rs"))
        .env("OUI_FILE", dir.join("oui.csv"))
        .env("KEYWORDS", "Spacey")
        .env(
            "PATH",
            format!(
                "{}:{}",
                dir.join("bin").display(),
                std::env::var("PATH").unwrap_or_default()
            ),
        )
        .output()
        .unwrap();
    let stdout = String::from_utf8_lossy(&o.stdout);
    assert!(o.status.success(), "{stdout}");
    assert!(!stdout.contains("failed"), "{stdout}");
    assert!(
        stdout.contains("macchanger-rs:     1  both:     1"),
        "{stdout}"
    );
}

#[test]
fn packaged_crate_has_the_scripts_the_tests_run() {
    let root = env!("CARGO_MANIFEST_DIR");
    let manifest = std::fs::read_to_string(format!("{root}/Cargo.toml")).unwrap();
    // One line in the repository, one entry per line in the packaged crate.
    let start = manifest
        .find("\ninclude = [")
        .expect("include list in Cargo.toml");
    let include = &manifest[start..start + manifest[start..].find(']').unwrap()];
    let tests = std::fs::read_to_string(format!("{root}/tests/scripts.rs")).unwrap();
    let marker = concat!("\"/scripts", "/");
    for (i, _) in tests.match_indices(marker) {
        let script = &tests[i + 1..];
        let script = &script[..script.find('"').unwrap()];
        assert!(
            include.contains(&format!("\"{script}\"")),
            "{script} isn't in the include list of Cargo.toml"
        );
    }
}

#[test]
fn a_relative_xdg_data_home_is_ignored() {
    let dir = setup("xdg", &format!("{HEADER}MA-L,001B21,Intel,US\n"), 0);
    let o = Command::new("sh")
        .arg(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/scripts/update-oui.sh"
        ))
        .current_dir(&dir)
        .env("HOME", dir.join("home"))
        .env("XDG_DATA_HOME", "rel")
        .env(
            "PATH",
            format!(
                "{}:{}",
                dir.join("bin").display(),
                std::env::var("PATH").unwrap_or_default()
            ),
        )
        .output()
        .unwrap();
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    assert!(
        dir.join("home/.local/share/macchanger-rs/oui.csv")
            .is_file()
    );
    assert!(!dir.join("rel").exists());
}

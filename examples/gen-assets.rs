//! Writes the man page and shell completions: cargo run --example gen-assets -- target/assets

use std::path::PathBuf;

use clap::CommandFactory;
use clap_complete::Shell;
use macchanger_rs::cli::Cli;

fn main() -> std::io::Result<()> {
    let out = PathBuf::from(
        std::env::args()
            .nth(1)
            .unwrap_or_else(|| "target/assets".into()),
    );
    let completions = out.join("completions");
    std::fs::create_dir_all(&completions)?;

    let mut cmd = Cli::command();
    let mut man = Vec::new();
    clap_mangen::Man::new(cmd.clone())
        .section("8")
        .render(&mut man)?;
    std::fs::write(out.join("macchanger-rs.8"), man)?;

    for shell in [Shell::Bash, Shell::Zsh, Shell::Fish] {
        clap_complete::generate_to(shell, &mut cmd, "macchanger-rs", &completions)?;
    }
    println!("wrote {}", out.display());
    Ok(())
}

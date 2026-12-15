use std::io::{self, Write};
use std::path::PathBuf;
use std::process::ExitCode;

use anyhow::{Context, Result, anyhow, bail};
use clap::Parser;
use serde::Serialize;

use macchanger_rs::cli::Cli;
use macchanger_rs::mac::MacAddr;
use macchanger_rs::netlink::{Link, Netlink};
use macchanger_rs::oui::{self, Kind, VendorTable};
use macchanger_rs::{apply, new_address, sys};

#[derive(Serialize)]
struct AddrJson<'a> {
    address: MacAddr,
    vendor: Option<&'a str>,
    local: bool,
}

#[derive(Serialize)]
struct ShowJson<'a> {
    interface: &'a str,
    index: i32,
    up: bool,
    kind: &'static str,
    current: Option<AddrJson<'a>>,
    permanent: Option<AddrJson<'a>>,
}

/// println! that returns write errors (a full disk, a closed terminal) instead of panicking.
macro_rules! out {
    ($($arg:tt)*) => {
        writeln!(io::stdout(), $($arg)*).context("can't write to stdout")?
    };
}

/// eprintln! that ignores write errors: with stderr full or closed there is nowhere
/// to report them, and the exit status still tells.
macro_rules! err {
    ($($arg:tt)*) => {
        let _ = writeln!(io::stderr(), $($arg)*);
    };
}

fn main() -> ExitCode {
    // Like other command line tools, end quietly when the reader of stdout goes away
    // (`macchanger-rs -l | head`). Rust ignores SIGPIPE by default.
    unsafe { libc::signal(libc::SIGPIPE, libc::SIG_DFL) };
    let cli = Cli::parse();
    match run(&cli) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            err!("error: {e:#}");
            ExitCode::FAILURE
        }
    }
}

fn run(cli: &Cli) -> Result<()> {
    if cli.bia && !cli.random {
        err!("warning: --bia only works with --random and is ignored");
    }
    let vendors = load_vendors(cli)?;

    if let Some(term) = &cli.list {
        let found = vendors.search(term);
        // MA-M and MA-S prefixes are longer than an OUI; keep the columns lined up.
        let width = found
            .iter()
            .map(|v| v.oui_string().len())
            .max()
            .unwrap_or(0);
        for v in &found {
            out!(
                "{:<width$}  {:<8}  {}",
                v.oui_string(),
                v.kind.as_str(),
                v.name
            );
        }
        err!(
            "{} of {} vendors ({})",
            found.len(),
            vendors.len(),
            vendors.source
        );
        return Ok(());
    }

    let name = cli.interface.as_deref().expect("clap requires interface");
    let mut nl = Netlink::open().context("can't open netlink socket")?;
    let link = nl.get_link(name).map_err(|e| link_error(name, e))?;
    let permanent = permanent_address(&link);
    let kind = sys::interface_kind(&link.name, link.link_type);

    let Some(change) = cli.change() else {
        return show(cli, &link, permanent, kind, &vendors);
    };

    let new = new_address(change, link.address, permanent, kind, &vendors, &mut || {
        sys::random_bytes().context("can't read random bytes")
    })?;

    if !cli.dry_run && !sys::has_net_admin() {
        bail!(
            "changing the MAC needs root or CAP_NET_ADMIN. Run with sudo, or grant the capability with \
             `sudo setcap cap_net_admin+ep <path to macchanger-rs>`. Use --dry-run to preview."
        );
    }

    out!("Current MAC:   {}", describe(link.address, &vendors));
    out!("Permanent MAC: {}", describe(permanent, &vendors));

    if Some(new) == link.address {
        out!(
            "New MAC:       {} (already set, nothing to do)",
            describe(Some(new), &vendors)
        );
        return Ok(());
    }

    if cli.dry_run {
        out!(
            "New MAC:       {} [dry run, not applied]",
            describe(Some(new), &vendors)
        );
        if link.is_up() {
            out!(
                "{} is up. If the driver refuses a live change it would be brought down and back up.",
                link.name
            );
        }
        if !sys::has_net_admin() {
            out!("Note: applying this needs root or CAP_NET_ADMIN.");
        }
        return Ok(());
    }

    // Ctrl-C or a SIGTERM while the link is down would leave it down. Hold them back
    // until apply has brought it up again, then stop.
    let deferred = sys::DeferSignals::new().context("can't block signals")?;
    let result = apply(&mut nl, &link, new, &mut io::stdout());
    if let Some(sig) = deferred.pending() {
        if let Err(e) = &result {
            err!("error: {e:#}");
        }
        err!(
            "error: interrupted by {}, stopped after the change of {} finished",
            sys::signal_name(sig),
            link.name
        );
        // Unblocking delivers the signal, which ends the process with its usual status.
        drop(deferred);
        std::process::exit(128 + sig);
    }
    drop(deferred);
    result?;

    let after = nl.get_link(name).map_err(|e| link_error(name, e))?;
    if after.address != Some(new) {
        bail!(
            "the kernel accepted the change but {} reports {}",
            name,
            after
                .address
                .map(|m| m.to_string())
                .unwrap_or("no address".into())
        );
    }
    out!("New MAC:       {}", describe(Some(new), &vendors));
    Ok(())
}

fn load_vendors(cli: &Cli) -> Result<VendorTable> {
    if let Some(path) = cli.oui_file() {
        return VendorTable::with_ieee_file(path);
    }
    let candidates = oui::user_path()
        .into_iter()
        .chain([PathBuf::from(oui::SYSTEM_PATH)]);
    for path in candidates {
        if path.is_file() {
            return VendorTable::with_ieee_file(&path);
        }
    }
    Ok(VendorTable::builtin())
}

fn permanent_address(link: &Link) -> Option<MacAddr> {
    sys::ethtool_perm_addr(&link.name)
        .ok()
        .flatten()
        .or(link.perm_address.filter(|m| !m.is_zero()))
}

fn show(
    cli: &Cli,
    link: &Link,
    permanent: Option<MacAddr>,
    kind: Kind,
    vendors: &VendorTable,
) -> Result<()> {
    if cli.json {
        let addr = |m: Option<MacAddr>| {
            m.map(|address| AddrJson {
                address,
                vendor: vendors.lookup(&address).map(|v| v.name.as_str()),
                local: address.is_local(),
            })
        };
        let out = ShowJson {
            interface: &link.name,
            index: link.index,
            up: link.is_up(),
            kind: iface_kind(kind),
            current: addr(link.address),
            permanent: addr(permanent),
        };
        out!("{}", serde_json::to_string_pretty(&out)?);
        return Ok(());
    }
    // The first two lines are the same as macchanger's, so scripts that read them by
    // position keep working.
    out!("Current MAC:   {}", describe(link.address, vendors));
    out!("Permanent MAC: {}", describe(permanent, vendors));
    let state = if link.is_up() { "up" } else { "down" };
    out!(
        "Interface:     {} (index {}, {}, {})",
        link.name,
        link.index,
        state,
        iface_kind(kind)
    );
    Ok(())
}

fn iface_kind(kind: Kind) -> &'static str {
    match kind {
        Kind::Any => "other",
        k => k.as_str(),
    }
}

fn describe(mac: Option<MacAddr>, vendors: &VendorTable) -> String {
    let Some(mac) = mac else {
        return "none".to_string();
    };
    let note = if mac.is_zero() {
        "no address"
    } else if mac.is_local() {
        "locally administered"
    } else {
        vendors
            .lookup(&mac)
            .map(|v| v.name.as_str())
            .unwrap_or("unknown")
    };
    format!("{mac} ({note})")
}

fn link_error(name: &str, e: io::Error) -> anyhow::Error {
    match e.raw_os_error() {
        Some(libc::ENODEV) => anyhow!("no such interface: {name}"),
        _ => anyhow!("can't read interface {name}: {e}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn link_errors() {
        let err = |code| link_error("eth9", io::Error::from_raw_os_error(code)).to_string();
        assert_eq!(err(libc::ENODEV), "no such interface: eth9");
        assert!(
            err(libc::EIO).starts_with("can't read interface eth9: "),
            "{}",
            err(libc::EIO)
        );
        let bad = io::Error::new(io::ErrorKind::InvalidData, "bad RTM_NEWLINK reply");
        assert_eq!(
            link_error("eth9", bad).to_string(),
            "can't read interface eth9: bad RTM_NEWLINK reply"
        );
    }

    #[test]
    fn describe_notes() {
        let t = VendorTable::builtin();
        let d = |s: &str| describe(Some(s.parse().unwrap()), &t);
        assert_eq!(describe(None, &t), "none");
        assert_eq!(d("00:00:00:00:00:00"), "00:00:00:00:00:00 (no address)");
        assert_eq!(
            d("02:50:56:00:00:01"),
            "02:50:56:00:00:01 (locally administered)"
        );
        assert_eq!(d("00:50:56:00:00:01"), "00:50:56:00:00:01 (VMware, Inc.)");
        assert_eq!(d("00:00:01:00:00:01"), "00:00:01:00:00:01 (unknown)");
        // A multicast address has no vendor, even with a known OUI.
        assert_eq!(d("01:50:56:00:00:01"), "01:50:56:00:00:01 (unknown)");
    }

    #[test]
    fn interface_kinds() {
        assert_eq!(iface_kind(Kind::Any), "other");
        assert_eq!(iface_kind(Kind::Wired), "wired");
        assert_eq!(iface_kind(Kind::Wireless), "wireless");
    }
}

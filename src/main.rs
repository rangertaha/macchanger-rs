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
use macchanger_rs::{new_address, sys};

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

fn main() -> ExitCode {
    // Like other command line tools, end quietly when the reader of stdout goes away
    // (`macchanger-rs -l | head`). Rust ignores SIGPIPE by default.
    unsafe { libc::signal(libc::SIGPIPE, libc::SIG_DFL) };
    let cli = Cli::parse();
    match run(&cli) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("error: {e:#}");
            ExitCode::FAILURE
        }
    }
}

fn run(cli: &Cli) -> Result<()> {
    let vendors = load_vendors(cli)?;

    if let Some(term) = &cli.list {
        let found = vendors.search(term);
        for v in &found {
            out!("{}  {:<8}  {}", v.oui_string(), v.kind.as_str(), v.name);
        }
        eprintln!(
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

    apply(&mut nl, &link, new)?;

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
    if let Some(path) = &cli.oui_file {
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

/// Sets the address, taking the link down first only if the driver refuses a live change.
fn apply(nl: &mut Netlink, link: &Link, new: MacAddr) -> Result<()> {
    match nl.set_address(link.index, new) {
        Ok(()) => return Ok(()),
        Err(e) if e.raw_os_error() == Some(libc::EBUSY) && link.is_up() => {}
        Err(e) => return Err(set_error(&link.name, e)),
    }

    out!("{} refused a live change, bringing it down", link.name);
    nl.set_up(link.index, false)
        .map_err(|e| set_error(&link.name, e))
        .context("can't bring the link down")?;
    let result = nl
        .set_address(link.index, new)
        .map_err(|e| set_error(&link.name, e));
    let up = nl.set_up(link.index, true);
    match &up {
        Ok(()) => out!("{} is back up", link.name),
        Err(e) => eprintln!("warning: can't bring {} back up: {e}", link.name),
    }
    result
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
    let state = if link.is_up() { "up" } else { "down" };
    out!(
        "Interface:     {} (index {}, {}, {})",
        link.name,
        link.index,
        state,
        iface_kind(kind)
    );
    out!("Current MAC:   {}", describe(link.address, vendors));
    out!("Permanent MAC: {}", describe(permanent, vendors));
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
            .unwrap_or("unknown vendor")
    };
    format!("{mac} ({note})")
}

fn link_error(name: &str, e: io::Error) -> anyhow::Error {
    match e.raw_os_error() {
        Some(libc::ENODEV) => anyhow!("no such interface: {name}"),
        _ => anyhow!("can't read interface {name}: {e}"),
    }
}

fn set_error(name: &str, e: io::Error) -> anyhow::Error {
    match e.raw_os_error() {
        Some(libc::EPERM) | Some(libc::EACCES) => {
            anyhow!("permission denied on {name}: needs root or CAP_NET_ADMIN")
        }
        Some(libc::EOPNOTSUPP) => anyhow!("the driver for {name} doesn't support changing the MAC"),
        Some(libc::EADDRNOTAVAIL) => anyhow!("{name} rejected the address"),
        _ => anyhow!("can't change the MAC of {name}: {e}"),
    }
}

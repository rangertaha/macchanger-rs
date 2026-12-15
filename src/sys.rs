use std::io;
use std::path::Path;

use crate::mac::MacAddr;
use crate::oui::Kind;

const SIOCETHTOOL: libc::c_ulong = 0x8946;
const ETHTOOL_GPERMADDR: u32 = 0x20;
const CAP_NET_ADMIN: u32 = 12;
const ARPHRD_ETHER: u16 = 1;

#[repr(C)]
struct PermAddr {
    cmd: u32,
    size: u32,
    data: [u8; 32],
}

#[repr(C)]
struct IfReq {
    name: [libc::c_char; libc::IFNAMSIZ],
    data: *mut libc::c_void,
    _pad: [u8; 24],
}

/// Reads the permanent (burned-in) address with the ETHTOOL_GPERMADDR ioctl.
/// Returns Ok(None) when the driver reports no address or an all zero one.
pub fn ethtool_perm_addr(ifname: &str) -> io::Result<Option<MacAddr>> {
    if ifname.len() >= libc::IFNAMSIZ {
        return Err(io::Error::from_raw_os_error(libc::ENODEV));
    }
    let mut perm = PermAddr {
        cmd: ETHTOOL_GPERMADDR,
        size: 32,
        data: [0; 32],
    };
    let mut ifr = IfReq {
        name: [0; libc::IFNAMSIZ],
        data: (&mut perm as *mut PermAddr).cast(),
        _pad: [0; 24],
    };
    for (dst, src) in ifr.name.iter_mut().zip(ifname.bytes()) {
        *dst = src as libc::c_char;
    }
    let fd = unsafe { libc::socket(libc::AF_INET, libc::SOCK_DGRAM | libc::SOCK_CLOEXEC, 0) };
    if fd < 0 {
        return Err(io::Error::last_os_error());
    }
    let rc = unsafe { libc::ioctl(fd, SIOCETHTOOL as _, &mut ifr) };
    let err = io::Error::last_os_error();
    unsafe { libc::close(fd) };
    if rc < 0 {
        return Err(err);
    }
    let len = (perm.size as usize).min(perm.data.len());
    Ok(MacAddr::from_slice(&perm.data[..len]).filter(|m| !m.is_zero()))
}

/// True when running as root or with CAP_NET_ADMIN in the effective set.
pub fn has_net_admin() -> bool {
    if unsafe { libc::geteuid() } == 0 {
        return true;
    }
    std::fs::read_to_string("/proc/self/status")
        .ok()
        .and_then(|s| cap_eff(&s))
        .is_some_and(|caps| caps & (1 << CAP_NET_ADMIN) != 0)
}

fn cap_eff(status: &str) -> Option<u64> {
    let line = status.lines().find(|l| l.starts_with("CapEff:"))?;
    u64::from_str_radix(line["CapEff:".len()..].trim(), 16).ok()
}

/// Guesses whether an interface is wired or wireless from sysfs.
pub fn interface_kind(ifname: &str, link_type: u16) -> Kind {
    let base = Path::new("/sys/class/net").join(ifname);
    if base.join("wireless").exists() || base.join("phy80211").exists() {
        Kind::Wireless
    } else if link_type == ARPHRD_ETHER {
        Kind::Wired
    } else {
        Kind::Any
    }
}

/// Signals that end the process by default, held back while a link may be down.
const DEFERRED: [libc::c_int; 4] = [libc::SIGHUP, libc::SIGINT, libc::SIGQUIT, libc::SIGTERM];

/// Blocks SIGHUP, SIGINT, SIGQUIT, SIGTERM, SIGTSTP and SIGPIPE until dropped, so a
/// link that was taken down is always brought back up before the process ends or
/// stops. Dropping it unblocks them, and a signal that came in meanwhile then takes
/// effect. A blocked SIGPIPE makes a write to a closed pipe fail with EPIPE instead.
pub struct DeferSignals {
    old: libc::sigset_t,
}

impl DeferSignals {
    pub fn new() -> io::Result<Self> {
        unsafe {
            let mut set: libc::sigset_t = std::mem::zeroed();
            libc::sigemptyset(&mut set);
            for sig in DEFERRED.into_iter().chain([libc::SIGTSTP, libc::SIGPIPE]) {
                libc::sigaddset(&mut set, sig);
            }
            let mut old: libc::sigset_t = std::mem::zeroed();
            let rc = libc::pthread_sigmask(libc::SIG_BLOCK, &set, &mut old);
            if rc != 0 {
                return Err(io::Error::from_raw_os_error(rc));
            }
            Ok(DeferSignals { old })
        }
    }

    /// The first held back signal that will end the process once unblocked: one that
    /// arrived, wasn't blocked before and isn't ignored.
    pub fn pending(&self) -> Option<libc::c_int> {
        unsafe {
            let mut set: libc::sigset_t = std::mem::zeroed();
            if libc::sigpending(&mut set) != 0 {
                return None;
            }
            DEFERRED.into_iter().find(|&sig| {
                let mut act: libc::sigaction = std::mem::zeroed();
                libc::sigismember(&set, sig) == 1
                    && libc::sigismember(&self.old, sig) == 0
                    && libc::sigaction(sig, std::ptr::null(), &mut act) == 0
                    && act.sa_sigaction == libc::SIG_DFL
            })
        }
    }
}

impl Drop for DeferSignals {
    fn drop(&mut self) {
        unsafe { libc::pthread_sigmask(libc::SIG_SETMASK, &self.old, std::ptr::null_mut()) };
    }
}

pub fn signal_name(sig: libc::c_int) -> String {
    match sig {
        libc::SIGHUP => "SIGHUP".into(),
        libc::SIGINT => "SIGINT".into(),
        libc::SIGQUIT => "SIGQUIT".into(),
        libc::SIGTERM => "SIGTERM".into(),
        n => format!("signal {n}"),
    }
}

pub fn random_bytes() -> io::Result<[u8; 6]> {
    let mut buf = [0u8; 6];
    let mut filled = 0;
    while filled < buf.len() {
        let n =
            unsafe { libc::getrandom(buf[filled..].as_mut_ptr().cast(), buf.len() - filled, 0) };
        if n < 0 {
            let err = io::Error::last_os_error();
            if err.kind() == io::ErrorKind::Interrupted {
                continue;
            }
            return Err(err);
        }
        filled += n as usize;
    }
    Ok(buf)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_cap_eff() {
        let status = "Name:\tx\nCapInh:\t0000000000000000\nCapEff:\t0000000000001000\n";
        assert_eq!(cap_eff(status), Some(1 << CAP_NET_ADMIN));
        assert_eq!(cap_eff("Name:\tx\n"), None);
    }

    #[test]
    fn random_bytes_vary() {
        let a = random_bytes().unwrap();
        let b = random_bytes().unwrap();
        assert_ne!(a, b);
    }

    #[test]
    fn perm_addr_of_missing_interfaces() {
        let err = ethtool_perm_addr("nosuchif0").unwrap_err();
        assert_eq!(err.raw_os_error(), Some(libc::ENODEV));
        // Too long for an ifreq, refused before the ioctl.
        let err = ethtool_perm_addr("0123456789abcdef").unwrap_err();
        assert_eq!(err.raw_os_error(), Some(libc::ENODEV));
    }

    #[test]
    fn loopback_has_no_perm_addr() {
        // lo answers with an all-zero address, which counts as none.
        assert_eq!(ethtool_perm_addr("lo").unwrap(), None);
    }

    #[test]
    fn cap_eff_without_net_admin() {
        let status = "CapEff:\t00000000a80425fb\n";
        assert_eq!(cap_eff(status).map(|c| c & (1 << CAP_NET_ADMIN)), Some(0));
        assert_eq!(cap_eff("CapEff:\tnot-hex\n"), None);
    }

    #[test]
    fn non_ethernet_without_sysfs_is_other() {
        assert_eq!(interface_kind("nosuchif0", 772), Kind::Any);
        assert_eq!(interface_kind("nosuchif0", ARPHRD_ETHER), Kind::Wired);
    }

    /// Sends `sig` to this thread only, so other tests running in parallel don't see it.
    fn signal_this_thread(sig: libc::c_int) {
        assert_eq!(unsafe { libc::pthread_kill(libc::pthread_self(), sig) }, 0);
    }

    /// Takes a pending, blocked `sig` off this thread so it is never delivered.
    fn consume(sig: libc::c_int) {
        unsafe {
            let mut set: libc::sigset_t = std::mem::zeroed();
            libc::sigemptyset(&mut set);
            libc::sigaddset(&mut set, sig);
            let mut got = 0;
            assert_eq!(libc::sigwait(&set, &mut got), 0);
            assert_eq!(got, sig);
        }
    }

    fn blocked(sig: libc::c_int) -> bool {
        unsafe {
            let mut cur: libc::sigset_t = std::mem::zeroed();
            libc::pthread_sigmask(libc::SIG_SETMASK, std::ptr::null(), &mut cur);
            libc::sigismember(&cur, sig) == 1
        }
    }

    #[test]
    fn deferred_signals_are_held_and_reported() {
        assert!(!blocked(libc::SIGTERM));
        let deferred = DeferSignals::new().unwrap();
        for sig in [
            libc::SIGHUP,
            libc::SIGINT,
            libc::SIGQUIT,
            libc::SIGTERM,
            libc::SIGTSTP,
            libc::SIGPIPE,
        ] {
            assert!(blocked(sig), "{sig}");
        }
        assert_eq!(deferred.pending(), None);
        signal_this_thread(libc::SIGTERM);
        signal_this_thread(libc::SIGINT);
        // The one delivered first once unblocked: the lowest number.
        assert_eq!(deferred.pending(), Some(libc::SIGINT));
        consume(libc::SIGINT);
        assert_eq!(deferred.pending(), Some(libc::SIGTERM));
        consume(libc::SIGTERM);
        assert_eq!(deferred.pending(), None);
        drop(deferred);
        assert!(!blocked(libc::SIGTERM) && !blocked(libc::SIGTSTP) && !blocked(libc::SIGPIPE));
    }

    #[test]
    fn signals_blocked_before_stay_blocked_and_unreported() {
        unsafe {
            let mut set: libc::sigset_t = std::mem::zeroed();
            libc::sigemptyset(&mut set);
            libc::sigaddset(&mut set, libc::SIGQUIT);
            libc::pthread_sigmask(libc::SIG_BLOCK, &set, std::ptr::null_mut());
        }
        let deferred = DeferSignals::new().unwrap();
        signal_this_thread(libc::SIGQUIT);
        // It wouldn't end the process when unblocked, since it stays blocked.
        assert_eq!(deferred.pending(), None);
        drop(deferred);
        assert!(blocked(libc::SIGQUIT));
        consume(libc::SIGQUIT);
    }

    #[test]
    fn signal_names() {
        assert_eq!(signal_name(libc::SIGINT), "SIGINT");
        assert_eq!(signal_name(libc::SIGTERM), "SIGTERM");
        assert_eq!(signal_name(libc::SIGHUP), "SIGHUP");
        assert_eq!(signal_name(libc::SIGQUIT), "SIGQUIT");
        assert_eq!(
            signal_name(libc::SIGUSR1),
            format!("signal {}", libc::SIGUSR1)
        );
    }

    #[test]
    fn ifreq_is_large_enough() {
        assert!(std::mem::size_of::<IfReq>() >= 40);
    }
}

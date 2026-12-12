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

    #[test]
    fn ifreq_is_large_enough() {
        assert!(std::mem::size_of::<IfReq>() >= 40);
    }
}

pub mod cli;
pub mod mac;
pub mod netlink;
pub mod oui;
pub mod sys;

use std::io::{self, Write};

use anyhow::{Context, Result, anyhow, bail};

use mac::MacAddr;
use netlink::{Link, Netlink};
use oui::{Kind, VendorTable};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Change {
    Random { bia: bool },
    Ending,
    Another,
    AnyVendor,
    Permanent,
    Set(MacAddr),
}

/// Picks the new address. `rand` is called for fresh random bytes so callers can
/// retry until the result differs from the current address.
pub fn new_address(
    change: Change,
    current: Option<MacAddr>,
    permanent: Option<MacAddr>,
    kind: Kind,
    vendors: &VendorTable,
    rand: &mut dyn FnMut() -> Result<[u8; 6]>,
) -> Result<MacAddr> {
    let fixed = match change {
        Change::Permanent => match permanent {
            Some(p) => Some(p),
            None => bail!("no permanent address is known for this interface"),
        },
        Change::Set(m) => Some(m),
        _ => None,
    };
    if let Some(m) = fixed {
        return Ok(m.validate()?);
    }

    let mut pool = match change {
        Change::Another => vendors.of_kind(kind),
        Change::AnyVendor => vendors.of_kind(Kind::Any),
        _ => Vec::new(),
    };
    // A few old registry entries have the multicast or locally administered bit set.
    pool.retain(|v| v.oui[0] & 0b11 == 0);
    if matches!(change, Change::Another | Change::AnyVendor) && pool.is_empty() {
        bail!("no vendors to pick from");
    }

    for _ in 0..32 {
        let r = rand()?;
        let m = match change {
            Change::Random { bia } => mac::random(r, bia),
            Change::Ending => match current {
                // An address in an MA-M or MA-S block keeps the whole block prefix.
                Some(cur) => mac::keep_prefix(cur, vendors.lookup(&cur).map_or(24, |v| v.bits), r),
                None => bail!("interface has no current address to keep the vendor from"),
            },
            Change::Another | Change::AnyVendor => {
                let pick = u32::from_le_bytes([r[0], r[1], r[2], 0]) as usize % pool.len();
                mac::with_vendor(pool[pick].oui, r)
            }
            Change::Permanent | Change::Set(_) => unreachable!(),
        };
        if Some(m) != current && m.validate().is_ok() {
            return Ok(m);
        }
    }
    bail!("couldn't generate an address different from the current one")
}

/// The two link changes `apply` needs, so the down/up handling can be tested without a kernel.
pub trait LinkControl {
    fn set_address(&mut self, index: i32, mac: MacAddr) -> io::Result<()>;
    fn set_up(&mut self, index: i32, up: bool) -> io::Result<()>;
}

impl LinkControl for Netlink {
    fn set_address(&mut self, index: i32, mac: MacAddr) -> io::Result<()> {
        Netlink::set_address(self, index, mac)
    }

    fn set_up(&mut self, index: i32, up: bool) -> io::Result<()> {
        Netlink::set_up(self, index, up)
    }
}

/// Sets the address, taking the link down first only if the driver refuses a live change.
pub fn apply(
    nl: &mut dyn LinkControl,
    link: &Link,
    new: MacAddr,
    out: &mut dyn Write,
) -> Result<()> {
    match nl.set_address(link.index, new) {
        Ok(()) => return Ok(()),
        Err(e) if e.raw_os_error() == Some(libc::EBUSY) && link.is_up() => {}
        Err(e) => return Err(set_error(&link.name, e)),
    }

    writeln!(out, "{} refused a live change, bringing it down", link.name)
        .context("can't write to stdout")?;
    nl.set_up(link.index, false)
        .map_err(|e| set_error(&link.name, e))
        .context("can't bring the link down")?;
    let result = nl
        .set_address(link.index, new)
        .map_err(|e| set_error(&link.name, e));
    // Bring the link back up whether or not the change worked, and fail if it stays down.
    match (result, nl.set_up(link.index, true)) {
        (result, Ok(())) => {
            writeln!(out, "{} is back up", link.name).context("can't write to stdout")?;
            result
        }
        (Ok(()), Err(e)) => restore(nl, link, new, e, out),
        (Err(set), Err(e)) => Err(set.context(format!(
            "{} was left down, it can't be brought back up: {e}",
            link.name
        ))),
    }
}

/// The new address is set but the link won't come back up with it. Puts the old
/// address back and tries again, so a failed change doesn't leave the link down.
fn restore(
    nl: &mut dyn LinkControl,
    link: &Link,
    new: MacAddr,
    up_err: io::Error,
    out: &mut dyn Write,
) -> Result<()> {
    let name = &link.name;
    let Some(old) = link.address else {
        bail!("the MAC was changed, but {name} can't be brought back up: {up_err}");
    };
    // The link is down here, so a failed write mustn't stop the restore.
    let _ = writeln!(
        out,
        "{name} can't be brought back up with {new}, restoring {old}"
    );
    if let Err(e) = nl.set_address(link.index, old) {
        bail!(
            "{name} was left down with {new}: it can't be brought back up ({up_err}) \
             and {old} can't be restored ({e})"
        );
    }
    if let Err(e) = nl.set_up(link.index, true) {
        bail!("{old} was restored, but {name} still can't be brought back up: {e}");
    }
    let _ = writeln!(out, "{name} is back up with {old}");
    bail!("{name} can't be brought back up with {new} ({up_err}), so {old} was restored")
}

pub fn set_error(name: &str, e: io::Error) -> anyhow::Error {
    match e.raw_os_error() {
        Some(libc::EPERM) | Some(libc::EACCES) => {
            anyhow!("permission denied on {name}: needs root or CAP_NET_ADMIN")
        }
        Some(libc::EOPNOTSUPP) => anyhow!("the driver for {name} doesn't support changing the MAC"),
        Some(libc::EADDRNOTAVAIL) => anyhow!("{name} rejected the address"),
        _ => anyhow!("can't change the MAC of {name}: {e}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn counter() -> impl FnMut() -> Result<[u8; 6]> {
        let mut n = 0u8;
        move || {
            n = n.wrapping_add(1);
            Ok([n, n.wrapping_mul(3), 7, n, 0x10, n.wrapping_add(1)])
        }
    }

    fn mac(s: &str) -> MacAddr {
        s.parse().unwrap()
    }

    #[test]
    fn random_differs_from_current() {
        let t = VendorTable::builtin();
        let mut always_same = || Ok([0x02, 0, 0, 0, 0, 1]);
        let cur = Some(mac("02:00:00:00:00:01"));
        let err = new_address(
            Change::Random { bia: false },
            cur,
            None,
            Kind::Any,
            &t,
            &mut always_same,
        );
        assert!(err.is_err());
        let m = new_address(
            Change::Random { bia: false },
            cur,
            None,
            Kind::Any,
            &t,
            &mut counter(),
        )
        .unwrap();
        assert_ne!(Some(m), cur);
        assert!(m.is_local() && !m.is_multicast());
    }

    #[test]
    fn ending_keeps_vendor() {
        let t = VendorTable::builtin();
        let cur = mac("00:1b:21:11:22:33");
        let m = new_address(
            Change::Ending,
            Some(cur),
            None,
            Kind::Wired,
            &t,
            &mut counter(),
        )
        .unwrap();
        assert_eq!(m.oui(), cur.oui());
        assert_ne!(m, cur);
    }

    #[test]
    fn ending_keeps_an_ma_m_or_ma_s_block() {
        let csv = "Registry,Assignment,Organization Name,Organization Address\n\
MA-L,70B3D5,IEEE Registration Authority,US\n\
MA-M,70B3D52,Block M Ltd,DE\n\
MA-S,70B3D5123,Block S Inc,FR\n";
        let t = VendorTable::with_ieee_text(csv, "test").unwrap();
        for (cur, name) in [
            ("70:b3:d5:12:34:56", "Block S Inc"),
            ("70:b3:d5:2f:00:01", "Block M Ltd"),
        ] {
            for i in 0..=255u8 {
                let mut rng = move || Ok([i, i, i, i, i.wrapping_mul(7), !i]);
                let m = new_address(
                    Change::Ending,
                    Some(mac(cur)),
                    None,
                    Kind::Any,
                    &t,
                    &mut rng,
                )
                .unwrap();
                assert_eq!(
                    t.lookup(&m).map(|v| v.name.as_str()),
                    Some(name),
                    "{cur} -> {m}"
                );
            }
        }
    }

    #[test]
    fn another_uses_matching_kind() {
        let t = VendorTable::builtin();
        let mut rng = counter();
        for _ in 0..50 {
            let m = new_address(Change::Another, None, None, Kind::Wireless, &t, &mut rng).unwrap();
            let v = t.lookup(&m).expect("vendor from table");
            assert_ne!(v.kind, Kind::Wired);
        }
    }

    #[test]
    fn any_vendor_is_from_table() {
        let t = VendorTable::builtin();
        let m = new_address(
            Change::AnyVendor,
            None,
            None,
            Kind::Wired,
            &t,
            &mut counter(),
        )
        .unwrap();
        assert!(t.lookup(&m).is_some());
        assert!(!m.is_local());
    }

    #[test]
    fn vendor_modes_skip_locally_administered_ouis() {
        // Some old MA-L assignments (DEC's AA:00:00, 3Com's 02:60:8C) have the
        // locally administered bit set and don't look like a vendor address.
        let csv = "Registry,Assignment,Organization Name,Organization Address\n\
MA-L,AA0000,DIGITAL EQUIPMENT CORPORATION,US\n\
MA-L,02608C,3COM,US\n";
        let t = VendorTable::with_ieee_text(csv, "test").unwrap();
        for change in [Change::Another, Change::AnyVendor] {
            for i in 0..1024u16 {
                let [lo, hi] = i.to_le_bytes();
                let mut rng = move || Ok([lo, hi, 0, 1, 2, 3]);
                let m = new_address(change, None, None, Kind::Any, &t, &mut rng).unwrap();
                assert!(!m.is_local(), "{change:?} picked {m}");
                assert!(t.lookup(&m).is_some(), "{m}");
            }
        }
    }

    #[test]
    fn vendor_pick_reaches_every_vendor() {
        // The pick must not depend on byte order: with native order on a big endian
        // machine the low byte is always 0 and most of the pool is never picked.
        let csv = "Registry,Assignment,Organization Name,Organization Address\n\
MA-L,ACDE48,One,US\nMA-L,AC0001,Two,US\nMA-L,AC0002,Three,US\n";
        let t = VendorTable::with_ieee_text(csv, "test").unwrap();
        let pool = t.of_kind(Kind::Any).len();
        let mut seen = std::collections::HashSet::new();
        for i in 0..pool as u8 {
            let mut rng = move || Ok([i, 0, 0, 1, 2, 3]);
            let m = new_address(Change::AnyVendor, None, None, Kind::Any, &t, &mut rng).unwrap();
            seen.insert(m.oui());
        }
        assert_eq!(seen.len(), pool);
    }

    #[test]
    fn permanent_needs_known_address() {
        let t = VendorTable::builtin();
        assert!(new_address(Change::Permanent, None, None, Kind::Any, &t, &mut counter()).is_err());
        let p = mac("00:1b:21:01:02:03");
        let m = new_address(
            Change::Permanent,
            None,
            Some(p),
            Kind::Any,
            &t,
            &mut counter(),
        )
        .unwrap();
        assert_eq!(m, p);
    }

    #[test]
    fn set_refuses_multicast() {
        let t = VendorTable::builtin();
        let mc = mac("33:33:00:00:00:01");
        assert!(new_address(Change::Set(mc), None, None, Kind::Any, &t, &mut counter()).is_err());
        let ok = mac("02:11:22:33:44:55");
        assert_eq!(
            new_address(Change::Set(ok), None, None, Kind::Any, &t, &mut counter()).unwrap(),
            ok
        );
    }

    /// Scripted link: each call takes the next result, and calls are recorded.
    struct FakeLink {
        results: Vec<io::Result<()>>,
        calls: Vec<String>,
    }

    impl FakeLink {
        fn new(results: Vec<Option<i32>>) -> Self {
            FakeLink {
                results: results
                    .into_iter()
                    .rev()
                    .map(|r| r.map_or(Ok(()), |e| Err(io::Error::from_raw_os_error(e))))
                    .collect(),
                calls: Vec::new(),
            }
        }

        fn next(&mut self, call: String) -> io::Result<()> {
            self.calls.push(call);
            self.results.pop().expect("unexpected call")
        }
    }

    impl LinkControl for FakeLink {
        fn set_address(&mut self, index: i32, mac: MacAddr) -> io::Result<()> {
            self.next(format!("address {index} {mac}"))
        }

        fn set_up(&mut self, index: i32, up: bool) -> io::Result<()> {
            self.next(format!("{} {index}", if up { "up" } else { "down" }))
        }
    }

    fn link(up: bool) -> Link {
        Link {
            index: 4,
            name: "eth9".into(),
            link_type: 1,
            flags: u32::from(up),
            address: Some(mac("00:1b:21:01:02:03")),
            perm_address: None,
        }
    }

    const NEW: &str = "02:00:00:00:00:01";

    fn run_apply(up: bool, results: Vec<Option<i32>>) -> (Result<()>, Vec<String>, String) {
        let mut fake = FakeLink::new(results);
        let mut out = Vec::new();
        let r = apply(&mut fake, &link(up), mac(NEW), &mut out);
        assert!(fake.results.is_empty(), "results left over");
        (r, fake.calls, String::from_utf8(out).unwrap())
    }

    #[test]
    fn apply_live_change() {
        let (r, calls, out) = run_apply(true, vec![None]);
        r.unwrap();
        assert_eq!(calls, [format!("address 4 {NEW}")]);
        assert!(out.is_empty());
    }

    #[test]
    fn apply_busy_link_goes_down_and_back_up() {
        let (r, calls, out) = run_apply(true, vec![Some(libc::EBUSY), None, None, None]);
        r.unwrap();
        assert_eq!(
            calls,
            [
                format!("address 4 {NEW}"),
                "down 4".into(),
                format!("address 4 {NEW}"),
                "up 4".into()
            ]
        );
        assert_eq!(
            out,
            "eth9 refused a live change, bringing it down\neth9 is back up\n"
        );
    }

    #[test]
    fn apply_failure_while_down_still_brings_link_up() {
        let (r, calls, _) = run_apply(
            true,
            vec![Some(libc::EBUSY), None, Some(libc::EADDRNOTAVAIL), None],
        );
        assert_eq!(r.unwrap_err().to_string(), "eth9 rejected the address");
        assert_eq!(calls.last().unwrap(), "up 4");
    }

    const OLD: &str = "00:1b:21:01:02:03";

    #[test]
    fn apply_restores_the_old_address_when_the_link_wont_come_up() {
        let (r, calls, out) = run_apply(
            true,
            vec![Some(libc::EBUSY), None, None, Some(libc::EIO), None, None],
        );
        assert_eq!(
            format!("{:#}", r.unwrap_err()),
            format!(
                "eth9 can't be brought back up with {NEW} (Input/output error (os error 5)), \
                 so {OLD} was restored"
            )
        );
        assert_eq!(
            calls,
            [
                format!("address 4 {NEW}"),
                "down 4".into(),
                format!("address 4 {NEW}"),
                "up 4".into(),
                format!("address 4 {OLD}"),
                "up 4".into(),
            ]
        );
        assert_eq!(
            out,
            format!(
                "eth9 refused a live change, bringing it down\n\
                 eth9 can't be brought back up with {NEW}, restoring {OLD}\n\
                 eth9 is back up with {OLD}\n"
            )
        );
    }

    /// Takes `lines` lines, then fails like a pipe whose reader went away.
    struct FailingOut {
        lines: usize,
    }

    impl Write for FailingOut {
        fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
            if self.lines == 0 {
                return Err(io::Error::from_raw_os_error(libc::EPIPE));
            }
            self.lines -= buf.iter().filter(|&&b| b == b'\n').count();
            Ok(buf.len())
        }

        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    #[test]
    fn apply_restores_even_when_stdout_fails() {
        let mut fake = FakeLink::new(vec![
            Some(libc::EBUSY),
            None,
            None,
            Some(libc::EIO),
            None,
            None,
        ]);
        let mut out = FailingOut { lines: 1 };
        let err = format!(
            "{:#}",
            apply(&mut fake, &link(true), mac(NEW), &mut out).unwrap_err()
        );
        assert!(err.ends_with(&format!("so {OLD} was restored")), "{err}");
        assert_eq!(
            fake.calls[4..],
            [format!("address 4 {OLD}"), "up 4".to_string()]
        );
        assert!(fake.results.is_empty());
    }

    #[test]
    fn apply_reports_a_link_that_stays_down_after_the_restore() {
        let (r, calls, out) = run_apply(
            true,
            vec![
                Some(libc::EBUSY),
                None,
                None,
                Some(libc::EIO),
                None,
                Some(libc::EIO),
            ],
        );
        let err = format!("{:#}", r.unwrap_err());
        assert!(
            err.starts_with(&format!(
                "{OLD} was restored, but eth9 still can't be brought back up: "
            )),
            "{err}"
        );
        assert_eq!(calls.len(), 6);
        assert!(!out.contains("is back up"), "{out}");
    }

    #[test]
    fn apply_reports_a_failed_restore() {
        let (r, calls, out) = run_apply(
            true,
            vec![
                Some(libc::EBUSY),
                None,
                None,
                Some(libc::EIO),
                Some(libc::EINVAL),
            ],
        );
        let err = format!("{:#}", r.unwrap_err());
        assert!(
            err.starts_with(&format!(
                "eth9 was left down with {NEW}: it can't be brought back up ("
            )),
            "{err}"
        );
        assert!(
            err.contains(&format!("and {OLD} can't be restored (")),
            "{err}"
        );
        // No second up after a failed restore: the link would come up with the new address.
        assert_eq!(calls.last().unwrap(), &format!("address 4 {OLD}"));
        assert!(!out.contains("is back up"), "{out}");
    }

    #[test]
    fn apply_without_an_old_address_has_nothing_to_restore() {
        let mut fake = FakeLink::new(vec![Some(libc::EBUSY), None, None, Some(libc::EIO)]);
        let mut out = Vec::new();
        let mut l = link(true);
        l.address = None;
        let err = format!(
            "{:#}",
            apply(&mut fake, &l, mac(NEW), &mut out).unwrap_err()
        );
        assert!(
            err.starts_with("the MAC was changed, but eth9 can't be brought back up: "),
            "{err}"
        );
        assert!(fake.results.is_empty());
        assert_eq!(fake.calls.len(), 4);
    }

    #[test]
    fn ending_needs_a_current_address() {
        let t = VendorTable::builtin();
        let err = new_address(Change::Ending, None, None, Kind::Any, &t, &mut counter());
        assert_eq!(
            err.unwrap_err().to_string(),
            "interface has no current address to keep the vendor from"
        );
    }

    #[test]
    fn set_errors_name_the_cause() {
        let msg = |code| set_error("eth9", io::Error::from_raw_os_error(code)).to_string();
        let denied = "permission denied on eth9: needs root or CAP_NET_ADMIN";
        assert_eq!(msg(libc::EPERM), denied);
        assert_eq!(msg(libc::EACCES), denied);
        assert_eq!(
            msg(libc::EOPNOTSUPP),
            "the driver for eth9 doesn't support changing the MAC"
        );
        assert_eq!(msg(libc::EADDRNOTAVAIL), "eth9 rejected the address");
        assert!(msg(libc::EINVAL).starts_with("can't change the MAC of eth9: "));
    }

    #[test]
    fn apply_stops_when_the_link_cant_be_taken_down() {
        let (r, calls, out) = run_apply(true, vec![Some(libc::EBUSY), Some(libc::EPERM)]);
        let err = format!("{:#}", r.unwrap_err());
        assert!(
            err.starts_with("can't bring the link down: permission denied"),
            "{err}"
        );
        // Still up, so there is nothing to bring back up and no second attempt.
        assert_eq!(calls, [format!("address 4 {NEW}"), "down 4".into()]);
        assert_eq!(out, "eth9 refused a live change, bringing it down\n");
    }

    #[test]
    fn apply_reports_both_errors_when_change_and_up_fail() {
        let (r, calls, out) = run_apply(
            true,
            vec![
                Some(libc::EBUSY),
                None,
                Some(libc::EADDRNOTAVAIL),
                Some(libc::EIO),
            ],
        );
        let err = format!("{:#}", r.unwrap_err());
        assert!(
            err.starts_with("eth9 was left down, it can't be brought back up: "),
            "{err}"
        );
        assert!(err.ends_with(": eth9 rejected the address"), "{err}");
        assert_eq!(calls.last().unwrap(), "up 4");
        assert!(!out.contains("is back up"), "{out}");
    }

    #[test]
    fn apply_does_not_take_down_links_for_other_errors() {
        let (r, calls, _) = run_apply(true, vec![Some(libc::EOPNOTSUPP)]);
        assert!(r.is_err());
        assert_eq!(calls.len(), 1);
        // A down link that is busy isn't toggled either.
        let (r, calls, _) = run_apply(false, vec![Some(libc::EBUSY)]);
        assert!(r.is_err());
        assert_eq!(calls.len(), 1);
    }
}

#[cfg(test)]
mod props {
    use super::*;
    use proptest::prelude::*;

    /// Random bytes from a fixed list, then the last one again.
    fn script(bytes: Vec<[u8; 6]>) -> impl FnMut() -> Result<[u8; 6]> {
        let mut i = 0;
        move || {
            let r = bytes[i.min(bytes.len() - 1)];
            i += 1;
            Ok(r)
        }
    }

    fn kind() -> impl Strategy<Value = Kind> {
        prop::sample::select(vec![Kind::Wired, Kind::Wireless, Kind::Any])
    }

    /// An IEEE file with the given OUIs, some of them with the local or multicast bit.
    fn table(ouis: &[[u8; 3]]) -> VendorTable {
        let mut csv = String::from("Registry,Assignment,Organization Name,Organization Address\n");
        for o in ouis {
            csv.push_str(&format!(
                "MA-L,{:02X}{:02X}{:02X},Vendor,US\n",
                o[0], o[1], o[2]
            ));
        }
        VendorTable::with_ieee_text(&csv, "test").unwrap()
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(128))]

        #[test]
        fn random_mode_is_unicast_and_new(
            rands in prop::collection::vec(any::<[u8; 6]>(), 1..4),
            current: Option<[u8; 6]>,
            bia: bool,
        ) {
            let t = VendorTable::builtin();
            let current = current.map(MacAddr);
            if let Ok(m) = new_address(Change::Random { bia }, current, None, Kind::Any, &t, &mut script(rands)) {
                prop_assert!(!m.is_multicast() && !m.is_zero());
                prop_assert_eq!(m.is_local(), !bia);
                prop_assert_ne!(Some(m), current);
            }
        }

        #[test]
        fn ending_keeps_the_vendor_bytes(
            rands in prop::collection::vec(any::<[u8; 6]>(), 1..4),
            current: [u8; 6],
        ) {
            let t = VendorTable::builtin();
            let cur = MacAddr(current);
            // It only gives up when no candidate is usable and different.
            let usable = rands
                .iter()
                .map(|&r| mac::keep_vendor(cur, r))
                .any(|m| m != cur && m.validate().is_ok());
            match new_address(Change::Ending, Some(cur), None, Kind::Any, &t, &mut script(rands)) {
                Ok(m) => {
                    prop_assert_eq!(m.oui(), cur.oui());
                    prop_assert!(m.validate().is_ok());
                    prop_assert_ne!(m, cur);
                }
                Err(_) => prop_assert!(!usable),
            }
        }

        #[test]
        fn vendor_modes_pick_a_usable_vendor(
            ouis in prop::collection::vec(any::<[u8; 3]>(), 1..20),
            r: [u8; 6],
            iface in kind(),
            any_kind: bool,
        ) {
            let t = table(&ouis);
            let change = if any_kind { Change::AnyVendor } else { Change::Another };
            let current = Some(MacAddr([0x02, 0, 0, 0, 0, 1]));
            let m = new_address(change, current, None, iface, &t, &mut script(vec![r])).unwrap();
            prop_assert!(!m.is_multicast() && !m.is_local(), "{}", m);
            let v = t.lookup(&m).expect("vendor from the table");
            let wanted = if any_kind { Kind::Any } else { iface };
            prop_assert!(v.kind.matches(wanted));
            prop_assert_eq!(&m.0[3..], &r[3..]);
        }

        #[test]
        fn set_and_permanent_only_accept_valid_addresses(b: [u8; 6]) {
            let t = VendorTable::builtin();
            let m = MacAddr(b);
            let set = new_address(Change::Set(m), None, None, Kind::Any, &t, &mut script(vec![[0; 6]]));
            let perm = new_address(Change::Permanent, None, Some(m), Kind::Any, &t, &mut script(vec![[0; 6]]));
            prop_assert_eq!(set.is_ok(), m.validate().is_ok());
            prop_assert_eq!(perm.is_ok(), m.validate().is_ok());
            if let Ok(s) = set {
                prop_assert_eq!(s, m);
            }
        }
    }
}

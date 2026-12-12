pub mod cli;
pub mod mac;
pub mod netlink;
pub mod oui;
pub mod sys;

use anyhow::{Result, bail};

use mac::MacAddr;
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
                Some(cur) => mac::keep_vendor(cur, r),
                None => bail!("interface has no current address to keep the vendor from"),
            },
            Change::Another | Change::AnyVendor => {
                let pick = u32::from_ne_bytes([r[0], r[1], r[2], 0]) as usize % pool.len();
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
}

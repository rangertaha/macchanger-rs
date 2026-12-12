use std::fmt;
use std::str::FromStr;

use serde::{Serialize, Serializer};
use thiserror::Error;

const MULTICAST_BIT: u8 = 0x01;
const LOCAL_BIT: u8 = 0x02;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct MacAddr(pub [u8; 6]);

#[derive(Debug, Error, PartialEq, Eq)]
pub enum MacError {
    #[error("invalid MAC address '{0}', expected six hex bytes like 00:11:22:aa:bb:cc")]
    Invalid(String),
    #[error("{0} is a multicast address and can't be used on an interface")]
    Multicast(MacAddr),
    #[error("{0} is all zeros")]
    Zero(MacAddr),
}

impl MacAddr {
    pub fn from_slice(bytes: &[u8]) -> Option<Self> {
        <[u8; 6]>::try_from(bytes).ok().map(MacAddr)
    }

    pub fn is_multicast(&self) -> bool {
        self.0[0] & MULTICAST_BIT != 0
    }

    pub fn is_local(&self) -> bool {
        self.0[0] & LOCAL_BIT != 0
    }

    pub fn is_zero(&self) -> bool {
        self.0 == [0; 6]
    }

    pub fn oui(&self) -> [u8; 3] {
        [self.0[0], self.0[1], self.0[2]]
    }

    /// Checks that the address can be assigned to an interface.
    pub fn validate(self) -> Result<Self, MacError> {
        if self.is_multicast() {
            Err(MacError::Multicast(self))
        } else if self.is_zero() {
            Err(MacError::Zero(self))
        } else {
            Ok(self)
        }
    }
}

impl fmt::Display for MacAddr {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let b = self.0;
        write!(
            f,
            "{:02x}:{:02x}:{:02x}:{:02x}:{:02x}:{:02x}",
            b[0], b[1], b[2], b[3], b[4], b[5]
        )
    }
}

impl Serialize for MacAddr {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.collect_str(self)
    }
}

/// Accepts aa:bb:cc:dd:ee:ff, aa-bb-cc-dd-ee-ff, aabb.ccdd.eeff and aabbccddeeff.
impl FromStr for MacAddr {
    type Err = MacError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let bad = || MacError::Invalid(s.to_string());
        let t = s.trim();
        let hex: String = if t.contains(':') || t.contains('-') {
            let parts: Vec<&str> = t.split([':', '-']).collect();
            if parts.len() != 6 || parts.iter().any(|p| p.is_empty() || p.len() > 2) {
                return Err(bad());
            }
            parts.iter().map(|p| format!("{p:0>2}")).collect()
        } else if t.contains('.') {
            let parts: Vec<&str> = t.split('.').collect();
            if parts.len() != 3 || parts.iter().any(|p| p.len() != 4) {
                return Err(bad());
            }
            parts.concat()
        } else {
            t.to_string()
        };
        if hex.len() != 12 || !hex.chars().all(|c| c.is_ascii_hexdigit()) {
            return Err(bad());
        }
        let mut out = [0u8; 6];
        for (i, byte) in out.iter_mut().enumerate() {
            *byte = u8::from_str_radix(&hex[i * 2..i * 2 + 2], 16).map_err(|_| bad())?;
        }
        Ok(MacAddr(out))
    }
}

/// Parses a 3 byte OUI such as 00:1b:21, 00-1B-21 or 001B21.
pub fn parse_oui(s: &str) -> Option<[u8; 3]> {
    let hex: String = s
        .trim()
        .chars()
        .filter(|c| !matches!(c, ':' | '-' | '.'))
        .collect();
    if hex.len() != 6 || !hex.chars().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    let mut out = [0u8; 3];
    for (i, byte) in out.iter_mut().enumerate() {
        *byte = u8::from_str_radix(&hex[i * 2..i * 2 + 2], 16).ok()?;
    }
    Some(out)
}

/// A random unicast address. Locally administered unless `bia` is set.
pub fn random(rand: [u8; 6], bia: bool) -> MacAddr {
    let mut b = rand;
    b[0] &= !MULTICAST_BIT;
    if bia {
        b[0] &= !LOCAL_BIT;
    } else {
        b[0] |= LOCAL_BIT;
    }
    MacAddr(b)
}

/// Keeps the first three bytes of `current` and fills the rest from `rand`.
pub fn keep_vendor(current: MacAddr, rand: [u8; 6]) -> MacAddr {
    with_vendor(current.oui(), rand)
}

pub fn with_vendor(oui: [u8; 3], rand: [u8; 6]) -> MacAddr {
    MacAddr([oui[0], oui[1], oui[2], rand[3], rand[4], rand[5]])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_common_formats() {
        let want = MacAddr([0x00, 0x1b, 0x21, 0xaa, 0xbb, 0x0c]);
        for s in [
            "00:1b:21:aa:bb:0c",
            "00-1B-21-AA-BB-0C",
            "001b.21aa.bb0c",
            "001b21aabb0c",
            " 00:1b:21:aa:bb:c ",
        ] {
            assert_eq!(s.parse::<MacAddr>(), Ok(want), "{s}");
        }
    }

    #[test]
    fn rejects_bad_input() {
        for s in [
            "",
            "00:11:22:33:44",
            "00:11:22:33:44:55:66",
            "00:11:22:33:44:5g",
            "001:1:22:33:44:55",
            "00::22:33:44:55",
            "0011.2233.445",
            "zz1122334455",
        ] {
            assert!(
                matches!(s.parse::<MacAddr>(), Err(MacError::Invalid(_))),
                "{s}"
            );
        }
    }

    #[test]
    fn display_round_trips() {
        let m: MacAddr = "02:AB:cd:00:01:ff".parse().unwrap();
        assert_eq!(m.to_string(), "02:ab:cd:00:01:ff");
        assert_eq!(m.to_string().parse::<MacAddr>().unwrap(), m);
    }

    #[test]
    fn validate_refuses_multicast_and_zero() {
        let mc: MacAddr = "01:00:5e:00:00:01".parse().unwrap();
        assert_eq!(mc.validate(), Err(MacError::Multicast(mc)));
        let bc: MacAddr = "ff:ff:ff:ff:ff:ff".parse().unwrap();
        assert!(bc.validate().is_err());
        let zero = MacAddr([0; 6]);
        assert_eq!(zero.validate(), Err(MacError::Zero(zero)));
        let ok: MacAddr = "02:00:00:00:00:01".parse().unwrap();
        assert_eq!(ok.validate(), Ok(ok));
    }

    #[test]
    fn random_is_local_unicast() {
        for first in 0..=255u8 {
            let m = random([first, 1, 2, 3, 4, 5], false);
            assert!(!m.is_multicast());
            assert!(m.is_local());
            assert_eq!(&m.0[1..], &[1, 2, 3, 4, 5]);
        }
    }

    #[test]
    fn random_bia_is_global_unicast() {
        for first in 0..=255u8 {
            let m = random([first, 0, 0, 0, 0, 0], true);
            assert!(!m.is_multicast());
            assert!(!m.is_local());
        }
    }

    #[test]
    fn keep_vendor_keeps_oui() {
        let cur: MacAddr = "00:1b:21:11:22:33".parse().unwrap();
        let m = keep_vendor(cur, [9, 9, 9, 0xaa, 0xbb, 0xcc]);
        assert_eq!(m.to_string(), "00:1b:21:aa:bb:cc");
    }

    #[test]
    fn parses_oui() {
        assert_eq!(parse_oui("00:1b:21"), Some([0x00, 0x1b, 0x21]));
        assert_eq!(parse_oui("001B21"), Some([0x00, 0x1b, 0x21]));
        assert_eq!(parse_oui("intel"), None);
        assert_eq!(parse_oui("00:1b"), None);
    }
}

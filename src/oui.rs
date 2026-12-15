use std::collections::BTreeMap;
use std::ffi::OsString;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use serde::Serialize;

use crate::mac::{self, MacAddr};

/// Small subset of the IEEE MA-L registry, tagged with a rough interface kind.
const BUILTIN: &str = include_str!("../data/vendors.csv");

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Wired,
    Wireless,
    Any,
}

impl Kind {
    fn parse(s: &str) -> Option<Self> {
        match s.trim() {
            "wired" => Some(Kind::Wired),
            "wireless" => Some(Kind::Wireless),
            "any" => Some(Kind::Any),
            _ => None,
        }
    }

    pub fn as_str(&self) -> &'static str {
        match self {
            Kind::Wired => "wired",
            Kind::Wireless => "wireless",
            Kind::Any => "any",
        }
    }

    /// Whether a vendor of this kind fits an interface of kind `iface`.
    pub fn matches(&self, iface: Kind) -> bool {
        *self == Kind::Any || iface == Kind::Any || *self == iface
    }
}

/// One registry assignment: a 24 bit OUI (MA-L), or a 28 bit (MA-M) or 36 bit
/// (MA-S) block that IEEE carved out of one of its own OUIs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Vendor {
    /// The first 24 bits of the assignment.
    pub oui: [u8; 3],
    /// Prefix length in bits: 24, 28 or 36.
    pub bits: u8,
    /// The first `bits` bits of every address in the assignment.
    pub prefix: u64,
    pub kind: Kind,
    pub name: String,
}

impl Vendor {
    /// An MA-L entry.
    pub fn ma_l(oui: [u8; 3], kind: Kind, name: String) -> Self {
        let [a, b, c] = oui;
        Vendor {
            oui,
            bits: 24,
            prefix: u64::from(a) << 16 | u64::from(b) << 8 | u64::from(c),
            kind,
            name,
        }
    }

    /// The prefix as lowercase hex, one digit per 4 bits (6, 7 or 9 digits).
    fn hex(&self) -> String {
        format!("{:0w$x}", self.prefix, w = usize::from(self.bits / 4))
    }

    /// The prefix written like the start of an address: `00:50:56`, `70:b3:d5:1`
    /// or `70:b3:d5:12:3`.
    pub fn oui_string(&self) -> String {
        let hex = self.hex();
        hex.as_bytes()
            .chunks(2)
            .map(|c| std::str::from_utf8(c).expect("hex is ASCII"))
            .collect::<Vec<_>>()
            .join(":")
    }
}

/// The first `bits` bits of an address.
fn prefix_of(mac: &MacAddr, bits: u8) -> u64 {
    let all = mac.0.iter().fold(0u64, |acc, b| acc << 8 | u64::from(*b));
    all >> (48 - bits)
}

pub struct VendorTable {
    /// MA-L entries, the only ones `of_kind` picks from.
    vendors: BTreeMap<[u8; 3], Vendor>,
    /// MA-M and MA-S blocks, keyed by prefix length and prefix.
    blocks: BTreeMap<(u8, u64), Vendor>,
    pub source: String,
}

impl VendorTable {
    pub fn builtin() -> Self {
        let vendors = parse_builtin(BUILTIN).expect("built-in vendor table is valid");
        VendorTable {
            vendors: vendors.into_iter().map(|v| (v.oui, v)).collect(),
            blocks: BTreeMap::new(),
            source: "built-in subset".to_string(),
        }
    }

    /// Built-in table plus an IEEE registry CSV (MA-L, MA-M and MA-S rows, as
    /// `update-oui.sh` saves them). Kinds from the built-in table are kept.
    pub fn with_ieee_file(path: &Path) -> Result<Self> {
        let text = read_limited(path, MAX_OUI_FILE)
            .with_context(|| format!("can't read OUI file {}", path.display()))?;
        Self::with_ieee_text(&text, &path.display().to_string())
            .with_context(|| format!("can't parse OUI file {}", path.display()))
    }

    pub fn with_ieee_text(text: &str, source: &str) -> Result<Self> {
        let extra = parse_ieee(text)?;
        let mut table = Self::builtin();
        for v in extra {
            if v.bits > 24 {
                table.blocks.insert((v.bits, v.prefix), v);
                continue;
            }
            table
                .vendors
                .entry(v.oui)
                .and_modify(|old| old.name = v.name.clone())
                .or_insert(v);
        }
        table.source = source.to_string();
        Ok(table)
    }

    pub fn len(&self) -> usize {
        self.vendors.len() + self.blocks.len()
    }

    pub fn is_empty(&self) -> bool {
        self.vendors.is_empty() && self.blocks.is_empty()
    }

    /// The vendor of an address, from the longest matching prefix: an MA-S
    /// block, then an MA-M block, then the OUI. Locally administered, multicast
    /// and all-zero addresses (no address at all) have none.
    pub fn lookup(&self, mac: &MacAddr) -> Option<&Vendor> {
        if mac.is_local() || mac.is_multicast() || mac.is_zero() {
            return None;
        }
        [36, 28]
            .iter()
            .find_map(|&bits| self.blocks.get(&(bits, prefix_of(mac, bits))))
            .or_else(|| self.vendors.get(&mac.oui()))
    }

    /// Matches a case-insensitive name substring or the start of a prefix (up to
    /// 9 hex digits), written with or without `:`, `-` or `.` separators. Results
    /// are sorted by prefix, so a block comes right after the OUI it is part of.
    pub fn search(&self, term: &str) -> Vec<&Vendor> {
        let needle = term.trim().to_lowercase();
        let hex: String = needle
            .chars()
            .filter(|c| !matches!(c, ':' | '-' | '.'))
            .collect();
        let prefix =
            (!hex.is_empty() && hex.len() <= 9 && hex.chars().all(|c| c.is_ascii_hexdigit()))
                .then_some(hex);
        let mut found: Vec<&Vendor> = self
            .vendors
            .values()
            .chain(self.blocks.values())
            .filter(|v| {
                needle.is_empty()
                    || v.name.to_lowercase().contains(&needle)
                    || prefix
                        .as_ref()
                        .is_some_and(|p| v.hex().starts_with(p.as_str()))
            })
            .collect();
        if !self.blocks.is_empty() {
            found.sort_by_cached_key(|v| v.hex());
        }
        found
    }

    /// MA-L vendors whose kind fits an interface of kind `kind`. MA-M and MA-S
    /// blocks are left out, since a random address only keeps the 24 bit OUI.
    pub fn of_kind(&self, kind: Kind) -> Vec<&Vendor> {
        self.vendors
            .values()
            .filter(|v| v.kind.matches(kind))
            .collect()
    }
}

/// The IEEE file is a few MB. Anything far bigger (or endless, like /dev/zero) isn't one.
const MAX_OUI_FILE: u64 = 64 << 20;

/// Reads a UTF-8 file of at most `max` bytes.
fn read_limited(path: &Path, max: u64) -> Result<String> {
    use std::io::Read;
    let mut text = String::new();
    std::fs::File::open(path)?
        .take(max + 1)
        .read_to_string(&mut text)?;
    if text.len() as u64 > max {
        bail!("larger than {} MiB", max >> 20);
    }
    Ok(text)
}

/// System wide place for a downloaded IEEE oui.csv.
pub const SYSTEM_PATH: &str = "/var/lib/macchanger-rs/oui.csv";

/// Per-user place for a downloaded IEEE oui.csv.
pub fn user_path() -> Option<PathBuf> {
    user_path_from(std::env::var_os("XDG_DATA_HOME"), std::env::var_os("HOME"))
}

/// A relative XDG_DATA_HOME is invalid by the XDG spec and ignored like an empty one.
fn user_path_from(xdg: Option<OsString>, home: Option<OsString>) -> Option<PathBuf> {
    let base = xdg
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| home.map(|h| PathBuf::from(h).join(".local/share")))?;
    Some(base.join("macchanger-rs/oui.csv"))
}

fn parse_builtin(text: &str) -> Result<Vec<Vendor>> {
    let rows = parse_csv(text);
    let mut out = Vec::new();
    for (i, row) in rows.iter().enumerate().skip(1) {
        let [assignment, kind, name] = row.as_slice() else {
            bail!("line {}: expected 3 fields", i + 1);
        };
        let oui = mac::parse_oui(assignment).with_context(|| format!("line {}", i + 1))?;
        let kind = Kind::parse(kind).with_context(|| format!("line {}: bad kind", i + 1))?;
        out.push(Vendor::ma_l(oui, kind, name.trim().to_string()));
    }
    Ok(out)
}

/// Parses the IEEE registry CSV (Registry,Assignment,Organization Name,Organization Address).
/// MA-L (24 bit), MA-M (28 bit) and MA-S (36 bit) rows are used; other registries
/// (CID, IAB) and rows with a malformed assignment are skipped.
pub fn parse_ieee(text: &str) -> Result<Vec<Vendor>> {
    let rows = parse_csv(text.strip_prefix('\u{feff}').unwrap_or(text));
    let header = rows.first().context("empty file")?;
    if header.len() < 3 || header[0].trim() != "Registry" || header[1].trim() != "Assignment" {
        bail!("not an IEEE registry CSV (unexpected header)");
    }
    let mut out = Vec::new();
    for row in rows.iter().skip(1) {
        if row.len() < 3 {
            continue;
        }
        let bits: u8 = match row[0].trim() {
            "MA-L" => 24,
            "MA-M" => 28,
            "MA-S" => 36,
            _ => continue,
        };
        let hex: String = row[1]
            .trim()
            .chars()
            .filter(|c| !matches!(c, ':' | '-' | '.'))
            .collect();
        if hex.len() != usize::from(bits / 4) || !hex.chars().all(|c| c.is_ascii_hexdigit()) {
            continue;
        }
        let prefix = u64::from_str_radix(&hex, 16).expect("checked hex digits");
        let top = prefix >> (bits - 24);
        out.push(Vendor {
            oui: [(top >> 16) as u8, (top >> 8) as u8, top as u8],
            bits,
            prefix,
            kind: Kind::Any,
            name: row[2].split_whitespace().collect::<Vec<_>>().join(" "),
        });
    }
    Ok(out)
}

/// Minimal RFC 4180 style reader: quoted fields, doubled quotes, CRLF or LF.
/// A quote only starts a quoted field at the start of the field, elsewhere it's literal.
fn parse_csv(text: &str) -> Vec<Vec<String>> {
    let mut rows = Vec::new();
    let mut row = Vec::new();
    let mut field = String::new();
    let mut quoted = false;
    let mut at_start = true;
    // A row that only holds an empty quoted field ("") is still a row.
    let mut opened = false;
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        let start = std::mem::replace(&mut at_start, false);
        if quoted {
            match c {
                '"' if chars.peek() == Some(&'"') => {
                    field.push('"');
                    chars.next();
                }
                '"' => quoted = false,
                _ => field.push(c),
            }
            continue;
        }
        match c {
            '"' if start => {
                quoted = true;
                opened = true;
            }
            ',' => {
                row.push(std::mem::take(&mut field));
                at_start = true;
            }
            '\r' => at_start = start,
            '\n' => {
                row.push(std::mem::take(&mut field));
                rows.push(std::mem::take(&mut row));
                at_start = true;
                opened = false;
            }
            _ => field.push(c),
        }
    }
    if !field.is_empty() || !row.is_empty() || opened {
        row.push(field);
        rows.push(row);
    }
    rows
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = "Registry,Assignment,Organization Name,Organization Address\r\n\
MA-L,001B21,Intel Corporate,Lot 8 Jalan Hi-Tech 2/3  Kulim Kedah  MY 09000 \r\n\
MA-L,286FB9,\"Nokia Shanghai Bell Co., Ltd.\",\"No.388 Ning Qiao Road,Jin Qiao Pudong Shanghai\"\r\n\
MA-L,AABBCC,\"Quote \"\"Test\"\" Inc\",\"Line one\nline two\"\r\n\
MA-M,70B3D5123,Not An OUI,Somewhere\r\n";

    #[test]
    fn csv_handles_quotes_and_newlines() {
        let rows = parse_csv(SAMPLE);
        assert_eq!(rows.len(), 5);
        assert_eq!(rows[2][2], "Nokia Shanghai Bell Co., Ltd.");
        assert_eq!(rows[3][2], "Quote \"Test\" Inc");
        assert_eq!(rows[3][3], "Line one\nline two");
    }

    #[test]
    fn csv_quote_inside_a_field_is_literal() {
        // A stray quote in an unquoted field must not swallow the rows after it.
        let text = "Registry,Assignment,Organization Name,Organization Address\n\
MA-L,111111,Acme 19\" Displays,Somewhere\n\
MA-L,222222,Next Vendor,\"Elsewhere, US\"\n\
MA-L,333333,\"Quoted\"Tail Ltd,Here\n";
        let rows = parse_csv(text);
        assert_eq!(rows.len(), 4);
        assert_eq!(rows[1][2], "Acme 19\" Displays");
        assert_eq!(rows[2], ["MA-L", "222222", "Next Vendor", "Elsewhere, US"]);
        assert_eq!(rows[3][2], "QuotedTail Ltd");
        assert_eq!(parse_ieee(text).unwrap().len(), 3);
    }

    /// An OUI that IEEE split into MA-M and MA-S blocks, with one of each.
    const BLOCKS: &str = "Registry,Assignment,Organization Name,Organization Address\n\
MA-L,70B3D5,IEEE Registration Authority,US\n\
MA-M,70B3D51,Block M Ltd,DE\n\
MA-S,70B3D5123,Block S Inc,FR\n\
MA-M,8C1F641,Lone Block Ltd,JP\n\
MA-M,70B3D5123,Wrong Length,XX\n\
MA-S,70B3D51,Wrong Length,XX\n\
CID,0A1B2C,Not An Address Block,XX\n\
IAB,0050C2ABC,Old Registry,XX\n";

    #[test]
    fn ieee_parser_reads_ma_m_and_ma_s() {
        let v = parse_ieee(BLOCKS).unwrap();
        let got: Vec<_> = v
            .iter()
            .map(|v| (v.bits, v.prefix, v.oui, v.oui_string(), v.name.as_str()))
            .collect();
        assert_eq!(
            got,
            [
                (
                    24,
                    0x70b3d5,
                    [0x70, 0xb3, 0xd5],
                    "70:b3:d5".into(),
                    "IEEE Registration Authority"
                ),
                (
                    28,
                    0x70b3d51,
                    [0x70, 0xb3, 0xd5],
                    "70:b3:d5:1".into(),
                    "Block M Ltd"
                ),
                (
                    36,
                    0x70b3d5123,
                    [0x70, 0xb3, 0xd5],
                    "70:b3:d5:12:3".into(),
                    "Block S Inc"
                ),
                (
                    28,
                    0x8c1f641,
                    [0x8c, 0x1f, 0x64],
                    "8c:1f:64:1".into(),
                    "Lone Block Ltd"
                ),
            ]
        );
    }

    #[test]
    fn lookup_uses_the_longest_prefix() {
        let t = VendorTable::with_ieee_text(BLOCKS, "blocks").unwrap();
        let name = |s: &str| t.lookup(&s.parse().unwrap()).map(|v| v.name.as_str());
        assert_eq!(name("70:b3:d5:12:34:56"), Some("Block S Inc"));
        assert_eq!(name("70:b3:d5:1f:ff:ff"), Some("Block M Ltd"));
        assert_eq!(name("70:b3:d5:12:44:56"), Some("Block M Ltd"));
        assert_eq!(
            name("70:b3:d5:20:00:01"),
            Some("IEEE Registration Authority")
        );
        // A block whose OUI isn't in the table at all.
        assert_eq!(name("8c:1f:64:1a:bc:de"), Some("Lone Block Ltd"));
        assert_eq!(name("8c:1f:64:2a:bc:de"), None);
        // Locally administered addresses still have no vendor.
        assert_eq!(name("72:b3:d5:12:34:56"), None);
    }

    #[test]
    fn blocks_are_searched_but_never_picked() {
        let t = VendorTable::with_ieee_text(BLOCKS, "blocks").unwrap();
        let builtin = VendorTable::builtin();
        assert_eq!(t.len(), builtin.len() + 4);
        assert_eq!(t.of_kind(Kind::Any).len(), builtin.len() + 1);
        assert!(t.of_kind(Kind::Any).iter().all(|v| v.bits == 24));

        let names =
            |term: &str| -> Vec<String> { t.search(term).iter().map(|v| v.oui_string()).collect() };
        // Sorted by prefix, each block right after the OUI it was carved from.
        assert_eq!(names("70b3d5"), ["70:b3:d5", "70:b3:d5:1", "70:b3:d5:12:3"]);
        assert_eq!(names("70:b3:d5:1"), ["70:b3:d5:1", "70:b3:d5:12:3"]);
        assert_eq!(names("70-b3-d5-12-3"), ["70:b3:d5:12:3"]);
        assert_eq!(
            names("block"),
            ["70:b3:d5:1", "70:b3:d5:12:3", "8c:1f:64:1"]
        );
        assert!(names("70b3d51234").is_empty());
    }

    #[test]
    fn ieee_parser_skips_other_registries() {
        let v = parse_ieee(SAMPLE).unwrap();
        assert_eq!(v.len(), 3);
        assert_eq!(v[0].oui, [0x00, 0x1b, 0x21]);
        assert_eq!(v[0].name, "Intel Corporate");
        assert!(v.iter().all(|v| v.kind == Kind::Any));
    }

    #[test]
    fn ieee_parser_skips_a_byte_order_mark() {
        // Spreadsheet programs often save CSV as UTF-8 with a BOM.
        let v = parse_ieee(&format!("\u{feff}{SAMPLE}")).unwrap();
        assert_eq!(v.len(), 3);
    }

    #[test]
    fn ieee_parser_rejects_other_files() {
        assert!(parse_ieee("a,b,c\n1,2,3\n").is_err());
        assert!(parse_ieee("").is_err());
    }

    #[test]
    fn builtin_parser_reports_bad_lines() {
        let err = |text: &str| format!("{:#}", parse_builtin(text).unwrap_err());
        let head = "assignment,kind,organization\n";
        assert_eq!(
            err(&format!("{head}001B21,wired\n")),
            "line 2: expected 3 fields"
        );
        assert!(err(&format!("{head}001B21,wired,Intel\nXYZ,any,Bad\n")).starts_with("line 3"));
        assert_eq!(
            err(&format!("{head}001B21,cable,Intel\n")),
            "line 2: bad kind"
        );
        let ok = parse_builtin(&format!("{head}001B21, wireless ,  Intel  ")).unwrap();
        assert_eq!(
            ok,
            [Vendor::ma_l(
                [0x00, 0x1b, 0x21],
                Kind::Wireless,
                "Intel".into()
            )]
        );
        assert_eq!(ok[0].prefix, 0x001b21);
        assert_eq!(ok[0].bits, 24);
    }

    #[test]
    fn ieee_parser_skips_bad_rows() {
        let text = "Registry,Assignment,Organization Name\n\
MA-L,NOTHEX,Bad Assignment\n\
MA-L,001B21\n\
\n\
MA-L,286FB9,Nokia   Shanghai\tBell";
        let v = parse_ieee(text).unwrap();
        assert_eq!(v.len(), 1);
        // The last row has no newline, and runs of whitespace in names are collapsed.
        assert_eq!(v[0].oui, [0x28, 0x6f, 0xb9]);
        assert_eq!(v[0].name, "Nokia Shanghai Bell");
    }

    #[test]
    fn csv_last_row_without_newline() {
        assert_eq!(parse_csv("a,b\nc,d"), [["a", "b"], ["c", "d"]]);
        assert_eq!(parse_csv("a,b\nc,"), [vec!["a", "b"], vec!["c", ""]]);
        assert!(parse_csv("").is_empty());
    }

    #[test]
    fn csv_last_row_with_only_an_empty_quoted_field() {
        assert_eq!(parse_csv("a\n\"\""), [["a"], [""]]);
        assert_eq!(parse_csv("\"\""), [[""]]);
        assert_eq!(parse_csv("a\n"), [["a"]]);
    }

    #[test]
    fn unreadable_oui_file_is_an_error() {
        let err = VendorTable::with_ieee_file(Path::new("/nonexistent/oui.csv"))
            .err()
            .unwrap();
        assert_eq!(err.to_string(), "can't read OUI file /nonexistent/oui.csv");
    }

    #[test]
    fn endless_oui_file_is_refused() {
        // /dev/zero never ends. Reading it whole would use up all memory.
        let err = VendorTable::with_ieee_file(Path::new("/dev/zero"))
            .err()
            .unwrap();
        assert_eq!(
            format!("{err:#}"),
            "can't read OUI file /dev/zero: larger than 64 MiB"
        );
    }

    #[test]
    fn kind_matching() {
        assert!(Kind::Any.matches(Kind::Wired));
        assert!(Kind::Wired.matches(Kind::Any));
        assert!(Kind::Wireless.matches(Kind::Wireless));
        assert!(!Kind::Wired.matches(Kind::Wireless));
        assert!(!Kind::Wireless.matches(Kind::Wired));
        assert_eq!(Kind::parse(" wired "), Some(Kind::Wired));
        assert_eq!(Kind::parse("WIRED"), None);
    }

    #[test]
    fn user_path_follows_xdg() {
        let p = |xdg: Option<&str>, home: Option<&str>| {
            user_path_from(xdg.map(OsString::from), home.map(OsString::from))
        };
        let home = Some(PathBuf::from("/home/u/.local/share/macchanger-rs/oui.csv"));
        assert_eq!(
            p(Some("/data"), Some("/home/u")),
            Some(PathBuf::from("/data/macchanger-rs/oui.csv"))
        );
        assert_eq!(p(None, Some("/home/u")), home);
        assert_eq!(p(Some(""), Some("/home/u")), home);
        // Relative paths are invalid in XDG variables, so it doesn't depend on the cwd.
        assert_eq!(p(Some("rel"), Some("/home/u")), home);
        assert_eq!(p(Some("./data"), Some("/home/u")), home);
        assert_eq!(p(Some("rel"), None), None);
    }

    #[test]
    fn builtin_table_is_valid() {
        let t = VendorTable::builtin();
        assert!(t.len() > 50);
        assert!(!t.is_empty());
        for v in t.vendors.values() {
            let m = MacAddr([v.oui[0], v.oui[1], v.oui[2], 0, 0, 1]);
            assert!(!m.is_multicast() && !m.is_local(), "{}", v.oui_string());
        }
        assert!(!t.of_kind(Kind::Wired).is_empty());
        assert!(!t.of_kind(Kind::Wireless).is_empty());
    }

    #[test]
    fn lookup_and_search() {
        let t = VendorTable::builtin();
        let vmware: MacAddr = "00:50:56:01:02:03".parse().unwrap();
        assert!(t.lookup(&vmware).unwrap().name.starts_with("VMware"));
        let local: MacAddr = "02:50:56:01:02:03".parse().unwrap();
        assert!(t.lookup(&local).is_none());
        assert!(!t.search("vmware").is_empty());
        assert_eq!(t.search("00:50:56").len(), 1);
        assert_eq!(t.search("00-50-56").len(), 1);
        assert_eq!(t.search("005056").len(), 1);
        assert_eq!(t.search("0050").len(), t.search("00:50").len());
        assert!(t.search("1234567").is_empty());
        assert_eq!(t.search("").len(), t.len());
        assert!(t.search("no such vendor here").is_empty());
    }

    #[test]
    fn kind_filter() {
        let t = VendorTable::builtin();
        assert!(
            t.of_kind(Kind::Wired)
                .iter()
                .all(|v| v.kind != Kind::Wireless)
        );
        assert!(
            t.of_kind(Kind::Wireless)
                .iter()
                .all(|v| v.kind != Kind::Wired)
        );
        assert_eq!(t.of_kind(Kind::Any).len(), t.len());
    }

    #[test]
    fn ieee_data_merges_with_builtin() {
        let t = VendorTable::with_ieee_text(SAMPLE, "sample").unwrap();
        assert_eq!(t.len(), VendorTable::builtin().len() + 3);
        let m: MacAddr = "28:6f:b9:00:00:01".parse().unwrap();
        assert_eq!(t.lookup(&m).unwrap().name, "Nokia Shanghai Bell Co., Ltd.");
    }
}

#[cfg(test)]
mod props {
    use super::*;
    use proptest::prelude::*;

    /// Writes rows the RFC 4180 way: every field quoted, quotes doubled.
    fn write_csv(rows: &[Vec<String>], eol: &str, trailing: bool) -> String {
        let lines: Vec<String> = rows
            .iter()
            .map(|row| {
                row.iter()
                    .map(|f| format!("\"{}\"", f.replace('"', "\"\"")))
                    .collect::<Vec<_>>()
                    .join(",")
            })
            .collect();
        let mut text = lines.join(eol);
        if trailing && !rows.is_empty() {
            text.push_str(eol);
        }
        text
    }

    fn field() -> impl Strategy<Value = String> {
        "[a-zA-Z0-9 ,\"\r\n.é]{0,12}"
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(256))]

        #[test]
        fn quoted_fields_round_trip(
            rows in prop::collection::vec(prop::collection::vec(field(), 1..5), 0..6),
            crlf: bool,
            trailing: bool,
        ) {
            let text = write_csv(&rows, if crlf { "\r\n" } else { "\n" }, trailing);
            prop_assert_eq!(parse_csv(&text), rows, "{:?}", text);
        }

        #[test]
        fn plain_fields_round_trip(
            rows in prop::collection::vec(prop::collection::vec("[a-zA-Z0-9 .]{1,10}", 1..5), 0..6),
        ) {
            let text: String = rows.iter().map(|r| r.join(",") + "\n").collect();
            prop_assert_eq!(parse_csv(&text), rows);
        }

        #[test]
        fn csv_never_panics(text in "(?s).{0,200}") {
            let _ = parse_csv(&text);
            let _ = parse_ieee(&text);
            let _ = parse_builtin(&text);
        }

        #[test]
        fn csv_like_input_never_panics(text in "[\",\r\na-fA-F0-9\u{feff}-]{0,200}") {
            let ieee = format!("Registry,Assignment,Organization Name\n{text}");
            if let Ok(t) = VendorTable::with_ieee_text(&ieee, "test") {
                prop_assert!(t.len() >= VendorTable::builtin().len());
            }
        }

        #[test]
        fn ieee_rows_are_read_back(
            entries in prop::collection::btree_map(any::<[u8; 3]>(), "[A-Za-z0-9.,\" ]{1,20}", 1..10),
        ) {
            let mut text = String::from("Registry,Assignment,Organization Name,Organization Address\r\n");
            for (oui, name) in &entries {
                text.push_str(&format!(
                    "MA-L,{:02X}{:02X}{:02X},\"{}\",\"Somewhere, \"\"Here\"\"\"\r\n",
                    oui[0], oui[1], oui[2], name.replace('"', "\"\"")
                ));
            }
            let vendors = parse_ieee(&text).unwrap();
            prop_assert_eq!(vendors.len(), entries.len());
            for (v, (oui, name)) in vendors.iter().zip(&entries) {
                prop_assert_eq!(&v.oui, oui);
                prop_assert_eq!(&v.name, &name.split_whitespace().collect::<Vec<_>>().join(" "));
            }
        }

        #[test]
        fn search_matches_names_and_ouis(term in "\\PC{0,12}", pick: prop::sample::Index) {
            let t = VendorTable::builtin();
            let found = t.search(&term);
            let needle = term.trim().to_lowercase();
            for v in &found {
                let hex = v.oui_string().replace(':', "");
                let digits: String = needle.chars().filter(|c| !matches!(c, ':' | '-' | '.')).collect();
                prop_assert!(v.name.to_lowercase().contains(&needle) || hex.starts_with(&digits));
            }
            let v = t.vendors.values().nth(pick.index(t.len())).unwrap();
            let oui = v.oui_string();
            for form in [oui.clone(), oui.replace(':', ""), oui.replace(':', "-"), oui[..5].to_uppercase()] {
                prop_assert!(t.search(&form).contains(&v), "{}", form);
            }
        }
    }
}

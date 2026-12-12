use std::collections::BTreeMap;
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

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Vendor {
    pub oui: [u8; 3],
    pub kind: Kind,
    pub name: String,
}

impl Vendor {
    pub fn oui_string(&self) -> String {
        format!(
            "{:02x}:{:02x}:{:02x}",
            self.oui[0], self.oui[1], self.oui[2]
        )
    }
}

pub struct VendorTable {
    vendors: BTreeMap<[u8; 3], Vendor>,
    pub source: String,
}

impl VendorTable {
    pub fn builtin() -> Self {
        let vendors = parse_builtin(BUILTIN).expect("built-in vendor table is valid");
        VendorTable {
            vendors: vendors.into_iter().map(|v| (v.oui, v)).collect(),
            source: "built-in subset".to_string(),
        }
    }

    /// Built-in table plus an IEEE oui.csv. Kinds from the built-in table are kept.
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
        self.vendors.len()
    }

    pub fn is_empty(&self) -> bool {
        self.vendors.is_empty()
    }

    /// The vendor of an address. Locally administered, multicast and all-zero
    /// addresses (no address at all) have none.
    pub fn lookup(&self, mac: &MacAddr) -> Option<&Vendor> {
        if mac.is_local() || mac.is_multicast() || mac.is_zero() {
            return None;
        }
        self.vendors.get(&mac.oui())
    }

    /// Matches a case-insensitive name substring or an OUI prefix, written with
    /// or without `:`, `-` or `.` separators.
    pub fn search(&self, term: &str) -> Vec<&Vendor> {
        let needle = term.trim().to_lowercase();
        let hex: String = needle
            .chars()
            .filter(|c| !matches!(c, ':' | '-' | '.'))
            .collect();
        let prefix =
            (!hex.is_empty() && hex.len() <= 6 && hex.chars().all(|c| c.is_ascii_hexdigit()))
                .then_some(hex);
        self.vendors
            .values()
            .filter(|v| {
                needle.is_empty()
                    || v.name.to_lowercase().contains(&needle)
                    || prefix.as_ref().is_some_and(|p| {
                        let [a, b, c] = v.oui;
                        format!("{a:02x}{b:02x}{c:02x}").starts_with(p.as_str())
                    })
            })
            .collect()
    }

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
    let base = std::env::var_os("XDG_DATA_HOME")
        .filter(|s| !s.is_empty())
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/share")))?;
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
        out.push(Vendor {
            oui,
            kind,
            name: name.trim().to_string(),
        });
    }
    Ok(out)
}

/// Parses the IEEE registry CSV (Registry,Assignment,Organization Name,Organization Address).
/// Only MA-L rows are used, since those are the 24 bit OUIs.
pub fn parse_ieee(text: &str) -> Result<Vec<Vendor>> {
    let rows = parse_csv(text.strip_prefix('\u{feff}').unwrap_or(text));
    let header = rows.first().context("empty file")?;
    if header.len() < 3 || header[0].trim() != "Registry" || header[1].trim() != "Assignment" {
        bail!("not an IEEE registry CSV (unexpected header)");
    }
    let mut out = Vec::new();
    for row in rows.iter().skip(1) {
        if row.len() < 3 || row[0].trim() != "MA-L" {
            continue;
        }
        let Some(oui) = mac::parse_oui(&row[1]) else {
            continue;
        };
        out.push(Vendor {
            oui,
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

    #[test]
    fn ieee_parser_keeps_only_ma_l() {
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
            [Vendor {
                oui: [0x00, 0x1b, 0x21],
                kind: Kind::Wireless,
                name: "Intel".into()
            }]
        );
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
        // Read only: the variables are inspected, not changed.
        let path = user_path();
        match std::env::var_os("XDG_DATA_HOME").filter(|s| !s.is_empty()) {
            Some(base) => assert_eq!(
                path,
                Some(PathBuf::from(base).join("macchanger-rs/oui.csv"))
            ),
            None => assert!(path.is_none_or(|p| p.ends_with(".local/share/macchanger-rs/oui.csv"))),
        }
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

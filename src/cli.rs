use std::path::PathBuf;

use clap::builder::{OsStringValueParser, TypedValueParser};
use clap::{ArgGroup, Parser};

use crate::Change;
use crate::mac::MacAddr;

const AFTER_HELP: &str = "\
Changing an address needs root or CAP_NET_ADMIN. Showing, listing and --dry-run don't.

Exit status:
  0  success
  1  runtime error (no such interface, no permission, bad OUI file, ...)
  2  usage error (bad option or MAC address)
  128+N  ended by signal N, e.g. 130 for Ctrl-C. A link that
         was taken down is brought back up first.

Environment:
  MACCHANGER_OUI_FILE  IEEE oui.csv to load (same as --oui-file)
  NO_COLOR             disables colored help output

Compatibility with macchanger 1.7.0:
  Takes the same options. --endding is the same as --ending,
  --another_any as -A, long options can be shortened (--rand),
  and -b without -r is ignored with a warning. Differences
  are in the README.";

#[derive(Parser, Debug)]
#[command(
    name = "macchanger-rs",
    version,
    about = "Show and change network interface MAC addresses on Linux",
    after_help = AFTER_HELP,
    // Like getopt_long in macchanger: --rand for --random.
    infer_long_args = true,
    // Like getopt_long: an option can be given again, and the last value wins.
    args_override_self = true,
    group(ArgGroup::new("action").args(["show", "ending", "another", "any", "random", "permanent", "mac", "list"]))
)]
pub struct Cli {
    /// Interface name, e.g. eth0
    #[arg(required_unless_present = "list")]
    pub interface: Option<String>,

    /// Show the current and permanent MAC (default)
    #[arg(short, long)]
    pub show: bool,

    /// Keep the vendor bytes and randomize the rest
    // macchanger spells it --endding.
    #[arg(short, long, alias = "endding")]
    pub ending: bool,

    /// Random vendor of the same kind (wired/wireless)
    #[arg(short, long)]
    pub another: bool,

    /// Random vendor of any kind
    // macchanger's undocumented long name for -A is --another_any.
    #[arg(short = 'A', long = "any", alias = "another_any")]
    pub any: bool,

    /// Fully random locally administered unicast MAC
    #[arg(short, long)]
    pub random: bool,

    /// Reset to the permanent (burned-in) MAC
    #[arg(short, long)]
    pub permanent: bool,

    /// Set a specific MAC
    #[arg(short, long, value_name = "MAC")]
    pub mac: Option<MacAddr>,

    /// List known vendors, optionally filtered by name or OUI
    #[arg(short, long, value_name = "KEYWORD", num_args = 0..=1, default_missing_value = "")]
    pub list: Option<String>,

    /// With -r, clear the locally administered bit (looks like a burned-in address)
    // Ignored with a warning without -r, like macchanger.
    #[arg(short, long)]
    pub bia: bool,

    /// Print what would change without changing anything
    #[arg(short = 'n', long)]
    pub dry_run: bool,

    /// JSON output for show
    #[arg(short, long)]
    pub json: bool,

    /// IEEE oui.csv to load on top of the built-in vendor subset
    // Accepts an empty value so an empty MACCHANGER_OUI_FILE counts as unset.
    #[arg(
        long,
        value_name = "PATH",
        env = "MACCHANGER_OUI_FILE",
        value_parser = OsStringValueParser::new().map(PathBuf::from)
    )]
    pub oui_file: Option<PathBuf>,
}

impl Cli {
    /// The OUI file to load, if one was given. An empty path means none.
    pub fn oui_file(&self) -> Option<&std::path::Path> {
        self.oui_file
            .as_deref()
            .filter(|p| !p.as_os_str().is_empty())
    }

    pub fn change(&self) -> Option<Change> {
        if self.random {
            Some(Change::Random { bia: self.bia })
        } else if self.ending {
            Some(Change::Ending)
        } else if self.another {
            Some(Change::Another)
        } else if self.any {
            Some(Change::AnyVendor)
        } else if self.permanent {
            Some(Change::Permanent)
        } else {
            self.mac.map(Change::Set)
        }
    }
}

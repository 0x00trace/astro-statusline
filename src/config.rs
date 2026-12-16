//! Which segments the status line shows, in what order, and the style of each, read from
//! `config.toml` in the user's config directory. Every key is optional and falls back to the
//! default.

use std::fs;
use std::io;
use std::marker::PhantomData;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

use serde::Deserialize;
use serde::de::{self, DeserializeSeed, Deserializer, MapAccess, SeqAccess};
use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};

use crate::dirs;
use crate::history;
use crate::render::SeparatorStyle;
use crate::segments::{Item, Kind, Measure, SPECS, Spec};
use crate::style::Style;
use crate::template::Template;

/// Every key at its default, as the README documents them. The editor shows a key the file leaves
/// out with its text from here.
pub const DEFAULTS: &str = r##"# The segments to show, left to right. Leave one out to hide it. five_hour, the 5-hour limit,
# is left out while Claude Code doesn't send one; add it to show it again. repo, the repository,
# worktree, pr, the open pull request, session, the effort and other session details, cache, the
# prompt cache, vim, the vim mode, and spend_limit, a Claude apps gateway's spend limit, are left
# out too; add them to show them.
segments = ["model", "directory", "branch", "context", "seven_day", "cost"]
# Or several rows, top to bottom, instead of segments:
# lines = [["model", "directory", "branch"], ["context", "seven_day", "cost"]]
# "fill" in a row pushes the segments after it to the right edge.

# Segments that drop first when a row is too wide, in this order. The rest drop in the default
# order: cost, cache, repo, session, seven_day, pr, spend_limit, five_hour, worktree, branch,
# directory, vim, model, and context last. Each leaves out its [ ] groups, last first, before it
# drops.
drop_order = []
# The same number as the padding in Claude Code's statusLine settings, which takes that many
# columns at each end of the line, so a row is fitted to the room that's left.
padding = 0
# Make the pr, repo, and directory segments links, which open the pull request, the repository's
# page, and the directory on Ctrl+click (Cmd+click on macOS), in terminals with OSC 8 links. tmux
# and SSH can strip them.
links = false
# Line the rows up as one block: each row's left side is widened to the widest left side of any
# row, and its right side, after a fill, to the widest right side, in the background of the
# segment it widens.
align = false

[colors]
model = "cyan"
session = "yellow"
directory = "blue"
repo = "bright_blue"
branch = "magenta"
worktree = "bright_magenta"
pr = "bright_cyan"
# usage takes the usage color below, by how much is used.
context = "usage"
five_hour = "usage"
seven_day = "usage"
spend_limit = "usage"
cost = "dim"
cache = "bright_green"
vim = "bold"
separator = "dim"
# Context and rate-limit percentages: low, medium, and high, as [thresholds] sets them.
usage_low = "green"
usage_medium = "yellow"
usage_high = "red"

# Where each percentage turns from low to medium, and from medium to high.
[thresholds]
context = [50, 80]
five_hour = [50, 80]
seven_day = [50, 80]
spend_limit = [50, 80]

# Show a segment only from this value up: a percent for context, five_hour, seven_day, and
# spend_limit, and dollars for cost, such as seven_day = 50 or cost = 1.0. A segment not named here
# always shows.
[show_from]

# The most columns a segment may take, such as branch = 20. Past it, the segment leaves out its
# [ ] groups, last first, and is cut short with … if that isn't enough. A segment not named here
# takes what it needs.
[max_width]

[format]
# Or a list, one for each row, such as [" │ ", " · "]. Rows past its end take the last.
separator = " │ "
model = "{name}"
session = "{effort}[ {fast}]"
directory = "{name}"
repo = "{owner}/{name}"
branch = "{branch}"
worktree = "wt {name}"
pr = "PR #{number}[ {review_state}]"
context = "ctx {percent}"
five_hour = "5h {percent}"
seven_day = "7d {percent}"
spend_limit = "spend {percent}"
cost = "{usd}"
cache = "cache {state}[ {expires_in}]"
vim = "{mode}"

[directory]
# How the directory segment's {name} shows the current directory: "name" for its last part,
# "path" for all of it, "home" for the path with ~ for your home directory, "relative" for the
# path from the directory Claude Code started in, or "last 2" for its last 2 parts.
mode = "name"

[context]
# What the context segment's {percent}, {bar}, and {graph} count against: "compact" for the
# auto-compact window, as Claude Code counts it, or "full" for the whole context window, with
# [bar] marker where auto-compact starts.
scale = "compact"
# The auto-compact window: "auto" works it out from what Claude Code sends, a number of tokens
# such as 400000 or "400k" sets it, and "off" counts the whole window, as with auto-compact off.
compact_window = "auto"

[bar]
width = 10
full = "█"
empty = "░"
marker = "┃"

[graph]
width = 8
chars = "▁▂▃▄▅▆▇█"
"##;

#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Config {
    /// One row of segments, left to right.
    pub segments: Option<Vec<Item>>,
    /// Several rows, each a list of segments, top to bottom. Set this or `segments`, not both.
    pub lines: Option<Vec<Vec<Item>>>,
    /// Segments that drop first on a narrow terminal, in this order, ahead of the rest.
    pub drop_order: Vec<Kind>,
    /// The `padding` in Claude Code's status line settings, which takes that many columns at each
    /// end of the line. The command can't see it, so the config repeats it.
    #[serde(deserialize_with = "padding")]
    pub padding: u16,
    /// Whether segments with somewhere to link to are OSC 8 links.
    pub links: bool,
    /// Whether each side of a row is widened to the widest that side is in any row.
    pub align: bool,
    pub colors: Colors,
    pub thresholds: Thresholds,
    pub show_from: ShowFrom,
    pub max_width: MaxWidth,
    pub format: Format,
    pub directory: Directory,
    pub context: Context,
    pub bar: Bar,
    pub graph: Graph,
}

/// How the context segment counts how full the context window is.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Context {
    #[serde(deserialize_with = "context_scale")]
    pub scale: ContextScale,
    #[serde(deserialize_with = "compact_window")]
    pub compact_window: CompactWindow,
}

/// What the context segment's `{percent}`, `{bar}`, and `{graph}` count against.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum ContextScale {
    /// The auto-compact window, as Claude Code's `used_percentage` counts it.
    #[default]
    Compact,
    /// The whole context window.
    Full,
}

impl std::fmt::Display for ContextScale {
    /// The scale as `[context] scale` writes it.
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str(match self {
            ContextScale::Compact => "compact",
            ContextScale::Full => "full",
        })
    }
}

fn context_scale<'de, D: Deserializer<'de>>(deserializer: D) -> Result<ContextScale, D::Error> {
    parse_context_scale(&String::deserialize(deserializer)?).map_err(de::Error::custom)
}

/// Reads `[context] scale`.
pub fn parse_context_scale(text: &str) -> Result<ContextScale, String> {
    match text.trim().to_ascii_lowercase().as_str() {
        "compact" => Ok(ContextScale::Compact),
        "full" => Ok(ContextScale::Full),
        _ => Err(format!(
            "context scale {text:?} isn't \"compact\" or \"full\""
        )),
    }
}

/// The auto-compact window.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum CompactWindow {
    /// Worked out from what Claude Code sends.
    #[default]
    Auto,
    /// None: everything counts against the whole window.
    Off,
    /// This many tokens.
    Tokens(u64),
}

impl std::fmt::Display for CompactWindow {
    /// The window as `[context] compact_window` writes it.
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self {
            CompactWindow::Auto => f.write_str("auto"),
            CompactWindow::Off => f.write_str("off"),
            CompactWindow::Tokens(tokens) => write!(f, "{tokens}"),
        }
    }
}

/// The fewest and most tokens `[context] compact_window` takes.
const COMPACT_WINDOW_RANGE: std::ops::RangeInclusive<u64> = 1_000..=1_000_000_000;

fn compact_window<'de, D: Deserializer<'de>>(deserializer: D) -> Result<CompactWindow, D::Error> {
    struct Visitor;

    impl de::Visitor<'_> for Visitor {
        type Value = CompactWindow;

        fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
            f.write_str("\"auto\", \"off\", or a number of tokens")
        }

        fn visit_str<E: de::Error>(self, text: &str) -> Result<CompactWindow, E> {
            parse_compact_window(text).map_err(E::custom)
        }

        fn visit_i64<E: de::Error>(self, tokens: i64) -> Result<CompactWindow, E> {
            parse_compact_window(&tokens.to_string()).map_err(E::custom)
        }

        fn visit_u64<E: de::Error>(self, tokens: u64) -> Result<CompactWindow, E> {
            parse_compact_window(&tokens.to_string()).map_err(E::custom)
        }
    }

    deserializer.deserialize_any(Visitor)
}

/// `number`, written in decimal with at most one point, times `unit`, when that's a whole number.
/// Only digits, underscores, and a point read, so "inf", "1e5", and "-4" don't.
fn decimal_times(number: &str, unit: u128) -> Option<u128> {
    // Underscores group digits, as in TOML's 400_000.
    let number = number.replace('_', "");
    let (whole, fraction) = number.split_once('.').unwrap_or((&number, ""));
    let digits = format!("{whole}{fraction}");
    // At most 18 digits, so nothing below overflows.
    if digits.is_empty() || digits.len() > 18 || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let scaled = digits.parse::<u128>().ok()? * unit;
    let divisor = 10u128.pow(fraction.len() as u32);
    scaled.is_multiple_of(divisor).then_some(scaled / divisor)
}

/// Reads `[context] compact_window`: `auto`, `off`, or a number of tokens, which can end in `k`
/// for thousands or `M` for millions, as in `400k` or `1.5M`.
pub fn parse_compact_window(text: &str) -> Result<CompactWindow, String> {
    let lower = text.trim().to_ascii_lowercase();
    match lower.as_str() {
        "auto" => return Ok(CompactWindow::Auto),
        "off" => return Ok(CompactWindow::Off),
        _ => {}
    }
    let (number, unit) = if let Some(number) = lower.strip_suffix('k') {
        (number, 1_000)
    } else if let Some(number) = lower.strip_suffix('m') {
        (number, 1_000_000)
    } else {
        (lower.as_str(), 1)
    };
    let tokens = decimal_times(number.trim_end(), unit)
        .and_then(|tokens| u64::try_from(tokens).ok())
        .filter(|tokens| COMPACT_WINDOW_RANGE.contains(tokens));
    tokens.map(CompactWindow::Tokens).ok_or_else(|| {
        format!(
            "compact_window {text:?} isn't \"auto\", \"off\", or a whole number of tokens from \
             1000 to 1000000000, such as 400000 or \"400k\""
        )
    })
}

/// How the directory segment shows the current directory.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Directory {
    #[serde(deserialize_with = "directory_mode")]
    pub mode: DirectoryMode,
}

/// What the directory segment's `{name}` draws.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum DirectoryMode {
    /// The last part of the path.
    #[default]
    Name,
    /// The whole path.
    Path,
    /// The path with `~` for the home directory.
    Home,
    /// The path from `workspace.project_dir`.
    Relative,
    /// The last parts of the path, this many of them, from 1 up.
    Last(usize),
}

impl std::fmt::Display for DirectoryMode {
    /// The mode as `[directory] mode` writes it.
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self {
            DirectoryMode::Name => f.write_str("name"),
            DirectoryMode::Path => f.write_str("path"),
            DirectoryMode::Home => f.write_str("home"),
            DirectoryMode::Relative => f.write_str("relative"),
            DirectoryMode::Last(count) => write!(f, "last {count}"),
        }
    }
}

fn directory_mode<'de, D: Deserializer<'de>>(deserializer: D) -> Result<DirectoryMode, D::Error> {
    parse_directory_mode(&String::deserialize(deserializer)?).map_err(de::Error::custom)
}

/// Reads `[directory] mode`.
pub fn parse_directory_mode(text: &str) -> Result<DirectoryMode, String> {
    let lower = text.trim().to_ascii_lowercase();
    let words: Vec<&str> = lower.split_whitespace().collect();
    match words[..] {
        ["name"] => return Ok(DirectoryMode::Name),
        ["path"] => return Ok(DirectoryMode::Path),
        ["home"] => return Ok(DirectoryMode::Home),
        ["relative"] => return Ok(DirectoryMode::Relative),
        ["last", count] => {
            if let Some(count) = count.parse().ok().filter(|&count: &usize| count >= 1) {
                return Ok(DirectoryMode::Last(count));
            }
        }
        _ => {}
    }
    Err(format!(
        "directory mode {text:?} isn't \"name\", \"path\", \"home\", \"relative\", or \"last\" \
         and a number from 1 up, such as \"last 2\""
    ))
}

/// A value for some or all segments, at each segment's place in `SPECS`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PerSegment<T>(Vec<Option<T>>);

impl<T> PerSegment<T> {
    /// Each segment's value from its spec.
    fn from_specs(value: impl Fn(&Spec) -> Option<T>) -> Self {
        PerSegment(SPECS.iter().map(value).collect())
    }

    pub fn get(&self, kind: Kind) -> Option<&T> {
        self.0[kind as usize].as_ref()
    }

    pub fn set(&mut self, kind: Kind, value: T) {
        self.0[kind as usize] = Some(value);
    }
}

impl<T> Default for PerSegment<T> {
    fn default() -> Self {
        PerSegment::from_specs(|_| None)
    }
}

/// A config table whose keys are segment names, and perhaps a few other keys.
trait SegmentTable: Default {
    /// The struct's name, for serde.
    const NAME: &'static str;

    /// Whether the table has a key for segment `kind`.
    fn has(kind: Kind) -> bool;

    /// Every key, in the order an unknown key's error lists them.
    fn keys() -> &'static [&'static str];

    /// Reads the value of segment `kind`'s key.
    fn read_segment<'de, D: Deserializer<'de>>(
        &mut self,
        kind: Kind,
        value: D,
    ) -> Result<(), D::Error>;

    /// Reads the value of `key`, one of `keys` that isn't a segment.
    fn read_other<'de, D: Deserializer<'de>>(
        &mut self,
        key: &str,
        value: D,
    ) -> Result<(), D::Error> {
        let _ = (key, value);
        unreachable!("the table has no other keys")
    }
}

/// The names of the segments `has` takes, with `before` ahead of them and `after` behind.
fn table_keys(
    has: fn(Kind) -> bool,
    before: &[&'static str],
    after: &[&'static str],
) -> Vec<&'static str> {
    let segments = Kind::ALL
        .into_iter()
        .filter(|&kind| has(kind))
        .map(Kind::name);
    before
        .iter()
        .copied()
        .chain(segments)
        .chain(after.iter().copied())
        .collect()
}

/// Reads a segment table, starting from its defaults, as serde's derive would read a struct with
/// a field for each key: a table, or a list of values in the keys' order.
fn read_table<'de, D: Deserializer<'de>, T: SegmentTable>(deserializer: D) -> Result<T, D::Error> {
    struct Table<T>(PhantomData<T>);

    impl<'de, T: SegmentTable> de::Visitor<'de> for Table<T> {
        type Value = T;

        fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
            write!(f, "struct {}", T::NAME)
        }

        fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<T, A::Error> {
            let mut table = T::default();
            while let Some(key) = map.next_key_seed(Key::<T>(PhantomData))? {
                map.next_value_seed(Value(&mut table, key))?;
            }
            Ok(table)
        }

        fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<T, A::Error> {
            let mut table = T::default();
            for &key in T::keys() {
                if seq.next_element_seed(Value(&mut table, key))?.is_none() {
                    break;
                }
            }
            Ok(table)
        }
    }

    /// A key, checked as it's read so a mistake is reported at the key.
    struct Key<T>(PhantomData<T>);

    impl<'de, T: SegmentTable> DeserializeSeed<'de> for Key<T> {
        type Value = &'static str;

        fn deserialize<D: Deserializer<'de>>(
            self,
            deserializer: D,
        ) -> Result<Self::Value, D::Error> {
            deserializer.deserialize_identifier(self)
        }
    }

    impl<'de, T: SegmentTable> de::Visitor<'de> for Key<T> {
        type Value = &'static str;

        fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
            f.write_str("field identifier")
        }

        fn visit_str<E: de::Error>(self, key: &str) -> Result<Self::Value, E> {
            let keys = T::keys();
            keys.iter()
                .find(|known| **known == key)
                .copied()
                .ok_or_else(|| E::unknown_field(key, keys))
        }
    }

    /// The value of a key, read into the table.
    struct Value<'a, T>(&'a mut T, &'static str);

    impl<'de, T: SegmentTable> DeserializeSeed<'de> for Value<'_, T> {
        type Value = ();

        fn deserialize<D: Deserializer<'de>>(self, deserializer: D) -> Result<(), D::Error> {
            let Value(table, key) = self;
            match Kind::from_name(key) {
                Some(kind) if T::has(kind) => table.read_segment(kind, deserializer),
                _ => table.read_other(key, deserializer),
            }
        }
    }

    deserializer.deserialize_struct(T::NAME, T::keys(), Table(PhantomData))
}

/// Reads `value` as a `T` and checks it, so a mistake is reported at the value.
fn checked<'de, D: Deserializer<'de>, T: Deserialize<'de>, U>(
    value: D,
    check: impl FnOnce(T) -> Result<U, String>,
) -> Result<U, D::Error> {
    check(T::deserialize(value)?).map_err(de::Error::custom)
}

/// The most columns each segment may take; a longer one is cut short with an ellipsis. A segment
/// without one takes what it needs.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MaxWidth(PerSegment<u16>);

impl MaxWidth {
    pub fn get(&self, kind: Kind) -> Option<u16> {
        self.0.get(kind).copied()
    }
}

impl SegmentTable for MaxWidth {
    const NAME: &'static str = "MaxWidth";

    fn has(_: Kind) -> bool {
        true
    }

    fn keys() -> &'static [&'static str] {
        static KEYS: LazyLock<Vec<&str>> = LazyLock::new(|| table_keys(MaxWidth::has, &[], &[]));
        &KEYS
    }

    fn read_segment<'de, D: Deserializer<'de>>(
        &mut self,
        kind: Kind,
        value: D,
    ) -> Result<(), D::Error> {
        self.0.set(kind, checked(value, check_max_width)?);
        Ok(())
    }
}

impl<'de> Deserialize<'de> for MaxWidth {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        read_table(deserializer)
    }
}

/// Checks a `[max_width]` value.
pub fn check_max_width(width: u64) -> Result<u16, String> {
    u16::try_from(width)
        .ok()
        .filter(|width| (1..=500).contains(width))
        .ok_or_else(|| format!("max_width {width} isn't from 1 to 500"))
}

/// The value from which a segment shows: a percent for a percentage, dollars for dollars. A
/// segment without one always shows.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ShowFrom(PerSegment<f64>);

impl ShowFrom {
    /// Whether `kind` shows at `value`.
    pub fn shows(&self, kind: Kind, value: f64) -> bool {
        self.0.get(kind).is_none_or(|&from| value >= from)
    }
}

impl SegmentTable for ShowFrom {
    const NAME: &'static str = "ShowFrom";

    fn has(kind: Kind) -> bool {
        kind.spec().measure != Measure::Text
    }

    fn keys() -> &'static [&'static str] {
        static KEYS: LazyLock<Vec<&str>> = LazyLock::new(|| table_keys(ShowFrom::has, &[], &[]));
        &KEYS
    }

    fn read_segment<'de, D: Deserializer<'de>>(
        &mut self,
        kind: Kind,
        value: D,
    ) -> Result<(), D::Error> {
        self.0.set(kind, checked(value, check_show_from)?);
        Ok(())
    }
}

impl<'de> Deserialize<'de> for ShowFrom {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        read_table(deserializer)
    }
}

/// Checks a `[show_from]` value.
pub fn check_show_from(value: f64) -> Result<f64, String> {
    if value.is_finite() && value >= 0.0 {
        Ok(value)
    } else {
        Err(format!("show_from {value} isn't a number from 0 up"))
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Colors {
    /// Every segment's style.
    segments: PerSegment<Style>,
    pub separator: SeparatorStyle,
    /// Percentages below their medium threshold.
    pub usage_low: Style,
    /// Percentages from their medium threshold up to their high one.
    pub usage_medium: Style,
    /// Percentages from their high threshold up.
    pub usage_high: Style,
}

impl Colors {
    /// The style of segment `kind`.
    pub fn get(&self, kind: Kind) -> &Style {
        self.segments.get(kind).expect("every segment has a style")
    }

    pub fn set(&mut self, kind: Kind, style: Style) {
        self.segments.set(kind, style);
    }
}

impl SegmentTable for Colors {
    const NAME: &'static str = "Colors";

    fn has(_: Kind) -> bool {
        true
    }

    fn keys() -> &'static [&'static str] {
        static KEYS: LazyLock<Vec<&str>> = LazyLock::new(|| {
            table_keys(
                Colors::has,
                &[],
                &["separator", "usage_low", "usage_medium", "usage_high"],
            )
        });
        &KEYS
    }

    fn read_segment<'de, D: Deserializer<'de>>(
        &mut self,
        kind: Kind,
        value: D,
    ) -> Result<(), D::Error> {
        let style = checked(value, |style: Style| {
            // A segment without a percentage has no usage color to take.
            if !kind.has_usage() {
                check_plain_style(&style)?;
            }
            Ok(style)
        })?;
        self.set(kind, style);
        Ok(())
    }

    fn read_other<'de, D: Deserializer<'de>>(
        &mut self,
        key: &str,
        value: D,
    ) -> Result<(), D::Error> {
        let plain = |style: Style| check_plain_style(&style).map(|()| style);
        match key {
            "separator" => {
                self.separator = checked(value, |text: String| parse_separator_style(&text))?;
            }
            "usage_low" => self.usage_low = checked(value, plain)?,
            "usage_medium" => self.usage_medium = checked(value, plain)?,
            "usage_high" => self.usage_high = checked(value, plain)?,
            _ => unreachable!("{key} isn't one of Colors::keys"),
        }
        Ok(())
    }
}

impl<'de> Deserialize<'de> for Colors {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        read_table(deserializer)
    }
}

/// Reads `colors.separator`: a style, or `powerline`.
pub fn parse_separator_style(text: &str) -> Result<SeparatorStyle, String> {
    if text.trim().eq_ignore_ascii_case("powerline") {
        return Ok(SeparatorStyle::Powerline);
    }
    let style: Style = text.parse()?;
    check_plain_style(&style)?;
    Ok(SeparatorStyle::Styled(style))
}

/// Checks a style drawn without a percentage, which has no usage color to take.
pub fn check_plain_style(style: &Style) -> Result<(), String> {
    if style.uses_usage() {
        let percentages: Vec<&str> = Kind::ALL
            .into_iter()
            .filter(|kind| kind.has_usage())
            .map(Kind::name)
            .collect();
        return Err(format!(
            "usage is only for the {} styles and templates",
            listed(&percentages)
        ));
    }
    Ok(())
}

/// `names` as a sentence lists them: `a`, `a and b`, or `a, b, and c`.
fn listed(names: &[&str]) -> String {
    match names {
        [] => String::new(),
        [one] => one.to_string(),
        [first, second] => format!("{first} and {second}"),
        [rest @ .., last] => format!("{}, and {last}", rest.join(", ")),
    }
}

/// Where each percentage segment turns from its low to its medium usage color, and from medium to
/// high, as whole percents.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Thresholds(PerSegment<[u8; 2]>);

impl Default for Thresholds {
    fn default() -> Self {
        Thresholds(PerSegment::from_specs(|spec| {
            (spec.measure == Measure::Percent).then_some([50, 80])
        }))
    }
}

impl Thresholds {
    /// The thresholds for `kind`, or `None` for a segment without a percentage.
    pub fn get(&self, kind: Kind) -> Option<[u8; 2]> {
        self.0.get(kind).copied()
    }
}

impl SegmentTable for Thresholds {
    const NAME: &'static str = "Thresholds";

    fn has(kind: Kind) -> bool {
        kind.has_usage()
    }

    fn keys() -> &'static [&'static str] {
        static KEYS: LazyLock<Vec<&str>> = LazyLock::new(|| table_keys(Thresholds::has, &[], &[]));
        &KEYS
    }

    fn read_segment<'de, D: Deserializer<'de>>(
        &mut self,
        kind: Kind,
        value: D,
    ) -> Result<(), D::Error> {
        let pair = checked(value, |pair: Vec<i64>| check_thresholds(&pair))?;
        self.0.set(kind, pair);
        Ok(())
    }
}

impl<'de> Deserialize<'de> for Thresholds {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        read_table(deserializer)
    }
}

/// Checks a pair of thresholds: two whole percents, the first no larger than the second.
pub fn check_thresholds(pair: &[i64]) -> Result<[u8; 2], String> {
    let percent = |value: i64| u8::try_from(value).ok().filter(|value| *value <= 100);
    match *pair {
        [medium, high] => match (percent(medium), percent(high)) {
            (Some(medium), Some(high)) if medium <= high => Ok([medium, high]),
            _ => Err(format!(
                "thresholds [{medium}, {high}] must be from 0 to 100, the first no larger than \
                 the second"
            )),
        },
        _ => Err(format!(
            "thresholds need two numbers, such as [50, 80], not {}",
            pair.len()
        )),
    }
}

/// The text of each part of the line. Each segment's template is checked against the
/// placeholders that segment has, so a mistake is reported with its line and column.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Format {
    /// Drawn between segments, in `colors.separator`.
    pub separator: Separators,
    /// Every segment's template.
    templates: PerSegment<Template>,
}

impl SegmentTable for Format {
    const NAME: &'static str = "Format";

    fn has(_: Kind) -> bool {
        true
    }

    fn keys() -> &'static [&'static str] {
        static KEYS: LazyLock<Vec<&str>> =
            LazyLock::new(|| table_keys(Format::has, &["separator"], &[]));
        &KEYS
    }

    fn read_segment<'de, D: Deserializer<'de>>(
        &mut self,
        kind: Kind,
        value: D,
    ) -> Result<(), D::Error> {
        let template = checked(value, |text: String| kind.parse_template(&text))?;
        self.set(kind, template);
        Ok(())
    }

    fn read_other<'de, D: Deserializer<'de>>(
        &mut self,
        key: &str,
        value: D,
    ) -> Result<(), D::Error> {
        match key {
            "separator" => self.separator = Separators::deserialize(value)?,
            _ => unreachable!("{key} isn't one of Format::keys"),
        }
        Ok(())
    }
}

impl<'de> Deserialize<'de> for Format {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        read_table(deserializer)
    }
}

/// The separator of each row, written as one text for every row or a list with one per row.
/// Rows past the end of the list take its last.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Separators(Vec<String>);

impl<'de> Deserialize<'de> for Separators {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct Visitor;

        impl<'de> de::Visitor<'de> for Visitor {
            type Value = Separators;

            fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
                f.write_str("text, or a list of text with one for each row")
            }

            fn visit_str<E: de::Error>(self, text: &str) -> Result<Separators, E> {
                Ok(Separators(vec![text.to_string()]))
            }

            fn visit_seq<A: de::SeqAccess<'de>>(self, mut seq: A) -> Result<Separators, A::Error> {
                let mut list = Vec::new();
                while let Some(text) = seq.next_element::<String>()? {
                    list.push(text);
                }
                if list.is_empty() {
                    return Err(de::Error::custom(
                        "format.separator is an empty list; give at least one",
                    ));
                }
                Ok(Separators(list))
            }
        }

        deserializer.deserialize_any(Visitor)
    }
}

impl Separators {
    /// The separator of row `index`, counted from 0.
    pub fn row(&self, index: usize) -> &str {
        self.0
            .get(index)
            .or(self.0.last())
            .expect("there is at least one")
    }
}

fn padding<'de, D: Deserializer<'de>>(deserializer: D) -> Result<u16, D::Error> {
    check_padding(u64::deserialize(deserializer)?).map_err(de::Error::custom)
}

/// Checks `padding`.
pub fn check_padding(padding: u64) -> Result<u16, String> {
    u16::try_from(padding)
        .ok()
        .filter(|padding| *padding <= 100)
        .ok_or_else(|| format!("padding {padding} isn't from 0 to 100"))
}

/// How `{bar}` is drawn.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Bar {
    /// Cells in the bar, from 1 to 100.
    #[serde(deserialize_with = "bar_width")]
    pub width: u8,
    /// The cell for each filled step, one column wide.
    #[serde(deserialize_with = "cell")]
    pub full: String,
    /// The cell for each step not yet filled, one column wide.
    #[serde(deserialize_with = "cell")]
    pub empty: String,
    /// On a rate-limit bar, the cell for where usage would be by now at an even pace to 100% at
    /// the reset, one column wide.
    #[serde(deserialize_with = "cell")]
    pub marker: String,
}

/// How `{graph}` is drawn.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Graph {
    /// The most recent samples shown, one cell each, from 1 to 64.
    #[serde(deserialize_with = "graph_width")]
    pub width: u8,
    /// The cells from lowest to highest, each one column wide.
    #[serde(deserialize_with = "graph_chars")]
    pub chars: Vec<char>,
}

impl Config {
    /// The rows of segments to show, top to bottom. With neither `segments` nor `lines` set, that's
    /// the default layout, `Item::DEFAULT`.
    pub fn rows(&self) -> Vec<Vec<Kind>> {
        self.layout()
            .into_iter()
            .map(|row| row.iter().filter_map(|item| item.kind()).collect())
            .collect()
    }

    /// The rows to draw, top to bottom, with any `fill` in them.
    pub fn layout(&self) -> Vec<&[Item]> {
        match (&self.segments, &self.lines) {
            (Some(segments), _) => vec![segments],
            (None, Some(lines)) => lines.iter().map(Vec::as_slice).collect(),
            (None, None) => vec![&Item::DEFAULT],
        }
    }

    /// Where `kind` stands when a row is too wide: lower drops first. The segments in `drop_order`
    /// come first, in its order, and the rest follow in their default order.
    pub fn priority(&self, kind: Kind) -> u8 {
        match self.drop_order.iter().position(|&listed| listed == kind) {
            // Below every default priority, which start at 40.
            Some(index) => index as u8,
            None => kind.default_priority(),
        }
    }

    /// Every segment in the order they drop on a narrow terminal, first to last.
    pub fn drop_sequence(&self) -> Vec<Kind> {
        let mut kinds = Kind::ALL.to_vec();
        kinds.sort_by_key(|&kind| self.priority(kind));
        kinds
    }

    /// Whether any row shows `kind`.
    pub fn shows(&self, kind: Kind) -> bool {
        self.rows().into_iter().flatten().any(|shown| shown == kind)
    }

    /// Whether any segment shown uses a placeholder that needs the session's history, such as a
    /// graph.
    pub fn needs_history(&self) -> bool {
        self.rows().into_iter().flatten().any(|kind| {
            let template = self.format.template(kind);
            kind.spec().history.iter().any(|name| template.uses(name))
        })
    }
}

impl Format {
    /// The template for `kind`.
    pub fn template(&self, kind: Kind) -> &Template {
        self.templates
            .get(kind)
            .expect("every segment has a template")
    }

    pub fn set(&mut self, kind: Kind, template: Template) {
        self.templates.set(kind, template);
    }
}

impl Default for Graph {
    fn default() -> Self {
        Graph {
            width: 8,
            chars: "▁▂▃▄▅▆▇█".chars().collect(),
        }
    }
}

fn graph_width<'de, D: Deserializer<'de>>(deserializer: D) -> Result<u8, D::Error> {
    check_graph_width(u64::deserialize(deserializer)?).map_err(de::Error::custom)
}

/// Checks `[graph] width`.
pub fn check_graph_width(width: u64) -> Result<u8, String> {
    u8::try_from(width)
        .ok()
        .filter(|width| (1..=history::MAX_SAMPLES as u8).contains(width))
        .ok_or_else(|| {
            format!(
                "graph width {width} isn't from 1 to {}",
                history::MAX_SAMPLES
            )
        })
}

fn graph_chars<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Vec<char>, D::Error> {
    check_graph_chars(&String::deserialize(deserializer)?).map_err(de::Error::custom)
}

/// Checks `[graph] chars`.
pub fn check_graph_chars(text: &str) -> Result<Vec<char>, String> {
    let chars: Vec<char> = text.chars().collect();
    if chars.len() < 2 || chars.iter().any(|&c| c.width() != Some(1)) {
        return Err(format!(
            "graph chars {text:?} must be 2 or more characters, each one column wide, such as \
             \"▁▂▃▄▅▆▇█\""
        ));
    }
    Ok(chars)
}

impl Default for Bar {
    fn default() -> Self {
        Bar {
            width: 10,
            full: "█".to_string(),
            empty: "░".to_string(),
            marker: "┃".to_string(),
        }
    }
}

fn bar_width<'de, D: Deserializer<'de>>(deserializer: D) -> Result<u8, D::Error> {
    check_bar_width(u64::deserialize(deserializer)?).map_err(de::Error::custom)
}

/// Checks `[bar] width`.
pub fn check_bar_width(width: u64) -> Result<u8, String> {
    u8::try_from(width)
        .ok()
        .filter(|width| (1..=100).contains(width))
        .ok_or_else(|| format!("bar width {width} isn't from 1 to 100"))
}

fn cell<'de, D: Deserializer<'de>>(deserializer: D) -> Result<String, D::Error> {
    let text = String::deserialize(deserializer)?;
    check_cell(&text).map_err(de::Error::custom)?;
    Ok(text)
}

/// Checks one cell of a bar: text exactly one column wide, so every cell takes the same room and
/// the line doesn't shift as a value changes.
pub fn check_cell(text: &str) -> Result<(), String> {
    if text.width() != 1 || text.chars().any(char::is_control) {
        return Err(format!(
            "{text:?} isn't one column wide; a cell is a single character such as \"█\" or \"#\""
        ));
    }
    Ok(())
}

impl Default for Format {
    fn default() -> Self {
        Format {
            separator: Separators(vec![" │ ".to_string()]),
            templates: PerSegment::from_specs(|spec| {
                Some(
                    spec.kind
                        .parse_template(spec.template)
                        .expect("default templates parse"),
                )
            }),
        }
    }
}

impl Default for Colors {
    fn default() -> Self {
        let style = |text: &str| text.parse().expect("default styles parse");
        Colors {
            segments: PerSegment::from_specs(|spec| Some(style(spec.style))),
            separator: SeparatorStyle::Styled(style("dim")),
            usage_low: style("green"),
            usage_medium: style("yellow"),
            usage_high: style("red"),
        }
    }
}

/// Where the config file is, or `None` without a usable home or config directory.
pub fn path() -> Option<PathBuf> {
    dirs::config().map(|dir| dir.join("config.toml"))
}

/// Reads the config file, or the defaults when there is none. An error names the file and what
/// is wrong with it.
pub fn load() -> Result<Config, String> {
    path().map_or_else(|| Ok(Config::default()), |path| read(&path))
}

fn read(path: &Path) -> Result<Config, String> {
    let text = match fs::read_to_string(path) {
        Ok(text) => text,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Config::default()),
        Err(error) => return Err(format!("{}: {error}", path.display())),
    };
    parse(&text).map_err(|error| format!("{}: {error}", path.display()))
}

/// Checks `drop_order`: each segment at most once.
pub fn check_drop_order(kinds: &[Kind]) -> Result<(), String> {
    for (i, kind) in kinds.iter().enumerate() {
        if kinds[..i].contains(kind) {
            return Err(format!("drop_order names {} twice", kind.name()));
        }
    }
    Ok(())
}

/// Parses the text of a config file.
pub fn parse(text: &str) -> Result<Config, String> {
    // A parse error ends in a newline.
    let config: Config =
        toml::from_str(text).map_err(|error| error.to_string().trim_end().to_string())?;
    if config.segments.is_some() && config.lines.is_some() {
        return Err("set segments or lines, not both".to_string());
    }
    check_drop_order(&config.drop_order)?;
    if config
        .layout()
        .iter()
        .any(|row| row.iter().filter(|item| **item == Item::Fill).count() > 1)
    {
        return Err("a row has more than one fill".to_string());
    }
    Ok(config)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn style(text: &str) -> Style {
        text.parse().unwrap()
    }

    #[test]
    fn the_documented_defaults_are_the_defaults() {
        assert!(
            include_str!("../README.md").contains(&format!("```toml\n{DEFAULTS}```")),
            "the README's defaults differ from DEFAULTS"
        );
        let documented = parse(DEFAULTS).unwrap();
        assert_eq!(documented.rows(), Config::default().rows());
        assert_eq!(
            Config {
                segments: None,
                ..documented
            },
            Config::default()
        );
        assert_eq!(parse("").unwrap(), Config::default());
    }

    #[test]
    fn the_defaults_name_every_segment() {
        let defaults: toml::Table = DEFAULTS.parse().unwrap();
        let section = |name: &str| defaults[name].as_table().unwrap().clone();
        let (colors, format, thresholds) =
            (section("colors"), section("format"), section("thresholds"));
        for spec in &SPECS {
            let name = spec.name;
            assert_eq!(
                colors.get(name).and_then(|v| v.as_str()),
                Some(spec.style),
                "{name}"
            );
            assert_eq!(
                format.get(name).and_then(|v| v.as_str()),
                Some(spec.template),
                "{name}"
            );
            let percent = spec.measure == Measure::Percent;
            assert_eq!(thresholds.contains_key(name), percent, "{name}");
        }
        let shown: Vec<&str> = Item::DEFAULT.iter().map(|item| item.name()).collect();
        let segments: Vec<&str> = defaults["segments"]
            .as_array()
            .unwrap()
            .iter()
            .map(|name| name.as_str().unwrap())
            .collect();
        assert_eq!(segments, shown);
        // The comments that list segments, read as one line.
        let text = DEFAULTS.replace("\n# ", " ");
        let order: Vec<&str> = Config::default()
            .drop_sequence()
            .into_iter()
            .map(Kind::name)
            .collect();
        let (last, rest) = order.split_last().unwrap();
        let drop_order = format!("order: {}, and {last} last.", rest.join(", "));
        assert!(
            text.contains(&drop_order),
            "DEFAULTS should say {drop_order:?}"
        );
        let measured = |measure| -> Vec<&str> {
            SPECS
                .iter()
                .filter(|spec| spec.measure == measure)
                .map(|spec| spec.name)
                .collect()
        };
        let show_from = format!(
            "a percent for {}, and dollars for {},",
            listed(&measured(Measure::Percent)),
            listed(&measured(Measure::Dollars))
        );
        assert!(
            text.contains(&show_from),
            "DEFAULTS should say {show_from:?}"
        );
    }

    #[test]
    fn drops_the_listed_segments_first() {
        use Kind::*;
        let default = Config::default();
        assert_eq!(
            default.drop_sequence(),
            [
                Cost, Cache, Repo, Session, SevenDay, Pr, SpendLimit, FiveHour, Worktree, Branch,
                Directory, Vim, Model, Context
            ]
        );
        let config = parse("drop_order = [\"context\", \"branch\"]").unwrap();
        assert_eq!(
            config.drop_sequence(),
            [
                Context, Branch, Cost, Cache, Repo, Session, SevenDay, Pr, SpendLimit, FiveHour,
                Worktree, Directory, Vim, Model
            ]
        );
        assert!(config.priority(Context) < config.priority(Branch));
        assert!(config.priority(Branch) < config.priority(Cost));
        assert_eq!(config.priority(Model), Model.default_priority());
        let every: Vec<String> = Kind::ALL
            .iter()
            .rev()
            .map(|k| format!("{:?}", k.name()))
            .collect();
        let config = parse(&format!("drop_order = [{}]", every.join(", "))).unwrap();
        assert_eq!(
            config.drop_sequence(),
            Kind::ALL.iter().rev().copied().collect::<Vec<_>>()
        );
    }

    #[test]
    fn shows_a_segment_from_its_value_up() {
        let show_from = parse("show_from.seven_day = 50\nshow_from.cost = 1.5")
            .unwrap()
            .show_from;
        assert!(!show_from.shows(Kind::SevenDay, 49.9));
        assert!(show_from.shows(Kind::SevenDay, 50.0));
        assert!(!show_from.shows(Kind::Cost, 1.49));
        assert!(show_from.shows(Kind::Cost, 1.5));
        assert!(show_from.shows(Kind::Context, 0.0));
        assert!(show_from.shows(Kind::Model, 0.0));
    }

    #[test]
    fn reads_each_directory_mode() {
        let mode =
            |text: &str| parse(&format!("directory.mode = {text:?}")).map(|c| c.directory.mode);
        assert_eq!(Config::default().directory.mode, DirectoryMode::Name);
        assert_eq!(mode("name"), Ok(DirectoryMode::Name));
        assert_eq!(mode("path"), Ok(DirectoryMode::Path));
        assert_eq!(mode("home"), Ok(DirectoryMode::Home));
        assert_eq!(mode("relative"), Ok(DirectoryMode::Relative));
        assert_eq!(mode("last 1"), Ok(DirectoryMode::Last(1)));
        assert_eq!(mode(" Last  12 "), Ok(DirectoryMode::Last(12)));
        for text in ["name", "path", "home", "relative", "last 3"] {
            assert_eq!(parse_directory_mode(text).unwrap().to_string(), text);
        }
    }

    #[test]
    fn reads_the_context_scale_and_compact_window() {
        use CompactWindow::*;
        assert_eq!(
            Config::default().context,
            Context {
                scale: ContextScale::Compact,
                compact_window: Auto,
            }
        );
        let context = |text: &str| parse(text).unwrap().context;
        assert_eq!(
            context("context.scale = \" Full \"").scale,
            ContextScale::Full
        );
        let cases = [
            ("\"auto\"", Auto),
            ("\" OFF \"", Off),
            ("400000", Tokens(400_000)),
            ("400_000", Tokens(400_000)),
            ("\"400000\"", Tokens(400_000)),
            ("\"400k\"", Tokens(400_000)),
            ("\" 400 K \"", Tokens(400_000)),
            ("\"1.5M\"", Tokens(1_500_000)),
            ("\"1.1k\"", Tokens(1_100)),
            ("1000", Tokens(1_000)),
            ("\"1000M\"", Tokens(1_000_000_000)),
        ];
        for (text, expected) in cases {
            let window = context(&format!("context.compact_window = {text}")).compact_window;
            assert_eq!(window, expected, "{text}");
        }
        for scale in [ContextScale::Compact, ContextScale::Full] {
            assert_eq!(parse_context_scale(&scale.to_string()), Ok(scale));
        }
        for window in [Auto, Off, Tokens(400_000)] {
            assert_eq!(parse_compact_window(&window.to_string()), Ok(window));
        }
    }

    #[test]
    fn reads_thresholds_per_segment() {
        let config = parse("thresholds.context = [60, 85]\nthresholds.seven_day = [0, 0]").unwrap();
        assert_eq!(config.thresholds.get(Kind::Context), Some([60, 85]));
        assert_eq!(config.thresholds.get(Kind::FiveHour), Some([50, 80]));
        assert_eq!(config.thresholds.get(Kind::SevenDay), Some([0, 0]));
        assert_eq!(config.thresholds.get(Kind::Cost), None);
        assert_eq!(check_thresholds(&[100, 100]), Ok([100, 100]));
    }

    #[test]
    fn keys_left_out_keep_their_defaults() {
        let config = parse(
            r##"
            segments = ["context", "model"]
            colors.model = "bold #ff8700"
            "##,
        )
        .unwrap();
        assert_eq!(config.rows(), [[Kind::Context, Kind::Model]]);
        assert_eq!(*config.colors.get(Kind::Model), style("bold #ff8700"));
        assert_eq!(*config.colors.get(Kind::Branch), style("magenta"));
        assert_eq!(parse("segments = []").unwrap().rows(), [&[]]);
        assert_eq!(
            parse("format.separator = \"\"")
                .unwrap()
                .format
                .separator
                .row(0),
            ""
        );
    }

    #[test]
    fn reads_one_separator_or_one_per_row() {
        let separators = |text: &str| parse(text).unwrap().format.separator;
        let one = separators("format.separator = \" | \"");
        assert_eq!((one.row(0), one.row(5)), (" | ", " | "));
        let each = separators("format.separator = [\" | \", \" · \"]");
        assert_eq!(
            (each.row(0), each.row(1), each.row(2)),
            (" | ", " · ", " · ")
        );
        assert_eq!(Config::default().format.separator.row(3), " │ ");
    }

    #[test]
    fn reads_powerline_separators() {
        let separator = |text: &str| parse(text).unwrap().colors.separator;
        assert_eq!(
            separator("colors.separator = \"powerline\""),
            SeparatorStyle::Powerline
        );
        assert_eq!(
            separator("colors.separator = \" PowerLine \""),
            SeparatorStyle::Powerline
        );
        assert_eq!(
            separator("colors.separator = \"dim on blue\""),
            SeparatorStyle::Styled(style("dim on blue"))
        );
    }

    #[test]
    fn reads_the_padding() {
        assert_eq!(Config::default().padding, 0);
        assert_eq!(parse("padding = 3").unwrap().padding, 3);
        assert_eq!(check_padding(100), Ok(100));
    }

    #[test]
    fn lays_segments_out_in_rows() {
        use Kind::*;
        assert_eq!(
            Config::default().rows(),
            [[Model, Directory, Branch, Context, SevenDay, Cost]]
        );
        let filled = parse("segments = [\"model\", \"fill\", \"cost\"]").unwrap();
        assert_eq!(filled.rows(), [[Kind::Model, Kind::Cost]]);
        assert_eq!(
            filled.layout(),
            [[
                Item::Segment(Kind::Model),
                Item::Fill,
                Item::Segment(Kind::Cost)
            ]]
        );
        let config = parse("lines = [[\"model\", \"branch\"], [], [\"cost\"]]").unwrap();
        assert_eq!(
            config.rows(),
            [&[Kind::Model, Kind::Branch][..], &[], &[Kind::Cost]]
        );
        assert_eq!(parse("lines = []").unwrap().rows(), Vec::<&[Kind]>::new());
        assert_eq!(
            parse("segments = [\"model\"]\nlines = [[\"cost\"]]").unwrap_err(),
            "set segments or lines, not both"
        );
        assert!(
            parse("lines = [\"model\"]")
                .unwrap_err()
                .contains("invalid type")
        );
        let graph_below = "lines = [[\"model\"], [\"cost\"]]\nformat.cost = \"{graph}\"";
        assert!(parse(graph_below).unwrap().needs_history());
    }

    #[test]
    fn rejects_unknown_keys_segments_and_styles() {
        let cases = [
            ("colours.model = \"red\"", "unknown field `colours`"),
            ("colors.modle = \"red\"", "unknown field `modle`"),
            ("segments = [\"git\"]", "unknown variant `git`"),
            ("segments = \"model\"", "invalid type"),
            ("colors.model = \"purple\"", "unknown style \"purple\""),
            ("colors.model = 208", "invalid type"),
            ("format.separator = 1", "invalid type"),
            ("format.sep = \" \"", "unknown field `sep`"),
            (
                "format.model = \"{percent}\"",
                "unknown placeholder {percent}: expected {name}",
            ),
            (
                "format.cost = \"{percent}\"",
                "unknown placeholder {percent}: expected {usd}",
            ),
            ("format.context = \"ctx [{percent}\"", "has a [ with no ]"),
            ("format.context = 5", "invalid type"),
            ("bar.width = 0", "bar width 0 isn't from 1 to 100"),
            ("bar.width = 101", "bar width 101 isn't from 1 to 100"),
            (
                "bar.width = 4000000000",
                "bar width 4000000000 isn't from 1 to 100",
            ),
            ("bar.width = -1", "invalid value"),
            ("bar.full = \"\"", "isn't one column wide"),
            ("bar.full = \"==\"", "isn't one column wide"),
            ("bar.full = \"日\"", "isn't one column wide"),
            ("bar.empty = \"\\t\"", "isn't one column wide"),
            ("bar.marker = \"==\"", "isn't one column wide"),
            ("graph.width = 0", "graph width 0 isn't from 1 to 64"),
            ("graph.width = 65", "graph width 65 isn't from 1 to 64"),
            ("graph.chars = \"#\"", "must be 2 or more characters"),
            ("graph.chars = \"a\\nb\"", "must be 2 or more characters"),
            ("graph.chars = \"日本\"", "must be 2 or more characters"),
            ("format.separator = []", "format.separator is an empty list"),
            (
                "format.separator = 1",
                "expected text, or a list of text with one for each row",
            ),
            (
                "format.separator = [1]",
                "invalid type: integer `1`, expected a string",
            ),
            ("padding = 101", "padding 101 isn't from 0 to 100"),
            ("padding = -1", "invalid value"),
            ("padding = \"2\"", "invalid type"),
            (
                "drop_order = [\"cost\", \"cost\"]",
                "drop_order names cost twice",
            ),
            ("drop_order = [\"git\"]", "unknown variant `git`"),
            ("drop_order = \"cost\"", "invalid type"),
            (
                "colors.model = \"black on\"",
                "has `on` with no color after it",
            ),
            (
                "colors.model = \"on usage\"",
                "usage is only for the context",
            ),
            (
                "colors.separator = \"on usage\"",
                "usage is only for the context",
            ),
            (
                "colors.model = \"powerline\"",
                "unknown style \"powerline\"",
            ),
            (
                "colors.separator = \"powerline dim\"",
                "unknown style \"powerline\"",
            ),
            (
                "colors.model = \"usage\"",
                "usage is only for the context, five_hour",
            ),
            (
                "colors.usage_low = \"bold usage\"",
                "usage is only for the context",
            ),
            (
                "colors.separator = \"usage\"",
                "usage is only for the context",
            ),
            (
                "format.cost = \"{usd:usage}\"",
                "usage is only for the context and rate-limit",
            ),
            ("format.cost = \"{usd:purple}\"", "unknown style \"purple\""),
            (
                "segments = [\"model\", \"fill\", \"cost\", \"fill\"]",
                "a row has more than one fill",
            ),
            (
                "lines = [[\"fill\", \"fill\"]]",
                "a row has more than one fill",
            ),
            (
                "segments = [\"git\"]",
                "expected one of `model`, `session`, `directory`",
            ),
            (
                "segments = [\"git\"]",
                "`seven_day`, `spend_limit`, `cost`, `cache`, `vim`, `fill`",
            ),
            ("drop_order = [\"fill\"]", "unknown variant `fill`"),
            ("max_width.git = 5", "unknown field `git`"),
            ("max_width.branch = 0", "max_width 0 isn't from 1 to 500"),
            (
                "max_width.branch = 501",
                "max_width 501 isn't from 1 to 500",
            ),
            ("max_width.branch = 2.5", "invalid type"),
            ("show_from.model = 1", "unknown field `model`"),
            (
                "show_from.cost = -1",
                "show_from -1 isn't a number from 0 up",
            ),
            (
                "show_from.cost = nan",
                "show_from NaN isn't a number from 0 up",
            ),
            ("show_from.cost = \"1\"", "invalid type"),
            ("thresholds.model = [50, 80]", "unknown field `model`"),
            (
                "thresholds.context = [90, 80]",
                "thresholds [90, 80] must be from 0",
            ),
            (
                "thresholds.context = [50, 101]",
                "thresholds [50, 101] must be from 0",
            ),
            (
                "thresholds.context = [-1, 80]",
                "thresholds [-1, 80] must be from 0",
            ),
            ("thresholds.context = [50]", "thresholds need two numbers"),
            (
                "thresholds.context = [50, 60, 70]",
                "thresholds need two numbers",
            ),
            ("thresholds.context = [50.5, 80]", "invalid type"),
            ("thresholds.context = 50", "invalid type"),
            (
                "directory.mode = \"lats 2\"",
                "directory mode \"lats 2\" isn't",
            ),
            (
                "directory.mode = \"last 0\"",
                "directory mode \"last 0\" isn't",
            ),
            ("directory.mode = \"last\"", "such as \"last 2\""),
            ("directory.mode = \"last -1\"", "a number from 1 up"),
            ("directory.mode = \"last 2.5\"", "directory mode"),
            ("directory.mode = \"name path\"", "directory mode"),
            ("directory.mode = \"\"", "directory mode \"\" isn't"),
            ("directory.mode = 2", "invalid type"),
            ("directory.style = \"name\"", "unknown field `style`"),
            (
                "context.scale = \"whole\"",
                "context scale \"whole\" isn't \"compact\" or \"full\"",
            ),
            ("context.scale = 1", "invalid type"),
            ("context.window = 5", "unknown field `window`"),
            (
                "context.compact_window = \"soon\"",
                "compact_window \"soon\" isn't \"auto\", \"off\", or a whole number of tokens",
            ),
            (
                "context.compact_window = 999",
                "compact_window \"999\" isn't",
            ),
            (
                "context.compact_window = -400000",
                "compact_window \"-400000\"",
            ),
            (
                "context.compact_window = 1000000001",
                "from 1000 to 1000000000",
            ),
            ("context.compact_window = \"1001M\"", "compact_window"),
            (
                "context.compact_window = 4.5e5",
                "invalid type: floating point",
            ),
            ("context.compact_window = true", "invalid type"),
            ("context.compact_window = \"1e5\"", "compact_window \"1e5\""),
            ("context.compact_window = \"inf\"", "compact_window \"inf\""),
            ("context.compact_window = \"1.0001k\"", "compact_window"),
            ("context.compact_window = \"4..5k\"", "compact_window"),
            ("context.compact_window = \"k\"", "compact_window"),
            ("context.compact_window = \"\"", "compact_window \"\" isn't"),
            (
                "context.compact_window = \"99999999999999999999k\"",
                "compact_window",
            ),
        ];
        for (text, expected) in cases {
            let error = parse(text).unwrap_err();
            assert!(error.contains(expected), "{text}: {error}");
        }
    }

    #[test]
    fn needs_history_only_for_a_graph_that_is_shown() {
        assert!(!Config::default().needs_history());
        assert!(
            parse("format.cost = \"{usd} {graph}\"")
                .unwrap()
                .needs_history()
        );
        let hidden = "segments = [\"model\"]\nformat.cost = \"{usd} {graph}\"";
        assert!(!parse(hidden).unwrap().needs_history());
        assert!(
            parse("format.context = \"[{eta}]\"")
                .unwrap()
                .needs_history()
        );
        assert!(
            parse("format.context = \"[{growth}]\"")
                .unwrap()
                .needs_history()
        );
        // A rate limit's eta comes from its reset time, not from history.
        assert!(
            !parse("format.five_hour = \"[{eta}]\"")
                .unwrap()
                .needs_history()
        );
    }

    #[test]
    fn a_missing_file_reads_as_the_defaults() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(read(&dir.path().join("config.toml")), Ok(Config::default()));
        assert_eq!(
            read(&dir.path().join("no/such/dir/config.toml")),
            Ok(Config::default())
        );
    }

    #[test]
    fn errors_name_the_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        fs::write(&path, "segments = [").unwrap();
        let error = read(&path).unwrap_err();
        assert!(
            error.starts_with(&format!("{}: ", path.display())),
            "{error}"
        );

        // A directory where the file should be is an error, not the defaults.
        let error = read(dir.path()).unwrap_err();
        assert!(
            error.starts_with(&format!("{}: ", dir.path().display())),
            "{error}"
        );
    }
}

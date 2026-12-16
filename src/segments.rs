//! The segments of the status line. Each is left out when the session lacks the data it is about,
//! whatever its format template says, and otherwise drawn from that template.

use std::ffi::OsStr;
use std::path::{Component, Path, PathBuf};

use serde::Deserialize;

use crate::config::{Colors, Config, ContextScale, DirectoryMode};
use crate::context;
use crate::graph::{self, Scale};
use crate::history::Sample;
use crate::link::{self, Url};
use crate::predict;
use crate::render::{self, Segment, Sides};
use crate::session::{RateLimit, Session};
use crate::style::Style;
use crate::template::{Pieces, Template};
use crate::units;

/// A segment the config can name. Each keeps its priority wherever it sits in the line, so a
/// narrow terminal drops the same segments first.
///
/// To add a segment: a variant here, its entry in `SPECS` at the same place, its arm in
/// `segment`, and its lines in `config::DEFAULTS` and the README, which tests check.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Model,
    Session,
    Directory,
    Repo,
    Branch,
    Worktree,
    Pr,
    Context,
    FiveHour,
    SevenDay,
    SpendLimit,
    Cost,
    Cache,
    Vim,
}

/// What a segment's value is, which decides its usage colors, `[thresholds]`, and `[show_from]`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Measure {
    /// Text, with nothing to compare.
    Text,
    /// A percentage, with usage colors, `[thresholds]`, and `[show_from]` in percent.
    Percent,
    /// Dollars, with `[show_from]` in dollars.
    Dollars,
}

/// Everything about a segment but how `segment` draws it.
#[derive(Debug)]
pub struct Spec {
    pub kind: Kind,
    /// Its key in the config file.
    pub name: &'static str,
    /// Its name in the editor.
    pub label: &'static str,
    /// The placeholders its template can use. `segment` fills each one.
    pub placeholders: &'static [&'static str],
    /// The placeholders that need the session's history.
    pub history: &'static [&'static str],
    /// The placeholders `segment` fills whenever the segment shows. The rest can be missing, which
    /// hides the whole segment unless they're in a `[ ]` group.
    pub always: &'static [&'static str],
    /// Where it stands when a row is too wide: lower drops first, unless `drop_order` says
    /// otherwise.
    pub priority: u8,
    /// Its default style and template, as `config::DEFAULTS` writes them.
    pub style: &'static str,
    pub template: &'static str,
    pub measure: Measure,
    /// Whether the default layout shows it.
    pub shown: bool,
}

/// The rate limits' placeholders.
const RATE_LIMIT: &[&str] = &[
    "percent",
    "bar",
    "graph",
    "resets_in",
    "projected",
    "eta",
    "target",
    "delta",
];

/// The spend limit's placeholders: the rate limits', and its dollars and period.
const SPEND_LIMIT: &[&str] = &[
    "percent",
    "bar",
    "graph",
    "resets_in",
    "projected",
    "eta",
    "target",
    "delta",
    "spent",
    "limit",
    "period",
];

/// Every segment, in the default display order, each at its `Kind`'s place.
pub const SPECS: [Spec; 14] = [
    Spec {
        kind: Kind::Model,
        name: "model",
        label: "Model",
        placeholders: &["name"],
        history: &[],
        always: &["name"],
        priority: 90,
        style: "cyan",
        template: "{name}",
        measure: Measure::Text,
        shown: true,
    },
    Spec {
        kind: Kind::Session,
        name: "session",
        label: "Session",
        placeholders: &[
            "name",
            "effort",
            "fast",
            "thinking",
            "output_style",
            "agent",
            "version",
        ],
        history: &[],
        always: &[],
        // Between the repository and the 7-day limit: the effort and fast mode say more than the
        // repository, which the directory usually names already.
        priority: 47,
        style: "yellow",
        template: "{effort}[ {fast}]",
        measure: Measure::Text,
        shown: false,
    },
    Spec {
        kind: Kind::Directory,
        name: "directory",
        label: "Directory",
        placeholders: &["name"],
        history: &[],
        always: &["name"],
        priority: 80,
        style: "blue",
        template: "{name}",
        measure: Measure::Text,
        shown: true,
    },
    Spec {
        kind: Kind::Repo,
        name: "repo",
        label: "Repository",
        placeholders: &["host", "owner", "name"],
        history: &[],
        always: &["name"],
        // Ahead of the rest but cost: the directory usually names the repository already.
        priority: 45,
        style: "bright_blue",
        template: "{owner}/{name}",
        measure: Measure::Text,
        shown: false,
    },
    Spec {
        kind: Kind::Branch,
        name: "branch",
        label: "Branch",
        placeholders: &["branch"],
        history: &[],
        always: &["branch"],
        priority: 70,
        style: "magenta",
        template: "{branch}",
        measure: Measure::Text,
        shown: true,
    },
    Spec {
        kind: Kind::Worktree,
        name: "worktree",
        label: "Worktree",
        placeholders: &["name", "branch", "original_branch"],
        history: &[],
        always: &["name"],
        priority: 65,
        style: "bright_magenta",
        template: "wt {name}",
        measure: Measure::Text,
        shown: false,
    },
    Spec {
        kind: Kind::Pr,
        name: "pr",
        label: "Pull request",
        placeholders: &["number", "review_state", "kind", "url"],
        history: &[],
        always: &["number"],
        priority: 55,
        style: "bright_cyan",
        template: "PR #{number}[ {review_state}]",
        measure: Measure::Text,
        shown: false,
    },
    Spec {
        kind: Kind::Context,
        name: "context",
        label: "Context",
        placeholders: &[
            "percent",
            "bar",
            "graph",
            "growth",
            "eta",
            "tokens",
            "size",
            "compact_at",
            "compact_percent",
            "full_percent",
        ],
        // The context's eta comes from how fast it filled.
        history: &["graph", "growth", "eta"],
        always: &[],
        // Last to drop.
        priority: 100,
        style: "usage",
        template: "ctx {percent}",
        measure: Measure::Percent,
        shown: true,
    },
    Spec {
        kind: Kind::FiveHour,
        name: "five_hour",
        label: "5-hour limit",
        placeholders: RATE_LIMIT,
        // A rate limit's eta comes from its reset time.
        history: &["graph"],
        always: &["percent"],
        priority: 60,
        style: "usage",
        template: "5h {percent}",
        measure: Measure::Percent,
        // Claude Code doesn't send a 5-hour limit while 5-hour limits are gone.
        shown: false,
    },
    Spec {
        kind: Kind::SevenDay,
        name: "seven_day",
        label: "7-day limit",
        placeholders: RATE_LIMIT,
        history: &["graph"],
        always: &["percent"],
        priority: 50,
        style: "usage",
        template: "7d {percent}",
        measure: Measure::Percent,
        shown: true,
    },
    Spec {
        kind: Kind::SpendLimit,
        name: "spend_limit",
        label: "Spend limit",
        placeholders: SPEND_LIMIT,
        history: &["graph"],
        always: &["percent"],
        // Between the pull request and the 5-hour limit: past it, the gateway stops the session.
        priority: 57,
        style: "usage",
        template: "spend {percent}",
        measure: Measure::Percent,
        // Claude Code sends it only behind a gateway with a spend limit.
        shown: false,
    },
    Spec {
        kind: Kind::Cost,
        name: "cost",
        label: "Cost",
        placeholders: &["usd", "rate", "graph", "added", "removed", "api_time"],
        history: &["graph"],
        always: &["usd"],
        priority: 40,
        style: "dim",
        template: "{usd}",
        measure: Measure::Dollars,
        shown: true,
    },
    Spec {
        kind: Kind::Cache,
        name: "cache",
        label: "Prompt cache",
        placeholders: &["state", "expires_in", "ttl", "hit_ratio"],
        history: &[],
        always: &[],
        // Ahead of the rest but cost.
        priority: 42,
        style: "bright_green",
        template: "cache {state}[ {expires_in}]",
        measure: Measure::Text,
        shown: false,
    },
    Spec {
        kind: Kind::Vim,
        name: "vim",
        label: "Vim mode",
        placeholders: &["mode"],
        history: &[],
        always: &["mode"],
        // After the directory: with Claude Code's own indicator hidden, it's the only place the
        // mode shows.
        priority: 85,
        style: "bold",
        template: "{mode}",
        measure: Measure::Text,
        shown: false,
    },
];

/// The names a row can hold: every segment, and `fill`.
const ITEM_NAMES: [&str; SPECS.len() + 1] = {
    let mut names = ["fill"; SPECS.len() + 1];
    let mut i = 0;
    while i < SPECS.len() {
        names[i] = SPECS[i].name;
        i += 1;
    }
    names
};

/// How many segments the default layout shows.
const SHOWN: usize = {
    let (mut count, mut i) = (0, 0);
    while i < SPECS.len() {
        if SPECS[i].shown {
            count += 1;
        }
        i += 1;
    }
    count
};

/// An entry of a row: a segment, or `fill`, which pushes what follows it to the right edge.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Item {
    Segment(Kind),
    Fill,
}

impl Item {
    /// The default layout: one row of the segments `SPECS` marks shown. A config can still
    /// name the rest.
    pub const DEFAULT: [Item; SHOWN] = {
        let mut items = [Item::Fill; SHOWN];
        let (mut shown, mut i) = (0, 0);
        while i < SPECS.len() {
            if SPECS[i].shown {
                items[shown] = Item::Segment(SPECS[i].kind);
                shown += 1;
            }
            i += 1;
        }
        items
    };

    pub fn kind(self) -> Option<Kind> {
        match self {
            Item::Segment(kind) => Some(kind),
            Item::Fill => None,
        }
    }

    /// The entry's name in the config file.
    pub fn name(self) -> &'static str {
        self.kind().map_or("fill", Kind::name)
    }

    /// The entry the config file calls `name`.
    pub fn from_name(name: &str) -> Option<Item> {
        match name {
            "fill" => Some(Item::Fill),
            name => Kind::from_name(name).map(Item::Segment),
        }
    }
}

/// An entry is equal to a segment when it's that segment, so rows compare with lists of segments.
impl PartialEq<Kind> for Item {
    fn eq(&self, kind: &Kind) -> bool {
        *self == Item::Segment(*kind)
    }
}

impl<'de> Deserialize<'de> for Item {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let name = String::deserialize(deserializer)?;
        Item::from_name(&name).ok_or_else(|| serde::de::Error::unknown_variant(&name, &ITEM_NAMES))
    }
}

impl Kind {
    /// Every segment, in the default display order.
    pub const ALL: [Kind; SPECS.len()] = {
        let mut all = [SPECS[0].kind; SPECS.len()];
        let mut i = 0;
        while i < SPECS.len() {
            // `Kind::spec` and the config's tables find a segment's entry at its `Kind`'s place.
            assert!(
                SPECS[i].kind as usize == i,
                "SPECS lists each segment at its Kind's place"
            );
            all[i] = SPECS[i].kind;
            i += 1;
        }
        all
    };

    /// Everything about the segment but how it's drawn.
    pub fn spec(self) -> &'static Spec {
        &SPECS[self as usize]
    }

    /// The segment's name in the config file.
    pub fn name(self) -> &'static str {
        self.spec().name
    }

    /// The segment the config file calls `name`.
    pub fn from_name(name: &str) -> Option<Kind> {
        Kind::ALL.into_iter().find(|kind| kind.name() == name)
    }

    /// Whether the segment shows a percentage, and so has usage colors.
    pub fn has_usage(self) -> bool {
        self.spec().measure == Measure::Percent
    }

    /// Parses `text` as this segment's format template.
    pub fn parse_template(self, text: &str) -> Result<Template, String> {
        Template::parse(text, self.placeholders(), self.has_usage())
    }

    /// The placeholders this segment's format template can use. `segment` fills each one.
    pub fn placeholders(self) -> &'static [&'static str] {
        self.spec().placeholders
    }

    /// Whether the segment fills this placeholder whenever it shows, so it needs no `[ ]` group.
    pub fn always_has(self, placeholder: &str) -> bool {
        self.spec().always.contains(&placeholder)
    }

    /// When the line is too wide, lower priorities are dropped first, unless the config's
    /// `drop_order` says otherwise.
    pub fn default_priority(self) -> u8 {
        self.spec().priority
    }
}

/// What segments are drawn from.
pub struct Env<'a> {
    pub session: &'a Session,
    pub config: &'a Config,
    /// Seconds since the Unix epoch, or `None` when the clock can't say, which leaves out
    /// everything measured from now.
    pub now: Option<i64>,
    /// The session's recent samples, oldest first, ending with the current values. Empty when
    /// no segment shown needs them.
    pub history: &'a [Sample],
    /// The checked-out branch, or `None` outside a repository or when no row shows it.
    pub branch: Option<&'a str>,
    /// The user's home directory, which the directory segment shows as `~`.
    pub home: Option<&'a Path>,
}

/// Each row of the status line, top to bottom, fitted to a terminal `columns` wide when that's
/// known. A row with nothing to show is left out, so rows appear as their data arrives.
pub fn lines(env: &Env, columns: Option<usize>, color: bool) -> Vec<String> {
    let config = env.config;
    let max_width = columns.map(|columns| render::max_width(columns, config.padding));
    let draw = |pad: Sides| -> Vec<(String, Sides)> {
        config
            .layout()
            .into_iter()
            .enumerate()
            .map(|(index, items)| {
                let (left, right) = match items.iter().position(|&item| item == Item::Fill) {
                    Some(fill) => (&items[..fill], Some(&items[fill + 1..])),
                    None => (items, None),
                };
                let line = render::Row {
                    separator: config.format.separator.row(index),
                    separator_style: &config.colors.separator,
                    max_width,
                    color,
                };
                line.draw(row(env, left), right.map(|right| row(env, right)), pad)
            })
            .collect()
    };
    let mut drawn = draw(Sides::default());
    // Aligned, each side is widened to the widest that side is in any row, so the rows line up
    // as one block.
    if config.align && drawn.len() > 1 {
        let widest = drawn
            .iter()
            .fold(Sides::default(), |widest, (_, sides)| widest.max(*sides));
        drawn = draw(widest);
    }
    drawn
        .into_iter()
        .map(|(line, _)| line)
        .filter(|line| !line.trim().is_empty())
        .collect()
}

/// The segments of `items`, in order.
fn row(env: &Env, items: &[Item]) -> Vec<Segment> {
    items
        .iter()
        .filter_map(|item| segment(item.kind()?, env))
        .collect()
}

fn segment(kind: Kind, env: &Env) -> Option<Segment> {
    let (session, config) = (env.session, env.config);
    let (colors, template) = (&config.colors, config.format.template(kind));
    let (text, usage) = match kind {
        Kind::Model => {
            let name = session.model.as_ref()?.display_name.as_deref()?;
            let text = template.render(|key| match key {
                "name" => Some(name.to_string()),
                _ => None,
            });
            (text?, None)
        }
        Kind::Session => {
            let name = |named: &Option<crate::session::Named>| named.as_ref()?.name.clone();
            // A setting that's on draws a word, and one that's off is missing, so brackets hide it.
            let on = |on: Option<bool>, word: &str| on.filter(|&on| on).map(|_| word.to_string());
            let text = template.render(|key| match key {
                "name" => session.session_name.clone(),
                "effort" => session.effort.as_ref()?.level.clone(),
                "fast" => on(session.fast_mode, "fast"),
                "thinking" => on(session.thinking.as_ref()?.enabled, "thinking"),
                "output_style" => name(&session.output_style),
                "agent" => name(&session.agent),
                "version" => session.version.clone(),
                _ => None,
            })?;
            // No one value stands for the session, so the segment shows once it draws something
            // more than the spaces a template pads it with.
            if text.iter().all(|(text, ..)| text.trim().is_empty()) {
                return None;
            }
            (text, None)
        }
        Kind::Directory => {
            let name = directory(
                config.directory.mode,
                session.current_dir()?,
                session.project_dir(),
                env.home,
            )?;
            let text = template.render(|key| match key {
                "name" => Some(name.clone()),
                _ => None,
            });
            (text?, None)
        }
        Kind::Repo => {
            let repo = session.workspace.as_ref()?.repo.as_ref()?;
            let filled = |text: &Option<String>| text.clone().filter(|text| !text.is_empty());
            // The segment is about the repository, which its name stands for.
            let name = filled(&repo.name)?;
            let text = template.render(|key| match key {
                "host" => filled(&repo.host),
                "owner" => filled(&repo.owner),
                "name" => Some(name.clone()),
                _ => None,
            });
            (text?, None)
        }
        Kind::Branch => {
            let branch = env.branch?;
            let text = template.render(|key| match key {
                "branch" => Some(branch.to_string()),
                _ => None,
            });
            (text?, None)
        }
        Kind::Worktree => {
            let worktree = session.worktree()?;
            let text = template.render(|key| match key {
                "name" => Some(worktree.name.to_string()),
                "branch" => worktree.branch.map(str::to_string),
                "original_branch" => worktree.original_branch.map(str::to_string),
                _ => None,
            });
            (text?, None)
        }
        Kind::Pr => {
            let pr = session.pr.as_ref()?;
            let number = pr.number?;
            let filled = |text: &Option<String>| text.clone().filter(|text| !text.is_empty());
            let text = template.render(|key| match key {
                "number" => Some(number.to_string()),
                "review_state" => filled(&pr.review_state),
                "kind" => filled(&pr.kind),
                "url" => filled(&pr.url),
                _ => None,
            });
            (text?, None)
        }
        Kind::Context => {
            let window = session.context_window.as_ref()?;
            // The segment is about Claude Code's percentage, so it waits for one, whatever scale it
            // shows.
            let used = window.used_percentage?;
            let (scale, setting) = (config.context.scale, config.context.compact_window);
            let usage = context::Usage::new(
                Some(used),
                window.total_input_tokens,
                window.context_window_size,
                setting,
            );
            // A setting that needs a value Claude Code didn't send leaves out only the placeholders
            // that need it.
            let shown = usage.percent(scale);
            // The color and show_from go by how near auto-compact is, on either scale, or by
            // Claude Code's percentage when the setting can't count it.
            let nearness = usage.compact.unwrap_or(used);
            if !config.show_from.shows(kind, nearness) {
                return None;
            }
            // On the whole window, the bar marks where auto-compact starts.
            let mark = match scale {
                ContextScale::Full => usage.compact_mark(),
                ContextScale::Compact => None,
            };
            let past = |sample: &Sample| {
                context::Usage::new(
                    sample.context,
                    sample.context_tokens,
                    sample.context_size,
                    setting,
                )
            };
            let text = template.render(|key| match key {
                "percent" => shown.map(percent),
                "bar" => shown.and_then(|shown| graph::bar(shown, mark, &config.bar)),
                "graph" => graph(env, |s| past(s).percent(scale), Scale::Percent),
                // How many tokens each change in the context added, the same on either scale. An
                // update without a percentage is skipped: Claude Code sends 0 tokens and no
                // percentage before the first response and right after a compaction, which would
                // draw as the whole context arriving at once.
                "growth" => window.total_input_tokens.and_then(|_| {
                    graph(
                        env,
                        |s| s.context.and(s.context_tokens).map(|tokens| tokens as f64),
                        Scale::Increase,
                    )
                }),
                // When auto-compact starts, or the window fills without it.
                "eta" => env.now.and_then(|now| {
                    let samples: Vec<_> =
                        env.history.iter().map(|s| (s.t, past(s).compact)).collect();
                    predict::fill_eta(&samples, now).map(seconds)
                }),
                "tokens" => window.total_input_tokens.map(units::tokens),
                "size" => window.context_window_size.map(units::tokens),
                "compact_at" => usage.window.map(units::tokens),
                "compact_percent" => usage.compact.map(percent),
                "full_percent" => usage.full.map(percent),
                _ => None,
            });
            (
                text?,
                Some(usage_style(nearness, colors, config.thresholds.get(kind)?)),
            )
        }
        Kind::FiveHour => {
            let limit = session.rate_limits.as_ref()?.five_hour.as_ref()?;
            rate_limit(
                limit,
                Some(predict::FIVE_HOURS),
                |s| s.five_hour,
                template,
                kind,
                env,
                |_| None,
            )?
        }
        Kind::SevenDay => {
            let limit = session.rate_limits.as_ref()?.seven_day.as_ref()?;
            rate_limit(
                limit,
                Some(predict::SEVEN_DAYS),
                |s| s.seven_day,
                template,
                kind,
                env,
                |_| None,
            )?
        }
        Kind::SpendLimit => {
            let spend = session.rate_limits.as_ref()?.spend_limit.as_ref()?;
            let limit = RateLimit {
                used_percentage: spend.used_percentage,
                resets_at: spend.resets_at,
            };
            // The period gives the window's length, and can be absent.
            let window = spend
                .period
                .as_deref()
                .zip(spend.resets_at)
                .and_then(|(period, resets_at)| predict::period_length(period, resets_at));
            let dollars = |usd: Option<f64>| {
                usd.filter(|usd| usd.is_finite())
                    .map(|usd| format!("${usd:.2}"))
            };
            rate_limit(
                &limit,
                window,
                |s| s.spend_limit,
                template,
                kind,
                env,
                |key| match key {
                    "spent" => dollars(spend.used_usd),
                    "limit" => dollars(spend.limit_usd),
                    "period" => spend.period.clone(),
                    _ => None,
                },
            )?
        }
        Kind::Cost => {
            let cost = session.cost.as_ref()?;
            let usd = cost.total_cost_usd?;
            if !config.show_from.shows(kind, usd) {
                return None;
            }
            let text = template.render(|key| match key {
                "usd" => Some(format!("${usd:.2}")),
                "rate" => cost
                    .total_duration_ms
                    .and_then(|ms| predict::cost_rate(usd, ms))
                    .map(|rate| format!("${rate:.2}")),
                "graph" => graph(env, |s| s.cost, Scale::Increase),
                "added" => cost.total_lines_added.map(|lines| lines.to_string()),
                "removed" => cost.total_lines_removed.map(|lines| lines.to_string()),
                "api_time" => cost
                    .total_api_duration_ms
                    .filter(|ms| ms.is_finite() && *ms >= 0.0)
                    // `as` rounds toward zero and saturates.
                    .map(|ms| units::milliseconds(ms as u64)),
                _ => None,
            });
            (text?, None)
        }
        Kind::Cache => {
            let cache = session.prompt_cache.as_ref()?;
            // Seconds until the prefix goes cold, while it's warm. Claude Code runs the status line
            // again at `expires_at`, so the cache reads cold on time. The clock is in whole seconds,
            // rounded down, and that run can come just before `expires_at`, where `left` reads 1
            // for a whole `expires_at`, so the last second counts as cold.
            let left = env
                .now
                .zip(cache.expires_at)
                .map(|(now, expires_at)| expires_at - now as f64);
            let warm = cache
                .warm
                .map(|warm| warm && !left.is_some_and(|left| left <= 1.0));
            let text = template.render(|key| match key {
                "state" => warm.map(|warm| if warm { "warm" } else { "cold" }.to_string()),
                "expires_in" => left
                    .filter(|left| warm == Some(true) && left.is_finite())
                    .map(seconds),
                "ttl" => cache.ttl.clone(),
                "hit_ratio" => cache
                    .hit_ratio
                    .filter(|ratio| ratio.is_finite())
                    .map(|ratio| percent(ratio * 100.0)),
                _ => None,
            })?;
            if text.iter().all(|(text, ..)| text.trim().is_empty()) {
                return None;
            }
            (text, None)
        }
        Kind::Vim => {
            let mode = session
                .vim
                .as_ref()?
                .mode
                .clone()
                .filter(|mode| !mode.is_empty())?;
            let text = template.render(|key| match key {
                "mode" => Some(mode.clone()),
                _ => None,
            });
            (text?, None)
        }
    };
    // `usage` in a style becomes the usage color of the percentage drawn.
    let resolve = |style: &Style| usage.map_or_else(|| style.clone(), |usage| style.resolve(usage));
    let base = resolve(colors.get(kind));
    // A placeholder's style keeps the segment's background unless it sets its own, so a segment
    // on a background stays on it throughout.
    let pieces = text.into_iter().map(|(text, style, group)| {
        let style = style.map_or_else(|| base.clone(), |style| resolve(style).over(&base));
        (text, style, group)
    });
    let segment = Segment::from_pieces(pieces, config.priority(kind));
    let link = if config.links {
        link_of(kind, session)
    } else {
        None
    };
    Some(
        segment
            .capped(config.max_width.get(kind))
            .on(base.background_color())
            .linked(link),
    )
}

/// Where segment `kind` links to: the pull request, the repository's page, or the current
/// directory. `None` for the rest, and when the session lacks what the link needs.
fn link_of(kind: Kind, session: &Session) -> Option<Url> {
    match kind {
        Kind::Pr => link::web(session.pr.as_ref()?.url.as_deref()?),
        Kind::Repo => {
            let repo = session.workspace.as_ref()?.repo.as_ref()?;
            link::repo(
                repo.host.as_deref()?,
                repo.owner.as_deref()?,
                repo.name.as_deref()?,
            )
        }
        Kind::Directory => link::file(session.current_dir()?),
        _ => None,
    }
}

/// The directory `dir` as `mode` shows it, or `None` when that's empty, as the name of `/` is.
/// `project` is the directory Claude Code was started in, and `home` the user's home.
fn directory(
    mode: DirectoryMode,
    dir: &Path,
    project: Option<&Path>,
    home: Option<&Path>,
) -> Option<String> {
    let text = match mode {
        DirectoryMode::Name => lossy(dir.file_name()?),
        DirectoryMode::Path => lossy(dir.as_os_str()),
        DirectoryMode::Home => with_home(dir, home),
        DirectoryMode::Relative => {
            let project = project.filter(|project| project.is_absolute());
            match project.and_then(|project| dir.strip_prefix(project).ok()) {
                // In the project directory itself, its name says more than `.` would.
                Some(rest) if rest.as_os_str().is_empty() => {
                    dir.file_name().map_or_else(|| with_home(dir, home), lossy)
                }
                Some(rest) => lossy(rest.as_os_str()),
                // Outside the project, or without one, the path still says where this is.
                None => with_home(dir, home),
            }
        }
        DirectoryMode::Last(count) => {
            let parts: Vec<Component> = dir
                .components()
                .filter(|part| !matches!(part, Component::RootDir | Component::Prefix(_)))
                .collect();
            match parts.len().checked_sub(count) {
                Some(skip) if skip > 0 => {
                    lossy(parts[skip..].iter().collect::<PathBuf>().as_os_str())
                }
                // No more parts than asked for: the whole path, from the root.
                _ => lossy(dir.as_os_str()),
            }
        }
    };
    (!text.is_empty()).then_some(text)
}

/// `dir` with `~` for `home`, or in full outside it or without a home. A home of `/` or one that
/// isn't absolute counts as none, as it does in bash's prompt, so `/tmp` doesn't read `~/tmp`.
fn with_home(dir: &Path, home: Option<&Path>) -> String {
    let home = home.filter(|home| home.is_absolute() && home.parent().is_some());
    match home.and_then(|home| dir.strip_prefix(home).ok()) {
        Some(rest) if rest.as_os_str().is_empty() => "~".to_string(),
        Some(rest) => format!("~/{}", rest.to_string_lossy()),
        None => lossy(dir.as_os_str()),
    }
}

fn lossy(text: &OsStr) -> String {
    text.to_string_lossy().into_owned()
}

/// The rate limit `kind` over a `window` seconds long, whose history `value` picks out of each
/// sample, and whose placeholders beyond the rate limits' `extra` fills. Without the window's
/// length, the predictions are missing, and `{resets_in}` counts down however far off the reset is.
fn rate_limit<'a>(
    limit: &RateLimit,
    window: Option<f64>,
    value: fn(&Sample) -> Option<f64>,
    template: &'a Template,
    kind: Kind,
    env: &Env<'a>,
    extra: impl Fn(&str) -> Option<String>,
) -> Option<(Pieces<'a>, Option<&'a Style>)> {
    let config = env.config;
    let used = limit.used_percentage?;
    if !config.show_from.shows(kind, used) {
        return None;
    }
    let thresholds = config.thresholds.get(kind)?;
    let now_and_reset = env.now.zip(limit.resets_at);
    let windowed = window.zip(now_and_reset);
    let pace =
        windowed.and_then(|(window, (now, resets_at))| predict::pace(used, resets_at, now, window));
    let target =
        windowed.and_then(|(window, (now, resets_at))| predict::target(resets_at, now, window));
    let text = template.render(|key| match key {
        "percent" => Some(percent(used)),
        "bar" => graph::bar(used, target, &env.config.bar),
        "graph" => graph(env, value, Scale::Percent),
        "resets_in" => now_and_reset
            .and_then(|(now, resets_at)| {
                predict::resets_in(resets_at, now, window.unwrap_or(f64::INFINITY))
            })
            .map(seconds),
        "projected" => pace.map(|pace| match pace.projected {
            p if p > 999.0 => ">999%".to_string(),
            // Rounded down, so it reads 100% only when the eta says the limit will be hit.
            p => format!("{}%", p as u64),
        }),
        "eta" => pace.and_then(|pace| pace.eta).map(seconds),
        "target" => target.map(percent),
        "delta" => target.map(|target| delta(used, target)),
        key => extra(key),
    })?;
    Some((text, Some(usage_style(used, &config.colors, thresholds))))
}

/// A graph of `value` across the session's history, skipping samples without it. On the increase
/// scale, a repeat of the same value is skipped too: it comes from an update where only another
/// value changed, as when Claude Code sends a turn's context and its cost as two updates, and would
/// draw an empty cell that pushes the real changes out of view.
fn graph(env: &Env, value: impl Fn(&Sample) -> Option<f64>, scale: Scale) -> Option<String> {
    let mut values: Vec<f64> = env.history.iter().filter_map(value).collect();
    if scale == Scale::Increase {
        values.dedup();
    }
    graph::sparkline(&values, scale, &env.config.graph)
}

/// A duration in seconds, which callers have checked is a finite number not below zero.
fn seconds(seconds: f64) -> String {
    // `as` rounds toward zero and saturates.
    units::duration(seconds as u64)
}

/// A percentage, rounded. `as` saturates, so a negative or out-of-range value can't print as
/// "-0" or wrap.
fn percent(used: f64) -> String {
    format!("{}%", whole_percent(used))
}

/// How far `used` is over (`+8%`) or under (`-16%`) `target`, from the rounded values, so it
/// agrees with what `percent` shows for each.
fn delta(used: f64, target: f64) -> String {
    let (used, target) = (whole_percent(used), whole_percent(target));
    let sign = match used.cmp(&target) {
        std::cmp::Ordering::Greater => "+",
        std::cmp::Ordering::Less => "-",
        std::cmp::Ordering::Equal => "",
    };
    format!("{sign}{}%", used.abs_diff(target))
}

/// A percentage rounded to a whole number, saturating at 0 and `u64::MAX`.
fn whole_percent(value: f64) -> u64 {
    value.round().max(0.0) as u64
}

/// The low usage color below the medium threshold, medium below the high one, and high from there
/// up.
fn usage_style(used: f64, colors: &Colors, [medium, high]: [u8; 2]) -> &Style {
    match used {
        u if u < f64::from(medium) => &colors.usage_low,
        u if u < f64::from(high) => &colors.usage_medium,
        _ => &colors.usage_high,
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn says_only_its_own_placeholders_are_always_there() {
        for spec in &SPECS {
            for name in spec.always {
                assert!(spec.placeholders.contains(name), "{}: {name}", spec.name);
            }
        }
    }

    use super::*;
    use crate::style::Style;

    /// Every row's segments, in order.
    fn all(env: &Env) -> Vec<Segment> {
        env.config
            .layout()
            .into_iter()
            .flat_map(|items| row(env, items))
            .collect()
    }

    const FULL: &str = r#"{
        "model": {"id": "claude-opus-5-5", "display_name": "Opus"},
        "session_name": "my-session",
        "effort": {"level": "high"},
        "fast_mode": true,
        "thinking": {"enabled": true},
        "output_style": {"name": "default"},
        "agent": {"name": "security-reviewer"},
        "version": "2.1.90",
        "prompt_cache": {"warm": true, "expires_at": 1738422240, "ttl": "5m", "hit_ratio": 0.91},
        "vim": {"mode": "INSERT"},
        "workspace": {
            "current_dir": "/home/me/proj",
            "project_dir": "/home/me/proj",
            "repo": {"host": "github.com", "owner": "me", "name": "proj"}
        },
        "worktree": {"name": "my-feature", "branch": "worktree-my-feature", "original_branch": "main"},
        "pr": {
            "number": 1234,
            "url": "https://github.com/me/proj/pull/1234",
            "review_state": "pending"
        },
        "context_window": {
            "used_percentage": 8,
            "total_input_tokens": 16000,
            "context_window_size": 200000
        },
        "rate_limits": {
            "five_hour": {"used_percentage": 23.5, "resets_at": 1738425600},
            "seven_day": {"used_percentage": 41.2, "resets_at": 1738857600},
            "spend_limit": {
                "used_percentage": 62.8,
                "resets_at": 1739577600,
                "used_usd": 314.12,
                "limit_usd": 500,
                "period": "monthly"
            }
        },
        "cost": {
            "total_cost_usd": 0.01234,
            "total_duration_ms": 45000,
            "total_api_duration_ms": 2300,
            "total_lines_added": 156,
            "total_lines_removed": 23
        }
    }"#;

    /// When the fixtures are drawn: an hour before `FULL`'s 5-hour window resets.
    const NOW: i64 = 1_738_422_000;

    fn draw(input: &str, config: &Config) -> Vec<Segment> {
        let session = Session::parse(input.as_bytes());
        // The history always ends with the current values, as it does when the binary runs.
        all(&Env {
            session: &session,
            config,
            now: Some(NOW),
            history: &[Sample::new(&session, NOW)],
            branch: None,
            home: None,
        })
    }

    fn segments(input: &str) -> Vec<Segment> {
        draw(input, &Config::default())
    }

    fn texts(input: &str) -> Vec<String> {
        segments(input).into_iter().map(|s| s.text()).collect()
    }

    fn style(text: &str) -> Style {
        text.parse().unwrap()
    }

    /// The default config, with `kind` drawn from `template` instead.
    fn with_template(kind: Kind, template: &str) -> Config {
        let mut format = Config::default().format;
        format.set(kind, kind.parse_template(template).unwrap());
        Config {
            segments: Some(vec![Item::Segment(kind)]),
            format,
            ..Config::default()
        }
    }

    fn text_with(kind: Kind, template: &str, input: &str) -> Option<String> {
        draw(input, &with_template(kind, template))
            .pop()
            .map(|s| s.text())
    }

    #[test]
    fn each_spec_is_whole_and_at_its_kind_s_place() {
        for (i, spec) in SPECS.iter().enumerate() {
            assert_eq!(spec.kind as usize, i, "{}", spec.name);
            assert_eq!(Kind::ALL[i], spec.kind);
            assert_eq!(Kind::from_name(spec.name), Some(spec.kind));
            assert!(
                spec.kind.parse_template(spec.template).is_ok(),
                "{}",
                spec.name
            );
            assert!(
                spec.style.parse::<crate::style::Style>().is_ok(),
                "{}",
                spec.name
            );
            for name in spec.history {
                assert!(spec.placeholders.contains(name), "{}: {name}", spec.name);
            }
        }
        assert!(
            SPECS
                .iter()
                .all(|spec| Item::from_name(spec.name) == Some(Item::Segment(spec.kind)))
        );
        assert_eq!(
            Item::DEFAULT.len(),
            SPECS.iter().filter(|spec| spec.shown).count()
        );
    }

    #[test]
    fn names_each_kind_as_the_config_file_does() {
        for kind in Kind::ALL {
            let parsed: Kind = serde_json::from_value(kind.name().into()).unwrap();
            assert_eq!(parsed, kind);
            assert_eq!(Kind::from_name(kind.name()), Some(kind));
        }
        assert_eq!(Kind::from_name("git"), None);
    }

    #[test]
    fn shows_each_documented_field_in_order() {
        // The 5-hour limit is left out of the default layout, but still draws when a config names
        // it.
        assert_eq!(texts(FULL), ["Opus", "proj", "ctx 8%", "7d 41%", "$0.01"]);
        let five_hour = crate::config::parse("segments = [\"five_hour\"]").unwrap();
        let shown: Vec<String> = draw(FULL, &five_hour).iter().map(|s| s.text()).collect();
        assert_eq!(shown, ["5h 24%"]);
    }

    #[test]
    fn follows_the_configured_order_and_colors() {
        let config = Config {
            segments: Some(
                [Kind::Cost, Kind::Context, Kind::Model]
                    .map(Item::Segment)
                    .to_vec(),
            ),
            colors: {
                let mut colors = Colors::default();
                colors.usage_low = style("bright_green");
                colors.set(Kind::Model, style("bold #ff8700"));
                colors
            },
            ..Config::default()
        };
        let segments = draw(FULL, &config);

        let texts: Vec<String> = segments.iter().map(|s| s.text()).collect();
        assert_eq!(texts, ["$0.01", "ctx 8%", "Opus"]);
        assert_eq!(segments[1].style(), style("bright_green"));
        assert_eq!(segments[2].style(), style("bold #ff8700"));
        // Priority belongs to the segment, not its position.
        assert_eq!(segments[1].priority, 100);
    }

    #[test]
    fn fills_every_placeholder_a_segment_allows() {
        // Usage high enough that both limits are on pace to run out, and a session long enough
        // to have a cost rate.
        // A context window of 1M with a smaller auto-compact window, 400k, for {compact_at}.
        // A merge request, for {kind}.
        let input = FULL
            .replace(
                "\"review_state\": \"pending\"",
                "\"review_state\": \"pending\", \"kind\": \"mr\"",
            )
            .replace("23.5", "90")
            .replace("45000", "3600000")
            .replace("16000", "32000")
            .replace("200000", "1000000");
        let session = Session::parse(input.as_bytes());
        // Context lower ten minutes ago, so it has a fill rate.
        let earlier = Sample {
            t: NOW - 600,
            context: Some(1.0),
            ..Sample::default()
        };
        let history = [earlier, Sample::new(&session, NOW)];
        for kind in Kind::ALL {
            for name in kind.placeholders() {
                let config = with_template(kind, &format!("{{{name}}}"));
                let env = Env {
                    session: &session,
                    config: &config,
                    now: Some(NOW),
                    history: &history,
                    branch: Some("main"),
                    home: None,
                };
                assert!(!all(&env).is_empty(), "{kind:?} left {{{name}}} empty");
            }
        }
    }

    #[test]
    fn draws_each_segment_from_its_template() {
        let text = |kind, template| text_with(kind, template, FULL).unwrap();
        assert_eq!(
            text(Kind::Context, "{tokens}/{size} ({percent})"),
            "16k/200k (8%)"
        );
        assert_eq!(text(Kind::Cost, "[[{usd}]]"), "[$0.01]");
        assert_eq!(text(Kind::Model, "🤖 {name}"), "🤖 Opus");
        assert_eq!(text(Kind::FiveHour, "five {percent}"), "five 24%");
        assert_eq!(text(Kind::SevenDay, "{bar} {percent}"), "██┃█░░░░░░ 41%");
        assert_eq!(text(Kind::Context, "{bar}"), "░░░░░░░░░░");
        // A group with a missing value disappears, and the rest of the segment stays.
        let input = r#"{"context_window": {"used_percentage": 8}}"#;
        assert_eq!(
            text_with(Kind::Context, "ctx {percent}[ of {size}]", input).as_deref(),
            Some("ctx 8%")
        );
        assert_eq!(text_with(Kind::Context, "{percent} of {size}", input), None);
    }

    #[test]
    fn predicts_rate_limits_and_cost() {
        let text = |kind, template, input: &str| text_with(kind, template, input).unwrap();
        // An hour left of five, 23.5% used: 29% by the reset, with no limit in sight.
        let template = "{percent} resets {resets_in} → {projected}[ limit in {eta}]";
        assert_eq!(text(Kind::FiveHour, template, FULL), "24% resets 1h → 29%");
        // At 90%, the limit comes in 26 minutes, before the reset.
        let busy = FULL.replace("23.5", "90");
        assert_eq!(
            text(Kind::FiveHour, template, &busy),
            "90% resets 1h → 112% limit in 26m"
        );
        let over = FULL.replace("23.5", "100");
        assert_eq!(
            text(Kind::FiveHour, template, &over),
            "100% resets 1h → 125% limit in now"
        );
        // 5 days 1 hour left of seven, 41.2% used.
        assert_eq!(
            text(Kind::SevenDay, "{resets_in} {projected} {eta}", FULL),
            "5d1h 147% 2d19h"
        );
        // Where each limit should be to end at 100%: 2d23h of seven days gone is 28%, four of
        // five hours 80%.
        let template = "{percent} of {target} ({delta})";
        assert_eq!(text(Kind::SevenDay, template, FULL), "41% of 28% (+13%)");
        assert_eq!(text(Kind::FiveHour, template, FULL), "24% of 80% (-56%)");
        let on_pace = FULL.replace("23.5", "80.2");
        assert_eq!(text(Kind::FiveHour, template, &on_pace), "80% of 80% (0%)");
        // $0.50 over half an hour.
        let input = r#"{"cost": {"total_cost_usd": 0.5, "total_duration_ms": 1800000}}"#;
        assert_eq!(
            text(Kind::Cost, "{usd}[ ({rate}/h)]", input),
            "$0.50 ($1.00/h)"
        );
        // Under a minute in, there's no rate yet.
        assert_eq!(text(Kind::Cost, "{usd}[ ({rate}/h)]", FULL), "$0.01");
    }

    #[test]
    fn leaves_out_predictions_the_clock_or_data_cannot_support() {
        let config = with_template(
            Kind::FiveHour,
            "{percent}[ {resets_in}][ {projected}][ {eta}][ {target}][ {delta}]",
        );
        let session = Session::parse(FULL.replace("23.5", "90").as_bytes());
        let draw = |now| {
            all(&Env {
                session: &session,
                config: &config,
                now,
                history: &[],
                branch: None,
                home: None,
            })
            .pop()
            .map(|s| s.text())
        };
        assert_eq!(draw(Some(NOW)).as_deref(), Some("90% 1h 112% 26m 80% +10%"));
        assert_eq!(draw(None).as_deref(), Some("90%"));
        // Past the reset, and long before the window began.
        assert_eq!(draw(Some(NOW + 3601)).as_deref(), Some("90%"));
        assert_eq!(draw(Some(NOW - 86_400)).as_deref(), Some("90%"));
        let no_reset = r#"{"rate_limits": {"five_hour": {"used_percentage": 90}}}"#;
        assert_eq!(
            text_with(
                Kind::FiveHour,
                "{percent}[ {resets_in}][ {eta}][ {target}][ {delta}]",
                no_reset
            )
            .as_deref(),
            Some("90%")
        );
    }

    #[test]
    fn graphs_the_session_history() {
        let config = with_template(Kind::Context, "{percent} {graph}");
        let session = Session::parse(br#"{"context_window": {"used_percentage": 80}}"#);
        let history = [
            Sample {
                context: Some(10.0),
                ..Sample::default()
            },
            // An update without a context value, as right after /compact.
            Sample::default(),
            Sample {
                context: Some(80.0),
                ..Sample::default()
            },
        ];
        let segments = all(&Env {
            session: &session,
            config: &config,
            now: Some(NOW),
            history: &history,
            branch: None,
            home: None,
        });
        assert_eq!(segments[0].text(), "80% ▁▇");
    }

    #[test]
    fn graphs_how_many_tokens_each_change_in_the_context_added() {
        let config = with_template(Kind::Context, "{percent}[ {growth}]");
        let session = Session::parse(
            br#"{"context_window": {"used_percentage": 30, "total_input_tokens": 120000}}"#,
        );
        let tokens = |tokens| Sample {
            context: Some(tokens as f64 / 4_000.0),
            context_tokens: Some(tokens),
            ..Sample::default()
        };
        // What Claude Code sends before the first response and right after a compaction.
        let empty = Sample {
            context_tokens: Some(0),
            ..Sample::default()
        };
        let draw = |session: &Session, history: &[Sample]| {
            all(&Env {
                session,
                config: &config,
                now: Some(NOW),
                history,
                branch: None,
                home: None,
            })
            .remove(0)
            .text()
        };
        let history = [
            empty,
            tokens(100_000),
            tokens(110_000),
            // Only another value changed, such as the cost: no cell.
            tokens(110_000),
            tokens(180_000),
            // An update without a token count, from before the history kept them, is skipped.
            Sample::default(),
            // Auto-compact: the empty update is skipped, and the drop adds nothing.
            empty,
            tokens(50_000),
            tokens(120_000),
        ];
        // 10k, 70k, nothing, and 70k, against the 70k in view. The first response's 100k, after
        // the empty update, isn't a spike.
        assert_eq!(draw(&session, &history), "30% ▂█▁█");
        // Without token counts in the history there's nothing to graph.
        assert_eq!(draw(&session, &[Sample::default(), empty]), "30%");
        // Nor without one in the current update, whatever the history holds.
        let without = Session::parse(br#"{"context_window": {"used_percentage": 30}}"#);
        assert_eq!(draw(&without, &history), "30%");
    }

    #[test]
    fn graphs_only_the_updates_that_changed_the_cost() {
        let config = with_template(Kind::Cost, "{usd}[ {graph}]");
        let session = Session::parse(br#"{"cost": {"total_cost_usd": 0.5}}"#);
        let update = |cost, context| Sample {
            cost: Some(cost),
            context: Some(context),
            ..Sample::default()
        };
        // Claude Code sends a turn's context and its cost as two updates, so every other update
        // leaves the cost as it was.
        let history = [
            update(0.0, 0.0),
            update(0.0, 7.0),
            update(0.1, 7.0),
            update(0.1, 8.0),
            update(0.2, 8.0),
            update(0.2, 12.0),
            update(0.5, 12.0),
        ];
        let segments = all(&Env {
            session: &session,
            config: &config,
            now: Some(NOW),
            history: &history,
            branch: None,
            home: None,
        });
        // 0.1, 0.1, and 0.3, against the 0.3 in view, with no cell for the repeats.
        assert_eq!(segments[0].text(), "$0.50 ▃▃█");
    }

    #[test]
    fn predicts_when_the_context_fills() {
        let config = with_template(Kind::Context, "{percent}[ full in {eta}]");
        let session = Session::parse(br#"{"context_window": {"used_percentage": 60}}"#);
        let at = |t, context| Sample {
            t,
            context: Some(context),
            ..Sample::default()
        };
        let draw = |history: &[Sample]| {
            all(&Env {
                session: &session,
                config: &config,
                now: Some(NOW),
                history,
                branch: None,
                home: None,
            })
            .remove(0)
            .text()
        };
        assert_eq!(
            draw(&[at(NOW - 600, 40.0), at(NOW, 60.0)]),
            "60% full in 20m"
        );
        assert_eq!(draw(&[at(NOW, 60.0)]), "60%");
    }

    #[test]
    fn a_template_cannot_show_a_segment_without_its_data() {
        // The context segment is about `used_percentage`, so it stays out without it, even when
        // its template could be drawn from other fields or from nothing at all.
        let no_percent =
            r#"{"context_window": {"total_input_tokens": 5, "context_window_size": 9}}"#;
        assert_eq!(
            text_with(Kind::Context, "{tokens}/{size}", no_percent),
            None
        );
        assert_eq!(text_with(Kind::Context, "ctx[ {percent}]", "{}"), None);
        assert_eq!(text_with(Kind::Cost, "spent", "{}"), None);
        assert_eq!(
            text_with(Kind::Cost, "spent", r#"{"cost": {"total_cost_usd": 0}}"#).as_deref(),
            Some("spent")
        );
    }

    #[test]
    fn shows_the_directory_in_each_mode() {
        let input = r#"{"workspace": {"current_dir": "/home/me/proj/crates/core/src",
                                      "project_dir": "/home/me/proj"}}"#;
        let session = Session::parse(input.as_bytes());
        let draw = |mode: &str| {
            let config = crate::config::parse(&format!(
                "segments = [\"directory\"]\ndirectory.mode = {mode:?}"
            ))
            .unwrap();
            let env = Env {
                session: &session,
                config: &config,
                now: Some(NOW),
                history: &[],
                branch: None,
                home: Some(Path::new("/home/me")),
            };
            all(&env).pop().map(|s| s.text())
        };
        assert_eq!(draw("name").as_deref(), Some("src"));
        assert_eq!(
            draw("path").as_deref(),
            Some("/home/me/proj/crates/core/src")
        );
        assert_eq!(draw("home").as_deref(), Some("~/proj/crates/core/src"));
        assert_eq!(draw("last 2").as_deref(), Some("core/src"));
        assert_eq!(draw("relative").as_deref(), Some("crates/core/src"));
    }

    #[test]
    fn shows_the_directory_at_the_edges_of_each_mode() {
        use DirectoryMode::{Home, Last, Name, Relative};
        let home = Some(Path::new("/home/me"));
        let show = |mode, dir: &str, project: Option<&str>, home: Option<&Path>| {
            directory(mode, Path::new(dir), project.map(Path::new), home)
        };
        let shown = |mode, dir: &str, project: Option<&str>| show(mode, dir, project, home);
        let proj = Some("/home/me/proj");

        // The relative mode in the project directory, outside it, and without one.
        assert_eq!(
            shown(Relative, "/home/me/proj", proj).as_deref(),
            Some("proj")
        );
        assert_eq!(
            shown(Relative, "/home/me/other", proj).as_deref(),
            Some("~/other")
        );
        assert_eq!(shown(Relative, "/tmp", proj).as_deref(), Some("/tmp"));
        assert_eq!(
            shown(Relative, "/home/me/proj/src", None).as_deref(),
            Some("~/proj/src")
        );
        // `/home/me/project` isn't inside `/home/me/proj`.
        assert_eq!(
            shown(Relative, "/home/me/project", proj).as_deref(),
            Some("~/project")
        );
        assert_eq!(shown(Relative, "/", Some("/")).as_deref(), Some("/"));
        assert_eq!(
            shown(Relative, "/home/me/a", Some("")).as_deref(),
            Some("~/a")
        );

        // The home mode at home, beside it, and without a usable home.
        assert_eq!(shown(Home, "/home/me", None).as_deref(), Some("~"));
        assert_eq!(
            shown(Home, "/home/meow", None).as_deref(),
            Some("/home/meow")
        );
        for home in [
            None,
            Some(Path::new("/")),
            Some(Path::new("me")),
            Some(Path::new("")),
        ] {
            assert_eq!(
                show(Home, "/home/me/proj", None, home).as_deref(),
                Some("/home/me/proj"),
                "{home:?}"
            );
        }
        assert_eq!(
            show(Home, "/home/me/proj", None, Some(Path::new("/home/me/"))).as_deref(),
            Some("~/proj")
        );

        // The last parts, with no more parts than asked for.
        assert_eq!(
            shown(Last(1), "/home/me/proj", None).as_deref(),
            Some("proj")
        );
        assert_eq!(
            shown(Last(2), "/home/me/proj", None).as_deref(),
            Some("me/proj")
        );
        assert_eq!(
            shown(Last(3), "/home/me/proj", None).as_deref(),
            Some("/home/me/proj")
        );
        assert_eq!(
            shown(Last(5), "/home/me/proj", None).as_deref(),
            Some("/home/me/proj")
        );

        // The root has no name, so the name mode leaves the segment out, as it always has.
        assert_eq!(shown(Name, "/", None), None);
        assert_eq!(shown(DirectoryMode::Path, "/", None).as_deref(), Some("/"));
        assert_eq!(shown(Home, "/", None).as_deref(), Some("/"));
        assert_eq!(shown(Last(2), "/", None).as_deref(), Some("/"));
        // An empty directory leaves it out in every mode.
        for mode in [Name, DirectoryMode::Path, Home, Relative, Last(1)] {
            assert_eq!(shown(mode, "", proj), None, "{mode:?}");
        }
    }

    #[test]
    fn shows_the_worktree_and_repository() {
        let text = |kind, template| text_with(kind, template, FULL).unwrap();
        assert_eq!(
            text(Kind::Worktree, "{name} {branch} {original_branch}"),
            "my-feature worktree-my-feature main"
        );
        assert_eq!(
            text(Kind::Repo, "{host} {owner} {name}"),
            "github.com me proj"
        );
        let both = crate::config::parse("segments = [\"repo\", \"worktree\"]").unwrap();
        let shown: Vec<String> = draw(FULL, &both).iter().map(|s| s.text()).collect();
        assert_eq!(shown, ["me/proj", "wt my-feature"]);
        // A GitLab project in subgroups has the whole path as its owner.
        let gitlab = r#"{"workspace": {"repo": {
            "host": "gitlab.com", "owner": "group/subgroup", "name": "proj"
        }}}"#;
        assert_eq!(
            text_with(Kind::Repo, "{owner}", gitlab).as_deref(),
            Some("group/subgroup")
        );
        assert_eq!(
            text_with(Kind::Repo, "{host}/{owner}/{name}", gitlab).as_deref(),
            Some("gitlab.com/group/subgroup/proj")
        );
    }

    #[test]
    fn shows_a_worktree_without_the_branches_claude_code_leaves_out() {
        let template = "{name}[ on {branch}][ from {original_branch}]";
        // A worktree a hook made has no branches.
        let hook = r#"{"worktree": {"name": "my-feature", "path": "/p"}}"#;
        assert_eq!(
            text_with(Kind::Worktree, template, hook).as_deref(),
            Some("my-feature")
        );
        // A worktree made with `git worktree add`, outside a worktree session.
        let linked = r#"{"workspace": {"git_worktree": "feature-xyz"}}"#;
        assert_eq!(
            text_with(Kind::Worktree, template, linked).as_deref(),
            Some("feature-xyz")
        );
        // A missing value outside brackets still hides the segment.
        assert_eq!(text_with(Kind::Worktree, "{name} {branch}", hook), None);
        // A repository without its owner or host keeps its name.
        let bare = r#"{"workspace": {"repo": {"name": "proj"}}}"#;
        assert_eq!(
            text_with(Kind::Repo, "[{owner}/]{name}", bare).as_deref(),
            Some("proj")
        );
    }

    #[test]
    fn shows_the_open_pull_request() {
        let text = |template, input| text_with(Kind::Pr, template, input);
        assert_eq!(
            text("{number} {review_state}", FULL).as_deref(),
            Some("1234 pending")
        );
        assert_eq!(
            text("{url}", FULL).as_deref(),
            Some("https://github.com/me/proj/pull/1234")
        );
        let pr = crate::config::parse("segments = [\"pr\"]").unwrap();
        let shown: Vec<String> = draw(FULL, &pr).iter().map(|s| s.text()).collect();
        assert_eq!(shown, ["PR #1234 pending"]);
        // A GitLab merge request.
        let mr = r#"{"pr": {"number": 7, "review_state": "approved", "kind": "mr"}}"#;
        assert_eq!(text("{kind} !{number}", mr).as_deref(), Some("mr !7"));
        // Without the kind or the review state, what's in brackets goes and the number stays.
        let template = "[{kind} ]#{number}[ {review_state}]";
        assert_eq!(text(template, FULL).as_deref(), Some("#1234 pending"));
        let bare = r#"{"pr": {"number": 7}}"#;
        assert_eq!(text(template, bare).as_deref(), Some("#7"));
        assert_eq!(text("#{number} {review_state}", bare), None);
    }

    #[test]
    fn shows_lines_changed_and_time_waiting_on_the_api() {
        let text = |template, input| text_with(Kind::Cost, template, input);
        let input = r#"{"cost": {"total_cost_usd": 0.01, "total_lines_added": 156,
            "total_lines_removed": 23, "total_api_duration_ms": 2300}}"#;
        assert_eq!(
            text("{usd} +{added} -{removed} api {api_time}", input).as_deref(),
            Some("$0.01 +156 -23 api 2.3s")
        );
        let long = r#"{"cost": {"total_cost_usd": 4, "total_api_duration_ms": 5400000}}"#;
        assert_eq!(text("{api_time}", long).as_deref(), Some("1h30m"));
        // Without one of them, nothing is drawn for it: what's in brackets goes, and a value
        // outside brackets hides the segment, as for any placeholder.
        let template = "{usd}[ +{added}][ -{removed}][ api {api_time}]";
        for missing in [
            r#"{"cost": {"total_cost_usd": 0.01}}"#,
            r#"{"cost": {"total_cost_usd": 0.01, "total_lines_added": null,
                "total_lines_removed": "3", "total_api_duration_ms": -5}}"#,
        ] {
            assert_eq!(
                text(template, missing).as_deref(),
                Some("$0.01"),
                "{missing}"
            );
            assert_eq!(text("{usd} {added}", missing), None, "{missing}");
        }
        // The rest of the cost segment draws as before.
        assert_eq!(text("{usd}[ ({rate}/h)]", input).as_deref(), Some("$0.01"));
        // Lines and API time still need a cost, as the rest of the segment does.
        let no_cost = r#"{"cost": {"total_lines_added": 5, "total_api_duration_ms": 100}}"#;
        assert_eq!(text("{added} {api_time}", no_cost), None);
    }

    #[test]
    fn shows_the_session_details() {
        let text = |template, input| text_with(Kind::Session, template, input);
        for (placeholder, value) in [
            ("{name}", "my-session"),
            ("{effort}", "high"),
            ("{fast}", "fast"),
            ("{thinking}", "thinking"),
            ("{output_style}", "default"),
            ("{agent}", "security-reviewer"),
            ("{version}", "2.1.90"),
        ] {
            assert_eq!(
                text(placeholder, FULL).as_deref(),
                Some(value),
                "{placeholder}"
            );
        }
        let session = crate::config::parse("segments = [\"session\"]").unwrap();
        let shown: Vec<String> = draw(FULL, &session).iter().map(|s| s.text()).collect();
        assert_eq!(shown, ["high fast"]);
        // Fast mode and thinking that are off draw nothing, so their brackets go.
        let off =
            r#"{"effort": {"level": "low"}, "fast_mode": false, "thinking": {"enabled": false}}"#;
        assert_eq!(
            text("{effort}[ {fast}][ {thinking}]", off).as_deref(),
            Some("low")
        );
        assert_eq!(text("{fast}", off), None);
        assert_eq!(text("{thinking}", off), None);
    }

    #[test]
    fn shows_the_prompt_cache() {
        let text = |template, input: &str| text_with(Kind::Cache, template, input);
        // Four minutes before it goes cold.
        assert_eq!(
            text("{state} {expires_in} {ttl} {hit_ratio}", FULL).as_deref(),
            Some("warm 4m 5m 91%")
        );
        let cache = crate::config::parse("segments = [\"cache\"]").unwrap();
        let shown: Vec<String> = draw(FULL, &cache).iter().map(|s| s.text()).collect();
        assert_eq!(shown, ["cache warm 4m"]);
        let cold = r#"{"prompt_cache": {"warm": false, "expires_at": null, "ttl": "1h", "hit_ratio": null}}"#;
        assert_eq!(
            text("cache {state}[ {expires_in}]", cold).as_deref(),
            Some("cache cold")
        );
        assert_eq!(text("{ttl}[ {hit_ratio}]", cold).as_deref(), Some("1h"));
        assert_eq!(text("{hit_ratio}", cold), None);
        assert_eq!(text("{expires_in}", cold), None);
        // Once expires_at has passed, the cache reads cold, whatever warm says, and has no time
        // left.
        let passed = FULL.replace("1738422240", &NOW.to_string());
        assert_eq!(
            text("{state}[ {expires_in}]", &passed).as_deref(),
            Some("cold")
        );
        // In its last second it's cold too: the clock is in whole seconds, and Claude Code's run at
        // expires_at can come just before it, which reads as a second before a whole expires_at.
        for expires_at in [
            format!("{NOW}.5"),
            format!("{NOW}.999"),
            (NOW + 1).to_string(),
        ] {
            let last_second = FULL.replace("1738422240", &expires_at);
            assert_eq!(
                text("{state}[ {expires_in}]", &last_second).as_deref(),
                Some("cold"),
                "{expires_at}"
            );
        }
        for expires_at in [format!("{}.001", NOW + 1), (NOW + 2).to_string()] {
            let warm = FULL.replace("1738422240", &expires_at);
            assert_eq!(
                text("{state}[ {expires_in}]", &warm).as_deref(),
                Some("warm <1m"),
                "{expires_at}"
            );
        }
        // An empty TTL counts as none.
        let empty_ttl = r#"{"prompt_cache": {"warm": true, "ttl": ""}}"#;
        assert_eq!(
            text("cache {state}[ ({ttl})]", empty_ttl).as_deref(),
            Some("cache warm")
        );
        // Warm without an expiry is warm with no countdown.
        let no_expiry = r#"{"prompt_cache": {"warm": true, "expires_at": null}}"#;
        assert_eq!(
            text("{state}[ {expires_in}]", no_expiry).as_deref(),
            Some("warm")
        );
        // A whole percent, rounded.
        let ratio = |ratio: &str| {
            let input = format!(r#"{{"prompt_cache": {{"hit_ratio": {ratio}}}}}"#);
            text_with(Kind::Cache, "{hit_ratio}", &input)
        };
        assert_eq!(ratio("0").as_deref(), Some("0%"));
        assert_eq!(ratio("0.005").as_deref(), Some("1%"));
        assert_eq!(ratio("1").as_deref(), Some("100%"));
    }

    #[test]
    fn shows_the_vim_mode() {
        let vim = crate::config::parse("segments = [\"vim\"]").unwrap();
        let shown: Vec<String> = draw(FULL, &vim).iter().map(|s| s.text()).collect();
        assert_eq!(shown, ["INSERT"]);
        let visual_line = r#"{"vim": {"mode": "VISUAL LINE"}}"#;
        assert_eq!(
            text_with(Kind::Vim, "-- {mode} --", visual_line).as_deref(),
            Some("-- VISUAL LINE --")
        );
    }

    #[test]
    fn shows_the_spend_limit() {
        let text = |template, input: &str| text_with(Kind::SpendLimit, template, input);
        let spend = crate::config::parse("segments = [\"spend_limit\"]").unwrap();
        let segments = draw(FULL, &spend);
        assert_eq!(segments[0].text(), "spend 63%");
        // 63% is past the medium threshold, 50.
        assert_eq!(segments[0].style(), style("yellow"));
        assert_eq!(
            text("{spent} of {limit} {period}", FULL).as_deref(),
            Some("$314.12 of $500.00 monthly")
        );
        // A month from 2025-01-15 to the reset on 2025-02-15, with 13 days 9 hours left and 62.8%
        // spent: 57% of it gone, and 110% by the reset, which comes in 10 days 10 hours.
        assert_eq!(
            text("{resets_in} {target} {delta} {projected} {eta}", FULL).as_deref(),
            Some("13d9h 57% +6% 110% 10d10h")
        );
        // The marker at 57%, where an even pace would be.
        assert_eq!(text("{bar}", FULL).as_deref(), Some("█████┃░░░░"));
        // Past the limit.
        let over = FULL.replace("62.8", "105");
        let segments = draw(&over, &spend);
        assert_eq!(segments[0].text(), "spend 105%");
        assert_eq!(segments[0].style(), style("red"));
        // Without the dollars or the period, what's in brackets goes and the percentage stays, and
        // so do the reset and the bar, but not the predictions, which need the period's length.
        let bare = r#"{"rate_limits": {"spend_limit": {"used_percentage": 62.8,
            "resets_at": 1739577600}}}"#;
        let template = "spend {percent}[ {spent} of {limit}][ {period}][ resets {resets_in}]";
        assert_eq!(
            text(template, bare).as_deref(),
            Some("spend 63% resets 13d9h")
        );
        for missing in [
            "{spent}",
            "{limit}",
            "{period}",
            "{projected}",
            "{eta}",
            "{target}",
        ] {
            assert_eq!(text(missing, bare), None, "{missing}");
        }
        let unknown = FULL.replace("monthly", "yearly");
        assert_eq!(text("{target}", &unknown), None);
        assert_eq!(text("{period}", &unknown).as_deref(), Some("yearly"));
        // A weekly period counts over seven days.
        let weekly = FULL
            .replace("monthly", "weekly")
            .replace("1739577600", "1738857600");
        assert_eq!(
            text("{target}", &weekly),
            text_with(Kind::SevenDay, "{target}", FULL)
        );
        // [show_from] and [thresholds] take it.
        let config = crate::config::parse(
            "segments = [\"spend_limit\"]\nshow_from.spend_limit = 70\nthresholds.spend_limit = [60, 90]",
        )
        .unwrap();
        assert!(draw(FULL, &config).is_empty());
        let config =
            crate::config::parse("segments = [\"spend_limit\"]\nthresholds.spend_limit = [60, 90]")
                .unwrap();
        assert_eq!(draw(FULL, &config)[0].style(), style("yellow"));
        let config =
            crate::config::parse("segments = [\"spend_limit\"]\nthresholds.spend_limit = [70, 90]")
                .unwrap();
        assert_eq!(draw(FULL, &config)[0].style(), style("green"));
    }

    #[test]
    fn leaves_out_segments_without_data() {
        assert!(texts("{}").is_empty());
        assert_eq!(texts(r#"{"cwd": "/"}"#), Vec::<String>::new());
        assert_eq!(texts(r#"{"model": {"display_name": "Opus"}}"#), ["Opus"]);
        let early = r#"{
            "context_window": {"used_percentage": null, "current_usage": null},
            "rate_limits": {"seven_day": {"used_percentage": 3}},
            "cost": {}
        }"#;
        assert_eq!(texts(early), ["7d 3%"]);
        let extras = crate::config::parse("segments = [\"repo\", \"worktree\", \"pr\"]").unwrap();
        // Without the spend limit, the other rate limits draw as before.
        let limits =
            crate::config::parse("segments = [\"five_hour\", \"seven_day\", \"spend_limit\"]")
                .unwrap();
        let without = FULL.replace("\"spend_limit\"", "\"spend_limit_\"");
        let shown: Vec<String> = draw(&without, &limits).iter().map(|s| s.text()).collect();
        assert_eq!(shown, ["5h 24%", "7d 41%"]);
        let spend = crate::config::parse("segments = [\"spend_limit\"]").unwrap();
        for input in [
            "{}",
            r#"{"rate_limits": {"spend_limit": null}}"#,
            r#"{"rate_limits": {"spend_limit": {"used_usd": 3, "limit_usd": 5, "period": "daily"}}}"#,
            r#"{"rate_limits": {"spend_limit": {"used_percentage": "62"}}}"#,
        ] {
            assert!(draw(input, &spend).is_empty(), "{input}");
        }
        let vim = crate::config::parse("segments = [\"vim\"]").unwrap();
        for input in [
            "{}",
            r#"{"vim": null}"#,
            r#"{"vim": {}}"#,
            r#"{"vim": {"mode": ""}}"#,
            r#"{"vim": {"mode": 2}}"#,
        ] {
            assert!(draw(input, &vim).is_empty(), "{input}");
        }
        let cache = crate::config::parse("segments = [\"cache\"]").unwrap();
        for input in [
            "{}",
            r#"{"prompt_cache": null}"#,
            r#"{"prompt_cache": {}}"#,
            r#"{"prompt_cache": {"warm": "yes", "ttl": ""}}"#,
        ] {
            assert!(draw(input, &cache).is_empty(), "{input}");
        }
        // Each session detail on its own, so a missing one hides the segment.
        let mut session = crate::config::parse("segments = [\"session\"]").unwrap();
        for input in [
            "{}",
            r#"{"session_name": null, "effort": null, "fast_mode": null, "thinking": null,
                "output_style": null, "agent": null, "version": null}"#,
            r#"{"session_name": "", "effort": {}, "fast_mode": false, "thinking": {"enabled": false},
                "output_style": {"name": ""}, "agent": {}, "version": ""}"#,
        ] {
            for placeholder in Kind::Session.placeholders() {
                session.format.set(
                    Kind::Session,
                    Kind::Session
                        .parse_template(&format!("{{{placeholder}}}"))
                        .unwrap(),
                );
                assert!(draw(input, &session).is_empty(), "{placeholder} in {input}");
            }
            // A template of brackets alone draws nothing, or only the spaces that pad it, and the
            // segment is left out.
            for template in [
                "[{name}][{effort}][{fast}][{version}]",
                " [{effort}][ {fast}] ",
            ] {
                let template = Kind::Session.parse_template(template).unwrap();
                session.format.set(Kind::Session, template);
                assert!(draw(input, &session).is_empty(), "{input}");
            }
        }
        for input in [
            "{}",
            r#"{"pr": null}"#,
            r#"{"pr": {"url": "https://github.com/a/b/pull/1", "review_state": "draft"}}"#,
            r#"{"pr": {"number": "12"}}"#,
            r#"{"workspace": {"current_dir": "/a"}}"#,
            r#"{"worktree": null, "workspace": {"repo": null, "git_worktree": null}}"#,
            r#"{"worktree": {"branch": "b"}, "workspace": {"repo": {"host": "h", "owner": "o"}}}"#,
            r#"{"worktree": {"name": ""}, "workspace": {"repo": {"name": ""}, "git_worktree": ""}}"#,
        ] {
            assert!(draw(input, &extras).is_empty(), "{input}");
        }
    }

    #[test]
    fn colors_percentages_by_how_much_is_used() {
        let color = |used: &str| {
            segments(&format!(
                r#"{{"context_window": {{"used_percentage": {used}}}}}"#
            ))
            .remove(0)
            .style()
        };
        assert_eq!(color("0"), style("green"));
        assert_eq!(color("49.9"), style("green"));
        assert_eq!(color("50"), style("yellow"));
        assert_eq!(color("79.9"), style("yellow"));
        assert_eq!(color("80"), style("red"));
        assert_eq!(color("100"), style("red"));
    }

    #[test]
    fn keeps_a_segment_on_its_background() {
        let config = crate::config::parse(
            r#"
            segments = ["model", "context"]
            colors.model = "black on cyan"
            colors.context = "black on usage"
            format.model = " {name:bold} "
            format.context = " {percent:bold white on red} "
            "#,
        )
        .unwrap();
        let segments = draw(FULL, &config);
        let pieces: Vec<Vec<(String, Style)>> = segments
            .iter()
            .map(|s| {
                s.pieces
                    .iter()
                    .map(|p| (p.text.clone(), p.style.clone()))
                    .collect()
            })
            .collect();
        assert_eq!(
            pieces,
            [
                vec![
                    (" ".into(), style("black on cyan")),
                    ("Opus".into(), style("bold on cyan")),
                    (" ".into(), style("black on cyan")),
                ],
                vec![
                    (" ".into(), style("black on green")),
                    ("8%".into(), style("bold white on red")),
                    (" ".into(), style("black on green")),
                ],
            ]
        );
        assert_eq!(segments[0].background, Some(crate::style::Color::Basic(6)));
        assert_eq!(segments[1].background, Some(crate::style::Color::Basic(2)));
    }

    /// `line` with its escapes taken out, and each space drawn on a background as `·`, so a
    /// test can see where each pill ends.
    fn cells(line: &str) -> String {
        let mut out = String::new();
        let mut on_background = false;
        let mut chars = line.chars().peekable();
        while let Some(c) = chars.next() {
            if c != '\x1b' {
                out.push(if c == ' ' && on_background { '·' } else { c });
                continue;
            }
            let mut sequence = String::new();
            for c in chars.by_ref() {
                sequence.push(c);
                if c.is_ascii_alphabetic() {
                    break;
                }
            }
            let Some(params) = sequence.strip_prefix('[').and_then(|s| s.strip_suffix('m')) else {
                continue;
            };
            for param in params.split(';') {
                match param.parse::<u8>() {
                    Ok(0) => on_background = false,
                    Ok(40..=48 | 100..=107) => on_background = true,
                    _ => {}
                }
            }
        }
        out
    }

    fn aligned(toml: &str, columns: usize) -> Vec<String> {
        let config = crate::config::parse(&format!(
            r#"
            lines = [["model", "directory", "fill", "cost"], ["context", "fill", "vim", "cost"]]
            colors.separator = "powerline"
            format.separator = ">"
            colors.model = "black on cyan"
            colors.directory = "black on blue"
            colors.context = "black on green"
            colors.vim = "black on yellow"
            colors.cost = "black on white"
            format.model = " {{name}} "
            format.directory = " {{name}} "
            format.context = " ctx {{percent}} "
            format.vim = " {{mode}} "
            format.cost = " {{usd}} "
            {toml}
            "#
        ))
        .unwrap();
        let session = Session::parse(FULL.as_bytes());
        let env = Env {
            session: &session,
            config: &config,
            now: Some(NOW),
            history: &[],
            branch: None,
            home: None,
        };
        lines(&env, Some(columns), true)
            .iter()
            .map(|line| cells(line))
            .collect()
    }

    #[test]
    fn aligns_each_side_of_the_rows_into_one_block() {
        // Unaligned, each side is as wide as its own segments.
        assert_eq!(
            aligned("", 44),
            [
                "·Opus·>·proj·>                  ·$0.01·>",
                "·ctx·8%·>              ·INSERT·>·$0.01·>",
            ]
        );
        // Aligned, the left sides end in the same column, and the right sides start in the same
        // column, each widened in the background of the segment at its inner edge.
        assert_eq!(
            aligned("align = true", 44),
            [
                "·Opus·>·proj·>         ··········$0.01·>",
                "·ctx·8%······>         ·INSERT·>·$0.01·>",
            ]
        );
    }

    #[test]
    fn keeps_aligned_rows_within_the_terminal() {
        // 30 columns wide less Claude Code's 4 leaves 26: the widest left and right sides, 14 and
        // 17 columns, don't fit together. The first row widens its right side into the 3 columns
        // it has spare, and the second, already full, isn't widened.
        for line in aligned("align = true", 30) {
            assert!(line.chars().count() <= 26, "{line:?}");
        }
        assert_eq!(
            aligned("align = true", 30),
            ["·Opus·>·proj·> ····$0.01·>", "·ctx·8%·>·INSERT·>·$0.01·>",]
        );
    }

    #[test]
    fn cuts_a_segment_to_its_max_width() {
        let config = crate::config::parse(
            "segments = [\"model\", \"branch\"]\nmax_width.branch = 12\nmax_width.model = 4",
        )
        .unwrap();
        let session = Session::parse(FULL.as_bytes());
        let env = Env {
            session: &session,
            config: &config,
            now: Some(NOW),
            history: &[],
            branch: Some("feat/a-very-long-branch"),
            home: None,
        };
        assert_eq!(lines(&env, None, false), ["Opus │ feat/a-very…"]);
        // A segment that fits is left whole.
        let env = Env {
            branch: Some("main"),
            ..env
        };
        assert_eq!(lines(&env, None, false), ["Opus │ main"]);
    }

    #[test]
    fn draws_a_placeholder_in_its_own_style() {
        let config = crate::config::parse(
            r#"
            segments = ["model", "context", "five_hour"]
            colors.context = "dim"
            format.model = "{name:bold}!"
            format.context = "ctx {percent:bold usage}"
            format.five_hour = "5h {percent:italic}"
            "#,
        )
        .unwrap();
        let pieces: Vec<Vec<(String, Style)>> = draw(FULL, &config)
            .into_iter()
            .map(|s| s.pieces.into_iter().map(|p| (p.text, p.style)).collect())
            .collect();
        assert_eq!(
            pieces,
            [
                vec![("Opus".into(), style("bold")), ("!".into(), style("cyan"))],
                vec![
                    ("ctx ".into(), style("dim")),
                    ("8%".into(), style("bold green"))
                ],
                // The rate limit's own style is `usage`, so its label is in the usage color.
                vec![
                    ("5h ".into(), style("green")),
                    ("24%".into(), style("italic"))
                ],
            ]
        );
    }

    #[test]
    fn shows_segments_only_from_their_value_up() {
        let config = crate::config::parse(
            "segments = [\"model\", \"directory\", \"context\", \"five_hour\", \"seven_day\", \"cost\"]\n\
             show_from.context = 10\nshow_from.five_hour = 24\nshow_from.seven_day = 41.3\nshow_from.cost = 0.02",
        )
        .unwrap();
        let shown = |input: &str| -> Vec<String> {
            draw(input, &config).into_iter().map(|s| s.text()).collect()
        };
        // FULL has context 8%, 5-hour 23.5% (24% rounded), 7-day 41.2%, and $0.01.
        assert_eq!(shown(FULL), ["Opus", "proj"]);
        let higher = FULL
            .replace("\"used_percentage\": 8", "\"used_percentage\": 10")
            .replace("23.5", "24")
            .replace("41.2", "41.3")
            .replace("0.01234", "0.02");
        assert_eq!(
            shown(&higher),
            ["Opus", "proj", "ctx 10%", "5h 24%", "7d 41%", "$0.02"]
        );
    }

    #[test]
    fn colors_each_percentage_by_its_own_thresholds() {
        let config = Config {
            thresholds: crate::config::parse(
                "thresholds = { context = [60, 85], five_hour = [0, 100], seven_day = [30, 30] }",
            )
            .unwrap()
            .thresholds,
            segments: Some(
                [Kind::Context, Kind::FiveHour, Kind::SevenDay]
                    .map(Item::Segment)
                    .to_vec(),
            ),
            ..Config::default()
        };
        let input = |context: u8, five_hour: u8, seven_day: u8| {
            format!(
                r#"{{"context_window": {{"used_percentage": {context}}},
                    "rate_limits": {{"five_hour": {{"used_percentage": {five_hour}}},
                                     "seven_day": {{"used_percentage": {seven_day}}}}}}}"#
            )
        };
        let colors = |context, five_hour, seven_day| -> Vec<Style> {
            draw(&input(context, five_hour, seven_day), &config)
                .into_iter()
                .map(|s| s.style())
                .collect()
        };
        let (green, yellow, red) = (style("green"), style("yellow"), style("red"));
        assert_eq!(
            colors(59, 0, 29),
            [green.clone(), yellow.clone(), green.clone()]
        );
        assert_eq!(
            colors(60, 99, 30),
            [yellow.clone(), yellow.clone(), red.clone()]
        );
        assert_eq!(colors(85, 100, 100), [red.clone(), red.clone(), red]);
    }

    #[test]
    fn rounds_percentages_without_a_negative_zero() {
        let text = |used: &str| {
            texts(&format!(
                r#"{{"context_window": {{"used_percentage": {used}}}}}"#
            ))
        };
        assert_eq!(text("49.5"), ["ctx 50%"]);
        assert_eq!(text("-0.4"), ["ctx 0%"]);
        assert_eq!(text("1e300"), [format!("ctx {}%", u64::MAX)]);
    }

    /// 337k tokens: 84% of a 400k auto-compact window, as Claude Code counts it, and 34% of the
    /// 1M context window.
    const NEAR_COMPACT: &str = r#"{"context_window": {
        "used_percentage": 84, "total_input_tokens": 337000, "context_window_size": 1000000
    }}"#;

    fn context_config(toml: &str) -> Config {
        crate::config::parse(&format!("segments = [\"context\"]\nbar.width = 20\n{toml}")).unwrap()
    }

    fn context_text(toml: &str, input: &str) -> Option<String> {
        draw(input, &context_config(toml)).pop().map(|s| s.text())
    }

    #[test]
    fn counts_the_context_against_the_auto_compact_window() {
        let template = "format.context = \"ctx {bar} {percent}[ {tokens}/{compact_at}]\"";
        assert_eq!(
            context_text(template, NEAR_COMPACT).as_deref(),
            Some("ctx ████████████████░░░░ 84% 337k/400k")
        );
        // The same with the scale and window written out.
        let written =
            format!("{template}\ncontext.scale = \"compact\"\ncontext.compact_window = \"auto\"");
        assert_eq!(
            context_text(&written, NEAR_COMPACT).as_deref(),
            Some("ctx ████████████████░░░░ 84% 337k/400k")
        );
    }

    #[test]
    fn counts_the_context_against_the_whole_window_and_marks_auto_compact() {
        let config = "context.scale = \"full\"\n\
                      format.context = \"ctx {bar} {percent} {tokens}/{size}[ compacts at {compact_at}]\"";
        assert_eq!(
            context_text(config, NEAR_COMPACT).as_deref(),
            Some("ctx ██████░░┃░░░░░░░░░░░ 34% 337k/1M compacts at 400k")
        );
        // Without a smaller auto-compact window there's nothing to mark.
        let whole = r#"{"context_window": {
            "used_percentage": 34, "total_input_tokens": 337000, "context_window_size": 1000000
        }}"#;
        assert_eq!(
            context_text(config, whole).as_deref(),
            Some("ctx ██████░░░░░░░░░░░░░░ 34% 337k/1M")
        );
    }

    #[test]
    fn shows_the_context_on_both_scales_at_once() {
        let config =
            "format.context = \"ctx {compact_percent} of {compact_at} · {full_percent} of {size}\"";
        assert_eq!(
            context_text(config, NEAR_COMPACT).as_deref(),
            Some("ctx 84% of 400k · 34% of 1M")
        );
        let full = format!("{config}\ncontext.scale = \"full\"");
        assert_eq!(
            context_text(&full, NEAR_COMPACT).as_deref(),
            Some("ctx 84% of 400k · 34% of 1M")
        );
    }

    #[test]
    fn draws_the_readme_s_auto_compact_example() {
        let readme = include_str!("../README.md");
        let section = &readme[readme.find("### Context and auto-compact").unwrap()..];
        let block = |fence: &str| {
            let start = section.find(fence).unwrap() + fence.len();
            &section[start..start + section[start..].find("```").unwrap()]
        };
        let config =
            crate::config::parse(&format!("segments = [\"context\"]\n{}", block("```toml\n")))
                .unwrap();
        let shown = draw(NEAR_COMPACT, &config).pop().unwrap().text();
        assert_eq!(format!("{shown}\n"), block("```text\n"));
    }

    #[test]
    fn reads_an_update_before_the_first_response_as_no_context_value() {
        // Before the first response, Claude Code sends 0 tokens and no percentage.
        let startup = Sample {
            t: NOW - 120,
            context: None,
            context_tokens: Some(0),
            context_size: Some(1_000_000),
            ..Sample::default()
        };
        let session = Session::parse(
            br#"{"context_window": {
                "used_percentage": 6, "total_input_tokens": 24000, "context_window_size": 1000000
            }}"#,
        );
        let history = [startup, Sample::new(&session, NOW)];
        let template = "format.context = \"{percent} {graph}[ compacts in {eta}]\"";
        for (setting, expected) in [
            ("context.compact_window = \"400k\"", "6% ▁"),
            ("context.compact_window = \"off\"", "2% ▁"),
            ("context.scale = \"full\"", "2% ▁"),
        ] {
            let config = context_config(&format!("{setting}\n{template}"));
            let env = Env {
                session: &session,
                config: &config,
                now: Some(NOW),
                history: &history,
                branch: None,
                home: None,
            };
            assert_eq!(all(&env).remove(0).text(), expected, "{setting}");
        }
    }

    #[test]
    fn shows_the_context_without_values_its_template_does_not_need() {
        let no_size =
            r#"{"context_window": {"used_percentage": 34, "total_input_tokens": 337000}}"#;
        let template = "format.context = \"ctx {compact_percent}[ {percent} {bar}]\"";
        assert_eq!(
            context_text(&format!("context.scale = \"full\"\n{template}"), no_size).as_deref(),
            Some("ctx 34%")
        );
        // A value outside brackets still needs to be there.
        assert_eq!(context_text("context.scale = \"full\"", no_size), None);
        let no_tokens =
            r#"{"context_window": {"used_percentage": 34, "context_window_size": 1000000}}"#;
        for window in ["400k", "off"] {
            let config = format!(
                "context.compact_window = \"{window}\"\nformat.context = \"ctx[ {{percent}}][ {{bar}}]\""
            );
            let segment = draw(no_tokens, &context_config(&config)).pop();
            assert_eq!(
                segment.as_ref().map(|s| s.text()).as_deref(),
                Some("ctx"),
                "{window}"
            );
            // Claude Code's percentage still sets the color: 34% is low.
            assert_eq!(segment.unwrap().style(), style("green"), "{window}");
        }
    }

    #[test]
    fn colors_and_shows_the_context_by_how_near_auto_compact_is() {
        let config = context_config("context.scale = \"full\"\nshow_from.context = 80");
        let segment = draw(NEAR_COMPACT, &config).pop().unwrap();
        // 34% of the whole window, but 84% of the way to auto-compact.
        assert_eq!(segment.text(), "ctx 34%");
        assert_eq!(segment.style(), style("red"));
        let earlier = NEAR_COMPACT.replace("84", "79").replace("337000", "316000");
        assert_eq!(draw(&earlier, &config).pop(), None);
    }

    #[test]
    fn counts_against_the_window_the_config_sets() {
        let template = "format.context = \"{percent}[ of {compact_at}] {bar}\"";
        let set = format!("{template}\ncontext.compact_window = \"600k\"");
        assert_eq!(
            context_text(&set, NEAR_COMPACT).as_deref(),
            Some("56% of 600k ███████████░░░░░░░░░")
        );
        let full = format!("{set}\ncontext.scale = \"full\"");
        assert_eq!(
            context_text(&full, NEAR_COMPACT).as_deref(),
            Some("34% of 600k ██████░░░░░░┃░░░░░░░")
        );
        // Off counts everything against the whole window, with no auto-compact to show.
        let off = format!("{template}\ncontext.compact_window = \"off\"");
        assert_eq!(
            context_text(&off, NEAR_COMPACT).as_deref(),
            Some("34% ██████░░░░░░░░░░░░░░")
        );
        // Older Claude Code, or auto-compact off: the percentage is of the whole window.
        assert_eq!(
            context_text(template, FULL).as_deref(),
            Some("8% █░░░░░░░░░░░░░░░░░░░")
        );
    }

    #[test]
    fn graphs_the_context_on_its_scale_and_predicts_auto_compact() {
        let config = context_config(
            "context.scale = \"full\"\nformat.context = \"{percent} {graph}[ compacts in {eta}]\"",
        );
        let session = Session::parse(NEAR_COMPACT.as_bytes());
        // 200k tokens ten minutes ago: 50% of the way to auto-compact, 20% of the whole window.
        let earlier = Sample {
            t: NOW - 600,
            context: Some(50.0),
            context_tokens: Some(200_000),
            context_size: Some(1_000_000),
            ..Sample::default()
        };
        let draw = |history: &[Sample]| {
            all(&Env {
                session: &session,
                config: &config,
                now: Some(NOW),
                history,
                branch: None,
                home: None,
            })
            .remove(0)
            .text()
        };
        // From 50% to 84% of 400k in ten minutes leaves 16% for under five more minutes.
        assert_eq!(
            draw(&[earlier, Sample::new(&session, NOW)]),
            "34% ▂▃ compacts in 4m"
        );
        // A sample from before the history kept tokens has no place on the whole window's graph.
        let old = Sample {
            context_tokens: None,
            context_size: None,
            ..earlier
        };
        assert_eq!(
            draw(&[old, Sample::new(&session, NOW)]),
            "34% ▃ compacts in 4m"
        );
    }
}

//! The status line as Claude Code would show it, drawn by the same code from sample sessions.

use std::path::Path;

use ratatui::style::{Color, Modifier, Style as TuiStyle};
use ratatui::text::{Line, Span};

use crate::config::Config;
use crate::history::Sample;
use crate::segments::{self, Env};
use crate::session::Session;

/// When every sample session is drawn. Their reset times are counted from here.
const NOW: i64 = 1_800_000_000;

/// A session to draw the preview from.
pub struct Scenario {
    pub name: &'static str,
    pub(super) session: &'static str,
    pub(super) branch: Option<&'static str>,
}

// Mid-session and near the limits have a 1M context window that auto-compacts at 400k, which
// Claude Code's percentage counts against. Without a subscription, the window is 200k, with no
// smaller auto-compact window.
const MID_SESSION: &str = r#"{
    "session_id": "preview",
    "model": {"display_name": "Opus 5.5"},
    "session_name": "fix-login-redirect", "effort": {"level": "high"}, "fast_mode": false, "thinking": {"enabled": true}, "output_style": {"name": "default"}, "version": "2.1.337",
    "workspace": {"current_dir": "/home/you/my-project", "project_dir": "/home/you/my-project", "repo": {"host": "github.com", "owner": "you", "name": "my-project"}},
    "context_window": {"used_percentage": 42, "total_input_tokens": 168000, "context_window_size": 1000000},
    "rate_limits": {
        "five_hour": {"used_percentage": 35, "resets_at": 1800007200},
        "seven_day": {"used_percentage": 18, "resets_at": 1800345600}
    },
    "cost": {"total_cost_usd": 1.23, "total_duration_ms": 3600000, "total_api_duration_ms": 840000, "total_lines_added": 156, "total_lines_removed": 23},
    "prompt_cache": {"warm": true, "expires_at": 1800000240, "ttl": "5m", "hit_ratio": 0.91},
    "vim": {"mode": "INSERT"}
}"#;

const FRESH: &str = r#"{
    "session_id": "preview",
    "model": {"display_name": "Opus 5.5"},
    "effort": {"level": "high"}, "fast_mode": false, "thinking": {"enabled": true}, "output_style": {"name": "default"}, "version": "2.1.337",
    "workspace": {"current_dir": "/home/you/my-project", "project_dir": "/home/you/my-project", "repo": {"host": "github.com", "owner": "you", "name": "my-project"}},
    "context_window": {"used_percentage": null, "context_window_size": 200000},
    "cost": {"total_cost_usd": 0, "total_duration_ms": 4000, "total_api_duration_ms": 0, "total_lines_added": 0, "total_lines_removed": 0}
}"#;

const NEAR_THE_LIMITS: &str = r#"{
    "session_id": "preview",
    "model": {"display_name": "Opus 5.5"},
    "session_name": "migrate-billing", "effort": {"level": "max"}, "fast_mode": true, "thinking": {"enabled": true}, "output_style": {"name": "default"}, "version": "2.1.337",
    "workspace": {"current_dir": "/home/you/my-project", "project_dir": "/home/you/my-project", "repo": {"host": "github.com", "owner": "you", "name": "my-project"}},
    "context_window": {"used_percentage": 91, "total_input_tokens": 364000, "context_window_size": 1000000},
    "rate_limits": {
        "five_hour": {"used_percentage": 96, "resets_at": 1800001800},
        "seven_day": {"used_percentage": 83, "resets_at": 1800172800}
    },
    "cost": {"total_cost_usd": 14.2, "total_duration_ms": 14400000, "total_api_duration_ms": 5400000, "total_lines_added": 2140, "total_lines_removed": 385},
    "pr": {"number": 1234, "url": "https://github.com/you/my-project/pull/1234", "review_state": "changes_requested"},
    "prompt_cache": {"warm": true, "expires_at": 1800002700, "ttl": "1h", "hit_ratio": 0.97}
}"#;

// A worktree session that `claude -w my-feature` started.
const IN_A_WORKTREE: &str = r#"{
    "session_id": "preview",
    "model": {"display_name": "Opus 5.5"},
    "session_name": "my-feature", "effort": {"level": "xhigh"}, "fast_mode": false, "thinking": {"enabled": true}, "output_style": {"name": "default"}, "agent": {"name": "security-reviewer"}, "version": "2.1.337",
    "workspace": {
        "current_dir": "/home/you/my-project/.claude/worktrees/my-feature",
        "project_dir": "/home/you/my-project/.claude/worktrees/my-feature",
        "git_worktree": "my-feature", "repo": {"host": "github.com", "owner": "you", "name": "my-project"}
    },
    "worktree": {"name": "my-feature", "branch": "worktree-my-feature", "original_branch": "main"},
    "pr": {"number": 1240, "url": "https://github.com/you/my-project/pull/1240", "review_state": "pending"},
    "context_window": {"used_percentage": 42, "total_input_tokens": 168000, "context_window_size": 1000000},
    "rate_limits": {
        "five_hour": {"used_percentage": 35, "resets_at": 1800007200},
        "seven_day": {"used_percentage": 18, "resets_at": 1800345600}
    },
    "cost": {"total_cost_usd": 1.23, "total_duration_ms": 3600000, "total_api_duration_ms": 840000, "total_lines_added": 156, "total_lines_removed": 23},
    "prompt_cache": {"warm": true, "expires_at": 1800000120, "ttl": "5m", "hit_ratio": 0.88}
}"#;

// Mid-session, outside a repository.
const OUTSIDE_GIT: &str = r#"{
    "session_id": "preview",
    "model": {"display_name": "Opus 5.5"},
    "session_name": "fix-login-redirect", "effort": {"level": "high"}, "fast_mode": false, "thinking": {"enabled": true}, "output_style": {"name": "default"}, "version": "2.1.337",
    "workspace": {"current_dir": "/home/you/my-project", "project_dir": "/home/you/my-project"},
    "context_window": {"used_percentage": 42, "total_input_tokens": 168000, "context_window_size": 1000000},
    "rate_limits": {
        "five_hour": {"used_percentage": 35, "resets_at": 1800007200},
        "seven_day": {"used_percentage": 18, "resets_at": 1800345600}
    },
    "cost": {"total_cost_usd": 1.23, "total_duration_ms": 3600000, "total_api_duration_ms": 840000, "total_lines_added": 156, "total_lines_removed": 23},
    "prompt_cache": {"warm": true, "expires_at": 1800000240, "ttl": "5m", "hit_ratio": 0.91}
}"#;

const NO_SUBSCRIPTION: &str = r#"{
    "session_id": "preview",
    "model": {"display_name": "Opus 5.5"},
    "session_name": "add-tests", "effort": {"level": "medium"}, "fast_mode": false, "thinking": {"enabled": true}, "output_style": {"name": "Explanatory"}, "version": "2.1.337",
    "workspace": {"current_dir": "/home/you/my-project", "project_dir": "/home/you/my-project", "repo": {"host": "github.com", "owner": "you", "name": "my-project"}},
    "context_window": {"used_percentage": 30, "total_input_tokens": 60000, "context_window_size": 200000},
    "cost": {"total_cost_usd": 3.4, "total_duration_ms": 7200000, "total_api_duration_ms": 1980000, "total_lines_added": 412, "total_lines_removed": 97},
    "prompt_cache": {"warm": false, "expires_at": 1799999700, "ttl": "5m", "hit_ratio": 0.62}
}"#;

// Behind a Claude apps gateway with a monthly spend limit, without a subscription's rate limits.
const BEHIND_A_GATEWAY: &str = r#"{
    "session_id": "preview",
    "model": {"display_name": "Opus 5.5"},
    "session_name": "quarterly-report", "effort": {"level": "high"}, "fast_mode": false, "thinking": {"enabled": true}, "output_style": {"name": "default"}, "version": "2.1.337",
    "workspace": {"current_dir": "/home/you/my-project", "project_dir": "/home/you/my-project", "repo": {"host": "github.com", "owner": "you", "name": "my-project"}},
    "context_window": {"used_percentage": 30, "total_input_tokens": 60000, "context_window_size": 200000},
    "rate_limits": {
        "spend_limit": {"used_percentage": 62.8, "resets_at": 1801440000, "used_usd": 314.12, "limit_usd": 500, "period": "monthly"}
    },
    "cost": {"total_cost_usd": 3.4, "total_duration_ms": 7200000, "total_api_duration_ms": 1980000, "total_lines_added": 412, "total_lines_removed": 97},
    "prompt_cache": {"warm": true, "expires_at": 1800000240, "ttl": "5m", "hit_ratio": 0.91}
}"#;

pub const SCENARIOS: [Scenario; 8] = [
    Scenario {
        name: "Mid-session",
        session: MID_SESSION,
        branch: Some("main"),
    },
    Scenario {
        name: "Fresh session",
        session: FRESH,
        branch: Some("main"),
    },
    Scenario {
        name: "Near the limits",
        session: NEAR_THE_LIMITS,
        branch: Some("feat/long-branch-name"),
    },
    Scenario {
        name: "No subscription",
        session: NO_SUBSCRIPTION,
        branch: Some("main"),
    },
    Scenario {
        name: "Detached HEAD",
        session: MID_SESSION,
        branch: Some("3f2a91c"),
    },
    Scenario {
        name: "In a worktree",
        session: IN_A_WORKTREE,
        branch: Some("worktree-my-feature"),
    },
    Scenario {
        name: "Outside git",
        session: OUTSIDE_GIT,
        branch: None,
    },
    Scenario {
        name: "Behind a gateway",
        session: BEHIND_A_GATEWAY,
        branch: Some("main"),
    },
];

/// The status line for `scenario` drawn with `config`, with ANSI color, as Claude Code shows it in
/// a terminal `columns` wide.
pub fn lines(config: &Config, scenario: &Scenario, columns: usize) -> Vec<String> {
    let session = Session::parse(scenario.session.as_bytes());
    let history = history(&session);
    let env = Env {
        session: &session,
        config,
        now: Some(NOW),
        history: &history,
        branch: scenario.branch,
        // The sample sessions are in this home, wherever the editor runs.
        home: Some(Path::new("/home/you")),
    };
    segments::lines(&env, Some(columns), true)
}

/// A made-up history for graphs and predictions: half an hour of growth up to the session's
/// current values.
fn history(session: &Session) -> Vec<Sample> {
    const SAMPLES: i64 = 12;
    let now = Sample::new(session, NOW);
    (0..SAMPLES)
        .map(|i| {
            let share = 0.1 + 0.9 * i as f64 / (SAMPLES - 1) as f64;
            let scale = |value: Option<f64>| value.map(|value| value * share);
            // The context grows unevenly too, as reads and tool output come and go, so {growth}
            // draws like a real session: these are what each of the 11 updates after the first
            // added. The percentage and tokens keep the same share, so the auto-compact window they
            // place stays put.
            let reads = [1.0, 0.2, 0.8, 0.3, 0.6, 0.9, 0.1, 0.4, 0.7, 0.3, 0.5];
            let read: f64 = reads[..i as usize].iter().sum::<f64>() / reads.iter().sum::<f64>();
            let context_share = 0.1 + 0.9 * read;
            // The cost graph shows how much each update added, so steady growth would draw every
            // cell full; spending that varies draws like a real session.
            let wave = [
                0.2, 0.6, 0.35, 0.9, 0.5, 1.0, 0.3, 0.7, 0.45, 0.8, 0.55, 0.65,
            ];
            let spent: f64 = wave[..=i as usize].iter().sum::<f64>() / wave.iter().sum::<f64>();
            Sample {
                t: NOW - 150 * (SAMPLES - 1 - i),
                context: now.context.map(|context| context * context_share),
                // Truncated, as tokens are whole.
                context_tokens: now
                    .context_tokens
                    .map(|tokens| (tokens as f64 * context_share) as u64),
                context_size: now.context_size,
                five_hour: scale(now.five_hour),
                seven_day: scale(now.seven_day),
                spend_limit: scale(now.spend_limit),
                cost: now.cost.map(|cost| cost * spent),
            }
        })
        .collect()
}

/// A line with the ANSI escapes the renderer writes turned into ratatui styles.
pub fn to_line(text: &str) -> Line<'static> {
    let mut spans = Vec::new();
    let mut style = TuiStyle::default();
    let mut rest = text;
    while !rest.is_empty() {
        if let Some(escape) = rest.strip_prefix("\x1b[")
            && let Some(end) = escape.find('m')
        {
            style = apply_sgr(style, &escape[..end]);
            rest = &escape[end + 1..];
            continue;
        }
        // An OSC 8 link's escapes, which draw nothing. The preview shows the text alone.
        if let Some(escape) = rest.strip_prefix("\x1b]")
            && let Some(end) = escape.find('\x07')
        {
            rest = &escape[end + 1..];
            continue;
        }
        // Past the first character, so a lone escape character can't stop the loop.
        let first = rest.chars().next().map_or(0, char::len_utf8);
        let end = rest[first..].find('\x1b').map_or(rest.len(), |i| i + first);
        spans.push(Span::styled(rest[..end].to_string(), style));
        rest = &rest[end..];
    }
    Line::from(spans)
}

/// `style` with an SGR escape's parameters, such as `1;38;5;208`, applied.
fn apply_sgr(mut style: TuiStyle, params: &str) -> TuiStyle {
    let codes: Vec<u8> = params.split(';').filter_map(|p| p.parse().ok()).collect();
    let mut i = 0;
    while i < codes.len() {
        match codes[i..] {
            [0, ..] => style = TuiStyle::default(),
            [1, ..] => style = style.add_modifier(Modifier::BOLD),
            [2, ..] => style = style.add_modifier(Modifier::DIM),
            [3, ..] => style = style.add_modifier(Modifier::ITALIC),
            [4, ..] => style = style.add_modifier(Modifier::UNDERLINED),
            [code @ 30..=37, ..] => style = style.fg(Color::Indexed(code - 30)),
            [code @ 90..=97, ..] => style = style.fg(Color::Indexed(code - 90 + 8)),
            [38, 5, index, ..] => {
                style = style.fg(Color::Indexed(index));
                i += 2;
            }
            [38, 2, r, g, b, ..] => {
                style = style.fg(Color::Rgb(r, g, b));
                i += 4;
            }
            [code @ 40..=47, ..] => style = style.bg(Color::Indexed(code - 40)),
            [code @ 100..=107, ..] => style = style.bg(Color::Indexed(code - 100 + 8)),
            [48, 5, index, ..] => {
                style = style.bg(Color::Indexed(index));
                i += 2;
            }
            [48, 2, r, g, b, ..] => {
                style = style.bg(Color::Rgb(r, g, b));
                i += 4;
            }
            _ => {}
        }
        i += 1;
    }
    style
}

/// Characters in `text` that terminals and fonts draw at different widths, so a line with them can
/// shift or wrap: private-use glyphs such as Nerd Font icons, and the selector and joiner that
/// build emoji sequences.
pub fn uncertain_width(text: &str) -> Vec<char> {
    let mut found = Vec::new();
    for c in text.chars() {
        let uncertain = matches!(
            c as u32,
            0xE000..=0xF8FF | 0xF0000..=0x10FFFD | 0xFE0F | 0x200D
        );
        if uncertain && !found.contains(&c) {
            found.push(c);
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config;

    fn plain(line: &Line) -> String {
        line.spans
            .iter()
            .map(|span| span.content.as_ref())
            .collect()
    }

    #[test]
    fn every_sample_session_parses_and_draws() {
        for scenario in &SCENARIOS {
            let session = Session::parse(scenario.session.as_bytes());
            assert!(session.model.is_some(), "{}", scenario.name);
            assert!(!lines(&Config::default(), scenario, 200).is_empty());
        }
    }

    #[test]
    fn draws_what_each_session_has() {
        // The 5-hour limit isn't in the default layout, but the sessions have it for a config that
        // adds it back.
        let config = config::parse(
            "segments = [\"model\", \"directory\", \"branch\", \"context\", \"five_hour\", \"seven_day\", \"cost\"]\n\
             format.five_hour = \"5h {percent}[ ⚠ {eta}]\"\nformat.context = \"ctx {percent} {graph}\"",
        )
        .unwrap();
        let line = |index: usize| {
            let lines = lines(&config, &SCENARIOS[index], 200);
            plain(&to_line(&lines.join("\n")))
        };
        assert_eq!(
            line(0),
            "Opus 5.5 │ my-project │ main │ ctx 42% ▂▂▃▃▃▃▄▄ │ 5h 35% │ 7d 18% │ $1.23"
        );
        assert!(!line(1).contains("ctx"), "{}", line(1));
        assert!(line(2).contains("⚠"), "{}", line(2));
        assert!(!line(3).contains("5h"), "{}", line(3));
        assert!(line(4).contains("3f2a91c"));
        assert!(
            line(5).contains("my-feature │ worktree-my-feature"),
            "{}",
            line(5)
        );
        assert!(!line(6).contains("main"));
    }

    #[test]
    fn draws_the_spend_limit_behind_a_gateway() {
        let config = config::parse("segments = [\"spend_limit\"]").unwrap();
        let line =
            |index: usize| plain(&to_line(&lines(&config, &SCENARIOS[index], 200).join("\n")));
        assert_eq!(SCENARIOS[7].name, "Behind a gateway");
        assert_eq!(line(7), "spend 63%");
        // The others have no gateway.
        for (index, scenario) in SCENARIOS.iter().enumerate().take(7) {
            assert_eq!(line(index), "", "{}", scenario.name);
        }
        // January is 31 days, and 14 days 8 hours of it are gone.
        let dashboard = config::parse(
            "segments = [\"spend_limit\"]\nformat.spend_limit = \"{percent} of {target} by {resets_in}[ {spent} of {limit}]\"",
        )
        .unwrap();
        let text = plain(&to_line(&lines(&dashboard, &SCENARIOS[7], 200).join("\n")));
        assert_eq!(text, "63% of 46% by 16d16h $314.12 of $500.00");
    }

    #[test]
    fn draws_the_vim_mode_where_a_session_has_it() {
        let config = config::parse("segments = [\"vim\"]").unwrap();
        let line =
            |index: usize| plain(&to_line(&lines(&config, &SCENARIOS[index], 200).join("\n")));
        assert_eq!(line(0), "INSERT");
        // Vim mode is off in the rest.
        assert_eq!(line(2), "");
    }

    #[test]
    fn draws_the_prompt_cache_each_sample_has() {
        let config = config::parse("segments = [\"cache\"]").unwrap();
        let line =
            |index: usize| plain(&to_line(&lines(&config, &SCENARIOS[index], 200).join("\n")));
        assert_eq!(line(0), "cache warm 4m");
        // A fresh session has had no response yet.
        assert_eq!(line(1), "");
        assert_eq!(line(2), "cache warm 45m");
        assert_eq!(line(3), "cache cold");
    }

    #[test]
    fn draws_the_session_details_each_sample_has() {
        let config = config::parse("segments = [\"session\"]").unwrap();
        let line =
            |index: usize| plain(&to_line(&lines(&config, &SCENARIOS[index], 200).join("\n")));
        assert_eq!(line(0), "high");
        assert_eq!(line(2), "max fast");
        assert_eq!(line(5), "xhigh");
    }

    #[test]
    fn draws_the_repository_worktree_and_pull_request_where_a_session_has_them() {
        let config = config::parse("segments = [\"repo\", \"worktree\"]").unwrap();
        let line = |index: usize| {
            let lines = lines(&config, &SCENARIOS[index], 200);
            plain(&to_line(&lines.join("\n")))
        };
        assert_eq!(line(0), "you/my-project");
        assert_eq!(line(5), "you/my-project │ wt my-feature");
        let pr = config::parse("segments = [\"pr\"]").unwrap();
        let pr_line =
            |index: usize| plain(&to_line(&lines(&pr, &SCENARIOS[index], 200).join("\n")));
        assert_eq!(pr_line(2), "PR #1234 changes_requested");
        assert_eq!(pr_line(5), "PR #1240 pending");
        // Mid-session is on main, with no pull request.
        assert_eq!(pr_line(0), "");
        // Outside git there's no repository or worktree.
        assert_eq!(line(6), "");
    }

    #[test]
    fn fits_the_preview_to_the_terminal_width() {
        let config = config::parse("segments = [\"model\", \"directory\", \"context\"]").unwrap();
        let line = |columns| plain(&to_line(&lines(&config, &SCENARIOS[0], columns)[0]));
        // 31 columns of text, and Claude Code keeps 4 for its edges.
        assert_eq!(line(35), "Opus 5.5 │ my-project │ ctx 42%");
        assert_eq!(line(34), "Opus 5.5 │ ctx 42%");
    }

    #[test]
    fn draws_a_link_as_its_text() {
        let line = to_line("\x1b]8;;https://a.b/c\x07\x1b[36mOpus\x1b[0m\x1b]8;;\x07 x");
        assert_eq!(plain(&line), "Opus x");
        assert_eq!(
            line.spans[0].style,
            TuiStyle::default().fg(Color::Indexed(6))
        );
        // With links on, the preview reads as it does without them.
        let linked = config::parse("links = true\nsegments = [\"directory\", \"repo\"]").unwrap();
        let unlinked = config::parse("segments = [\"directory\", \"repo\"]").unwrap();
        let line = |config| plain(&to_line(&lines(config, &SCENARIOS[0], 200).join("\n")));
        assert_eq!(line(&linked), "my-project │ you/my-project");
        assert_eq!(line(&linked), line(&unlinked));
        assert!(lines(&linked, &SCENARIOS[0], 200)[0].contains("\x1b]8;;"));
    }

    #[test]
    fn turns_background_escapes_into_backgrounds() {
        let style = |escape: &str| to_line(&format!("\x1b[{escape}mx")).spans[0].style;
        assert_eq!(
            style("30;46"),
            TuiStyle::default()
                .fg(Color::Indexed(0))
                .bg(Color::Indexed(6))
        );
        assert_eq!(style("101"), TuiStyle::default().bg(Color::Indexed(9)));
        assert_eq!(
            style("48;5;238"),
            TuiStyle::default().bg(Color::Indexed(238))
        );
        assert_eq!(
            style("48;2;0;95;135"),
            TuiStyle::default().bg(Color::Rgb(0, 95, 135))
        );
    }

    #[test]
    fn turns_escapes_into_styles() {
        let line = to_line(
            "\x1b[1;36mOpus\x1b[0m\x1b[2m │ \x1b[0m\x1b[38;2;255;135;0mx\x1b[0m plain\x1b[38;5;208my",
        );
        let styles: Vec<(String, TuiStyle)> = line
            .spans
            .iter()
            .map(|span| (span.content.to_string(), span.style))
            .collect();
        assert_eq!(
            styles,
            [
                (
                    "Opus".to_string(),
                    TuiStyle::default()
                        .add_modifier(Modifier::BOLD)
                        .fg(Color::Indexed(6))
                ),
                (
                    " │ ".to_string(),
                    TuiStyle::default().add_modifier(Modifier::DIM)
                ),
                (
                    "x".to_string(),
                    TuiStyle::default().fg(Color::Rgb(255, 135, 0))
                ),
                (" plain".to_string(), TuiStyle::default()),
                ("y".to_string(), TuiStyle::default().fg(Color::Indexed(208))),
            ]
        );
        assert_eq!(plain(&to_line("\x1b[97mz")), "z");
        assert_eq!(
            to_line("\x1b[97mz").spans[0].style.fg,
            Some(Color::Indexed(15))
        );
        // A stray escape is kept as text rather than looping.
        assert_eq!(plain(&to_line("a\x1bb")), "a\x1bb");
        assert_eq!(plain(&to_line("\u{e0a0} 日\x1b[1m本")), "\u{e0a0} 日本");
    }

    #[test]
    fn flags_characters_of_uncertain_width() {
        assert_eq!(uncertain_width("ctx │ █░ ▁▂ ⚠ 日本"), Vec::<char>::new());
        assert_eq!(
            uncertain_width("\u{e0a0} main \u{e0a0} ⚠\u{fe0f} 👩\u{200d}💻"),
            ['\u{e0a0}', '\u{fe0f}', '\u{200d}']
        );
    }
}

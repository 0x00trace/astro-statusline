//! Runs the built binary the way Claude Code does: session JSON on stdin, `COLUMNS` in the
//! environment, and only a zero exit with output on stdout counting as a status line.

use std::fs;
use std::io::Write;
use std::process::{Command, Stdio};
use std::time::{SystemTime, UNIX_EPOCH};

struct Output {
    stdout: String,
    stderr: String,
}

fn run(stdin: &[u8], env: &[(&str, &str)]) -> Output {
    run_with_config(None, stdin, env)
}

/// Runs with `config` as the config file, or with none, but never with the user's own. History
/// goes to a fresh state directory unless `env` names one in `XDG_STATE_HOME`.
fn run_with_config(config: Option<&str>, stdin: &[u8], env: &[(&str, &str)]) -> Output {
    let config_home = tempfile::tempdir().expect("create a config dir");
    let state_home = tempfile::tempdir().expect("create a state dir");
    if let Some(config) = config {
        let dir = config_home.path().join("astro-statusline");
        fs::create_dir(&dir).expect("create the config's dir");
        fs::write(dir.join("config.toml"), config).expect("write the config");
    }
    let mut command = Command::new(env!("CARGO_BIN_EXE_astro-statusline"));
    command
        .env_remove("COLUMNS")
        .env_remove("NO_COLOR")
        .env("XDG_CONFIG_HOME", config_home.path())
        .env("XDG_STATE_HOME", state_home.path())
        .envs(env.iter().copied())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = command.spawn().expect("spawn the binary");
    child
        .stdin
        .take()
        .expect("stdin is piped")
        .write_all(stdin)
        .expect("write stdin");
    let output = child.wait_with_output().expect("wait for the binary");
    assert!(output.status.success(), "exit status {}", output.status);
    Output {
        stdout: String::from_utf8(output.stdout).expect("utf-8 stdout"),
        stderr: String::from_utf8(output.stderr).expect("utf-8 stderr"),
    }
}

#[test]
fn renders_a_colored_line_from_the_session() {
    let out = run(
        br#"{"model": {"display_name": "Opus"}, "workspace": {"current_dir": "/home/me/proj"}}"#,
        &[],
    );
    assert_eq!(
        out.stdout,
        "\x1b[36mOpus\x1b[0m\x1b[2m │ \x1b[0m\x1b[34mproj\x1b[0m\n"
    );
    assert_eq!(out.stderr, "");
}

/// Every default segment, colored. Later changes to how segments are built must keep this line
/// byte for byte. The input has a 5-hour limit, which the default layout leaves out.
#[test]
fn renders_every_default_segment_byte_for_byte() {
    let root = tempfile::tempdir().expect("create a repo dir");
    let repo = root.path().join("proj");
    fs::create_dir_all(repo.join(".git")).expect("create .git");
    fs::write(repo.join(".git/HEAD"), "ref: refs/heads/main\n").expect("write HEAD");
    let input = format!(
        r#"{{
            "model": {{"display_name": "Opus"}},
            "workspace": {{"current_dir": "{}"}},
            "context_window": {{"used_percentage": 63}},
            "rate_limits": {{
                "five_hour": {{"used_percentage": 12}},
                "seven_day": {{"used_percentage": 85}}
            }},
            "cost": {{"total_cost_usd": 1.234}}
        }}"#,
        repo.display()
    );
    let out = run(input.as_bytes(), &[]);
    let separator = "\x1b[2m │ \x1b[0m";
    let expected = [
        "\x1b[36mOpus\x1b[0m",
        "\x1b[34mproj\x1b[0m",
        "\x1b[35mmain\x1b[0m",
        "\x1b[33mctx 63%\x1b[0m",
        "\x1b[31m7d 85%\x1b[0m",
        "\x1b[2m$1.23\x1b[0m",
    ]
    .join(separator);
    assert_eq!(out.stdout, format!("{expected}\n"));
    assert_eq!(out.stderr, "");
}

/// Odd values render the way they always have: control characters stripped, percentages
/// rounded and clamped, and a negative cost shown as is.
#[test]
fn renders_odd_values_byte_for_byte() {
    let input = br#"{
        "model": {"display_name": "O\u0007pus"},
        "context_window": {"used_percentage": -0.4},
        "rate_limits": {"seven_day": {"used_percentage": 1e300}},
        "cost": {"total_cost_usd": -1}
    }"#;
    let out = run(input, &[("NO_COLOR", "1")]);
    assert_eq!(
        out.stdout,
        "Opus │ ctx 0% │ 7d 18446744073709551615% │ $-1.00\n"
    );
    // 44 columns less the edge reserve is exactly the line without cost, the lowest priority.
    let out = run(input, &[("NO_COLOR", "1"), ("COLUMNS", "44")]);
    assert_eq!(out.stdout, "Opus │ ctx 0% │ 7d 18446744073709551615%\n");
}

#[test]
fn shows_the_worktree_and_repository_only_while_claude_code_sends_them() {
    let config = "segments = [\"model\", \"repo\", \"worktree\"]";
    let draw = |input: &[u8]| run_with_config(Some(config), input, &[("NO_COLOR", "1")]);
    for input in [
        &br#"{"model": {"display_name": "Opus"}}"#[..],
        br#"{"model": {"display_name": "Opus"}, "worktree": null, "workspace": {"repo": null}}"#,
    ] {
        let out = draw(input);
        assert_eq!(out.stdout, "Opus\n");
        assert_eq!(out.stderr, "");
    }
    let out = draw(
        br#"{"model": {"display_name": "Opus"},
            "workspace": {"repo": {"host": "github.com", "owner": "anthropics", "name": "claude-code"}},
            "worktree": {"name": "my-feature", "branch": "worktree-my-feature", "original_branch": "main"}}"#,
    );
    assert_eq!(
        out.stdout,
        "Opus │ anthropics/claude-code │ wt my-feature\n"
    );
    assert_eq!(out.stderr, "");
}

#[test]
fn shows_the_pull_request_only_while_claude_code_sends_it() {
    let config = "segments = [\"model\", \"pr\"]";
    let draw = |input: &[u8]| run_with_config(Some(config), input, &[("NO_COLOR", "1")]);
    for input in [
        &br#"{"model": {"display_name": "Opus"}}"#[..],
        br#"{"model": {"display_name": "Opus"}, "pr": null}"#,
        br#"{"model": {"display_name": "Opus"}, "pr": {"review_state": "draft"}}"#,
    ] {
        let out = draw(input);
        assert_eq!(out.stdout, "Opus\n");
        assert_eq!(out.stderr, "");
    }
    let out = draw(
        br#"{"model": {"display_name": "Opus"},
            "pr": {"number": 1234, "url": "https://github.com/anthropics/claude-code/pull/1234",
                   "review_state": "pending"}}"#,
    );
    assert_eq!(out.stdout, "Opus │ PR #1234 pending\n");
    assert_eq!(out.stderr, "");
}

#[test]
fn shows_the_session_details_only_while_claude_code_sends_them() {
    let config = "segments = [\"model\", \"session\"]";
    let draw = |input: &[u8]| run_with_config(Some(config), input, &[("NO_COLOR", "1")]);
    for input in [
        &br#"{"model": {"display_name": "Opus"}}"#[..],
        br#"{"model": {"display_name": "Opus"}, "effort": null, "fast_mode": null}"#,
        br#"{"model": {"display_name": "Opus"}, "effort": {"level": 3}, "fast_mode": true}"#,
    ] {
        let out = draw(input);
        assert_eq!(out.stdout, "Opus\n");
        assert_eq!(out.stderr, "");
    }
    let out = draw(
        br#"{"model": {"display_name": "Opus"}, "effort": {"level": "xhigh"}, "fast_mode": true,
            "thinking": {"enabled": true}, "version": "2.1.90"}"#,
    );
    assert_eq!(out.stdout, "Opus │ xhigh fast\n");
    assert_eq!(out.stderr, "");
}

#[test]
fn shows_the_vim_mode_only_while_vim_mode_is_on() {
    let config = "segments = [\"model\", \"vim\"]";
    let draw = |input: &[u8]| run_with_config(Some(config), input, &[("NO_COLOR", "1")]);
    for input in [
        &br#"{"model": {"display_name": "Opus"}}"#[..],
        br#"{"model": {"display_name": "Opus"}, "vim": null}"#,
        br#"{"model": {"display_name": "Opus"}, "vim": {"mode": null}}"#,
    ] {
        let out = draw(input);
        assert_eq!(out.stdout, "Opus\n");
        assert_eq!(out.stderr, "");
    }
    let out = draw(br#"{"model": {"display_name": "Opus"}, "vim": {"mode": "NORMAL"}}"#);
    assert_eq!(out.stdout, "Opus │ NORMAL\n");
    assert_eq!(out.stderr, "");
}

#[test]
fn shows_the_spend_limit_only_while_claude_code_sends_it() {
    let config = "segments = [\"model\", \"spend_limit\"]\n\
                  format.spend_limit = \"spend {percent}[ {spent} of {limit}]\"";
    let draw = |input: &[u8]| run_with_config(Some(config), input, &[("NO_COLOR", "1")]);
    for input in [
        &br#"{"model": {"display_name": "Opus"}}"#[..],
        br#"{"model": {"display_name": "Opus"}, "rate_limits": {"spend_limit": null}}"#,
        br#"{"model": {"display_name": "Opus"}, "rate_limits": {"spend_limit": {"period": "daily"}}}"#,
    ] {
        let out = draw(input);
        assert_eq!(out.stdout, "Opus\n");
        assert_eq!(out.stderr, "");
    }
    let out = draw(
        br#"{"model": {"display_name": "Opus"}, "rate_limits": {"spend_limit":
            {"used_percentage": 62.8, "resets_at": 1739577600}}}"#,
    );
    assert_eq!(out.stdout, "Opus │ spend 63%\n");
    let out = draw(
        br#"{"model": {"display_name": "Opus"}, "rate_limits": {"spend_limit":
            {"used_percentage": 105, "used_usd": 525, "limit_usd": 500, "period": "monthly"}}}"#,
    );
    assert_eq!(out.stdout, "Opus │ spend 105% $525.00 of $500.00\n");
    assert_eq!(out.stderr, "");
}

/// A session with something to link in each segment that links.
const LINKABLE: &[u8] = br#"{"model": {"display_name": "Opus"},
    "workspace": {"current_dir": "/home/me/my proj",
                  "repo": {"host": "github.com", "owner": "anthropics", "name": "claude-code"}},
    "pr": {"number": 1234, "url": "https://github.com/anthropics/claude-code/pull/1234",
           "review_state": "pending"}}"#;

/// `text` without its OSC 8 escapes.
fn without_links(text: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(start) = rest.find("\x1b]8;") {
        out.push_str(&rest[..start]);
        let end = rest[start..].find('\x07').expect("every link escape ends");
        rest = &rest[start + end + 1..];
    }
    out + rest
}

/// How many links `text` opens and how many it closes.
fn links_opened_and_closed(text: &str) -> (usize, usize) {
    let closed = text.matches("\x1b]8;;\x07").count();
    (text.matches("\x1b]8;;").count() - closed, closed)
}

#[test]
fn links_the_pull_request_repository_and_directory_byte_for_byte() {
    let config = "links = true\nsegments = [\"directory\", \"repo\", \"pr\", \"model\"]";
    let out = run_with_config(Some(config), LINKABLE, &[]);
    let separator = "\x1b[2m │ \x1b[0m";
    let expected = [
        "\x1b]8;;file:///home/me/my%20proj\x07\x1b[34mmy proj\x1b[0m\x1b]8;;\x07",
        "\x1b]8;;https://github.com/anthropics/claude-code\x07\x1b[94manthropics/claude-code\x1b[0m\x1b]8;;\x07",
        "\x1b]8;;https://github.com/anthropics/claude-code/pull/1234\x07\x1b[96mPR #1234 pending\x1b[0m\x1b]8;;\x07",
        "\x1b[36mOpus\x1b[0m",
    ]
    .join(separator);
    assert_eq!(out.stdout, format!("{expected}\n"));
    assert_eq!(out.stderr, "");
    // NO_COLOR leaves the links.
    let out = run_with_config(Some(config), LINKABLE, &[("NO_COLOR", "1")]);
    assert_eq!(links_opened_and_closed(&out.stdout), (3, 3));
    assert_eq!(
        without_links(&out.stdout),
        "my proj │ anthropics/claude-code │ PR #1234 pending │ Opus\n"
    );
}

#[test]
fn keeps_a_hostile_url_inside_its_link() {
    let config = "links = true\nsegments = [\"pr\"]";
    let input =
        br#"{"pr": {"number": 1, "url": "https://h/x\u001b]8;;https://evil\u0007 \u001b[31m"}}"#;
    let out = run_with_config(Some(config), input, &[("NO_COLOR", "1")]);
    assert_eq!(
        out.stdout,
        "\x1b]8;;https://h/x%1B%5D8%3B%3Bhttps://evil%07%20%1B%5B31m\x07PR #1\x1b]8;;\x07\n"
    );
    // A link to anything but a web page is left out, and the segment stays.
    let input = br#"{"pr": {"number": 1, "url": "javascript:alert(1)"}}"#;
    let out = run_with_config(Some(config), input, &[("NO_COLOR", "1")]);
    assert_eq!(out.stdout, "PR #1\n");
}

#[test]
fn draws_no_link_around_a_segment_cut_to_nothing() {
    // 4 columns, all Claude Code's edges, leave no room for any text.
    let config = "links = true\nlines = [[\"pr\"], [\"directory\"]]";
    let out = run_with_config(Some(config), LINKABLE, &[("COLUMNS", "4")]);
    assert_eq!(out.stdout, "\n");
    let config = format!("{config}\npadding = 3");
    let out = run_with_config(Some(&config), LINKABLE, &[("COLUMNS", "10")]);
    assert_eq!(out.stdout, "\n");
}

#[test]
fn draws_no_powerline_separator_in_a_row_with_no_room() {
    let config = "segments = [\"model\"]\n\
                  [colors]\nseparator = \"powerline\"\nmodel = \"white on blue\"\n\
                  [format]\nseparator = \">\"";
    let input = br#"{"model": {"display_name": "Opus"}}"#;
    // 4 columns are all Claude Code's edges, and with 5 the one column left is the closing
    // separator's, so neither leaves room for any text.
    for columns in ["4", "5"] {
        let out = run_with_config(Some(config), input, &[("COLUMNS", columns)]);
        assert_eq!(out.stdout, "\n", "{columns}");
    }
    let padded = format!("padding = 3\n{config}");
    let out = run_with_config(Some(&padded), input, &[("COLUMNS", "10")]);
    assert_eq!(out.stdout, "\n");
    // With room for an ellipsis, the row still ends in its closing separator.
    let out = run_with_config(Some(config), input, &[("COLUMNS", "6")]);
    assert_eq!(out.stdout, "\x1b[37;44m…\x1b[0m\x1b[34m>\x1b[0m\n");
}

#[test]
fn links_take_no_columns() {
    let segments = "segments = [\"model\", \"directory\", \"repo\", \"pr\", \"fill\", \"cost\"]";
    let mut dropped = false;
    for columns in ["12", "20", "30", "45", "52", "60", "80"] {
        let draw = |links: bool| {
            let config = format!("{segments}\nlinks = {links}");
            let env = [("NO_COLOR", "1"), ("COLUMNS", columns)];
            run_with_config(Some(&config), LINKABLE, &env).stdout
        };
        let (linked, plain) = (draw(true), draw(false));
        assert_eq!(without_links(&linked), plain, "at {columns} columns");
        let (opened, closed) = links_opened_and_closed(&linked);
        assert_eq!(opened, closed, "at {columns} columns");
        dropped |= opened < 3;
    }
    assert!(dropped, "some width should drop a linked segment");
}

#[test]
fn closes_every_link_even_in_a_cut_segment() {
    let config = "links = true\nsegments = [\"pr\", \"repo\", \"directory\"]\n\
                  max_width.pr = 6\nmax_width.repo = 8";
    let out = run_with_config(Some(config), LINKABLE, &[]);
    assert_eq!(links_opened_and_closed(&out.stdout), (3, 3));
    assert!(
        out.stdout.contains(
            "\x1b]8;;https://github.com/anthropics/claude-code/pull/1234\x07\x1b[96mPR #1…\x1b[0m\x1b]8;;\x07"
        ),
        "{:?}",
        out.stdout
    );
    assert!(
        out.stdout.contains("anthrop…\x1b[0m\x1b]8;;\x07"),
        "{:?}",
        out.stdout
    );
    // A lone segment a narrow terminal cuts: 10 columns leave 6.
    let config = "links = true\nsegments = [\"pr\"]";
    let out = run_with_config(
        Some(config),
        LINKABLE,
        &[("NO_COLOR", "1"), ("COLUMNS", "10")],
    );
    assert_eq!(
        out.stdout,
        "\x1b]8;;https://github.com/anthropics/claude-code/pull/1234\x07PR #1…\x1b]8;;\x07\n"
    );
}

#[test]
fn drops_segments_in_the_configured_order() {
    let input = br#"{"model": {"display_name": "Opus"}, "cwd": "/home/me/project",
        "cost": {"total_cost_usd": 1.5}}"#;
    let draw = |config: &str| {
        let env = [("NO_COLOR", "1"), ("COLUMNS", "24")];
        run_with_config(Some(config), input, &env).stdout
    };
    // "Opus │ project │ $1.50" is 22 columns; 24 leave 20.
    assert_eq!(draw(""), "Opus │ project\n");
    assert_eq!(draw("drop_order = [\"directory\"]"), "Opus │ $1.50\n");
    assert_eq!(
        draw("drop_order = [\"model\", \"cost\"]"),
        "project │ $1.50\n"
    );
}

#[test]
fn draws_each_row_s_separator_and_keeps_the_padding_free() {
    let input = br#"{"model": {"display_name": "Opus"}, "cwd": "/home/me/project",
        "context_window": {"used_percentage": 63}, "cost": {"total_cost_usd": 1.5}}"#;
    let draw = |config: &str, columns: &str| {
        let env = [("NO_COLOR", "1"), ("COLUMNS", columns)];
        run_with_config(Some(config), input, &env).stdout
    };
    let rows = "lines = [[\"model\", \"directory\"], [\"context\", \"cost\"], [\"cost\"]]\n";
    let config = format!("{rows}format.separator = [\" | \", \" · \"]");
    assert_eq!(
        draw(&config, "80"),
        "Opus | project\nctx 63% · $1.50\n$1.50\n"
    );
    // "ctx 63% · $1.50" is 15 columns: 19 leave room for it, but not with 2 columns of padding
    // at each end.
    let config = "segments = [\"context\", \"cost\"]\nformat.separator = \" · \"";
    assert_eq!(draw(config, "19"), "ctx 63% · $1.50\n");
    assert_eq!(draw(&format!("padding = 2\n{config}"), "19"), "ctx 63%\n");
}

#[test]
fn pushes_segments_after_a_fill_to_the_right_edge() {
    let input = br#"{"model": {"display_name": "Opus"}, "cwd": "/home/me/project",
        "cost": {"total_cost_usd": 1.5}}"#;
    let config = "segments = [\"model\", \"directory\", \"fill\", \"cost\"]";
    let draw = |columns: Option<&str>| {
        let mut env = vec![("NO_COLOR", "1")];
        env.extend(columns.map(|columns| ("COLUMNS", columns)));
        run_with_config(Some(config), input, &env).stdout
    };
    // 34 columns leave 30: "Opus │ project" is 14 and "$1.50" is 5, so 11 spaces between.
    assert_eq!(draw(Some("34")), "Opus │ project           $1.50\n");
    assert_eq!(draw(None), "Opus │ project │ $1.50\n");
}

#[test]
fn honors_no_color_and_columns() {
    let input = br#"{"model": {"display_name": "Opus"}, "cwd": "/home/me/project"}"#;
    assert_eq!(run(input, &[("NO_COLOR", "1")]).stdout, "Opus │ project\n");
    // 14 columns less the edge reserve leaves room for "Opus" but not the directory.
    let out = run(input, &[("NO_COLOR", "1"), ("COLUMNS", "14")]);
    assert_eq!(out.stdout, "Opus\n");
}

#[test]
fn bad_input_exits_zero_without_errors() {
    for input in [&b""[..], b"not json", b"[]", b"{\"model\": null}", b"\xff"] {
        let out = run(input, &[("COLUMNS", "nonsense")]);
        assert_eq!(out.stdout, "\n");
        assert_eq!(out.stderr, "");
    }
}

#[test]
fn reads_segments_and_colors_from_the_config_file() {
    let config = r#"
        segments = ["directory", "model"]

        [colors]
        model = "bold 208"
        separator = ""

        [format]
        separator = " · "
    "#;
    let out = run_with_config(
        Some(config),
        br#"{"model": {"display_name": "Opus"}, "workspace": {"current_dir": "/home/me/proj"}}"#,
        &[],
    );
    assert_eq!(
        out.stdout,
        "\x1b[34mproj\x1b[0m · \x1b[1;38;5;208mOpus\x1b[0m\n"
    );
    assert_eq!(out.stderr, "");
}

#[test]
fn shows_the_directory_from_the_home_in_the_home_mode() {
    let config = "segments = [\"directory\"]\ndirectory.mode = \"home\"";
    let input = br#"{"workspace": {"current_dir": "/home/me/proj/src"}}"#;
    let shown = |home: &str| {
        let out = run_with_config(Some(config), input, &[("NO_COLOR", "1"), ("HOME", home)]);
        assert_eq!(out.stderr, "");
        out.stdout
    };
    assert_eq!(shown("/home/me"), "~/proj/src\n");
    assert_eq!(shown("/home/someone-else"), "/home/me/proj/src\n");
}

#[test]
fn an_invalid_config_falls_back_to_the_defaults() {
    let input = br#"{"model": {"display_name": "Opus"}, "cwd": "/home/me/proj"}"#;
    for config in [
        "segments = [\"git\"]",
        "colors.model = \"purple\"",
        "[colors",
        "format.model = \"{nope}\"",
        "segments = [\"model\"]\nlines = [[\"model\"]]",
    ] {
        let out = run_with_config(Some(config), input, &[("NO_COLOR", "1")]);
        assert_eq!(out.stdout, "Opus │ proj\n", "{config}");
        assert!(out.stderr.contains("config.toml: "), "{}", out.stderr);
        assert!(
            out.stderr
                .ends_with("astro-statusline: using the default config\n"),
            "{}",
            out.stderr
        );
    }
}

#[test]
fn draws_templates_and_bars_from_the_config_file() {
    let config = r##"
        segments = ["context", "cost"]

        [format]
        context = "ctx {bar} {percent}[ of {size}]"
        cost = "[[{usd}]]"

        [bar]
        width = 4
        full = "#"
        empty = "."
    "##;
    let input = br#"{"context_window": {"used_percentage": 63}, "cost": {"total_cost_usd": 1.5}}"#;
    let out = run_with_config(Some(config), input, &[("NO_COLOR", "1")]);
    assert_eq!(out.stdout, "ctx ##.. 63% │ [$1.50]\n");
    assert_eq!(out.stderr, "");
}

#[test]
fn predicts_rate_limits_from_the_clock() {
    let config = r#"
        segments = ["five_hour", "cost"]

        [format]
        five_hour = "5h {percent} resets {resets_in}[ ⚠ limit in {eta}]"
        cost = "{usd}[ ({rate}/h)]"
    "#;
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_secs();
    // An hour and 30 seconds left of the 5-hour window, so the countdown reads 1h even if the
    // binary reads the clock a few seconds later. With 90% used, 100% comes in about 26 minutes.
    let input = format!(
        r#"{{
            "rate_limits": {{"five_hour": {{"used_percentage": 90, "resets_at": {}}}}},
            "cost": {{"total_cost_usd": 2, "total_duration_ms": 3600000}}
        }}"#,
        now + 3630
    );
    let out = run_with_config(Some(config), input.as_bytes(), &[("NO_COLOR", "1")]);
    assert_eq!(
        out.stdout,
        "5h 90% resets 1h ⚠ limit in 26m │ $2.00 ($2.00/h)\n"
    );
}

#[test]
fn counts_down_the_prompt_cache_from_the_clock() {
    let config = "segments = [\"model\", \"cache\"]\nformat.cache = \"cache {state}[ {expires_in}][ {hit_ratio}]\"";
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_secs();
    let draw = |expires_at: String| {
        let input = format!(
            r#"{{"model": {{"display_name": "Opus"}},
                "prompt_cache": {{"warm": true, "expires_at": {expires_at}, "ttl": "1h",
                                  "hit_ratio": 0.91}}}}"#
        );
        run_with_config(Some(config), input.as_bytes(), &[("NO_COLOR", "1")])
    };
    // 45 minutes and 30 seconds left, so it reads 45m even if the binary reads the clock a few
    // seconds later.
    let out = draw((now + 2730).to_string());
    assert_eq!(out.stdout, "Opus │ cache warm 45m 91%\n");
    assert_eq!(out.stderr, "");
    // Once it has passed, the cache reads cold.
    let out = draw((now - 10).to_string());
    assert_eq!(out.stdout, "Opus │ cache cold 91%\n");
    let out = draw("null".to_string());
    assert_eq!(out.stdout, "Opus │ cache warm 91%\n");
    // Without prompt_cache, the segment is left out.
    let out = run_with_config(
        Some(config),
        br#"{"model": {"display_name": "Opus"}}"#,
        &[("NO_COLOR", "1")],
    );
    assert_eq!(out.stdout, "Opus\n");
    assert_eq!(out.stderr, "");
}

const GRAPH_CONFIG: &str = r#"
    segments = ["context"]
    format.context = "ctx {percent} {graph}"
"#;

fn context_update(session_id: &str, used: u32) -> String {
    format!(r#"{{"session_id": "{session_id}", "context_window": {{"used_percentage": {used}}}}}"#)
}

/// Every file under `dir`, relative to it.
fn files_under(dir: &std::path::Path) -> Vec<String> {
    let mut files = Vec::new();
    let mut pending = vec![dir.to_path_buf()];
    while let Some(next) = pending.pop() {
        for entry in fs::read_dir(&next).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                pending.push(path);
            } else {
                files.push(path.strip_prefix(dir).unwrap().display().to_string());
            }
        }
    }
    files
}

#[test]
fn graphs_values_across_runs_of_one_session() {
    let state = tempfile::tempdir().unwrap();
    let env = [
        ("NO_COLOR", "1"),
        ("XDG_STATE_HOME", state.path().to_str().unwrap()),
    ];
    let draw = |used| {
        let out = run_with_config(
            Some(GRAPH_CONFIG),
            context_update("abc", used).as_bytes(),
            &env,
        );
        assert_eq!(out.stderr, "");
        out.stdout
    };
    assert_eq!(draw(10), "ctx 10% ▁\n");
    assert_eq!(draw(60), "ctx 60% ▁▅\n");
    let file = state.path().join("astro-statusline/sessions/abc.json");
    let before = fs::read(&file).unwrap();
    // A refresh with nothing new draws the same graph and leaves the file alone.
    assert_eq!(draw(60), "ctx 60% ▁▅\n");
    assert_eq!(fs::read(&file).unwrap(), before);
    assert_eq!(
        files_under(state.path()),
        ["astro-statusline/sessions/abc.json"]
    );
}

#[test]
fn keeps_no_history_unless_a_graph_is_shown() {
    let state = tempfile::tempdir().unwrap();
    let env = [("XDG_STATE_HOME", state.path().to_str().unwrap())];
    let input = context_update("abc", 10);
    run_with_config(None, input.as_bytes(), &env);
    // A graph in a segment that isn't shown doesn't count.
    let hidden = "segments = [\"model\"]\nformat.context = \"{graph}\"";
    run_with_config(Some(hidden), input.as_bytes(), &env);
    assert_eq!(files_under(state.path()), Vec::<String>::new());
}

#[test]
fn keeps_no_history_for_a_session_id_that_isnt_a_plain_name() {
    let state = tempfile::tempdir().unwrap();
    let env = [
        ("NO_COLOR", "1"),
        ("XDG_STATE_HOME", state.path().to_str().unwrap()),
    ];
    for id in ["../escape", "a/b", ""] {
        let out = run_with_config(Some(GRAPH_CONFIG), context_update(id, 60).as_bytes(), &env);
        // The graph still shows the current value.
        assert_eq!(out.stdout, "ctx 60% ▅\n", "{id}");
    }
    assert_eq!(files_under(state.path()), Vec::<String>::new());
    assert!(!state.path().join("escape.json").exists());
}

#[test]
fn predicts_the_context_filling_from_recent_history() {
    let state = tempfile::tempdir().unwrap();
    let sessions = state.path().join("astro-statusline/sessions");
    fs::create_dir_all(&sessions).unwrap();
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_secs();
    // 40% two minutes ago and 50% one minute ago. At 60% now, that's 10 points a minute, so 100%
    // comes in 4 minutes, even if a few seconds pass before the binary reads the clock.
    fs::write(
        sessions.join("abc.json"),
        format!(
            r#"{{"samples": [{{"t": {}, "context": 40}}, {{"t": {}, "context": 50}}]}}"#,
            now - 120,
            now - 60
        ),
    )
    .unwrap();
    let config = "segments = [\"context\"]\nformat.context = \"ctx {percent}[ full in {eta}]\"";
    let env = [
        ("NO_COLOR", "1"),
        ("XDG_STATE_HOME", state.path().to_str().unwrap()),
    ];
    let out = run_with_config(Some(config), context_update("abc", 60).as_bytes(), &env);
    assert_eq!(out.stdout, "ctx 60% full in 4m\n");
    // A session with no history yet has no rate to go on.
    let out = run_with_config(Some(config), context_update("new", 60).as_bytes(), &env);
    assert_eq!(out.stdout, "ctx 60%\n");
}

#[test]
fn counts_the_context_against_auto_compact_or_the_whole_window() {
    let state = tempfile::tempdir().unwrap();
    let env = [
        ("NO_COLOR", "1"),
        ("XDG_STATE_HOME", state.path().to_str().unwrap()),
    ];
    // Claude Code counts the percentage against the auto-compact window, 400k of a 1M window.
    let update = |used: u32, tokens: u32| {
        format!(
            r#"{{"session_id": "abc", "context_window": {{"used_percentage": {used},
                "total_input_tokens": {tokens}, "context_window_size": 1000000}}}}"#
        )
    };
    let compact = r#"
        segments = ["context"]
        bar.width = 20
        format.context = "ctx {bar} {percent}[ {tokens}/{compact_at}]"
    "#;
    let out = run_with_config(Some(compact), update(84, 337_000).as_bytes(), &env);
    assert_eq!(out.stdout, "ctx ████████████████░░░░ 84% 337k/400k\n");
    assert_eq!(out.stderr, "");
    let full = r#"
        segments = ["context"]
        bar.width = 20

        [context]
        scale = "full"

        [format]
        context = "ctx {bar} {percent} {graph}[ · {compact_percent} of {compact_at}]"
    "#;
    // Over two runs of one session, the graph counts each against the whole window.
    run_with_config(Some(full), update(50, 200_000).as_bytes(), &env);
    let out = run_with_config(Some(full), update(84, 337_000).as_bytes(), &env);
    assert_eq!(
        out.stdout,
        "ctx ██████░░┃░░░░░░░░░░░ 34% ▂▃ · 84% of 400k\n"
    );
    assert_eq!(out.stderr, "");
}

#[test]
fn draws_one_line_per_row_and_fits_each() {
    let config = r#"lines = [["model"], ["context", "cost"]]"#;
    let full = br#"{
        "model": {"display_name": "Opus"},
        "context_window": {"used_percentage": 63},
        "cost": {"total_cost_usd": 1.5}
    }"#;
    let draw = |input: &[u8], env: &[(&str, &str)]| {
        let mut env = env.to_vec();
        env.push(("NO_COLOR", "1"));
        run_with_config(Some(config), input, &env).stdout
    };
    assert_eq!(draw(full, &[]), "Opus\nctx 63% │ $1.50\n");
    // 14 columns leave 10: room for the model, and for the context but not the cost.
    assert_eq!(draw(full, &[("COLUMNS", "14")]), "Opus\nctx 63%\n");
    // A row with nothing to show is left out, and with nothing at all, one empty line clears
    // the status line.
    assert_eq!(
        draw(br#"{"model": {"display_name": "Opus"}}"#, &[]),
        "Opus\n"
    );
    assert_eq!(
        draw(br#"{"cost": {"total_cost_usd": 1.5}}"#, &[]),
        "$1.50\n"
    );
    assert_eq!(draw(b"{}", &[]), "\n");
    let out = run_with_config(Some("lines = []"), full, &[]);
    assert_eq!(out.stdout, "\n");
}

#[test]
fn the_config_editor_needs_a_terminal() {
    let config_home = tempfile::tempdir().expect("create a config dir");
    let output = Command::new(env!("CARGO_BIN_EXE_astro-statusline"))
        .arg("config")
        .env("XDG_CONFIG_HOME", config_home.path())
        .stdin(Stdio::null())
        .output()
        .expect("run the binary");
    assert!(!output.status.success());
    assert!(output.stdout.is_empty());
    let stderr = String::from_utf8(output.stderr).expect("utf-8 stderr");
    assert_eq!(
        stderr,
        "astro-statusline config: needs a terminal to run in\n"
    );
    assert!(!config_home.path().join("astro-statusline").exists());
}

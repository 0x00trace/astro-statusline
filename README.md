# astro-statusline

A status line for [Claude Code](https://code.claude.com/docs/en/statusline), written in Rust.

```text
Opus 5.5 │ astro-statusline │ main │ ctx 63% │ 7d 85% │ $1.23
```

From left to right: the model, the current directory, the git branch, how full the context window is,
how much of the 7-day rate limit you've used, and the session's estimated cost. Percentages are green
below 50%, yellow below 80%, and red from 80% up, unless the config moves those points. The context
counts toward auto-compact, as Claude Code's `/context` does, unless
[`[context]`](#context-and-auto-compact) says to count the whole window. A segment is left out until
Claude Code sends its data. For example, rate limits appear only for claude.ai subscribers, after the
first response.
A [config file](#configure) changes which segments show and in what order, their colors and text, and
can add bars, graphs, predictions, and more rows.

The 5-hour limit has a segment too, `five_hour`. It isn't in the default layout while Claude Code
doesn't send a 5-hour limit. To show it when it does, add `"five_hour"` to `segments` in the config
file, or under Layout in `astro-statusline config`. Seven more segments are left out of the
default layout, and added the same way: `repo`, the repository, such as `anthropics/claude-code`,
`worktree`, the git worktree the session is in, `pr`, the current branch's open pull request,
`session`, the effort level, fast mode, and other details of the session, `cache`, whether the
prompt cache is warm and how long it stays so, `vim`, the vim mode while vim mode is on, and
`spend_limit`, how much of a Claude apps gateway's spend limit you've used.

## Install

```sh
cargo install --path .
```

Then point Claude Code at it in `~/.claude/settings.json` (or `$CLAUDE_CONFIG_DIR/settings.json`). The
[editor](#edit-in-the-terminal) can do this for you, or add it by hand:

```json
{
  "statusLine": {
    "type": "command",
    "command": "~/.cargo/bin/astro-statusline",
    "refreshInterval": 1
  }
}
```

Claude Code re-runs the command after events like a new message, but not when the terminal is resized.
`refreshInterval` also re-runs it every second, the shortest interval Claude Code allows, so the line
fits again within a second of a resize. A run takes about half a millisecond.

## Edit in the terminal

```sh
astro-statusline config
```

opens a full-screen editor for the [config file](#configure), with the status line drawn at the top as
Claude Code would show it, by the same code. The preview changes as you type, before anything is saved.

- **Preview**: `[` and `]` switch between sample sessions: mid-session, a fresh session, near the
  limits, without a subscription (no rate limits), a detached `HEAD`, in a worktree, outside git,
  and behind a Claude apps gateway with a spend limit. `<` and `>` set the terminal width it stands
  in for, marked with `┊`, to see what drops on a narrow terminal. Glyphs that terminals draw at
  different widths, such as Nerd Font icons, are flagged under it.
- **Presets**: configs to start from: Default (every key at its default, with comments), Plain ASCII
  (for fonts without box drawing), Powerline (needs a Nerd Font), and Dashboard (two rows with bars,
  graphs, and predictions). The preview shows the one you're on, and Enter replaces the config with
  it. Nothing is written until you save.
- **Settings**: pick a group on the left and press Enter to edit a key on the right. A template lists
  its placeholders, and Tab inserts one: in a `[ ]` group when Claude Code can leave its value out,
  so the segment still shows without it, or bare when the segment always has it or the cursor is
  already in a group. A value with a mistake shows what's wrong and isn't kept until
  it's fixed. A style opens a picker: arrow keys choose from the 256 colors, `b` `d` `i` `u` turn
  attributes on and off, `x` clears the color, and `t` types any style, such as `#ff8700`. `r` takes a
  key out of the file, back to its default.
- **Layout**: `J` and `K` (or Shift and an arrow) move a segment within its row, to the next row, or
  into "Not shown". `n` adds a row and `d` removes a row or a segment.
- **Saving** (`s`) changes only what you edited: comments, key order, and formatting stay. A config
  that's a symlink, as dotfile managers make, is written through to its target. The previous file is
  kept as `config.toml.bak`. If the file changed on disk since the editor read it, it asks before
  overwriting. A read-only file, such as one Nix home-manager makes, isn't touched: the editor offers to
  print the TOML when you quit instead. Quitting (`q`) with unsaved changes asks first.
- **Claude Code**: when its settings don't run astro-statusline, this sets `statusLine` to run the
  program you started the editor with, every second. It shows what changes first, keeps every other
  setting, and keeps the previous file as `settings.json.bak`.

A config that isn't valid TOML at all can't be edited key by key, so the editor says where the mistake
is and doesn't open. A config with another kind of mistake, such as an unknown color, opens with the
mistake shown, and saving waits until it's fixed.

## Configure

The config file is `~/.config/astro-statusline/config.toml`, or
`$XDG_CONFIG_HOME/astro-statusline/config.toml` when `XDG_CONFIG_HOME` is set to an absolute path.
Every key is optional. These are the defaults:

```toml
# The segments to show, left to right. Leave one out to hide it. five_hour, the 5-hour limit,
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
```

Changes apply the next time the line refreshes. If the file has a mistake, such as an unknown key,
segment, color, or placeholder, the whole file is ignored and the line uses the defaults. To see the
error, run the command by hand:

```sh
astro-statusline </dev/null
```

### Colors

A style is words separated by spaces, each one of these:

- An attribute: `bold`, `dim`, `italic`, or `underline`.
- A color, at most one per style: `black`, `red`, `green`, `yellow`, `blue`, `magenta`, `cyan`, or
  `white`, a `bright_` version of any of those such as `bright_red`, a 256-color number from `0` to
  `255` (quoted, as in `"208"`), or `"#rrggbb"`.
- `on` and a color, at most once per style, for the background: `"black on cyan"`.

For example, `model = "bold #ff8700"`. An empty string, `""`, draws plain text.

`colors.separator = "powerline"` draws each separator in the backgrounds of the segments on either
side of it, with one more after the last segment of a row, for the arrows of a powerline theme. Set
`format.separator` to the arrow, such as `"\ue0b0"` (U+E0B0, from a Nerd Font), give segments
backgrounds, and put spaces in their templates so the text doesn't touch the arrows:

```toml
[colors]
model = "black on cyan"
directory = "white on blue"
context = "black on usage"
separator = "powerline"

[format]
separator = "\ue0b0"
model = " {name} "
directory = " {name} "
context = " {percent} "
```

`on usage` takes the usage color as the background. A placeholder's own style keeps its segment's
background unless it names one, so the segment stays on its background throughout. With `NO_COLOR`
powerline separators are drawn as plain text, with no closing one.

The context and rate-limit segments take `usage_low`, `usage_medium`, or `usage_high` by how much is
used: their styles default to `usage`, which stands for that usage style. `usage` works in those three
segments' styles and templates only. `[thresholds]` sets where the usage style changes, in whole
percents, for each segment on its own: `context = [60, 85]` draws the context in the low color below
60%, medium from 60%, and high from 85%.

A placeholder can have its own style, written after a colon: `{percent:bold}`. Its value is drawn in
that style, and the rest of the template in the segment's. For a dim label and a bold percentage in
the usage color:

```toml
[colors]
context = "dim"

[format]
context = "ctx {percent:bold usage}"
```

### Formats

Each segment's text comes from its template in `[format]`. `{name}` is replaced by a value, and text
in `[` and `]` shows only when every value inside it is there. Put predictions in brackets, since
they come and go:

| Segment | Placeholders |
|---|---|
| `model` | `{name}` |
| `session` | `{name}` `{effort}` `{fast}` `{thinking}` `{output_style}` `{agent}` `{version}` |
| `directory` | `{name}`, as `[directory] mode` shows it |
| `repo` | `{host}` `{owner}` `{name}` |
| `branch` | `{branch}` |
| `worktree` | `{name}` `{branch}` `{original_branch}` |
| `pr` | `{number}` `{review_state}` `{kind}` `{url}` |
| `context` | `{percent}` `{bar}` `{graph}` `{growth}` `{eta}` `{tokens}` `{size}` `{compact_at}` `{compact_percent}` `{full_percent}` |
| `five_hour`, `seven_day` | `{percent}` `{bar}` `{graph}` `{resets_in}` `{projected}` `{eta}` `{target}` `{delta}` |
| `spend_limit` | `{percent}` `{bar}` `{graph}` `{resets_in}` `{projected}` `{eta}` `{target}` `{delta}` `{spent}` `{limit}` `{period}` |
| `cost` | `{usd}` `{rate}` `{graph}` `{added}` `{removed}` `{api_time}` |
| `cache` | `{state}` `{expires_in}` `{ttl}` `{hit_ratio}` |
| `vim` | `{mode}` |

- `{bar}`: the percentage as a bar of `[bar] width` cells. A cell fills for each whole step. On a rate
  limit, `[bar] marker` marks where `{target}` falls: ahead of the fill, you're under pace; inside it,
  over. On the context with `[context] scale = "full"`, it marks where auto-compact starts.
- `{graph}`: the latest values, one cell each, up to `[graph] width`. Percentages use a fixed 0 to 100
  scale. The cost graph shows how much each update added, scaled to the largest one in view. An
  update that leaves the cost as it was, such as one where only the context changed, adds no cell.
- `{growth}` on the context: how many tokens each change in the context added, one cell each, up to
  `[graph] width`, scaled to the largest in view, as the cost graph is. It shows which turns filled the
  context, such as a large file read or a long tool output. A drop, as when the conversation compacts,
  adds nothing. An update that leaves the token count as it was, such as one where only the cost
  changed, adds no cell. It's missing while Claude Code doesn't send the token count, so put it in
  brackets.
- `{tokens}`, `{size}`: tokens in the context window, and the most it holds, such as `126k` and `200k`.
- `{compact_at}`: the auto-compact window, such as `400k`. It shows only while that's smaller than
  the context window.
- `{compact_percent}`, `{full_percent}`: the context as a percentage of the auto-compact window and of
  the whole context window, whatever `[context] scale` is.
- `{resets_in}`: time until the rate-limit window resets, such as `2h13m`.
- `{projected}`: the share of the limit you'll have used when it resets, at your average pace since the
  window started. It waits until 15% of the window has passed.
- `{eta}` on a rate limit: when you'll hit 100% at that pace. It shows only if that comes before the
  reset, and reads `now` once you're there.
- `{target}`: where usage would be by now at an even pace that reaches exactly 100% at the reset, the
  share of the window gone, such as `57%`.
- `{delta}`: how far `{percent}` is over or under `{target}`, such as `+8%` or `-16%`.
- `{eta}` on the context: when it reaches the auto-compact window, or fills the whole window without
  one, at the rate it grew over the last 15 minutes of work. It doesn't count down while you're idle.
- `{rate}`: the session's cost per hour so far, idle time included.
- `{added}`, `{removed}`: lines of code added and removed in the session, such as `156` and `23`.
  For `+156 -23`, write `+{added} -{removed}`.
- `{api_time}`: time spent waiting on API responses in the session, such as `2.3s`, `14m`, or
  `1h30m`.
- `{host}`, `{owner}`, `{name}` on the repository: from its `origin` remote, such as `github.com`,
  `anthropics`, and `claude-code`. A GitLab project in subgroups has the whole path as its owner,
  such as `group/subgroup`. Claude Code doesn't send the repository without an `origin` remote.
- `{name}`, `{branch}`, `{original_branch}` on the worktree: its name, its branch, and the branch
  checked out before the session entered it. In a worktree session, as `claude -w` starts, all
  three are there, except that a worktree made by a hook has no branches. In a worktree made with
  `git worktree add`, only `{name}` is, so put the others in brackets.
- `{number}`, `{review_state}`, `{kind}`, `{url}` on the pull request: the current branch's open pull
  request, or GitLab merge request, which Claude Code sends only while it finds one open.
  `{review_state}` is `approved`, `pending`, `changes_requested`, or `draft`, and `{kind}` is `mr`
  for a merge request. Either can be missing, so put them in brackets.
- `{name}`, `{effort}`, `{fast}`, `{thinking}`, `{output_style}`, `{agent}`, `{version}` on the
  session: the session's name, set with `--name` or `/rename` or else the title Claude Code gives
  it; the effort level, `low`, `medium`, `high`, `xhigh`, or `max`; `fast` while fast mode is on;
  `thinking` while extended thinking is on; the output style; the agent, with `--agent` or agent
  settings; and the Claude Code version. Each is missing while Claude Code doesn't send it, and
  `{fast}` and `{thinking}` while the setting is off, so put them in brackets, as in
  `{effort}[ {fast}]`. The segment shows once its template draws something.
- `{state}`, `{expires_in}`, `{ttl}`, `{hit_ratio}` on the prompt cache: `warm` while the cached
  prompt is within its TTL and `cold` after; the time until it goes cold, such as `4m`, missing once
  it's cold; the TTL, `5m` or `1h`; and cache reads as a share of all input tokens, such as `91%`.
  Claude Code sends the prompt cache after the session's first response, from v2.1.251, and runs
  the status line again when it goes cold. `{hit_ratio}` is missing while nothing has been read or
  written, so put it in brackets.
- `{mode}` on the vim mode: `NORMAL`, `INSERT`, `VISUAL`, or `VISUAL LINE`. Claude Code sends it
  only while vim mode is on. It also shows the mode below the prompt, as `-- INSERT --`; to show it
  only on the status line, add `"hideVimModeIndicator": true` to the `statusLine` settings.
- `{spent}`, `{limit}`, `{period}` on the spend limit: the dollars spent and the limit, such as
  `$314.12` and `$500.00`, and the period, `daily`, `weekly`, or `monthly`. Claude Code sends the
  spend limit only behind a Claude apps gateway that has one, and reads these three from the gateway
  about every five minutes, from v2.1.284, so they can be missing: put them in brackets. Its
  `{percent}` goes past 100% once the limit is passed. The period sets the window that
  `{projected}`, `{eta}`, `{target}`, and `{delta}` count over: a day, a week, or the calendar month
  before the reset, in UTC. Without it, those four are missing.

A segment still needs the data it's about: the context segment shows only with a context percentage,
the cost segment only with a cost, and so on, whatever the template says. A value outside brackets
that's missing hides its whole segment. Bracketed text is also what a segment gives up first on a
[narrow terminal](#behavior), last first, so put what you'd miss least at the end. To write a
literal brace or bracket, double it: `{{`, `}}`, `[[`, `]]`.

`[show_from]` hides a segment until its value reaches a number: `seven_day = 50` shows the 7-day
limit from 50% used, and `cost = 1.0` shows the cost from $1. It compares the exact value, before
rounding, so `seven_day = 24` still hides 23.5%, which shows as `24%`.

`[max_width]` cuts a segment to a number of columns, ending in `…`, wherever it is and however wide
the terminal: `branch = 20` draws `feat/a-very-long-br…` for a long branch. A segment with `[ ]`
groups leaves them out first, last first, and is cut only if what's left is still too wide.

`[directory] mode` sets what the directory segment's `{name}` shows. With the current directory
`/home/me/proj/crates/core/src`, Claude Code started in `/home/me/proj`, and the home directory
`/home/me`:

| `mode` | Shows |
|---|---|
| `"name"`, the default | `src` |
| `"path"` | `/home/me/proj/crates/core/src` |
| `"home"` | `~/proj/crates/core/src` |
| `"relative"` | `crates/core/src` |
| `"last 2"` | `core/src` |

- `"relative"` counts from `workspace.project_dir`, the directory Claude Code was started in. In
  that directory itself it shows the directory's name, `proj`. Outside it, or when Claude Code
  doesn't send it, it shows what `"home"` shows.
- `"home"` takes the home directory from `HOME`, or from your user account when `HOME` is unset or
  empty. Outside the home directory it shows the full path.
- `"last N"` takes any number from 1 up. A path with N parts or fewer shows in full, from the `/`.

For example, two rows with bars, graphs, and predictions:

```toml
lines = [
  ["model", "directory", "branch"],
  ["context", "seven_day", "cost"],
]

[format]
separator = " · "
context = "ctx {bar} {percent} {graph}[ full in {eta}]"
seven_day = "7d {bar} {percent}[ ({delta})][ → {projected}]"
cost = "{usd} {graph}[ ({rate}/h)]"

[bar]
width = 8
```

```text
Opus 5.5 · astro-statusline · main
ctx ████░░░░ 58% ▂▃▃▃▄▄▅▅ full in 16m · 7d ██░┃░░░░ 30% (-13%) → 70% · $1.23 ▃▆▄██▅▄ ($0.82/h)
```

A row with nothing to show is left out, so the second row appears with the first response.

`"fill"` in a row pushes the segments after it to the right edge, with spaces between, as the line
can be no wider than the terminal less Claude Code's edges and `padding`:

```toml
segments = ["model", "directory", "branch", "fill", "context", "cost"]
```

A row has at most one fill. When it's too wide, the fill counts as a separator, so the two sides
never touch. Without `COLUMNS` the fill is drawn as a separator. Claude Code shows notifications on
the status line's row and cuts its right end to make room for them, so a filled row loses its right
side first while a notification shows.

`align = true` lines several rows up as one block. Each row's left side is widened to the widest left
side of any row, and its right side, after a fill, to the widest right side, so with powerline
separators the pills end and start in the same columns on every row. The left side's last segment
gets the spaces at its end and the right side's first segment at its start, in that segment's
background. A row widens only into the room it has, the right side giving way first, so it never
grows past the terminal.

### Context and auto-compact

Claude Code compacts the conversation once the context reaches the auto-compact window, which can be
smaller than the context window, such as 400k of a 1M window. `/autocompact` sets it. While
auto-compact is on, Claude Code counts the context percentage against that window, as `/context`
does: with 337k tokens of a 1M window, the context segment shows 84%, how far along the way to
auto-compact it is. `[context]` sets what the segment counts against:

- `scale = "compact"`, the default, counts `{percent}`, `{bar}`, and `{graph}` against the
  auto-compact window, so they reach 100% as it compacts.
- `scale = "full"` counts them against the whole context window, and the bar draws `[bar] marker`
  where auto-compact starts.

On either scale, the usage color, `[thresholds]`, `[show_from]`, and `{eta}` go by how near
auto-compact is, and `{compact_percent}` and `{full_percent}` show each percentage, so a segment can
show both:

```toml
[context]
scale = "full"

[format]
context = "ctx {bar} {full_percent} of {size}[ · {compact_percent} of {compact_at}]"
```

```text
ctx ███░┃░░░░░ 34% of 1M · 84% of 400k
```

`compact_window` says what the auto-compact window is:

- `"auto"`, the default, works it out from what Claude Code sends. Claude Code doesn't send the
  window, but its percentage and the token count place it, and this takes the roundest number that
  fits. The percentage is a whole number, so the window can be off while little is used: a 400k window
  reads right from 5% used, and may read `300k` or `500k` before that. A window that isn't a round
  number takes longer, such as `165k` for `167k` at 30%. At 100%, which Claude Code doesn't count
  past, it can't tell, so the marker and `{compact_at}` leave out the last update before auto-compact.
- A number of tokens, such as `400000` or `"400k"`, sets it. Set it for a window that isn't a round
  number, or for Claude Code before 2.1.337, which counts the percentage against the whole window.
- `"off"` counts everything against the whole window, as with auto-compact off.

With auto-compact off, Claude Code counts the whole window, so both scales agree and there's no
`{compact_at}` or marker.

### Links

`links = true` makes three segments OSC 8 links, which open on Ctrl+click (Cmd+click on macOS):

| Segment | Opens |
|---|---|
| `pr` | the pull request, at the URL Claude Code sends |
| `repo` | the repository's page, `https://{host}/{owner}/{name}`, as GitHub and GitLab lay it out |
| `directory` | the current directory, as a `file://` URL |

A link covers its whole segment, takes no columns, and closes where the segment ends, even when
`[max_width]` or a narrow terminal cuts it short. A segment without what its link needs, such as a
repository without an owner, shows as plain text.

Links are off by default, since not every terminal opens them. iTerm2, Kitty, and WezTerm do, and tmux
and SSH can strip them, depending on their configuration. If a link's text shows but doesn't open,
Claude Code may not have detected that your terminal supports links: start it with
`FORCE_HYPERLINK=1 claude`. `NO_COLOR` leaves links on. The `file://` link names no host, so over
SSH it opens the path on the machine the terminal runs on.

### History

Graphs, and the context's `{growth}` and `{eta}`, need to know how values changed, and Claude Code
sends only the current ones. When a segment that's shown uses them, each session keeps a small history
file in `~/.local/state/astro-statusline/sessions/` (or under `$XDG_STATE_HOME`). It's written only
when a value changes, holds the last 64 updates, and is deleted after 7 days without use. Without a
graph, or a context `{growth}` or `{eta}`, in the config, nothing is written.

## Behavior

- **Narrow terminals**: Claude Code passes the terminal width in `COLUMNS`. When a row doesn't fit,
  segments drop in this order: cost, prompt cache, repository, session, 7-day, pull request, spend
  limit, 5-hour, worktree, branch, directory, vim mode, model. Context goes last. The order holds
  wherever the config puts them, and each row is fitted on its own. Before a segment drops, it
  leaves out its template's `[ ]` groups one at a time, last first: `"{usd}[ {rate}/h][ {graph}]"`
  draws `$18.48 $0.95/h ▂▅█`, then `$18.48 $0.95/h`, then `$18.48`, and only then is the cost
  dropped. `drop_order` names segments to
  drop first, in its order, ahead of the rest: `drop_order = ["branch"]` drops the branch before the
  cost. A row gets the terminal width less 4 columns, which Claude Code keeps at its edges. If you
  set `padding` in Claude Code's `statusLine` settings, set the same `padding` here: Claude Code
  takes that many columns at each end, and the config can't read it from there.
- **Color**: set `NO_COLOR` to any non-empty value to turn colors off, whatever the config says.
  It leaves [links](#links) on.
- **Git**: the branch comes from the repository's `HEAD` file, so no `git` process runs. Linked
  worktrees and submodules work. Repositories that use the reftable ref format show no branch.
- **Bad input**: missing, null, or mistyped fields leave out their segment. The program always exits 0
  and never writes errors to stdout.

## Try it

```sh
echo '{"model":{"display_name":"Opus"},"workspace":{"current_dir":"'"$PWD"'"},"context_window":{"used_percentage":25}}' \
  | cargo run -q
```

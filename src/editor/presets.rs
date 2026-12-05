//! Configs to start from. Applying one replaces the config being edited, which stays unsaved until
//! the user saves it.

use crate::config::DEFAULTS;

pub struct Preset {
    pub name: &'static str,
    pub about: &'static str,
    pub text: &'static str,
}

pub const PRESETS: [Preset; 4] = [
    Preset {
        name: "Default",
        about: "Every key at its default, with a comment on each.",
        text: DEFAULTS,
    },
    Preset {
        name: "Plain ASCII",
        about: "Only ASCII characters, for fonts without box drawing or block elements.",
        text: PLAIN_ASCII,
    },
    Preset {
        name: "Powerline",
        about: "Segments on backgrounds with arrows between. Needs a Nerd Font.",
        text: POWERLINE,
    },
    Preset {
        name: "Dashboard",
        about: "Two rows, with bars, graphs, and predictions.",
        text: DASHBOARD,
    },
];

const PLAIN_ASCII: &str = r##"# astro-statusline: the Plain ASCII preset. Only ASCII characters, for fonts without box
# drawing or block elements.
segments = ["model", "directory", "branch", "context", "seven_day", "cost"]

[format]
separator = " | "
context = "ctx {percent} {bar}"

[bar]
width = 8
full = "#"
empty = "-"
marker = "|"

[graph]
chars = "_.-=+*#"
"##;

const POWERLINE: &str = r##"# astro-statusline: the Powerline preset. Segments on backgrounds with arrows between them,
# which need a Nerd Font.
lines = [
  ["model", "directory", "fill", "branch"],
  ["context", "seven_day", "cost"],
]

[colors]
model = "black on cyan"
directory = "black on blue"
branch = "black on magenta"
context = "black on usage"
# For five_hour, the 5-hour limit, if you add it to lines.
five_hour = "black on usage"
seven_day = "black on usage"
cost = "white on 238"
# For repo, worktree, pr, session, cache, vim, and spend_limit, if you add them to lines.
repo = "black on bright_blue"
worktree = "black on bright_magenta"
pr = "black on bright_cyan"
session = "black on yellow"
cache = "black on bright_green"
vim = "bold black on white"
spend_limit = "black on usage"
separator = "powerline"

[format]
# U+E0B0, the powerline arrow.
separator = "\ue0b0"
model = " {name} "
directory = " {name} "
branch = " \ue0a0 {branch} "
context = " ctx {percent:bold black} "
# For five_hour, if you add it to lines.
five_hour = " 5h {percent:bold black} "
seven_day = " 7d {percent:bold black} "
cost = " {usd} "
# For repo, worktree, pr, session, cache, vim, and spend_limit, if you add them to lines.
repo = " {owner}/{name} "
worktree = " wt {name} "
pr = " PR #{number}[ {review_state}] "
session = " {effort}[ {fast}] "
cache = " cache {state}[ {expires_in}] "
vim = " {mode} "
spend_limit = " spend {percent:bold black} "
"##;

const DASHBOARD: &str = r##"# astro-statusline: the Dashboard preset. Two rows, with bars, graphs, and predictions.
lines = [
  ["model", "directory", "branch"],
  ["context", "seven_day", "cost"],
]

[format]
separator = " · "
context = "ctx {bar} {percent} {graph}[ full in {eta}]"
# For five_hour, the 5-hour limit, if you add it to lines.
five_hour = "5h {bar} {percent}[ ({delta})][ ⚠ limit in {eta}][ resets {resets_in}]"
seven_day = "7d {bar} {percent}[ ({delta})][ → {projected}]"
cost = "{usd} {graph}[ ({rate}/h)]"
# For spend_limit, a Claude apps gateway's spend limit, if you add it to lines.
spend_limit = "spend {bar} {percent}[ ({delta})][ {spent} of {limit}][ resets {resets_in}]"

[bar]
width = 8
"##;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config;
    use crate::editor::doc::Doc;
    use crate::render::SeparatorStyle;

    #[test]
    fn every_preset_is_a_config_the_editor_can_edit() {
        for preset in &PRESETS {
            assert!(config::parse(preset.text).is_ok(), "{}", preset.name);
            assert_eq!(Doc::parse(preset.text).unwrap().text(), preset.text);
        }
    }

    #[test]
    fn each_preset_is_what_it_says() {
        // The default preset names every segment, which is what leaving them out means.
        let default = config::parse(PRESETS[0].text).unwrap();
        assert_eq!(default.rows(), config::Config::default().rows());
        assert_eq!(
            config::Config {
                segments: None,
                ..default
            },
            config::Config::default()
        );
        assert!(PLAIN_ASCII.is_ascii());
        let powerline = config::parse(POWERLINE).unwrap();
        assert_eq!(powerline.colors.separator, SeparatorStyle::Powerline);
        assert!(config::parse(DASHBOARD).unwrap().needs_history());
    }

    #[test]
    fn no_preset_shows_the_5_hour_limit_but_each_keeps_its_look() {
        use crate::segments::Kind;
        for preset in &PRESETS {
            let config = config::parse(preset.text).unwrap();
            assert!(!config.shows(Kind::FiveHour), "{}", preset.name);
        }
        // Added back in Layout, the 5-hour limit takes the preset's look.
        let powerline = config::parse(POWERLINE).unwrap();
        assert_eq!(
            *powerline.colors.get(Kind::FiveHour),
            "black on usage".parse().unwrap()
        );
        assert_eq!(
            *powerline.format.template(Kind::FiveHour),
            Kind::FiveHour
                .parse_template(" 5h {percent:bold black} ")
                .unwrap()
        );
        let dashboard = config::parse(DASHBOARD).unwrap();
        assert!(dashboard.format.template(Kind::FiveHour).uses("eta"));
    }
}

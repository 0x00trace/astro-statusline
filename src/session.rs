//! The session JSON that Claude Code writes to the status line command's stdin.
//!
//! Claude Code omits many fields until they apply and sends `null` for others early in a session,
//! so every field here is optional. A field of the wrong type reads as missing, so one odd value
//! costs one segment, not the whole line.

use std::path::{Path, PathBuf};

use serde::Deserialize;
use serde::de::{DeserializeOwned, Deserializer};
use serde_json::Value;

#[derive(Debug, Default, Deserialize)]
pub struct Session {
    #[serde(default, deserialize_with = "lenient")]
    pub session_id: Option<String>,
    #[serde(default, deserialize_with = "lenient")]
    pub cwd: Option<PathBuf>,
    #[serde(default, deserialize_with = "lenient")]
    pub model: Option<Model>,
    #[serde(default, deserialize_with = "lenient")]
    pub workspace: Option<Workspace>,
    #[serde(default, deserialize_with = "lenient")]
    pub context_window: Option<ContextWindow>,
    /// Present for claude.ai subscribers, and behind a gateway with a spend limit, after the
    /// session's first API response.
    #[serde(default, deserialize_with = "lenient")]
    pub rate_limits: Option<RateLimits>,
    #[serde(default, deserialize_with = "lenient")]
    pub cost: Option<Cost>,
    /// Present only while the session is in a worktree session, as `claude -w` starts.
    #[serde(default, deserialize_with = "lenient")]
    pub worktree: Option<Worktree>,
    /// The current branch's open pull request, or GitLab merge request. Present only while one is
    /// found.
    #[serde(default, deserialize_with = "lenient")]
    pub pr: Option<PullRequest>,
    /// The name set with `--name` or `/rename`, or else the AI-generated title. Absent with
    /// neither.
    #[serde(default, deserialize_with = "lenient")]
    pub session_name: Option<String>,
    /// Absent when the model doesn't support effort.
    #[serde(default, deserialize_with = "lenient")]
    pub effort: Option<Effort>,
    #[serde(default, deserialize_with = "lenient")]
    pub fast_mode: Option<bool>,
    #[serde(default, deserialize_with = "lenient")]
    pub thinking: Option<Thinking>,
    #[serde(default, deserialize_with = "lenient")]
    pub output_style: Option<Named>,
    /// The agent, with `--agent` or agent settings. Absent otherwise.
    #[serde(default, deserialize_with = "lenient")]
    pub agent: Option<Named>,
    /// The Claude Code version, such as `2.1.90`.
    #[serde(default, deserialize_with = "lenient")]
    pub version: Option<String>,
    /// The main conversation's prompt cache. Present after its first API response.
    #[serde(default, deserialize_with = "lenient")]
    pub prompt_cache: Option<PromptCache>,
    /// Present only while vim mode is on.
    #[serde(default, deserialize_with = "lenient")]
    pub vim: Option<Vim>,
}

#[derive(Debug, Default, Deserialize)]
pub struct Vim {
    /// `NORMAL`, `INSERT`, `VISUAL`, or `VISUAL LINE`.
    #[serde(default, deserialize_with = "lenient")]
    pub mode: Option<String>,
}

#[derive(Debug, Default, Deserialize)]
pub struct PromptCache {
    /// Whether the cached prefix is still within its TTL.
    #[serde(default, deserialize_with = "lenient")]
    pub warm: Option<bool>,
    /// When the prefix goes cold, in seconds since the Unix epoch. `null` when the last response
    /// reported no cache tokens.
    #[serde(default, deserialize_with = "lenient")]
    pub expires_at: Option<f64>,
    /// `5m` or `1h`.
    #[serde(default, deserialize_with = "lenient")]
    pub ttl: Option<String>,
    /// Cache reads as a share of all input tokens, 0 to 1. `null` while those counts are all zero.
    #[serde(default, deserialize_with = "lenient")]
    pub hit_ratio: Option<f64>,
}

#[derive(Debug, Default, Deserialize)]
pub struct Effort {
    /// `low`, `medium`, `high`, `xhigh`, or `max`.
    #[serde(default, deserialize_with = "lenient")]
    pub level: Option<String>,
}

#[derive(Debug, Default, Deserialize)]
pub struct Thinking {
    /// Whether extended thinking is on.
    #[serde(default, deserialize_with = "lenient")]
    pub enabled: Option<bool>,
}

/// An object Claude Code sends for its name alone, such as `output_style` and `agent`.
#[derive(Debug, Default, Deserialize)]
pub struct Named {
    #[serde(default, deserialize_with = "lenient")]
    pub name: Option<String>,
}

#[derive(Debug, Default, Deserialize)]
pub struct PullRequest {
    #[serde(default, deserialize_with = "lenient")]
    pub number: Option<u64>,
    #[serde(default, deserialize_with = "lenient")]
    pub url: Option<String>,
    /// `approved`, `pending`, `changes_requested`, or `draft`. Can be absent while `pr` is there.
    #[serde(default, deserialize_with = "lenient")]
    pub review_state: Option<String>,
    /// `mr` for a GitLab merge request, absent for a GitHub pull request.
    #[serde(default, deserialize_with = "lenient")]
    pub kind: Option<String>,
}

#[derive(Debug, Default, Deserialize)]
pub struct Model {
    #[serde(default, deserialize_with = "lenient")]
    pub display_name: Option<String>,
}

#[derive(Debug, Default, Deserialize)]
pub struct Workspace {
    #[serde(default, deserialize_with = "lenient")]
    pub current_dir: Option<PathBuf>,
    /// The directory Claude Code was started in, which stays the same when the session `cd`s.
    #[serde(default, deserialize_with = "lenient")]
    pub project_dir: Option<PathBuf>,
    /// The repository, parsed from its `origin` remote. Absent outside a repository or without
    /// an `origin` remote.
    #[serde(default, deserialize_with = "lenient")]
    pub repo: Option<Repo>,
    /// The name of the linked worktree the current directory is in, one made with
    /// `git worktree add`. Absent in the main working tree.
    #[serde(default, deserialize_with = "lenient")]
    pub git_worktree: Option<String>,
}

#[derive(Debug, Default, Deserialize)]
pub struct Repo {
    /// Such as `github.com`.
    #[serde(default, deserialize_with = "lenient")]
    pub host: Option<String>,
    /// Such as `anthropics`, or the whole path, such as `group/subgroup`, for a GitLab project
    /// in subgroups.
    #[serde(default, deserialize_with = "lenient")]
    pub owner: Option<String>,
    /// Such as `claude-code`.
    #[serde(default, deserialize_with = "lenient")]
    pub name: Option<String>,
}

#[derive(Debug, Default, Deserialize)]
pub struct Worktree {
    #[serde(default, deserialize_with = "lenient")]
    pub name: Option<String>,
    /// The worktree's branch. Absent for a worktree a hook made.
    #[serde(default, deserialize_with = "lenient")]
    pub branch: Option<String>,
    /// The branch checked out before the session entered the worktree. Absent for a worktree a
    /// hook made.
    #[serde(default, deserialize_with = "lenient")]
    pub original_branch: Option<String>,
}

/// The worktree the session is in, as the worktree segment shows it.
#[derive(Debug, PartialEq, Eq)]
pub struct WorktreeInfo<'a> {
    pub name: &'a str,
    pub branch: Option<&'a str>,
    pub original_branch: Option<&'a str>,
}

#[derive(Debug, Default, Deserialize)]
pub struct ContextWindow {
    /// Input tokens as a share of the context window, 0 to 100. `null` early in a session.
    #[serde(default, deserialize_with = "lenient")]
    pub used_percentage: Option<f64>,
    /// Input tokens in the context window, as of the latest response.
    #[serde(default, deserialize_with = "lenient")]
    pub total_input_tokens: Option<u64>,
    /// The most tokens the context window holds.
    #[serde(default, deserialize_with = "lenient")]
    pub context_window_size: Option<u64>,
}

#[derive(Debug, Default, Deserialize)]
pub struct RateLimits {
    #[serde(default, deserialize_with = "lenient")]
    pub five_hour: Option<RateLimit>,
    #[serde(default, deserialize_with = "lenient")]
    pub seven_day: Option<RateLimit>,
    /// A Claude apps gateway's spend limit. Present only behind a gateway with one.
    #[serde(default, deserialize_with = "lenient")]
    pub spend_limit: Option<SpendLimit>,
}

#[derive(Debug, Default, Deserialize)]
pub struct SpendLimit {
    /// Share of the limit spent. Above 100 once the limit is passed.
    #[serde(default, deserialize_with = "lenient")]
    pub used_percentage: Option<f64>,
    /// When the period resets, in seconds since the Unix epoch.
    #[serde(default, deserialize_with = "lenient")]
    pub resets_at: Option<f64>,
    /// Dollars spent and the limit, read from the gateway about every five minutes. Either can be
    /// absent while the rest is there.
    #[serde(default, deserialize_with = "lenient")]
    pub used_usd: Option<f64>,
    #[serde(default, deserialize_with = "lenient")]
    pub limit_usd: Option<f64>,
    /// `daily`, `weekly`, or `monthly`. Can be absent while the rest is there.
    #[serde(default, deserialize_with = "lenient")]
    pub period: Option<String>,
}

#[derive(Debug, Default, Deserialize)]
pub struct RateLimit {
    /// Share of the window's limit used, 0 to 100.
    #[serde(default, deserialize_with = "lenient")]
    pub used_percentage: Option<f64>,
    /// When the window resets, in seconds since the Unix epoch.
    #[serde(default, deserialize_with = "lenient")]
    pub resets_at: Option<f64>,
}

#[derive(Debug, Default, Deserialize)]
pub struct Cost {
    /// Estimated at list price, so it may differ from the bill.
    #[serde(default, deserialize_with = "lenient")]
    pub total_cost_usd: Option<f64>,
    /// Wall-clock time the session has run, idle time included.
    #[serde(default, deserialize_with = "lenient")]
    pub total_duration_ms: Option<f64>,
    /// Time spent waiting for API responses.
    #[serde(default, deserialize_with = "lenient")]
    pub total_api_duration_ms: Option<f64>,
    /// Lines of code added and removed in the session.
    #[serde(default, deserialize_with = "lenient")]
    pub total_lines_added: Option<u64>,
    #[serde(default, deserialize_with = "lenient")]
    pub total_lines_removed: Option<u64>,
}

impl Session {
    /// Parses the session from stdin's bytes. Input that is not a JSON object parses as an empty
    /// session.
    pub fn parse(input: &[u8]) -> Self {
        serde_json::from_slice(input).unwrap_or_default()
    }

    /// The current working directory, preferring `workspace.current_dir` as Claude Code's docs
    /// suggest.
    pub fn current_dir(&self) -> Option<&Path> {
        self.workspace
            .as_ref()
            .and_then(|w| w.current_dir.as_deref())
            .or(self.cwd.as_deref())
    }

    /// The directory Claude Code was started in, `workspace.project_dir`.
    pub fn project_dir(&self) -> Option<&Path> {
        self.workspace.as_ref()?.project_dir.as_deref()
    }

    /// The worktree the session is in: `worktree` in a worktree session, or else the linked
    /// worktree `workspace.git_worktree` names, which Claude Code sends without its branches.
    /// Empty names count as none.
    pub fn worktree(&self) -> Option<WorktreeInfo<'_>> {
        fn filled(text: &Option<String>) -> Option<&str> {
            text.as_deref().filter(|text| !text.is_empty())
        }
        if let Some(worktree) = &self.worktree
            && let Some(name) = filled(&worktree.name)
        {
            return Some(WorktreeInfo {
                name,
                branch: filled(&worktree.branch),
                original_branch: filled(&worktree.original_branch),
            });
        }
        let name = filled(&self.workspace.as_ref()?.git_worktree)?;
        Some(WorktreeInfo {
            name,
            branch: None,
            original_branch: None,
        })
    }
}

/// Deserializes an optional field, reading a value of the wrong type (including `null`) as
/// `None`.
fn lenient<'de, D, T>(deserializer: D) -> Result<Option<T>, D::Error>
where
    D: Deserializer<'de>,
    T: DeserializeOwned,
{
    let value = Value::deserialize(deserializer)?;
    Ok(T::deserialize(value).ok())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_documented_fields() {
        let session = Session::parse(
            br#"{
                "cwd": "/home/me/project/src",
                "model": {"id": "claude-opus-5-5", "display_name": "Opus"},
                "workspace": {"current_dir": "/home/me/project/src", "project_dir": "/home/me/project"}
            }"#,
        );
        assert_eq!(session.project_dir(), Some(Path::new("/home/me/project")));
        assert_eq!(session.model.unwrap().display_name.as_deref(), Some("Opus"));
        assert_eq!(
            session.workspace.unwrap().current_dir,
            Some(PathBuf::from("/home/me/project/src"))
        );
    }

    #[test]
    fn missing_null_and_mistyped_fields_read_as_none() {
        let session =
            Session::parse(br#"{"cwd": null, "model": "Opus", "workspace": {"current_dir": 7}}"#);
        assert!(session.cwd.is_none());
        assert!(session.model.is_none());
        assert!(session.workspace.unwrap().current_dir.is_none());

        let session = Session::parse(b"{}");
        assert!(session.cwd.is_none() && session.model.is_none() && session.workspace.is_none());
    }

    #[test]
    fn input_that_is_not_a_json_object_parses_as_empty() {
        for input in [
            &b""[..],
            b"not json",
            b"[1, 2]",
            b"\"text\"",
            b"{\"cwd\": \"/a\"",
            b"\xff\xfe",
        ] {
            let session = Session::parse(input);
            assert!(
                session.cwd.is_none() && session.model.is_none() && session.workspace.is_none()
            );
        }
    }

    #[test]
    fn reads_the_worktree_and_falls_back_to_the_linked_one() {
        let session = Session::parse(
            br#"{"worktree": {"name": "my-feature", "branch": "worktree-my-feature",
                              "original_branch": "main", "path": "/p"},
                 "workspace": {"git_worktree": "other"}}"#,
        );
        assert_eq!(
            session.worktree(),
            Some(WorktreeInfo {
                name: "my-feature",
                branch: Some("worktree-my-feature"),
                original_branch: Some("main"),
            })
        );
        let linked = Session::parse(br#"{"workspace": {"git_worktree": "feature-xyz"}}"#);
        assert_eq!(
            linked.worktree(),
            Some(WorktreeInfo {
                name: "feature-xyz",
                branch: None,
                original_branch: None,
            })
        );
        // A worktree without a name, or with an empty one, is no worktree.
        let nameless =
            Session::parse(br#"{"worktree": {"name": "", "branch": "b"}, "workspace": {}}"#);
        assert_eq!(nameless.worktree(), None);
        assert_eq!(Session::parse(b"{}").worktree(), None);
    }

    #[test]
    fn reads_lines_changed_and_time_waiting_on_the_api() {
        let session = Session::parse(
            br#"{"cost": {"total_cost_usd": 0.01, "total_lines_added": 156,
                          "total_lines_removed": 23, "total_api_duration_ms": 2300}}"#,
        );
        let cost = session.cost.unwrap();
        assert_eq!(cost.total_lines_added, Some(156));
        assert_eq!(cost.total_lines_removed, Some(23));
        assert_eq!(cost.total_api_duration_ms, Some(2300.0));
        let odd = Session::parse(
            br#"{"cost": {"total_lines_added": -1, "total_lines_removed": "2",
                          "total_api_duration_ms": null}}"#,
        )
        .cost
        .unwrap();
        assert!(odd.total_lines_added.is_none() && odd.total_lines_removed.is_none());
        assert!(odd.total_api_duration_ms.is_none());
    }

    #[test]
    fn reads_the_session_details() {
        let session = Session::parse(
            br#"{"session_name": "my-session", "effort": {"level": "high"}, "fast_mode": true,
                 "thinking": {"enabled": false}, "output_style": {"name": "default"},
                 "agent": {"name": "security-reviewer"}, "version": "2.1.90"}"#,
        );
        assert_eq!(session.session_name.as_deref(), Some("my-session"));
        assert_eq!(session.effort.unwrap().level.as_deref(), Some("high"));
        assert_eq!(session.fast_mode, Some(true));
        assert_eq!(session.thinking.unwrap().enabled, Some(false));
        assert_eq!(
            session.output_style.unwrap().name.as_deref(),
            Some("default")
        );
        assert_eq!(
            session.agent.unwrap().name.as_deref(),
            Some("security-reviewer")
        );
        assert_eq!(session.version.as_deref(), Some("2.1.90"));
        let odd = Session::parse(
            br#"{"session_name": 3, "effort": "high", "fast_mode": "yes",
                 "thinking": {"enabled": 1}, "agent": null, "version": 2.1}"#,
        );
        assert!(odd.session_name.is_none() && odd.effort.is_none() && odd.fast_mode.is_none());
        assert!(odd.thinking.unwrap().enabled.is_none());
        assert!(odd.agent.is_none() && odd.version.is_none());
    }

    #[test]
    fn reads_the_prompt_cache() {
        let session = Session::parse(
            br#"{"prompt_cache": {"warm": true, "expires_at": 1800000300, "ttl": "5m",
                                  "hit_ratio": 0.91, "requests": 12}}"#,
        );
        let cache = session.prompt_cache.unwrap();
        assert_eq!(cache.warm, Some(true));
        assert_eq!(cache.expires_at, Some(1_800_000_300.0));
        assert_eq!(cache.ttl.as_deref(), Some("5m"));
        assert_eq!(cache.hit_ratio, Some(0.91));
        let odd = Session::parse(
            br#"{"prompt_cache": {"warm": "yes", "expires_at": null, "ttl": 5, "hit_ratio": null}}"#,
        )
        .prompt_cache
        .unwrap();
        assert!(odd.warm.is_none() && odd.expires_at.is_none());
        assert!(odd.ttl.is_none() && odd.hit_ratio.is_none());
        assert!(
            Session::parse(br#"{"prompt_cache": null}"#)
                .prompt_cache
                .is_none()
        );
    }

    #[test]
    fn reads_the_vim_mode() {
        let session = Session::parse(br#"{"vim": {"mode": "VISUAL LINE"}}"#);
        assert_eq!(session.vim.unwrap().mode.as_deref(), Some("VISUAL LINE"));
        assert!(Session::parse(br#"{"vim": null}"#).vim.is_none());
        assert!(
            Session::parse(br#"{"vim": {"mode": 1}}"#)
                .vim
                .unwrap()
                .mode
                .is_none()
        );
    }

    #[test]
    fn reads_the_spend_limit() {
        let session = Session::parse(
            br#"{"rate_limits": {"spend_limit": {"used_percentage": 105, "resets_at": 1739577600,
                "used_usd": 314.12, "limit_usd": 500, "period": "monthly"}}}"#,
        );
        let spend = session.rate_limits.unwrap().spend_limit.unwrap();
        assert_eq!(spend.used_percentage, Some(105.0));
        assert_eq!(spend.resets_at, Some(1_739_577_600.0));
        assert_eq!(spend.used_usd, Some(314.12));
        assert_eq!(spend.limit_usd, Some(500.0));
        assert_eq!(spend.period.as_deref(), Some("monthly"));
        let odd = Session::parse(
            br#"{"rate_limits": {"spend_limit": {"used_percentage": "62", "used_usd": null,
                "period": 30}}}"#,
        );
        let spend = odd.rate_limits.unwrap().spend_limit.unwrap();
        assert!(spend.used_percentage.is_none() && spend.used_usd.is_none());
        assert!(spend.period.is_none());
    }

    #[test]
    fn reads_the_pull_request() {
        let session = Session::parse(
            br#"{"pr": {"number": 1234, "url": "https://github.com/a/b/pull/1234",
                        "review_state": "pending"}}"#,
        );
        let pr = session.pr.unwrap();
        assert_eq!(pr.number, Some(1234));
        assert_eq!(pr.url.as_deref(), Some("https://github.com/a/b/pull/1234"));
        assert_eq!(pr.review_state.as_deref(), Some("pending"));
        assert_eq!(pr.kind, None);
        assert!(Session::parse(br#"{"pr": null}"#).pr.is_none());
        let odd = Session::parse(br#"{"pr": {"number": -1, "kind": 7}}"#)
            .pr
            .unwrap();
        assert!(odd.number.is_none() && odd.kind.is_none());
    }

    #[test]
    fn current_dir_prefers_workspace_over_cwd() {
        let session = Session::parse(br#"{"cwd": "/a", "workspace": {"current_dir": "/b"}}"#);
        assert_eq!(session.current_dir(), Some(Path::new("/b")));

        let session = Session::parse(br#"{"cwd": "/a", "workspace": {"current_dir": null}}"#);
        assert_eq!(session.current_dir(), Some(Path::new("/a")));
    }
}

//! OSC 8 hyperlinks, which make text a link in terminals that support them
//! (https://gist.github.com/egmontkob/eb114294efbcd5adb1944c9f3cb5feda).
//!
//! A URL sits inside an escape sequence, so a control character in it could end the escape early
//! and print the rest as escapes of its own. A `Url` can only be made here, and holds only
//! characters that tools reading escapes, such as `strip-ansi`, take as part of one: anything else
//! is percent-encoded, or the URL refused.

use std::path::Path;

/// Closes the link that's open.
pub const CLOSE: &str = "\x1b]8;;\x07";

/// A URL that's safe to put in an escape sequence.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Url(String);

impl Url {
    /// The escape that opens a link to this URL. `CLOSE` ends it.
    pub fn open(&self) -> String {
        format!("\x1b]8;;{}\x07", self.0)
    }

    #[cfg(test)]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// `url` when it's an `http` or `https` URL, with anything that couldn't sit in an escape
/// percent-encoded.
pub fn web(url: &str) -> Option<Url> {
    let host = ["https://", "http://"].into_iter().find_map(|scheme| {
        let start = url.as_bytes().get(..scheme.len())?;
        // The scheme is ASCII, so the rest starts on a character boundary.
        start
            .eq_ignore_ascii_case(scheme.as_bytes())
            .then(|| &url[scheme.len()..])
    })?;
    // A host follows the scheme.
    if host.is_empty() || host.starts_with('/') {
        return None;
    }
    Some(Url(encode(url, b"/#&:=?%@")))
}

/// The web page of the repository `name` that `owner` holds on `host`, as GitHub and GitLab lay
/// them out: `https://github.com/anthropics/claude-code`. An owner can be a path, such as
/// `group/subgroup` on GitLab. `None` when a part is empty or the host isn't a host name.
pub fn repo(host: &str, owner: &str, name: &str) -> Option<Url> {
    let is_host = !host.is_empty()
        && host
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-.:".contains(&b))
        && !host.starts_with(['.', '-', ':']);
    let owner = owner.trim_matches('/');
    let name = name.trim_matches('/');
    if !is_host || owner.is_empty() || name.is_empty() {
        return None;
    }
    Some(Url(format!(
        "https://{host}/{}/{}",
        encode(owner, b"/"),
        encode(name, b"")
    )))
}

/// The `file://` URL of `path`, which must be absolute and UTF-8. It names no host, so a terminal
/// opens the path on the machine it runs on.
pub fn file(path: &Path) -> Option<Url> {
    let path = path.to_str().filter(|path| path.starts_with('/'))?;
    Some(Url(format!("file://{}", encode(path, b"/"))))
}

/// `text` with every byte percent-encoded but letters, digits, `-._~`, and those in `keep`.
fn encode(text: &str, keep: &[u8]) -> String {
    let mut out = String::with_capacity(text.len());
    for byte in text.bytes() {
        if byte.is_ascii_alphanumeric() || b"-._~".contains(&byte) || keep.contains(&byte) {
            out.push(char::from(byte));
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(url: Option<Url>) -> Option<String> {
        url.map(|url| url.as_str().to_string())
    }

    #[test]
    fn keeps_a_web_url_and_encodes_what_could_break_the_escape() {
        let pr = "https://github.com/anthropics/claude-code/pull/1234";
        assert_eq!(text(web(pr)).as_deref(), Some(pr));
        assert_eq!(
            text(web(
                "HTTP://gitlab.example.com/g/p/-/merge_requests/7?x=1&y=2#top"
            ))
            .as_deref(),
            Some("HTTP://gitlab.example.com/g/p/-/merge_requests/7?x=1&y=2#top")
        );
        // A host name that isn't ASCII, right after the scheme.
        assert_eq!(
            text(web("http://é.example/pr/1")).as_deref(),
            Some("http://%C3%A9.example/pr/1")
        );
        // An escape, a bell, a space, and non-ASCII text can't end or bend the escape.
        assert_eq!(
            text(web("https://h/a\x1b]8;;evil\x07 é")).as_deref(),
            Some("https://h/a%1B%5D8%3B%3Bevil%07%20%C3%A9")
        );
    }

    #[test]
    fn refuses_what_isn_t_a_web_url() {
        for url in [
            "",
            "https://",
            "javascript:alert(1)",
            "file:///etc/passwd",
            "ftp://h/x",
            "github.com/a/b",
            "é",
            // No host after the scheme.
            "http:///x",
            "https:///",
        ] {
            assert_eq!(web(url), None, "{url:?}");
        }
    }

    #[test]
    fn links_a_repository_to_its_page() {
        assert_eq!(
            text(repo("github.com", "anthropics", "claude-code")).as_deref(),
            Some("https://github.com/anthropics/claude-code")
        );
        assert_eq!(
            text(repo("gitlab.com", "group/subgroup", "proj")).as_deref(),
            Some("https://gitlab.com/group/subgroup/proj")
        );
        assert_eq!(
            text(repo("git.example.com:8443", "a b", "c/d")).as_deref(),
            Some("https://git.example.com:8443/a%20b/c%2Fd")
        );
        for (host, owner, name) in [
            ("", "a", "b"),
            ("github.com", "", "b"),
            ("github.com", "a", ""),
            ("github.com", "/", "b"),
            ("evil.com/x?", "a", "b"),
            ("host\x07", "a", "b"),
            ("-h", "a", "b"),
        ] {
            assert_eq!(repo(host, owner, name), None, "{host:?} {owner:?} {name:?}");
        }
    }

    #[test]
    fn links_an_absolute_path_as_a_file_url() {
        assert_eq!(
            text(file(Path::new("/home/me/my proj/#1"))).as_deref(),
            Some("file:///home/me/my%20proj/%231")
        );
        assert_eq!(text(file(Path::new("/"))).as_deref(), Some("file:///"));
        assert_eq!(file(Path::new("relative/dir")), None);
        assert_eq!(file(Path::new("")), None);
    }

    #[test]
    fn opens_and_closes_with_osc_8() {
        let url = web("https://a.b/c").unwrap();
        assert_eq!(url.open(), "\x1b]8;;https://a.b/c\x07");
        assert_eq!(CLOSE, "\x1b]8;;\x07");
    }
}

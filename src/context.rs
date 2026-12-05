//! How full the context window is, counted against the auto-compact window and against the whole
//! window.
//!
//! Claude Code counts `used_percentage` against the auto-compact window while auto-compact is on,
//! as `/context` does, and against the whole window while it's off. Versions before 2.1.337 always
//! counted the whole window. Claude Code doesn't send the auto-compact window itself, so
//! `compact_window = "auto"` works it out from the percentage and the token count.

use crate::config::{CompactWindow, ContextScale};

/// How full the context window is, as of one update.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Usage {
    /// Percent of the auto-compact window, or of the whole window when there's no smaller one.
    pub compact: Option<f64>,
    /// Percent of the whole window.
    pub full: Option<f64>,
    /// The auto-compact window in tokens, when it's known and smaller than the whole window.
    pub window: Option<u64>,
    /// The whole window in tokens.
    size: Option<u64>,
}

impl Usage {
    /// `used` is Claude Code's `used_percentage`, `tokens` the tokens in the context window, and
    /// `size` the most it holds. Any of them can be missing. Without the percentage nothing is
    /// counted, as before the first response, when Claude Code sends 0 tokens and no percentage.
    pub fn new(
        used: Option<f64>,
        tokens: Option<u64>,
        size: Option<u64>,
        setting: CompactWindow,
    ) -> Usage {
        let size = size.filter(|&size| size > 0);
        let tokens = tokens.filter(|_| used.is_some());
        let full = tokens.zip(size).map(|(tokens, size)| share(tokens, size));
        let (compact, window) = match setting {
            CompactWindow::Off => (full, None),
            CompactWindow::Tokens(window) => {
                // Auto-compact can't wait for more than the whole window.
                let window = size.map_or(window, |size| window.min(size));
                let smaller = size.is_none_or(|size| window < size);
                (
                    tokens.map(|tokens| share(tokens, window)),
                    smaller.then_some(window),
                )
            }
            CompactWindow::Auto => (used, implied_window(used, tokens, size)),
        };
        Usage {
            compact,
            full,
            window,
            size,
        }
    }

    /// The percentage on `scale`.
    pub fn percent(&self, scale: ContextScale) -> Option<f64> {
        match scale {
            ContextScale::Compact => self.compact,
            ContextScale::Full => self.full,
        }
    }

    /// Where auto-compact starts, as a percent of the whole window, when there's a smaller
    /// auto-compact window.
    pub fn compact_mark(&self) -> Option<f64> {
        Some(share(self.window?, self.size?))
    }
}

/// `part` as a percent of `whole`, which isn't 0.
fn share(part: u64, whole: u64) -> f64 {
    part as f64 / whole as f64 * 100.0
}

/// The auto-compact window that Claude Code counted `used` percent of `tokens` against, when it's
/// smaller than the whole window, `size`.
///
/// Claude Code rounds the percentage to a whole number, so it only places the window in a range.
/// Windows are set in round numbers, so this takes the roundest number in that range. The range
/// narrows as the context fills. `None` when the whole window fits the percentage, as it does with
/// auto-compact off or before Claude Code counted the auto-compact window, and when the percentage
/// can't place it: at 0%, and at 100%, past which Claude Code doesn't count.
fn implied_window(used: Option<f64>, tokens: Option<u64>, size: Option<u64>) -> Option<u64> {
    let (used, tokens, size) = (used?, tokens? as f64, size? as f64);
    if !(1.0..=99.0).contains(&used) {
        return None;
    }
    // Claude Code rounds half up, so `used` stands for anything from `used - 0.5` up to, not
    // including, `used + 0.5`. The slack covers floating point.
    let low = tokens * 100.0 / (used + 0.5) * (1.0 - 1e-9);
    let high = tokens * 100.0 / (used - 0.5) * (1.0 + 1e-9);
    // A whole window below the range would mean less was used of it than of a smaller window.
    if size <= high {
        return None;
    }
    roundest(low, high, tokens * 100.0 / used)
}

/// The number from `low` to `high` with the fewest significant digits, a leading 5 counting as
/// rounder than any but 1, and of those the nearest to `estimate`.
fn roundest(low: f64, high: f64, estimate: f64) -> Option<u64> {
    if !(low.is_finite() && high.is_finite() && 0.0 < low && low <= high) {
        return None;
    }
    let mut power = 10f64.powi(high.log10().floor() as i32);
    while power >= 1.0 {
        // Whole numbers only, so no step below 1.
        for step in [power, power / 2.0].into_iter().filter(|&step| step >= 1.0) {
            let (first, last) = ((low / step).ceil().max(1.0), (high / step).floor());
            if first <= last {
                let multiple = (estimate / step).round().clamp(first, last);
                // A whole number of tokens, from 1 up to `high`.
                return Some((multiple * step).round() as u64);
            }
        }
        power /= 10.0;
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    const AUTO: CompactWindow = CompactWindow::Auto;

    fn usage(used: f64, tokens: u64, size: u64, setting: CompactWindow) -> Usage {
        Usage::new(Some(used), Some(tokens), Some(size), setting)
    }

    #[test]
    fn works_out_the_auto_compact_window_from_claude_code_s_percentage() {
        // 337k tokens is 84% of a 400k auto-compact window, and 34% of a 1M context window.
        let context = usage(84.0, 337_000, 1_000_000, AUTO);
        assert_eq!(context.compact, Some(84.0));
        assert_eq!(context.full, Some(33.7));
        assert_eq!(context.window, Some(400_000));
        assert_eq!(context.compact_mark(), Some(40.0));
        assert_eq!(context.percent(ContextScale::Compact), Some(84.0));
        assert_eq!(context.percent(ContextScale::Full), Some(33.7));
        // Early in a session the range is wide, and the round number in it is still the window.
        assert_eq!(usage(8.0, 30_000, 1_000_000, AUTO).window, Some(400_000));
        assert_eq!(usage(5.0, 20_000, 1_000_000, AUTO).window, Some(400_000));
        // A window that isn't round: 160k of 167k on a 200k model, then 50k of it.
        assert_eq!(usage(96.0, 160_000, 200_000, AUTO).window, Some(167_000));
        assert_eq!(usage(30.0, 50_000, 200_000, AUTO).window, Some(165_000));
    }

    #[test]
    fn finds_no_smaller_window_when_the_whole_one_fits() {
        // Auto-compact off, or a Claude Code that counts the whole window: 8% of 200k.
        let whole = usage(8.0, 16_000, 200_000, AUTO);
        assert_eq!((whole.compact, whole.window), (Some(8.0), None));
        assert_eq!(whole.compact_mark(), None);
        // Less used of the whole window than of any smaller one can't come from Claude Code.
        assert_eq!(usage(10.0, 50_000, 200_000, AUTO).window, None);
        // 0% and 100% can't place the window, and neither can missing values.
        assert_eq!(usage(0.0, 1_000, 1_000_000, AUTO).window, None);
        assert_eq!(usage(100.0, 420_000, 1_000_000, AUTO).window, None);
        assert_eq!(usage(f64::NAN, 1_000, 1_000_000, AUTO).window, None);
        assert_eq!(usage(50.0, 0, 1_000_000, AUTO).window, None);
        let no_tokens = Usage::new(Some(50.0), None, Some(1_000_000), AUTO);
        assert_eq!((no_tokens.compact, no_tokens.full), (Some(50.0), None));
        assert_eq!(no_tokens.window, None);
        let no_size = Usage::new(Some(50.0), Some(1_000), None, AUTO);
        assert_eq!((no_size.full, no_size.window), (None, None));
        // Before the first response there's no percentage, and nothing counts on any setting.
        for setting in [AUTO, CompactWindow::Off, CompactWindow::Tokens(400_000)] {
            let startup = Usage::new(None, Some(0), Some(1_000_000), setting);
            assert_eq!((startup.compact, startup.full), (None, None), "{setting}");
        }
        // A size of 0 is no size.
        assert_eq!(usage(50.0, 1_000, 0, AUTO).full, None);
    }

    #[test]
    fn counts_against_a_window_the_config_sets() {
        let set = usage(84.0, 300_000, 1_000_000, CompactWindow::Tokens(600_000));
        assert_eq!(set.compact, Some(50.0));
        assert_eq!(set.full, Some(30.0));
        assert_eq!(set.window, Some(600_000));
        assert_eq!(set.compact_mark(), Some(60.0));
        // A window as large as the whole one, or larger, is the whole one.
        let large = usage(84.0, 100_000, 200_000, CompactWindow::Tokens(400_000));
        assert_eq!((large.compact, large.window), (Some(50.0), None));
        // Without the whole window's size, the set window still counts, with nothing to mark.
        let no_size = Usage::new(
            Some(1.0),
            Some(100_000),
            None,
            CompactWindow::Tokens(400_000),
        );
        assert_eq!(
            (no_size.compact, no_size.window),
            (Some(25.0), Some(400_000))
        );
        assert_eq!(no_size.compact_mark(), None);
        // Without the tokens, there's nothing to count.
        let no_tokens = Usage::new(
            Some(1.0),
            None,
            Some(1_000_000),
            CompactWindow::Tokens(400_000),
        );
        assert_eq!(no_tokens.compact, None);
    }

    #[test]
    fn counts_everything_against_the_whole_window_with_auto_compact_off() {
        let off = usage(84.0, 337_000, 1_000_000, CompactWindow::Off);
        assert_eq!((off.compact, off.full), (Some(33.7), Some(33.7)));
        assert_eq!(off.window, None);
        let no_tokens = Usage::new(Some(84.0), None, Some(1_000_000), CompactWindow::Off);
        assert_eq!(no_tokens.compact, None);
    }

    #[test]
    fn takes_the_roundest_number_in_range() {
        assert_eq!(roundest(398_816.0, 403_593.0, 401_190.0), Some(400_000));
        assert_eq!(roundest(352_941.0, 400_000.0, 375_000.0), Some(400_000));
        // 5 is rounder than 2 or 3, and of two equally round, the nearer to the estimate.
        assert_eq!(roundest(410_000.0, 560_000.0, 450_000.0), Some(500_000));
        assert_eq!(roundest(285_714.0, 400_000.0, 333_333.0), Some(300_000));
        assert_eq!(roundest(1.2, 1.8, 1.5), None);
        assert_eq!(roundest(7.0, 7.0, 7.0), Some(7));
        for (low, high) in [
            (0.0, 5.0),
            (5.0, 4.0),
            (f64::NAN, 5.0),
            (1.0, f64::INFINITY),
        ] {
            assert_eq!(roundest(low, high, 3.0), None, "{low}..{high}");
        }
    }
}

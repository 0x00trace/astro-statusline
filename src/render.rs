//! Lays segments out as one line of the status line.
//!
//! Segment and separator text have their control characters stripped, so a stray escape or newline
//! in a model name, path, or config can't bleed color or add a row. When the line is too wide, the
//! lowest-priority segment gives up its template's `[ ]` groups, last first, then goes, and so on,
//! and a lone segment that still doesn't fit is cut short with an ellipsis.

use unicode_width::UnicodeWidthStr;

use crate::link::{self, Url};
use crate::style::{Color, Style};

const RESET: &str = "\x1b[0m";

/// Claude Code draws the status line two columns in from each edge (measured in fullscreen
/// rendering), and cuts off anything wider. A `padding` set in settings takes that many more at
/// each edge (measured with `padding = 3` in a 60-column terminal: 50 columns were left).
pub const EDGE_RESERVE: usize = 4;

/// The widest a line may be in a terminal `columns` wide, with Claude Code's `padding`.
pub fn max_width(columns: usize, padding: u16) -> usize {
    columns.saturating_sub(EDGE_RESERVE + 2 * usize::from(padding))
}

/// Text drawn in one style.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Piece {
    pub text: String,
    pub style: Style,
    /// The `[ ]` group of the template it came from, if any. When the segment needs room, its
    /// groups go whole, last first, before the segment is cut or dropped.
    pub group: Option<usize>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Segment {
    pub pieces: Vec<Piece>,
    /// When the line is too wide, lower priorities are dropped first.
    pub priority: u8,
    /// The most columns the segment may take, whatever room the line has.
    pub max_width: Option<u16>,
    /// The segment's background, which powerline separators take their colors from.
    pub background: Option<Color>,
    /// Where the segment links to, as an OSC 8 link around its text. The escapes take no columns.
    pub link: Option<Url>,
}

/// How separators are drawn.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SeparatorStyle {
    Styled(Style),
    /// In the backgrounds of the segments on each side, with a closing one after the last.
    Powerline,
}

impl Segment {
    /// A segment drawn in one style.
    #[cfg(test)]
    pub fn new(text: impl Into<String>, style: Style, priority: u8) -> Self {
        Segment::from_pieces([(text.into(), style, None)], priority)
    }

    /// The style of the segment's first piece.
    #[cfg(test)]
    pub fn style(&self) -> Style {
        self.pieces[0].style.clone()
    }

    /// A segment of `(text, style, group)` pieces, `group` being the template's `[ ]` group each
    /// one is in.
    pub fn from_pieces(
        pieces: impl IntoIterator<Item = (String, Style, Option<usize>)>,
        priority: u8,
    ) -> Self {
        let pieces = pieces
            .into_iter()
            .map(|(text, style, group)| Piece { text, style, group })
            .collect();
        Segment {
            pieces,
            priority,
            max_width: None,
            background: None,
            link: None,
        }
    }

    /// The segment cut to at most `max_width` columns when it's drawn.
    pub fn capped(self, max_width: Option<u16>) -> Self {
        Segment { max_width, ..self }
    }

    /// The segment with `background` as the background powerline separators see.
    pub fn on(self, background: Option<Color>) -> Self {
        Segment { background, ..self }
    }

    /// The segment as a link to `link`.
    pub fn linked(self, link: Option<Url>) -> Self {
        Segment { link, ..self }
    }

    /// The segment's text, without its styles.
    #[cfg(test)]
    pub fn text(&self) -> String {
        self.pieces
            .iter()
            .map(|piece| piece.text.as_str())
            .collect()
    }

    fn width(&self) -> usize {
        self.pieces.iter().map(|piece| piece.text.width()).sum()
    }

    /// The segment with control characters stripped, empty pieces dropped, and fitted to its
    /// `max_width`: its groups go, last first, and it's cut short only if what's left is still too
    /// wide.
    fn cleaned(self) -> Segment {
        let pieces = self
            .pieces
            .into_iter()
            .map(|piece| Piece {
                text: strip_controls(&piece.text),
                ..piece
            })
            .filter(|piece| !piece.text.is_empty())
            .collect();
        let mut segment = Segment { pieces, ..self };
        if let Some(max_width) = segment.max_width.map(usize::from) {
            while segment.width() > max_width && segment.shed() {}
            if segment.width() > max_width {
                truncate(&mut segment.pieces, max_width);
            }
        }
        segment
    }

    /// Leaves out the last `[ ]` group the segment shows, and everything when only spaces are
    /// left, so the segment goes. False when it shows no group.
    fn shed(&mut self) -> bool {
        let Some(last) = self.pieces.iter().filter_map(|piece| piece.group).max() else {
            return false;
        };
        self.pieces.retain(|piece| piece.group != Some(last));
        if self.pieces.iter().all(|piece| piece.text.trim().is_empty()) {
            self.pieces.clear();
        }
        true
    }
}

/// Renders `segments` in order, joined by `separator` drawn in `separator_style`, no wider than
/// `max_width` columns when it is given, with ANSI color when `color` is set.
#[cfg(test)]
pub fn render(
    segments: Vec<Segment>,
    separator: &str,
    separator_style: &Style,
    max_width: Option<usize>,
    color: bool,
) -> String {
    let separator_style = SeparatorStyle::Styled(separator_style.clone());
    render_row(
        segments,
        None,
        separator,
        &separator_style,
        max_width,
        color,
    )
}

/// The columns each side of a row takes, its closing powerline separator included. A row without a
/// fill is all left side.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Sides {
    pub left: usize,
    pub right: usize,
}

impl Sides {
    /// The wider of each side.
    pub fn max(self, other: Sides) -> Sides {
        Sides {
            left: self.left.max(other.left),
            right: self.right.max(other.right),
        }
    }
}

/// Renders a row as `render` does, with `right`, when there's a `fill`, pushed to the right edge of
/// `max_width`. Both sides are fitted as one line, the fill counted as a separator, so the gap is
/// never narrower than one. Without a `max_width` the fill is drawn as a separator.
///
/// Powerline separators, drawn only with color, take their colors from the backgrounds on each
/// side, and a closing one follows the last segment of each side. The one closing the left side of
/// a filled row stands where the fill's separator would.
#[cfg(test)]
pub fn render_row(
    left: Vec<Segment>,
    right: Option<Vec<Segment>>,
    separator: &str,
    separator_style: &SeparatorStyle,
    max_width: Option<usize>,
    color: bool,
) -> String {
    let row = Row {
        separator,
        separator_style,
        max_width,
        color,
    };
    row.draw(left, right, Sides::default()).0
}

/// How a row is drawn: its separator, and the room and color it has.
pub struct Row<'a> {
    pub separator: &'a str,
    pub separator_style: &'a SeparatorStyle,
    pub max_width: Option<usize>,
    pub color: bool,
}

impl Row<'_> {
    /// Draws the row as `render_row` does, with each side that shows widened to at least `pad`
    /// columns, as far as `max_width` leaves room: the left side's last segment gets spaces at its
    /// end, and the right side's first segment at its start, in that segment's background. Returns
    /// the row and the columns each side takes before it's widened.
    pub fn draw(
        &self,
        left: Vec<Segment>,
        right: Option<Vec<Segment>>,
        pad: Sides,
    ) -> (String, Sides) {
        draw_row(left, right, self, pad)
    }
}

fn draw_row(
    left: Vec<Segment>,
    right: Option<Vec<Segment>>,
    row: &Row,
    pad: Sides,
) -> (String, Sides) {
    let Row {
        separator,
        separator_style,
        max_width,
        color,
    } = *row;
    let cleaned = |segments: Vec<Segment>| -> Vec<Segment> {
        segments
            .into_iter()
            .map(Segment::cleaned)
            .filter(|s| !s.pieces.is_empty())
            .collect()
    };
    let mut segments = cleaned(left);
    let mut boundary = segments.len();
    let filled = right.is_some();
    segments.extend(cleaned(right.unwrap_or_default()));
    let separator = strip_controls(separator);
    let separator_width = separator.width();
    let powerline = color && *separator_style == SeparatorStyle::Powerline;
    // Room for the closing separator at the end of the line.
    let closing = if powerline { separator_width } else { 0 };
    if let Some(max_width) = max_width {
        fit(
            &mut segments,
            separator_width,
            max_width.saturating_sub(closing),
            &mut boundary,
        );
    }

    let between = |left: Option<&Segment>, right: Option<&Segment>| match separator_style {
        SeparatorStyle::Powerline if powerline => {
            let style = Style::colors(
                left.and_then(|s| s.background),
                right.and_then(|s| s.background),
            );
            paint(&separator, &style, true)
        }
        SeparatorStyle::Powerline => separator.clone(),
        SeparatorStyle::Styled(style) => paint(&separator, style, color),
    };
    let join = |segments: &[Segment]| {
        let mut out = String::new();
        for (i, segment) in segments.iter().enumerate() {
            // Opened and closed around whatever text is left, however much a cut took, and left out
            // when a cut took it all, so a row with no room gets no link.
            let link = segment.link.as_ref().filter(|_| !segment.pieces.is_empty());
            if let Some(url) = link {
                out.push_str(&url.open());
            }
            // Neighbours of the same style are drawn together, so each style is turned on once.
            for run in segment.pieces.chunk_by(|a, b| a.style == b.style) {
                let text: String = run.iter().map(|piece| piece.text.as_str()).collect();
                out.push_str(&paint(&text, &run[0].style, color));
            }
            if link.is_some() {
                out.push_str(link::CLOSE);
            }
            match segments.get(i + 1) {
                Some(next) => out.push_str(&between(Some(segment), Some(next))),
                None if powerline => out.push_str(&between(Some(segment), None)),
                None => {}
            }
        }
        out
    };
    // What each side takes, its closing powerline separator included, and what it's widened to.
    let side = |segments: &[Segment]| {
        if segments.is_empty() {
            0
        } else {
            line_width(segments, separator_width) + closing
        }
    };
    let measured = Sides {
        left: side(&segments[..boundary]),
        right: if filled {
            side(&segments[boundary..])
        } else {
            0
        },
    };
    let mut extra = Sides {
        left: if measured.left > 0 {
            pad.left.saturating_sub(measured.left)
        } else {
            0
        },
        right: if measured.right > 0 {
            pad.right.saturating_sub(measured.right)
        } else {
            0
        },
    };
    if let Some(max_width) = max_width {
        // The sides keep at least a separator's width between them, as a fill does. The right side
        // gives up its widening first.
        let gap = if measured.left > 0 && measured.right > 0 {
            separator_width.max(1)
        } else {
            0
        };
        let room = max_width.saturating_sub(measured.left + measured.right + gap);
        extra.right = extra.right.min(room);
        extra.left = extra.left.min(room - extra.right);
    }
    let widen = |segment: &mut Segment, columns: usize, at_end: bool| {
        if columns == 0 {
            return;
        }
        let piece = Piece {
            text: " ".repeat(columns),
            style: Style::colors(None, segment.background),
            group: None,
        };
        if at_end {
            segment.pieces.push(piece);
        } else {
            segment.pieces.insert(0, piece);
        }
    };
    if let Some(last) = boundary.checked_sub(1) {
        widen(&mut segments[last], extra.left, true);
    }
    if filled && let Some(first) = segments.get_mut(boundary) {
        widen(first, extra.right, false);
    }

    let (left, right) = segments.split_at(boundary);
    let text = match max_width {
        Some(max_width) if filled && !right.is_empty() => {
            let closings = if powerline && !left.is_empty() {
                2
            } else {
                usize::from(powerline)
            };
            let used = line_width(left, separator_width)
                + line_width(right, separator_width)
                + closings * separator_width;
            let gap = " ".repeat(max_width.saturating_sub(used));
            format!("{}{gap}{}", join(left), join(right))
        }
        _ => join(&segments),
    };
    (text, measured)
}

fn strip_controls(text: &str) -> String {
    text.chars().filter(|c| !c.is_control()).collect()
}

/// Shrinks the line until it fits: the lowest-priority segment gives up its groups, last first,
/// then goes, and so on. Keeps `boundary`, the index of a fill, in place.
fn fit(
    segments: &mut Vec<Segment>,
    separator_width: usize,
    max_width: usize,
    boundary: &mut usize,
) {
    while line_width(segments, separator_width) > max_width {
        // `min_by_key` keeps the first minimum, so walking backwards picks the rightmost of a tie.
        let Some((index, _)) = segments
            .iter()
            .enumerate()
            .rev()
            .min_by_key(|(_, s)| s.priority)
        else {
            break;
        };
        if segments[index].shed() {
            if !segments[index].pieces.is_empty() {
                continue;
            }
        } else if segments.len() == 1 {
            break;
        }
        segments.remove(index);
        if index < *boundary {
            *boundary -= 1;
        }
    }
    if let [only] = segments.as_mut_slice()
        && only.width() > max_width
    {
        truncate(&mut only.pieces, max_width);
        // A segment cut to nothing goes, so nothing is drawn around it, such as a closing
        // powerline separator.
        if only.pieces.is_empty() {
            segments.clear();
            *boundary = 0;
        }
    }
}

fn line_width(segments: &[Segment], separator_width: usize) -> usize {
    let text: usize = segments.iter().map(Segment::width).sum();
    text + separator_width * segments.len().saturating_sub(1)
}

/// Cuts `pieces` to at most `max_width` columns, ending in an ellipsis in the style of the piece
/// it cuts.
fn truncate(pieces: &mut Vec<Piece>, max_width: usize) {
    let Some(budget) = max_width.checked_sub(1) else {
        pieces.clear();
        return;
    };
    let mut used = 0;
    let mut kept = Vec::new();
    for mut piece in pieces.drain(..) {
        let width = piece.text.width();
        if used + width <= budget {
            used += width;
            kept.push(piece);
            continue;
        }
        piece.text = cut(&piece.text, budget - used);
        kept.push(piece);
        break;
    }
    if let Some(last) = kept.last_mut() {
        last.text.push('…');
    }
    *pieces = kept;
}

/// The start of `text` that fits in `width` columns.
fn cut(text: &str, width: usize) -> String {
    let mut out = String::new();
    for c in text.chars() {
        let start = out.len();
        out.push(c);
        if out.width() > width {
            out.truncate(start);
            break;
        }
    }
    out
}

fn paint(text: &str, style: &Style, enabled: bool) -> String {
    match style.escape() {
        Some(escape) if enabled && !text.is_empty() => format!("{escape}{text}{RESET}"),
        _ => text.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn style(text: &str) -> Style {
        text.parse().unwrap()
    }

    fn seg(text: &str, priority: u8) -> Segment {
        Segment::new(text, style("cyan"), priority)
    }

    fn render(segments: Vec<Segment>, max_width: Option<usize>, color: bool) -> String {
        super::render(segments, " │ ", &style("dim"), max_width, color)
    }

    #[test]
    fn joins_segments_with_a_separator() {
        let line = render(vec![seg("Opus", 1), seg("proj", 2)], None, false);
        assert_eq!(line, "Opus │ proj");
    }

    #[test]
    fn closes_every_color_it_opens() {
        let line = render(
            vec![seg("Opus", 1), Segment::new("proj", style("blue"), 2)],
            None,
            true,
        );
        assert_eq!(
            line,
            "\x1b[36mOpus\x1b[0m\x1b[2m │ \x1b[0m\x1b[34mproj\x1b[0m"
        );
    }

    #[test]
    fn leaves_plain_styles_unescaped() {
        let segments = vec![Segment::new("Opus", style(""), 1), seg("proj", 2)];
        let line = super::render(segments, " │ ", &style(""), None, true);
        assert_eq!(line, "Opus │ \x1b[36mproj\x1b[0m");
    }

    #[test]
    fn fits_with_the_separator_it_is_given() {
        let segments = vec![seg("aaaa", 2), seg("bbbb", 1)];
        let line = super::render(segments.clone(), " · ", &style("dim"), Some(11), false);
        assert_eq!(line, "aaaa · bbbb");
        let line = super::render(segments.clone(), " -- ", &style("dim"), Some(11), false);
        assert_eq!(line, "aaaa");
        // Control characters can't sneak in through the config either.
        let line = super::render(segments.clone(), "\x1b[31m|\n", &style(""), None, false);
        assert_eq!(line, "aaaa[31m|bbbb");
        // An empty separator draws no escape at all.
        let line = super::render(segments, "", &style("dim"), Some(8), true);
        assert_eq!(line, "\x1b[36maaaa\x1b[0m\x1b[36mbbbb\x1b[0m");
    }

    #[test]
    fn strips_control_characters_and_skips_empty_segments() {
        let line = render(
            vec![seg("a\x1b[31mb\nc\t", 1), seg("", 2), seg("\x07", 3)],
            None,
            false,
        );
        assert_eq!(line, "a[31mbc");
        assert_eq!(render(Vec::new(), Some(80), true), "");
    }

    #[test]
    fn drops_the_lowest_priority_until_the_line_fits() {
        let segments = vec![seg("aaaa", 3), seg("bbbb", 1), seg("cccc", 2)];
        assert_eq!(
            render(segments.clone(), Some(18), false),
            "aaaa │ bbbb │ cccc"
        );
        assert_eq!(render(segments.clone(), Some(17), false), "aaaa │ cccc");
        assert_eq!(render(segments, Some(10), false), "aaaa");
    }

    #[test]
    fn wraps_a_linked_segment_without_counting_the_link() {
        let url = crate::link::web("https://a.b/c");
        let linked = vec![seg("aaaa", 2).linked(url.clone()), seg("bbbb", 1)];
        assert_eq!(
            render(linked.clone(), Some(11), false),
            "\x1b]8;;https://a.b/c\x07aaaa\x1b]8;;\x07 │ bbbb"
        );
        // 10 columns drop bbbb, as they would without the link.
        assert_eq!(
            render(linked, Some(10), false),
            "\x1b]8;;https://a.b/c\x07aaaa\x1b]8;;\x07"
        );
        // A cut segment closes its link after the ellipsis.
        let cut = vec![seg("abcdef", 1).linked(url.clone()).capped(Some(4))];
        assert_eq!(
            render(cut, None, true),
            "\x1b]8;;https://a.b/c\x07\x1b[36mabc…\x1b[0m\x1b]8;;\x07"
        );
        let lone = vec![seg("abcdef", 1).linked(url)];
        assert_eq!(
            render(lone, Some(3), false),
            "\x1b]8;;https://a.b/c\x07ab…\x1b]8;;\x07"
        );
    }

    /// A segment of `required` text, then `groups`, each a `[ ]` group of its own.
    fn grouped(required: &str, groups: &[&str], priority: u8) -> Segment {
        let groups = groups
            .iter()
            .enumerate()
            .map(|(i, text)| (text.to_string(), style("cyan"), Some(i)));
        let pieces = std::iter::once((required.to_string(), style("cyan"), None)).chain(groups);
        Segment::from_pieces(pieces, priority)
    }

    #[test]
    fn gives_up_groups_last_first_before_dropping_a_segment() {
        let segments = vec![grouped("aa", &[" x"], 2), grouped("$1", &[" r", " g"], 1)];
        let draw = |max_width| render(segments.clone(), Some(max_width), false);
        assert_eq!(draw(13), "aa x │ $1 r g");
        // A column short: the lowest priority loses its last group, where it used to drop.
        assert_eq!(draw(12), "aa x │ $1 r");
        assert_eq!(draw(11), "aa x │ $1 r");
        // Then its next, while the other keeps its own.
        assert_eq!(draw(10), "aa x │ $1");
        assert_eq!(draw(9), "aa x │ $1");
        // With only its required text left and still no room, it drops.
        assert_eq!(draw(8), "aa x");
        // A lone segment gives up its groups before it's cut.
        assert_eq!(draw(3), "aa");
        assert_eq!(draw(1), "…");
    }

    #[test]
    fn keeps_the_groups_that_were_drawn() {
        // A group missing a value draws nothing, so the last one drawn goes first.
        let template =
            crate::template::Template::parse("{x}[ {y}][ {z}]", &["x", "y", "z"], false).unwrap();
        let rendered = template
            .render(|name| (name != "z").then(|| name.to_uppercase()))
            .unwrap();
        let pieces = rendered
            .into_iter()
            .map(|(text, _, group)| (text, style("cyan"), group));
        let segments = vec![seg("aaaa", 2), Segment::from_pieces(pieces, 1)];
        assert_eq!(render(segments.clone(), Some(10), false), "aaaa │ X Y");
        assert_eq!(render(segments, Some(9), false), "aaaa │ X");
    }

    #[test]
    fn drops_a_segment_left_blank_once_its_groups_go() {
        let blank = grouped(" ", &["cache warm"], 1);
        let segments = vec![seg("aaaa", 2), blank];
        assert_eq!(
            render(segments.clone(), Some(18), false),
            "aaaa │  cache warm"
        );
        assert_eq!(render(segments.clone(), Some(17), false), "aaaa");
        // Alone, too: nothing is drawn rather than a space.
        assert_eq!(
            render(vec![grouped(" ", &["cache warm"], 1)], Some(5), true),
            ""
        );
        // And past its max_width.
        let capped = vec![
            seg("aaaa", 2),
            grouped(" ", &["cache warm"], 1).capped(Some(5)),
        ];
        assert_eq!(render(capped, None, false), "aaaa");
    }

    #[test]
    fn joins_neighbours_of_the_same_style_across_groups() {
        let segment = Segment::from_pieces(
            [
                ("a".to_string(), style("cyan"), None),
                ("b".to_string(), style("cyan"), Some(0)),
                ("c".to_string(), style("red"), Some(0)),
                ("d".to_string(), style("red"), None),
            ],
            1,
        );
        assert_eq!(
            render(vec![segment.clone()], None, true),
            "\x1b[36mab\x1b[0m\x1b[31mcd\x1b[0m"
        );
        assert_eq!(
            render(vec![segment], Some(2), true),
            "\x1b[36ma\x1b[0m\x1b[31md\x1b[0m"
        );
    }

    #[test]
    fn gives_up_groups_before_cutting_to_max_width() {
        let worktree = grouped("main", &[" a", " ← original"], 1);
        let draw = |max_width| render(vec![worktree.clone().capped(Some(max_width))], None, false);
        assert_eq!(draw(17), "main a ← original");
        assert_eq!(draw(16), "main a");
        assert_eq!(draw(4), "main");
        // Cut short only when the required text alone doesn't fit.
        assert_eq!(draw(3), "ma…");
        // Without groups, the cut is as before.
        let cut = vec![seg("feat/a-very-long-branch", 1).capped(Some(20))];
        assert_eq!(render(cut, None, false), "feat/a-very-long-br…");
    }

    #[test]
    fn drops_the_rightmost_of_equal_priorities() {
        let line = render(vec![seg("aaaa", 1), seg("bbbb", 1)], Some(10), false);
        assert_eq!(line, "aaaa");
    }

    #[test]
    fn draws_each_piece_in_its_style_and_joins_neighbours_of_the_same() {
        let pieces = |list: &[(&str, &str)]| {
            Segment::from_pieces(
                list.iter()
                    .map(|(text, s)| (text.to_string(), style(s), None)),
                1,
            )
        };
        let segment = pieces(&[
            ("ctx ", "dim"),
            ("42", "green"),
            ("%", "green"),
            ("", "red"),
        ]);
        assert_eq!(
            render(vec![segment], None, true),
            "\x1b[2mctx \x1b[0m\x1b[32m42%\x1b[0m"
        );
        let segment = pieces(&[("a\x1b", "dim"), ("\x07", "red"), ("b", "dim")]);
        assert_eq!(render(vec![segment], None, true), "\x1b[2mab\x1b[0m");
        // A segment of empty pieces is left out.
        let empty = pieces(&[("", "dim")]);
        assert_eq!(render(vec![empty, seg("x", 1)], None, false), "x");
    }

    #[test]
    fn draws_powerline_separators_in_the_neighbours_backgrounds() {
        let on = |text: &str, color: &str, background: Color, priority| {
            Segment::new(text, style(color), priority).on(Some(background))
        };
        let (blue, red) = (Color::Basic(4), Color::Basic(1));
        let a = on("aaaa", "white on blue", blue, 2);
        let b = on("bbbb", "white on red", red, 1);
        let row = |left: Vec<Segment>, right: Option<Vec<Segment>>, max_width, color| {
            super::render_row(
                left,
                right,
                ">",
                &SeparatorStyle::Powerline,
                max_width,
                color,
            )
        };
        assert_eq!(
            row(vec![a.clone(), b.clone()], None, None, true),
            "\x1b[37;44maaaa\x1b[0m\x1b[34;41m>\x1b[0m\x1b[37;41mbbbb\x1b[0m\x1b[31m>\x1b[0m"
        );
        // The closing separator takes room too: 10 columns fit both, 9 don't.
        assert_eq!(
            row(vec![a.clone(), b.clone()], None, Some(10), false),
            "aaaa>bbbb"
        );
        assert_eq!(
            row(vec![a.clone(), b.clone()], None, Some(9), true),
            "\x1b[37;44maaaa\x1b[0m\x1b[34m>\x1b[0m"
        );
        // Without color there's no closing separator, and the separator is plain.
        assert_eq!(
            row(vec![a.clone(), b.clone()], None, Some(9), false),
            "aaaa>bbbb"
        );
        // A filled row closes each side.
        assert_eq!(
            row(vec![a], Some(vec![b]), Some(12), true),
            "\x1b[37;44maaaa\x1b[0m\x1b[34m>\x1b[0m  \x1b[37;41mbbbb\x1b[0m\x1b[31m>\x1b[0m"
        );
    }

    #[test]
    fn pushes_what_follows_a_fill_to_the_right_edge() {
        let row = |left: Vec<Segment>, right: Vec<Segment>, max_width, color| {
            let dim = SeparatorStyle::Styled(style("dim"));
            super::render_row(left, Some(right), " │ ", &dim, max_width, color)
        };
        let (a, b, c) = (seg("aaaa", 3), seg("bbbb", 2), seg("cc", 1));
        assert_eq!(
            row(vec![a.clone()], vec![b.clone()], Some(12), false),
            "aaaa    bbbb"
        );
        // "aaaa │ cc" is 9 columns and "bbbb" 4, so 20 leave 7 between.
        assert_eq!(
            row(vec![a.clone(), c.clone()], vec![b.clone()], Some(20), false),
            format!("aaaa │ cc{}bbbb", " ".repeat(7))
        );
        // At 16 the gap is exactly a separator's width. At 15 it would be narrower, so the lowest
        // priority drops.
        assert_eq!(
            row(vec![a.clone(), c.clone()], vec![b.clone()], Some(16), false),
            format!("aaaa │ cc{}bbbb", " ".repeat(3))
        );
        assert_eq!(
            row(vec![a.clone(), c.clone()], vec![b.clone()], Some(15), false),
            format!("aaaa{}bbbb", " ".repeat(7))
        );
        // Without a width to fill, the fill is a separator.
        assert_eq!(
            row(vec![a.clone()], vec![b.clone()], None, false),
            "aaaa │ bbbb"
        );
        // Nothing on the left: the right side sits at the edge. Nothing on the right: no padding.
        assert_eq!(row(vec![], vec![b.clone()], Some(8), false), "    bbbb");
        assert_eq!(row(vec![a.clone()], vec![], Some(8), false), "aaaa");
        // The padding is plain, outside any color.
        assert_eq!(
            row(vec![a], vec![b], Some(11), true),
            "\x1b[36maaaa\x1b[0m   \x1b[36mbbbb\x1b[0m"
        );
    }

    #[test]
    fn truncates_across_pieces_in_the_style_of_the_piece_it_cuts() {
        let segment = Segment::from_pieces(
            [
                ("ctx ".to_string(), style("dim"), None),
                ("4242".to_string(), style("red"), None),
            ],
            1,
        );
        assert_eq!(
            render(vec![segment.clone()], Some(6), true),
            "\x1b[2mctx \x1b[0m\x1b[31m4…\x1b[0m"
        );
        assert_eq!(render(vec![segment.clone()], Some(5), false), "ctx …");
        assert_eq!(render(vec![segment], Some(3), true), "\x1b[2mct…\x1b[0m");
    }

    #[test]
    fn truncates_a_lone_segment_by_display_width() {
        assert_eq!(render(vec![seg("abcdef", 1)], Some(4), false), "abc…");
        // Each of these characters is two columns wide.
        assert_eq!(render(vec![seg("日本語", 1)], Some(4), false), "日…");
        assert_eq!(render(vec![seg("日本語", 1)], Some(5), false), "日本…");
        assert_eq!(render(vec![seg("abc", 1)], Some(1), false), "…");
        assert_eq!(render(vec![seg("abc", 1)], Some(0), false), "");
    }

    #[test]
    fn color_does_not_count_toward_width() {
        let line = render(vec![seg("abcd", 1)], Some(4), true);
        assert_eq!(line, "\x1b[36mabcd\x1b[0m");
    }
}

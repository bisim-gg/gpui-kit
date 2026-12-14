//! A visual row whose offsets remain in source UTF-8 bytes.
use gpui::{App, Pixels, Point, ShapedLine, SharedString, TextAlign, Window, point, px};
use std::ops::Range;

pub(crate) struct InlineFragment {
    pub(crate) range: Range<usize>,
    pub(crate) x: Pixels,
    pub(crate) width: Pixels,
    pub(crate) text: Option<ShapedLine>,
    /// Bisim: whether the fragment reads right to left (an odd bidi level),
    /// which puts an inline element's start on its right.
    pub(crate) rtl: bool,
}

pub(crate) struct InputLine {
    pub(crate) len: usize,
    pub(crate) width: Pixels,
    pub(crate) text: SharedString,
    /// Bisim: the base direction of the paragraph a row belongs to in an
    /// input that draws inline elements, read with each element as a neutral
    /// character (`masked_line`), on its rows of text alone too; `None` for
    /// a row of an input without them, read from its text.
    pub(crate) direction: Option<unicode_bidi::Direction>,
    content: Content,
}
// A shaped row is boxed: `ShapedLine` keeps its decoration runs inline, kilobytes
// per row, and a long wrapped line lays out tens of thousands of unshaped rows
// that would otherwise each be that large. Only shaped rows near the viewport
// pay the allocation.
enum Content {
    Text(Box<ShapedLine>),
    Inline(Vec<InlineFragment>),
}
impl From<ShapedLine> for InputLine {
    fn from(line: ShapedLine) -> Self {
        Self {
            len: line.len,
            width: line.width,
            text: line.text.clone(),
            direction: None,
            content: Content::Text(Box::new(line)),
        }
    }
}
impl InputLine {
    /// A row holding inline elements: `fragments` are its pieces left to
    /// right as drawn (Bisim: `row_pieces`, in visual order, not the text's),
    /// `direction` its paragraph's base direction.
    pub(crate) fn inline(
        text: SharedString,
        fragments: Vec<InlineFragment>,
        direction: unicode_bidi::Direction,
    ) -> Self {
        let width = fragments
            .iter()
            .map(|f| f.x + f.width)
            .fold(px(0.), |widest, end| widest.max(end));
        Self {
            len: text.len(),
            text,
            width,
            direction: Some(direction),
            content: Content::Inline(fragments),
        }
    }
    /// A row away from the viewport, keeping its length without being shaped.
    ///
    /// It has no glyphs and no width: it is never painted where it can be seen, and only its
    /// length is needed to place the rows after it.
    pub(crate) fn unshaped(len: usize) -> Self {
        Self {
            len,
            width: px(0.),
            text: SharedString::default(),
            direction: None,
            content: Content::Inline(Vec::new()),
        }
    }
    pub(crate) fn x_for_index(&self, ix: usize) -> Pixels {
        match &self.content {
            Content::Text(line) => line.x_for_index(ix),
            Content::Inline(fragments) => {
                // Bisim: the fragments are in visual order, so the one holding
                // the character after `ix` is looked up by its bytes; at the
                // row's end, the caret stands at the end of the fragment the
                // text ends in, on its left where it reads right to left.
                let (f, at_end) = match fragments
                    .iter()
                    .find(|f| f.range.start <= ix && ix < f.range.end)
                {
                    Some(f) => (f, false),
                    None => match fragments.iter().max_by_key(|f| f.range.end) {
                        Some(f) => (f, true),
                        None => return px(0.),
                    },
                };
                f.x + match &f.text {
                    Some(line) if at_end => line.x_for_index(f.range.len()),
                    Some(line) => line.x_for_index(ix - f.range.start),
                    // An element has a caret stop on each side: its start on
                    // the side it reads from.
                    None if (!at_end && ix == f.range.start) != f.rtl => px(0.),
                    None => f.width,
                }
            }
        }
    }
    pub(crate) fn closest_index_for_x(&self, x: Pixels) -> usize {
        match &self.content {
            Content::Text(line) => line.closest_index_for_x(x),
            Content::Inline(fragments) => {
                // Bisim: the fragment under `x`, the first or last one beside
                // the row; an element gives the side of it nearer `x`, its
                // start on the side it reads from.
                let Some(f) = fragments
                    .iter()
                    .find(|f| x <= f.x + f.width)
                    .or(fragments.last())
                else {
                    return 0;
                };
                match &f.text {
                    Some(line) => f.range.start + line.closest_index_for_x(x - f.x),
                    None if (x - f.x < f.width / 2.) != f.rtl => f.range.start,
                    None => f.range.end,
                }
            }
        }
    }
    /// The x ranges `range` covers in this row, left to right: more than one
    /// where the row mixes directions.
    // Bisim: needs Bisim's GPUI fork (`ShapedLine::x_ranges_for_range`).
    pub(crate) fn x_ranges_for_range(
        &self,
        range: Range<usize>,
    ) -> smallvec::SmallVec<[Range<Pixels>; 2]> {
        match &self.content {
            Content::Text(line) => line.x_ranges_for_range(range),
            Content::Inline(fragments) => {
                // Bisim: each fragment the range touches gives its own
                // stretch (a text one its glyphs', an element all of it),
                // and stretches that meet are joined.
                let mut spans: smallvec::SmallVec<[Range<Pixels>; 2]> = smallvec::SmallVec::new();
                for f in fragments {
                    let (start, end) = (range.start.max(f.range.start), range.end.min(f.range.end));
                    if start >= end {
                        continue;
                    }
                    match &f.text {
                        Some(line) => spans.extend(
                            line.x_ranges_for_range(start - f.range.start..end - f.range.start)
                                .into_iter()
                                .map(|span| f.x + span.start..f.x + span.end),
                        ),
                        None => spans.push(f.x..f.x + f.width),
                    }
                }
                if spans.is_empty() {
                    let x = self.x_for_index(range.start);
                    return smallvec::smallvec![x..x];
                }
                spans.sort_by_key(|span| span.start);
                let mut joined: smallvec::SmallVec<[Range<Pixels>; 2]> = smallvec::SmallVec::new();
                for span in spans {
                    match joined.last_mut() {
                        // Fragments are laid end to end, so a hair apart is
                        // still touching.
                        Some(last) if span.start <= last.end + px(0.01) => {
                            last.end = last.end.max(span.end)
                        }
                        _ => joined.push(span),
                    }
                }
                joined
            }
        }
    }
    /// Bisim: the left edge of the inline element that starts at `ix`, where
    /// it is drawn; `None` where no element starts there.
    pub(crate) fn token_x(&self, ix: usize) -> Option<Pixels> {
        match &self.content {
            Content::Text(_) => None,
            Content::Inline(fragments) => fragments
                .iter()
                .find(|f| f.text.is_none() && f.range.start == ix)
                .map(|f| f.x),
        }
    }
    pub(crate) fn index_for_x(&self, x: Pixels) -> Option<usize> {
        match &self.content {
            Content::Text(line) => line.index_for_x(x),
            Content::Inline(_) => {
                (x >= px(0.) && x <= self.width).then(|| self.closest_index_for_x(x))
            }
        }
    }
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn paint(
        &self,
        pos: Point<Pixels>,
        height: Pixels,
        align: TextAlign,
        width: Option<Pixels>,
        window: &mut Window,
        cx: &mut App,
    ) {
        self.paint_pass(pos, height, align, width, false, window, cx);
    }
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn paint_background(
        &self,
        pos: Point<Pixels>,
        height: Pixels,
        align: TextAlign,
        width: Option<Pixels>,
        window: &mut Window,
        cx: &mut App,
    ) {
        self.paint_pass(pos, height, align, width, true, window, cx);
    }
    #[allow(clippy::too_many_arguments)]
    fn paint_pass(
        &self,
        pos: Point<Pixels>,
        height: Pixels,
        align: TextAlign,
        width: Option<Pixels>,
        background: bool,
        window: &mut Window,
        cx: &mut App,
    ) {
        let paint = |line: &ShapedLine, pos, align, width, window: &mut Window, cx: &mut App| {
            if background {
                let _ = line.paint_background(pos, height, align, width, window, cx);
            } else {
                let _ = line.paint(pos, height, align, width, window, cx);
            }
        };
        match &self.content {
            Content::Text(line) => paint(line, pos, align, width, window, cx),
            Content::Inline(fragments) => {
                let remaining = (width.unwrap_or(self.width) - self.width).max(px(0.));
                let offset = match align {
                    TextAlign::Right => remaining,
                    TextAlign::Center => remaining / 2.,
                    _ => px(0.),
                };
                for f in fragments {
                    if let Some(line) = &f.text {
                        paint(
                            line,
                            pos + point(offset + f.x, px(0.)),
                            TextAlign::Left,
                            None,
                            window,
                            cx,
                        );
                    }
                }
            }
        }
    }
}

/// Bisim: `line` with the bytes of each inline element in it (`tokens`,
/// byte ranges of `line`) standing as a neutral character ("!"), and its
/// paragraph separators too, at the same byte offsets.
///
/// The bidi algorithm then reads an element as Bisim's web composer has the
/// browser read its chips and pictures: a mention is a span with its own
/// direction (an isolate) and an emoji an image (an object replacement
/// character), each a neutral from outside. Read as text, a server emoji's
/// `<:name:id>` would make a Persian line start from the left, and the
/// digits of a `<@id>` would stand in the sentence as a number. Elements
/// side by side, or a run of "!", resolve as one neutral would.
pub(crate) fn masked_line(line: &str, tokens: &[Range<usize>]) -> String {
    let mut bytes = line.as_bytes().to_vec();
    for token in tokens {
        let range = token.start.min(bytes.len())..token.end.min(bytes.len());
        bytes[range].fill(b'!');
    }
    // A paragraph separator would end the paragraph inside one line.
    for (ix, c) in line.char_indices() {
        if unicode_bidi::bidi_class(c) == unicode_bidi::BidiClass::B {
            bytes[ix..ix + c.len_utf8()].fill(b'!');
        }
    }
    // Whole characters became ASCII, so this is still UTF-8.
    String::from_utf8(bytes).unwrap_or_else(|_| line.to_owned())
}

/// Bisim: the base direction of a line holding inline elements, read from
/// its `masked_line` as `layout_lines` reads a line of text (UAX #9 P2, P3).
pub(crate) fn masked_direction(masked: &str) -> unicode_bidi::Direction {
    unicode_bidi::get_base_direction(masked)
}

/// Bisim: a copy of `direction` (`unicode_bidi::Direction` is not `Copy`).
pub(crate) fn same_direction(direction: &unicode_bidi::Direction) -> unicode_bidi::Direction {
    match direction {
        unicode_bidi::Direction::Ltr => unicode_bidi::Direction::Ltr,
        unicode_bidi::Direction::Rtl => unicode_bidi::Direction::Rtl,
        unicode_bidi::Direction::Mixed => unicode_bidi::Direction::Mixed,
    }
}

/// Bisim: the bidi resolution of a line holding inline elements, from its
/// `masked_line`, with the paragraph level its first strong character gives
/// (left to right for one with none).
pub(crate) fn masked_bidi(masked: &str) -> unicode_bidi::ParagraphBidiInfo<'_> {
    let level = match masked_direction(masked) {
        unicode_bidi::Direction::Rtl => Some(unicode_bidi::Level::rtl()),
        unicode_bidi::Direction::Ltr => Some(unicode_bidi::Level::ltr()),
        unicode_bidi::Direction::Mixed => None,
    };
    unicode_bidi::ParagraphBidiInfo::new(masked, level)
}

/// Bisim: one piece of a row holding inline elements, as [`row_pieces`]
/// orders them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct RowPiece {
    /// The piece's bytes in the line.
    pub(crate) range: Range<usize>,
    /// Whether it reads right to left (an odd bidi level): a text piece is
    /// shaped in that direction, and an element's start is on its right.
    pub(crate) rtl: bool,
    /// The element it is, an index into the `tokens` given; `None` for text.
    pub(crate) token: Option<usize>,
}

/// Bisim: the pieces of the visual row `row` (bytes of a line) of a line
/// holding inline elements (`tokens`, byte ranges of the line in order),
/// left to right as they are drawn, from the line's [`masked_bidi`].
///
/// The rules of UAX #9 run over the whole line with each element a neutral
/// (L1 and L2 per row), as the browser lays out Bisim's web composer, and
/// each run of one level is cut at the elements' edges: its pieces go left
/// to right, or right to left at an odd level. So «سلام @Apple Tester خوبی؟»
/// reads from the right with the space after «سلام» kept, Latin words around
/// a mention in a Persian line keep the mention between them, and a Persian
/// stretch in an English line reads from its right. Shaped alone and laid
/// left to right in the text's order (upstream), such a Persian line read
/// «خوبی؟ @Apple Tester سلام» and lost the space beside the mention.
pub(crate) fn row_pieces(
    bidi: &unicode_bidi::ParagraphBidiInfo<'_>,
    row: Range<usize>,
    tokens: &[Range<usize>],
) -> Vec<RowPiece> {
    let row = row.start..row.end.min(bidi.text.len());
    if row.is_empty() {
        return Vec::new();
    }
    let (levels, runs) = bidi.visual_runs(row);
    let mut pieces = Vec::new();
    for run in runs {
        let rtl = levels[run.start].is_rtl();
        let mut items = Vec::new();
        let mut at = run.start;
        let first = tokens.partition_point(|token| token.end <= run.start);
        for (ix, token) in tokens
            .iter()
            .enumerate()
            .skip(first)
            .take_while(|(_, token)| token.start < run.end)
        {
            // An element's bytes are one neutral, so they share a level; one
            // that began in another run was placed there.
            if token.start < run.start {
                at = at.max(token.end);
                continue;
            }
            if at < token.start {
                items.push(RowPiece {
                    range: at..token.start,
                    rtl,
                    token: None,
                });
            }
            items.push(RowPiece {
                range: token.clone(),
                rtl,
                token: Some(ix),
            });
            at = token.end;
        }
        if at < run.end {
            items.push(RowPiece {
                range: at..run.end,
                rtl,
                token: None,
            });
        }
        if rtl {
            items.reverse();
        }
        pieces.extend(items);
    }
    pieces
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The pieces of `text` (one row, the whole of it) with `tokens` as
    /// inline elements, left to right: each piece's text, `[n]` for element
    /// n, with `<` for one that reads right to left.
    fn order(text: &str, tokens: &[Range<usize>]) -> Vec<String> {
        let masked = masked_line(text, tokens);
        let bidi = masked_bidi(&masked);
        row_pieces(&bidi, 0..text.len(), tokens)
            .into_iter()
            .map(|piece| {
                let what = match piece.token {
                    Some(ix) => format!("[{ix}]"),
                    None => text[piece.range].to_owned(),
                };
                if piece.rtl { format!("<{what}") } else { what }
            })
            .collect()
    }

    /// The byte range of the `n`th occurrence of `needle` in `text`.
    fn find(text: &str, needle: &str) -> Range<usize> {
        let start = text.find(needle).expect("in the text");
        start..start + needle.len()
    }

    #[test]
    fn a_persian_line_reads_from_the_right_around_its_chips_with_its_spaces() {
        let text = "سلام <@1> خوبی؟ 😄 و <#2>";
        let tokens = [find(text, "<@1>"), find(text, "😄"), find(text, "<#2>")];
        assert_eq!(
            order(text, &tokens),
            ["<[2]", "< و ", "<[1]", "< خوبی؟ ", "<[0]", "<سلام "],
            "left to right as drawn: the channel at the far left, «سلام» and its space at the right"
        );
    }

    #[test]
    fn latin_words_keep_a_mention_between_them_in_a_persian_line() {
        let text = "سلام abc <@1> def خوبی";
        let tokens = [find(text, "<@1>")];
        assert_eq!(
            order(text, &tokens),
            ["< خوبی", "abc ", "[0]", " def", "<سلام "]
        );
    }

    #[test]
    fn a_persian_stretch_in_an_english_line_reads_from_its_right() {
        let text = "Hi سلام <@1> خوبی ok";
        let tokens = [find(text, "<@1>")];
        assert_eq!(
            order(text, &tokens),
            ["Hi ", "< خوبی", "<[0]", "<سلام ", " ok"]
        );
        // An English line with chips alone stays as it was.
        let text = "hi <@1> and <#2>";
        let tokens = [find(text, "<@1>"), find(text, "<#2>")];
        assert_eq!(order(text, &tokens), ["hi ", "[0]", " and ", "[1]"]);
    }

    #[test]
    fn an_element_is_a_neutral_whatever_its_text() {
        // A server emoji's text holds Latin letters, yet a Persian line it
        // opens reads from the right.
        let text = "<:smile:12> سلام";
        let tokens = [find(text, "<:smile:12>")];
        assert_eq!(
            unicode_bidi::get_base_direction(text),
            unicode_bidi::Direction::Ltr
        );
        let masked = masked_line(text, &tokens);
        assert_eq!(masked.len(), text.len());
        assert_eq!(masked_direction(&masked), unicode_bidi::Direction::Rtl);
        assert_eq!(order(text, &tokens), ["< سلام", "<[0]"]);
        // A mention's digits are no number standing in the sentence.
        let text = "پیام <@123> 2";
        let tokens = [find(text, "<@123>")];
        assert_eq!(order(text, &tokens), ["2", "< ", "<[0]", "<پیام "]);
    }

    #[test]
    fn each_wrapped_row_is_ordered_on_its_own() {
        let text = "سلام <@1> خوبی؟ و <#2>";
        let tokens = [find(text, "<@1>"), find(text, "<#2>")];
        let masked = masked_line(text, &tokens);
        let bidi = masked_bidi(&masked);
        let wrap = text.find("خوبی").unwrap();
        let first: Vec<_> = row_pieces(&bidi, 0..wrap, &tokens)
            .into_iter()
            .map(|piece| (piece.range, piece.token))
            .collect();
        assert_eq!(
            first,
            [
                (tokens[0].end..wrap, None),
                (tokens[0].clone(), Some(0)),
                (0..tokens[0].start, None)
            ]
        );
        let second: Vec<_> = row_pieces(&bidi, wrap..text.len(), &tokens)
            .into_iter()
            .map(|piece| (piece.range, piece.token))
            .collect();
        assert_eq!(
            second,
            [(tokens[1].clone(), Some(1)), (wrap..tokens[1].start, None)]
        );
        assert!(row_pieces(&bidi, 3..3, &tokens).is_empty());
    }

    fn token(range: Range<usize>, x: f32, width: f32, rtl: bool) -> InlineFragment {
        InlineFragment {
            range,
            x: px(x),
            width: px(width),
            text: None,
            rtl,
        }
    }

    /// A Persian row of three elements, drawn right to left: the first at
    /// the right (80 to 170), the second in the middle, the last at the left.
    fn persian_row() -> InputLine {
        InputLine::inline(
            "<@1><:e:2><#3>".into(),
            vec![
                token(10..14, 0., 60., true),
                token(4..10, 60., 20., true),
                token(0..4, 80., 90., true),
            ],
            unicode_bidi::Direction::Rtl,
        )
    }

    #[test]
    fn a_caret_beside_elements_stands_where_the_row_draws_them() {
        let row = persian_row();
        assert_eq!(row.width, px(170.));
        assert_eq!(row.x_for_index(0), px(170.), "the start is on the right");
        assert_eq!(row.x_for_index(4), px(80.), "between the first two");
        assert_eq!(row.x_for_index(10), px(60.));
        assert_eq!(row.x_for_index(14), px(0.), "the end is on the left");
        assert_eq!(row.token_x(0), Some(px(80.)), "drawn from its left edge");
        assert_eq!(row.token_x(4), Some(px(60.)));
        assert_eq!(row.token_x(5), None);

        let english = InputLine::inline(
            "<@1><#3>".into(),
            vec![token(0..4, 0., 60., false), token(4..8, 60., 30., false)],
            unicode_bidi::Direction::Ltr,
        );
        assert_eq!(english.x_for_index(0), px(0.));
        assert_eq!(english.x_for_index(4), px(60.));
        assert_eq!(english.x_for_index(8), px(90.));
    }

    #[test]
    fn a_click_on_an_element_takes_the_side_of_it_nearer_the_pointer() {
        let row = persian_row();
        assert_eq!(
            row.closest_index_for_x(px(150.)),
            0,
            "right half: before it"
        );
        assert_eq!(row.closest_index_for_x(px(100.)), 4, "left half: after it");
        assert_eq!(row.closest_index_for_x(px(75.)), 4);
        assert_eq!(row.closest_index_for_x(px(65.)), 10);
        assert_eq!(
            row.closest_index_for_x(px(-5.)),
            14,
            "left of the row: its end"
        );
        assert_eq!(
            row.closest_index_for_x(px(200.)),
            0,
            "right of it: its start"
        );
        assert_eq!(row.index_for_x(px(200.)), None);
    }

    #[test]
    fn a_selection_over_elements_is_painted_where_they_are_drawn() {
        let row = persian_row();
        let spans = |range| row.x_ranges_for_range(range).into_vec();
        assert_eq!(spans(0..10), [px(60.)..px(170.)]);
        assert_eq!(spans(4..14), [px(0.)..px(80.)]);
        assert_eq!(spans(4..4), [px(80.)..px(80.)]);
        // A Latin pair in a Persian row lies on the left of the element
        // before it: a selection over both is two pieces.
        let mixed = InputLine::inline(
            "<@1><#2><#3>".into(),
            vec![
                token(4..8, 0., 20., false),
                token(8..12, 20., 30., false),
                token(0..4, 50., 50., true),
            ],
            unicode_bidi::Direction::Rtl,
        );
        assert_eq!(
            mixed.x_ranges_for_range(0..8).into_vec(),
            [px(0.)..px(20.), px(50.)..px(100.)]
        );
    }
}

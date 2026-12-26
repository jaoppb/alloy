//! Segmentation: the text of an inline run, white space processed (CSS Text L3
//! §4.1.1), cut into words, spaces and forced breaks, and measured through the
//! [`crate::TextMeasurer`] port.

use graphics::{Au, FaceMetrics};

use super::Run;
use super::extent::Extent;
use super::piece::{Metrics, Piece, PieceKind};
use super::spacing::Spacing;
use crate::application::ports::TextMeasurer;
use crate::domain::computed::inline_style::WhiteSpace;
use crate::domain::computed::style::ComputedStyle;
use crate::domain::dom_snapshot::SnapshotId;
use crate::domain::error::CssError;
use crate::domain::styled_tree::StyledNode;
use crate::domain::text::ComputedText;
use crate::infrastructure::layout::context::LayoutContext;

/// The one space a collapsed run of white space becomes.
const COLLAPSED_SPACE: &str = " ";

/// A `<br>` ends its line like a `\n` under `white-space: pre`, its strut set
/// at its own font size (WHATWG HTML §15.3.4, issue #82).
pub(super) fn collect_line_break<M: TextMeasurer>(
    context: &LayoutContext<'_, M>,
    styled: &StyledNode,
    setting: &Setting,
    run: &mut Run,
) -> Result<(), CssError> {
    if !run.walk.takes_content() {
        return Ok(());
    }
    push_break(context, styled.node(), setting, &mut run.pieces)
}

/// The character data of `styled`, set at `font_size`.
pub(super) fn collect_text<M: TextMeasurer>(
    context: &LayoutContext<'_, M>,
    styled: &StyledNode,
    setting: &Setting,
    pieces: &mut Vec<Piece>,
) -> Result<(), CssError> {
    let Some(run) = styled.text() else {
        return Ok(());
    };
    append_text(context, styled.node(), setting, run.as_str(), pieces)
}

/// What segmentation needs to know about the node the text came from, and
/// about the inline boxes around it.
pub(super) struct Setting {
    text: ComputedText,
    white_space: WhiteSpace,
    spacing: Spacing,
    /// The used `line-height`; `None` is `normal`.
    line_height: Option<Au>,
    /// What the inline boxes holding the node ask of a line's height.
    around: Option<Extent>,
}

impl Setting {
    /// The setting of a node styled `style` at `font_size`, inside inline
    /// boxes that ask `around` of their lines.
    pub(super) fn of<M: TextMeasurer>(
        context: &LayoutContext<'_, M>,
        style: &ComputedStyle,
        font_size: Au,
        around: Option<Extent>,
    ) -> Self {
        let advance = style.text_advance();
        let text = ComputedText::new(font_size)
            .with_font_family(style.font_family().clone())
            .with_font_weight(advance.font_weight())
            .with_font_style(advance.font_style());
        let line_height = advance.line_height();
        let fonts = context.fonts(font_size);
        let letter = advance.letter_spacing().resolve_to_au(fonts);
        let word = advance.word_spacing().resolve_to_au(fonts);
        Self {
            text,
            white_space: style.white_space(),
            spacing: Spacing::new(letter.unwrap_or(Au::ZERO), word.unwrap_or(Au::ZERO)),
            line_height: (!line_height.is_normal())
                .then(|| line_height.resolve_to_au(fonts))
                .flatten(),
            around,
        }
    }

    /// What content of this face asks of its line: its own font and every
    /// inline box around it.
    fn reach(&self, face: FaceMetrics) -> Extent {
        Extent::of_font(face, self.line_height).holding(self.around)
    }

    /// What the font of the element `node`, whose setting this is, asks of a
    /// line with nothing on it: a block container's strut, or an inline box's
    /// share.
    pub(super) fn strut<M: TextMeasurer>(
        &self,
        context: &LayoutContext<'_, M>,
        node: SnapshotId,
    ) -> Result<Extent, CssError> {
        let face = context.face_of(node, &self.text)?;
        Ok(self.reach(face))
    }
}

fn append_text<M: TextMeasurer>(
    context: &LayoutContext<'_, M>,
    node_id: SnapshotId,
    setting: &Setting,
    text: &str,
    pieces: &mut Vec<Piece>,
) -> Result<(), CssError> {
    if setting.white_space.collapses_spaces() {
        return append_collapsed(context, node_id, setting, text, pieces);
    }
    append_preserved(context, node_id, setting, text, pieces)
}

/// `white-space: normal` / `nowrap`: every run of white space becomes one
/// space, and a hyphen inside a word is a further break opportunity
/// (a simplified UAX #14).
fn append_collapsed<M: TextMeasurer>(
    context: &LayoutContext<'_, M>,
    node_id: SnapshotId,
    setting: &Setting,
    text: &str,
    pieces: &mut Vec<Piece>,
) -> Result<(), CssError> {
    let leading = text.starts_with(is_collapsible);
    let trailing = text.ends_with(is_collapsible);
    let words: Vec<&str> = text.split_ascii_whitespace().collect();
    if words.is_empty() {
        return append_border_space(context, node_id, setting, leading, pieces);
    }
    append_space_when(context, node_id, setting, leading, pieces)?;
    append_words(context, node_id, setting, &words, pieces)?;
    append_space_when(context, node_id, setting, trailing, pieces)
}

/// A run made only of white space still separates its neighbours.
fn append_border_space<M: TextMeasurer>(
    context: &LayoutContext<'_, M>,
    node_id: SnapshotId,
    setting: &Setting,
    any: bool,
    pieces: &mut Vec<Piece>,
) -> Result<(), CssError> {
    append_space_when(context, node_id, setting, any, pieces)
}

fn append_words<M: TextMeasurer>(
    context: &LayoutContext<'_, M>,
    node_id: SnapshotId,
    setting: &Setting,
    words: &[&str],
    pieces: &mut Vec<Piece>,
) -> Result<(), CssError> {
    for (index, word) in words.iter().enumerate() {
        append_separator(context, node_id, setting, index, pieces)?;
        append_word_parts(context, node_id, setting, word, pieces)?;
    }
    Ok(())
}

fn append_separator<M: TextMeasurer>(
    context: &LayoutContext<'_, M>,
    node_id: SnapshotId,
    setting: &Setting,
    index: usize,
    pieces: &mut Vec<Piece>,
) -> Result<(), CssError> {
    append_space_when(context, node_id, setting, index > 0, pieces)
}

/// A hyphenated word breaks after each hyphen, with the hyphen staying on the
/// left-hand part — the one UAX #14 rule this cut implements beyond the space.
fn append_word_parts<M: TextMeasurer>(
    context: &LayoutContext<'_, M>,
    node_id: SnapshotId,
    setting: &Setting,
    word: &str,
    pieces: &mut Vec<Piece>,
) -> Result<(), CssError> {
    for part in hyphen_parts(word) {
        pieces.push(drawn(context, node_id, PieceKind::Word, setting, &part)?);
    }
    Ok(())
}

/// `well-known` → `["well-", "known"]`; a word with no hyphen is one part.
fn hyphen_parts(word: &str) -> Vec<String> {
    let mut parts: Vec<String> = Vec::new();
    let mut current = String::new();
    for character in word.chars() {
        current.push(character);
        flush_after_hyphen(&mut parts, &mut current, character);
    }
    push_remainder(&mut parts, current);
    parts
}

fn flush_after_hyphen(parts: &mut Vec<String>, current: &mut String, character: char) {
    if character != '-' {
        return;
    }
    parts.push(core::mem::take(current));
}

fn push_remainder(parts: &mut Vec<String>, current: String) {
    if current.is_empty() {
        return;
    }
    parts.push(current);
}

fn append_space_when<M: TextMeasurer>(
    context: &LayoutContext<'_, M>,
    node_id: SnapshotId,
    setting: &Setting,
    wanted: bool,
    pieces: &mut Vec<Piece>,
) -> Result<(), CssError> {
    if !wanted {
        return Ok(());
    }
    pieces.push(drawn(
        context,
        node_id,
        PieceKind::Space,
        setting,
        COLLAPSED_SPACE,
    )?);
    Ok(())
}

/// `white-space: pre`: nothing collapses, and only a `\n` breaks a line.
fn append_preserved<M: TextMeasurer>(
    context: &LayoutContext<'_, M>,
    node_id: SnapshotId,
    setting: &Setting,
    text: &str,
    pieces: &mut Vec<Piece>,
) -> Result<(), CssError> {
    for (index, line) in text.split('\n').enumerate() {
        append_forced_break(context, node_id, setting, index, pieces)?;
        append_preserved_line(context, node_id, setting, line, pieces)?;
    }
    Ok(())
}

fn append_forced_break<M: TextMeasurer>(
    context: &LayoutContext<'_, M>,
    node_id: SnapshotId,
    setting: &Setting,
    index: usize,
    pieces: &mut Vec<Piece>,
) -> Result<(), CssError> {
    if index == 0 {
        return Ok(());
    }
    push_break(context, node_id, setting, pieces)
}

/// A mandatory break, measured as empty text so a line it holds alone is one
/// strut high.
fn push_break<M: TextMeasurer>(
    context: &LayoutContext<'_, M>,
    node_id: SnapshotId,
    setting: &Setting,
    pieces: &mut Vec<Piece>,
) -> Result<(), CssError> {
    let face = context.measure("", &setting.text)?.metrics();
    let metrics = Metrics::new(Au::ZERO, face.ascent(), face.descent());
    let piece = Piece::blank(node_id, PieceKind::Break, metrics, setting.white_space)
        .reaching(setting.reach(face));
    pieces.push(piece);
    Ok(())
}

fn append_preserved_line<M: TextMeasurer>(
    context: &LayoutContext<'_, M>,
    node_id: SnapshotId,
    setting: &Setting,
    line: &str,
    pieces: &mut Vec<Piece>,
) -> Result<(), CssError> {
    if line.is_empty() {
        return Ok(());
    }
    pieces.push(drawn(context, node_id, PieceKind::Word, setting, line)?);
    Ok(())
}

/// The white space that collapses and offers a break: space, tab and the line
/// breaks (CSS Text L3 §4.1). Every other space, U+00A0 first of them, is
/// ordinary text.
pub(super) const fn is_collapsible(character: char) -> bool {
    character.is_ascii_whitespace()
}

/// A piece drawing `text`, measured under `setting`.
fn drawn<M: TextMeasurer>(
    context: &LayoutContext<'_, M>,
    node_id: SnapshotId,
    kind: PieceKind,
    setting: &Setting,
    text: &str,
) -> Result<Piece, CssError> {
    let shaped = context.measure(text, &setting.text)?;
    let blank = Piece::blank(node_id, kind, Metrics::ZERO, setting.white_space);
    Ok(blank
        .drawing(text, &shaped, setting.spacing)
        .reaching(setting.reach(shaped.metrics())))
}

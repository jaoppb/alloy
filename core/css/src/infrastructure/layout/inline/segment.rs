//! Segmentation: the text of an inline run, white space processed over the
//! whole run (CSS Text L3 §4.1.1), cut at its break opportunities and measured
//! through the [`crate::TextMeasurer`] port.

use std::borrow::Cow;
use std::rc::Rc;

use graphics::{Au, FaceMetrics, GlyphId};

use super::breaking::{Boundaries, Join, Rules, is_breaking_space};
use super::case::{Part, cased};
use super::entry::{Entry, TextEntry};
use super::extent::Extent;
use super::piece::{Metrics, Piece, PieceKind, Trailing};
use super::spacing::{HYPHEN, Slice, Spaced, Spacing};
use crate::application::ports::TextMeasurer;
use crate::domain::computed::style::ComputedStyle;
use crate::domain::dom_snapshot::SnapshotId;
use crate::domain::error::CssError;
use crate::domain::text::{ComputedText, ShapedRun, TextRun};
use crate::infrastructure::layout::context::LayoutContext;

/// What an atomic inline is in the run's text (UAX #14 class CB).
const OBJECT: char = '\u{FFFC}';

/// What a `<wbr>` is in the run's text (UAX #14 class ZW).
const ZERO_WIDTH_SPACE: &str = "\u{200B}";

const ELLIPSIS: &str = "\u{2026}";
const DOTS: &str = "...";

/// How many space advances apart the tab stops of preserved text are.
const TAB_SIZE: i32 = 8;

/// What measuring needs to know about the node the text came from, and about
/// the inline boxes around it.
pub(super) struct Setting {
    text: ComputedText,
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
        let text = ComputedText::of(style, font_size);
        let line_height = advance.line_height();
        let fonts = context.fonts(font_size);
        let letter = advance.letter_spacing().resolve_to_au(fonts);
        let word = advance.word_spacing().resolve_to_au(fonts);
        Self {
            text,
            spacing: Spacing::new(letter.unwrap_or(Au::ZERO), word.unwrap_or(Au::ZERO)),
            line_height: (!line_height.is_normal())
                .then(|| line_height.resolve_to_au(fonts))
                .flatten(),
            around,
        }
    }

    /// The `…` a line of `node`'s is cut with, or `...` where no face has it.
    pub(super) fn ellipsis<M: TextMeasurer>(
        &self,
        context: &LayoutContext<'_, M>,
        node: SnapshotId,
    ) -> Result<Piece, CssError> {
        let shaped = context.measure(ELLIPSIS, &self.text)?;
        let missing = shaped
            .runs()
            .flat_map(ShapedRun::glyphs)
            .any(|glyph| glyph.glyph() == GlyphId::NOTDEF);
        let (text, shaped) = if missing {
            (DOTS, context.measure(DOTS, &self.text)?)
        } else {
            (ELLIPSIS, shaped)
        };
        let slice = self.spacing.place(text, &shaped).slice(0..text.len());
        let blank = Piece::blank(node, PieceKind::Word, Metrics::ZERO);
        Ok(blank.drawing(text, slice, shaped.metrics()))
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

/// The white space that collapses and offers a break: space, tab and the line
/// breaks (CSS Text L3 §4.1). Every other space, U+00A0 first of them, is
/// ordinary text.
pub(super) const fn is_collapsible(character: char) -> bool {
    character.is_ascii_whitespace()
}

/// The text of every text entry, cased as its element says, the run read as
/// one text.
fn cased_texts<'run, M: TextMeasurer>(
    context: &LayoutContext<'run, M>,
    entries: &[Entry],
) -> Result<Vec<Cow<'run, str>>, CssError> {
    let mut parts = Vec::with_capacity(entries.len());
    let mut is_text = Vec::with_capacity(entries.len());
    for entry in entries {
        let part = match entry {
            Entry::Text(text) => {
                let node = context.node(text.node)?;
                Part {
                    text: node.text().map_or("", TextRun::as_str),
                    transform: text.transform,
                    language: text.language,
                }
            }
            // What a letter beside these sees: an object, and a new line.
            Entry::Atom(..) => Part::untouched("\u{FFFC}"),
            Entry::Break(..) => Part::untouched("\n"),
            Entry::Mark(_) | Entry::Opportunity(_) => continue,
        };
        parts.push(part);
        is_text.push(matches!(entry, Entry::Text(_)));
    }
    let texts = cased(&parts).into_iter().zip(is_text);
    Ok(texts
        .filter_map(|(text, is_text)| is_text.then_some(text))
        .collect())
}

/// The measured pieces of a run, in document order.
pub(super) fn pieces_of<M: TextMeasurer>(
    context: &LayoutContext<'_, M>,
    entries: &[Entry],
) -> Result<Vec<Piece>, CssError> {
    let mut shown = cased_texts(context, entries)?.into_iter();
    let mut segmenter = Segmenter {
        context,
        stretch: Stretch::default(),
        pieces: Vec::new(),
    };
    for entry in entries {
        match entry {
            Entry::Text(text) => {
                segmenter.take_text(text, &shown.next().unwrap_or_default())?;
            }
            _ => segmenter.take(entry)?,
        }
    }
    segmenter.flush()?;
    Ok(segmenter.pieces)
}

/// The content between two forced breaks: its text as one string, and what
/// each part of it came from.
#[derive(Default)]
struct Stretch<'run> {
    text: String,
    tokens: Vec<Token<'run>>,
    /// Whether it ends in a space that collapses the ones after it.
    ends_collapsed: bool,
}

struct Token<'run> {
    start: usize,
    end: usize,
    content: Content<'run>,
}

enum Content<'run> {
    Word(&'run TextEntry),
    Space(&'run TextEntry),
    Tab(&'run TextEntry),
    Opportunity(&'run Piece),
    /// An atomic inline, with the rules between it and what precedes it.
    Atom(&'run Piece, Rules),
    Mark(&'run Piece),
}

impl<'run> Stretch<'run> {
    fn push(&mut self, text: &str, content: Content<'run>) {
        let start = self.text.len();
        self.text.push_str(text);
        self.tokens.push(Token {
            start,
            end: self.text.len(),
            content,
        });
    }
}

struct Segmenter<'run, 'tree, M> {
    context: &'run LayoutContext<'tree, M>,
    stretch: Stretch<'run>,
    pieces: Vec<Piece>,
}

impl<'run, M: TextMeasurer> Segmenter<'run, '_, M> {
    fn take(&mut self, entry: &'run Entry) -> Result<(), CssError> {
        match entry {
            // Text arrives cased, through `take_text`.
            Entry::Text(_) => {}
            Entry::Atom(piece, rules) => {
                let mut object = [0; 4];
                let object = OBJECT.encode_utf8(&mut object);
                self.stretch.push(object, Content::Atom(piece, *rules));
                self.stretch.ends_collapsed = false;
            }
            Entry::Mark(piece) => self.stretch.push("", Content::Mark(piece)),
            Entry::Opportunity(piece) => {
                self.stretch
                    .push(ZERO_WIDTH_SPACE, Content::Opportunity(piece));
            }
            Entry::Break(node, setting) => return self.force_break(*node, setting),
        }
        Ok(())
    }

    /// The text of `entry`, `text-transform` applied, white space not yet.
    fn take_text(&mut self, entry: &'run TextEntry, text: &str) -> Result<(), CssError> {
        if !entry.white_space.preserves_newlines() {
            self.take_line(entry, text);
            return Ok(());
        }
        for (index, line) in text.split('\n').enumerate() {
            if index > 0 {
                self.force_break(entry.node, &entry.setting)?;
            }
            self.take_line(entry, line);
        }
        Ok(())
    }

    fn take_line(&mut self, entry: &'run TextEntry, line: &str) {
        if entry.white_space.collapses_spaces() {
            self.take_collapsed(entry, line);
            return;
        }
        self.take_preserved(entry, line);
    }

    /// `white-space: normal`, `nowrap` and `pre-line`: every run of white space becomes one
    /// space, and of spaces that meet across nodes the first is kept.
    fn take_collapsed(&mut self, entry: &'run TextEntry, text: &str) {
        for part in text.split_inclusive(is_collapsible) {
            let word = part.trim_end_matches(is_collapsible);
            self.push_word(entry, word);
            if word.len() < part.len() && !self.stretch.ends_collapsed {
                self.stretch.push(" ", Content::Space(entry));
                self.stretch.ends_collapsed = true;
            }
        }
    }

    fn push_word(&mut self, entry: &'run TextEntry, word: &str) {
        if word.is_empty() {
            return;
        }
        self.stretch.push(word, Content::Word(entry));
        self.stretch.ends_collapsed = false;
    }

    /// `white-space: pre` and `pre-wrap`: nothing collapses; spaces are told
    /// from words, and each tab stands alone.
    fn take_preserved(&mut self, entry: &'run TextEntry, line: &str) {
        let mut rest = line;
        while !rest.is_empty() {
            let (word, after) = rest.split_at(rest.find([' ', '\t']).unwrap_or(rest.len()));
            self.push_word(entry, word);
            rest = self.push_preserved_white(entry, after);
        }
    }

    /// The tab, or the spaces, `rest` starts with; what follows them.
    fn push_preserved_white<'text>(
        &mut self,
        entry: &'run TextEntry,
        rest: &'text str,
    ) -> &'text str {
        if let Some(after) = rest.strip_prefix('\t') {
            self.stretch.push("\t", Content::Tab(entry));
            self.stretch.ends_collapsed = false;
            return after;
        }
        let after = rest.trim_start_matches(' ');
        let (spaces, _) = rest.split_at(rest.len().saturating_sub(after.len()));
        if !spaces.is_empty() {
            self.stretch.push(spaces, Content::Space(entry));
            self.stretch.ends_collapsed = false;
        }
        after
    }

    /// A mandatory break, measured as empty text so a line it holds alone is
    /// one strut high.
    fn force_break(&mut self, node: SnapshotId, setting: &Setting) -> Result<(), CssError> {
        self.flush()?;
        let face = self.context.measure("", &setting.text)?.metrics();
        let metrics = Metrics::new(Au::ZERO, face.ascent(), face.descent());
        let piece = Piece::blank(node, PieceKind::Break, metrics).reaching(setting.reach(face));
        self.pieces.push(piece);
        Ok(())
    }

    /// Cuts and measures the stretch collected so far.
    fn flush(&mut self) -> Result<(), CssError> {
        let stretch = core::mem::take(&mut self.stretch);
        let boundaries = Boundaries::of(&stretch.text);
        // The rules of the space just passed, when the text so far ends in one.
        let mut space = None;
        // Whether a `<wbr>` waits for the content it lets move down.
        let mut opportunity = false;
        for token in &stretch.tokens {
            let first = self.pieces.len();
            space = match token.content {
                Content::Mark(piece) => {
                    self.pieces.push(piece.clone());
                    continue;
                }
                Content::Opportunity(piece) => {
                    self.pieces.push(piece.clone());
                    opportunity = true;
                    continue;
                }
                Content::Atom(piece, rules) => {
                    let join = boundaries.join(token.start, space, rules);
                    self.pieces.push(piece.clone().joined(join));
                    None
                }
                Content::Word(entry) => {
                    let join = boundaries.join(token.start, space, entry.shared);
                    self.cut_word(entry, &stretch.text, token, &boundaries, join)?;
                    None
                }
                Content::Space(entry) | Content::Tab(entry) => {
                    let join = boundaries.join(token.start, space, entry.shared);
                    self.push_white(entry, &stretch.text, token, join)?;
                    Some(entry.rules)
                }
            };
            if core::mem::take(&mut opportunity) {
                self.allow_break_at(first);
            }
        }
        Ok(())
    }

    /// Lets a line break before the piece numbered `index`.
    fn allow_break_at(&mut self, index: usize) {
        if let Some(piece) = self.pieces.get_mut(index) {
            piece.join = Join::Soft;
        }
    }

    /// The pieces of one word, cut wherever a line may break inside it. The
    /// word is measured once and its glyphs shared out.
    fn cut_word(
        &mut self,
        entry: &TextEntry,
        text: &str,
        token: &Token<'_>,
        boundaries: &Boundaries<'_>,
        before: Join,
    ) -> Result<(), CssError> {
        let word = text.get(token.start..token.end).unwrap_or_default();
        let shaped = self.context.measure(word, &entry.setting.text)?;
        let spaced = Rc::new(entry.setting.spacing.place(word, &shaped));
        let line = entry.setting.reach(shaped.metrics());
        let blank = Piece::blank(entry.node, PieceKind::Word, Metrics::ZERO).reaching(line);
        let mut from = 0;
        let mut join = before;
        for (offset, _) in word.char_indices().skip(1) {
            let position = token.start.saturating_add(offset);
            if !boundaries.starts_cluster(position) {
                continue;
            }
            let next = boundaries.join(position, None, entry.rules);
            if next != Join::Held {
                self.push_slice(&blank, word, &spaced, from..offset, shaped.metrics(), join);
                self.hyphenate_last(&entry.setting)?;
                from = offset;
                join = next;
            }
        }
        self.push_slice(
            &blank,
            word,
            &spaced,
            from..word.len(),
            shaped.metrics(),
            join,
        );
        // The next node may start with a break, but one at a following space
        // is the space's, not the soft hyphen's.
        let after = text.get(token.end..).unwrap_or_default();
        if after.starts_with(is_breaking_space) {
            return Ok(());
        }
        self.hyphenate_last(&entry.setting)
    }

    fn push_slice(
        &mut self,
        blank: &Piece,
        word: &str,
        spaced: &Rc<Spaced>,
        range: core::ops::Range<usize>,
        face: FaceMetrics,
        join: Join,
    ) {
        let text = word.get(range.clone()).unwrap_or_default();
        let slice = spaced.slice(range.clone());
        let piece = blank
            .clone()
            .drawing(text, slice, face)
            .sourced(spaced, range);
        let piece = piece.joined(join);
        self.pieces.push(piece);
    }

    /// Readies the last piece for a break after it, when it ends in a soft
    /// hyphen.
    fn hyphenate_last(&mut self, setting: &Setting) -> Result<(), CssError> {
        let ends_soft = self.pieces.last().is_some_and(Piece::ends_in_soft_hyphen);
        if !ends_soft {
            return Ok(());
        }
        let hyphen = self.hyphen(setting)?;
        if let Some(piece) = self.pieces.last_mut() {
            piece.hyphen = Some(Rc::new(hyphen));
        }
        Ok(())
    }

    /// The hyphen a line that breaks after a soft one ends in, set as the
    /// text holding it.
    fn hyphen(&self, setting: &Setting) -> Result<Slice, CssError> {
        let shaped = self.context.measure(HYPHEN, &setting.text)?;
        let spaced = setting.spacing.place(HYPHEN, &shaped);
        Ok(spaced.slice(0..HYPHEN.len()))
    }

    /// Spaces, or one tab, as the piece a line may end in.
    fn push_white(
        &mut self,
        entry: &TextEntry,
        text: &str,
        token: &Token<'_>,
        join: Join,
    ) -> Result<(), CssError> {
        let white = text.get(token.start..token.end).unwrap_or_default();
        let is_tab = white == "\t";
        // A tab is as wide as the line makes it, in steps of the space.
        let measured = if is_tab { " " } else { white };
        let shaped = self.context.measure(measured, &entry.setting.text)?;
        let spaced = Rc::new(entry.setting.spacing.place(measured, &shaped));
        let mut slice = spaced.slice(0..measured.len());
        let trailing = Trailing::of(entry.white_space);
        let kind = if is_tab {
            let step = Au::from_raw(slice.width.raw().saturating_mul(TAB_SIZE));
            slice = Slice::default();
            PieceKind::Tab { step, trailing }
        } else {
            PieceKind::Space { trailing }
        };
        let piece = Piece::blank(entry.node, kind, Metrics::ZERO)
            .reaching(entry.setting.reach(shaped.metrics()))
            .drawing(white, slice, shaped.metrics())
            .joined(join);
        // A tab draws nothing and is as wide as the line made it.
        let piece = if is_tab {
            piece
        } else {
            piece.sourced(&spaced, 0..white.len())
        };
        self.pieces.push(piece);
        Ok(())
    }
}

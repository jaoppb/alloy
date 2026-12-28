//! [`SystemFontProvider`] — the installed fonts, chosen as CSS Fonts L4 §5
//! says: by family list, weight and slant, and per character when a face lacks
//! one.
//!
//! The index is built on first use. A machine with no usable face answers
//! [`GraphicsError::FontUnavailable`] to every request; the caller falls back.
//! No golden or conformance test depends on installed fonts.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};

use owned_ttf_parser::{AsFaceRef, OwnedFace};
use platform::FontDirectories;

use crate::application::FontProvider;
use crate::domain::error::GraphicsError;
use crate::domain::font::{FaceMetrics, FontId, FontSize, GlyphBitmap, GlyphId};
use crate::domain::font_request::{FaceWeight, FontRequest, GenericFamily, RequestedFamily};
use crate::domain::geometry::Rect;
use crate::domain::unit::Au;
use crate::infrastructure::font::catalog::FontCatalog;
use crate::infrastructure::font::face_store::{FaceKey, FaceStore};
use crate::infrastructure::font::index::{self, FontIndex};
use crate::infrastructure::font::matching;
use crate::infrastructure::font::ttf_provider::{self, Rasterizer};

/// How many answers to requests, and to characters, are remembered.
const MAXIMUM_ANSWERS: usize = 65_536;
/// How many characters no face has are remembered.
const MAXIMUM_LACKED: usize = 65_536;
/// How many bytes of `cmap` tables are kept for the character search.
const MAXIMUM_CMAP_BYTES: usize = 64 * 1024 * 1024;
/// The order generics are tried in when one has no family installed.
const GENERICS: [GenericFamily; 3] = [
    GenericFamily::Serif,
    GenericFamily::SansSerif,
    GenericFamily::Monospace,
];

/// A [`FontProvider`] over the installed fonts.
#[derive(Default)]
pub struct SystemFontProvider {
    /// `None` is the host's own directories.
    directories: Option<FontDirectories>,
    index: OnceLock<Arc<FontIndex>>,
    chooser: Mutex<Chooser>,
    rasterizer: Rasterizer,
}

impl fmt::Debug for SystemFontProvider {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("SystemFontProvider")
            .field("directories", &self.directories)
            .finish_non_exhaustive()
    }
}

impl SystemFontProvider {
    /// The host's installed fonts.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// The fonts of `directories` instead of the host's.
    #[must_use]
    pub fn with_directories(directories: FontDirectories) -> Self {
        Self {
            directories: Some(directories),
            ..Self::default()
        }
    }

    /// The same provider keeping at most `bytes` of parsed font files.
    #[must_use]
    pub fn with_face_capacity(self, bytes: usize) -> Self {
        let chooser = Chooser {
            store: FaceStore::with_capacity(bytes),
            ..Chooser::default()
        };
        Self {
            chooser: Mutex::new(chooser),
            ..self
        }
    }

    /// How many times a font file has been read and parsed.
    #[must_use]
    pub fn parsed_faces(&self) -> u64 {
        self.chooser().store.reads()
    }

    /// How many times a character has been searched for among the faces.
    #[must_use]
    pub fn character_searches(&self) -> u64 {
        self.chooser().searches
    }

    fn index(&self) -> &FontIndex {
        self.index.get_or_init(|| {
            self.directories
                .as_ref()
                .map_or_else(index::system, |directories| {
                    Arc::new(FontIndex::build(directories))
                })
        })
    }

    fn chooser(&self) -> MutexGuard<'_, Chooser> {
        self.chooser.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn face_of(&self, id: FontId) -> Result<Arc<OwnedFace>, GraphicsError> {
        self.chooser()
            .load(self.index(), id)
            .ok_or(GraphicsError::FontUnavailable { font: id })
    }
}

/// What the provider remembers: the ids handed out, the answers given and the
/// files read.
#[derive(Default)]
struct Chooser {
    store: FaceStore,
    requests: BTreeMap<FontRequest, FontId>,
    characters: BTreeMap<(FontRequest, char), FontId>,
    /// Characters no face has: true for every request, so searched once.
    lacked: BTreeSet<char>,
    /// How many times every face has been asked for a character.
    searches: u64,
    /// Faces whose file no longer parses.
    broken: BTreeSet<usize>,
    cmaps: CmapCache,
}

impl Chooser {
    fn load(&mut self, index: &FontIndex, id: FontId) -> Option<Arc<OwnedFace>> {
        let key = self.store.key_of(id)?;
        self.store.face(id, index.face(key.position)?)
    }

    /// The face of `position` at `weight`, if it loads.
    fn usable(&mut self, index: &FontIndex, position: usize, weight: FaceWeight) -> Option<FontId> {
        let setting = matching::weight_setting(index.face(position)?, weight);
        let id = self.store.id_of(FaceKey { position, setting })?;
        if self.load(index, id).is_none() {
            self.broken.insert(position);
            return None;
        }
        Some(id)
    }

    /// The position of the face `request` selects in the family `name`.
    fn in_family(&self, index: &FontIndex, request: &FontRequest, name: &str) -> Option<usize> {
        let faces = index
            .family(name)
            .iter()
            .filter(|position| !self.broken.contains(position))
            .filter_map(|&position| Some((position, index.face(position)?)));
        matching::best(faces, request.weight(), request.slant())
    }

    /// The first installed family among the host's names for `generic`.
    fn named_by(
        &self,
        index: &FontIndex,
        request: &FontRequest,
        generic: GenericFamily,
    ) -> Option<usize> {
        FontCatalog::candidate_names(generic)
            .iter()
            .find_map(|name| self.in_family(index, request, name))
    }

    /// The face for `generic`: its own families, else another generic's, else
    /// the first face that can write.
    fn for_generic(
        &mut self,
        index: &FontIndex,
        request: &FontRequest,
        generic: GenericFamily,
    ) -> Option<usize> {
        let named = core::iter::once(generic)
            .chain(GENERICS)
            .find_map(|generic| self.named_by(index, request, generic));
        named.or_else(|| {
            (0..index.len()).find(|&position| self.glyph_in(index, position, 'a').is_some())
        })
    }

    fn for_family(
        &mut self,
        index: &FontIndex,
        request: &FontRequest,
        family: &RequestedFamily,
    ) -> Option<usize> {
        match family {
            RequestedFamily::Named(name) => self.in_family(index, request, name),
            RequestedFamily::Generic(generic) => self.for_generic(index, request, *generic),
        }
    }

    fn glyph_in(&mut self, index: &FontIndex, position: usize, character: char) -> Option<u16> {
        if self.broken.contains(&position) {
            return None;
        }
        let cmap = self.cmaps.of(index, position)?;
        index::mapped_glyph(&cmap, character)
    }

    /// The face of `position`, if it has `character` and loads.
    fn having(
        &mut self,
        index: &FontIndex,
        position: usize,
        (weight, character): (FaceWeight, char),
    ) -> Option<FontId> {
        self.glyph_in(index, position, character)?;
        self.usable(index, position, weight)
    }

    fn primary(&mut self, index: &FontIndex, request: &FontRequest) -> Option<FontId> {
        if let Some(id) = self.requests.get(request) {
            return Some(*id);
        }
        // A face that turns out not to load is set aside and the choice made
        // again, so each round leaves one fewer to choose from.
        let id = loop {
            let position = self.first_choice(index, request)?;
            if let Some(id) = self.usable(index, position, request.weight()) {
                break id;
            }
            if !self.broken.contains(&position) {
                return None;
            }
        };
        remember(&mut self.requests, request.clone(), id);
        Some(id)
    }

    fn first_choice(&mut self, index: &FontIndex, request: &FontRequest) -> Option<usize> {
        let listed = request
            .families()
            .find_map(|family| self.for_family(index, request, family));
        listed.or_else(|| self.for_generic(index, request, GenericFamily::Serif))
    }

    /// The first installed family, in index order, whose face for `request` has
    /// the character: regular text does not fall back to a bold file that only
    /// sorts first.
    fn any_family(
        &mut self,
        index: &FontIndex,
        request: &FontRequest,
        wanted: (FaceWeight, char),
    ) -> Option<FontId> {
        let mut seen = BTreeSet::new();
        (0..index.len()).find_map(|position| {
            let family = index.face(position)?.family_name.as_str();
            if !seen.insert(family) {
                return None;
            }
            let best = self.in_family(index, request, family)?;
            self.having(index, best, wanted)
        })
    }

    /// The face for `character`: the request's families in order, the default
    /// serif, then every installed family and face; the primary one when none
    /// has it.
    fn for_character(
        &mut self,
        index: &FontIndex,
        request: &FontRequest,
        character: char,
    ) -> Option<FontId> {
        if self.lacked.contains(&character) {
            return self.primary(index, request);
        }
        let key = (request.clone(), character);
        if let Some(id) = self.characters.get(&key) {
            return Some(*id);
        }
        let Some(id) = self.search(index, request, character) else {
            self.lack(character);
            return self.primary(index, request);
        };
        remember(&mut self.characters, key, id);
        Some(id)
    }

    fn search(
        &mut self,
        index: &FontIndex,
        request: &FontRequest,
        character: char,
    ) -> Option<FontId> {
        self.searches = self.searches.saturating_add(1);
        let wanted = (request.weight(), character);
        let listed = request.families().find_map(|family| {
            let position = self.for_family(index, request, family)?;
            self.having(index, position, wanted)
        });
        listed
            .or_else(|| {
                let position = self.for_generic(index, request, GenericFamily::Serif)?;
                self.having(index, position, wanted)
            })
            .or_else(|| self.any_family(index, request, wanted))
            .or_else(|| (0..index.len()).find_map(|position| self.having(index, position, wanted)))
    }

    /// Keeps the lacked characters within [`MAXIMUM_LACKED`], emptying a full
    /// set.
    fn lack(&mut self, character: char) {
        if self.lacked.len() >= MAXIMUM_LACKED {
            self.lacked.clear();
        }
        self.lacked.insert(character);
    }
}

/// Keeps `answers` within [`MAXIMUM_ANSWERS`], emptying a full one.
fn remember<K: Ord>(answers: &mut BTreeMap<K, FontId>, key: K, id: FontId) {
    if answers.len() >= MAXIMUM_ANSWERS {
        answers.clear();
    }
    answers.insert(key, id);
}

/// The `cmap` tables read for the character search, one per place in a file, so
/// the faces of a collection that share one share it here too.
#[derive(Default)]
struct CmapCache {
    tables: BTreeMap<
        (
            std::path::PathBuf,
            crate::infrastructure::font::sfnt::TableRange,
        ),
        Arc<[u8]>,
    >,
    held_bytes: usize,
}

impl CmapCache {
    fn of(&mut self, index: &FontIndex, position: usize) -> Option<Arc<[u8]>> {
        let face = index.face(position)?;
        let key = (face.path.to_path_buf(), face.cmap);
        if let Some(table) = self.tables.get(&key) {
            return Some(Arc::clone(table));
        }
        let table: Arc<[u8]> = index::read_cmap(face)?.into();
        if self.held_bytes.saturating_add(table.len()) > MAXIMUM_CMAP_BYTES {
            self.tables.clear();
            self.held_bytes = 0;
        }
        self.held_bytes = self.held_bytes.saturating_add(table.len());
        self.tables.insert(key, Arc::clone(&table));
        Some(table)
    }
}

/// The error when no installed face answers a request.
const fn none_installed() -> GraphicsError {
    GraphicsError::FontUnavailable {
        font: FontId::new(0),
    }
}

impl FontProvider for SystemFontProvider {
    fn face(&self, request: &FontRequest) -> Result<FontId, GraphicsError> {
        self.chooser()
            .primary(self.index(), request)
            .ok_or_else(none_installed)
    }

    fn face_for_char(
        &self,
        request: &FontRequest,
        character: char,
    ) -> Result<FontId, GraphicsError> {
        self.chooser()
            .for_character(self.index(), request, character)
            .ok_or_else(none_installed)
    }

    fn rasterize(
        &self,
        font: FontId,
        glyph: GlyphId,
        size: FontSize,
    ) -> Result<GlyphBitmap, GraphicsError> {
        let face = self.face_of(font)?;
        Ok(self
            .rasterizer
            .rasterize(face.as_face_ref(), (font, size, glyph)))
    }

    fn rasterize_within(
        &self,
        font: FontId,
        glyph: GlyphId,
        size: FontSize,
        area: Rect,
    ) -> Result<GlyphBitmap, GraphicsError> {
        let face = self.face_of(font)?;
        Ok(ttf_provider::rasterize_window(
            face.as_face_ref(),
            glyph,
            size.au(),
            area,
        ))
    }

    fn glyph_bounds(
        &self,
        font: FontId,
        glyph: GlyphId,
        size: FontSize,
    ) -> Result<Option<Rect>, GraphicsError> {
        let face = self.face_of(font)?;
        Ok(self
            .rasterizer
            .bounds(face.as_face_ref(), (font, size, glyph)))
    }

    fn metrics(&self, font: FontId, size: FontSize) -> Result<FaceMetrics, GraphicsError> {
        let face = self.face_of(font)?;
        Ok(ttf_provider::face_metrics(face.as_face_ref(), size.au()))
    }

    fn glyph_for_char(&self, font: FontId, character: char) -> Result<GlyphId, GraphicsError> {
        let face = self.face_of(font)?;
        Ok(ttf_provider::glyph_of(face.as_face_ref(), character))
    }

    fn advance(&self, font: FontId, glyph: GlyphId, size: FontSize) -> Result<Au, GraphicsError> {
        let face = self.face_of(font)?;
        Ok(ttf_provider::advance_of(
            face.as_face_ref(),
            glyph,
            size.au(),
        ))
    }
}

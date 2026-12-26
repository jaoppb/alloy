//! [`FontIndex`] — every installed face with what choosing one needs: its
//! family names, weight, width and slant (CSS Fonts L4 §5.2).
//!
//! Built from table directories and the few tables needed, never whole files.
//! Within a directory entries are read in path order, so the answer does not
//! depend on the order the file system lists them in. A file that fails to
//! parse is skipped; a machine with no font directories is an empty index.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};

use platform::FontDirectories;

use crate::domain::font_request::{FaceSlant, FaceWeight};
use crate::infrastructure::font::catalog::FontCatalog;
use crate::infrastructure::font::sfnt::{FontFile, TableDirectory, TableRange, u16_at};

/// The most font files the scan will read before it stops.
const MAXIMUM_FILES: usize = 4096;
/// The most directories it will list, so links cannot make it walk forever.
const MAXIMUM_DIRECTORIES: usize = 4096;
/// How deep the scan goes into subdirectories.
const MAXIMUM_DEPTH: usize = 8;
/// The most family names one face is filed under.
const MAXIMUM_NAMES: usize = 64;
/// The longest family name read, in the file's bytes.
const MAXIMUM_NAME_BYTES: usize = 512;
const MAXIMUM_NAME_TABLE: u32 = 1024 * 1024;
const MAXIMUM_SMALL_TABLE: u32 = 64 * 1024;
/// The longest `cmap` a character is looked up in.
const MAXIMUM_CMAP_TABLE: u32 = 16 * 1024 * 1024;

/// OpenType `name` ids of the typographic family and the legacy family.
const FAMILY_NAME_IDS: [u16; 2] = [16, 1];
/// `OS/2` `usWidthClass` of a face of normal width.
pub(super) const NORMAL_WIDTH: u16 = 5;

/// The weights a variable face's `wght` axis covers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct WeightAxis {
    pub(super) minimum: u16,
    pub(super) maximum: u16,
}

/// One installed face.
#[derive(Debug)]
pub(super) struct FaceRecord {
    pub(super) path: Arc<Path>,
    pub(super) face_index: u32,
    /// Lowercased.
    families: Vec<String>,
    /// The family the face belongs to, lowercased: its typographic name, else
    /// its legacy one.
    pub(super) family_name: String,
    pub(super) weight: FaceWeight,
    pub(super) weight_axis: Option<WeightAxis>,
    pub(super) width: u16,
    pub(super) slant: FaceSlant,
    pub(super) cmap: TableRange,
}

/// Every installed face, in scan order, and by family name.
#[derive(Debug, Default)]
pub(super) struct FontIndex {
    faces: Vec<FaceRecord>,
    by_family: BTreeMap<String, Vec<usize>>,
}

static SYSTEM: OnceLock<Arc<FontIndex>> = OnceLock::new();

/// The index of the host's font directories, built once per process.
pub(super) fn system() -> Arc<FontIndex> {
    Arc::clone(SYSTEM.get_or_init(|| Arc::new(FontIndex::build(&FontCatalog::system_font_dirs()))))
}

impl FontIndex {
    pub(super) fn build(directories: &FontDirectories) -> Self {
        let mut scan = Scan::default();
        for directory in directories.iter() {
            scan.directory(directory, MAXIMUM_DEPTH);
        }
        scan.index
    }

    pub(super) fn face(&self, position: usize) -> Option<&FaceRecord> {
        self.faces.get(position)
    }

    pub(super) const fn len(&self) -> usize {
        self.faces.len()
    }

    /// The faces filed under `family`, which is matched without regard to
    /// letter case.
    pub(super) fn family(&self, family: &str) -> &[usize] {
        self.by_family
            .get(&family.to_lowercase())
            .map_or(&[], Vec::as_slice)
    }

    fn add(&mut self, face: FaceRecord) {
        let position = self.faces.len();
        for family in &face.families {
            self.by_family
                .entry(family.clone())
                .or_default()
                .push(position);
        }
        self.faces.push(face);
    }
}

/// The index being built and how much has been read for it.
#[derive(Default)]
struct Scan {
    index: FontIndex,
    files: usize,
    directories: usize,
}

impl Scan {
    fn directory(&mut self, directory: &Path, depth: usize) {
        if depth == 0 || self.directories >= MAXIMUM_DIRECTORIES {
            return;
        }
        self.directories = self.directories.saturating_add(1);
        let Ok(entries) = std::fs::read_dir(directory) else {
            return;
        };
        let mut paths: Vec<PathBuf> = entries.flatten().map(|entry| entry.path()).collect();
        paths.sort();
        for path in paths {
            self.entry(&path, depth);
        }
    }

    fn entry(&mut self, path: &Path, depth: usize) {
        if path.is_dir() {
            self.directory(path, depth.saturating_sub(1));
            return;
        }
        if self.files >= MAXIMUM_FILES || !is_font_file(path) || !path.is_file() {
            return;
        }
        self.files = self.files.saturating_add(1);
        self.file(&path.into());
    }

    fn file(&mut self, path: &Arc<Path>) {
        let Some(mut file) = FontFile::open(path) else {
            return;
        };
        for (face_index, directory) in (0..).zip(file.directories()) {
            let face = face_record(&mut file, &directory, Arc::clone(path), face_index);
            if let Some(face) = face {
                self.index.add(face);
            }
        }
    }
}

fn is_font_file(path: &Path) -> bool {
    let extension = path
        .extension()
        .and_then(|extension| extension.to_str())
        .map(str::to_ascii_lowercase);
    matches!(extension.as_deref(), Some("ttf" | "otf" | "ttc"))
}

/// What the index keeps of one face, or `None` for one that could not be drawn
/// with: no outlines (a colour-bitmap font would win a character search and
/// draw nothing), or a table `ttf-parser` needs missing.
fn face_record(
    file: &mut FontFile,
    directory: &TableDirectory,
    path: Arc<Path>,
    face_index: u32,
) -> Option<FaceRecord> {
    let outlines = [*b"glyf", *b"CFF ", *b"CFF2"];
    outlines.into_iter().find_map(|tag| directory.range(tag))?;
    let mut table = |tag: [u8; 4], limit| file.table(directory.range(tag)?, limit);
    let head = table(*b"head", MAXIMUM_SMALL_TABLE)?;
    ttf_parser::head::Table::parse(&head)?;
    ttf_parser::hhea::Table::parse(&table(*b"hhea", MAXIMUM_SMALL_TABLE)?)?;
    ttf_parser::maxp::Table::parse(&table(*b"maxp", MAXIMUM_SMALL_TABLE)?)?;
    let names = family_names(&table(*b"name", MAXIMUM_NAME_TABLE)?);
    let style = table(*b"OS/2", MAXIMUM_SMALL_TABLE);
    let weight_axis = table(*b"fvar", MAXIMUM_SMALL_TABLE).and_then(|fvar| weight_axis(&fvar));
    let os2 = style.as_deref().and_then(ttf_parser::os2::Table::parse);
    // `head.macStyle`: bit 0 bold, bit 1 italic.
    let mac_style = u16_at(&head, 44).unwrap_or(0);
    let weight = os2.map_or(if mac_style & 1 == 0 { 400 } else { 700 }, |os2| {
        os2.weight().to_number()
    });
    let slant = os2.map_or(
        if mac_style & 2 == 0 {
            FaceSlant::Normal
        } else {
            FaceSlant::Italic
        },
        |os2| slant_of(os2.style()),
    );
    Some(FaceRecord {
        path,
        face_index,
        family_name: names.preferred,
        families: names.all,
        weight: FaceWeight::new(weight),
        weight_axis,
        width: os2.map_or(NORMAL_WIDTH, |os2| os2.width().to_number()),
        slant,
        cmap: directory.range(*b"cmap")?,
    })
}

const fn slant_of(style: ttf_parser::Style) -> FaceSlant {
    match style {
        ttf_parser::Style::Normal => FaceSlant::Normal,
        ttf_parser::Style::Italic => FaceSlant::Italic,
        ttf_parser::Style::Oblique => FaceSlant::Oblique,
    }
}

/// The family names of a face, lowercased.
struct FamilyNames {
    all: Vec<String>,
    preferred: String,
}

/// Every family name of a `name` table, in every language.
fn family_names(table: &[u8]) -> FamilyNames {
    let mut all = BTreeSet::new();
    let mut preferred = None;
    let table = ttf_parser::name::Table::parse(table);
    let entries = table.iter().flat_map(|table| table.names.into_iter());
    let family_entries = entries.filter(|entry| {
        FAMILY_NAME_IDS.contains(&entry.name_id) && entry.name.len() <= MAXIMUM_NAME_BYTES
    });
    for entry in family_entries {
        if all.len() >= MAXIMUM_NAMES {
            break;
        }
        let Some(name) = entry.to_string().map(|name| name.to_lowercase()) else {
            continue;
        };
        note_preferred(&mut preferred, entry.name_id, &name);
        all.insert(name);
    }
    FamilyNames {
        preferred: preferred.map_or_else(String::new, |(_, name)| name),
        all: all.into_iter().collect(),
    }
}

/// Keeps the first name of the best id: 16, the typographic family, before 1.
fn note_preferred(preferred: &mut Option<(u16, String)>, id: u16, name: &str) {
    if preferred.as_ref().is_none_or(|(known, _)| id > *known) {
        *preferred = Some((id, name.to_owned()));
    }
}

fn weight_axis(table: &[u8]) -> Option<WeightAxis> {
    let tag = ttf_parser::Tag::from_bytes(b"wght");
    let axis = ttf_parser::fvar::Table::parse(table)?
        .axes
        .into_iter()
        .find(|axis| axis.tag == tag)?;
    let minimum = whole_weight(axis.min_value)?;
    let maximum = whole_weight(axis.max_value)?;
    (minimum <= maximum).then_some(WeightAxis { minimum, maximum })
}

/// An axis value as a weight, `None` when it is not a number.
#[allow(
    clippy::as_conversions,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss
)]
fn whole_weight(value: f32) -> Option<u16> {
    value
        .is_finite()
        .then(|| FaceWeight::new(value.clamp(1.0, 1000.0) as u16).get())
}

/// The glyph a `cmap` table has for `character`, `None` when it has none.
pub(super) fn mapped_glyph(cmap: &[u8], character: char) -> Option<u16> {
    ttf_parser::cmap::Table::parse(cmap)?
        .subtables
        .into_iter()
        .filter(ttf_parser::cmap::Subtable::is_unicode)
        .find_map(|subtable| subtable.glyph_index(u32::from(character)))
        .map(|glyph| glyph.0)
        .filter(|glyph| *glyph != 0)
}

/// The bytes of the face's `cmap`, `None` when the file no longer has them.
pub(super) fn read_cmap(face: &FaceRecord) -> Option<Vec<u8>> {
    FontFile::open(&face.path)?.table(face.cmap, MAXIMUM_CMAP_TABLE)
}

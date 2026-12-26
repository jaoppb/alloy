//! [`FaceStore`] — the permanent [`FontId`] of every face used, and the parsed
//! bytes behind them, which may be dropped and read again (#57).

use std::collections::BTreeMap;
use std::io::Read;
use std::sync::Arc;

use owned_ttf_parser::{FaceMut, OwnedFace};

use crate::domain::font::FontId;
use crate::infrastructure::font::index::FaceRecord;

/// How many bytes of parsed font files are kept.
pub(super) const CAPACITY_BYTES: usize = 256 * 1024 * 1024;

/// What a [`FontId`] names: a face of the index, at one weight setting when it
/// is variable.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct FaceKey {
    pub(super) position: usize,
    pub(super) setting: Option<u16>,
}

struct Loaded {
    face: Arc<OwnedFace>,
    bytes: usize,
    used: u64,
}

pub(super) struct FaceStore {
    ids: BTreeMap<FaceKey, FontId>,
    keys: BTreeMap<FontId, FaceKey>,
    loaded: BTreeMap<FontId, Loaded>,
    held_bytes: usize,
    capacity_bytes: usize,
    clock: u64,
    reads: u64,
}

impl Default for FaceStore {
    fn default() -> Self {
        Self::with_capacity(CAPACITY_BYTES)
    }
}

impl FaceStore {
    pub(super) const fn with_capacity(capacity_bytes: usize) -> Self {
        Self {
            ids: BTreeMap::new(),
            keys: BTreeMap::new(),
            loaded: BTreeMap::new(),
            held_bytes: 0,
            capacity_bytes,
            clock: 0,
            reads: 0,
        }
    }

    /// The id of `key`, numbered the first time it is asked for. `None` once
    /// every id is taken.
    pub(super) fn id_of(&mut self, key: FaceKey) -> Option<FontId> {
        if let Some(id) = self.ids.get(&key) {
            return Some(*id);
        }
        let next = self.ids.len().checked_add(1)?;
        let id = FontId::new(u16::try_from(next).ok()?);
        self.ids.insert(key, id);
        self.keys.insert(id, key);
        Some(id)
    }

    pub(super) fn key_of(&self, id: FontId) -> Option<FaceKey> {
        self.keys.get(&id).copied()
    }

    /// The parsed face of `id`, read from `record`'s file when it is not held.
    pub(super) fn face(&mut self, id: FontId, record: &FaceRecord) -> Option<Arc<OwnedFace>> {
        self.clock = self.clock.saturating_add(1);
        if let Some(loaded) = self.loaded.get_mut(&id) {
            loaded.used = self.clock;
            return Some(Arc::clone(&loaded.face));
        }
        let setting = self.key_of(id)?.setting;
        let (face, bytes) = parse(record, setting, self.capacity_bytes)?;
        self.reads = self.reads.saturating_add(1);
        self.make_room(bytes);
        let face = Arc::new(face);
        self.held_bytes = self.held_bytes.saturating_add(bytes);
        let loaded = Loaded {
            face: Arc::clone(&face),
            bytes,
            used: self.clock,
        };
        self.loaded.insert(id, loaded);
        Some(face)
    }

    /// How many times a file has been read and parsed.
    pub(super) const fn reads(&self) -> u64 {
        self.reads
    }

    /// Drops the faces used least recently until `bytes` more fit, or none is
    /// left: the face asked for is kept however large it is.
    fn make_room(&mut self, bytes: usize) {
        while self.held_bytes.saturating_add(bytes) > self.capacity_bytes {
            let oldest = self
                .loaded
                .iter()
                .min_by_key(|(_, loaded)| loaded.used)
                .map(|(id, _)| *id);
            let Some(dropped) = oldest.and_then(|id| self.loaded.remove(&id)) else {
                return;
            };
            self.held_bytes = self.held_bytes.saturating_sub(dropped.bytes);
        }
    }
}

/// The face `record` names, at `setting`, and the bytes its file takes. A file
/// larger than `limit` and the default capacity is not read.
fn parse(record: &FaceRecord, setting: Option<u16>, limit: usize) -> Option<(OwnedFace, usize)> {
    let limit = u64::try_from(limit.max(CAPACITY_BYTES)).ok()?;
    let file = std::fs::File::open(&record.path).ok()?;
    if file.metadata().ok()?.len() > limit {
        return None;
    }
    let mut data = Vec::new();
    file.take(limit).read_to_end(&mut data).ok()?;
    let bytes = data.len();
    let mut face = OwnedFace::from_vec(data, record.face_index).ok()?;
    if let Some(weight) = setting {
        let axis = ttf_parser::Tag::from_bytes(b"wght");
        FaceMut::set_variation(&mut face, axis, f32::from(weight))?;
    }
    Some((face, bytes))
}

//! Reading a font file's table directory and single tables, never the whole
//! file (#57). Font files are hostile input: every count and length is limited
//! and checked against the file before anything is allocated or read.

use std::fs::File;
use std::io::{Read, Seek, SeekFrom};

/// The most faces of one `.ttc` that are read.
const MAXIMUM_FACES: u32 = 256;
/// The most tables of one face that are read.
const MAXIMUM_TABLES: u16 = 256;

/// Where one table is in its file.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct TableRange {
    offset: u32,
    length: u32,
}

/// The tables of one face.
#[derive(Debug)]
pub(super) struct TableDirectory {
    tables: Vec<([u8; 4], TableRange)>,
}

impl TableDirectory {
    /// The range of the table `tag`, `None` when the face has none or it is
    /// empty.
    pub(super) fn range(&self, tag: [u8; 4]) -> Option<TableRange> {
        self.tables
            .iter()
            .find(|(name, range)| *name == tag && range.length > 0)
            .map(|(_, range)| *range)
    }
}

/// An open font file.
pub(super) struct FontFile {
    file: File,
    length: u64,
}

impl FontFile {
    pub(super) fn open(path: &std::path::Path) -> Option<Self> {
        let file = File::open(path).ok()?;
        let metadata = file.metadata().ok()?;
        metadata.is_file().then(|| Self {
            file,
            length: metadata.len(),
        })
    }

    /// The `length` bytes at `offset`, `None` when the file has not got them.
    fn bytes(&mut self, offset: u64, length: usize) -> Option<Vec<u8>> {
        let end = offset.checked_add(u64::try_from(length).ok()?)?;
        if end > self.length {
            return None;
        }
        self.file.seek(SeekFrom::Start(offset)).ok()?;
        let mut bytes = vec![0; length];
        self.file.read_exact(&mut bytes).ok()?;
        Some(bytes)
    }

    /// The table at `range`, `None` when it is longer than `limit` or runs
    /// past the file.
    pub(super) fn table(&mut self, range: TableRange, limit: u32) -> Option<Vec<u8>> {
        if range.length > limit {
            return None;
        }
        self.bytes(u64::from(range.offset), usize::try_from(range.length).ok()?)
    }

    /// The table directory of every face: one, or those of a collection.
    pub(super) fn directories(&mut self) -> Vec<TableDirectory> {
        self.face_offsets()
            .into_iter()
            .filter_map(|offset| self.directory(offset))
            .collect()
    }

    fn face_offsets(&mut self) -> Vec<u64> {
        let Some(header) = self.bytes(0, 12) else {
            return Vec::new();
        };
        if !header.starts_with(b"ttcf") {
            return vec![0];
        }
        let count = u32_at(&header, 8).unwrap_or(0).min(MAXIMUM_FACES);
        let Some(length) = usize::try_from(count).ok().and_then(|n| n.checked_mul(4)) else {
            return Vec::new();
        };
        let offsets = self.bytes(12, length).unwrap_or_default();
        offsets
            .chunks_exact(4)
            .filter_map(|chunk| u32_at(chunk, 0))
            .map(u64::from)
            .collect()
    }

    fn directory(&mut self, offset: u64) -> Option<TableDirectory> {
        let header = self.bytes(offset, 12)?;
        let count = u16_at(&header, 4)?.min(MAXIMUM_TABLES);
        let records = self.bytes(offset.checked_add(12)?, usize::from(count).checked_mul(16)?)?;
        let tables = records.chunks_exact(16).filter_map(record).collect();
        Some(TableDirectory { tables })
    }
}

fn record(bytes: &[u8]) -> Option<([u8; 4], TableRange)> {
    let tag = bytes.get(..4)?.try_into().ok()?;
    let range = TableRange {
        offset: u32_at(bytes, 8)?,
        length: u32_at(bytes, 12)?,
    };
    Some((tag, range))
}

pub(super) fn u16_at(bytes: &[u8], offset: usize) -> Option<u16> {
    let end = offset.checked_add(2)?;
    Some(u16::from_be_bytes(bytes.get(offset..end)?.try_into().ok()?))
}

fn u32_at(bytes: &[u8], offset: usize) -> Option<u32> {
    let end = offset.checked_add(4)?;
    Some(u32::from_be_bytes(bytes.get(offset..end)?.try_into().ok()?))
}

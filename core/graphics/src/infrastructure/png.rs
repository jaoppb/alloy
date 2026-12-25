//! A PNG encoder with **zero dependencies**.
//!
//! ## Why hand-written
//!
//! The alternative pulls four crates into a graph `cargo-deny` audits, in order
//! to *write* the one output artefact the whole of v0.3 produces. The file comes
//! out larger, because the deflate blocks are **stored** (`BTYPE=00`, no
//! compression) — and that costs nothing that matters, because the golden gate
//! compares the decoded [`Framebuffer`], not the PNG bytes (v0.3 report §2.5,
//! `ADR-0016`).
//!
//! Reading a PNG is [`crate::decode_png`]'s job: the golden gate and fetched
//! page images go through the same hardened decoder.

use crate::domain::framebuffer::{BYTES_PER_PIXEL, Framebuffer};
use crate::domain::geometry::SurfaceSize;

/// The eight bytes every PNG starts with.
const SIGNATURE: [u8; 8] = [0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a];
/// The largest payload a single stored deflate block can carry.
const MAX_STORED_BLOCK: usize = 0xffff;
/// zlib header: deflate, 32 KiB window, no preset dictionary. `0x7801 % 31 == 0`.
const ZLIB_HEADER: [u8; 2] = [0x78, 0x01];
/// Colour type 6: truecolour with alpha.
const COLOUR_TYPE_RGBA: u8 = 6;
/// The only bit depth this module writes.
const BIT_DEPTH: u8 = 8;

/// Encodes a framebuffer as an 8-bit RGBA PNG.
///
/// Deterministic: the same framebuffer always produces the same bytes, which is
/// what lets a `.png` be committed as a reference at all.
#[must_use]
pub fn encode(frame: &Framebuffer) -> Vec<u8> {
    let mut bytes = Vec::from(SIGNATURE);
    append_chunk(&mut bytes, *b"IHDR", &header(frame.size()));
    append_chunk(&mut bytes, *b"IDAT", &zlib_stream(&scanlines(frame)));
    append_chunk(&mut bytes, *b"IEND", &[]);
    bytes
}

/// The 13-byte `IHDR` payload.
fn header(size: SurfaceSize) -> Vec<u8> {
    let mut payload = Vec::with_capacity(13);
    payload.extend_from_slice(&size.width().to_be_bytes());
    payload.extend_from_slice(&size.height().to_be_bytes());
    payload.push(BIT_DEPTH);
    payload.push(COLOUR_TYPE_RGBA);
    payload.push(0); // compression: deflate
    payload.push(0); // filter method: adaptive
    payload.push(0); // interlace: none
    payload
}

/// The raw image bytes: every row prefixed with its filter byte.
fn scanlines(frame: &Framebuffer) -> Vec<u8> {
    let stride = row_bytes(frame.width());
    let mut raw = Vec::new();
    for row in 0..frame.height() {
        raw.push(0); // filter 0: no prediction, so decoding needs no history
        let start = usize::try_from(row).unwrap_or(0).saturating_mul(stride);
        let end = start.saturating_add(stride);
        match frame.as_rgba8().get(start..end) {
            Some(line) => raw.extend_from_slice(line),
            None => raw.extend(core::iter::repeat_n(0, stride)),
        }
    }
    raw
}

/// How many bytes one row of `width` pixels occupies.
fn row_bytes(width: u32) -> usize {
    usize::try_from(width)
        .unwrap_or(0)
        .saturating_mul(BYTES_PER_PIXEL)
}

/// Wraps `raw` in a zlib stream of stored deflate blocks.
fn zlib_stream(raw: &[u8]) -> Vec<u8> {
    let mut stream = Vec::from(ZLIB_HEADER);
    append_stored_blocks(&mut stream, raw);
    stream.extend_from_slice(&adler32(raw).to_be_bytes());
    stream
}

/// Emits `raw` as stored deflate blocks, the last one flagged final.
fn append_stored_blocks(stream: &mut Vec<u8>, raw: &[u8]) {
    let mut remaining = raw;
    loop {
        let take = remaining.len().min(MAX_STORED_BLOCK);
        let (block, rest) = remaining.split_at(take);
        let final_block = rest.is_empty();
        stream.push(u8::from(final_block)); // BFINAL, BTYPE = 00 (stored)
        let length = u16::try_from(block.len()).unwrap_or(u16::MAX);
        stream.extend_from_slice(&length.to_le_bytes());
        stream.extend_from_slice(&(!length).to_le_bytes());
        stream.extend_from_slice(block);
        if final_block {
            return;
        }
        remaining = rest;
    }
}

/// Appends one chunk: length, type, payload, CRC over type and payload.
fn append_chunk(bytes: &mut Vec<u8>, kind: [u8; 4], payload: &[u8]) {
    let length = u32::try_from(payload.len()).unwrap_or(u32::MAX);
    bytes.extend_from_slice(&length.to_be_bytes());
    bytes.extend_from_slice(&kind);
    bytes.extend_from_slice(payload);
    let mut checked = Vec::with_capacity(payload.len().saturating_add(4));
    checked.extend_from_slice(&kind);
    checked.extend_from_slice(payload);
    bytes.extend_from_slice(&crc32(&checked).to_be_bytes());
}

/// The CRC-32 polynomial of the PNG specification, bit-reversed.
const CRC_POLYNOMIAL: u32 = 0xedb8_8320;

/// CRC-32 as PNG defines it, computed bit by bit.
///
/// Deliberately table-free. A 256-entry table would need indexed assignment
/// inside a `const` block, which is the one thing in this module that would have
/// required an `ADR-0017` carve-out — and eight shifts per byte is more than
/// enough for an artefact measured in kilobytes. Paying microseconds to keep the
/// lint gate intact is the right trade here.
#[must_use]
pub fn crc32(bytes: &[u8]) -> u32 {
    let mut register = u32::MAX;
    for byte in bytes {
        register ^= u32::from(*byte);
        for _ in 0..8 {
            register = step_crc(register);
        }
    }
    register ^ u32::MAX
}

/// One bit of the CRC division.
const fn step_crc(register: u32) -> u32 {
    let shifted = register.wrapping_shr(1);
    match register & 1 {
        1 => shifted ^ CRC_POLYNOMIAL,
        _ => shifted,
    }
}

/// Adler-32 as zlib defines it.
fn adler32(bytes: &[u8]) -> u32 {
    let mut low = 1_u32;
    let mut high = 0_u32;
    for byte in bytes {
        low = (low.saturating_add(u32::from(*byte))) % 65_521;
        high = (high.saturating_add(low)) % 65_521;
    }
    high.saturating_mul(65_536).saturating_add(low)
}

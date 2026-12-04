//! In-crate byte builders for the AU tests (card 5.A2, row 011 —
//! FX15-A02) — the WAV/AIFF twins of [`crate::wav::test_support`] /
//! [`crate::aiff::test_support`]: public test-support surface,
//! nothing in the demuxer itself uses it.

use std::sync::Arc;

use plugin_api::SourceStream;

/// Build a Sun/NeXT AU: the 24-byte big-endian fixed header, an info
/// field of `info` bytes (may be empty — the minimal shape), then the
/// raw sound bytes. The declared `data_size` is `samples.len()`
/// (the real extent; the sentinel builders live in the tests, where
/// the lie is the point).
///
/// `encoding` is the raw Sun code (`format::ENC_LINEAR16` = 3 …);
/// `samples` must be whole sample frames.
#[must_use]
pub fn au_file(channels: u32, rate: u32, encoding: u32, info: &[u8], samples: &[u8]) -> Arc<[u8]> {
    let mut b = Vec::with_capacity(24 + info.len() + samples.len());
    b.extend_from_slice(&crate::au::format::MAGIC);
    b.extend_from_slice(&((24 + info.len()) as u32).to_be_bytes()); // data_offset
    b.extend_from_slice(&(samples.len() as u32).to_be_bytes()); // data_size
    b.extend_from_slice(&encoding.to_be_bytes());
    b.extend_from_slice(&rate.to_be_bytes());
    b.extend_from_slice(&channels.to_be_bytes());
    b.extend_from_slice(info);
    b.extend_from_slice(samples);
    Arc::from(b)
}

/// The minimal valid AU: no info field, sound at byte 24 — the
/// smallest shape every demuxer path must accept.
#[must_use]
pub fn minimal_au(channels: u32, rate: u32, encoding: u32, samples: &[u8]) -> Arc<[u8]> {
    au_file(channels, rate, encoding, &[], samples)
}

/// A boxed in-memory [`SourceStream`] over `bytes` (the demux
/// crate's shared seam).
///
/// # Errors
/// Propagates the (never-failing) URI parse.
pub fn mem_stream(
    bytes: impl Into<Arc<[u8]>>,
) -> Result<Box<dyn SourceStream>, media_types::EngineError> {
    crate::avi::test_support::mem_stream(bytes)
}

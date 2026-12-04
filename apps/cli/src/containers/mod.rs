//! THE container-host registry (6.OPW-PREP; the seam design's §4.4 —
//! `docs/plans/open-path-wiring.md`): the open path's single format
//! dispatch, consulted after the probe names a container.
//!
//! Wiring ONE container family = creating `containers/<fmt>.rs` (a
//! `pub(crate) fn open(stream, opts) -> Result<OpenedMedia,
//! CommandError>` that constructs the demuxer, runs the pre-pass,
//! harvests the container's track facts and wraps the demuxer in the
//! shared [`SelectDemuxer`](crate::demux_host::SelectDemuxer)) plus
//! exactly **one `mod <fmt>;` declaration and one match arm** here —
//! no other shared file is touched by a wiring unit (the collision
//! rule; merge conflicts are confined to this file's two append
//! points and are trivial one-line re-merges). Entries keep the §5
//! unit order: wav → aiff → adts → ogg → ivf → mp4 → mkv → ts → ps →
//! es (`avi` is wired here as the moved first vertical; `asf` joined
//! after the FINAL family — FX14-A01, REALITY-RESCORE row 007's
//! consumer lane: the demux crate's tested ASF walk, stranded until
//! the probe signature + this arm landed; `au` joined next — FX15-A02,
//! REALITY-RESCORE row 011's consumer lane: the Sun/NeXT family's
//! probe signature + demux walk + this arm).
//!
//! Anything not wired falls to [`unwired_refusal`] — the honest typed
//! refusal (stage `probe`, the format named, exit 65), kept forever:
//! a probing-but-unwired container is an honest no, never a silent
//! fallback.

mod adts;
mod aiff;
mod asf;
mod au;
mod avi;
mod es;
mod ivf;
mod mkv;
mod mp4;
mod ogg;
mod ps;
mod ts;
mod wav;

use commands::{CommandError, ErrorCode, Stage};
use plugin_api::SourceStream;

use crate::demux_host::{OpenOptions, OpenedMedia};

/// THE dispatch: the probed format id → its wired container host.
///
/// # Errors
/// [`CommandError`] (stage `probe`, code `unsupported`, the format
/// named) for every family without a wiring unit yet — the registry's
/// honest default arm.
pub(crate) fn open(
    format: &str,
    stream: Box<dyn SourceStream>,
    opts: &OpenOptions,
) -> Result<OpenedMedia, CommandError> {
    match format {
        // The entry shape: `"<probe-id>" => <mod>::open(stream, opts),`
        "adts" => adts::open(stream, opts),
        "aiff" => aiff::open(stream, opts),
        // The ASF/WMV/WMA family (FX14-A01, row 007 `container-asf`:
        // the demux crate's tested ASF walk's shipped consumer lane —
        // the probe's `asf` signature routes here).
        "asf" => asf::open(stream, opts),
        // The Sun/NeXT AU family (FX15-A02, row 011 `container-au`:
        // the big-endian PCM subset the decode arms serve — mu-law
        // and friends refuse typed at the demux stage).
        "au" => au::open(stream, opts),
        "avi" => avi::open(stream, opts),
        "ivf" => ivf::open(stream, opts),
        // The `matroska` id covers mkv/mka/webm (6.OPW-mkv).
        "matroska" => mkv::open(stream, opts),
        // The raw-ES family (6.OPW-es): one module, five probe ids
        // (the probe's layer/NAL-set discrimination named the lane;
        // the `annexb` family id never reaches the registry — the
        // probe mints it sub-threshold for ambiguous NAL shapes).
        "flac" => es::open_flac(stream, opts),
        "hevc" => es::open_annexb(demux::es::annexb::AnnexbCodec::Hevc, stream, opts),
        "h264" => es::open_annexb(demux::es::annexb::AnnexbCodec::H264, stream, opts),
        "mp2" => es::open_mpeg_audio(stream, opts, format),
        "mp3" => es::open_mpeg_audio(stream, opts, format),
        "mp4" => mp4::open(stream, opts),
        "ogg" => ogg::open(stream, opts),
        // The `mpegps` id covers ps/mpg/vob/mpeg (6.OPW-ps — the
        // FINAL §5 unit: every registered probe id now has an arm).
        "mpegps" => ps::open(stream, opts),
        "mpegts" => ts::open(stream, opts),
        "wav" => wav::open(stream, opts),
        other => Err(unwired_refusal(other)),
    }
}

/// The registry's default arm: today's gate message shape, kept (the
/// format is named, the wiring state is named — the D-018-era
/// refusal, `demux_host.rs`'s former AVI-only gate).
fn unwired_refusal(format: &str) -> CommandError {
    CommandError::new(
        Stage::Probe,
        ErrorCode::Unsupported,
        format!(
            "format `{format}` probes but has no open-path wiring yet \
             (R3 registered the signature; the container-host registry wires \
             one family per unit — this one has not landed)"
        ),
    )
    .with_detail("format", format)
}

#[cfg(test)]
mod tests {
    use super::*;
    use media_types::ids::SourceUri;
    use testkit::Must;

    /// The default arm's honest refusal (§4.6): a format id
    /// without a wiring arm through the registry is the typed
    /// probe-stage refusal naming the format — the same message
    /// shape the D-018 gate answered with. The stream is never
    /// read: the refusal precedes any container construction.
    /// 6.OPW-ps wired the LAST real probe family of its wave, and
    /// FX14-A01's `asf` + FX15-A02's `au` arms landed the next two —
    /// **all 17 registered signature ids** (`adts aiff asf au avi
    /// flac h264 hevc ivf matroska mp2 mp3 mp4 ogg mpegps mpegts
    /// wav`) now have arms — this pin re-targets from the real
    /// `mpegps` id to a clearly HYPOTHETICAL one:
    /// `mpegps-dv-extended` names no signature any probe emits today; it stands for the NEXT
    /// registered signature (a future R3 row), which must land in
    /// this default arm until its own wiring unit adds the match
    /// line. The arm guards future ids — exactly what it says.
    #[test]
    fn unwired_format_is_refused_with_the_format_named() {
        let uri = SourceUri::parse("file:///tmp/any.mpg").must(); // lumen-allow-literal: path/URI test vector — data under test, not a compiled-in path
        let opts = OpenOptions {
            uri,
            start_time_us: None,
            no_video: false,
            no_audio: false,
        };
        let stream = demux::avi::test_support::mem_stream(*b"never read").must();
        match open("mpegps-dv-extended", stream, &opts) {
            Err(err) => {
                assert_eq!(err.stage, Stage::Probe, "{err}");
                assert_eq!(err.code, ErrorCode::Unsupported, "{err}");
                assert!(
                    err.message.contains("format `mpegps-dv-extended` probes"),
                    "{err}"
                );
                assert!(err.message.contains("no open-path wiring"), "{err}");
                assert_eq!(
                    err.details.get("format").map(String::as_str),
                    Some("mpegps-dv-extended"),
                    "{err}"
                );
            }
            Ok(_) => unreachable!("the hypothetical id has no wiring arm"),
        }
    }
}

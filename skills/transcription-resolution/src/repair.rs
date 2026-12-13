//! Rebuilds an `.m4a` that was uploaded before its writer closed it.
//!
//! The phone writes each chunk with `AVAudioFile`, which reserves the first
//! 0x6000 bytes for the index (`moov`) and fills it in only when the file is
//! closed. A file read before that has `ftyp`, zeros where `moov` belongs, and
//! the raw AAC frames from byte 0x6000. Nothing can play it: the frames have no
//! headers, so their lengths are known only from the missing index. It reaches
//! a server when the app is killed mid-chunk and the phone later uploads what
//! is on disk.
//!
//! The audio is all there. `repair` finds each frame's length, then writes a
//! new `.m4a` around the same frame bytes. Nothing is re-encoded.
//!
//! # How a frame's length is found
//!
//! A raw AAC frame says where it ends only to a decoder that has read all of
//! it: the last thing in it is a 3-bit end marker, and the frame is padded to
//! a whole byte after that. symphonia's AAC decoder reads that syntax but
//! reports neither the bytes it consumed nor whether it saw the end marker. It
//! returns `Ok` both when it reaches the marker and when it runs out of input
//! between two elements.
//!
//! `ends_within` separates the two by giving the decoder the candidate bytes
//! followed by a run of zeros. A frame that reached its end marker inside the
//! candidate bytes never reads the zeros. One that did not reads on into them,
//! and zeros cannot complete it: an end marker is three 1 bits, and what zeros
//! parse as is a second channel, which a mono decoder refuses. So the shortest
//! candidate the decoder accepts is the frame's exact length, every longer
//! candidate is accepted too, and a binary search finds it in about ten
//! decodes. A run of zeros in the file can never pass as frames.
//!
//! A hand-written parser would need the standard's eleven spectral Huffman
//! tables, which symphonia has and keeps private. A C decoder (libfaad,
//! fdk-aac) reports bytes consumed directly, but this skill ships no native
//! code.

use std::panic::{catch_unwind, AssertUnwindSafe};

use symphonia::core::codecs::{CodecParameters, Decoder, DecoderOptions, CODEC_TYPE_AAC};
use symphonia::core::formats::Packet;

/// Where `AVAudioFile` puts the first audio frame.
const AUDIO_START: usize = 0x6000;

/// AudioSpecificConfig for what the phone records: AAC-LC, 16 kHz, mono.
const AUDIO_SPECIFIC_CONFIG: [u8; 2] = [0x14, 0x08];
const SAMPLE_RATE: u32 = 16_000;
const SAMPLES_PER_FRAME: u32 = 1024;

/// The standard caps a frame at 6144 bits per channel.
const MAX_FRAME_BYTES: usize = 768;

/// Zeros appended to a candidate frame. Enough that a frame cut short always
/// finishes its channel inside them and reaches the second channel the decoder
/// refuses, instead of running out exactly between two elements.
const ZERO_PAD_BYTES: usize = 1024;

/// What `repair` made of a file with no `moov`.
pub enum Repair {
    /// A playable `.m4a` holding the original frames.
    Repaired {
        bytes: Vec<u8>,
        frames: usize,
        /// Bytes after the last whole frame: the frame the encoder was still
        /// writing when the file was read.
        dropped_tail_bytes: usize,
    },
    /// The file holds no whole frame: the writer opened it and wrote nothing.
    NoAudio,
    /// The file has audio bytes that do not read as this recorder's frames.
    /// The file is left as it is.
    Unreadable(String),
}

/// True for an MP4 file (`ftyp` first) with no `moov` among its top-level
/// atoms. In the unfinished shape the atom after `ftyp` has size zero, so the
/// walk stops there.
pub fn lacks_moov(bytes: &[u8]) -> bool {
    if bytes.len() < 8 || &bytes[4..8] != b"ftyp" {
        return false;
    }
    let mut pos = 0usize;
    while pos + 8 <= bytes.len() {
        let size32 = u32::from_be_bytes(bytes[pos..pos + 4].try_into().unwrap()) as u64;
        if &bytes[pos + 4..pos + 8] == b"moov" {
            return false;
        }
        let size = if size32 == 1 && pos + 16 <= bytes.len() {
            u64::from_be_bytes(bytes[pos + 8..pos + 16].try_into().unwrap())
        } else {
            size32
        };
        // Zero means "to the end of the file", and anything under a header's
        // length is not an atom. Either way no further atom can be found.
        if size < 8 {
            break;
        }
        pos = match pos.checked_add(size as usize) {
            Some(p) => p,
            None => break,
        };
    }
    true
}

/// Rebuild a file `lacks_moov` returned true for.
pub fn repair(bytes: &[u8]) -> Repair {
    let ftyp_len = u32::from_be_bytes(bytes[0..4].try_into().unwrap()) as usize;
    if ftyp_len < 8 || ftyp_len > AUDIO_START || ftyp_len > bytes.len() {
        return Repair::Unreadable(format!("ftyp is {ftyp_len} bytes"));
    }
    let payload = bytes.get(AUDIO_START..).unwrap_or(&[]);

    // The decoder is fed bytes that are sometimes not a frame. It answers
    // those with an error, but a panic inside it must cost this one file and
    // not the whole run.
    let lengths = match catch_unwind(AssertUnwindSafe(|| frame_lengths(payload))) {
        Ok(Ok(l)) => l,
        Ok(Err(e)) => return Repair::Unreadable(e),
        Err(_) => return Repair::Unreadable("the AAC decoder panicked".into()),
    };

    let audio_len: usize = lengths.iter().sum();
    let tail = &payload[audio_len..];
    // A file read mid-write ends inside the frame being written, which is
    // shorter than the longest frame. More unread bytes than that means the
    // frames stopped making sense partway, and writing the file back would
    // throw away the rest.
    if tail.len() >= MAX_FRAME_BYTES && tail.iter().any(|b| *b != 0) {
        return Repair::Unreadable(format!(
            "{} frames read, then {} bytes that are not frames",
            lengths.len(),
            tail.len()
        ));
    }
    if lengths.is_empty() {
        return Repair::NoAudio;
    }
    Repair::Repaired {
        bytes: mux(&bytes[..ftyp_len], &payload[..audio_len], &lengths),
        frames: lengths.len(),
        dropped_tail_bytes: tail.len(),
    }
}

/// The length of each whole frame at the start of `payload`, in order.
fn frame_lengths(payload: &[u8]) -> Result<Vec<usize>, String> {
    let mut params = CodecParameters::new();
    params
        .for_codec(CODEC_TYPE_AAC)
        .with_sample_rate(SAMPLE_RATE)
        .with_extra_data(Box::new(AUDIO_SPECIFIC_CONFIG));
    let mut decoder = symphonia::default::get_codecs()
        .make(&params, &DecoderOptions::default())
        .map_err(|e| format!("make AAC decoder: {e}"))?;

    let mut lengths = Vec::new();
    let mut pos = 0usize;
    while pos < payload.len() {
        let rest = &payload[pos..];
        let max = rest.len().min(MAX_FRAME_BYTES);
        if !ends_within(decoder.as_mut(), rest, max) {
            break;
        }
        // `ends_within` is false below the frame's length and true from it
        // upward, so the first true is the length.
        let (mut lo, mut hi) = (1usize, max);
        while lo < hi {
            let mid = (lo + hi) / 2;
            if ends_within(decoder.as_mut(), rest, mid) {
                hi = mid;
            } else {
                lo = mid + 1;
            }
        }
        lengths.push(lo);
        pos += lo;
    }
    Ok(lengths)
}

/// Whether the frame starting at `data[0]` reaches its end marker within the
/// first `len` bytes. See the module doc for why the zeros make this exact.
fn ends_within(decoder: &mut dyn Decoder, data: &[u8], len: usize) -> bool {
    let mut buf = Vec::with_capacity(len + ZERO_PAD_BYTES);
    buf.extend_from_slice(&data[..len]);
    buf.resize(len + ZERO_PAD_BYTES, 0);
    let packet = Packet::new_from_boxed_slice(0, 0, SAMPLES_PER_FRAME as u64, buf.into());
    decoder.decode(&packet).is_ok()
}

/// One MP4 atom: size, type, body.
fn atom(kind: &[u8; 4], body: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(8 + body.len());
    out.extend_from_slice(&((8 + body.len()) as u32).to_be_bytes());
    out.extend_from_slice(kind);
    out.extend_from_slice(body);
    out
}

fn be32(out: &mut Vec<u8>, v: u32) {
    out.extend_from_slice(&v.to_be_bytes());
}

fn be16(out: &mut Vec<u8>, v: u16) {
    out.extend_from_slice(&v.to_be_bytes());
}

/// The identity matrix `mvhd` and `tkhd` carry.
const MATRIX: [u32; 9] = [0x0001_0000, 0, 0, 0, 0x0001_0000, 0, 0, 0, 0x4000_0000];

/// Write `ftyp`, `moov`, `mdat` around the frames: one track, one chunk, every
/// frame 1024 samples at 16 kHz.
fn mux(ftyp: &[u8], audio: &[u8], lengths: &[usize]) -> Vec<u8> {
    let n = lengths.len() as u32;
    let duration = n * SAMPLES_PER_FRAME;
    let bitrate = (audio.len() as u64 * 8 * SAMPLE_RATE as u64 / duration.max(1) as u64) as u32;
    let max_frame = lengths.iter().copied().max().unwrap_or(0) as u32;

    let mut mvhd = Vec::new();
    be32(&mut mvhd, 0); // version, flags
    be32(&mut mvhd, 0); // created
    be32(&mut mvhd, 0); // modified
    be32(&mut mvhd, SAMPLE_RATE); // timescale
    be32(&mut mvhd, duration);
    be32(&mut mvhd, 0x0001_0000); // rate 1.0
    be16(&mut mvhd, 0x0100); // volume 1.0
    mvhd.extend_from_slice(&[0; 10]);
    MATRIX.iter().for_each(|m| be32(&mut mvhd, *m));
    mvhd.extend_from_slice(&[0; 24]);
    be32(&mut mvhd, 2); // next track id

    let mut tkhd = Vec::new();
    be32(&mut tkhd, 0x0000_0003); // version 0; enabled, in the movie
    be32(&mut tkhd, 0);
    be32(&mut tkhd, 0);
    be32(&mut tkhd, 1); // track id
    be32(&mut tkhd, 0);
    be32(&mut tkhd, duration);
    tkhd.extend_from_slice(&[0; 8]);
    be16(&mut tkhd, 0); // layer
    be16(&mut tkhd, 0); // alternate group
    be16(&mut tkhd, 0x0100); // volume
    be16(&mut tkhd, 0);
    MATRIX.iter().for_each(|m| be32(&mut tkhd, *m));
    be32(&mut tkhd, 0); // width
    be32(&mut tkhd, 0); // height

    let mut mdhd = Vec::new();
    be32(&mut mdhd, 0);
    be32(&mut mdhd, 0);
    be32(&mut mdhd, 0);
    be32(&mut mdhd, SAMPLE_RATE);
    be32(&mut mdhd, duration);
    be16(&mut mdhd, 0x55c4); // language: undetermined
    be16(&mut mdhd, 0);

    let mut hdlr = Vec::new();
    be32(&mut hdlr, 0);
    be32(&mut hdlr, 0);
    hdlr.extend_from_slice(b"soun");
    hdlr.extend_from_slice(&[0; 12]);
    hdlr.extend_from_slice(b"SoundHandler\0");

    let smhd = [0u8; 8];

    let mut dref = Vec::new();
    be32(&mut dref, 0);
    be32(&mut dref, 1);
    dref.extend_from_slice(&atom(b"url ", &[0, 0, 0, 1])); // the data is in this file
    let dinf = atom(b"dref", &dref);

    // The MPEG-4 descriptors that carry the decoder's configuration.
    let mut decoder_config = vec![
        0x40, // object type: MPEG-4 audio
        0x15, // stream type: audio
        0, 0, 0, // decoder buffer size, filled below
    ];
    decoder_config[2..5].copy_from_slice(&max_frame.to_be_bytes()[1..]);
    be32(&mut decoder_config, bitrate); // max bitrate
    be32(&mut decoder_config, bitrate); // average bitrate
    decoder_config.push(0x05);
    decoder_config.push(AUDIO_SPECIFIC_CONFIG.len() as u8);
    decoder_config.extend_from_slice(&AUDIO_SPECIFIC_CONFIG);
    let mut es = vec![0, 0, 0]; // ES id, flags
    es.push(0x04);
    es.push(decoder_config.len() as u8);
    es.extend_from_slice(&decoder_config);
    es.extend_from_slice(&[0x06, 0x01, 0x02]); // SL config: MP4 file
    let mut esds = vec![0, 0, 0, 0, 0x03, es.len() as u8];
    esds.extend_from_slice(&es);

    let mut mp4a = Vec::new();
    mp4a.extend_from_slice(&[0; 6]);
    be16(&mut mp4a, 1); // data reference index
    mp4a.extend_from_slice(&[0; 8]);
    be16(&mut mp4a, 1); // channels
    be16(&mut mp4a, 16); // sample size
    be32(&mut mp4a, 0);
    be32(&mut mp4a, SAMPLE_RATE << 16);
    mp4a.extend_from_slice(&atom(b"esds", &esds));

    let mut stsd = Vec::new();
    be32(&mut stsd, 0);
    be32(&mut stsd, 1);
    stsd.extend_from_slice(&atom(b"mp4a", &mp4a));

    let mut stts = Vec::new();
    be32(&mut stts, 0);
    be32(&mut stts, 1);
    be32(&mut stts, n);
    be32(&mut stts, SAMPLES_PER_FRAME);

    let mut stsc = Vec::new();
    be32(&mut stsc, 0);
    be32(&mut stsc, 1);
    be32(&mut stsc, 1); // first chunk
    be32(&mut stsc, n); // frames in it
    be32(&mut stsc, 1); // sample description

    let mut stsz = Vec::new();
    be32(&mut stsz, 0);
    be32(&mut stsz, 0); // sizes differ, listed below
    be32(&mut stsz, n);
    lengths.iter().for_each(|l| be32(&mut stsz, *l as u32));

    // `stco` holds the audio's offset in the file, which depends on the size
    // of the `moov` that contains it. The size does not depend on the value,
    // so build once with zero to measure, then again with the offset.
    let build_moov = |audio_offset: u32| {
        let mut stco = Vec::new();
        be32(&mut stco, 0);
        be32(&mut stco, 1);
        be32(&mut stco, audio_offset);
        let stbl = [
            atom(b"stsd", &stsd),
            atom(b"stts", &stts),
            atom(b"stsc", &stsc),
            atom(b"stsz", &stsz),
            atom(b"stco", &stco),
        ]
        .concat();
        let minf =
            [atom(b"smhd", &smhd), atom(b"dinf", &dinf), atom(b"stbl", &stbl)].concat();
        let mdia =
            [atom(b"mdhd", &mdhd), atom(b"hdlr", &hdlr), atom(b"minf", &minf)].concat();
        let trak = [atom(b"tkhd", &tkhd), atom(b"mdia", &mdia)].concat();
        atom(b"moov", &[atom(b"mvhd", &mvhd), atom(b"trak", &trak)].concat())
    };
    let moov_len = build_moov(0).len();
    let moov = build_moov((ftyp.len() + moov_len + 8) as u32);

    let mut out = Vec::with_capacity(ftyp.len() + moov.len() + 8 + audio.len());
    out.extend_from_slice(ftyp);
    out.extend_from_slice(&moov);
    be32(&mut out, (8 + audio.len()) as u32);
    out.extend_from_slice(b"mdat");
    out.extend_from_slice(audio);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;
    use symphonia::core::formats::FormatOptions;
    use symphonia::core::io::MediaSourceStream;
    use symphonia::core::meta::MetadataOptions;
    use symphonia::core::probe::Hint;

    /// Four seconds of tones and noise, written by `AVAudioFile` with the
    /// recorder's settings (`fixtures/make-fixture.swift`) and closed properly.
    const FINISHED: &[u8] = include_bytes!("fixtures/tones-16k-mono.m4a");

    /// The file as it is before the writer closes it: everything between
    /// `ftyp` and the first frame is still zero.
    fn unfinished() -> Vec<u8> {
        let mut bytes = FINISHED.to_vec();
        let ftyp_len = u32::from_be_bytes(bytes[0..4].try_into().unwrap()) as usize;
        assert_eq!(&bytes[AUDIO_START - 4..AUDIO_START], b"mdat", "the fixture's layout");
        bytes[ftyp_len..AUDIO_START].fill(0);
        bytes
    }

    /// Every packet of an `.m4a`, as symphonia's MP4 reader hands them out.
    fn packets(bytes: &[u8]) -> Result<Vec<Vec<u8>>, String> {
        let mss = MediaSourceStream::new(Box::new(Cursor::new(bytes.to_vec())), Default::default());
        let mut hint = Hint::new();
        hint.with_extension("m4a");
        let mut format = symphonia::default::get_probe()
            .format(&hint, mss, &FormatOptions::default(), &MetadataOptions::default())
            .map_err(|e| e.to_string())?
            .format;
        let mut out = Vec::new();
        while let Ok(p) = format.next_packet() {
            out.push(p.buf().to_vec());
        }
        Ok(out)
    }

    fn repaired(bytes: &[u8]) -> (Vec<u8>, usize, usize) {
        match repair(bytes) {
            Repair::Repaired { bytes, frames, dropped_tail_bytes } => {
                (bytes, frames, dropped_tail_bytes)
            }
            Repair::NoAudio => panic!("read as no audio"),
            Repair::Unreadable(why) => panic!("unreadable: {why}"),
        }
    }

    #[test]
    fn a_finished_file_is_left_alone() {
        assert!(!lacks_moov(FINISHED));
        assert!(!lacks_moov(b"RIFF\0\0\0\0WAVEfmt "));
        assert!(!lacks_moov(&[]));
    }

    #[test]
    fn the_unfinished_shape_is_detected_and_cannot_be_read() {
        let broken = unfinished();
        assert!(lacks_moov(&broken));
        assert!(packets(&broken).is_err(), "the file should not open before the repair");
    }

    /// The repair has the same frames, byte for byte, as the file the writer
    /// would have finished, so it plays for the same length.
    #[test]
    fn the_repaired_file_has_the_frames_of_the_finished_one() {
        let want = packets(FINISHED).unwrap();
        assert!(want.len() > 50, "the fixture holds {} frames", want.len());

        let (fixed, frames, dropped) = repaired(&unfinished());
        assert!(!lacks_moov(&fixed));
        let got = packets(&fixed).unwrap();
        assert_eq!(frames, want.len());
        assert_eq!(dropped, 0);
        assert_eq!(got, want);
    }

    /// The speech check decodes the repaired file to the samples the finished
    /// file gives.
    #[test]
    fn the_repaired_file_decodes_to_the_same_duration() {
        let (fixed, frames, _) = repaired(&unfinished());
        let want = crate::vad::decode_m4a_16k_mono(FINISHED).unwrap();
        let got = crate::vad::decode_m4a_16k_mono(&fixed).unwrap();
        assert_eq!(got.len(), frames * SAMPLES_PER_FRAME as usize);
        // The finished file's index trims the encoder's lead-in, which the
        // repair keeps: at most three frames of difference.
        let diff = got.len().abs_diff(want.len());
        assert!(diff <= 3 * SAMPLES_PER_FRAME as usize, "{} against {}", got.len(), want.len());
        assert!(got.iter().any(|s| s.abs() > 0.05), "the decoded audio is not silence");
    }

    /// A file read mid-write ends partway through a frame. The whole frames
    /// before it are kept.
    #[test]
    fn a_frame_cut_short_at_the_end_is_dropped() {
        let want = packets(FINISHED).unwrap();
        let last = want.last().unwrap().len();
        let mut broken = unfinished();
        broken.truncate(broken.len() - last / 2);

        let (fixed, frames, dropped) = repaired(&broken);
        assert_eq!(frames, want.len() - 1);
        assert_eq!(dropped, last - last / 2);
        assert_eq!(packets(&fixed).unwrap(), want[..want.len() - 1]);
    }

    #[test]
    fn a_header_with_no_frames_has_no_audio() {
        let mut header_only = unfinished();
        header_only.truncate(AUDIO_START);
        assert!(lacks_moov(&header_only));
        assert!(matches!(repair(&header_only), Repair::NoAudio));

        // The writer's first flush is `ftyp` alone.
        assert!(matches!(repair(&header_only[..28]), Repair::NoAudio));

        // Space the file system handed out and the writer never filled.
        header_only.resize(AUDIO_START + 4096, 0);
        assert!(matches!(repair(&header_only), Repair::NoAudio));
    }

    /// Bytes that are not this recorder's frames leave the file untouched,
    /// instead of being written back as a few frames or as silence.
    #[test]
    fn bytes_that_are_not_frames_are_not_rewritten() {
        let mut broken = unfinished();
        let cut = AUDIO_START + (broken.len() - AUDIO_START) / 2;
        for (i, b) in broken[cut..].iter_mut().enumerate() {
            *b = (i as u8).wrapping_mul(37) | 1;
        }
        assert!(matches!(repair(&broken), Repair::Unreadable(_)));
    }
}

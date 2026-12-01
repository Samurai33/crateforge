//! MP3 encoder detection (SYNC-17): the Xing/Info header of the first MPEG frame carries the
//! LAME (or other encoder) version string, which decides the decoder-delay cue offset. The file
//! is hostile input: at most [`WINDOW`] bytes after the `ID3v2` tag are read, nothing panics.

use std::io::{Read, Seek, SeekFrom};

/// Bytes searched for the first frame sync after the `ID3v2` tag.
const WINDOW: usize = 64 * 1024;
/// Bytes of the first frame inspected for the Xing/Info marker.
const FRAME_SCAN: usize = 200;
/// The LAME version string starts this far from the start of the Xing/Info marker.
const LAME_OFFSET: usize = 120;
const LAME_LEN: usize = 9;
/// An `ID3v2` tag larger than this is not skipped (cover art rarely exceeds a few MiB).
const MAX_ID3: u64 = 64 * 1024 * 1024;

/// Encoder string of an MP3 stream: the LAME-style version (`"LAME3.100"`), `"Xing"` when only a
/// Xing/Info header exists, `None` otherwise (also on any read problem).
pub fn read_mp3_encoder<R: Read + Seek>(r: &mut R) -> Option<String> {
    let mut head = [0u8; 10];
    r.seek(SeekFrom::Start(0)).ok()?;
    r.read_exact(&mut head).ok()?;
    let start = if &head[..3] == b"ID3" {
        let size = head[6..10].iter().try_fold(0u64, |acc, &b| {
            (b < 0x80).then(|| (acc << 7) | u64::from(b))
        })?;
        let footer = if head[5] & 0x10 != 0 { 10 } else { 0 };
        let total = 10 + size + footer;
        if total > MAX_ID3 {
            return None;
        }
        total
    } else {
        0
    };
    r.seek(SeekFrom::Start(start)).ok()?;
    let mut buf = Vec::with_capacity(WINDOW + FRAME_SCAN);
    r.take((WINDOW + FRAME_SCAN) as u64)
        .read_to_end(&mut buf)
        .ok()?;
    parse_window(&buf)
}

fn is_frame_header(h: &[u8]) -> bool {
    h.len() >= 4
        && h[0] == 0xFF
        && h[1] & 0xE0 == 0xE0
        && (h[1] >> 3) & 3 != 1 // reserved MPEG version
        && (h[1] >> 1) & 3 != 0 // reserved layer
        && h[2] >> 4 != 0xF // bad bitrate
        && (h[2] >> 2) & 3 != 3 // reserved sample rate
}

fn parse_window(buf: &[u8]) -> Option<String> {
    let limit = buf.len().min(WINDOW);
    let pos = (0..limit).find(|&i| buf.get(i..).is_some_and(is_frame_header))?;
    let frame = buf.get(pos + 4..)?;
    let frame = &frame[..frame.len().min(FRAME_SCAN)];
    let tag = frame
        .windows(4)
        .position(|w| w == b"Xing" || w == b"Info")?;
    let lame = frame.get(tag + LAME_OFFSET..tag + LAME_OFFSET + LAME_LEN);
    // The extension may extend past the scanned span; fall back to the full buffer.
    let lame = lame.or_else(|| {
        let from = pos + 4 + tag + LAME_OFFSET;
        buf.get(from..from + LAME_LEN)
    });
    let text = lame.and_then(|b| {
        let s: String = b.iter().map(|&c| char::from(c)).collect();
        let s = s
            .trim_matches(|c: char| c == '\0' || c.is_whitespace())
            .to_owned();
        (s.len() >= 4 && s.bytes().all(|c| (0x20..0x7F).contains(&c))).then_some(s)
    });
    Some(text.unwrap_or_else(|| "Xing".to_owned()))
}

#[cfg(test)]
mod tests {
    use std::io::Cursor;

    use super::*;

    fn frame(marker: &[u8], lame: Option<&[u8]>) -> Vec<u8> {
        let mut f = vec![0xFF, 0xFB, 0x90, 0x00];
        f.extend_from_slice(&[0u8; 32]);
        f.extend_from_slice(marker);
        f.resize(f.len() + 116, 0);
        if let Some(l) = lame {
            f.extend_from_slice(l);
        }
        f.resize(f.len() + 200, 0);
        f
    }

    fn id3(len: u8) -> Vec<u8> {
        let mut v = b"ID3\x03\x00\x00".to_vec();
        v.extend_from_slice(&[0, 0, 0, len & 0x7F]);
        v.resize(10 + usize::from(len & 0x7F), 0);
        v
    }

    fn run(bytes: Vec<u8>) -> Option<String> {
        read_mp3_encoder(&mut Cursor::new(bytes))
    }

    #[test]
    fn table() {
        let mut a = id3(100);
        a.extend(frame(b"Xing", Some(b"LAME3.100")));
        assert_eq!(run(a).as_deref(), Some("LAME3.100"));
        assert_eq!(
            run(frame(b"Info", Some(b"Lavc58.13"))).as_deref(),
            Some("Lavc58.13")
        );
        assert_eq!(
            run(frame(b"Info", Some(&[0x01; 9]))).as_deref(),
            Some("Xing")
        );
        assert_eq!(run(frame(b"", None)), None);
        assert_eq!(run(vec![0x55; 5000]), None);
        assert_eq!(run(Vec::new()), None);
        assert_eq!(run(b"ID3\x03\x00\x00\xFF\xFF\xFF\xFF".to_vec()), None);
        let mut cut = frame(b"Xing", Some(b"LAME3.100"));
        cut.truncate(60);
        assert_eq!(run(cut).as_deref(), Some("Xing"));
    }
}

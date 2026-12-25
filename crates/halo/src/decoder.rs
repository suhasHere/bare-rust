//! The streaming frame decoder (§3.6).

use core::fmt;

use crate::crc::crc32;
use crate::frame::{Frame, Header};
use crate::{CHECKSUM_LEN, HEADER_LEN, MAX_FRAME, MAX_VALUE, SYNC, VERSION};

/// Why bytes were discarded instead of returned as a frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RxError {
    /// Length was above 1024. Detected from the header, before any Value
    /// byte is read.
    BadLength(Header),
    /// The Checksum did not match.
    BadChecksum(Header),
    /// The frame was intact but has a different Version (§3.3). The Net chip
    /// answers it with an `Error` carrying `ErrorCode::VERSION_MISMATCH`; the
    /// UI discards it.
    VersionMismatch(Header),
}

impl fmt::Display for RxError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            RxError::BadLength(h) => write!(f, "length {} over {}", h.len, MAX_VALUE),
            RxError::BadChecksum(h) => write!(f, "bad checksum on {:?}", h.ty),
            RxError::VersionMismatch(h) => write!(f, "version {} on {:?}", h.version, h.ty),
        }
    }
}

/// Counters of what the decoder has seen, for diagnostics. They saturate
/// instead of wrapping.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Stats {
    /// Frames returned.
    pub frames: u32,
    /// Frames discarded for a bad Checksum.
    pub bad_checksum: u32,
    /// Frames discarded for a Length over 1024.
    pub bad_length: u32,
    /// Frames with a different Version.
    pub version_mismatch: u32,
    /// Bytes skipped while looking for a Sync Word.
    pub skipped: u32,
}

/// Turns a byte stream into frames (§3.6).
///
/// Bytes can be fed in chunks of any size: one byte from an interrupt or a
/// whole DMA buffer give the same frames. Each byte is copied once, into the
/// frame buffer; a returned [`Frame`] borrows that buffer.
///
/// Corrupt input is never fatal. A frame with a bad Length or Checksum is
/// discarded and scanning resumes just after its first Sync Word byte, so a
/// real frame that started inside the discarded one is still found (§3.6
/// step 6).
pub struct Decoder {
    buf: [u8; MAX_FRAME],
    /// Bytes in `buf`. They always start with all or part of the Sync Word.
    filled: usize,
    /// `buf` holds a frame that was returned; drop it on the next call.
    returned: bool,
    stats: Stats,
}

// The decoder must stay small enough to live in a task's static data.
const _: () = assert!(size_of::<Decoder>() <= 1088);

impl Decoder {
    /// An empty decoder. `const`, so it can be placed in a `static`.
    pub const fn new() -> Self {
        Decoder {
            buf: [0; MAX_FRAME],
            filled: 0,
            returned: false,
            stats: Stats {
                frames: 0,
                bad_checksum: 0,
                bad_length: 0,
                version_mismatch: 0,
                skipped: 0,
            },
        }
    }

    /// Consumes bytes from the front of `input` until a frame is complete, a
    /// frame is discarded, or `input` runs out, and moves `input` past what
    /// it consumed. Returns `None` when more bytes are needed.
    ///
    /// Call it in a loop until it returns `None`:
    ///
    /// ```
    /// # let mut decoder = halo::Decoder::new();
    /// # let bytes: &[u8] = &[];
    /// let mut input = bytes;
    /// while let Some(result) = decoder.feed(&mut input) {
    ///     // handle the frame or the error
    /// }
    /// ```
    pub fn feed<'s>(&'s mut self, input: &mut &[u8]) -> Option<Result<Frame<'s>, RxError>> {
        if self.returned {
            self.returned = false;
            self.filled = 0;
        }
        loop {
            // A discard can leave a whole frame in the buffer, so check what
            // is buffered before taking more input.
            match self.check() {
                Check::Need(n) => {
                    if input.is_empty() {
                        return None;
                    }
                    self.take(input, n);
                }
                Check::Frame(header) => {
                    self.returned = true;
                    self.stats.frames = self.stats.frames.saturating_add(1);
                    let end = HEADER_LEN + usize::from(header.len);
                    let value = self.buf.get(HEADER_LEN..end).unwrap_or_default();
                    return Some(Ok(Frame { header, value }));
                }
                Check::Error(error) => return Some(Err(error)),
            }
        }
    }

    /// Drops any partial frame. Call this when no byte has arrived for the
    /// inter-byte timeout (§3.6); the decoder does not know the time.
    pub fn reset(&mut self) {
        self.filled = 0;
        self.returned = false;
    }

    /// The counters.
    pub const fn stats(&self) -> &Stats {
        &self.stats
    }

    /// Looks at the buffered bytes: either a frame is complete, a frame must
    /// be discarded, or this many more bytes (at least 1) are needed.
    fn check(&mut self) -> Check {
        if self.filled < HEADER_LEN {
            // still in the Sync Word or the header
            return Check::Need(HEADER_LEN - self.filled);
        }
        let header = self.header();
        let value_len = usize::from(header.len);
        if value_len > MAX_VALUE {
            self.stats.bad_length = self.stats.bad_length.saturating_add(1);
            self.discard();
            return Check::Error(RxError::BadLength(header));
        }
        let frame_len = HEADER_LEN + value_len + CHECKSUM_LEN;
        if self.filled < frame_len {
            return Check::Need(frame_len - self.filled);
        }
        let end = HEADER_LEN + value_len;
        let (Some(covered), Some(&[c0, c1, c2, c3])) =
            (self.buf.get(SYNC.len()..end), self.buf.get(end..frame_len))
        else {
            // unreachable: frame_len is at most MAX_FRAME
            self.filled = 0;
            return Check::Need(HEADER_LEN);
        };
        if crc32(covered) != u32::from_be_bytes([c0, c1, c2, c3]) {
            self.stats.bad_checksum = self.stats.bad_checksum.saturating_add(1);
            self.discard();
            return Check::Error(RxError::BadChecksum(header));
        }
        if header.version != VERSION {
            // A whole, intact frame: consume it rather than resync inside it.
            self.stats.version_mismatch = self.stats.version_mismatch.saturating_add(1);
            self.filled = 0;
            return Check::Error(RxError::VersionMismatch(header));
        }
        Check::Frame(header)
    }

    fn header(&self) -> Header {
        match self.buf.first_chunk() {
            Some(bytes) => Header::parse(bytes),
            None => Header::parse(&[0; HEADER_LEN]), // unreachable: buf is MAX_FRAME long
        }
    }

    /// Takes up to `want` bytes from `input`. While looking for the Sync
    /// Word it takes the bytes one at a time, skipping noise.
    fn take(&mut self, input: &mut &[u8], want: usize) {
        if self.filled < SYNC.len() {
            self.hunt(input);
            return;
        }
        let n = want.min(input.len());
        let (bytes, rest) = input.split_at(n);
        if let Some(dst) = self.buf.get_mut(self.filled..self.filled + n) {
            dst.copy_from_slice(bytes);
            self.filled += n;
        }
        *input = rest;
    }

    /// Matches the Sync Word one byte at a time. "HALO" has no proper prefix
    /// that is also a suffix, so after a mismatch the match restarts at 1 if
    /// the byte is 'H', else at 0, with no backtracking.
    fn hunt(&mut self, input: &mut &[u8]) {
        while let Some((&byte, rest)) = input.split_first() {
            *input = rest;
            if SYNC.get(self.filled) == Some(&byte) {
                self.set(self.filled, byte);
                self.filled += 1;
                if self.filled == SYNC.len() {
                    return;
                }
            } else {
                self.skip(self.filled);
                self.filled = 0;
                if Some(&byte) == SYNC.first() {
                    self.set(0, byte);
                    self.filled = 1;
                } else {
                    self.skip(1);
                }
            }
        }
    }

    fn skip(&mut self, n: usize) {
        let n = u32::try_from(n).unwrap_or(u32::MAX);
        self.stats.skipped = self.stats.skipped.saturating_add(n);
    }

    fn set(&mut self, index: usize, byte: u8) {
        if let Some(slot) = self.buf.get_mut(index) {
            *slot = byte;
        }
    }

    /// Discards the buffered frame and resumes the search for a Sync Word
    /// just after its first byte (§3.6 step 6). The bytes are already in the
    /// buffer, so the next full or partial Sync Word in them is moved to the
    /// front, once. Each discard removes at least one byte, so the work per
    /// input byte is bounded.
    fn discard(&mut self) {
        let buffered = self.buf.get(..self.filled).unwrap_or_default();
        let start = (1..buffered.len())
            .find(|&i| {
                let tail = buffered.get(i..).unwrap_or_default();
                let n = tail.len().min(SYNC.len());
                tail.get(..n) == SYNC.get(..n)
            })
            .unwrap_or(buffered.len());
        self.skip(start);
        self.buf.copy_within(start..self.filled, 0);
        self.filled -= start;
    }
}

impl Default for Decoder {
    fn default() -> Self {
        Decoder::new()
    }
}

enum Check {
    Need(usize),
    Frame(Header),
    Error(RxError),
}

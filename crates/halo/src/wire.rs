//! Bounds-checked big-endian cursors over a Value, and the errors they return.
//!
//! Every integer is read and written byte by byte, so nothing depends on
//! alignment: the Cortex-M0 and the ESP32 fault on unaligned loads.

use core::fmt;

use crate::types::Tid;

/// Why a Value could not be decoded into a message.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DecodeError {
    /// Value ends before all the message's fields (§4).
    Short,
    /// A TID field is 0, which means "no track" (§4.1).
    ZeroTid,
    /// A Track Namespace or Full Track Name has 0 or more than 32 fields,
    /// or a Full Track Name is over 1018 bytes (§4.1).
    BadTrackName,
}

/// Why a message could not be encoded.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EncodeError {
    /// The message needs more than 1024 bytes of Value (§3.2), or a Full
    /// Track Name more than 1018 (§4.1).
    TooLong,
    /// A Track Namespace or Full Track Name has 0 or more than 32 fields
    /// (§4.1).
    BadTrackName,
    /// The output buffer is too small.
    NoSpace,
}

impl fmt::Display for DecodeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            DecodeError::Short => "value too short",
            DecodeError::ZeroTid => "TID is 0",
            DecodeError::BadTrackName => "bad track namespace or name",
        })
    }
}

impl fmt::Display for EncodeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            EncodeError::TooLong => "value over 1024 bytes",
            EncodeError::BadTrackName => "bad namespace field count",
            EncodeError::NoSpace => "buffer too small",
        })
    }
}

/// Reads fields from the front of a Value. Each read either returns the whole
/// field and moves past it, or fails and leaves the reader unchanged.
#[derive(Clone, Copy, Debug)]
pub struct Reader<'a> {
    rest: &'a [u8],
}

impl<'a> Reader<'a> {
    /// A reader over `value`.
    pub const fn new(value: &'a [u8]) -> Self {
        Reader { rest: value }
    }

    /// The next `n` bytes, borrowed from the input.
    pub fn take(&mut self, n: usize) -> Result<&'a [u8], DecodeError> {
        let (field, rest) = self.rest.split_at_checked(n).ok_or(DecodeError::Short)?;
        self.rest = rest;
        Ok(field)
    }

    fn array<const N: usize>(&mut self) -> Result<[u8; N], DecodeError> {
        let (field, rest) = self.rest.split_first_chunk().ok_or(DecodeError::Short)?;
        self.rest = rest;
        Ok(*field)
    }

    /// A `u8`.
    pub fn u8(&mut self) -> Result<u8, DecodeError> {
        self.array().map(u8::from_be_bytes)
    }

    /// An `i8`.
    pub fn i8(&mut self) -> Result<i8, DecodeError> {
        self.array().map(i8::from_be_bytes)
    }

    /// A big-endian `u16`.
    pub fn u16(&mut self) -> Result<u16, DecodeError> {
        self.array().map(u16::from_be_bytes)
    }

    /// A big-endian `u32`.
    pub fn u32(&mut self) -> Result<u32, DecodeError> {
        self.array().map(u32::from_be_bytes)
    }

    /// A big-endian `u64`.
    pub fn u64(&mut self) -> Result<u64, DecodeError> {
        self.array().map(u64::from_be_bytes)
    }

    /// A `Bytes` or `String` field: a 16-bit length, then that many bytes
    /// (§4.1). Strings are returned unchecked; use `core::str::from_utf8`
    /// when the text is needed.
    pub fn bytes(&mut self) -> Result<&'a [u8], DecodeError> {
        let mut peek = *self;
        let len = peek.u16()?;
        let field = peek.take(usize::from(len))?;
        *self = peek;
        Ok(field)
    }

    /// A TID, which must not be 0.
    pub fn tid(&mut self) -> Result<Tid, DecodeError> {
        let mut peek = *self;
        let tid = Tid::new(peek.u16()?).ok_or(DecodeError::ZeroTid)?;
        *self = peek;
        Ok(tid)
    }

    /// Everything not read yet, for a field that fills the rest of Value.
    pub const fn rest(self) -> &'a [u8] {
        self.rest
    }
}

/// Writes fields into an output buffer, from the front.
#[derive(Debug)]
pub struct Writer<'a> {
    rest: &'a mut [u8],
}

impl<'a> Writer<'a> {
    /// A writer that fills `buf`.
    pub const fn new(buf: &'a mut [u8]) -> Self {
        Writer { rest: buf }
    }

    /// Copies `data` into the buffer. Writes nothing if it does not fit.
    pub fn put(&mut self, data: &[u8]) -> Result<(), EncodeError> {
        if data.len() > self.rest.len() {
            return Err(EncodeError::NoSpace);
        }
        let rest = core::mem::take(&mut self.rest);
        let Some((field, rest)) = rest.split_at_mut_checked(data.len()) else {
            return Err(EncodeError::NoSpace);
        };
        field.copy_from_slice(data);
        self.rest = rest;
        Ok(())
    }

    /// A `u8`.
    pub fn u8(&mut self, v: u8) -> Result<(), EncodeError> {
        self.put(&[v])
    }

    /// An `i8`.
    pub fn i8(&mut self, v: i8) -> Result<(), EncodeError> {
        self.put(&v.to_be_bytes())
    }

    /// A big-endian `u16`.
    pub fn u16(&mut self, v: u16) -> Result<(), EncodeError> {
        self.put(&v.to_be_bytes())
    }

    /// A big-endian `u32`.
    pub fn u32(&mut self, v: u32) -> Result<(), EncodeError> {
        self.put(&v.to_be_bytes())
    }

    /// A big-endian `u64`.
    pub fn u64(&mut self, v: u64) -> Result<(), EncodeError> {
        self.put(&v.to_be_bytes())
    }

    /// A `Bytes` or `String` field: a 16-bit length, then the bytes.
    pub fn bytes(&mut self, data: &[u8]) -> Result<(), EncodeError> {
        let len = u16::try_from(data.len()).map_err(|_| EncodeError::TooLong)?;
        self.u16(len)?;
        self.put(data)
    }

    /// A TID.
    pub fn tid(&mut self, tid: Tid) -> Result<(), EncodeError> {
        self.u16(tid.get())
    }

    /// The bytes not written yet.
    pub fn remaining(&self) -> usize {
        self.rest.len()
    }
}

/// The encoded size of a `Bytes` field holding `data`.
pub(crate) const fn bytes_len(data: &[u8]) -> usize {
    2 + data.len()
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn reads_big_endian_fields_in_order() {
        let mut r = Reader::new(&[
            0x01, 0xFF, 0x12, 0x34, 0, 0, 0, 5, 0, 0, 0, 0, 0, 0, 0, 9, 0, 2, b'h', b'i', 7,
        ]);
        assert_eq!(r.u8(), Ok(1));
        assert_eq!(r.i8(), Ok(-1));
        assert_eq!(r.u16(), Ok(0x1234));
        assert_eq!(r.u32(), Ok(5));
        assert_eq!(r.u64(), Ok(9));
        assert_eq!(r.bytes(), Ok(&b"hi"[..]));
        assert_eq!(r.rest(), &[7]);
    }

    #[test]
    fn failed_reads_change_nothing() {
        let mut r = Reader::new(&[0, 5, b'a', b'b']);
        assert_eq!(r.bytes(), Err(DecodeError::Short));
        assert_eq!(r.u64(), Err(DecodeError::Short));
        assert_eq!(r.take(5), Err(DecodeError::Short));
        assert_eq!(r.rest(), &[0, 5, b'a', b'b']);

        let mut r = Reader::new(&[0, 0, 1]);
        assert_eq!(r.tid(), Err(DecodeError::ZeroTid));
        assert_eq!(r.rest(), &[0, 0, 1]);
    }

    #[test]
    fn writes_big_endian_fields_and_stops_at_the_end() {
        let mut buf = [0; 9];
        let mut w = Writer::new(&mut buf);
        w.u16(0x1234).unwrap();
        w.bytes(b"abc").unwrap();
        w.i8(-2).unwrap();
        assert_eq!(w.remaining(), 1);
        assert_eq!(w.u16(1), Err(EncodeError::NoSpace));
        w.u8(9).unwrap();
        assert_eq!(buf, [0x12, 0x34, 0, 3, b'a', b'b', b'c', 0xFE, 9]);
    }
}

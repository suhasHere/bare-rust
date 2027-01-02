//! Frames: the header, a decoded frame, and encoding a message into a frame
//! (§3.2).

use crate::crc::{Crc32, crc32};
use crate::message::Message;
use crate::types::{ErrorCode, RequestId, Type};
use crate::wire::{DecodeError, EncodeError, Writer};
use crate::{CHECKSUM_LEN, HEADER_LEN, MAX_FRAME, MAX_VALUE, SYNC, VERSION};

/// The fields of a frame header after the Sync Word (§3.2).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Header {
    /// The sender's protocol version.
    pub version: u8,
    /// The message Type.
    pub ty: Type,
    /// Ties a response to its request.
    pub id: RequestId,
    /// Length of Value in bytes.
    pub len: u16,
}

impl Header {
    /// Reads the header from the first 12 bytes of a frame.
    pub(crate) fn parse(bytes: &[u8; HEADER_LEN]) -> Header {
        let [_, _, _, _, version, _reserved, t0, t1, i0, i1, l0, l1] = *bytes;
        Header {
            version,
            ty: Type(u16::from_be_bytes([t0, t1])),
            id: RequestId(u16::from_be_bytes([i0, i1])),
            len: u16::from_be_bytes([l0, l1]),
        }
    }
}

/// A frame that passed its Checksum and Version checks. `value` borrows the
/// decoder's buffer, so the frame must be used before the decoder is fed
/// again; the borrow checker enforces this.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Frame<'a> {
    /// The header.
    pub header: Header,
    /// The Value bytes.
    pub value: &'a [u8],
}

impl<'a> Frame<'a> {
    /// Decodes the Value into a message. The message borrows from the frame.
    pub fn message(&self) -> Result<Message<'a>, DecodeError> {
        Message::decode(self.header.ty, self.value)
    }
}

/// Encodes `msg` as a complete frame in `buf` and returns the frame's bytes,
/// ready for the UART.
///
/// Every byte is written once, in order: the header, the Value straight from
/// the message's fields, then the Checksum. Nothing is written if the message
/// does not fit in 1024 bytes of Value.
pub fn encode_frame<'b>(
    buf: &'b mut [u8; MAX_FRAME],
    id: RequestId,
    msg: &Message<'_>,
) -> Result<&'b [u8], EncodeError> {
    let len = msg.encoded_len();
    if len > MAX_VALUE {
        return Err(EncodeError::TooLong);
    }
    let frame_len = HEADER_LEN + len + CHECKSUM_LEN;
    let frame = buf.get_mut(..frame_len).ok_or(EncodeError::TooLong)?;
    let (header, rest) = frame.split_at_mut(HEADER_LEN);

    let mut w = Writer::new(header);
    w.put(&SYNC)?;
    w.u8(VERSION)?;
    w.u8(0)?; // Reserved
    w.u16(msg.ty().0)?;
    w.u16(id.0)?;
    w.u16(len as u16)?; // at most MAX_VALUE

    let mut w = Writer::new(rest.get_mut(..len).ok_or(EncodeError::NoSpace)?);
    msg.encode(&mut w)?;
    if w.remaining() != 0 {
        // encoded_len and encode disagree: a bug in this crate
        return Err(EncodeError::NoSpace);
    }

    // CRC over everything after the Sync Word: header fields and Value
    let (covered, checksum) = frame.split_at_mut(HEADER_LEN + len);
    let crc = crc32(covered.get(SYNC.len()..).unwrap_or_default());
    Writer::new(checksum).u32(crc)?;
    Ok(frame)
}

/// Encodes an `Error` response to the request with header `request` (§3.4).
/// The Request ID is taken from the request, so it cannot be forgotten. Use
/// [`ErrorCode::VERSION_MISMATCH`] for a request whose Version differs.
pub fn encode_error<'b>(
    buf: &'b mut [u8; MAX_FRAME],
    request: &Header,
    code: ErrorCode,
    reason: &[u8],
) -> Result<&'b [u8], EncodeError> {
    let msg = Message::Error {
        request: request.ty,
        code,
        reason,
    };
    encode_frame(buf, request.id, &msg)
}

/// Writes a frame with no buffer at all: the header, each piece of Value in
/// turn, then the Checksum, handing each to `out` as it goes. For a link
/// where bytes go straight to a UART, such as the console. The CRC is worked
/// out along the way, so nothing is copied.
///
/// Nothing is written if the pieces add up to more than 1024 bytes.
pub fn write_frame(
    ty: Type,
    id: RequestId,
    value: &[&[u8]],
    out: &mut dyn FnMut(&[u8]),
) -> Result<(), EncodeError> {
    let len = value.iter().map(|piece| piece.len()).sum::<usize>();
    let len = u16::try_from(len)
        .ok()
        .filter(|&len| usize::from(len) <= MAX_VALUE)
        .ok_or(EncodeError::TooLong)?;
    let [t0, t1] = ty.0.to_be_bytes();
    let [i0, i1] = id.0.to_be_bytes();
    let [l0, l1] = len.to_be_bytes();
    let header = [VERSION, 0, t0, t1, i0, i1, l0, l1];

    let mut crc = Crc32::new();
    out(&SYNC);
    for piece in core::iter::once(&header[..]).chain(value.iter().copied()) {
        crc.update(piece);
        out(piece);
    }
    out(&crc.finish().to_be_bytes());
    Ok(())
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::indexing_slicing)]
mod tests {
    use super::*;
    use crate::types::Tid;

    #[test]
    fn write_frame_matches_encode_frame() {
        let mut buf = [0; MAX_FRAME];
        let tid = Tid::new(4).unwrap();
        let msg = Message::SendObj(crate::Object {
            tid,
            group: 1,
            object: 2,
            data: b"hi",
        });
        let expected = encode_frame(&mut buf, RequestId(0xFFFF), &msg).unwrap();

        // the same Value, in three pieces
        let value = &expected[HEADER_LEN..expected.len() - 4];
        let (a, rest) = value.split_at(1);
        let (b, c) = rest.split_at(10);
        let mut written = [0u8; 64];
        let mut n = 0;
        write_frame(msg.ty(), RequestId(0xFFFF), &[a, b, c], &mut |bytes| {
            written[n..n + bytes.len()].copy_from_slice(bytes);
            n += bytes.len();
        })
        .unwrap();
        assert_eq!(&written[..n], expected);
    }

    #[test]
    fn write_frame_refuses_oversize_values_before_writing() {
        let big = [0u8; MAX_VALUE];
        let mut wrote = false;
        let result = write_frame(Type::LOG, RequestId(0), &[&big, b"x"], &mut |_| {
            wrote = true
        });
        assert_eq!(result, Err(EncodeError::TooLong));
        assert!(!wrote);
    }
}

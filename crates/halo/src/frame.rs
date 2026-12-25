//! Frames: the header, a decoded frame, and encoding a message into a frame
//! (§3.2).

use crate::crc::crc32;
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

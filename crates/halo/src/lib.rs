//! # HALO
//!
//! HALO is the link protocol between the UI chip and the Net chip, defined in
//! `doc/halo-protocol.md` (cited below as §N). The UI ⇄ MGMT link uses the
//! same frames with its own messages, in [`mgmt`]. This crate encodes and decodes
//! HALO frames. It does not touch any hardware: the firmware moves the bytes,
//! and this crate turns them into messages and back.
//!
//! - `no_std`, no allocation, no `unsafe`, no dependencies.
//! - Decoding is zero-copy: a [`Message`] borrows its strings, track names and
//!   object data from the [`Decoder`]'s frame buffer.
//! - Encoding writes each byte once, straight into the caller's frame buffer.
//! - Bytes from the wire are untrusted. No input can make the decoder panic or
//!   read out of bounds.
//!
//! ## Receiving
//!
//! ```
//! use halo::{Decoder, Message};
//!
//! static PING: [u8; 16] = [
//!     0x48, 0x41, 0x4C, 0x4F, 0x01, 0x00, 0x00, 0x01, 0x00, 0x01, 0x00, 0x00,
//!     0x95, 0x2A, 0x9C, 0x70,
//! ];
//!
//! let mut decoder = Decoder::new();
//! let mut input = &PING[..]; // bytes from the UART, in chunks of any size
//! while let Some(result) = decoder.feed(&mut input) {
//!     match result {
//!         Ok(frame) => assert!(matches!(frame.message(), Ok(Message::Ping))),
//!         Err(error) => panic!("bad frame: {error}"),
//!     }
//! }
//! ```
//!
//! ## Sending
//!
//! ```
//! use halo::{Message, RequestId, Tid, encode_frame, MAX_FRAME};
//!
//! let mut buf = [0; MAX_FRAME];
//! let tid = Tid::new(3).unwrap();
//! let frame = encode_frame(&mut buf, RequestId(10), &Message::Subscribe(tid)).unwrap();
//! assert_eq!(frame.len(), 18); // ready for the UART
//! ```

#![no_std]
#![forbid(unsafe_code)]
#![deny(missing_docs)]
#![deny(
    clippy::panic,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing
)]

mod crc;
mod decoder;
mod frame;
mod message;
pub mod mgmt;
mod requester;
mod track;
mod types;
mod wire;

pub use crc::{Crc32, crc32};
pub use decoder::{Decoder, RxError, Stats};
pub use frame::{Frame, Header, encode_error, encode_frame, write_frame};
pub use message::{Mail, MailEvent, Message, Metric, MetricList, Object, RelayStats, Secret};
pub use requester::{MatchError, Requester, Timeout};
pub use track::{FullTrackName, Namespace, TrackNamespace};
pub use types::{ErrorCode, LinkEvent, LogLevel, Reason, RequestId, Status, TestMode, Tid, Type};
pub use wire::{DecodeError, EncodeError, Reader, Writer};

/// The protocol version this crate speaks (§3.3).
pub const VERSION: u8 = 1;

/// The Sync Word that starts every frame, the ASCII string "HALO" (§3.2).
pub const SYNC: [u8; 4] = *b"HALO";

/// Bytes before Value: Sync Word, Version, Reserved, Type, Request ID, Length.
pub const HEADER_LEN: usize = 12;

/// Bytes after Value: the CRC-32 Checksum.
pub const CHECKSUM_LEN: usize = 4;

/// The largest Value in any message (§3.2).
pub const MAX_VALUE: usize = 1024;

/// The largest frame: header, the largest Value, and the Checksum.
pub const MAX_FRAME: usize = HEADER_LEN + MAX_VALUE + CHECKSUM_LEN;

/// The largest Object Data in `SendObj` and `Obj`: Value minus the TID, Group
/// ID and Object ID (§4.3.8).
pub const MAX_OBJECT_DATA: usize = MAX_VALUE - 18;

/// The most namespace fields in a Track Namespace or Full Track Name (§4.1).
pub const MAX_NAMESPACE_FIELDS: usize = 32;

/// The largest encoded Full Track Name: what fits in a `TrackAvailable` mail
/// event after the 6-byte Mail header (§4.1, §5.3).
pub const MAX_FULL_TRACK_NAME: usize = MAX_VALUE - 6;

/// The most requests the UI may have outstanding at once (§3.8).
pub const MAX_OUTSTANDING: usize = 8;

//! The UI ⇄ MGMT link (§9): the same frames as the Net link, with its own
//! message set. Here the MGMT chip asks and the UI answers, and both sides
//! can send notifications, which get no response.
//!
//! Every message is a few fixed fields, optionally followed by one trailing
//! byte field (log text, an error reason). [`write`] streams the two straight
//! to the UART with no frame buffer.

use core::fmt;

use crate::frame::write_frame;
use crate::message::Secret;
use crate::types::{ErrorCode, LogLevel, RequestId, Type};
use crate::wire::{DecodeError, EncodeError, Reader, Writer};

/// Size of the SFrame key, an AES-128 key.
pub const SFRAME_KEY_LEN: usize = 16;

/// Size of the extra random value, part of the seed of the UI's random
/// number generator.
pub const EXTRA_RANDOM_LEN: usize = 16;

/// A message on the UI ⇄ MGMT link.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Message<'a> {
    /// Check that the other side answers.
    Ping,
    /// The answer to `Ping`.
    Pong,
    /// Read the hardware version from the UI's EEPROM.
    GetHwVersion,
    /// The hardware version.
    HwVersion(u16),
    /// Write the hardware version.
    SetHwVersion(u16),
    /// Hardware version written.
    SetHwVersionOk,
    /// Read the SFrame key.
    GetSframeKey,
    /// The SFrame key. Its `Debug` output is `***`.
    SframeKey(Key<'a>),
    /// Write the SFrame key.
    SetSframeKey(Key<'a>),
    /// SFrame key written.
    SetSframeKeyOk,
    /// Read the device ID.
    GetDeviceId,
    /// The device ID.
    DeviceId(u32),
    /// Write the device ID.
    SetDeviceId(u32),
    /// Device ID written.
    SetDeviceIdOk,
    /// Read the extra random value.
    GetExtraRandom,
    /// The extra random value. Its `Debug` output is `***`.
    ExtraRandom(Key<'a>),
    /// Write the extra random value.
    SetExtraRandom(Key<'a>),
    /// Extra random value written.
    SetExtraRandomOk,
    /// Notification from MGMT: battery charge, 0 to 100 percent.
    BatteryLevel(u8),
    /// Notification from MGMT: USB power connected or not.
    UsbPower(bool),
    /// Notification from the UI: one log line.
    Log {
        /// How important the line is.
        level: LogLevel,
        /// UTF-8 text.
        text: &'a [u8],
    },
    /// A request could not be carried out (§3.4).
    Error {
        /// The Type of the failed request.
        request: Type,
        /// Why it failed.
        code: ErrorCode,
        /// Optional UTF-8 text.
        reason: &'a [u8],
    },
    /// A Type this link does not know, with its raw Value.
    Unknown {
        /// The Type.
        ty: Type,
        /// The raw Value.
        value: &'a [u8],
    },
}

/// An SFrame key or extra random value, borrowed from the frame. Its `Debug`
/// output is `***`.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Key<'a>(pub &'a [u8; SFRAME_KEY_LEN]);

impl fmt::Debug for Key<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Debug::fmt(&Secret(self.0), f)
    }
}

/// The longest fixed part of any message: the key.
const HEAD_MAX: usize = SFRAME_KEY_LEN;

// Both secrets share `Key`
const _: () = assert!(EXTRA_RANDOM_LEN == SFRAME_KEY_LEN);

impl<'a> Message<'a> {
    /// Decodes the Value of a frame of Type `ty`.
    pub fn decode(ty: Type, value: &'a [u8]) -> Result<Self, DecodeError> {
        let mut r = Reader::new(value);
        Ok(match ty {
            Type::PING => Message::Ping,
            Type::PONG => Message::Pong,
            Type::GET_HW_VERSION => Message::GetHwVersion,
            Type::HW_VERSION => Message::HwVersion(r.u16()?),
            Type::SET_HW_VERSION => Message::SetHwVersion(r.u16()?),
            Type::SET_HW_VERSION_OK => Message::SetHwVersionOk,
            Type::GET_SFRAME_KEY => Message::GetSframeKey,
            Type::SFRAME_KEY => Message::SframeKey(key(&mut r)?),
            Type::SET_SFRAME_KEY => Message::SetSframeKey(key(&mut r)?),
            Type::SET_SFRAME_KEY_OK => Message::SetSframeKeyOk,
            Type::GET_DEVICE_ID => Message::GetDeviceId,
            Type::DEVICE_ID => Message::DeviceId(r.u32()?),
            Type::SET_DEVICE_ID => Message::SetDeviceId(r.u32()?),
            Type::SET_DEVICE_ID_OK => Message::SetDeviceIdOk,
            Type::GET_EXTRA_RANDOM => Message::GetExtraRandom,
            Type::EXTRA_RANDOM => Message::ExtraRandom(key(&mut r)?),
            Type::SET_EXTRA_RANDOM => Message::SetExtraRandom(key(&mut r)?),
            Type::SET_EXTRA_RANDOM_OK => Message::SetExtraRandomOk,
            Type::BATTERY_LEVEL => Message::BatteryLevel(r.u8()?),
            // other values are ignored (§9.3), like any notification it does
            // not know
            Type::USB_POWER => match r.u8()? {
                0 => Message::UsbPower(false),
                1 => Message::UsbPower(true),
                _ => Message::Unknown { ty, value },
            },
            Type::LOG => Message::Log {
                level: LogLevel(r.u8()?),
                text: r.rest(),
            },
            Type::ERROR => Message::Error {
                request: Type(r.u16()?),
                code: ErrorCode(r.u16()?),
                reason: r.rest(),
            },
            ty => Message::Unknown { ty, value },
        })
    }

    /// The message's Type.
    pub fn ty(&self) -> Type {
        match self {
            Message::Ping => Type::PING,
            Message::Pong => Type::PONG,
            Message::GetHwVersion => Type::GET_HW_VERSION,
            Message::HwVersion(_) => Type::HW_VERSION,
            Message::SetHwVersion(_) => Type::SET_HW_VERSION,
            Message::SetHwVersionOk => Type::SET_HW_VERSION_OK,
            Message::GetSframeKey => Type::GET_SFRAME_KEY,
            Message::SframeKey(_) => Type::SFRAME_KEY,
            Message::SetSframeKey(_) => Type::SET_SFRAME_KEY,
            Message::SetSframeKeyOk => Type::SET_SFRAME_KEY_OK,
            Message::GetDeviceId => Type::GET_DEVICE_ID,
            Message::DeviceId(_) => Type::DEVICE_ID,
            Message::SetDeviceId(_) => Type::SET_DEVICE_ID,
            Message::SetDeviceIdOk => Type::SET_DEVICE_ID_OK,
            Message::GetExtraRandom => Type::GET_EXTRA_RANDOM,
            Message::ExtraRandom(_) => Type::EXTRA_RANDOM,
            Message::SetExtraRandom(_) => Type::SET_EXTRA_RANDOM,
            Message::SetExtraRandomOk => Type::SET_EXTRA_RANDOM_OK,
            Message::BatteryLevel(_) => Type::BATTERY_LEVEL,
            Message::UsbPower(_) => Type::USB_POWER,
            Message::Log { .. } => Type::LOG,
            Message::Error { .. } => Type::ERROR,
            Message::Unknown { ty, .. } => *ty,
        }
    }

    /// Writes the fixed fields into `head` and returns them with the
    /// trailing byte field, so together they are the Value.
    fn parts<'h>(&self, head: &'h mut [u8; HEAD_MAX]) -> Result<(&'h [u8], &'a [u8]), EncodeError> {
        let mut w = Writer::new(head);
        let tail: &'a [u8] = match *self {
            Message::Ping
            | Message::Pong
            | Message::GetHwVersion
            | Message::SetHwVersionOk
            | Message::GetSframeKey
            | Message::SetSframeKeyOk
            | Message::GetDeviceId
            | Message::SetDeviceIdOk
            | Message::GetExtraRandom
            | Message::SetExtraRandomOk => &[],
            Message::HwVersion(v) | Message::SetHwVersion(v) => {
                w.u16(v)?;
                &[]
            }
            Message::SframeKey(key)
            | Message::SetSframeKey(key)
            | Message::ExtraRandom(key)
            | Message::SetExtraRandom(key) => key.0,
            Message::DeviceId(id) | Message::SetDeviceId(id) => {
                w.u32(id)?;
                &[]
            }
            Message::BatteryLevel(percent) => {
                w.u8(percent)?;
                &[]
            }
            Message::UsbPower(on) => {
                w.u8(u8::from(on))?;
                &[]
            }
            Message::Log { level, text } => {
                w.u8(level.0)?;
                text
            }
            Message::Error {
                request,
                code,
                reason,
            } => {
                w.u16(request.0)?;
                w.u16(code.0)?;
                reason
            }
            Message::Unknown { value, .. } => value,
        };
        let used = HEAD_MAX - w.remaining();
        let head: &'h [u8] = head;
        Ok((head.get(..used).unwrap_or_default(), tail))
    }
}

fn key<'a>(r: &mut Reader<'a>) -> Result<Key<'a>, DecodeError> {
    let bytes = r.take(SFRAME_KEY_LEN)?;
    bytes.try_into().map(Key).map_err(|_| DecodeError::Short)
}

/// Writes `msg` as a frame to `out`, a piece at a time, with no frame
/// buffer. Use the request's ID for a response, and `RequestId(0)` for a
/// notification.
pub fn write(
    id: RequestId,
    msg: &Message<'_>,
    out: &mut dyn FnMut(&[u8]),
) -> Result<(), EncodeError> {
    let mut head = [0; HEAD_MAX];
    let (head, tail) = msg.parts(&mut head)?;
    write_frame(msg.ty(), id, &[head, tail], out)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::indexing_slicing, clippy::panic)]
mod tests {
    extern crate std;
    use super::*;
    use crate::Decoder;
    use std::vec::Vec;

    fn round_trip(id: u16, msg: Message) -> Vec<u8> {
        let mut bytes = Vec::new();
        write(RequestId(id), &msg, &mut |b| bytes.extend_from_slice(b)).unwrap();
        let mut decoder = Decoder::new();
        let mut input = &bytes[..];
        let frame = decoder.feed(&mut input).unwrap().unwrap();
        assert_eq!(frame.header.id, RequestId(id));
        assert_eq!(Message::decode(frame.header.ty, frame.value), Ok(msg));
        bytes
    }

    #[test]
    fn every_message_round_trips() {
        let key = [7; SFRAME_KEY_LEN];
        for msg in [
            Message::Ping,
            Message::Pong,
            Message::GetHwVersion,
            Message::HwVersion(19),
            Message::SetHwVersion(0xFFFF),
            Message::SetHwVersionOk,
            Message::GetSframeKey,
            Message::SframeKey(Key(&key)),
            Message::SetSframeKey(Key(&key)),
            Message::SetSframeKeyOk,
            Message::GetDeviceId,
            Message::DeviceId(0xDEAD_BEEF),
            Message::SetDeviceId(1),
            Message::SetDeviceIdOk,
            Message::GetExtraRandom,
            Message::ExtraRandom(Key(&key)),
            Message::SetExtraRandom(Key(&key)),
            Message::SetExtraRandomOk,
            Message::BatteryLevel(100),
            Message::UsbPower(true),
            Message::UsbPower(false),
            Message::Log {
                level: LogLevel::WARN,
                text: b"low battery",
            },
            Message::Log {
                level: LogLevel::INFO,
                text: b"",
            },
            Message::Error {
                request: Type::SET_DEVICE_ID,
                code: ErrorCode::FAILED,
                reason: b"eeprom",
            },
            Message::Unknown {
                ty: Type(0x05AA),
                value: b"?",
            },
        ] {
            round_trip(3, msg);
        }
    }

    #[test]
    fn a_log_line_is_one_frame_with_no_buffer() {
        let line = b"INFO  Starting version v0.1";
        let bytes = round_trip(
            0,
            Message::Log {
                level: LogLevel::INFO,
                text: line,
            },
        );
        assert_eq!(bytes.len(), 16 + 1 + line.len());
        assert_eq!(&bytes[..4], b"HALO");
        assert_eq!(&bytes[6..8], &Type::LOG.0.to_be_bytes());
    }

    #[test]
    fn short_values_are_errors() {
        assert_eq!(
            Message::decode(Type::SET_SFRAME_KEY, &[1; 15]),
            Err(DecodeError::Short)
        );
        assert_eq!(
            Message::decode(Type::SET_EXTRA_RANDOM, &[1; 15]),
            Err(DecodeError::Short)
        );
        assert_eq!(
            Message::decode(Type::SET_DEVICE_ID, &[1, 2, 3]),
            Err(DecodeError::Short)
        );
        assert_eq!(
            Message::decode(Type::HW_VERSION, &[]),
            Err(DecodeError::Short)
        );
        assert_eq!(
            Message::decode(Type::BATTERY_LEVEL, &[]),
            Err(DecodeError::Short)
        );
    }

    #[test]
    fn usb_power_other_than_0_or_1_is_not_a_usb_power() {
        assert_eq!(
            Message::decode(Type::USB_POWER, &[1]),
            Ok(Message::UsbPower(true))
        );
        for value in [2, 0xFF] {
            assert_eq!(
                Message::decode(Type::USB_POWER, &[value]),
                Ok(Message::Unknown {
                    ty: Type::USB_POWER,
                    value: &[value]
                })
            );
        }
    }

    #[test]
    fn keys_never_show_in_debug_output() {
        let key = [0x42; SFRAME_KEY_LEN];
        let text = std::format!("{:?}", Message::SetSframeKey(Key(&key)));
        assert_eq!(text, "SetSframeKey(***)");
        let text = std::format!("{:?}", Message::ExtraRandom(Key(&key)));
        assert_eq!(text, "ExtraRandom(***)");
    }
}

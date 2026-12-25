//! The MgmtLink task: answers the MGMT CPU over HALO (`doc/halo-protocol.md`
//! §9) on USART1, which it shares with the console logs.
//!
//! The MGMT CPU asks for and sets the EEPROM values, and sends battery and
//! USB power notifications, which are passed on to the Status task.

use super::{Task, TaskData};
use crate::metrics::Metrics;
use crate::msg::Msg;
use crate::tasks::TaskInfo;
use hal::uart;
use halo::mgmt::{self, EXTRA_RANDOM_LEN, Key, Message, SFRAME_KEY_LEN};
use halo::{Decoder, ErrorCode, Header, RxError};
use nstd::{debug, error, info, warn};

/// The hardware versions that a `SetHwVersion` request can set
const VALID_VERSIONS: core::ops::RangeInclusive<u16> = 12..=200;

/// Structure representing the MgmtLink task.
pub struct MgmtLinkTask {}

pub struct Data {
    /// Frames from MGMT are reassembled here. Statically allocated as part of
    /// `TaskData`.
    decoder: Decoder,
}

impl Data {
    /// Creates a new `Data` instance with an empty decoder.
    pub const fn new() -> Self {
        Data {
            decoder: Decoder::new(),
        }
    }
}

/// Information about the MgmtLink task.
const MGMTLINK_TASK_INFO: TaskInfo = TaskInfo {
    name: b"MgmtLink",
    run_every_us: 100_000,
    time_budget_us: 15_000,
    mem_budget_bytes: 1_024,
};

// Both secrets are returned in the same space
const _: () = assert!(EXTRA_RANDOM_LEN == SFRAME_KEY_LEN);

// Every frame MGMT sends must fit in the receive ring between two runs.
const _: () = assert!(uart::rx_capacity1() >= 4 * (halo::HEADER_LEN + SFRAME_KEY_LEN + 4));

/// Sends a frame to MGMT, a byte at a time through the USART1 transmit ring.
///
/// The UART is shared with the console, so do not call this from an
/// interrupt handler: it could end up in the middle of a log line.
fn write_to_mgmt(bytes: &[u8]) {
    for &byte in bytes {
        uart::write1(byte);
    }
}

/// Answers one frame from MGMT. Returns the reply, if the frame needs one,
/// and passes notifications on to the other tasks.
///
/// `key` is space for the secret a `GetSframeKey` or `GetExtraRandom` reply
/// borrows.
fn handle<'k>(
    header: &Header,
    value: &[u8],
    sender: &mut crate::mpsc::Sender<Msg>,
    info: &bsp::info::Info,
    key: &'k mut [u8; SFRAME_KEY_LEN],
) -> Option<Message<'k>> {
    let msg = match Message::decode(header.ty, value) {
        Ok(msg) => msg,
        Err(_) => {
            error!("MgmtLink type {} is too short", header.ty.0);
            return header.ty.is_request().then_some(Message::Error {
                request: header.ty,
                code: ErrorCode::MALFORMED,
                reason: b"",
            });
        }
    };
    match msg {
        Message::Ping => Some(Message::Pong),
        // The EEPROM values: reading or writing the EEPROM panics if it fails, and a board
        // that has none reads 0 and stores nothing.
        Message::GetHwVersion => Some(Message::HwVersion(info.get_hardware_version())),
        Message::SetHwVersion(version) if !VALID_VERSIONS.contains(&version) => {
            error!("MgmtLink hardware version {} is out of range", version);
            Some(Message::Error {
                request: header.ty,
                code: ErrorCode::MALFORMED,
                reason: b"version",
            })
        }
        Message::SetHwVersion(version) => {
            info.set_hardware_version(version);
            info!("MgmtLink set hardware version {}", version);
            Some(Message::SetHwVersionOk)
        }
        // The key is the secret key in the EEPROM. Never log it.
        Message::GetSframeKey => {
            *key = info.get_secret_key().to_be_bytes();
            Some(Message::SframeKey(Key(key)))
        }
        Message::SetSframeKey(Key(new)) => {
            // big endian, so the EEPROM holds the bytes in the order received
            info.set_secret_key(u128::from_be_bytes(*new));
            info!("MgmtLink set SFrame key");
            Some(Message::SetSframeKeyOk)
        }
        Message::GetDeviceId => Some(Message::DeviceId(info.get_device_id())),
        Message::SetDeviceId(device_id) => {
            info.set_device_id(device_id);
            info!("MgmtLink set device ID {}", device_id);
            Some(Message::SetDeviceIdOk)
        }
        // This is part of the seed of the random number generator. Never log it.
        Message::GetExtraRandom => {
            *key = info.get_extra_random().to_be_bytes();
            Some(Message::ExtraRandom(Key(key)))
        }
        // The random number generator only uses the new value after a restart
        Message::SetExtraRandom(Key(new)) => {
            // big endian, so the EEPROM holds the bytes in the order received
            info.set_extra_random(u128::from_be_bytes(*new));
            info!("MgmtLink set extra random");
            Some(Message::SetExtraRandomOk)
        }
        Message::BatteryLevel(percent) if percent <= 100 => {
            sender.send(Msg::BatteryLevel { percent });
            None
        }
        Message::UsbPower(connected) => {
            sender.send(Msg::UsbConnected(connected));
            None
        }
        Message::Unknown { ty, .. } if ty.is_request() => {
            warn!("MgmtLink unknown request type {}", ty.0);
            Some(Message::Error {
                request: ty,
                code: ErrorCode::UNKNOWN_TYPE,
                reason: b"",
            })
        }
        // responses, and notifications that are not for the UI
        _ => {
            debug!("MgmtLink ignored type {}", header.ty.0);
            None
        }
    }
}

/// Answers a frame with a different protocol version (§3.3).
fn version_mismatch(header: &Header) -> Option<Message<'static>> {
    warn!("MgmtLink got version {} from MGMT", header.version);
    header.ty.is_request().then_some(Message::Error {
        request: header.ty,
        code: ErrorCode::VERSION_MISMATCH,
        reason: b"",
    })
}

impl Task for MgmtLinkTask {
    /// Decodes what MGMT sent and answers each request.
    fn run(
        &self,
        sender: &mut crate::mpsc::Sender<Msg>,
        bsp: &mut bsp::BSP,
        task_data: &mut TaskData,
        _metrics: &mut Metrics,
    ) {
        let decoder = &mut task_data.mgmtlink.decoder;
        let mut chunk = [0u8; 32];
        loop {
            let n = uart::available1().min(chunk.len());
            if n == 0 {
                break;
            }
            for byte in &mut chunk[..n] {
                *byte = uart::read1();
            }
            let mut input = &chunk[..n];
            while let Some(result) = decoder.feed(&mut input) {
                let mut key = [0; SFRAME_KEY_LEN];
                let (id, reply) = match result {
                    Ok(frame) => (
                        frame.header.id,
                        handle(&frame.header, frame.value, sender, &bsp.info, &mut key),
                    ),
                    Err(RxError::VersionMismatch(header)) => (header.id, version_mismatch(&header)),
                    Err(_) => {
                        error!("MgmtLink dropped a damaged frame");
                        continue;
                    }
                };
                if let Some(reply) = reply {
                    if mgmt::write(id, &reply, &mut write_to_mgmt).is_err() {
                        error!("MgmtLink could not send type {}", reply.ty().0);
                    }
                }
            }
        }
    }

    /// Returns the information about the MgmtLink task.
    fn info(&self) -> &'static TaskInfo {
        &MGMTLINK_TASK_INFO
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::channel::mpsc;
    use halo::{LogLevel, RequestId, Type};

    /// Encodes `msg` from MGMT, decodes it as the UI would, and returns the
    /// UI's reply and anything passed on to the other tasks.
    fn exchange(msg: Message) -> (Option<std::vec::Vec<u8>>, Msg) {
        let (mut sender, receiver) = mpsc::channel();
        let info = bsp::info::Info::new();
        let mut bytes = std::vec::Vec::new();
        mgmt::write(RequestId(9), &msg, &mut |b| bytes.extend_from_slice(b)).unwrap();
        let mut decoder = Decoder::new();
        let mut input = &bytes[..];
        let frame = decoder.feed(&mut input).unwrap().unwrap();
        let mut key = [0; SFRAME_KEY_LEN];
        let reply = handle(&frame.header, frame.value, &mut sender, &info, &mut key);
        let reply = reply.map(|reply| {
            let mut out = std::vec::Vec::new();
            mgmt::write(frame.header.id, &reply, &mut |b| out.extend_from_slice(b)).unwrap();
            out
        });
        let passed_on = receiver.recv();
        assert!(receiver.recv() == Msg::None);
        mpsc::init(); // clean up after test
        (reply, passed_on)
    }

    /// The reply decoded, checked to carry the request's ID.
    fn reply_of(bytes: &[u8]) -> (Type, std::vec::Vec<u8>) {
        let mut decoder = Decoder::new();
        let mut input = bytes;
        let frame = decoder.feed(&mut input).unwrap().unwrap();
        assert_eq!(frame.header.id, RequestId(9));
        (frame.header.ty, frame.value.to_vec())
    }

    fn error_code(bytes: &[u8]) -> ErrorCode {
        let (ty, value) = reply_of(bytes);
        let Ok(Message::Error { code, .. }) = Message::decode(ty, &value) else {
            panic!("expected Error, got type {:#x}", ty.0);
        };
        code
    }

    #[test]
    fn ping_gets_pong_with_the_same_id() {
        let (reply, passed_on) = exchange(Message::Ping);
        assert_eq!(reply_of(&reply.unwrap()).0, Type::PONG);
        assert!(passed_on == Msg::None);
    }

    #[test]
    fn power_notifications_go_to_the_status_task_and_get_no_reply() {
        assert!(exchange(Message::BatteryLevel(0)) == (None, Msg::BatteryLevel { percent: 0 }));
        assert!(exchange(Message::BatteryLevel(100)) == (None, Msg::BatteryLevel { percent: 100 }));
        assert!(exchange(Message::BatteryLevel(101)) == (None, Msg::None));
        assert!(exchange(Message::UsbPower(true)) == (None, Msg::UsbConnected(true)));
        assert!(exchange(Message::UsbPower(false)) == (None, Msg::UsbConnected(false)));
    }

    #[test]
    fn eeprom_requests_are_answered_in_the_simulator() {
        // The simulator has no EEPROM, so every value reads as 0 and nothing is stored.
        let key = [7; SFRAME_KEY_LEN];
        let zero = [0; SFRAME_KEY_LEN];
        for (msg, expected) in [
            (Message::GetHwVersion, Message::HwVersion(0)),
            (Message::SetHwVersion(19), Message::SetHwVersionOk),
            (Message::SetHwVersion(12), Message::SetHwVersionOk),
            (Message::SetHwVersion(200), Message::SetHwVersionOk),
            (Message::GetSframeKey, Message::SframeKey(Key(&zero))),
            (Message::SetSframeKey(Key(&key)), Message::SetSframeKeyOk),
            (Message::GetDeviceId, Message::DeviceId(0)),
            (Message::SetDeviceId(7), Message::SetDeviceIdOk),
            (Message::GetExtraRandom, Message::ExtraRandom(Key(&zero))),
            (
                Message::SetExtraRandom(Key(&key)),
                Message::SetExtraRandomOk,
            ),
        ] {
            let (reply, passed_on) = exchange(msg);
            let (ty, value) = reply_of(&reply.unwrap());
            assert_eq!(Message::decode(ty, &value), Ok(expected), "{msg:?}");
            assert!(passed_on == Msg::None);
        }
    }

    #[test]
    fn hardware_versions_out_of_range_are_not_written() {
        for version in [0, 11, 201, u16::MAX] {
            let (reply, _) = exchange(Message::SetHwVersion(version));
            assert_eq!(
                error_code(&reply.unwrap()),
                ErrorCode::MALFORMED,
                "{version}"
            );
        }
    }

    #[test]
    fn short_and_unknown_requests_get_errors() {
        let (mut sender, _receiver) = mpsc::channel();
        let info = bsp::info::Info::new();
        let mut key = [0; SFRAME_KEY_LEN];
        let short = Header {
            version: 1,
            ty: Type::SET_DEVICE_ID,
            id: RequestId(9),
            len: 2,
        };
        let reply = handle(&short, &[1, 2], &mut sender, &info, &mut key);
        assert!(matches!(
            reply,
            Some(Message::Error {
                code: ErrorCode::MALFORMED,
                ..
            })
        ));
        mpsc::init();

        let (reply, _) = exchange(Message::Unknown {
            ty: Type(0x0521), // odd and outside 0x0580-0x05FF: a request
            value: b"",
        });
        assert_eq!(error_code(&reply.unwrap()), ErrorCode::UNKNOWN_TYPE);
    }

    #[test]
    fn notifications_and_responses_are_never_answered() {
        for msg in [
            Message::Log {
                level: LogLevel::INFO,
                text: b"hi",
            },
            Message::Pong,
            Message::Unknown {
                ty: Type(0x05F0),
                value: b"",
            },
        ] {
            assert!(exchange(msg).0.is_none(), "{msg:?}");
        }
    }

    #[test]
    fn other_versions_are_answered_with_an_error() {
        let header = Header {
            version: 2,
            ty: Type::PING,
            id: RequestId(9),
            len: 0,
        };
        assert!(matches!(
            version_mismatch(&header),
            Some(Message::Error {
                code: ErrorCode::VERSION_MISMATCH,
                ..
            })
        ));
    }
}

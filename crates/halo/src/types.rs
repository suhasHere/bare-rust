//! Newtypes for the numbers HALO puts on the wire.
//!
//! Each is a thin wrapper over the wire integer, with the values the protocol
//! names as associated constants. They are not enums because the wire can
//! carry values this version does not know, and those must survive decoding.

use core::fmt;
use core::num::NonZeroU16;

/// The Type field: which message a frame carries (§3.4, §4.7).
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Type(pub u16);

impl Type {
    /// `Ping`
    pub const PING: Type = Type(0x0001);
    /// `Pong`
    pub const PONG: Type = Type(0x0002);
    /// `SetTrack`
    pub const SET_TRACK: Type = Type(0x0101);
    /// `SetTrackOk`
    pub const SET_TRACK_OK: Type = Type(0x0102);
    /// `Subscribe`
    pub const SUBSCRIBE: Type = Type(0x0103);
    /// `SubscribeOk`
    pub const SUBSCRIBE_OK: Type = Type(0x0104);
    /// `Unsubscribe`
    pub const UNSUBSCRIBE: Type = Type(0x0105);
    /// `UnsubscribeOk`
    pub const UNSUBSCRIBE_OK: Type = Type(0x0106);
    /// `Pause`
    pub const PAUSE: Type = Type(0x0107);
    /// `PauseOk`
    pub const PAUSE_OK: Type = Type(0x0108);
    /// `Unpause`
    pub const UNPAUSE: Type = Type(0x0109);
    /// `UnpauseOk`
    pub const UNPAUSE_OK: Type = Type(0x010A);
    /// `Publish`
    pub const PUBLISH: Type = Type(0x010B);
    /// `PublishOk`
    pub const PUBLISH_OK: Type = Type(0x010C);
    /// `Unpublish`
    pub const UNPUBLISH: Type = Type(0x010D);
    /// `UnpublishOk`
    pub const UNPUBLISH_OK: Type = Type(0x010E);
    /// `SendObj`
    pub const SEND_OBJ: Type = Type(0x010F);
    /// `SendObjOk`
    pub const SEND_OBJ_OK: Type = Type(0x0110);
    /// `FindMail`
    pub const FIND_MAIL: Type = Type(0x0111);
    /// `Mail`
    pub const MAIL: Type = Type(0x0112);
    /// `RecvObj`
    pub const RECV_OBJ: Type = Type(0x0113);
    /// `Obj`
    pub const OBJ: Type = Type(0x0114);
    /// `ClearTrack`
    pub const CLEAR_TRACK: Type = Type(0x0115);
    /// `ClearTrackOk`
    pub const CLEAR_TRACK_OK: Type = Type(0x0116);
    /// `SubscribeNamespace`
    pub const SUBSCRIBE_NAMESPACE: Type = Type(0x0117);
    /// `SubscribeNamespaceOk`
    pub const SUBSCRIBE_NAMESPACE_OK: Type = Type(0x0118);
    /// `UnsubscribeNamespace`
    pub const UNSUBSCRIBE_NAMESPACE: Type = Type(0x0119);
    /// `UnsubscribeNamespaceOk`
    pub const UNSUBSCRIBE_NAMESPACE_OK: Type = Type(0x011A);
    /// `SubscribeTracks`
    pub const SUBSCRIBE_TRACKS: Type = Type(0x011B);
    /// `SubscribeTracksOk`
    pub const SUBSCRIBE_TRACKS_OK: Type = Type(0x011C);
    /// `GetWifiStatus`
    pub const GET_WIFI_STATUS: Type = Type(0x0201);
    /// `WifiStatus`
    pub const WIFI_STATUS: Type = Type(0x0202);
    /// `GetMoqRelayStats`
    pub const GET_MOQ_RELAY_STATS: Type = Type(0x0203);
    /// `MoqRelayStats`
    pub const MOQ_RELAY_STATS: Type = Type(0x0204);
    /// `GetLogs`
    pub const GET_LOGS: Type = Type(0x0205);
    /// `Logs`
    pub const LOGS: Type = Type(0x0206);
    /// `GetMetrics`
    pub const GET_METRICS: Type = Type(0x0207);
    /// `Metrics`
    pub const METRICS: Type = Type(0x0208);
    /// `SetWifiConfig`
    pub const SET_WIFI_CONFIG: Type = Type(0x0301);
    /// `SetWifiConfigOk`
    pub const SET_WIFI_CONFIG_OK: Type = Type(0x0302);
    /// `GetWifiConfig`
    pub const GET_WIFI_CONFIG: Type = Type(0x0303);
    /// `WifiConfig`
    pub const WIFI_CONFIG: Type = Type(0x0304);
    /// `SetRelayConfig`
    pub const SET_RELAY_CONFIG: Type = Type(0x0305);
    /// `SetRelayConfigOk`
    pub const SET_RELAY_CONFIG_OK: Type = Type(0x0306);
    /// `GetRelayConfig`
    pub const GET_RELAY_CONFIG: Type = Type(0x0307);
    /// `RelayConfig`
    pub const RELAY_CONFIG: Type = Type(0x0308);
    /// `SetStoreData`
    pub const SET_STORE_DATA: Type = Type(0x0309);
    /// `SetStoreDataOk`
    pub const SET_STORE_DATA_OK: Type = Type(0x030A);
    /// `GetStoreData`
    pub const GET_STORE_DATA: Type = Type(0x030B);
    /// `StoreData`
    pub const STORE_DATA: Type = Type(0x030C);
    /// `SetTestMode`
    pub const SET_TEST_MODE: Type = Type(0x0401);
    /// `SetTestModeOk`
    pub const SET_TEST_MODE_OK: Type = Type(0x0402);
    /// `GetTestMode`
    pub const GET_TEST_MODE: Type = Type(0x0403);
    /// `TestMode`
    pub const TEST_MODE: Type = Type(0x0404);
    /// `InjectEvent`
    pub const INJECT_EVENT: Type = Type(0x0405);
    /// `InjectEventOk`
    pub const INJECT_EVENT_OK: Type = Type(0x0406);
    /// `GetHwVersion` (UI ⇄ MGMT, §9)
    pub const GET_HW_VERSION: Type = Type(0x0501);
    /// `HwVersion` (UI ⇄ MGMT, §9)
    pub const HW_VERSION: Type = Type(0x0502);
    /// `SetHwVersion` (UI ⇄ MGMT, §9)
    pub const SET_HW_VERSION: Type = Type(0x0503);
    /// `SetHwVersionOk` (UI ⇄ MGMT, §9)
    pub const SET_HW_VERSION_OK: Type = Type(0x0504);
    /// `GetSframeKey` (UI ⇄ MGMT, §9)
    pub const GET_SFRAME_KEY: Type = Type(0x0505);
    /// `SframeKey` (UI ⇄ MGMT, §9)
    pub const SFRAME_KEY: Type = Type(0x0506);
    /// `SetSframeKey` (UI ⇄ MGMT, §9)
    pub const SET_SFRAME_KEY: Type = Type(0x0507);
    /// `SetSframeKeyOk` (UI ⇄ MGMT, §9)
    pub const SET_SFRAME_KEY_OK: Type = Type(0x0508);
    /// `GetDeviceId` (UI ⇄ MGMT, §9)
    pub const GET_DEVICE_ID: Type = Type(0x0509);
    /// `DeviceId` (UI ⇄ MGMT, §9)
    pub const DEVICE_ID: Type = Type(0x050A);
    /// `SetDeviceId` (UI ⇄ MGMT, §9)
    pub const SET_DEVICE_ID: Type = Type(0x050B);
    /// `SetDeviceIdOk` (UI ⇄ MGMT, §9)
    pub const SET_DEVICE_ID_OK: Type = Type(0x050C);
    /// `GetExtraRandom` (UI ⇄ MGMT, §9)
    pub const GET_EXTRA_RANDOM: Type = Type(0x050D);
    /// `ExtraRandom` (UI ⇄ MGMT, §9)
    pub const EXTRA_RANDOM: Type = Type(0x050E);
    /// `SetExtraRandom` (UI ⇄ MGMT, §9)
    pub const SET_EXTRA_RANDOM: Type = Type(0x050F);
    /// `SetExtraRandomOk` (UI ⇄ MGMT, §9)
    pub const SET_EXTRA_RANDOM_OK: Type = Type(0x0510);
    /// `BatteryLevel` (UI ⇄ MGMT, §9)
    pub const BATTERY_LEVEL: Type = Type(0x0581);
    /// `UsbPower` (UI ⇄ MGMT, §9)
    pub const USB_POWER: Type = Type(0x0582);
    /// `Log` (UI ⇄ MGMT, §9)
    pub const LOG: Type = Type(0x0583);
    /// `Error`
    pub const ERROR: Type = Type(0xFFFF);
}

/// Every Type this version knows, with its message name. Built from the
/// constants above, so a name cannot drift from its value.
const NAMES: [(Type, &str); 76] = [
    (Type::PING, "Ping"),
    (Type::PONG, "Pong"),
    (Type::SET_TRACK, "SetTrack"),
    (Type::SET_TRACK_OK, "SetTrackOk"),
    (Type::SUBSCRIBE, "Subscribe"),
    (Type::SUBSCRIBE_OK, "SubscribeOk"),
    (Type::UNSUBSCRIBE, "Unsubscribe"),
    (Type::UNSUBSCRIBE_OK, "UnsubscribeOk"),
    (Type::PAUSE, "Pause"),
    (Type::PAUSE_OK, "PauseOk"),
    (Type::UNPAUSE, "Unpause"),
    (Type::UNPAUSE_OK, "UnpauseOk"),
    (Type::PUBLISH, "Publish"),
    (Type::PUBLISH_OK, "PublishOk"),
    (Type::UNPUBLISH, "Unpublish"),
    (Type::UNPUBLISH_OK, "UnpublishOk"),
    (Type::SEND_OBJ, "SendObj"),
    (Type::SEND_OBJ_OK, "SendObjOk"),
    (Type::FIND_MAIL, "FindMail"),
    (Type::MAIL, "Mail"),
    (Type::RECV_OBJ, "RecvObj"),
    (Type::OBJ, "Obj"),
    (Type::CLEAR_TRACK, "ClearTrack"),
    (Type::CLEAR_TRACK_OK, "ClearTrackOk"),
    (Type::SUBSCRIBE_NAMESPACE, "SubscribeNamespace"),
    (Type::SUBSCRIBE_NAMESPACE_OK, "SubscribeNamespaceOk"),
    (Type::UNSUBSCRIBE_NAMESPACE, "UnsubscribeNamespace"),
    (Type::UNSUBSCRIBE_NAMESPACE_OK, "UnsubscribeNamespaceOk"),
    (Type::SUBSCRIBE_TRACKS, "SubscribeTracks"),
    (Type::SUBSCRIBE_TRACKS_OK, "SubscribeTracksOk"),
    (Type::GET_WIFI_STATUS, "GetWifiStatus"),
    (Type::WIFI_STATUS, "WifiStatus"),
    (Type::GET_MOQ_RELAY_STATS, "GetMoqRelayStats"),
    (Type::MOQ_RELAY_STATS, "MoqRelayStats"),
    (Type::GET_LOGS, "GetLogs"),
    (Type::LOGS, "Logs"),
    (Type::GET_METRICS, "GetMetrics"),
    (Type::METRICS, "Metrics"),
    (Type::SET_WIFI_CONFIG, "SetWifiConfig"),
    (Type::SET_WIFI_CONFIG_OK, "SetWifiConfigOk"),
    (Type::GET_WIFI_CONFIG, "GetWifiConfig"),
    (Type::WIFI_CONFIG, "WifiConfig"),
    (Type::SET_RELAY_CONFIG, "SetRelayConfig"),
    (Type::SET_RELAY_CONFIG_OK, "SetRelayConfigOk"),
    (Type::GET_RELAY_CONFIG, "GetRelayConfig"),
    (Type::RELAY_CONFIG, "RelayConfig"),
    (Type::SET_STORE_DATA, "SetStoreData"),
    (Type::SET_STORE_DATA_OK, "SetStoreDataOk"),
    (Type::GET_STORE_DATA, "GetStoreData"),
    (Type::STORE_DATA, "StoreData"),
    (Type::SET_TEST_MODE, "SetTestMode"),
    (Type::SET_TEST_MODE_OK, "SetTestModeOk"),
    (Type::GET_TEST_MODE, "GetTestMode"),
    (Type::TEST_MODE, "TestMode"),
    (Type::INJECT_EVENT, "InjectEvent"),
    (Type::INJECT_EVENT_OK, "InjectEventOk"),
    (Type::GET_HW_VERSION, "GetHwVersion"),
    (Type::HW_VERSION, "HwVersion"),
    (Type::SET_HW_VERSION, "SetHwVersion"),
    (Type::SET_HW_VERSION_OK, "SetHwVersionOk"),
    (Type::GET_SFRAME_KEY, "GetSframeKey"),
    (Type::SFRAME_KEY, "SframeKey"),
    (Type::SET_SFRAME_KEY, "SetSframeKey"),
    (Type::SET_SFRAME_KEY_OK, "SetSframeKeyOk"),
    (Type::GET_DEVICE_ID, "GetDeviceId"),
    (Type::DEVICE_ID, "DeviceId"),
    (Type::SET_DEVICE_ID, "SetDeviceId"),
    (Type::SET_DEVICE_ID_OK, "SetDeviceIdOk"),
    (Type::GET_EXTRA_RANDOM, "GetExtraRandom"),
    (Type::EXTRA_RANDOM, "ExtraRandom"),
    (Type::SET_EXTRA_RANDOM, "SetExtraRandom"),
    (Type::SET_EXTRA_RANDOM_OK, "SetExtraRandomOk"),
    (Type::BATTERY_LEVEL, "BatteryLevel"),
    (Type::USB_POWER, "UsbPower"),
    (Type::LOG, "Log"),
    (Type::ERROR, "Error"),
];

impl Type {
    /// The message's name, or `None` if this version does not know the Type.
    pub fn name(self) -> Option<&'static str> {
        NAMES
            .iter()
            .find(|(ty, _)| *ty == self)
            .map(|(_, name)| *name)
    }

    /// True for a request. Requests have odd Types (§4.7). `Error` is a
    /// response, and notifications get no response at all.
    pub const fn is_request(self) -> bool {
        self.0 & 1 == 1 && self.0 != Type::ERROR.0 && !self.is_notification()
    }

    /// True for a notification: a message sent without expecting a
    /// response, with Request ID 0 (§9.2).
    pub const fn is_notification(self) -> bool {
        self.0 >= 0x0580 && self.0 <= 0x05FF
    }

    /// The Type of the normal response to this request: the next even value
    /// (§4.7).
    pub const fn response(self) -> Type {
        Type(self.0.wrapping_add(1))
    }
}

impl fmt::Debug for Type {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.name() {
            Some(name) => f.write_str(name),
            None => write!(f, "Type({:#06x})", self.0),
        }
    }
}

/// A Track ID: a 16-bit alias for a full track name (§4.1). TID 0 means "no
/// track", so a `Tid` is never 0 and `Option<Tid>` is still 2 bytes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Tid(NonZeroU16);

impl Tid {
    /// The TID `value`, or `None` for 0.
    pub const fn new(value: u16) -> Option<Tid> {
        match NonZeroU16::new(value) {
            Some(v) => Some(Tid(v)),
            None => None,
        }
    }

    /// The wire value.
    pub const fn get(self) -> u16 {
        self.0.get()
    }
}

/// The Request ID that ties a response to its request (§3.8).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct RequestId(pub u16);

/// Why the Net chip could not process a request, in an `Error` response
/// (§3.4).
///
/// The protocol has not assigned these values yet (§8, item 2). The constants
/// below are **provisional**, chosen here so the firmware has something to
/// send, and are the only place they are defined.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ErrorCode(pub u16);

impl ErrorCode {
    /// Provisional: the request had a different Version (§3.3).
    pub const VERSION_MISMATCH: ErrorCode = ErrorCode(1);
    /// Provisional: the Type is not one the receiver knows.
    pub const UNKNOWN_TYPE: ErrorCode = ErrorCode(2);
    /// Provisional: Value was too short or a field was out of range (§4).
    pub const MALFORMED: ErrorCode = ErrorCode(3);
    /// Provisional: valid request, but not allowed in the current state, for
    /// example `Subscribe` on a TID that is not bound.
    pub const INVALID_STATE: ErrorCode = ErrorCode(4);
    /// Provisional: the Net chip has no room for another one, for example
    /// another namespace subscription (§4.3.11).
    pub const LIMIT_REACHED: ErrorCode = ErrorCode(5);
    /// Provisional: valid request, but carrying it out failed, for example a
    /// storage write.
    pub const FAILED: ErrorCode = ErrorCode(6);
}

/// Why a subscription or publication ended (§5.3).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Reason(pub u16);

impl Reason {
    /// The publisher ended the track.
    pub const TRACK_ENDED: Reason = Reason(0x0000);
    /// The relay refused the track.
    pub const UNAUTHORIZED: Reason = Reason(0x0001);
    /// The track does not exist.
    pub const NOT_FOUND: Reason = Reason(0x0002);
    /// The relay is shutting down.
    pub const RELAY_GOING_AWAY: Reason = Reason(0x0003);
    /// The Net chip lost its relay connection.
    pub const RELAY_LOST: Reason = Reason(0x0004);
    /// Timed out, or no reply from the relay.
    pub const EXPIRED: Reason = Reason(0x0005);
    /// Any other failure.
    pub const INTERNAL_ERROR: Reason = Reason(0xFFFF);
}

/// Whether a link is up or down (§4.1).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Status(pub u8);

impl Status {
    /// The link is down.
    pub const DOWN: Status = Status(0);
    /// The link is up.
    pub const UP: Status = Status(1);

    /// True only for [`Status::UP`].
    pub const fn is_up(self) -> bool {
        self.0 == Status::UP.0
    }
}

/// The lowest level of log text `GetLogs` returns (§4.4.3).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct LogLevel(pub u8);

impl LogLevel {
    /// Errors only.
    pub const ERROR: LogLevel = LogLevel(0);
    /// Warnings and errors.
    pub const WARN: LogLevel = LogLevel(1);
    /// Information and above.
    pub const INFO: LogLevel = LogLevel(2);
    /// Debug and above.
    pub const DEBUG: LogLevel = LogLevel(3);
    /// Everything.
    pub const TRACE: LogLevel = LogLevel(4);
}

/// A Net chip test mode (§4.6.1).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct TestMode(pub u8);

impl TestMode {
    /// No test mode.
    pub const NORMAL: TestMode = TestMode(0);
    /// Send test traffic continuously.
    pub const BLASTER: TestMode = TestMode(1);
    /// Permanently disable JTAG on the Net chip. Only accepted with
    /// [`TestMode::JTAG_CONFIRM`].
    pub const BURN_JTAG: TestMode = TestMode(2);
    /// The Confirm value `BurnJtag` needs: ASCII "JTAG".
    pub const JTAG_CONFIRM: u32 = 0x4A54_4147;
}

/// A link event `InjectEvent` simulates (§4.6.2).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct LinkEvent(pub u8);

impl LinkEvent {
    /// Act as if Wi-Fi disconnected.
    pub const WIFI_DOWN: LinkEvent = LinkEvent(0);
    /// Act as if Wi-Fi reconnected.
    pub const WIFI_UP: LinkEvent = LinkEvent(1);
    /// Act as if the relay connection was lost.
    pub const RELAY_DOWN: LinkEvent = LinkEvent(2);
    /// Act as if the relay connection came back.
    pub const RELAY_UP: LinkEvent = LinkEvent(3);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn requests_are_odd_and_answered_by_the_next_type() {
        assert!(Type::PING.is_request());
        assert_eq!(Type::PING.response(), Type::PONG);
        assert_eq!(Type::RECV_OBJ.response(), Type::OBJ);
        assert_eq!(Type::CLEAR_TRACK.response(), Type::CLEAR_TRACK_OK);
        assert_eq!(
            Type::SUBSCRIBE_NAMESPACE.response(),
            Type::SUBSCRIBE_NAMESPACE_OK
        );
        assert_eq!(
            Type::UNSUBSCRIBE_NAMESPACE.response(),
            Type::UNSUBSCRIBE_NAMESPACE_OK
        );
        assert_eq!(Type::SUBSCRIBE_TRACKS.response(), Type::SUBSCRIBE_TRACKS_OK);
        assert!(!Type::PONG.is_request());
        assert!(!Type::ERROR.is_request());
    }

    #[test]
    fn every_known_type_is_unique_and_pairs_up() {
        for (i, (ty, _)) in NAMES.iter().enumerate() {
            assert!(NAMES.iter().skip(i + 1).all(|(other, _)| other != ty));
            if ty.is_request() {
                assert!(ty.response().name().is_some(), "{ty:?} has no response");
            }
        }
    }

    #[test]
    fn names_cover_known_types_only() {
        assert_eq!(Type::MAIL.name(), Some("Mail"));
        assert_eq!(Type(0x0117).name(), Some("SubscribeNamespace"));
        assert_eq!(Type(0x011A).name(), Some("UnsubscribeNamespaceOk"));
        assert_eq!(Type(0x011C).name(), Some("SubscribeTracksOk"));
        assert_eq!(Type(0x011D).name(), None);
        assert_eq!(Type::ERROR.name(), Some("Error"));
        assert_eq!(Type(0x0500).name(), None);
        assert_eq!(Type::LOG.name(), Some("Log"));
        assert!(Type::LOG.is_notification() && !Type::LOG.is_request());
        assert_eq!(Type(0).name(), None);
    }

    #[test]
    fn tid_zero_is_no_track() {
        assert_eq!(Tid::new(0), None);
        assert_eq!(Tid::new(7).map(Tid::get), Some(7));
        assert_eq!(size_of::<Option<Tid>>(), 2);
    }
}

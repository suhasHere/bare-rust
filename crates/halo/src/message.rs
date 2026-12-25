//! Every HALO message and the layout of its Value (§4, §5).

use core::fmt;

use crate::track::{FullTrackName, TrackNamespace};
use crate::types::{ErrorCode, LinkEvent, LogLevel, Reason, Status, TestMode, Tid, Type};
use crate::wire::{DecodeError, EncodeError, Reader, Writer, bytes_len};

/// A HALO message: one variant per message in §4.7, plus `Error` and
/// `Unknown`.
///
/// Decoded messages borrow strings, track names and object data from the
/// frame they were decoded from. Strings are raw bytes; use
/// `core::str::from_utf8` where the text is needed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Message<'a> {
    /// Check that the Net chip answers (§4.2.1).
    Ping,
    /// The answer to `Ping`.
    Pong,
    /// Bind a TID to a track (§4.3.1).
    SetTrack {
        /// The TID to bind.
        tid: Tid,
        /// The track it stands for.
        name: FullTrackName<'a>,
    },
    /// `SetTrack` done.
    SetTrackOk(Tid),
    /// Release a TID (§4.3.2).
    ClearTrack(Tid),
    /// `ClearTrack` done.
    ClearTrackOk(Tid),
    /// Start receiving a track (§4.3.3).
    Subscribe(Tid),
    /// `Subscribe` accepted.
    SubscribeOk(Tid),
    /// Stop receiving a track (§4.3.4).
    Unsubscribe(Tid),
    /// `Unsubscribe` done.
    UnsubscribeOk(Tid),
    /// Hold delivery of a track (§4.3.5).
    Pause(Tid),
    /// `Pause` done.
    PauseOk(Tid),
    /// Resume delivery of a track (§4.3.5).
    Unpause(Tid),
    /// `Unpause` done.
    UnpauseOk(Tid),
    /// Start sending a track (§4.3.6).
    Publish(Tid),
    /// `Publish` sent to the relay.
    PublishOk(Tid),
    /// Stop sending a track and release its TID (§4.3.7).
    Unpublish(Tid),
    /// `Unpublish` done.
    UnpublishOk(Tid),
    /// Send one object (§4.3.8).
    SendObj(Object<'a>),
    /// The Net chip took the object.
    SendObjOk(Tid),
    /// Read the oldest mailbox event (§4.3.9).
    FindMail,
    /// The oldest mailbox event (§5.2).
    Mail(Mail<'a>),
    /// Fetch the oldest received object of a track (§4.3.10).
    RecvObj(Tid),
    /// A received object.
    Obj(Object<'a>),
    /// Discover the tracks under a namespace prefix (§4.3.11). Each one is
    /// reported with a [`MailEvent::TrackAvailable`].
    SubscribeNamespace(TrackNamespace<'a>),
    /// `SubscribeNamespace` accepted.
    SubscribeNamespaceOk,
    /// Stop discovering the tracks under a prefix (§4.3.12).
    UnsubscribeNamespace(TrackNamespace<'a>),
    /// `UnsubscribeNamespace` done.
    UnsubscribeNamespaceOk,
    /// Bind a TID to a namespace prefix, and receive the objects of every
    /// track under it on that TID (§4.3.13).
    SubscribeTracks {
        /// The TID to bind.
        tid: Tid,
        /// The prefix.
        prefix: TrackNamespace<'a>,
    },
    /// `SubscribeTracks` accepted.
    SubscribeTracksOk(Tid),
    /// Read the Wi-Fi state (§4.4.1).
    GetWifiStatus,
    /// The Wi-Fi state.
    WifiStatus {
        /// Connected or not.
        status: Status,
        /// Signal strength in dBm, 0 when down.
        rssi: i8,
        /// The network, empty when down.
        ssid: &'a [u8],
    },
    /// Read the relay counters (§4.4.2).
    GetMoqRelayStats,
    /// The relay counters.
    MoqRelayStats(RelayStats),
    /// Read buffered log text at or above a level (§4.4.3).
    GetLogs(LogLevel),
    /// Log text.
    Logs {
        /// More text is waiting; send `GetLogs` again.
        more: bool,
        /// UTF-8 text, at most 1023 bytes.
        text: &'a [u8],
    },
    /// Read the metrics (§4.4.4).
    GetMetrics,
    /// The metrics.
    Metrics(MetricList<'a>),
    /// Save the Wi-Fi network to join (§4.5.1).
    SetWifiConfig {
        /// The network name.
        ssid: &'a [u8],
        /// The password. Its `Debug` output is `***`.
        password: Secret<'a>,
    },
    /// Wi-Fi settings saved.
    SetWifiConfigOk,
    /// Read the saved Wi-Fi network.
    GetWifiConfig,
    /// The saved Wi-Fi network. The password is never returned.
    WifiConfig {
        /// The network name.
        ssid: &'a [u8],
    },
    /// Save the relay URL (§4.5.2).
    SetRelayConfig {
        /// For example `moqt://relay.example.com:4433`.
        url: &'a [u8],
    },
    /// Relay URL saved.
    SetRelayConfigOk,
    /// Read the relay URL.
    GetRelayConfig,
    /// The relay URL.
    RelayConfig {
        /// The saved URL.
        url: &'a [u8],
    },
    /// Store a value under a key; empty data deletes the key (§4.5.3).
    SetStoreData {
        /// The key.
        key: &'a [u8],
        /// The value.
        data: &'a [u8],
    },
    /// Value stored.
    SetStoreDataOk,
    /// Read a stored value.
    GetStoreData {
        /// The key.
        key: &'a [u8],
    },
    /// A stored value.
    StoreData {
        /// The value.
        data: &'a [u8],
    },
    /// Enter or leave a test mode (§4.6.1).
    SetTestMode {
        /// The mode.
        mode: TestMode,
        /// [`TestMode::JTAG_CONFIRM`] for `BurnJtag`, else 0.
        confirm: u32,
    },
    /// Test mode set.
    SetTestModeOk,
    /// Read the test mode.
    GetTestMode,
    /// The current test mode.
    TestMode(TestMode),
    /// Simulate a link event (§4.6.2).
    InjectEvent(LinkEvent),
    /// Event injected.
    InjectEventOk,
    /// The Net chip could not process a request (§3.4).
    Error {
        /// The Type of the failed request.
        request: Type,
        /// Why it failed.
        code: ErrorCode,
        /// Optional UTF-8 text.
        reason: &'a [u8],
    },
    /// A Type this version does not know, with its raw Value. The Net chip
    /// answers it with `Error` (§3.4).
    Unknown {
        /// The Type.
        ty: Type,
        /// The raw Value.
        value: &'a [u8],
    },
}

impl<'a> Message<'a> {
    /// Decodes the Value of a frame of Type `ty`. Bytes after the last field
    /// are ignored (§4), and an unknown Type gives [`Message::Unknown`].
    pub fn decode(ty: Type, value: &'a [u8]) -> Result<Self, DecodeError> {
        let mut r = Reader::new(value);
        Ok(match ty {
            Type::PING => Message::Ping,
            Type::PONG => Message::Pong,
            Type::SET_TRACK => Message::SetTrack {
                tid: r.tid()?,
                name: FullTrackName::decode(&mut r)?,
            },
            Type::SET_TRACK_OK => Message::SetTrackOk(r.tid()?),
            Type::CLEAR_TRACK => Message::ClearTrack(r.tid()?),
            Type::CLEAR_TRACK_OK => Message::ClearTrackOk(r.tid()?),
            Type::SUBSCRIBE => Message::Subscribe(r.tid()?),
            Type::SUBSCRIBE_OK => Message::SubscribeOk(r.tid()?),
            Type::UNSUBSCRIBE => Message::Unsubscribe(r.tid()?),
            Type::UNSUBSCRIBE_OK => Message::UnsubscribeOk(r.tid()?),
            Type::PAUSE => Message::Pause(r.tid()?),
            Type::PAUSE_OK => Message::PauseOk(r.tid()?),
            Type::UNPAUSE => Message::Unpause(r.tid()?),
            Type::UNPAUSE_OK => Message::UnpauseOk(r.tid()?),
            Type::PUBLISH => Message::Publish(r.tid()?),
            Type::PUBLISH_OK => Message::PublishOk(r.tid()?),
            Type::UNPUBLISH => Message::Unpublish(r.tid()?),
            Type::UNPUBLISH_OK => Message::UnpublishOk(r.tid()?),
            Type::SEND_OBJ => Message::SendObj(Object::decode(r)?),
            Type::SEND_OBJ_OK => Message::SendObjOk(r.tid()?),
            Type::FIND_MAIL => Message::FindMail,
            Type::MAIL => Message::Mail(Mail::decode(r)?),
            Type::RECV_OBJ => Message::RecvObj(r.tid()?),
            Type::OBJ => Message::Obj(Object::decode(r)?),
            Type::SUBSCRIBE_NAMESPACE => {
                Message::SubscribeNamespace(TrackNamespace::decode(&mut r)?)
            }
            Type::SUBSCRIBE_NAMESPACE_OK => Message::SubscribeNamespaceOk,
            Type::UNSUBSCRIBE_NAMESPACE => {
                Message::UnsubscribeNamespace(TrackNamespace::decode(&mut r)?)
            }
            Type::UNSUBSCRIBE_NAMESPACE_OK => Message::UnsubscribeNamespaceOk,
            Type::SUBSCRIBE_TRACKS => Message::SubscribeTracks {
                tid: r.tid()?,
                prefix: TrackNamespace::decode(&mut r)?,
            },
            Type::SUBSCRIBE_TRACKS_OK => Message::SubscribeTracksOk(r.tid()?),
            Type::GET_WIFI_STATUS => Message::GetWifiStatus,
            Type::WIFI_STATUS => Message::WifiStatus {
                status: Status(r.u8()?),
                rssi: r.i8()?,
                ssid: r.bytes()?,
            },
            Type::GET_MOQ_RELAY_STATS => Message::GetMoqRelayStats,
            Type::MOQ_RELAY_STATS => Message::MoqRelayStats(RelayStats {
                status: Status(r.u8()?),
                uptime: r.u32()?,
                sent: r.u32()?,
                received: r.u32()?,
                dropped: r.u32()?,
            }),
            Type::GET_LOGS => Message::GetLogs(LogLevel(r.u8()?)),
            Type::LOGS => Message::Logs {
                more: r.u8()? != 0,
                text: r.rest(),
            },
            Type::GET_METRICS => Message::GetMetrics,
            Type::METRICS => Message::Metrics(MetricList::decode(&mut r)?),
            Type::SET_WIFI_CONFIG => Message::SetWifiConfig {
                ssid: r.bytes()?,
                password: Secret(r.bytes()?),
            },
            Type::SET_WIFI_CONFIG_OK => Message::SetWifiConfigOk,
            Type::GET_WIFI_CONFIG => Message::GetWifiConfig,
            Type::WIFI_CONFIG => Message::WifiConfig { ssid: r.bytes()? },
            Type::SET_RELAY_CONFIG => Message::SetRelayConfig { url: r.bytes()? },
            Type::SET_RELAY_CONFIG_OK => Message::SetRelayConfigOk,
            Type::GET_RELAY_CONFIG => Message::GetRelayConfig,
            Type::RELAY_CONFIG => Message::RelayConfig { url: r.bytes()? },
            Type::SET_STORE_DATA => Message::SetStoreData {
                key: r.bytes()?,
                data: r.rest(),
            },
            Type::SET_STORE_DATA_OK => Message::SetStoreDataOk,
            Type::GET_STORE_DATA => Message::GetStoreData { key: r.bytes()? },
            Type::STORE_DATA => Message::StoreData { data: r.rest() },
            Type::SET_TEST_MODE => Message::SetTestMode {
                mode: TestMode(r.u8()?),
                confirm: r.u32()?,
            },
            Type::SET_TEST_MODE_OK => Message::SetTestModeOk,
            Type::GET_TEST_MODE => Message::GetTestMode,
            Type::TEST_MODE => Message::TestMode(TestMode(r.u8()?)),
            Type::INJECT_EVENT => Message::InjectEvent(LinkEvent(r.u8()?)),
            Type::INJECT_EVENT_OK => Message::InjectEventOk,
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
            Message::SetTrack { .. } => Type::SET_TRACK,
            Message::SetTrackOk(_) => Type::SET_TRACK_OK,
            Message::ClearTrack(_) => Type::CLEAR_TRACK,
            Message::ClearTrackOk(_) => Type::CLEAR_TRACK_OK,
            Message::Subscribe(_) => Type::SUBSCRIBE,
            Message::SubscribeOk(_) => Type::SUBSCRIBE_OK,
            Message::Unsubscribe(_) => Type::UNSUBSCRIBE,
            Message::UnsubscribeOk(_) => Type::UNSUBSCRIBE_OK,
            Message::Pause(_) => Type::PAUSE,
            Message::PauseOk(_) => Type::PAUSE_OK,
            Message::Unpause(_) => Type::UNPAUSE,
            Message::UnpauseOk(_) => Type::UNPAUSE_OK,
            Message::Publish(_) => Type::PUBLISH,
            Message::PublishOk(_) => Type::PUBLISH_OK,
            Message::Unpublish(_) => Type::UNPUBLISH,
            Message::UnpublishOk(_) => Type::UNPUBLISH_OK,
            Message::SendObj(_) => Type::SEND_OBJ,
            Message::SendObjOk(_) => Type::SEND_OBJ_OK,
            Message::FindMail => Type::FIND_MAIL,
            Message::Mail(_) => Type::MAIL,
            Message::RecvObj(_) => Type::RECV_OBJ,
            Message::Obj(_) => Type::OBJ,
            Message::SubscribeNamespace(_) => Type::SUBSCRIBE_NAMESPACE,
            Message::SubscribeNamespaceOk => Type::SUBSCRIBE_NAMESPACE_OK,
            Message::UnsubscribeNamespace(_) => Type::UNSUBSCRIBE_NAMESPACE,
            Message::UnsubscribeNamespaceOk => Type::UNSUBSCRIBE_NAMESPACE_OK,
            Message::SubscribeTracks { .. } => Type::SUBSCRIBE_TRACKS,
            Message::SubscribeTracksOk(_) => Type::SUBSCRIBE_TRACKS_OK,
            Message::GetWifiStatus => Type::GET_WIFI_STATUS,
            Message::WifiStatus { .. } => Type::WIFI_STATUS,
            Message::GetMoqRelayStats => Type::GET_MOQ_RELAY_STATS,
            Message::MoqRelayStats(_) => Type::MOQ_RELAY_STATS,
            Message::GetLogs(_) => Type::GET_LOGS,
            Message::Logs { .. } => Type::LOGS,
            Message::GetMetrics => Type::GET_METRICS,
            Message::Metrics(_) => Type::METRICS,
            Message::SetWifiConfig { .. } => Type::SET_WIFI_CONFIG,
            Message::SetWifiConfigOk => Type::SET_WIFI_CONFIG_OK,
            Message::GetWifiConfig => Type::GET_WIFI_CONFIG,
            Message::WifiConfig { .. } => Type::WIFI_CONFIG,
            Message::SetRelayConfig { .. } => Type::SET_RELAY_CONFIG,
            Message::SetRelayConfigOk => Type::SET_RELAY_CONFIG_OK,
            Message::GetRelayConfig => Type::GET_RELAY_CONFIG,
            Message::RelayConfig { .. } => Type::RELAY_CONFIG,
            Message::SetStoreData { .. } => Type::SET_STORE_DATA,
            Message::SetStoreDataOk => Type::SET_STORE_DATA_OK,
            Message::GetStoreData { .. } => Type::GET_STORE_DATA,
            Message::StoreData { .. } => Type::STORE_DATA,
            Message::SetTestMode { .. } => Type::SET_TEST_MODE,
            Message::SetTestModeOk => Type::SET_TEST_MODE_OK,
            Message::GetTestMode => Type::GET_TEST_MODE,
            Message::TestMode(_) => Type::TEST_MODE,
            Message::InjectEvent(_) => Type::INJECT_EVENT,
            Message::InjectEventOk => Type::INJECT_EVENT_OK,
            Message::Error { .. } => Type::ERROR,
            Message::Unknown { ty, .. } => *ty,
        }
    }

    /// The exact size of the encoded Value, so a frame's Length is known
    /// before anything is written.
    pub fn encoded_len(&self) -> usize {
        match self {
            Message::Ping
            | Message::Pong
            | Message::FindMail
            | Message::GetWifiStatus
            | Message::GetMoqRelayStats
            | Message::GetMetrics
            | Message::SetWifiConfigOk
            | Message::GetWifiConfig
            | Message::SetRelayConfigOk
            | Message::GetRelayConfig
            | Message::SetStoreDataOk
            | Message::SetTestModeOk
            | Message::GetTestMode
            | Message::InjectEventOk
            | Message::SubscribeNamespaceOk
            | Message::UnsubscribeNamespaceOk => 0,
            Message::SetTrackOk(_)
            | Message::ClearTrack(_)
            | Message::ClearTrackOk(_)
            | Message::Subscribe(_)
            | Message::SubscribeOk(_)
            | Message::Unsubscribe(_)
            | Message::UnsubscribeOk(_)
            | Message::Pause(_)
            | Message::PauseOk(_)
            | Message::Unpause(_)
            | Message::UnpauseOk(_)
            | Message::Publish(_)
            | Message::PublishOk(_)
            | Message::Unpublish(_)
            | Message::UnpublishOk(_)
            | Message::SendObjOk(_)
            | Message::RecvObj(_)
            | Message::SubscribeTracksOk(_) => 2,
            Message::SetTrack { name, .. } => 2 + name.encoded_len(),
            Message::SubscribeTracks { prefix, .. } => 2 + prefix.encoded_len(),
            Message::SubscribeNamespace(prefix) | Message::UnsubscribeNamespace(prefix) => {
                prefix.encoded_len()
            }
            Message::SendObj(obj) | Message::Obj(obj) => Object::HEADER_LEN + obj.data.len(),
            Message::Mail(mail) => Mail::HEADER_LEN + mail.event.data_len(),
            Message::WifiStatus { ssid, .. } => 2 + bytes_len(ssid),
            Message::MoqRelayStats(_) => RelayStats::LEN,
            Message::GetLogs(_) | Message::TestMode(_) | Message::InjectEvent(_) => 1,
            Message::Logs { text, .. } => 1 + text.len(),
            Message::Metrics(list) => list.encoded_len(),
            Message::SetWifiConfig { ssid, password } => bytes_len(ssid) + bytes_len(password.0),
            Message::WifiConfig { ssid } => bytes_len(ssid),
            Message::SetRelayConfig { url } | Message::RelayConfig { url } => bytes_len(url),
            Message::SetStoreData { key, data } => bytes_len(key) + data.len(),
            Message::GetStoreData { key } => bytes_len(key),
            Message::StoreData { data } => data.len(),
            Message::SetTestMode { .. } => 5,
            Message::Error { reason, .. } => 4 + reason.len(),
            Message::Unknown { value, .. } => value.len(),
        }
    }

    /// Writes the Value. Writes exactly [`encoded_len`](Message::encoded_len)
    /// bytes.
    pub fn encode(&self, w: &mut Writer<'_>) -> Result<(), EncodeError> {
        match self {
            Message::Ping
            | Message::Pong
            | Message::FindMail
            | Message::GetWifiStatus
            | Message::GetMoqRelayStats
            | Message::GetMetrics
            | Message::SetWifiConfigOk
            | Message::GetWifiConfig
            | Message::SetRelayConfigOk
            | Message::GetRelayConfig
            | Message::SetStoreDataOk
            | Message::SetTestModeOk
            | Message::GetTestMode
            | Message::InjectEventOk
            | Message::SubscribeNamespaceOk
            | Message::UnsubscribeNamespaceOk => Ok(()),
            Message::SetTrackOk(tid)
            | Message::ClearTrack(tid)
            | Message::ClearTrackOk(tid)
            | Message::Subscribe(tid)
            | Message::SubscribeOk(tid)
            | Message::Unsubscribe(tid)
            | Message::UnsubscribeOk(tid)
            | Message::Pause(tid)
            | Message::PauseOk(tid)
            | Message::Unpause(tid)
            | Message::UnpauseOk(tid)
            | Message::Publish(tid)
            | Message::PublishOk(tid)
            | Message::Unpublish(tid)
            | Message::UnpublishOk(tid)
            | Message::SendObjOk(tid)
            | Message::RecvObj(tid)
            | Message::SubscribeTracksOk(tid) => w.tid(*tid),
            Message::SetTrack { tid, name } => {
                w.tid(*tid)?;
                name.encode(w)
            }
            Message::SubscribeTracks { tid, prefix } => {
                w.tid(*tid)?;
                prefix.encode(w)
            }
            Message::SendObj(obj) | Message::Obj(obj) => obj.encode(w),
            Message::SubscribeNamespace(prefix) | Message::UnsubscribeNamespace(prefix) => {
                prefix.encode(w)
            }
            Message::Mail(mail) => mail.encode(w),
            Message::WifiStatus { status, rssi, ssid } => {
                w.u8(status.0)?;
                w.i8(*rssi)?;
                w.bytes(ssid)
            }
            Message::MoqRelayStats(stats) => stats.encode(w),
            Message::GetLogs(level) => w.u8(level.0),
            Message::Logs { more, text } => {
                w.u8(u8::from(*more))?;
                w.put(text)
            }
            Message::Metrics(list) => list.encode(w),
            Message::SetWifiConfig { ssid, password } => {
                w.bytes(ssid)?;
                w.bytes(password.0)
            }
            Message::WifiConfig { ssid } => w.bytes(ssid),
            Message::SetRelayConfig { url } | Message::RelayConfig { url } => w.bytes(url),
            Message::SetStoreData { key, data } => {
                w.bytes(key)?;
                w.put(data)
            }
            Message::GetStoreData { key } => w.bytes(key),
            Message::StoreData { data } => w.put(data),
            Message::SetTestMode { mode, confirm } => {
                w.u8(mode.0)?;
                w.u32(*confirm)
            }
            Message::TestMode(mode) => w.u8(mode.0),
            Message::InjectEvent(event) => w.u8(event.0),
            Message::Error {
                request,
                code,
                reason,
            } => {
                w.u16(request.0)?;
                w.u16(code.0)?;
                w.put(reason)
            }
            Message::Unknown { value, .. } => w.put(value),
        }
    }
}

/// A MoQ object, in `SendObj` and `Obj` (§4.3.8, §4.3.10).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Object<'a> {
    /// The track.
    pub tid: Tid,
    /// The MoQ Group ID.
    pub group: u64,
    /// The MoQ Object ID.
    pub object: u64,
    /// The payload, at most [`MAX_OBJECT_DATA`](crate::MAX_OBJECT_DATA)
    /// bytes.
    pub data: &'a [u8],
}

impl<'a> Object<'a> {
    /// TID, Group ID and Object ID.
    const HEADER_LEN: usize = 18;

    fn decode(mut r: Reader<'a>) -> Result<Self, DecodeError> {
        Ok(Object {
            tid: r.tid()?,
            group: r.u64()?,
            object: r.u64()?,
            data: r.rest(),
        })
    }

    fn encode(&self, w: &mut Writer<'_>) -> Result<(), EncodeError> {
        w.tid(self.tid)?;
        w.u64(self.group)?;
        w.u64(self.object)?;
        w.put(self.data)
    }
}

/// A mailbox event, the answer to `FindMail` (§5.2).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Mail<'a> {
    /// Events still queued after this one.
    pub pending: u16,
    /// The track the event is about, if any.
    pub tid: Option<Tid>,
    /// What happened.
    pub event: MailEvent<'a>,
}

impl<'a> Mail<'a> {
    /// Pending, Event and TID.
    const HEADER_LEN: usize = 6;

    fn decode(mut r: Reader<'a>) -> Result<Self, DecodeError> {
        let pending = r.u16()?;
        let kind = r.u16()?;
        let tid = Tid::new(r.u16()?);
        let data = r.rest();
        let mut r = Reader::new(data);
        let event = match kind {
            MailEvent::NONE => MailEvent::None,
            MailEvent::OBJECT_AVAILABLE => MailEvent::ObjectAvailable,
            MailEvent::SUBSCRIPTION_ENDED => MailEvent::SubscriptionEnded(Reason(r.u16()?)),
            MailEvent::WIFI_STATUS => MailEvent::WifiStatus(Status(r.u8()?)),
            MailEvent::RELAY_STATUS => MailEvent::RelayStatus(Status(r.u8()?)),
            MailEvent::PUBLISH_READY => MailEvent::PublishReady,
            MailEvent::PUBLISH_ENDED => MailEvent::PublishEnded(Reason(r.u16()?)),
            MailEvent::CURRENT_TIME => MailEvent::CurrentTime(r.u64()?),
            MailEvent::TRACK_AVAILABLE => MailEvent::TrackAvailable(FullTrackName::decode(&mut r)?),
            kind => MailEvent::Unknown { kind, data },
        };
        Ok(Mail {
            pending,
            tid,
            event,
        })
    }

    fn encode(&self, w: &mut Writer<'_>) -> Result<(), EncodeError> {
        w.u16(self.pending)?;
        w.u16(self.event.kind())?;
        w.u16(self.tid.map_or(0, Tid::get))?;
        match self.event {
            MailEvent::None | MailEvent::ObjectAvailable | MailEvent::PublishReady => Ok(()),
            MailEvent::SubscriptionEnded(reason) | MailEvent::PublishEnded(reason) => {
                w.u16(reason.0)
            }
            MailEvent::WifiStatus(status) | MailEvent::RelayStatus(status) => w.u8(status.0),
            MailEvent::CurrentTime(unix_ms) => w.u64(unix_ms),
            MailEvent::TrackAvailable(name) => name.encode(w),
            MailEvent::Unknown { data, .. } => w.put(data),
        }
    }
}

/// The kind of mailbox event and its Event Data (§5.3).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MailEvent<'a> {
    /// The mailbox is empty.
    None,
    /// An object arrived on the track; fetch it with `RecvObj`.
    ObjectAvailable,
    /// The subscription ended without the UI asking.
    SubscriptionEnded(Reason),
    /// Wi-Fi went up or down.
    WifiStatus(Status),
    /// The relay connection went up or down.
    RelayStatus(Status),
    /// The relay accepted the publication; `SendObj` may now be used.
    PublishReady,
    /// The publication was rejected or ended.
    PublishEnded(Reason),
    /// The real time, in milliseconds since 1970 (UTC).
    CurrentTime(u64),
    /// A track under a prefix of a `SubscribeNamespace` (§4.3.11). The mail's
    /// TID is 0: the UI binds a TID itself if it wants the track. The name
    /// borrows the frame.
    TrackAvailable(FullTrackName<'a>),
    /// An event this version does not know. The UI ignores it (§5.3).
    Unknown {
        /// The Event value.
        kind: u16,
        /// The raw Event Data.
        data: &'a [u8],
    },
}

impl MailEvent<'_> {
    const NONE: u16 = 0x0000;
    const OBJECT_AVAILABLE: u16 = 0x0001;
    const SUBSCRIPTION_ENDED: u16 = 0x0002;
    const WIFI_STATUS: u16 = 0x0003;
    const RELAY_STATUS: u16 = 0x0004;
    const PUBLISH_READY: u16 = 0x0005;
    const PUBLISH_ENDED: u16 = 0x0006;
    const CURRENT_TIME: u16 = 0x0007;
    const TRACK_AVAILABLE: u16 = 0x0008;

    /// The Event value on the wire.
    pub const fn kind(&self) -> u16 {
        match self {
            MailEvent::None => Self::NONE,
            MailEvent::ObjectAvailable => Self::OBJECT_AVAILABLE,
            MailEvent::SubscriptionEnded(_) => Self::SUBSCRIPTION_ENDED,
            MailEvent::WifiStatus(_) => Self::WIFI_STATUS,
            MailEvent::RelayStatus(_) => Self::RELAY_STATUS,
            MailEvent::PublishReady => Self::PUBLISH_READY,
            MailEvent::PublishEnded(_) => Self::PUBLISH_ENDED,
            MailEvent::CurrentTime(_) => Self::CURRENT_TIME,
            MailEvent::TrackAvailable(_) => Self::TRACK_AVAILABLE,
            MailEvent::Unknown { kind, .. } => *kind,
        }
    }

    fn data_len(&self) -> usize {
        match self {
            MailEvent::None | MailEvent::ObjectAvailable | MailEvent::PublishReady => 0,
            MailEvent::SubscriptionEnded(_) | MailEvent::PublishEnded(_) => 2,
            MailEvent::WifiStatus(_) | MailEvent::RelayStatus(_) => 1,
            MailEvent::CurrentTime(_) => 8,
            MailEvent::TrackAvailable(name) => name.encoded_len(),
            MailEvent::Unknown { data, .. } => data.len(),
        }
    }
}

/// The relay counters in `MoqRelayStats` (§4.4.2).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RelayStats {
    /// Whether the relay connection is up.
    pub status: Status,
    /// Seconds since the connection came up, 0 when down.
    pub uptime: u32,
    /// Objects sent to the relay.
    pub sent: u32,
    /// Objects received from the relay.
    pub received: u32,
    /// Received objects dropped because the UI did not fetch them in time.
    pub dropped: u32,
}

impl RelayStats {
    const LEN: usize = 17;

    fn encode(&self, w: &mut Writer<'_>) -> Result<(), EncodeError> {
        w.u8(self.status.0)?;
        w.u32(self.uptime)?;
        w.u32(self.sent)?;
        w.u32(self.received)?;
        w.u32(self.dropped)
    }
}

/// One entry of `Metrics` (§4.4.4).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Metric {
    /// Which metric. IDs are not assigned yet (§8, item 7).
    pub id: u16,
    /// Its value.
    pub value: u32,
}

/// The list in `Metrics`: a view over the frame when decoded, or the
/// caller's slice when sending.
#[derive(Clone, Copy)]
pub struct MetricList<'a>(Metrics<'a>);

#[derive(Clone, Copy)]
enum Metrics<'a> {
    /// `6 * count` encoded bytes.
    Wire(&'a [u8]),
    Items(&'a [Metric]),
}

impl<'a> MetricList<'a> {
    const ENTRY_LEN: usize = 6;

    /// A list to send.
    pub const fn new(items: &'a [Metric]) -> Self {
        MetricList(Metrics::Items(items))
    }

    fn decode(r: &mut Reader<'a>) -> Result<Self, DecodeError> {
        let count = usize::from(r.u8()?);
        Ok(MetricList(Metrics::Wire(r.take(count * Self::ENTRY_LEN)?)))
    }

    /// The number of metrics.
    pub fn len(&self) -> usize {
        match self.0 {
            Metrics::Wire(bytes) => bytes.len() / Self::ENTRY_LEN,
            Metrics::Items(items) => items.len(),
        }
    }

    /// True if there are none.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// The metric at `index`.
    pub fn get(&self, index: usize) -> Option<Metric> {
        match self.0 {
            Metrics::Wire(bytes) => {
                let mut r = Reader::new(bytes.get(index.checked_mul(Self::ENTRY_LEN)?..)?);
                Some(Metric {
                    id: r.u16().ok()?,
                    value: r.u32().ok()?,
                })
            }
            Metrics::Items(items) => items.get(index).copied(),
        }
    }

    /// The metrics, in order.
    pub fn iter(&self) -> impl Iterator<Item = Metric> + 'a {
        let list = *self;
        (0..list.len()).filter_map(move |i| list.get(i))
    }

    fn encoded_len(&self) -> usize {
        1usize.saturating_add(self.len().saturating_mul(Self::ENTRY_LEN))
    }

    fn encode(&self, w: &mut Writer<'_>) -> Result<(), EncodeError> {
        w.u8(u8::try_from(self.len()).map_err(|_| EncodeError::TooLong)?)?;
        for metric in self.iter() {
            w.u16(metric.id)?;
            w.u32(metric.value)?;
        }
        Ok(())
    }
}

impl PartialEq for MetricList<'_> {
    fn eq(&self, other: &Self) -> bool {
        self.iter().eq(other.iter())
    }
}

impl Eq for MetricList<'_> {}

impl fmt::Debug for MetricList<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_list().entries(self.iter()).finish()
    }
}

/// A secret, such as the Wi-Fi password. Its `Debug` output is `***`, so it
/// cannot end up in a log by accident.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Secret<'a>(pub &'a [u8]);

impl fmt::Debug for Secret<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("***")
    }
}

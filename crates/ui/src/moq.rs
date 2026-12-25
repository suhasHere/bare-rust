//! # MoQ Module
//!
//! The MoQ requests that tasks make of the NET CPU, using the terminology of
//! [MOQT](https://datatracker.ietf.org/doc/draft-ietf-moq-transport/) and
//! [MOCHA chat](https://datatracker.ietf.org/doc/draft-jennings-moq-mocha-chat/).
//!
//! `MoqSetupChannel` asks for a full track name to be published or subscribed to, or for
//! the objects of every track under a namespace prefix, and says where the name came from.
//! NetLink gives it a channel id, which is then used as shorthand for the name in all the
//! other messages. The channel id says nothing about the track: the name of a channel is
//! kept by NetLink.
//! `MoqSubscribeNamespace` asks NET for the tracks under a namespace prefix: NetLink gives
//! each one it learns of a channel too, and subscribes to it.
//!
//! There are `netlink_task::MAX_CHANNELS` channels. When they are all in use, a track takes
//! the channel of the oldest track from a less important `TrackSource`, if there is one.
//!
//! The NetLink task carries these over HALO (`doc/halo-protocol.md`), where a channel is
//! a TID (§4.1): channel `n` is TID `n + 1`, as TID 0 means no track.
//!
//! | Request or message      | Direction | HALO                                            |
//! |-------------------------|-----------|-------------------------------------------------|
//! | `MoqSetupChannel`       | UI to NET | `ClearTrack`, `SetTrack`, `Publish`/`Subscribe` |
//! |                         |           | or `ClearTrack`, `SubscribeTracks`              |
//! | `MoqSubscribeNamespace` | UI to NET | `SubscribeNamespace`                            |
//! | `MoqPublishObject`      | UI to NET | `SendObj`                                       |
//! | `MoqRelayStatus`        | NET to UI | `RelayStatus` mail                              |
//! | `MoqChannelStatus`      | NET to UI | `PublishReady`, `SubscribeOk`, an end, an error |
//! | (a new channel)         | NET to UI | `TrackAvailable` mail                           |
//! | `MoqObject`             | NET to UI | `ObjectAvailable` mail, then `RecvObj`          |
//!
//! See `tasks::netlink_task::setup_channel`, `tasks::netlink_task::subscribe_namespace` and
//! `tasks::netlink_task::publish_object`.

/// The most fields in a track namespace. MOQT allows 32.
pub const MAX_NAMESPACE_FIELDS: usize = 10;

/// The most bytes in each field of a track namespace.
pub const MAX_NAMESPACE_FIELD_SIZE: usize = 16;

/// The most bytes in a track name.
pub const MAX_TRACK_NAME_SIZE: usize = 32;

/// The most bytes in the payload of an object: a compressed roster or chat message (`json.rs`).
/// HALO allows up to `halo::MAX_OBJECT_DATA`.
///
/// TODO NET drops objects with more than 200 bytes, until its limit is changed too
pub const MAX_PAYLOAD_SIZE: usize = 227;

// The longest full track name has to fit in a HALO `SetTrack` (§4.1), so the longest
// prefix fits in a `SubscribeTracks` too, and the longest payload in a `SendObj` (§4.3.8).
const _: () = assert!(
    1 + MAX_NAMESPACE_FIELDS * (2 + MAX_NAMESPACE_FIELD_SIZE) + 2 + MAX_TRACK_NAME_SIZE
        <= halo::MAX_VALUE - 2
);
const _: () = assert!(MAX_PAYLOAD_SIZE <= halo::MAX_OBJECT_DATA);

/// What a channel is used for.
#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub enum MoqChannelType {
    /// This device publishes objects on one track.
    Publish,
    /// This device subscribes to one track.
    Subscribe,
    /// This device gets the objects of all the tracks under a namespace prefix, on the one
    /// channel. There is no track name, and the objects do not say which track they are from.
    SubscribeTracks,
}

/// The state of a channel, as reported by NET in `MoqChannelStatus`.
#[derive(Debug, Copy, Clone, PartialEq, Eq)]
#[repr(u8)]
pub enum MoqChannelState {
    Unused = 0,
    Pending = 1,
    Ready = 2,
    Error = 3,
}

/// Where a track to publish or subscribe to came from, least important first. When every
/// channel is in use, a new track takes the channel of a track from a less important source.
#[derive(Debug, Copy, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub enum TrackSource {
    /// Found at run time, from the roster of a device or reported by NET under a namespace
    /// that was subscribed to, so someone publishes it.
    Discovered,
    /// From the configuration of this device.
    Config,
    /// The track that this device publishes.
    Own,
}

/// Panics if there are too many fields in a track namespace, or a field has a bad size.
fn check_namespace(namespace: &[&[u8]]) {
    assert!(
        namespace.len() <= MAX_NAMESPACE_FIELDS,
        "too many track namespace fields"
    );
    for field in namespace {
        assert!(!field.is_empty(), "empty track namespace field");
        assert!(
            field.len() <= MAX_NAMESPACE_FIELD_SIZE,
            "track namespace field too long"
        );
    }
}

/// A track namespace and a track name, which together identify a track.
/// The sizes are checked by `new`, so this always fits in a message.
#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub struct FullTrackName<'a> {
    namespace: &'a [&'a [u8]],
    name: &'a [u8],
}

impl<'a> FullTrackName<'a> {
    /// `namespace` has the track namespace fields in order. MOQT allows it to have no
    /// fields, but does not allow a field or the track name to be empty. HALO needs at
    /// least one field (§4.1), so NET reports a channel with none as an error.
    ///
    /// Panics if there are too many fields, or if a field or the track name has a bad size.
    pub fn new(namespace: &'a [&'a [u8]], name: &'a [u8]) -> Self {
        check_namespace(namespace);
        assert!(!name.is_empty(), "empty track name");
        assert!(name.len() <= MAX_TRACK_NAME_SIZE, "track name too long");
        FullTrackName { namespace, name }
    }

    /// A namespace prefix without a track name, for a `SubscribeTracks` channel. HALO needs
    /// at least one field (§4.1).
    ///
    /// Panics if there are no fields or too many, or if a field has a bad size.
    pub fn prefix(namespace: &'a [&'a [u8]]) -> Self {
        assert!(!namespace.is_empty(), "empty track namespace");
        check_namespace(namespace);
        FullTrackName {
            namespace,
            name: &[],
        }
    }

    /// The track namespace fields, in order.
    pub fn namespace(&self) -> &'a [&'a [u8]] {
        self.namespace
    }

    /// The track name, which is empty for a prefix.
    pub fn name(&self) -> &'a [u8] {
        self.name
    }
}

/// Asks NET to publish a full track name or subscribe to it, or to get the objects of all
/// the tracks under a prefix. NetLink gives it a channel id, to use in the other messages,
/// and reports how it went with `MoqChannelStatus`.
#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub struct MoqSetupChannel<'a> {
    channel_type: MoqChannelType,
    track: FullTrackName<'a>,
    source: TrackSource,
}

impl<'a> MoqSetupChannel<'a> {
    /// `track` is a prefix, from `FullTrackName::prefix`, for `SubscribeTracks`, and a full
    /// track name for the other channel types.
    ///
    /// Panics if it is not.
    pub fn new(
        channel_type: MoqChannelType,
        track: FullTrackName<'a>,
        source: TrackSource,
    ) -> Self {
        if channel_type == MoqChannelType::SubscribeTracks {
            assert!(track.name.is_empty(), "subscribe tracks with a track name");
        } else {
            assert!(!track.name.is_empty(), "empty track name");
        }
        MoqSetupChannel {
            channel_type,
            track,
            source,
        }
    }

    pub fn source(&self) -> TrackSource {
        self.source
    }

    pub fn channel_type(&self) -> MoqChannelType {
        self.channel_type
    }

    pub fn track(&self) -> FullTrackName<'a> {
        self.track
    }
}

/// Asks NET for every track whose namespace starts with `namespace`, such as the tracks
/// of everyone in a chat room. NetLink sets up a `Subscribe` channel for each track that
/// NET reports, and tells the other tasks with `MoqChannelStatus`.
#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub struct MoqSubscribeNamespace<'a> {
    namespace: &'a [&'a [u8]],
}

impl<'a> MoqSubscribeNamespace<'a> {
    /// Panics if there are no fields or too many, or if a field has a bad size.
    pub fn new(namespace: &'a [&'a [u8]]) -> Self {
        assert!(!namespace.is_empty(), "empty track namespace");
        check_namespace(namespace);
        MoqSubscribeNamespace { namespace }
    }

    /// The fields of the namespace prefix, in order.
    pub fn namespace(&self) -> &'a [&'a [u8]] {
        self.namespace
    }
}

/// Asks NET to publish one object on the track that `channel_id` was set up for.
#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub struct MoqPublishObject<'a> {
    channel_id: u16,
    group_id: u64,
    object_id: u64,
    payload: &'a [u8],
}

impl<'a> MoqPublishObject<'a> {
    /// Panics if the payload is longer than `MAX_PAYLOAD_SIZE`.
    pub fn new(channel_id: u16, group_id: u64, object_id: u64, payload: &'a [u8]) -> Self {
        assert!(payload.len() <= MAX_PAYLOAD_SIZE, "payload too long");
        MoqPublishObject {
            channel_id,
            group_id,
            object_id,
            payload,
        }
    }

    pub fn channel_id(&self) -> u16 {
        self.channel_id
    }

    pub fn group_id(&self) -> u64 {
        self.group_id
    }

    pub fn object_id(&self) -> u64 {
        self.object_id
    }

    pub fn payload(&self) -> &'a [u8] {
        self.payload
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_full_track_name() {
        let track = FullTrackName::new(&[b"mocha_v1", b"acme"], b"msg");
        assert_eq!(track.namespace(), [&b"mocha_v1"[..], b"acme"]);
        assert_eq!(track.name(), b"msg");
        // no namespace fields
        assert!(FullTrackName::new(&[], b"x").namespace().is_empty());
        // the longest one
        FullTrackName::new(&[&[b'n'; 16][..]; 10], &[b't'; 32]);
    }

    #[test]
    #[should_panic(expected = "too many track namespace fields")]
    fn test_too_many_namespace_fields() {
        FullTrackName::new(&[&b"a"[..]; 11], b"t");
    }

    #[test]
    #[should_panic(expected = "track namespace field too long")]
    fn test_long_namespace_field() {
        FullTrackName::new(&[b"a", &[1; 17]], b"t");
    }

    #[test]
    #[should_panic(expected = "empty track namespace field")]
    fn test_empty_namespace_field() {
        FullTrackName::new(&[b"a", b""], b"t");
    }

    #[test]
    #[should_panic(expected = "track name too long")]
    fn test_long_track_name() {
        FullTrackName::new(&[b"a"], &[2; 33]);
    }

    #[test]
    #[should_panic(expected = "empty track name")]
    fn test_empty_track_name() {
        FullTrackName::new(&[b"a"], b"");
    }

    #[test]
    fn test_setup_channel() {
        let track = FullTrackName::new(&[b"mocha_v1"], b"msg");
        let setup = MoqSetupChannel::new(MoqChannelType::Subscribe, track, TrackSource::Config);
        assert_eq!(setup.channel_type(), MoqChannelType::Subscribe);
        assert_eq!(setup.track(), track);
        assert_eq!(setup.source(), TrackSource::Config);

        let prefix = FullTrackName::prefix(&[b"mocha_v1", b"roster"]);
        assert_eq!(prefix.name(), b"");
        let setup = MoqSetupChannel::new(MoqChannelType::SubscribeTracks, prefix, TrackSource::Own);
        assert_eq!(setup.track().namespace().len(), 2);
    }

    #[test]
    #[should_panic(expected = "subscribe tracks with a track name")]
    fn test_subscribe_tracks_with_track_name() {
        let track = FullTrackName::new(&[b"mocha_v1"], b"msg");
        MoqSetupChannel::new(MoqChannelType::SubscribeTracks, track, TrackSource::Own);
    }

    #[test]
    #[should_panic(expected = "empty track name")]
    fn test_subscribe_to_a_prefix() {
        let prefix = FullTrackName::prefix(&[b"mocha_v1"]);
        MoqSetupChannel::new(MoqChannelType::Subscribe, prefix, TrackSource::Own);
    }

    #[test]
    #[should_panic(expected = "empty track namespace")]
    fn test_empty_prefix() {
        FullTrackName::prefix(&[]);
    }

    #[test]
    fn test_track_sources_in_order() {
        use TrackSource::*;
        assert!(Discovered < Config && Config < Own);
    }

    #[test]
    fn test_subscribe_namespace() {
        let room: [&[u8]; 2] = [b"mocha_v1", b"general"];
        assert_eq!(MoqSubscribeNamespace::new(&room).namespace(), room);
        // the longest one
        MoqSubscribeNamespace::new(&[&[b'n'; 16][..]; 10]);
    }

    #[test]
    #[should_panic(expected = "empty track namespace")]
    fn test_subscribe_no_namespace() {
        MoqSubscribeNamespace::new(&[]);
    }

    #[test]
    #[should_panic(expected = "too many track namespace fields")]
    fn test_subscribe_long_namespace() {
        MoqSubscribeNamespace::new(&[&b"a"[..]; 11]);
    }

    #[test]
    fn test_publish_object() {
        let publish = MoqPublishObject::new(0x0102, 3, 4, b"Hi");
        assert_eq!(publish.channel_id(), 0x0102);
        assert_eq!((publish.group_id(), publish.object_id()), (3, 4));
        assert_eq!(publish.payload(), b"Hi");
        // no payload, and the longest payload
        assert!(MoqPublishObject::new(1, 2, 3, b"").payload().is_empty());
        assert_eq!(
            MoqPublishObject::new(1, 2, 3, &[b'p'; MAX_PAYLOAD_SIZE])
                .payload()
                .len(),
            MAX_PAYLOAD_SIZE
        );
    }

    #[test]
    #[should_panic(expected = "payload too long")]
    fn test_long_payload() {
        MoqPublishObject::new(1, 2, 3, &[0; MAX_PAYLOAD_SIZE + 1]);
    }
}

//! The `chat_mocha_task` module contains the implementation of the MOCHA task.
//!
//! This task sets up the MoQ channels used for
//! [MOCHA chat](https://datatracker.ietf.org/doc/draft-jennings-moq-mocha-chat/) and keeps
//! track of their state. It publishes two tracks of this device: its chat track, with the text
//! that the user enters, and its roster track, which tells the others about it. It gets the
//! rosters of everyone in the room on one channel, and subscribes to the chat tracks of the
//! others, which it gets three ways:
//! - from the roster of each device;
//! - from the configuration;
//! - from NET, which reports the tracks under the namespace of the room.
//!
//! NetLink gives each track a channel. It prints the objects that NET passes on, with the
//! id of the sender in front, such as `3< Hello`.
//! The NetLink task carries the requests to NET.

use super::{Task, TaskData};
use crate::clock::Clock;
use crate::json::{
    CHAT_TYPE_EDIT, CHAT_TYPE_TEXT, Chat, Roster, RosterStatus, Scheme, decode_compressed_chat,
    decode_compressed_roster, encode_compressed_chat, encode_compressed_roster, push_integer,
};
use crate::metrics::Metrics;
use crate::moq::{
    FullTrackName, MAX_PAYLOAD_SIZE, MoqChannelState, MoqChannelType, MoqPublishObject,
    MoqSetupChannel, MoqSubscribeNamespace, TrackSource,
};
use crate::msg::Msg;
use crate::tasks::TaskInfo;
use crate::tasks::netlink_task;
use hal::timer::{self, MicroSeconds};
use nstd::vec::Vec;
use nstd::{error, info, warn};

/// Structure representing the MOCHA task.
pub struct ChatMochaTask {}

/// The number of channels. Channel ids are the index in the array of channels.
const NUM_CHANNELS: usize = netlink_task::MAX_CHANNELS;

/// How often the roster is published, in ms. A device that connects later may not get the ones
/// from before that.
const ROSTER_INTERVAL_MS: u64 = 30_000;

/// Other tracks to subscribe to, as namespace and track name.
/// TODO get these from the configuration
const CONFIG_TRACKS: &[(&[&[u8]], &[u8])] = &[];

/// Printed in front of the text that the user enters.
const OUTBOUND_PREFIX: &[u8] = b"> ";

/// How the roster and chat messages of this device are sent. Both schemes can be received.
/// Devices with firmware that can not decode `Scheme::A` can not read what is sent with it.
const SEND_SCHEME: Scheme = Scheme::A;

/// Printed in front of messages when they come from the relay, after the id of the sender
const INBOUND_PREFIX: &[u8] = b"< ";

// The fields of the track namespaces, from sections 3.2 and 8.1 of the MOCHA chat draft. The
// client id is the last one.
// TODO get these from the configuration
const PROVIDER: &[u8] = b"quicr.org";
const ORG_ID: &[u8] = b"acme";
const TEAM_ID: &[u8] = b"engineering";
const CHANNEL_ID: &[u8] = b"general";

/// The namespace of the chat room: the namespace of every chat channel in it, without the
/// client id at the end. NET reports the tracks of everyone in the room under it.
const ROOM: [&[u8]; 6] = [b"mocha_v1", PROVIDER, ORG_ID, b"chat", TEAM_ID, CHANNEL_ID];

/// The namespace of the roster of the room: the namespace of every roster track in it,
/// without the client id at the end. The rosters of everyone in the room are got with it.
const ROSTER: [&[u8]; 6] = [
    b"mocha_v1",
    PROVIDER,
    ORG_ID,
    b"roster",
    TEAM_ID,
    CHANNEL_ID,
];

/// Start of the name of a chat track. The device id follows it.
const CHAT_NAME_PREFIX: &[u8] = b"msg_v1_";

/// Start of the name of a roster track. The device id follows it.
const ROSTER_NAME_PREFIX: &[u8] = b"user_";

/// The longest start of a track name
const MAX_NAME_PREFIX: usize = 7;
const _: () = assert!(CHAT_NAME_PREFIX.len() <= MAX_NAME_PREFIX);
const _: () = assert!(ROSTER_NAME_PREFIX.len() <= MAX_NAME_PREFIX);

/// Start of the display name of a device. The device id follows it.
const DISPLAY_NAME_PREFIX: &[u8] = b"Device ";

/// The most digits in a device id
const MAX_ID_DIGITS: usize = 10;

/// The longest display name
const MAX_DISPLAY_NAME_SIZE: usize = DISPLAY_NAME_PREFIX.len() + MAX_ID_DIGITS;

/// Size of a device id in hex
const HEX_ID_SIZE: usize = 8;

#[derive(Copy, Clone)]
struct Channel {
    state: MoqChannelState,
}

pub struct Data {
    channels: [Channel; NUM_CHANNELS],
    /// The id of this device, from when the relay last became ready.
    device_id: u32,
    /// The channel of the chat track of this device, or `None` if it can not publish.
    publish_channel: Option<u16>,
    /// The channel of the roster track of this device, or `None` if it has none.
    roster_channel: Option<u16>,
    /// The channel that gets the rosters of everyone in the room, or `None` if it has none.
    rosters_channel: Option<u16>,
    /// When the roster was last published on this connection to the relay, in ms since 1970,
    /// or `None` if it was not.
    roster_sent_ms: Option<u64>,
    /// When this device first published the roster, in ms since 1970.
    joined_at_ms: Option<u64>,
    clock: Clock,
    /// The group of the last object published on the chat channel.
    group_id: u64,
    /// The id for the next object in that group.
    next_object_id: u64,
}

impl Data {
    /// Creates a new `Data` instance where no channel is used.
    pub const fn new() -> Self {
        Data {
            channels: [Channel {
                state: MoqChannelState::Unused,
            }; NUM_CHANNELS],
            device_id: 0,
            publish_channel: None,
            roster_channel: None,
            rosters_channel: None,
            roster_sent_ms: None,
            joined_at_ms: None,
            clock: Clock::new(),
            group_id: 0,
            next_object_id: 0,
        }
    }

    /// Sets the state of a channel. The channel id can come from the NET CPU, so one that
    /// is too big is ignored.
    /// A channel that is no longer used is no longer one to publish on.
    fn set_state(&mut self, channel_id: u16, state: MoqChannelState) {
        match self.channels.get_mut(usize::from(channel_id)) {
            Some(channel) => channel.state = state,
            None => warn!("ChatMocha unknown channel {}", channel_id),
        }
        if state == MoqChannelState::Unused {
            let own = [
                &mut self.publish_channel,
                &mut self.roster_channel,
                &mut self.rosters_channel,
            ];
            for own in own {
                if *own == Some(channel_id) {
                    *own = None;
                }
            }
        }
    }

    /// Whether a channel is ready.
    fn is_ready(&self, channel_id: u16) -> bool {
        let channel = self.channels.get(usize::from(channel_id));
        channel.is_some_and(|c| c.state == MoqChannelState::Ready)
    }

    /// Makes the roster object of this device: the channel, the group id and the compressed
    /// JSON. This
    /// returns `None` if that was already done in the last `ROSTER_INTERVAL_MS` on this
    /// connection to the relay, or if it has to wait for the roster track to be ready or for
    /// the time.
    ///
    /// The MOCHA chat draft does not say what the ids of a roster object are. Each one replaces
    /// the one before it, so each one is in a new group, and the group id is the time in ms.
    fn roster_object(&mut self) -> Option<(u16, u64, Vec<u8, MAX_PAYLOAD_SIZE>)> {
        let channel_id = self.roster_channel.filter(|id| self.is_ready(*id))?;
        let now_ms = self.clock.unix_ms()?;
        // NET can also correct the time backwards
        if let Some(sent_ms) = self.roster_sent_ms
            && now_ms.abs_diff(sent_ms) < ROSTER_INTERVAL_MS
        {
            return None;
        }
        self.roster_sent_ms = Some(now_ms);
        let joined_at_ms = *self.joined_at_ms.get_or_insert(now_ms);

        // TODO get the user id and the display name from the configuration
        let id = self.device_id;
        let name = display_name(id);
        let name = &name.data[..name.len()];
        let Some(payload) = encode_compressed_roster(
            SEND_SCHEME,
            id,
            name,
            id,
            joined_at_ms,
            RosterStatus::Active,
        ) else {
            error!("ChatMocha roster is too long, not sent");
            return None;
        };
        Some((channel_id, now_ms, payload))
    }

    /// Makes the chat message of `text` to publish on the track of this device: the channel,
    /// the group id, the object id and the compressed JSON. Returns `None` if it can not be
    /// sent now, or does not fit.
    ///
    /// As in sections 3.4 and 3.5 of the MOCHA chat draft, the group id is the NTP time in
    /// minutes, and the object ids in each group count up from 0. `random` is a random number
    /// for the message id.
    ///
    /// TODO If the UI restarts and publishes again in the same minute, it uses the same ids again.
    fn publish_text(
        &mut self,
        text: &[u8],
        random: u128,
        now: MicroSeconds,
    ) -> Option<(u16, u64, u64, Vec<u8, MAX_PAYLOAD_SIZE>)> {
        let Some(channel_id) = self.publish_channel.filter(|id| self.is_ready(*id)) else {
            warn!("ChatMocha channel is not ready, text not sent");
            return None;
        };

        self.clock.update(now);
        let (Some(minutes), Some(now_ms)) = (self.clock.ntp_minutes(), self.clock.unix_ms()) else {
            warn!("ChatMocha has no time from NET, text not sent");
            return None;
        };

        // TODO get the user id and the display name from the configuration
        let id = self.device_id;
        let name = display_name(id);
        let name = &name.data[..name.len()];
        let Some(payload) =
            encode_compressed_chat(SEND_SCHEME, uuid_v4(random), id, name, id, now_ms, text)
        else {
            warn!(
                "ChatMocha text of length {} is too long for a message, not sent",
                text.len()
            );
            return None;
        };
        // NET can correct the time to just before the start of this group. Stay in the group
        // then, as going back to the one before it would use the same object ids again.
        if minutes != self.group_id && minutes + 1 != self.group_id {
            self.group_id = minutes;
            self.next_object_id = 0;
        }
        let object_id = self.next_object_id;
        self.next_object_id += 1;

        Some((channel_id, self.group_id, object_id, payload))
    }
}

/// Information about the MOCHA task.
const CHAT_MOCHA_TASK_INFO: TaskInfo = TaskInfo {
    name: b"ChatMoch",
    run_every_us: 100_000,
    time_budget_us: 10_000,
    mem_budget_bytes: 4_096, // making a random message id in recv takes about 2_600
};

/// The channels of this device's own tracks, from `setup_tracks`.
#[derive(Debug, Copy, Clone, PartialEq, Eq)]
struct OwnChannels {
    /// Publishes its chat track.
    chat: Option<u16>,
    /// Publishes its roster track.
    roster: Option<u16>,
    /// Gets the rosters of everyone in the room.
    rosters: Option<u16>,
}

/// Asks for the chat and roster tracks of this device to be published, the rosters of the room
/// to be got, and the chat tracks of the configuration to be subscribed to, by passing each to
/// `want`. The chat tracks of the other devices are subscribed to when their rosters arrive.
///
/// On a board with no EEPROM the device id is 0.
fn setup_tracks(
    device_id: u32,
    mut want: impl FnMut(MoqSetupChannel) -> Option<u16>,
) -> OwnChannels {
    let (publish, own) = (MoqChannelType::Publish, TrackSource::Own);
    let chat = setup_device_track(&ROOM, CHAT_NAME_PREFIX, device_id, publish, own, &mut want);
    let roster = setup_device_track(
        &ROSTER,
        ROSTER_NAME_PREFIX,
        device_id,
        publish,
        own,
        &mut want,
    );
    let rosters = want(MoqSetupChannel::new(
        MoqChannelType::SubscribeTracks,
        FullTrackName::prefix(&ROSTER),
        own,
    ));
    for (namespace, name) in CONFIG_TRACKS {
        let track = FullTrackName::new(namespace, name);
        want(MoqSetupChannel::new(
            MoqChannelType::Subscribe,
            track,
            TrackSource::Config,
        ));
    }
    OwnChannels {
        chat,
        roster,
        rosters,
    }
}

/// Passes to `send` the chat track of the device that sent this roster, and whether it is
/// wanted: subscribed to while the device is active, and let go of when it has departed, so
/// that its channel is free for another device. Its own roster is ignored. A device that
/// already has a channel keeps it, and NetLink sets up one that failed again.
fn use_roster<R>(
    roster: &Roster,
    device_id: u32,
    send: impl FnOnce(MoqSetupChannel, bool) -> R,
) -> Option<R> {
    if roster.dev_id == device_id {
        return None;
    }
    let wanted = roster.status == RosterStatus::Active;
    let (subscribe, found) = (MoqChannelType::Subscribe, TrackSource::Discovered);
    Some(setup_device_track(
        &ROOM,
        CHAT_NAME_PREFIX,
        roster.dev_id,
        subscribe,
        found,
        |setup| send(setup, wanted),
    ))
}

/// Logs a roster. `device_id` is the id of this device, so that its own roster can be marked.
fn log_roster(roster: &Roster, device_id: u32) {
    let status: &[u8] = match roster.status {
        RosterStatus::Active => b"active",
        RosterStatus::Departed => b"departed",
    };
    let own: &[u8] = if roster.dev_id == device_id {
        b" (this device)"
    } else {
        b""
    };
    let name: &[u8] = &roster.display_name.data[..roster.display_name.len()];
    info!(
        "ChatMocha roster: user {} device {} name {} joined {} status {}{}",
        roster.user_id, roster.dev_id, name, roster.joined_at_ms, status, own
    );
}

/// Makes the message that sets up a track of a device, in the namespace `room` with the
/// device id at the end, and passes it to `send`.
fn setup_device_track<R>(
    room: &[&[u8]; 6],
    name_prefix: &[u8],
    device_id: u32,
    channel_type: MoqChannelType,
    source: TrackSource,
    send: impl FnOnce(MoqSetupChannel) -> R,
) -> R {
    // TODO The MOCHA identity draft says that both of these ids are an HMAC with a key from
    // the login. There is no login yet, so use the device id for both.
    let id = to_hex(device_id);

    let [mocha, provider, org, service, team, channel] = *room;
    let namespace = [mocha, provider, org, service, team, channel, &id];

    let mut name = [0; MAX_NAME_PREFIX + HEX_ID_SIZE];
    let len = name_prefix.len() + HEX_ID_SIZE;
    name[..name_prefix.len()].copy_from_slice(name_prefix);
    name[name_prefix.len()..len].copy_from_slice(&id);

    let track = FullTrackName::new(&namespace, &name[..len]);
    send(MoqSetupChannel::new(channel_type, track, source))
}

/// The value as 8 lower case hex digits.
fn to_hex(value: u32) -> [u8; HEX_ID_SIZE] {
    let mut hex = [0; HEX_ID_SIZE];
    for (i, digit) in hex.iter_mut().enumerate() {
        let shift = 4 * (HEX_ID_SIZE - 1 - i);
        *digit = b"0123456789abcdef"[((value >> shift) & 0xF) as usize];
    }
    hex
}

/// The client id of whoever sent an object on a chat channel: the last field of the
/// track's namespace, if it is a track in the room.
fn sender_id(track: &netlink_task::TrackName) -> Option<&[u8]> {
    let in_room = track.namespace_len() == ROOM.len() + 1
        && ROOM
            .iter()
            .enumerate()
            .all(|(i, field)| track.namespace_field(i) == Some(field));
    if !in_room {
        return None;
    }
    track.namespace_field(ROOM.len())
}

/// The device id in a client id of 8 lower case hex digits, as `to_hex` makes them.
fn from_hex(id: &[u8]) -> Option<u32> {
    if id.len() != HEX_ID_SIZE {
        return None;
    }
    id.iter().try_fold(0, |value, &digit| {
        let nibble = match digit {
            b'0'..=b'9' => digit - b'0',
            b'a'..=b'f' => digit - b'a' + 10,
            _ => return None,
        };
        Some((value << 4) | u32::from(nibble))
    })
}

/// The display name of the device with this id.
fn display_name(dev_id: u32) -> Vec<u8, MAX_DISPLAY_NAME_SIZE> {
    let mut name = to_vec(DISPLAY_NAME_PREFIX);
    push_integer(&mut name, u64::from(dev_id)); // this always fits
    name
}

/// The bytes in a `Vec`, which has to be big enough for them.
fn to_vec<const N: usize>(bytes: &[u8]) -> Vec<u8, N> {
    let mut out = Vec::new(0);
    for byte in bytes {
        out.push(*byte);
    }
    out
}

/// Makes a version 4 UUID from a random number, by setting the bits for the version and variant.
fn uuid_v4(random: u128) -> u128 {
    random & !(0xF << 76) & !(0b11 << 62) | (4 << 76) | (0b10 << 62)
}

/// Handles a message from the chat track of the device with id `dev_id`, and returns what to print
/// for it, or `None` if there is nothing to print.
///
/// An edit is printed like a new message, as there is no way to change what was printed before.
fn chat_to_print(payload: &[u8], dev_id: u32) -> Option<Msg> {
    let mut buffer = Vec::new(0);
    let Some(chat) = decode_compressed_chat(payload, &mut buffer) else {
        error!(
            "ChatMocha got an invalid message from device {}, length {}",
            dev_id,
            payload.len()
        );
        return None;
    };
    log_chat(&chat);
    // the draft says that the device has to be the one in the track name
    if chat.dev_id != dev_id {
        warn!(
            "ChatMocha ignored a message from device {} on the track of device {}",
            chat.dev_id, dev_id
        );
        return None;
    }

    match (chat.message_type, &chat.text) {
        (CHAT_TYPE_TEXT | CHAT_TYPE_EDIT, Some(text)) => {
            let mut prefix = Vec::<u8, { MAX_ID_DIGITS + INBOUND_PREFIX.len() }>::new(0);
            push_integer(&mut prefix, u64::from(dev_id)); // this always fits
            for byte in INBOUND_PREFIX {
                prefix.push(*byte);
            }
            Some(print_msg(
                &prefix.data[..prefix.len()],
                &text.data[..text.len()],
            ))
        }
        _ => None, // the log has the type
    }
}

/// Logs a chat message, without the text.
fn log_chat(chat: &Chat) {
    info!(
        "ChatMocha message: id {} type {} time {} user {} device {} name {}",
        chat.msg_id, chat.message_type, chat.time_ms, chat.user_id, chat.dev_id, chat.display_name
    );
}

/// Makes the message that prints `text` with `prefix` in front of it.
///
/// This can be longer than the text of a `PrintMsg`, but that is already much longer than a
/// line of the display, so only the start is printed then.
fn print_msg(prefix: &[u8], text: &[u8]) -> Msg {
    let mut line = Vec::new(0);
    let capacity = line.capacity();
    for byte in prefix.iter().chain(text).take(capacity) {
        line.push(*byte);
    }
    Msg::PrintMsg { text: line }
}

pub fn recv(
    msg: &Msg,
    sender: &mut crate::mpsc::Sender<Msg>,
    bsp: &mut bsp::BSP,
    task_data: &mut TaskData,
    _metrics: &mut Metrics,
) {
    match msg {
        // NET only sends this when the status changes. Ask for the tracks and the tracks in
        // the room every time, as tracks may have ended or been missed while the relay was
        // down. Tracks that still have a channel keep it. The other devices are found again
        // from their rosters, and from NET.
        Msg::MoqRelayStatus(true) => {
            let device_id = bsp.info.get_device_id();
            let netlink = &mut task_data.netlink;
            let own = setup_tracks(device_id, |message| {
                netlink_task::setup_channel(&bsp.netlink, netlink, &message)
            });
            let data = &mut task_data.chat_mocha;
            data.device_id = device_id;
            data.publish_channel = own.chat;
            data.roster_channel = own.roster;
            data.rosters_channel = own.rosters;
            data.roster_sent_ms = None;
            netlink_task::subscribe_namespace(
                &bsp.netlink,
                &mut task_data.netlink,
                &MoqSubscribeNamespace::new(&ROOM),
            );
        }
        Msg::MoqRelayStatus(false) => task_data.chat_mocha.roster_sent_ms = None,
        Msg::MoqChannelStatus { channel_id, state } => {
            task_data.chat_mocha.set_state(*channel_id, *state);
        }
        Msg::CurrentTime { unix_ms } => {
            task_data
                .chat_mocha
                .clock
                .set(*unix_ms, timer::current_time());
        }
        Msg::TextInput { input } => {
            let text = &input.data[..input.len()];
            // show the user their own text, even if it can not be sent
            sender.send(print_msg(OUTBOUND_PREFIX, text));

            let random = task_data.random.u128();
            let now = timer::current_time();
            if let Some((channel_id, group_id, object_id, payload)) =
                task_data.chat_mocha.publish_text(text, random, now)
            {
                let payload = &payload.data[..payload.len()];
                let object = MoqPublishObject::new(channel_id, group_id, object_id, payload);
                netlink_task::publish_object(&bsp.netlink, &mut task_data.netlink, &object);
            }
        }
        Msg::MoqObject {
            channel_id,
            payload,
            ..
        } if task_data.chat_mocha.rosters_channel == Some(*channel_id) => {
            let payload = &payload.data[..payload.len()];
            let Some(roster) = decode_compressed_roster(payload) else {
                error!("ChatMocha got an invalid roster, length {}", payload.len());
                return;
            };
            let device_id = task_data.chat_mocha.device_id;
            log_roster(&roster, device_id);
            let netlink = &mut task_data.netlink;
            use_roster(&roster, device_id, |message, wanted| {
                if wanted {
                    netlink_task::setup_channel(&bsp.netlink, netlink, &message)
                } else {
                    netlink_task::release_channel(&bsp.netlink, netlink, &message)
                }
            });
        }
        Msg::MoqObject {
            channel_id,
            payload,
            ..
        } => {
            // the device that the chat track is for, from the client id in its name
            let track = task_data.netlink.channel_track(*channel_id);
            let Some(dev_id) = track.and_then(sender_id).and_then(from_hex) else {
                warn!(
                    "ChatMocha got an object on channel {}, not a chat track",
                    *channel_id
                );
                return;
            };
            if let Some(message) = chat_to_print(&payload.data[..payload.len()], dev_id) {
                sender.send(message);
            }
        }
        _ => {}
    }
}

impl Task for ChatMochaTask {
    /// Method to execute the MOCHA task.
    /// Keeps the clock running, and publishes the roster once its track is ready and there is a
    /// time, and again every `ROSTER_INTERVAL_MS`. Everything else is done when a message is
    /// received.
    fn run(
        &self,
        _sender: &mut crate::mpsc::Sender<Msg>,
        bsp: &mut bsp::BSP,
        task_data: &mut TaskData,
        _metrics: &mut Metrics,
    ) {
        let data = &mut task_data.chat_mocha;
        data.clock.update(timer::current_time());
        if let Some((channel_id, group_id, payload)) = data.roster_object() {
            let payload = &payload.data[..payload.len()];
            let object = MoqPublishObject::new(channel_id, group_id, 0, payload);
            netlink_task::publish_object(&bsp.netlink, &mut task_data.netlink, &object);
        }
    }

    /// Returns the information about the MOCHA task.
    fn info(&self) -> &'static TaskInfo {
        &CHAT_MOCHA_TASK_INFO
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::channel::mpsc;

    #[test]
    fn test_to_hex() {
        assert_eq!(&to_hex(0), b"00000000");
        assert_eq!(&to_hex(42), b"0000002a");
        assert_eq!(&to_hex(0x1234ABCD), b"1234abcd");
        assert_eq!(&to_hex(u32::MAX), b"ffffffff");
    }

    #[test]
    fn test_setup_device_track() {
        let namespace: [&[u8]; 7] = [
            b"mocha_v1",
            b"quicr.org",
            b"acme",
            b"chat",
            b"engineering",
            b"general",
            b"0000002a",
        ];
        let track = FullTrackName::new(&namespace, b"msg_v1_0000002a");
        let expected = MoqSetupChannel::new(MoqChannelType::Publish, track, TrackSource::Own);
        let (channel_type, source) = (MoqChannelType::Publish, TrackSource::Own);
        let chat = setup_device_track(&ROOM, CHAT_NAME_PREFIX, 42, channel_type, source, |m| {
            m == expected
        });
        assert!(chat);
        // the room is the namespace without the client id
        assert_eq!(ROOM, namespace[..6]);

        // the roster track, from section 8 of the MOCHA chat draft
        let mut namespace = namespace;
        namespace[3] = b"roster";
        let track = FullTrackName::new(&namespace, b"user_0000002a");
        let expected = MoqSetupChannel::new(MoqChannelType::Publish, track, TrackSource::Own);
        let roster =
            setup_device_track(&ROSTER, ROSTER_NAME_PREFIX, 42, channel_type, source, |m| {
                m == expected
            });
        assert!(roster);
    }

    /// The device id in the track name of a channel, and whether NetLink publishes it.
    fn device_of(data: &netlink_task::Data, channel_id: u16) -> Option<(u32, bool)> {
        let track = data.channel_track(channel_id)?;
        let device_id = from_hex(sender_id(track)?)?;
        Some((device_id, data.publishes(channel_id)))
    }

    /// Whether a channel publishes the roster track of the device with this id.
    fn is_roster_of(data: &netlink_task::Data, channel_id: u16, device_id: u32) -> bool {
        let Some(track) = data.channel_track(channel_id) else {
            return false;
        };
        let mut name = std::vec::Vec::from(ROSTER_NAME_PREFIX);
        name.extend_from_slice(&to_hex(device_id));
        track.namespace_field(3) == Some(&b"roster"[..])
            && track.name() == name.as_slice()
            && data.publishes(channel_id)
    }

    /// Whether a channel gets the rosters of everyone in the room.
    fn is_rosters(data: &netlink_task::Data, channel_id: u16) -> bool {
        let Some(track) = data.channel_track(channel_id) else {
            return false;
        };
        let prefix = (0..track.namespace_len()).map(|i| track.namespace_field(i));
        track.name().is_empty() && prefix.eq(ROSTER.iter().map(|f| Some(*f)))
    }

    #[test]
    fn test_setup_tracks() {
        let mut data = netlink_task::Data::new();
        let mut want = |setup: MoqSetupChannel| data.setup_channel_for_test(&setup);

        // its own chat and roster tracks are published, and the rosters of the room are got
        let own = setup_tracks(3, &mut want);
        let chat = own.chat.expect("a chat channel");
        let roster = own.roster.expect("a roster channel");
        let rosters = own.rosters.expect("a rosters channel");
        assert_eq!(device_of(&data, chat), Some((3, true)));
        assert!(is_roster_of(&data, roster, 3));
        assert!(is_rosters(&data, rosters));
        assert!(!data.publishes(rosters));
        // and no other devices yet
        let used = (0..NUM_CHANNELS as u16).filter(|id| data.channel_track(*id).is_some());
        assert_eq!(used.count(), 3);

        // when the relay is back, the tracks keep their channels
        let mut want = |setup: MoqSetupChannel| data.setup_channel_for_test(&setup);
        assert_eq!(setup_tracks(3, &mut want), own);
        mpsc::init();
    }

    /// A roster from the device with id `dev_id`
    fn roster(dev_id: u32, status: RosterStatus) -> Roster {
        Roster {
            user_id: dev_id,
            display_name: Vec::new(0),
            dev_id,
            joined_at_ms: START_MS,
            status,
        }
    }

    /// Uses a roster as the task does, for device 3, and returns the channel NetLink gives or
    /// frees.
    fn use_roster_for_test(data: &mut netlink_task::Data, roster: &Roster) -> Option<u16> {
        use_roster(roster, 3, |setup, wanted| {
            if wanted {
                data.setup_channel_for_test(&setup)
            } else {
                data.release_channel_for_test(&setup)
            }
        })
        .flatten()
    }

    #[test]
    fn test_use_roster() {
        let mut data = netlink_task::Data::new();
        let mut want = |setup: MoqSetupChannel| data.setup_channel_for_test(&setup);
        setup_tracks(3, &mut want);
        let active = |dev_id| roster(dev_id, RosterStatus::Active);
        let departed = |dev_id| roster(dev_id, RosterStatus::Departed);

        // the chat track of another device is subscribed to, once
        let chat = use_roster_for_test(&mut data, &active(7)).expect("a chat channel");
        assert_eq!(use_roster_for_test(&mut data, &active(7)), Some(chat));
        // its own roster, and one from a device without a channel that departed, are not
        assert_eq!(use_roster_for_test(&mut data, &active(3)), None);
        assert_eq!(use_roster_for_test(&mut data, &departed(8)), None);
        assert_eq!(device_of(&data, chat), Some((7, false)));
        let used = |data: &netlink_task::Data| {
            let used = (0..NUM_CHANNELS as u16).filter(|id| data.channel_track(*id).is_some());
            used.count()
        };
        assert_eq!(used(&data), 4);

        // the other devices fill the rest of the channels, and then the rest are dropped
        let free = NUM_CHANNELS as u32 - 4;
        for dev_id in 100..100 + free {
            let channel = use_roster_for_test(&mut data, &active(dev_id));
            assert!(channel.is_some(), "device {dev_id}");
        }
        let one_more = active(100 + free);
        assert_eq!(use_roster_for_test(&mut data, &one_more), None);

        // until a device departs, and its channel is free for the next one
        assert_eq!(use_roster_for_test(&mut data, &departed(7)), Some(chat));
        assert_eq!(use_roster_for_test(&mut data, &departed(7)), None);
        assert_eq!(used(&data), NUM_CHANNELS - 1);
        assert_eq!(use_roster_for_test(&mut data, &one_more), Some(chat));
        assert_eq!(device_of(&data, chat), Some((100 + free, false)));
        mpsc::init();
    }

    #[test]
    fn test_roster_object() {
        let mut data = Data::new();
        data.device_id = 3;
        data.roster_channel = Some(2);

        // it waits for the roster track and for the time
        data.set_state(2, MoqChannelState::Pending);
        assert!(data.roster_object().is_none());
        data.set_state(2, MoqChannelState::Ready);
        assert!(data.roster_object().is_none());
        data.clock.set(START_MS, timer::current_time());
        let (channel_id, group_id, payload) = data.roster_object().expect("a roster");
        assert_eq!((channel_id, group_id), (2, START_MS));
        assert!(payload == to_vec(&roster_payload(3, START_MS)));

        // again after `ROSTER_INTERVAL_MS`, or when the relay is back
        assert!(data.roster_object().is_none());
        let later = |ms| START_MS + ms;
        data.clock
            .set(later(ROSTER_INTERVAL_MS - 1), timer::current_time());
        assert!(data.roster_object().is_none());
        data.clock
            .set(later(ROSTER_INTERVAL_MS), timer::current_time());
        let (_, group_id, payload) = data.roster_object().expect("a roster");
        assert_eq!(group_id, later(ROSTER_INTERVAL_MS));
        // it still joined at the start
        let roster = decode_compressed_roster(&payload.data[..payload.len()]).unwrap();
        assert_eq!(roster.joined_at_ms, START_MS);
        data.roster_sent_ms = None;
        assert!(data.roster_object().is_some());
        // and when the time goes back a long way
        data.clock.set(START_MS, timer::current_time());
        assert!(data.roster_object().is_some());

        // not after its track ended
        data.roster_sent_ms = None;
        data.set_state(2, MoqChannelState::Unused);
        assert_eq!(data.roster_channel, None);
        assert!(data.roster_object().is_none());
    }

    #[test]
    fn test_relay_status() {
        let (mut sender, _receiver): (mpsc::Sender<Msg>, mpsc::Receiver<Msg>) = mpsc::channel();
        let mut bsp = bsp::BSP::new();
        let mut task_data = TaskData::new();
        let mut metrics = Metrics::new();

        // The simulator has no NET CPU, so nothing gets a channel
        task_data.chat_mocha.publish_channel = Some(5);
        task_data.chat_mocha.roster_channel = Some(6);
        task_data.chat_mocha.rosters_channel = Some(7);
        task_data.chat_mocha.roster_sent_ms = Some(START_MS);
        recv(
            &Msg::MoqRelayStatus(true),
            &mut sender,
            &mut bsp,
            &mut task_data,
            &mut metrics,
        );
        assert_eq!(task_data.chat_mocha.publish_channel, None);
        assert_eq!(task_data.chat_mocha.roster_channel, None);
        assert_eq!(task_data.chat_mocha.rosters_channel, None);
        assert_eq!(task_data.chat_mocha.roster_sent_ms, None);
        task_data.chat_mocha.roster_sent_ms = Some(START_MS);
        recv(
            &Msg::MoqRelayStatus(false),
            &mut sender,
            &mut bsp,
            &mut task_data,
            &mut metrics,
        );
        assert_eq!(task_data.chat_mocha.roster_sent_ms, None);

        // the channel to publish on is forgotten when it is no longer used
        let data = &mut task_data.chat_mocha;
        data.publish_channel = Some(5);
        data.set_state(4, MoqChannelState::Unused);
        data.set_state(5, MoqChannelState::Ready);
        assert_eq!(data.publish_channel, Some(5));
        data.set_state(5, MoqChannelState::Unused);
        assert_eq!(data.publish_channel, None);

        mpsc::init(); // clean up after test
    }

    /// 2024-05-15 16:00 UTC, which is the start of minute 65412960 since 1900
    const START_MS: u64 = 1_715_788_800_000;
    const START_MINUTES: u64 = 65_412_960;

    /// The random number for the message ids
    const RANDOM: u128 = 0x1234;

    /// The payload of a message from the device with id `dev_id`
    fn chat(dev_id: u32, time_ms: u64, text: &[u8]) -> std::vec::Vec<u8> {
        let name = std::format!("Device {dev_id}");
        let id = uuid_v4(RANDOM);
        let name = name.as_bytes();
        let payload =
            encode_compressed_chat(Scheme::A, id, dev_id, name, dev_id, time_ms, text).unwrap();
        payload.data[..payload.len()].to_vec()
    }

    /// The payload of the roster of the device with id `dev_id`
    fn roster_payload(dev_id: u32, joined_at_ms: u64) -> std::vec::Vec<u8> {
        let name = std::format!("Device {dev_id}");
        let (name, status) = (name.as_bytes(), RosterStatus::Active);
        let payload =
            encode_compressed_roster(Scheme::A, dev_id, name, dev_id, joined_at_ms, status)
                .unwrap();
        payload.data[..payload.len()].to_vec()
    }

    /// What `publish_text` returns for this chat message
    type Published = Option<(u16, u64, u64, Vec<u8, MAX_PAYLOAD_SIZE>)>;
    fn published(channel_id: u16, group_id: u64, object_id: u64, payload: &[u8]) -> Published {
        Some((channel_id, group_id, object_id, to_vec(payload)))
    }

    #[test]
    fn test_uuid_v4() {
        assert_eq!(uuid_v4(0), 0x00000000_0000_4000_8000_000000000000);
        assert_eq!(uuid_v4(u128::MAX), 0xffffffff_ffff_4fff_bfff_ffffffffffff);
    }

    #[test]
    fn test_publish_text() {
        let now = MicroSeconds(0);
        let mut data = Data::new();
        data.clock.set(START_MS, now);
        data.publish_channel = Some(4);
        for state in [MoqChannelState::Pending, MoqChannelState::Error] {
            data.set_state(4, state);
            assert!(data.publish_text(b"Hi", RANDOM, now).is_none());
        }
        // another channel being ready makes no difference
        data.set_state(1, MoqChannelState::Ready);
        assert!(data.publish_text(b"Hi", RANDOM, now).is_none());

        // text that was not sent did not use up an object id
        data.set_state(4, MoqChannelState::Ready);
        let hi = chat(0, START_MS, b"Hi");
        assert!(data.publish_text(b"Hi", RANDOM, now) == published(4, START_MINUTES, 0, &hi));
        // text that is too long is not sent, and does not use up an object id
        assert!(data.publish_text(&[b'x'; 204], RANDOM, now).is_none());
        let longest = chat(0, START_MS, &[b'x'; 203]);
        let sent = data.publish_text(&[b'x'; 203], RANDOM, now);
        assert!(sent == published(4, START_MINUTES, 1, &longest));
        // also with the longest ids and text that can be entered
        data.device_id = u32::MAX;
        assert!(data.publish_text(&[b'x'; 160], RANDOM, now).is_some());

        // a channel that ended is not published on, even once it is ready for another track
        data.set_state(4, MoqChannelState::Unused);
        data.set_state(4, MoqChannelState::Ready);
        assert!(data.publish_text(b"Hi", RANDOM, now).is_none());
    }

    #[test]
    fn test_ids() {
        const SECOND: u64 = 1_000_000;
        const HOUR: u64 = 3600 * SECOND;
        // the timer is not at 0 when the time arrives
        const TIMER_START: u64 = 3000 * SECOND;
        let mut data = Data::new();
        data.publish_channel = Some(0);
        data.set_state(0, MoqChannelState::Ready);
        data.clock.update(MicroSeconds(TIMER_START));
        data.clock.set(START_MS, MicroSeconds(TIMER_START));

        // (time in seconds, minutes after the start, object id)
        let mut updated = 0;
        for (seconds, minutes, object_id) in [
            (5, 0, 0),
            (6, 0, 1),
            (59, 0, 2),
            (60, 1, 0), // the first object of the next minute
            (119, 1, 1),
            (300, 5, 0), // nothing was published in some minutes
            (599, 9, 0),
            (600, 10, 0), // the hardware timer wrapped around
            (601, 10, 1),
            (3 * 3600 + 61, 181, 0),
        ] {
            // the task runs often enough to see every time that the hardware timer wraps around
            while updated + 1000 < seconds {
                updated += 1000;
                data.clock
                    .update(MicroSeconds((TIMER_START + updated * SECOND) % HOUR));
            }
            updated = seconds;
            let now = MicroSeconds((TIMER_START + seconds * SECOND) % HOUR);
            let payload = chat(0, START_MS + seconds * 1000, b"Hi");
            let expected = published(0, START_MINUTES + minutes, object_id, &payload);
            assert!(
                data.publish_text(b"Hi", RANDOM, now) == expected,
                "at {seconds} seconds"
            );
        }
    }

    #[test]
    fn test_time_changes() {
        let now = MicroSeconds(0);
        let mut data = Data::new();
        data.publish_channel = Some(0);
        data.set_state(0, MoqChannelState::Ready);

        // there is no time yet, and one that is too big does not count
        assert!(data.publish_text(b"Hi", RANDOM, now).is_none());
        data.clock.set(u64::MAX, now);
        assert!(data.publish_text(b"Hi", RANDOM, now).is_none());

        // (new time in ms after the start, minutes after the start, object id)
        for (ms, minutes, object_id) in [
            (59_999, 0, 0),
            (60_000, 1, 0),
            (59_998, 1, 1), // back to the minute before, but the ids of that one were used
            (60_001, 1, 2),
            (3_600_000, 60, 0),
            (600_000, 10, 0), // a large correction is followed, even if it is backwards
        ] {
            data.clock.set(START_MS + ms, now);
            let payload = chat(0, START_MS + ms, b"Hi");
            let expected = published(0, START_MINUTES + minutes, object_id, &payload);
            assert!(
                data.publish_text(b"Hi", RANDOM, now) == expected,
                "at {ms} ms"
            );
        }
    }

    #[test]
    fn test_objects() {
        let (mut sender, receiver): (mpsc::Sender<Msg>, mpsc::Receiver<Msg>) = mpsc::channel();
        let mut bsp = bsp::BSP::new();
        let mut task_data = TaskData::new();
        let mut metrics = Metrics::new();
        task_data.chat_mocha.publish_channel = Some(0); // the simulator has no NET CPU
        crate::tasks::random_task::init(&mut bsp, &mut task_data);
        let mut receive =
            |msg: Msg| recv(&msg, &mut sender, &mut bsp, &mut task_data, &mut metrics);

        // The simulator has no NET CPU, so what is published goes nowhere: the NetLink
        // task tests check what it sends. `publish_text` checks when it is sent.
        let mut input = Vec::new(0);
        input.push(b'H');
        input.push(b'i');
        receive(Msg::TextInput { input });
        assert!(receiver.recv() == print_msg(b"", b"> Hi")); // printed but not sent
        receive(Msg::MoqChannelStatus {
            channel_id: 0,
            state: MoqChannelState::Ready,
        });
        receive(Msg::TextInput { input });
        assert!(receiver.recv() == print_msg(b"", b"> Hi")); // not sent without the time
        receive(Msg::CurrentTime { unix_ms: START_MS });
        receive(Msg::TextInput { input });
        assert!(receiver.recv() == print_msg(b"", b"> Hi"));
        assert!(receiver.recv() == Msg::None);

        // the longest text that can be entered is all sent, but the end is not printed
        let mut longest = Vec::new(0);
        while longest.len() < longest.capacity() {
            longest.push(b'x');
        }
        longest.data[longest.len() - 1] = b'y';
        receive(Msg::TextInput { input: longest });
        let Msg::PrintMsg { text } = receiver.recv() else {
            panic!("nothing printed");
        };
        assert_eq!(text.len(), 160);
        assert_eq!(text.data[..2], *b"> ");
        assert_eq!(text.data[2..], [b'x'; 158]);
        assert!(receiver.recv() == Msg::None);

        mpsc::init(); // clean up after test
    }

    #[test]
    fn test_rosters_are_not_printed() {
        let (mut sender, receiver): (mpsc::Sender<Msg>, mpsc::Receiver<Msg>) = mpsc::channel();
        let mut bsp = bsp::BSP::new();
        let mut task_data = TaskData::new();
        let mut metrics = Metrics::new();
        task_data.chat_mocha.rosters_channel = Some(2);

        // a roster, and one that is not valid, on the channel of the rosters
        let json =
            br#"{"user_id":4,"display_name":"A","dev_id":4,"joined_at":5,"status":"active"}"#;
        let compressed = roster_payload(5, START_MS);
        for payload in [&json[..], &compressed, b"{"] {
            let mut bytes = Vec::new(0);
            for byte in payload {
                bytes.push(*byte);
            }
            let msg = Msg::MoqObject {
                channel_id: 2,
                group_id: 1,
                object_id: 0,
                payload: bytes,
            };
            recv(&msg, &mut sender, &mut bsp, &mut task_data, &mut metrics);
            assert!(receiver.recv() == Msg::None);
        }
        mpsc::init(); // clean up after test
    }

    /// Drops the channel states that NetLink reports.
    fn drain_status(receiver: &mpsc::Receiver<Msg>) {
        while matches!(receiver.recv(), Msg::MoqChannelStatus { .. }) {}
    }

    #[test]
    fn test_chat_messages_are_printed() {
        let (mut sender, receiver): (mpsc::Sender<Msg>, mpsc::Receiver<Msg>) = mpsc::channel();
        let mut bsp = bsp::BSP::new();
        let mut task_data = TaskData::new();
        let mut metrics = Metrics::new();

        // the chat tracks of devices 2, 12 and u32::MAX in the room, one of "alice" in the
        // room, and one of device 2 elsewhere
        let mut want = |setup: MoqSetupChannel| task_data.netlink.setup_channel_for_test(&setup);
        let (subscribe, found) = (MoqChannelType::Subscribe, TrackSource::Discovered);
        let channels: std::vec::Vec<u16> = [2, 12, u32::MAX]
            .iter()
            .map(|id| setup_device_track(&ROOM, CHAT_NAME_PREFIX, *id, subscribe, found, &mut want))
            .map(Option::unwrap)
            .collect();
        let [device_2, device_12, longest] = channels[..] else {
            panic!("three channels");
        };
        let [a, b, c, d, e, f] = ROOM;
        let alice = [a, b, c, d, e, f, b"alice"];
        let elsewhere: [&[u8]; 2] = [b"mocha_v1", b"00000002"];
        let mut other = |namespace: &[&[u8]]| {
            let track = FullTrackName::new(namespace, b"msg_v1_x");
            want(MoqSetupChannel::new(subscribe, track, found)).unwrap()
        };
        let (alice, elsewhere) = (other(&alice), other(&elsewhere));
        drain_status(&receiver);

        let mut receive = |channel_id: u16, payload: &[u8]| {
            let msg = Msg::MoqObject {
                channel_id,
                group_id: 1,
                object_id: 1,
                payload: to_vec(payload),
            };
            recv(&msg, &mut sender, &mut bsp, &mut task_data, &mut metrics);
        };

        // the text is printed after the device id, in decimal
        for (channel_id, dev_id, text, printed) in [
            (device_2, 2, "", "2< "),
            (device_2, 2, "Hello", "2< Hello"),
            (device_2, 2, "a\"b", "2< a\"b"),
            (device_12, 12, "Hello", "12< Hello"),
        ] {
            receive(channel_id, &chat(dev_id, START_MS, text.as_bytes()));
            assert!(receiver.recv() == print_msg(b"", printed.as_bytes()));
            assert!(receiver.recv() == Msg::None);
        }

        // an edit and the longest device id, and then ones that are not printed: a delete, a type
        // that is not known, a text message without text, another device, and plain text
        for (channel_id, json, printed) in [
            (
                device_2,
                r#"{"msgId":"a","type":2,"ts":1,"sender":{"userId":2,"displayName":"","devId":2},"content":{"body":"Hi"}}"#,
                Some("2< Hi"),
            ),
            (
                longest,
                r#"{"msgId":"a","type":1,"ts":1,"sender":{"userId":2,"displayName":"","devId":4294967295},"content":{"body":"Hi"}}"#,
                Some("4294967295< Hi"),
            ),
            (
                device_2,
                r#"{"msgId":"a","type":3,"ts":1,"sender":{"userId":2,"displayName":"","devId":2},"content":{"body":"Hi"}}"#,
                None,
            ),
            (
                device_2,
                r#"{"msgId":"a","type":9,"ts":1,"sender":{"userId":2,"displayName":"","devId":2},"content":{"body":"Hi"}}"#,
                None,
            ),
            (
                device_2,
                r#"{"msgId":"a","type":1,"ts":1,"sender":{"userId":2,"displayName":"","devId":2}}"#,
                None,
            ),
            (
                device_2,
                r#"{"msgId":"a","type":1,"ts":1,"sender":{"userId":2,"displayName":"","devId":1},"content":{"body":"Hi"}}"#,
                None,
            ),
            (device_2, "Hello", None),
        ] {
            receive(channel_id, json.as_bytes());
            if let Some(printed) = printed {
                assert!(receiver.recv() == print_msg(b"", printed.as_bytes()));
            }
            assert!(receiver.recv() == Msg::None, "{json}");
        }

        // nothing is printed from a track that is not the chat track of a device in the room,
        // or a channel that is not in use
        let hi = chat(2, START_MS, b"Hi");
        for channel_id in [alice, elsewhere, 30] {
            receive(channel_id, &hi);
            assert!(receiver.recv() == Msg::None, "channel {channel_id}");
        }

        // a line that is too long is cut off
        receive(device_2, &chat(2, START_MS, &[b'x'; 160]));
        let Msg::PrintMsg { text } = receiver.recv() else {
            panic!("nothing printed");
        };
        assert_eq!(text.len(), text.capacity());
        assert_eq!(text.data[..3], *b"2< ");
        mpsc::init();
    }

    #[test]
    fn test_from_hex() {
        for value in [0, 9, 10, 42, 0x1234ABCD, u32::MAX] {
            assert_eq!(from_hex(&to_hex(value)), Some(value));
        }
        // only ids that to_hex can make
        for id in [&b"0000002A"[..], b"0000002", b"0000002g", b"000000002"] {
            assert_eq!(from_hex(id), None);
        }
    }

    #[test]
    fn test_sender_id() {
        let mut data = netlink_task::Data::new();
        let [a, b, c, d, e, f] = ROOM;
        let in_room = [a, b, c, d, e, f, b"0000002a"];
        let too_deep = [a, b, c, d, e, f, b"x", b"y"];
        let other_room = [a, b, c, d, e, b"random", b"0000002a"];
        for (namespace, id) in [
            (&in_room[..], Some(&b"0000002a"[..])),
            (&ROOM[..], None),
            (&too_deep[..], None),
            (&other_room[..], None),
        ] {
            let track = FullTrackName::new(namespace, b"msg");
            let setup = MoqSetupChannel::new(MoqChannelType::Subscribe, track, TrackSource::Config);
            let channel_id = data.setup_channel_for_test(&setup).unwrap();
            assert_eq!(data.channel_track(channel_id).and_then(sender_id), id);
        }
        mpsc::init();
    }

    #[test]
    fn test_set_state() {
        let mut data = Data::new();
        assert_eq!(data.channels.len(), NUM_CHANNELS);
        assert!(
            data.channels
                .iter()
                .all(|channel| channel.state == MoqChannelState::Unused)
        );

        data.set_state(0, MoqChannelState::Pending);
        data.set_state(11, MoqChannelState::Ready);
        assert_eq!(data.channels[0].state, MoqChannelState::Pending);
        assert_eq!(data.channels[1].state, MoqChannelState::Unused);
        assert_eq!(data.channels[11].state, MoqChannelState::Ready);

        // channel ids that are too big must not panic
        data.set_state(12, MoqChannelState::Ready);
        data.set_state(u16::MAX, MoqChannelState::Ready);
    }
}

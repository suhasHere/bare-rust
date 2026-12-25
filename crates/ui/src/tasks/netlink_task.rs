//! The NetLink task: talks HALO (`doc/halo-protocol.md`) to the Net chip.
//!
//! Each run it decodes what the Net chip sent, then:
//! - pings the Net chip every second, and marks the link down if it stops
//!   answering;
//! - drains the mailbox with `FindMail` while the mailbox pin is high, and
//!   passes Wi-Fi, relay and time events on to the other tasks;
//! - gives each track that the ChatMocha task asks for (`moq.rs`) a channel,
//!   and publishes or subscribes to it;
//! - subscribes to the namespace prefixes ChatMocha asked for, and gives each
//!   track the Net chip reports a channel too, which it subscribes to;
//! - when every channel is in use, gives a new track the channel of the
//!   oldest track from a less important `TrackSource`;
//! - fetches objects the mailbox announces, and passes them on as `MoqObject`
//!   with the channel of their track.
//!
//! See `doc/halo-integration-design.md` for how the bytes get here.

use super::{Task, TaskData};
use crate::metrics::Metrics;
use crate::moq::{
    MAX_NAMESPACE_FIELD_SIZE, MAX_NAMESPACE_FIELDS, MAX_PAYLOAD_SIZE, MAX_TRACK_NAME_SIZE,
    MoqChannelState, MoqChannelType, MoqPublishObject, MoqSetupChannel, MoqSubscribeNamespace,
    TrackSource,
};
use crate::msg::Msg;
use crate::tasks::TaskInfo;
use bsp::netlink::NetLink;
use halo::{
    Decoder, Frame, FullTrackName, Mail, MailEvent, Message, Object, RequestId, Requester, RxError,
    Tid, TrackNamespace, Type,
};
use nstd::log::{debug, info, warn};
use nstd::vec::Vec;

/// Structure representing the NetLink task.
pub struct NetLinkTask {}

/// Runs every 10 ms, well inside the 20 ms the 2 KiB receive ring holds at
/// 1 Mbaud.
const NETLINK_TASK_INFO: TaskInfo = TaskInfo {
    name: b"NetLink_",
    run_every_us: 10_000,
    time_budget_us: 5_000,
    mem_budget_bytes: 1_000,
};

/// How often to ping the Net chip.
const PING_EVERY_MS: u32 = 1_000;

/// How long to wait for a response. Provisional: the protocol has not set
/// timeouts yet (§8, item 6).
const RESPONSE_TIMEOUT_MS: u32 = 500;

/// The most MoQ channels: channel `n` is TID `n + 1`. Channel numbers are
/// given out by NetLink and say nothing about the track.
///
/// 32, as on main: this device's chat and roster tracks and the rosters of
/// the room take 3, which leaves 29 for the chat tracks of other devices.
pub const MAX_CHANNELS: usize = 32;

/// The most namespace prefixes subscribed at once. The Net chip supports at
/// least 4 (§4.3.11).
pub const MAX_NAMESPACES: usize = 2;

/// Requests to set up channels and namespaces, and to fetch objects, use at
/// most this many of the 8 the Net chip allows (§3.8), so `Ping` and
/// `FindMail` always have room.
const BACKGROUND_REQUESTS: usize = halo::MAX_OUTSTANDING - 2;

pub struct Data {
    decoder: Decoder,
    link: Link,
}

impl Data {
    pub const fn new() -> Self {
        Data {
            decoder: Decoder::new(),
            link: Link::new(),
        }
    }

    /// The full track name of a channel that is in use.
    pub fn channel_track(&self, channel_id: u16) -> Option<&TrackName> {
        self.link
            .channels
            .get(usize::from(channel_id))
            .filter(|c| c.step != Step::Unused)
            .map(|c| &c.name)
    }

    /// True if a channel publishes its track.
    #[cfg(test)]
    pub(crate) fn publishes(&self, channel_id: u16) -> bool {
        let channel = self.link.channels.get(usize::from(channel_id));
        channel.is_some_and(|c| c.in_use() && c.channel_type == MoqChannelType::Publish)
    }

    /// Sets up a channel without a Net chip, so other tasks' tests can see
    /// its track name.
    #[cfg(test)]
    pub(crate) fn setup_channel_for_test(&mut self, setup: &MoqSetupChannel) -> Option<u16> {
        self.link.setup_channel(setup)
    }

    #[cfg(test)]
    pub(crate) fn release_channel_for_test(&mut self, setup: &MoqSetupChannel) -> Option<u16> {
        self.link.release_channel(setup, &mut |_| true, 0)
    }
}

/// The TID of a MoQ channel: channel `n` is TID `n + 1`, as TID 0 means no
/// track (§4.1).
fn channel_tid(channel_id: u16) -> Option<Tid> {
    Tid::new(channel_id.wrapping_add(1))
}

/// The MoQ channel of a TID.
fn tid_channel(tid: Tid) -> u16 {
    tid.get() - 1
}

/// Setting up a channel, one request at a time: each waits for the previous
/// response, as the Net chip need not answer in order. A `SubscribeTracks`
/// channel is bound and subscribed by the one request of `Binding`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Step {
    /// Free for a new track.
    Unused,
    /// Releasing the TID in case the Net chip still has it from before a
    /// UI reset. An `Error` here is fine.
    Clearing,
    /// `SetTrack`, or `SubscribeTracks`.
    Binding,
    /// `Publish` or `Subscribe`.
    Starting,
    /// Published, waiting for `PublishReady` in the mailbox.
    WaitingForRelay,
    Ready,
    /// A step failed or got no answer. Retried after the next `Pong`, about
    /// a second later, so a busy link or a refusal does not spin.
    Failed,
    /// The track ended: fetch the objects still waiting, `ClearTrack`, and
    /// the channel is free again.
    Releasing,
}

impl Step {
    /// What the other tasks are told about a channel at this step.
    fn state(self) -> MoqChannelState {
        match self {
            Step::Unused | Step::Releasing => MoqChannelState::Unused,
            Step::Ready => MoqChannelState::Ready,
            Step::Failed => MoqChannelState::Error,
            _ => MoqChannelState::Pending,
        }
    }

    /// True for a step that sends a request.
    fn sends(self) -> bool {
        matches!(
            self,
            Step::Clearing | Step::Binding | Step::Starting | Step::Releasing
        )
    }
}

/// A track namespace kept in fixed buffers, sized by the limits of `moq.rs`.
struct StoredNamespace {
    fields: [[u8; MAX_NAMESPACE_FIELD_SIZE]; MAX_NAMESPACE_FIELDS],
    lens: [u8; MAX_NAMESPACE_FIELDS],
    count: u8,
}

impl StoredNamespace {
    const fn new() -> Self {
        StoredNamespace {
            fields: [[0; MAX_NAMESPACE_FIELD_SIZE]; MAX_NAMESPACE_FIELDS],
            lens: [0; MAX_NAMESPACE_FIELDS],
            count: 0,
        }
    }

    /// Copies the fields in, or returns false, changing nothing, if they do
    /// not fit: too many, or one empty or too long.
    fn set<'a>(&mut self, fields: impl Iterator<Item = &'a [u8]> + Clone) -> bool {
        let fits = fields.clone().count() <= MAX_NAMESPACE_FIELDS
            && fields
                .clone()
                .all(|f| !f.is_empty() && f.len() <= MAX_NAMESPACE_FIELD_SIZE);
        if !fits {
            return false;
        }
        self.count = 0;
        for (i, field) in fields.enumerate() {
            self.fields[i][..field.len()].copy_from_slice(field);
            self.lens[i] = field.len() as u8;
            self.count += 1;
        }
        true
    }

    fn field(&self, i: usize) -> Option<&[u8]> {
        if i >= usize::from(self.count) {
            return None;
        }
        Some(&self.fields[i][..usize::from(self.lens[i])])
    }

    fn iter(&self) -> impl Iterator<Item = &[u8]> + Clone {
        (0..usize::from(self.count)).filter_map(|i| self.field(i))
    }

    /// Runs `f` with the fields as slices, as HALO's encoder wants them.
    fn with_slices<R>(&self, f: impl FnOnce(&[&[u8]]) -> R) -> R {
        let mut slices: [&[u8]; MAX_NAMESPACE_FIELDS] = [&[]; MAX_NAMESPACE_FIELDS];
        for (i, slice) in slices.iter_mut().enumerate() {
            *slice = self.field(i).unwrap_or(&[]);
        }
        f(&slices[..usize::from(self.count)])
    }
}

/// The full track name of a channel, kept in fixed buffers until `SetTrack`
/// sends it, and while the channel is in use.
pub struct TrackName {
    namespace: StoredNamespace,
    name: [u8; MAX_TRACK_NAME_SIZE],
    name_len: u8,
}

impl TrackName {
    const fn new() -> Self {
        TrackName {
            namespace: StoredNamespace::new(),
            name: [0; MAX_TRACK_NAME_SIZE],
            name_len: 0,
        }
    }

    /// Copies a name in, or returns false, changing nothing, if it does not
    /// fit the limits of `moq.rs`. The name is empty for a prefix.
    fn set<'a>(&mut self, namespace: impl Iterator<Item = &'a [u8]> + Clone, name: &[u8]) -> bool {
        if name.len() > MAX_TRACK_NAME_SIZE || !self.namespace.set(namespace) {
            return false;
        }
        self.name[..name.len()].copy_from_slice(name);
        self.name_len = name.len() as u8;
        true
    }

    /// The number of namespace fields.
    pub fn namespace_len(&self) -> usize {
        usize::from(self.namespace.count)
    }

    /// Namespace field `i`.
    pub fn namespace_field(&self, i: usize) -> Option<&[u8]> {
        self.namespace.field(i)
    }

    /// The track name.
    pub fn name(&self) -> &[u8] {
        &self.name[..usize::from(self.name_len)]
    }

    /// True if it is this name.
    fn is<'a>(&self, namespace: impl Iterator<Item = &'a [u8]>, name: &[u8]) -> bool {
        self.name() == name && self.namespace.iter().eq(namespace)
    }
}

/// A MoQ channel: one track, published or subscribed to.
struct Channel {
    channel_type: MoqChannelType,
    /// Where the track came from, which says which track gives up its
    /// channel when every channel is in use.
    source: TrackSource,
    /// When the track was given the channel: `Link::next_seq` then.
    seq: u16,
    step: Step,
    /// The step's request was sent and has no response yet.
    sent: bool,
    /// Objects the mailbox announced that are not fetched yet.
    objects: u8,
    /// The state the other tasks were last told.
    reported: MoqChannelState,
    name: TrackName,
}

impl Channel {
    const fn new() -> Self {
        Channel {
            channel_type: MoqChannelType::Publish,
            source: TrackSource::Discovered,
            seq: 0,
            step: Step::Unused,
            sent: false,
            objects: 0,
            reported: MoqChannelState::Unused,
            name: TrackName::new(),
        }
    }

    /// True if it has a track, which may still be being set up.
    fn in_use(&self) -> bool {
        !matches!(self.step, Step::Unused | Step::Releasing)
    }

    /// True if objects on its TID are for its track: set up, or ended with
    /// objects still to fetch. Before that, they would be for the track the
    /// channel had before.
    fn receiving(&self) -> bool {
        matches!(self.step, Step::Ready | Step::Releasing)
    }

    /// True if its track was started, so the end of a track on its TID is
    /// the end of this one.
    fn started(&self) -> bool {
        matches!(
            self.step,
            Step::Starting | Step::WaitingForRelay | Step::Ready
        )
    }

    /// True if its next request is due.
    fn due(&self) -> bool {
        // Objects still waiting are fetched before the TID is cleared, as
        // that discards them (§4.3.2).
        self.step.sends() && !self.sent && !(self.step == Step::Releasing && self.objects > 0)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum NamespaceState {
    Unused,
    /// To send, after the link comes up or the relay comes back.
    Due,
    Sent,
    Done,
    /// Refused, or no answer: sent again after the next `Pong`.
    Failed,
}

/// A namespace prefix to discover tracks under (§4.3.11).
struct NamespaceSub {
    state: NamespaceState,
    prefix: StoredNamespace,
}

impl NamespaceSub {
    const fn new() -> Self {
        NamespaceSub {
            state: NamespaceState::Unused,
            prefix: StoredNamespace::new(),
        }
    }
}

/// What a request is for, so its response, an `Error` (which has no TID) or
/// a timeout reaches the right channel or namespace.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Owner {
    /// The request of a channel's step.
    Channel {
        index: u8,
        step: Step,
    },
    Namespace(u8),
}

/// Sends a frame; returns false if there is no room to send it now.
type Transport<'t> = &'t mut dyn FnMut(&[u8]) -> bool;

/// Sends a request, encoded in `tx`, and has `requester` keep track of it.
/// Returns its Request ID, or `None` if it could not be sent now; the caller
/// tries again on a later run.
fn send_request(
    requester: &mut Requester,
    tx: &mut [u8; halo::MAX_FRAME],
    out: Transport,
    msg: &Message,
    now: u32,
) -> Option<RequestId> {
    let Some(id) = requester.start(msg.ty(), now) else {
        debug!("NetLink has 8 requests outstanding");
        return None;
    };
    let sent = match halo::encode_frame(tx, id, msg) {
        Ok(frame) => out(frame),
        Err(_) => {
            warn!("NetLink could not encode type {}", msg.ty().0);
            false
        }
    };
    if !sent {
        requester.cancel(id);
        return None;
    }
    Some(id)
}

/// The HALO side of the task. It never touches hardware: bytes go out
/// through a `Transport` and come in as decoded frames, so tests can drive it.
pub struct Link {
    requester: Requester,
    tx: [u8; halo::MAX_FRAME],
    up: bool,
    last_ping_ms: u32,
    channels: [Channel; MAX_CHANNELS],
    namespaces: [NamespaceSub; MAX_NAMESPACES],
    /// The owner of each outstanding set up request.
    owners: [Option<(RequestId, Owner)>; halo::MAX_OUTSTANDING],
    /// Channel states that may still be reported before the next `poll`.
    reports_left: u8,
    /// Counts the tracks given a channel, so the oldest can be found.
    next_seq: u16,
}

/// The most channel states reported from one `poll` to the next.
const REPORTS_PER_RUN: u8 = 3;

impl Link {
    const fn new() -> Self {
        Link {
            requester: Requester::new(),
            tx: [0; halo::MAX_FRAME],
            up: false,
            last_ping_ms: 0,
            channels: [const { Channel::new() }; MAX_CHANNELS],
            namespaces: [const { NamespaceSub::new() }; MAX_NAMESPACES],
            owners: [None; halo::MAX_OUTSTANDING],
            reports_left: REPORTS_PER_RUN,
            next_seq: 0,
        }
    }

    fn request(&mut self, out: Transport, msg: &Message, now: u32) -> Option<RequestId> {
        send_request(&mut self.requester, &mut self.tx, out, msg, now)
    }

    /// True if a background request may be sent now.
    fn room(&self) -> bool {
        self.requester.outstanding() < BACKGROUND_REQUESTS
    }

    fn set_owner(&mut self, id: RequestId, owner: Owner) {
        if let Some(slot) = self.owners.iter_mut().find(|o| o.is_none()) {
            *slot = Some((id, owner));
        }
    }

    fn take_owner(&mut self, id: RequestId) -> Option<Owner> {
        let slot = self
            .owners
            .iter_mut()
            .find(|o| o.is_some_and(|(i, _)| i == id))?;
        slot.take().map(|(_, owner)| owner)
    }

    /// Forgets the requests of a channel, so their late responses are
    /// ignored.
    fn forget_channel(&mut self, index: usize) {
        for slot in &mut self.owners {
            if matches!(slot, Some((_, Owner::Channel { index: i, .. })) if usize::from(*i) == index)
            {
                *slot = None;
            }
        }
    }

    /// Gives a track a channel, and starts setting it up once the link is
    /// up. Returns the channel, or `None` if it gets none.
    fn setup_channel(&mut self, setup: &MoqSetupChannel) -> Option<u16> {
        let track = setup.track();
        let namespace = track.namespace().iter().copied();
        self.want(
            setup.channel_type(),
            namespace,
            track.name(),
            setup.source(),
        )
    }

    /// Gives a track a channel: the one it already has, a free one, or the
    /// one of the oldest track from the least important source that is less
    /// important than `source`. A track that already has a channel keeps it,
    /// and keeps the more important of the two sources. A track is never
    /// both published and subscribed to: this device has its own objects.
    /// For `SubscribeTracks`, the name is empty and the namespace is a prefix.
    ///
    /// A channel that is taken over is set up from the beginning, and
    /// `ClearTrack` ends the track it had (§4.3.2). That track is only given
    /// a channel again if it is asked for again: a discovered one when its
    /// roster arrives or the namespace is subscribed again.
    fn want<'a>(
        &mut self,
        channel_type: MoqChannelType,
        namespace: impl Iterator<Item = &'a [u8]> + Clone,
        name: &[u8],
        source: TrackSource,
    ) -> Option<u16> {
        if (channel_type == MoqChannelType::SubscribeTracks) != name.is_empty() {
            warn!(
                "NetLink track {} does not fit its channel type, dropped",
                name
            );
            return None;
        }
        let same = |c: &Channel| c.in_use() && c.name.is(namespace.clone(), name);
        if let Some(index) = self.channels.iter().position(same) {
            debug!("NetLink already has track {} on channel {}", name, index);
            let channel = &mut self.channels[index];
            if channel.channel_type != channel_type {
                return None;
            }
            channel.source = channel.source.max(source);
            return Some(index as u16);
        }
        let Some(index) = self.free_channel(source) else {
            warn!("NetLink has no channel for track {}, dropped", name);
            return None;
        };
        let channel = &mut self.channels[index];
        // checked before the channel changes, so a bad name takes nothing
        if !channel.name.set(namespace, name) {
            warn!("NetLink track {} does not fit a channel, dropped", name);
            return None;
        }
        if channel.step == Step::Unused {
            info!("NetLink channel {} is for track {}", index, name);
        } else {
            info!("NetLink channel {} is taken over by track {}", index, name);
        }
        channel.channel_type = channel_type;
        channel.source = source;
        channel.seq = self.next_seq;
        channel.objects = 0;
        self.next_seq = self.next_seq.wrapping_add(1);
        self.forget_channel(index);
        self.start(index);
        Some(index as u16)
    }

    /// Ends a track that is no longer wanted, unless a more important source
    /// asked for it too. Its channel fetches the objects still waiting, frees
    /// the TID with `ClearTrack` (§4.3.2), and is then free for another
    /// track. Returns the channel, or `None` if the track has none.
    fn release_channel(
        &mut self,
        setup: &MoqSetupChannel,
        out: Transport,
        now: u32,
    ) -> Option<u16> {
        let track = setup.track();
        let namespace = track.namespace().iter().copied();
        let index = self.channels.iter().position(|c| {
            c.in_use()
                && c.channel_type == setup.channel_type()
                && c.name.is(namespace.clone(), track.name())
        })?;
        if self.channels[index].source > setup.source() {
            return None;
        }
        info!(
            "NetLink channel {} lets go of track {}",
            index,
            track.name()
        );
        self.forget_channel(index);
        // with the link down, the TID is cleared when the channel is next used
        let step = if self.up {
            Step::Releasing
        } else {
            Step::Unused
        };
        self.set_step(index, step);
        self.pump(out, now);
        Some(index as u16)
    }

    /// A free channel, or else the channel of the oldest track from the
    /// least important source that is less important than `source`.
    fn free_channel(&self, source: TrackSource) -> Option<usize> {
        if let Some(index) = self.channels.iter().position(|c| c.step == Step::Unused) {
            return Some(index);
        }
        let next = self.next_seq;
        self.channels
            .iter()
            .enumerate()
            .filter(|(_, c)| c.in_use() && c.source < source)
            // the age, as the count wraps around
            .min_by_key(|(_, c)| (c.source, core::cmp::Reverse(next.wrapping_sub(c.seq))))
            .map(|(index, _)| index)
    }

    /// Starts a channel's set up from the beginning.
    fn start(&mut self, index: usize) {
        self.set_step(index, Step::Clearing);
    }

    /// Asks for the tracks under a namespace prefix. Asking again for one
    /// already subscribed sends it again, so the Net chip reports its tracks
    /// again (§4.3.11).
    fn subscribe_namespace(&mut self, sub: &MoqSubscribeNamespace) {
        let prefix = sub.namespace();
        let same = |n: &NamespaceSub| {
            n.state != NamespaceState::Unused && n.prefix.iter().eq(prefix.iter().copied())
        };
        let index = match self.namespaces.iter().position(same) {
            Some(index) => index,
            None => {
                let Some(index) = self
                    .namespaces
                    .iter()
                    .position(|n| n.state == NamespaceState::Unused)
                else {
                    warn!("NetLink has no room for another namespace");
                    return;
                };
                if !self.namespaces[index].prefix.set(prefix.iter().copied()) {
                    warn!("NetLink namespace does not fit");
                    return;
                }
                index
            }
        };
        self.namespaces[index].state = NamespaceState::Due;
    }

    /// Moves a channel to `step`. The other tasks hear of the new state from
    /// `report`.
    fn set_step(&mut self, index: usize, step: Step) {
        let Some(channel) = self.channels.get_mut(index) else {
            return;
        };
        channel.step = step;
        channel.sent = false;
        if step == Step::Unused {
            channel.objects = 0;
        }
    }

    /// Tells the other tasks the state of the channels whose state changed,
    /// a few at a time: the queue to the dispatcher holds only 10 messages
    /// per run, and a link going down changes every channel at once. A state
    /// that changes and changes back before it is reported is not reported.
    fn report(&mut self, sender: &mut crate::mpsc::Sender<Msg>) {
        for (index, channel) in self.channels.iter_mut().enumerate() {
            if self.reports_left == 0 {
                return;
            }
            let state = channel.step.state();
            if state != channel.reported {
                channel.reported = state;
                self.reports_left -= 1;
                sender.send(Msg::MoqChannelStatus {
                    channel_id: index as u16,
                    state,
                });
            }
        }
    }

    /// The index of the channel of a TID, if it is in use.
    fn bound(&self, tid: Option<Tid>) -> Option<usize> {
        let index = usize::from(tid_channel(tid?));
        let channel = self.channels.get(index)?;
        (channel.step != Step::Unused).then_some(index)
    }

    /// Timeouts, the keepalive ping, the mailbox, and the set up.
    fn poll(
        &mut self,
        out: Transport,
        mail_waiting: bool,
        sender: &mut crate::mpsc::Sender<Msg>,
        now: u32,
    ) {
        while let Some(lost) = self.requester.expired(now, RESPONSE_TIMEOUT_MS) {
            warn!("NetLink got no response to type {}", lost.ty.0);
            if lost.ty == Type::PING {
                self.set_up(false);
            } else if let Some(owner) = self.take_owner(lost.id) {
                self.failed(owner);
            }
        }

        let ping_due = now.wrapping_sub(self.last_ping_ms) >= PING_EVERY_MS;
        if ping_due
            && !self.requester.is_pending(Type::PING)
            && self.request(out, &Message::Ping, now).is_some()
        {
            self.last_ping_ms = now;
        }

        if mail_waiting && self.up && !self.requester.is_pending(Type::FIND_MAIL) {
            self.request(out, &Message::FindMail, now);
        }

        self.pump(out, now);
        self.reports_left = REPORTS_PER_RUN;
        self.report(sender);
    }

    /// Sends the background requests that are due, while there is room:
    /// object fetches first, then namespaces, then channel set up.
    fn pump(&mut self, out: Transport, now: u32) {
        if !self.up {
            return;
        }
        for index in 0..MAX_CHANNELS {
            while self.channels[index].objects > 0 {
                let Some(tid) = channel_tid(index as u16) else {
                    break;
                };
                if !self.room() || self.request(out, &Message::RecvObj(tid), now).is_none() {
                    return;
                }
                self.channels[index].objects -= 1;
            }
        }
        for index in 0..MAX_NAMESPACES {
            if self.namespaces[index].state != NamespaceState::Due {
                continue;
            }
            if !self.room() || !self.send_namespace(index, out, now) {
                return;
            }
        }
        for index in 0..MAX_CHANNELS {
            if !self.channels[index].due() {
                continue;
            }
            if !self.room() || !self.send_step(index, out, now) {
                return;
            }
        }
    }

    fn send_namespace(&mut self, index: usize, out: Transport, now: u32) -> bool {
        let Link {
            requester,
            tx,
            namespaces,
            ..
        } = self;
        let id = namespaces[index]
            .prefix
            .with_slices(|fields| match TrackNamespace::new(fields) {
                Ok(prefix) => send_request(
                    requester,
                    tx,
                    out,
                    &Message::SubscribeNamespace(prefix),
                    now,
                ),
                Err(_) => None,
            });
        let Some(id) = id else {
            return false;
        };
        self.namespaces[index].state = NamespaceState::Sent;
        self.set_owner(id, Owner::Namespace(index as u8));
        true
    }

    /// Sends the request of a channel's step. Returns false if it could not
    /// be sent now; a track name HALO does not allow fails the channel.
    fn send_step(&mut self, index: usize, out: Transport, now: u32) -> bool {
        let Some(tid) = channel_tid(index as u16) else {
            return false;
        };
        let Link {
            requester,
            tx,
            channels,
            ..
        } = self;
        let channel = &channels[index];
        let step = channel.step;
        let id = match step {
            Step::Clearing | Step::Releasing => {
                send_request(requester, tx, out, &Message::ClearTrack(tid), now)
            }
            Step::Binding => {
                let name = &channel.name;
                let prefix = channel.channel_type == MoqChannelType::SubscribeTracks;
                let full = name.namespace.with_slices(|fields| {
                    let msg = if prefix {
                        TrackNamespace::new(fields)
                            .map(|prefix| Message::SubscribeTracks { tid, prefix })
                    } else {
                        FullTrackName::new(fields, name.name())
                            .map(|name| Message::SetTrack { tid, name })
                    };
                    match msg {
                        Ok(msg) => Ok(send_request(requester, tx, out, &msg, now)),
                        Err(_) => Err(()),
                    }
                });
                match full {
                    Ok(id) => id,
                    Err(()) => {
                        warn!("NetLink channel {} has a bad track name", index);
                        self.set_step(index, Step::Failed);
                        return true;
                    }
                }
            }
            Step::Starting => {
                let msg = match channel.channel_type {
                    MoqChannelType::Publish => Message::Publish(tid),
                    MoqChannelType::Subscribe => Message::Subscribe(tid),
                    // subscribed by the `SubscribeTracks` of `Binding`
                    MoqChannelType::SubscribeTracks => return true,
                };
                send_request(requester, tx, out, &msg, now)
            }
            _ => return true,
        };
        let Some(id) = id else {
            return false;
        };
        self.channels[index].sent = true;
        self.set_owner(
            id,
            Owner::Channel {
                index: index as u8,
                step,
            },
        );
        true
    }

    /// A channel's or namespace's request failed or got no answer.
    fn failed(&mut self, owner: Owner) {
        match owner {
            Owner::Channel { index, step } => {
                let index = usize::from(index);
                if self.channels[index].step != step {
                    return;
                }
                // a TID that could not be cleared is cleared again when the
                // channel is next used
                let next = if step == Step::Releasing {
                    Step::Unused
                } else {
                    Step::Failed
                };
                self.set_step(index, next);
            }
            Owner::Namespace(index) => {
                self.namespaces[usize::from(index)].state = NamespaceState::Failed;
            }
        }
    }

    /// A channel's or namespace's request succeeded: on to the next step,
    /// sent straight away if there is room.
    fn done(&mut self, owner: Owner, out: Transport, now: u32) {
        let index = match owner {
            Owner::Namespace(index) => {
                self.namespaces[usize::from(index)].state = NamespaceState::Done;
                return;
            }
            Owner::Channel { index, step } if self.channels[usize::from(index)].step == step => {
                usize::from(index)
            }
            Owner::Channel { .. } => return,
        };
        let channel = &self.channels[index];
        let next = match (channel.step, channel.channel_type) {
            (Step::Clearing, _) => Step::Binding,
            // `SubscribeTracks` binds and subscribes at once
            (Step::Binding, MoqChannelType::SubscribeTracks) => {
                info!("NetLink channel {} gets the tracks under its prefix", index);
                Step::Ready
            }
            (Step::Binding, _) => Step::Starting,
            (Step::Starting, MoqChannelType::Publish) => Step::WaitingForRelay,
            (Step::Starting, MoqChannelType::Subscribe) => {
                info!("NetLink channel {} is subscribed", index);
                Step::Ready
            }
            (Step::Releasing, _) => Step::Unused,
            _ => return,
        };
        self.set_step(index, next);
        if self.up && self.channels[index].due() && self.room() {
            self.send_step(index, out, now);
        }
    }

    fn set_up(&mut self, up: bool) {
        if up != self.up {
            info!("NetLink to the Net chip is {}", up_down(up));
        }
        self.up = up;
        if up {
            return;
        }
        // The Net chip may have reset: everything is set up again when the
        // link is back, and late responses are ignored.
        self.owners = [None; halo::MAX_OUTSTANDING];
        for index in 0..MAX_CHANNELS {
            match self.channels[index].step {
                Step::Unused => {}
                Step::Releasing => self.set_step(index, Step::Unused),
                _ => {
                    self.channels[index].objects = 0;
                    self.start(index);
                }
            }
        }
        for namespace in &mut self.namespaces {
            if namespace.state != NamespaceState::Unused {
                namespace.state = NamespaceState::Due;
            }
        }
    }

    /// Handles one frame from the Net chip.
    fn on_frame(
        &mut self,
        frame: &Frame,
        out: Transport,
        sender: &mut crate::mpsc::Sender<Msg>,
        now: u32,
    ) {
        self.handle_frame(frame, out, sender, now);
        self.report(sender);
    }

    fn handle_frame(
        &mut self,
        frame: &Frame,
        out: Transport,
        sender: &mut crate::mpsc::Sender<Msg>,
        now: u32,
    ) {
        let request = match self.requester.finish(&frame.header) {
            Ok(ty) => ty,
            Err(_) => {
                warn!(
                    "NetLink got an unexpected response, type {}",
                    frame.header.ty.0
                );
                return;
            }
        };
        let owner = self.take_owner(frame.header.id);
        let Ok(msg) = frame.message() else {
            warn!("NetLink could not decode type {}", frame.header.ty.0);
            if let Some(owner) = owner {
                self.failed(owner);
            }
            return;
        };
        match msg {
            Message::Pong => {
                self.set_up(true);
                for index in 0..MAX_CHANNELS {
                    if self.channels[index].step == Step::Failed {
                        self.start(index);
                    }
                }
                for namespace in &mut self.namespaces {
                    if namespace.state == NamespaceState::Failed {
                        namespace.state = NamespaceState::Due;
                    }
                }
            }
            Message::Mail(mail) => self.on_mail(mail, out, sender, now),
            Message::Obj(obj) => match self
                .bound(Some(obj.tid))
                .filter(|&i| self.channels[i].receiving())
            {
                Some(_) => deliver_object(&obj, sender),
                None => warn!("NetLink object on unused track {}", obj.tid.get()),
            },
            Message::Error { request, code, .. } => {
                let Some(owner) = owner else {
                    warn!("NetLink type {} failed with error {}", request.0, code.0);
                    return;
                };
                if matches!(owner, Owner::Channel { step, .. } if step == Step::Clearing) {
                    // the TID was not bound: nothing to clear
                    self.done(owner, out, now);
                } else {
                    warn!("NetLink type {} failed with error {}", request.0, code.0);
                    self.failed(owner);
                }
            }
            Message::ClearTrackOk(_)
            | Message::SetTrackOk(_)
            | Message::PublishOk(_)
            | Message::SubscribeOk(_)
            | Message::SubscribeTracksOk(_)
            | Message::SubscribeNamespaceOk => {
                if let Some(owner) = owner {
                    self.done(owner, out, now);
                }
            }
            _ => debug!(
                "NetLink ignored type {} for type {}",
                frame.header.ty.0, request.0
            ),
        }
    }

    fn on_mail(
        &mut self,
        mail: Mail,
        out: Transport,
        sender: &mut crate::mpsc::Sender<Msg>,
        now: u32,
    ) {
        let tid = mail.tid.map_or(0, Tid::get);
        let channel = self.bound(mail.tid);
        match mail.event {
            MailEvent::ObjectAvailable => match channel.filter(|&i| self.channels[i].receiving()) {
                Some(index) => {
                    let c = &mut self.channels[index];
                    c.objects = c.objects.saturating_add(1);
                    self.pump(out, now);
                }
                None => warn!("NetLink object on unused track {}", tid),
            },
            MailEvent::PublishReady => {
                if let Some(index) = channel.filter(|&i| {
                    let c = &self.channels[i];
                    c.channel_type == MoqChannelType::Publish
                        && matches!(c.step, Step::Starting | Step::WaitingForRelay)
                }) {
                    info!("NetLink channel {} on track {} is ready", index, tid);
                    self.set_step(index, Step::Ready);
                }
            }
            MailEvent::PublishEnded(reason) | MailEvent::SubscriptionEnded(reason) => {
                warn!("NetLink track {} ended, reason {}", tid, reason.0);
                if let Some(index) = channel.filter(|&i| self.channels[i].started()) {
                    // free the TID; the objects still waiting are fetched first
                    self.forget_channel(index);
                    self.set_step(index, Step::Releasing);
                    self.pump(out, now);
                }
            }
            MailEvent::TrackAvailable(name) => {
                self.on_track_available(&name);
                self.pump(out, now);
            }
            MailEvent::WifiStatus(status) => sender.send(Msg::WifiStatus(status.is_up())),
            MailEvent::RelayStatus(status) => {
                info!("NetLink relay is {}", up_down(status.is_up()));
                sender.send(Msg::MoqRelayStatus(status.is_up()));
            }
            MailEvent::CurrentTime(unix_ms) => sender.send(Msg::CurrentTime { unix_ms }),
            _ => {}
        }
        if mail.pending > 0 {
            self.request(out, &Message::FindMail, now);
        }
    }

    /// Gives a track the Net chip discovered a channel, and subscribes to
    /// it. A name that already has a channel is a duplicate (§4.3.11).
    fn on_track_available(&mut self, name: &FullTrackName) {
        let source = TrackSource::Discovered;
        self.want(
            MoqChannelType::Subscribe,
            name.namespace(),
            name.name(),
            source,
        );
    }

    /// Sends one object on a publish channel, straight from the caller's
    /// payload.
    fn publish_object(&mut self, publish: &MoqPublishObject, out: Transport, now: u32) {
        let id = publish.channel_id();
        let ready = self
            .channels
            .get(usize::from(id))
            .is_some_and(|c| c.step == Step::Ready && c.channel_type == MoqChannelType::Publish);
        let Some(tid) = channel_tid(id).filter(|_| ready) else {
            warn!("NetLink channel {} is not ready, object dropped", id);
            return;
        };
        let obj = Object {
            tid,
            group: publish.group_id(),
            object: publish.object_id(),
            data: publish.payload(),
        };
        if self.request(out, &Message::SendObj(obj), now).is_none() {
            warn!("NetLink could not send an object now, dropped");
        }
    }
}

/// Passes a received object on as `MoqObject`.
fn deliver_object(obj: &Object, sender: &mut crate::mpsc::Sender<Msg>) {
    if obj.data.len() > MAX_PAYLOAD_SIZE {
        warn!("NetLink object has {} bytes, dropped", obj.data.len());
        return;
    }
    let mut payload = Vec::<u8, MAX_PAYLOAD_SIZE>::new(0);
    for byte in obj.data {
        payload.push(*byte);
    }
    sender.send(Msg::MoqObject {
        channel_id: tid_channel(obj.tid),
        group_id: obj.group,
        object_id: obj.object,
        payload,
    });
}

fn up_down(up: bool) -> &'static [u8] {
    if up { b"up" } else { b"down" }
}

/// Milliseconds, wrapping, for the requester's timeouts.
fn now_ms() -> u32 {
    (hal::timer::current_time().as_u64() / 1000) as u32
}

/// Gives a track a channel, and asks the Net chip to publish or subscribe to
/// it (`moq.rs`). Returns the channel, or `None` if it gets none. How it goes
/// arrives later as `MoqChannelStatus`. Does nothing on a board without a
/// Net chip.
pub fn setup_channel(net: &NetLink, data: &mut Data, setup: &MoqSetupChannel) -> Option<u16> {
    if !net.present() {
        return None;
    }
    data.link.setup_channel(setup)
}

/// Ends a track given a channel by `setup_channel` that is no longer wanted,
/// unless a more important source asked for it too. Returns its channel,
/// which is free again once `MoqChannelStatus` says `Unused`, or `None` if
/// the track has none. Does nothing on a board without a Net chip.
pub fn release_channel(net: &NetLink, data: &mut Data, setup: &MoqSetupChannel) -> Option<u16> {
    if !net.present() {
        return None;
    }
    let mut out = |frame: &[u8]| net.send(frame);
    data.link.release_channel(setup, &mut out, now_ms())
}

/// Asks the Net chip for the tracks under a namespace prefix. NetLink
/// subscribes to each on a free channel and reports it with
/// `MoqChannelStatus`. Sent again after the link comes back. Does nothing on
/// a board without a Net chip.
pub fn subscribe_namespace(net: &NetLink, data: &mut Data, sub: &MoqSubscribeNamespace) {
    if net.present() {
        data.link.subscribe_namespace(sub);
    }
}

/// Sends one object on a channel that is ready. The object is dropped, with
/// a warning, if the channel is not ready or the link is busy. Does nothing
/// on a board without a Net chip.
pub fn publish_object(net: &NetLink, data: &mut Data, publish: &MoqPublishObject) {
    if net.present() {
        let mut out = |frame: &[u8]| net.send(frame);
        data.link.publish_object(publish, &mut out, now_ms());
    }
}

pub fn recv(
    msg: &Msg,
    sender: &mut crate::mpsc::Sender<Msg>,
    _bsp: &mut bsp::BSP,
    _task_data: &mut TaskData,
    _metrics: &mut Metrics,
) {
    // Nothing sends encrypted text to NET any more: just echo it back.
    if let Msg::EncTxtMsgOut {
        object_id,
        group_id,
        track_alias,
        key_id,
        auth_tag,
        ..
    } = msg
    {
        let mut txt = Vec::<u8, 160>::new(0);
        txt.push(b'H');
        txt.push(b'i');
        sender.send(Msg::EncTxtMsgIn {
            object_id: *object_id,
            group_id: *group_id,
            track_alias: *track_alias,
            key_id: *key_id,
            enc_text: txt,
            auth_tag: *auth_tag,
        });
    }
}

impl Task for NetLinkTask {
    /// Decodes what the Net chip sent, then sends what is due.
    fn run(
        &self,
        sender: &mut crate::mpsc::Sender<Msg>,
        bsp: &mut bsp::BSP,
        task_data: &mut TaskData,
        _metrics: &mut Metrics,
    ) {
        let net = &bsp.netlink;
        if !net.present() {
            return;
        }
        let now = now_ms();
        let Data { decoder, link } = &mut task_data.netlink;
        let mut out = |frame: &[u8]| net.send(frame);

        net.receive(|bytes| {
            let mut rest = bytes;
            while let Some(result) = decoder.feed(&mut rest) {
                match result {
                    Ok(frame) => link.on_frame(&frame, &mut out, sender, now),
                    Err(error) => log_rx_error(&error),
                }
            }
            bytes.len()
        });

        link.poll(&mut out, net.mail_waiting(), sender, now);
        net.allow_media(link.up);
    }

    /// Returns the information about the NetLink task.
    fn info(&self) -> &'static TaskInfo {
        &NETLINK_TASK_INFO
    }
}

fn log_rx_error(error: &RxError) {
    match error {
        RxError::BadLength(h) => warn!("NetLink dropped a frame with length {}", h.len),
        RxError::BadChecksum(h) => warn!("NetLink dropped type {} with a bad checksum", h.ty.0),
        RxError::VersionMismatch(h) => {
            warn!("NetLink dropped version {} from the Net chip", h.version)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::channel::mpsc;
    use crate::moq;
    use halo::{ErrorCode, Header, Reason, RequestId, encode_frame};

    /// Channel 0 is TID 1.
    const TID: Tid = Tid::new(1).unwrap();
    /// The first discovered track gets channel 1, TID 2.
    const TID2: Tid = Tid::new(2).unwrap();

    const ROOM: [&[u8]; 2] = [b"mocha_v1", b"general"];

    type Requests = std::vec::Vec<(Header, std::vec::Vec<u8>)>;

    /// Plays the Net chip: decodes what the UI sent and answers it.
    struct NetChip {
        sent: std::vec::Vec<std::vec::Vec<u8>>,
    }

    impl NetChip {
        fn new() -> Self {
            NetChip {
                sent: std::vec::Vec::new(),
            }
        }

        /// The UI's requests since the last call, as (header, value).
        fn requests(&mut self) -> Requests {
            let mut decoder = Decoder::new();
            let mut all = std::vec::Vec::new();
            for bytes in self.sent.drain(..) {
                let mut input = &bytes[..];
                let frame = decoder.feed(&mut input).unwrap().unwrap();
                all.push((frame.header, frame.value.to_vec()));
            }
            all
        }

        fn out(&mut self) -> impl FnMut(&[u8]) -> bool + '_ {
            |f: &[u8]| {
                self.sent.push(f.to_vec());
                true
            }
        }
    }

    /// Feeds one response frame to the link.
    fn answer(
        link: &mut Link,
        chip: &mut NetChip,
        to: &Header,
        msg: Message,
        sender: &mut mpsc::Sender<Msg>,
    ) {
        let mut buf = [0; halo::MAX_FRAME];
        let bytes = encode_frame(&mut buf, to.id, &msg).unwrap().to_vec();
        let mut decoder = Decoder::new();
        let mut input = &bytes[..];
        let frame = decoder.feed(&mut input).unwrap().unwrap();
        link.on_frame(&frame, &mut chip.out(), sender, 0);
    }

    /// Answers a `FindMail` with one event, and `pending` more to come.
    fn mail_pending(
        link: &mut Link,
        chip: &mut NetChip,
        to: &Header,
        pending: u16,
        tid: Option<Tid>,
        event: MailEvent,
        sender: &mut mpsc::Sender<Msg>,
    ) {
        let mail = Mail {
            pending,
            tid,
            event,
        };
        answer(link, chip, to, Message::Mail(mail), sender);
    }

    /// Answers a `FindMail` with one event.
    fn mail(
        link: &mut Link,
        chip: &mut NetChip,
        to: &Header,
        tid: Option<Tid>,
        event: MailEvent,
        sender: &mut mpsc::Sender<Msg>,
    ) {
        mail_pending(link, chip, to, 0, tid, event, sender);
    }

    /// Answers a `FindMail` with a `TrackAvailable` for `client` in the room.
    fn track_available(
        link: &mut Link,
        chip: &mut NetChip,
        to: &Header,
        pending: u16,
        client: &[u8],
        sender: &mut mpsc::Sender<Msg>,
    ) {
        let namespace = [ROOM[0], ROOM[1], client];
        let name = FullTrackName::new(&namespace, b"msg").unwrap();
        let event = MailEvent::TrackAvailable(name);
        mail_pending(link, chip, to, pending, None, event, sender);
    }

    fn poll(
        link: &mut Link,
        chip: &mut NetChip,
        mail: bool,
        sender: &mut mpsc::Sender<Msg>,
        now: u32,
    ) {
        link.poll(&mut chip.out(), mail, sender, now);
    }

    /// The one request the UI sent, checked to be of type `ty`.
    fn one(chip: &mut NetChip, ty: Type) -> Header {
        let requests = chip.requests();
        assert_eq!(requests.len(), 1, "{requests:?}");
        assert_eq!(requests[0].0.ty, ty);
        requests[0].0
    }

    /// The one request the UI sent, decoded.
    fn one_message(chip: &mut NetChip, check: impl FnOnce(Message)) -> Header {
        let requests = chip.requests();
        assert_eq!(requests.len(), 1, "{requests:?}");
        let (header, value) = &requests[0];
        check(Message::decode(header.ty, value).unwrap());
        *header
    }

    /// Answers every request with success, as a Net chip that has nothing
    /// bound yet would, until the UI sends nothing more. Returns the
    /// requests, and checks the UI never had more than 8 outstanding.
    fn serve(link: &mut Link, chip: &mut NetChip, sender: &mut mpsc::Sender<Msg>) -> Requests {
        let mut all = Requests::new();
        loop {
            assert!(link.requester.outstanding() <= halo::MAX_OUTSTANDING);
            let requests = chip.requests();
            if requests.is_empty() {
                return all;
            }
            for (header, value) in &requests {
                let msg = Message::decode(header.ty, value).unwrap();
                let reply = match msg {
                    Message::ClearTrack(_) => Message::Error {
                        request: Type::CLEAR_TRACK,
                        code: ErrorCode::INVALID_STATE,
                        reason: b"",
                    },
                    Message::SetTrack { tid, .. } => Message::SetTrackOk(tid),
                    Message::Subscribe(tid) => Message::SubscribeOk(tid),
                    Message::Publish(tid) => Message::PublishOk(tid),
                    Message::SubscribeNamespace(_) => Message::SubscribeNamespaceOk,
                    Message::SubscribeTracks { tid, .. } => Message::SubscribeTracksOk(tid),
                    Message::Ping => Message::Pong,
                    other => panic!("unexpected {other:?}"),
                };
                answer(link, chip, header, reply, sender);
            }
            all.extend(requests);
        }
    }

    /// The chat channel that ChatMocha sets up.
    fn setup(link: &mut Link) {
        let track = moq::FullTrackName::new(&[b"mocha_v1", b"acme"], b"msg_v1_0000002a");
        let own = MoqSetupChannel::new(MoqChannelType::Publish, track, TrackSource::Own);
        assert_eq!(link.setup_channel(&own), Some(0));
    }

    /// A link that is up, with channel 0 ready.
    fn ready_link() -> Link {
        let mut link = Link::new();
        link.up = true;
        setup(&mut link);
        link.channels[0].step = Step::Ready;
        reported(&mut link);
        link
    }

    /// Drains the messages to the other tasks.
    fn drain(receiver: &mpsc::Receiver<Msg>) -> std::vec::Vec<Msg> {
        let mut all = std::vec::Vec::new();
        loop {
            match receiver.recv() {
                Msg::None => return all,
                msg => all.push(msg),
            }
        }
    }

    fn status(channel_id: u16, state: MoqChannelState) -> Msg {
        Msg::MoqChannelStatus { channel_id, state }
    }

    /// A link that is up, has the room's namespace subscribed and channel 0
    /// ready.
    /// Takes the channel states as reported, as if the other tasks had heard.
    fn reported(link: &mut Link) {
        for channel in &mut link.channels {
            channel.reported = channel.step.state();
        }
    }

    fn room_link() -> Link {
        let mut link = ready_link();
        link.subscribe_namespace(&MoqSubscribeNamespace::new(&ROOM));
        link.namespaces[0].state = NamespaceState::Done;
        link
    }

    #[test]
    fn sets_up_a_channel_publishes_and_receives_objects() {
        let (mut sender, receiver) = mpsc::channel();
        let mut link = Link::new();
        let mut chip = NetChip::new();
        setup(&mut link);

        // ping first; nothing else until the Net chip answers
        poll(&mut link, &mut chip, true, &mut sender, 1_000);
        assert!(receiver.recv() == status(0, MoqChannelState::Pending));
        let ping = one(&mut chip, Type::PING);
        answer(&mut link, &mut chip, &ping, Message::Pong, &mut sender);
        assert!(link.up);

        // channel set up, one step per response
        poll(&mut link, &mut chip, false, &mut sender, 1_010);
        let clear = one(&mut chip, Type::CLEAR_TRACK);
        let not_bound = Message::Error {
            request: Type::CLEAR_TRACK,
            code: ErrorCode::INVALID_STATE,
            reason: b"",
        };
        answer(&mut link, &mut chip, &clear, not_bound, &mut sender);
        let set_track = one_message(&mut chip, |msg| {
            let Message::SetTrack { tid, name } = msg else {
                panic!("expected SetTrack");
            };
            assert_eq!(tid, TID);
            assert_eq!(
                name.namespace().collect::<std::vec::Vec<_>>(),
                [&b"mocha_v1"[..], b"acme"]
            );
            assert_eq!(name.name(), b"msg_v1_0000002a");
        });
        answer(
            &mut link,
            &mut chip,
            &set_track,
            Message::SetTrackOk(TID),
            &mut sender,
        );
        let publish = one(&mut chip, Type::PUBLISH);
        answer(
            &mut link,
            &mut chip,
            &publish,
            Message::PublishOk(TID),
            &mut sender,
        );
        assert_eq!(link.channels[0].step, Step::WaitingForRelay);
        assert!(receiver.recv() == Msg::None, "still pending");

        // the mailbox pin brings FindMail; PublishReady makes the channel ready
        poll(&mut link, &mut chip, true, &mut sender, 1_020);
        let find = one(&mut chip, Type::FIND_MAIL);
        let ready = MailEvent::PublishReady;
        mail(&mut link, &mut chip, &find, Some(TID), ready, &mut sender);
        assert!(receiver.recv() == status(0, MoqChannelState::Ready));

        // an object to publish becomes SendObj on the channel's TID
        let publish = MoqPublishObject::new(0, 3, 7, b"yo");
        link.publish_object(&publish, &mut chip.out(), 1_030);
        let send_obj = one_message(&mut chip, |msg| {
            let Message::SendObj(obj) = msg else {
                panic!("expected SendObj");
            };
            assert_eq!(
                (obj.tid, obj.group, obj.object, obj.data),
                (TID, 3, 7, &b"yo"[..])
            );
        });
        answer(
            &mut link,
            &mut chip,
            &send_obj,
            Message::SendObjOk(TID),
            &mut sender,
        );

        // an object on the track (a loopback track, say) is fetched too
        poll(&mut link, &mut chip, true, &mut sender, 1_040);
        let find = one(&mut chip, Type::FIND_MAIL);
        let available = MailEvent::ObjectAvailable;
        mail(
            &mut link,
            &mut chip,
            &find,
            Some(TID),
            available,
            &mut sender,
        );
        let recv = one(&mut chip, Type::RECV_OBJ);
        let obj = Object {
            tid: TID,
            group: 3,
            object: 7,
            data: b"hi back",
        };
        answer(&mut link, &mut chip, &recv, Message::Obj(obj), &mut sender);
        let Msg::MoqObject {
            channel_id,
            group_id,
            object_id,
            payload,
        } = receiver.recv()
        else {
            panic!("no object delivered");
        };
        assert_eq!((channel_id, group_id, object_id), (0, 3, 7));
        assert_eq!(&payload.data[..payload.len()], b"hi back");
        assert!(receiver.recv() == Msg::None);
        mpsc::init(); // clean up after test
    }

    #[test]
    fn subscribes_to_a_namespace_and_again_after_the_link_comes_back() {
        let (mut sender, _receiver) = mpsc::channel();
        let mut link = Link::new();
        let mut chip = NetChip::new();
        link.subscribe_namespace(&MoqSubscribeNamespace::new(&ROOM));

        // nothing until the link is up
        poll(&mut link, &mut chip, false, &mut sender, 1_000);
        let ping = one(&mut chip, Type::PING);
        answer(&mut link, &mut chip, &ping, Message::Pong, &mut sender);
        poll(&mut link, &mut chip, false, &mut sender, 1_010);
        let sub = one_message(&mut chip, |msg| {
            let Message::SubscribeNamespace(prefix) = msg else {
                panic!("expected SubscribeNamespace");
            };
            assert_eq!(prefix.fields().collect::<std::vec::Vec<_>>(), ROOM);
        });
        answer(
            &mut link,
            &mut chip,
            &sub,
            Message::SubscribeNamespaceOk,
            &mut sender,
        );
        assert_eq!(link.namespaces[0].state, NamespaceState::Done);
        poll(&mut link, &mut chip, false, &mut sender, 1_020);
        assert!(chip.requests().is_empty(), "sent once");

        // asking again (ChatMocha does when the relay comes back) sends it
        // again, and uses no second slot
        link.subscribe_namespace(&MoqSubscribeNamespace::new(&ROOM));
        assert_eq!(link.namespaces[1].state, NamespaceState::Unused);
        poll(&mut link, &mut chip, false, &mut sender, 1_030);
        let sub = one(&mut chip, Type::SUBSCRIBE_NAMESPACE);
        answer(
            &mut link,
            &mut chip,
            &sub,
            Message::SubscribeNamespaceOk,
            &mut sender,
        );

        // the Net chip stops answering: when it is back, subscribe again
        poll(&mut link, &mut chip, false, &mut sender, 2_030);
        one(&mut chip, Type::PING);
        poll(&mut link, &mut chip, false, &mut sender, 2_600);
        assert!(!link.up);
        assert_eq!(link.namespaces[0].state, NamespaceState::Due);
        poll(&mut link, &mut chip, false, &mut sender, 3_600);
        let ping = one(&mut chip, Type::PING);
        answer(&mut link, &mut chip, &ping, Message::Pong, &mut sender);
        poll(&mut link, &mut chip, false, &mut sender, 3_610);
        let sub = one(&mut chip, Type::SUBSCRIBE_NAMESPACE);

        // a refusal is retried after the next Pong
        let full = Message::Error {
            request: Type::SUBSCRIBE_NAMESPACE,
            code: ErrorCode::LIMIT_REACHED,
            reason: b"",
        };
        answer(&mut link, &mut chip, &sub, full, &mut sender);
        assert_eq!(link.namespaces[0].state, NamespaceState::Failed);
        poll(&mut link, &mut chip, false, &mut sender, 4_610);
        let ping = one(&mut chip, Type::PING);
        answer(&mut link, &mut chip, &ping, Message::Pong, &mut sender);
        poll(&mut link, &mut chip, false, &mut sender, 4_620);
        one(&mut chip, Type::SUBSCRIBE_NAMESPACE);

        // there is room for two prefixes
        link.subscribe_namespace(&MoqSubscribeNamespace::new(&[b"other"]));
        link.subscribe_namespace(&MoqSubscribeNamespace::new(&[b"third"]));
        assert_eq!(link.namespaces[1].prefix.field(0), Some(&b"other"[..]));
        assert!(
            link.namespaces
                .iter()
                .all(|n| n.prefix.field(0) != Some(b"third"))
        );
        mpsc::init();
    }

    #[test]
    fn a_discovered_track_is_subscribed_on_the_next_free_tid() {
        let (mut sender, receiver) = mpsc::channel();
        let mut link = room_link();
        let mut chip = NetChip::new();
        drain(&receiver);

        poll(&mut link, &mut chip, true, &mut sender, 0);
        let find = one(&mut chip, Type::FIND_MAIL);
        track_available(&mut link, &mut chip, &find, 0, b"alice", &mut sender);
        assert!(receiver.recv() == status(1, MoqChannelState::Pending));

        // ClearTrack, SetTrack and Subscribe on TID 2
        let clear = one_message(&mut chip, |msg| assert_eq!(msg, Message::ClearTrack(TID2)));
        answer(
            &mut link,
            &mut chip,
            &clear,
            Message::ClearTrackOk(TID2),
            &mut sender,
        );
        let set_track = one_message(&mut chip, |msg| {
            let Message::SetTrack { tid, name } = msg else {
                panic!("expected SetTrack");
            };
            assert_eq!(tid, TID2);
            assert_eq!(
                name.namespace().collect::<std::vec::Vec<_>>(),
                [&b"mocha_v1"[..], b"general", b"alice"]
            );
            assert_eq!(name.name(), b"msg");
        });
        answer(
            &mut link,
            &mut chip,
            &set_track,
            Message::SetTrackOk(TID2),
            &mut sender,
        );
        let subscribe = one_message(&mut chip, |msg| assert_eq!(msg, Message::Subscribe(TID2)));
        answer(
            &mut link,
            &mut chip,
            &subscribe,
            Message::SubscribeOk(TID2),
            &mut sender,
        );
        assert!(receiver.recv() == status(1, MoqChannelState::Ready));
        assert_eq!(link.channels[1].channel_type, MoqChannelType::Subscribe);

        // its objects reach the other tasks as channel 1
        poll(&mut link, &mut chip, true, &mut sender, 10);
        let find = one(&mut chip, Type::FIND_MAIL);
        let available = MailEvent::ObjectAvailable;
        mail(
            &mut link,
            &mut chip,
            &find,
            Some(TID2),
            available,
            &mut sender,
        );
        let recv = one_message(&mut chip, |msg| assert_eq!(msg, Message::RecvObj(TID2)));
        let obj = Object {
            tid: TID2,
            group: 1,
            object: 0,
            data: b"hi from alice",
        };
        answer(&mut link, &mut chip, &recv, Message::Obj(obj), &mut sender);
        let Msg::MoqObject {
            channel_id,
            payload,
            ..
        } = receiver.recv()
        else {
            panic!("no object delivered");
        };
        assert_eq!(channel_id, 1);
        assert_eq!(&payload.data[..payload.len()], b"hi from alice");

        // the other tasks can see whose track it is
        let track = &link.channels[1].name;
        assert_eq!(track.namespace_len(), 3);
        assert_eq!(track.namespace_field(2), Some(&b"alice"[..]));
        assert_eq!(track.namespace_field(3), None);

        // and it can not be published on
        let publish = MoqPublishObject::new(1, 1, 1, b"no");
        link.publish_object(&publish, &mut chip.out(), 20);
        assert!(chip.requests().is_empty());
        assert!(receiver.recv() == Msg::None);
        mpsc::init();
    }

    #[test]
    fn a_track_reported_again_is_ignored() {
        let (mut sender, receiver) = mpsc::channel();
        let mut link = room_link();
        let mut chip = NetChip::new();
        poll(&mut link, &mut chip, true, &mut sender, 0);
        let find = one(&mut chip, Type::FIND_MAIL);
        track_available(&mut link, &mut chip, &find, 1, b"alice", &mut sender);
        let requests = chip.requests();
        assert_eq!(requests.len(), 2, "ClearTrack and the next FindMail");
        let find = requests
            .iter()
            .find(|(h, _)| h.ty == Type::FIND_MAIL)
            .unwrap()
            .0;
        let clear = requests
            .iter()
            .find(|(h, _)| h.ty == Type::CLEAR_TRACK)
            .unwrap()
            .0;
        // during the set up
        track_available(&mut link, &mut chip, &find, 0, b"alice", &mut sender);
        assert!(chip.requests().is_empty());
        answer(
            &mut link,
            &mut chip,
            &clear,
            Message::ClearTrackOk(TID2),
            &mut sender,
        );
        serve(&mut link, &mut chip, &mut sender);
        assert_eq!(link.channels[1].step, Step::Ready);

        // and once it is ready, say after the relay came back
        poll(&mut link, &mut chip, true, &mut sender, 10);
        let find = one(&mut chip, Type::FIND_MAIL);
        track_available(&mut link, &mut chip, &find, 0, b"alice", &mut sender);
        assert!(chip.requests().is_empty());
        assert!(link.channels[2..].iter().all(|c| c.step == Step::Unused));
        // our own track is not subscribed to either
        let own = [&b"mocha_v1"[..], b"acme"];
        let name = FullTrackName::new(&own, b"msg_v1_0000002a").unwrap();
        link.on_track_available(&name);
        assert!(link.channels[2].step == Step::Unused);
        drain(&receiver);
        mpsc::init();
    }

    #[test]
    fn a_track_is_dropped_when_every_channel_is_in_use() {
        let (mut sender, receiver) = mpsc::channel();
        let mut link = room_link();
        let mut chip = NetChip::new();
        for i in 1..MAX_CHANNELS {
            let client = [b'a' + i as u8];
            let namespace = [ROOM[0], ROOM[1], &client];
            link.on_track_available(&FullTrackName::new(&namespace, b"msg").unwrap());
        }
        assert!(link.channels.iter().all(|c| c.step != Step::Unused));
        reported(&mut link);

        let before = link
            .channels
            .iter()
            .map(|c| c.name.namespace_field(2).map(<[u8]>::to_vec));
        let before: std::vec::Vec<_> = before.collect();
        poll(&mut link, &mut chip, true, &mut sender, 0);
        let find = chip
            .requests()
            .into_iter()
            .find(|(h, _)| h.ty == Type::FIND_MAIL)
            .unwrap()
            .0;
        track_available(&mut link, &mut chip, &find, 0, b"zed", &mut sender);
        let after = link
            .channels
            .iter()
            .map(|c| c.name.namespace_field(2).map(<[u8]>::to_vec));
        assert_eq!(after.collect::<std::vec::Vec<_>>(), before);
        assert!(receiver.recv() == Msg::None);
        mpsc::init();
    }

    #[test]
    fn an_ended_subscription_frees_its_channel_for_the_next_track() {
        let (mut sender, receiver) = mpsc::channel();
        let mut link = room_link();
        let mut chip = NetChip::new();
        let alice = [ROOM[0], ROOM[1], b"alice"];
        link.on_track_available(&FullTrackName::new(&alice, b"msg").unwrap());
        poll(&mut link, &mut chip, false, &mut sender, 0);
        serve(&mut link, &mut chip, &mut sender);
        assert_eq!(link.channels[1].step, Step::Ready);
        drain(&receiver);

        // the last object, then the end: the object is fetched before the
        // TID is cleared, as clearing it would discard the object
        poll(&mut link, &mut chip, true, &mut sender, 10);
        let find = one(&mut chip, Type::FIND_MAIL);
        let available = MailEvent::ObjectAvailable;
        mail_pending(
            &mut link,
            &mut chip,
            &find,
            1,
            Some(TID2),
            available,
            &mut sender,
        );
        let requests = chip.requests();
        assert_eq!(requests.len(), 2);
        let recv = requests
            .iter()
            .find(|(h, _)| h.ty == Type::RECV_OBJ)
            .unwrap()
            .0;
        let find = requests
            .iter()
            .find(|(h, _)| h.ty == Type::FIND_MAIL)
            .unwrap()
            .0;
        let ended = MailEvent::SubscriptionEnded(Reason::TRACK_ENDED);
        mail(&mut link, &mut chip, &find, Some(TID2), ended, &mut sender);
        assert!(receiver.recv() == status(1, MoqChannelState::Unused));
        // the object was asked for first, and the Net chip answers in order,
        // so the TID can be cleared straight away
        let clear = one_message(&mut chip, |msg| assert_eq!(msg, Message::ClearTrack(TID2)));
        let obj = Object {
            tid: TID2,
            group: 1,
            object: 9,
            data: b"bye",
        };
        answer(&mut link, &mut chip, &recv, Message::Obj(obj), &mut sender);
        assert!(matches!(
            receiver.recv(),
            Msg::MoqObject { channel_id: 1, .. }
        ));
        // objects announced but not asked for yet are fetched before it
        link.channels[1].objects = 1;
        assert!(!link.channels[1].due());
        link.channels[1].objects = 0;
        // not free until the Net chip has cleared it
        let bob = [ROOM[0], ROOM[1], b"bob"];
        let bob = FullTrackName::new(&bob, b"msg").unwrap();
        link.on_track_available(&bob);
        assert_eq!(link.channels[2].step, Step::Clearing, "bob gets channel 2");
        poll(&mut link, &mut chip, false, &mut sender, 30);
        serve(&mut link, &mut chip, &mut sender);
        assert_eq!(link.channels[2].step, Step::Ready);
        answer(
            &mut link,
            &mut chip,
            &clear,
            Message::ClearTrackOk(TID2),
            &mut sender,
        );
        assert_eq!(link.channels[1].step, Step::Unused);
        drain(&receiver);

        // the next track reuses channel 1 and TID 2
        let carol = [ROOM[0], ROOM[1], b"carol"];
        link.on_track_available(&FullTrackName::new(&carol, b"msg").unwrap());
        assert_eq!(
            link.channels[1].name.namespace_field(2),
            Some(&b"carol"[..])
        );
        poll(&mut link, &mut chip, false, &mut sender, 40);
        let requests = serve(&mut link, &mut chip, &mut sender);
        assert!(
            requests
                .iter()
                .any(|(h, v)| { Message::decode(h.ty, v) == Ok(Message::Subscribe(TID2)) })
        );
        assert_eq!(link.channels[1].step, Step::Ready);
        drain(&receiver);
        mpsc::init();
    }

    #[test]
    fn an_ended_publication_frees_its_channel() {
        let (mut sender, receiver) = mpsc::channel();
        let mut link = ready_link();
        let mut chip = NetChip::new();
        drain(&receiver);
        poll(&mut link, &mut chip, true, &mut sender, 0);
        let find = one(&mut chip, Type::FIND_MAIL);
        let ended = MailEvent::PublishEnded(Reason::RELAY_LOST);
        mail(&mut link, &mut chip, &find, Some(TID), ended, &mut sender);
        assert!(receiver.recv() == status(0, MoqChannelState::Unused));
        let clear = one_message(&mut chip, |msg| assert_eq!(msg, Message::ClearTrack(TID)));
        answer(
            &mut link,
            &mut chip,
            &clear,
            Message::ClearTrackOk(TID),
            &mut sender,
        );
        assert_eq!(link.channels[0].step, Step::Unused);
        // nothing can be published on it now
        link.publish_object(&MoqPublishObject::new(0, 1, 2, b"Hi"), &mut chip.out(), 0);
        assert!(chip.requests().is_empty());
        assert!(receiver.recv() == Msg::None);
        mpsc::init();
    }

    #[test]
    fn many_tracks_at_once_keep_within_eight_requests() {
        let (mut sender, receiver) = mpsc::channel();
        let mut link = room_link();
        let mut chip = NetChip::new();
        drain(&receiver);

        // the Net chip reports 9 tracks in a row, while nothing is answered
        poll(&mut link, &mut chip, true, &mut sender, 0);
        let mut find = one(&mut chip, Type::FIND_MAIL);
        let mut setup = Requests::new();
        for i in 0..9u16 {
            let client = [b'a' + i as u8];
            track_available(&mut link, &mut chip, &find, 8 - i, &client, &mut sender);
            assert!(link.requester.outstanding() <= halo::MAX_OUTSTANDING);
            let requests = chip.requests();
            if i < 8 {
                find = requests
                    .iter()
                    .find(|(h, _)| h.ty == Type::FIND_MAIL)
                    .unwrap()
                    .0;
            }
            setup.extend(
                requests
                    .into_iter()
                    .filter(|(h, _)| h.ty == Type::CLEAR_TRACK),
            );
        }
        // 6 set up requests at most, so Ping and FindMail still have room
        assert_eq!(setup.len(), BACKGROUND_REQUESTS);
        assert!(
            link.channels[1..10]
                .iter()
                .all(|c| c.step == Step::Clearing)
        );
        assert!(link.channels[10..].iter().all(|c| c.step == Step::Unused));
        link.last_ping_ms = 400u32.wrapping_sub(PING_EVERY_MS);
        poll(&mut link, &mut chip, true, &mut sender, 400);
        let requests = chip.requests();
        let types: std::vec::Vec<_> = requests.iter().map(|(h, _)| h.ty).collect();
        assert_eq!(types, [Type::PING, Type::FIND_MAIL]);
        assert_eq!(link.requester.outstanding(), halo::MAX_OUTSTANDING);
        answer(
            &mut link,
            &mut chip,
            &requests[0].0,
            Message::Pong,
            &mut sender,
        );
        let none = MailEvent::None;
        mail(
            &mut link,
            &mut chip,
            &requests[1].0,
            None,
            none,
            &mut sender,
        );

        // as the Net chip answers, the rest are sent; all 9 get subscribed
        for (header, _) in &setup {
            let not_bound = Message::Error {
                request: Type::CLEAR_TRACK,
                code: ErrorCode::INVALID_STATE,
                reason: b"",
            };
            answer(&mut link, &mut chip, header, not_bound, &mut sender);
        }
        let mut ready = 0;
        for i in 0..10 {
            serve(&mut link, &mut chip, &mut sender);
            poll(&mut link, &mut chip, false, &mut sender, 410 + i);
            ready += drain(&receiver)
                .iter()
                .filter(|m| {
                    matches!(
                        m,
                        Msg::MoqChannelStatus {
                            state: MoqChannelState::Ready,
                            ..
                        }
                    )
                })
                .count();
        }
        assert!(link.channels[..10].iter().all(|c| c.step == Step::Ready));
        assert_eq!(ready, 9);
        mpsc::init();
    }

    #[test]
    fn many_objects_at_once_are_all_fetched() {
        let (mut sender, _receiver) = mpsc::channel();
        let mut link = room_link();
        let mut chip = NetChip::new();
        let alice = [ROOM[0], ROOM[1], b"alice"];
        link.on_track_available(&FullTrackName::new(&alice, b"msg").unwrap());
        poll(&mut link, &mut chip, false, &mut sender, 0);
        serve(&mut link, &mut chip, &mut sender);
        for _ in 0..10 {
            link.on_mail(
                Mail {
                    pending: 0,
                    tid: Some(TID2),
                    event: MailEvent::ObjectAvailable,
                },
                &mut chip.out(),
                &mut sender,
                0,
            );
        }
        let first = chip.requests();
        assert_eq!(first.len(), BACKGROUND_REQUESTS);
        for (header, _) in &first {
            let obj = Object {
                tid: TID2,
                group: 0,
                object: 0,
                data: b"",
            };
            answer(&mut link, &mut chip, header, Message::Obj(obj), &mut sender);
        }
        poll(&mut link, &mut chip, false, &mut sender, 10);
        let rest = chip.requests();
        assert_eq!(
            rest.iter().filter(|(h, _)| h.ty == Type::RECV_OBJ).count(),
            4
        );
        mpsc::init();
    }

    #[test]
    fn an_error_reaches_the_channel_that_sent_the_request() {
        let (mut sender, receiver) = mpsc::channel();
        let mut link = room_link();
        let mut chip = NetChip::new();
        for client in [&b"alice"[..], b"bob"] {
            let namespace = [ROOM[0], ROOM[1], client];
            link.on_track_available(&FullTrackName::new(&namespace, b"msg").unwrap());
        }
        poll(&mut link, &mut chip, false, &mut sender, 0);
        let clears = chip.requests();
        assert_eq!(clears.len(), 2);
        for (header, value) in &clears {
            let Ok(Message::ClearTrack(tid)) = Message::decode(header.ty, value) else {
                panic!("expected ClearTrack");
            };
            answer(
                &mut link,
                &mut chip,
                header,
                Message::ClearTrackOk(tid),
                &mut sender,
            );
        }
        let set_tracks = chip.requests();
        // bob's SetTrack (TID 3) is refused: an Error has no TID, so it is
        // matched by its Request ID
        let bob = set_tracks
            .iter()
            .find(|(h, v)| matches!(Message::decode(h.ty, v), Ok(Message::SetTrack { tid, .. }) if tid.get() == 3))
            .unwrap()
            .0;
        drain(&receiver);
        let refused = Message::Error {
            request: Type::SET_TRACK,
            code: ErrorCode::MALFORMED,
            reason: b"",
        };
        answer(&mut link, &mut chip, &bob, refused, &mut sender);
        assert_eq!(link.channels[2].step, Step::Failed);
        assert_eq!(link.channels[1].step, Step::Binding);
        assert!(receiver.recv() == status(2, MoqChannelState::Error));
        mpsc::init();
    }

    #[test]
    fn objects_are_not_sent_until_the_channel_is_ready() {
        let mut link = Link::new();
        let mut chip = NetChip::new();
        let publish = MoqPublishObject::new(0, 1, 2, b"Hi");
        // no channel, then a channel that is not ready
        link.publish_object(&publish, &mut chip.out(), 0);
        link.up = true;
        setup(&mut link);
        link.publish_object(&publish, &mut chip.out(), 0);
        assert!(chip.requests().is_empty());
        // ready, but not the channel that was set up
        link.channels[0].step = Step::Ready;
        let other = MoqPublishObject::new(1, 1, 2, b"Hi");
        link.publish_object(&other, &mut chip.out(), 0);
        let far = MoqPublishObject::new(u16::MAX, 1, 2, b"Hi");
        link.publish_object(&far, &mut chip.out(), 0);
        assert!(chip.requests().is_empty());
        link.publish_object(&publish, &mut chip.out(), 0);
        one(&mut chip, Type::SEND_OBJ);
        mpsc::init();
    }

    #[test]
    fn mail_events_reach_the_other_tasks_and_mail_is_drained() {
        let (mut sender, receiver) = mpsc::channel();
        let mut link = ready_link();
        drain(&receiver);
        let mut chip = NetChip::new();
        poll(&mut link, &mut chip, true, &mut sender, 0);
        let find = chip
            .requests()
            .into_iter()
            .find(|(h, _)| h.ty == Type::FIND_MAIL)
            .unwrap()
            .0;
        let wifi = MailEvent::WifiStatus(halo::Status::DOWN);
        mail_pending(&mut link, &mut chip, &find, 2, None, wifi, &mut sender);
        assert!(receiver.recv() == Msg::WifiStatus(false));
        // two more events pending: ask again straight away
        let find = one(&mut chip, Type::FIND_MAIL);
        let relay = MailEvent::RelayStatus(halo::Status::UP);
        mail(&mut link, &mut chip, &find, None, relay, &mut sender);
        assert!(receiver.recv() == Msg::MoqRelayStatus(true));

        poll(&mut link, &mut chip, true, &mut sender, 10);
        let find = one(&mut chip, Type::FIND_MAIL);
        let time = MailEvent::CurrentTime(0x0102030405060708);
        mail(&mut link, &mut chip, &find, None, time, &mut sender);
        assert!(
            receiver.recv()
                == Msg::CurrentTime {
                    unix_ms: 0x0102030405060708
                }
        );

        // objects on tracks that are not in use are not fetched
        poll(&mut link, &mut chip, true, &mut sender, 20);
        let find = one(&mut chip, Type::FIND_MAIL);
        let available = MailEvent::ObjectAvailable;
        mail(
            &mut link,
            &mut chip,
            &find,
            Some(TID2),
            available,
            &mut sender,
        );
        assert!(chip.requests().is_empty());
        assert!(receiver.recv() == Msg::None);
        mpsc::init();
    }

    #[test]
    fn objects_too_long_for_a_message_are_dropped() {
        let (mut sender, receiver) = mpsc::channel();
        let too_long = MAX_PAYLOAD_SIZE + 1;
        for (size, delivered) in [(0, true), (MAX_PAYLOAD_SIZE, true), (too_long, false)] {
            let data = [b'p'; MAX_PAYLOAD_SIZE + 1];
            let obj = Object {
                tid: Tid::new(3).unwrap(),
                group: 1,
                object: 2,
                data: &data[..size],
            };
            deliver_object(&obj, &mut sender);
            match receiver.recv() {
                Msg::MoqObject {
                    channel_id,
                    payload,
                    ..
                } => {
                    assert!(delivered);
                    assert_eq!((channel_id, payload.len()), (2, size));
                }
                _ => assert!(!delivered),
            }
        }
        mpsc::init();
    }

    #[test]
    fn link_goes_down_when_pings_go_unanswered() {
        let (mut sender, receiver) = mpsc::channel();
        let mut link = ready_link();
        let alice = [ROOM[0], ROOM[1], b"alice"];
        link.on_track_available(&FullTrackName::new(&alice, b"msg").unwrap());
        link.channels[1].step = Step::Ready;
        reported(&mut link);
        let mut chip = NetChip::new();
        poll(&mut link, &mut chip, false, &mut sender, 5_000);
        one(&mut chip, Type::PING);
        poll(
            &mut link,
            &mut chip,
            false,
            &mut sender,
            5_000 + RESPONSE_TIMEOUT_MS + 1,
        );
        assert!(!link.up);
        // both are set up again, by name, when the link is back
        assert_eq!(link.channels[0].step, Step::Clearing);
        assert_eq!(link.channels[1].step, Step::Clearing);
        assert!(
            drain(&receiver)
                == [
                    status(0, MoqChannelState::Pending),
                    status(1, MoqChannelState::Pending)
                ]
        );
        assert!(chip.requests().is_empty(), "nothing while down");
        mpsc::init();
    }

    #[test]
    fn a_failed_set_up_is_reported_and_retried_after_the_next_pong() {
        let (mut sender, receiver) = mpsc::channel();
        let mut link = Link::new();
        link.up = true;
        setup(&mut link);
        let mut chip = NetChip::new();
        poll(&mut link, &mut chip, false, &mut sender, 0);
        let requests = chip.requests();
        let clear = requests
            .iter()
            .find(|(h, _)| h.ty == Type::CLEAR_TRACK)
            .unwrap()
            .0;
        drain(&receiver);

        // no answer in time
        poll(
            &mut link,
            &mut chip,
            false,
            &mut sender,
            RESPONSE_TIMEOUT_MS + 1,
        );
        assert_eq!(link.channels[0].step, Step::Failed);
        assert!(receiver.recv() == status(0, MoqChannelState::Error));
        // a late answer changes nothing
        answer(
            &mut link,
            &mut chip,
            &clear,
            Message::ClearTrackOk(TID),
            &mut sender,
        );
        assert_eq!(link.channels[0].step, Step::Failed);
        assert!(chip.requests().is_empty());

        poll(&mut link, &mut chip, false, &mut sender, 2_000);
        let ping = one(&mut chip, Type::PING);
        answer(&mut link, &mut chip, &ping, Message::Pong, &mut sender);
        poll(&mut link, &mut chip, false, &mut sender, 2_010);
        one(&mut chip, Type::CLEAR_TRACK);
        assert_eq!(link.channels[0].step, Step::Clearing);
        assert!(receiver.recv() == status(0, MoqChannelState::Pending));

        // a full transport is retried on the next run, not failed
        let mut full = |_: &[u8]| false;
        link.channels[0].sent = false;
        link.pump(&mut full, 2_020);
        assert_eq!(link.channels[0].step, Step::Clearing);
        poll(&mut link, &mut chip, false, &mut sender, 2_030);
        one(&mut chip, Type::CLEAR_TRACK);
        mpsc::init();
    }

    #[test]
    fn a_track_name_halo_does_not_allow_is_an_error() {
        let (mut sender, receiver) = mpsc::channel();
        let mut link = Link::new();
        link.up = true;
        // HALO needs at least one namespace field
        let track = moq::FullTrackName::new(&[], b"x");
        link.setup_channel(&MoqSetupChannel::new(
            MoqChannelType::Publish,
            track,
            TrackSource::Own,
        ));
        link.channels[0].step = Step::Binding;
        let mut chip = NetChip::new();
        link.pump(&mut chip.out(), 0);
        link.report(&mut sender);
        assert!(chip.requests().is_empty());
        assert_eq!(link.channels[0].step, Step::Failed);
        assert!(drain(&receiver).contains(&status(0, MoqChannelState::Error)));
        mpsc::init();
    }

    #[test]
    fn discovered_names_must_fit_a_channel() {
        let mut link = Link::new();
        let long_field = [b'f'; MAX_NAMESPACE_FIELD_SIZE + 1];
        let long_name = [b'n'; MAX_TRACK_NAME_SIZE + 1];
        let many = [&b"f"[..]; MAX_NAMESPACE_FIELDS + 1];
        let too_long = [&long_field[..]];
        let fits = [&b"f"[..]];
        for (namespace, name) in [
            (&too_long[..], &b"n"[..]),
            (&fits[..], &long_name[..]),
            (&many[..], &b"n"[..]),
        ] {
            link.on_track_available(&FullTrackName::new(namespace, name).unwrap());
            assert!(link.channels.iter().all(|c| c.step == Step::Unused));
        }
        link.on_track_available(&FullTrackName::new(&fits, b"n").unwrap());
        assert_eq!(link.channels[0].step, Step::Clearing);
        mpsc::init();
    }

    /// Asks for a track of `source` named `name`, in namespace `ns`.
    fn want(link: &mut Link, source: TrackSource, ns: &[u8], name: &[u8]) -> Option<u16> {
        let namespace = [&b"mocha_v1"[..], ns];
        let track = moq::FullTrackName::new(&namespace, name);
        link.setup_channel(&MoqSetupChannel::new(
            MoqChannelType::Subscribe,
            track,
            source,
        ))
    }

    /// The track name and source of each channel in use.
    fn table(link: &Link) -> std::vec::Vec<(std::vec::Vec<u8>, TrackSource)> {
        let in_use = link.channels.iter().filter(|c| c.in_use());
        in_use.map(|c| (c.name.name().to_vec(), c.source)).collect()
    }

    #[test]
    fn channels_are_given_out_by_netlink() {
        let mut link = ready_link();
        assert_eq!(want(&mut link, TrackSource::Config, b"a", b"b"), Some(1));
        let channel = &link.channels[1];
        assert_eq!(
            (channel.channel_type, channel.step),
            (MoqChannelType::Subscribe, Step::Clearing)
        );
        assert_eq!(channel.name.namespace_len(), 2);
        assert_eq!(channel.name.name(), b"b");
        assert_eq!(link.channels[0].step, Step::Ready, "the first one stays");

        // asking again keeps the channel and its set up
        link.channels[1].step = Step::Ready;
        assert_eq!(want(&mut link, TrackSource::Config, b"a", b"b"), Some(1));
        assert_eq!(link.channels[1].step, Step::Ready);
        // a track that is subscribed to is not published, nor the other way round
        let track = moq::FullTrackName::new(&[b"mocha_v1", b"a"], b"b");
        let publish = MoqSetupChannel::new(MoqChannelType::Publish, track, TrackSource::Own);
        assert_eq!(link.setup_channel(&publish), None);
        assert_eq!(link.channels[1].channel_type, MoqChannelType::Subscribe);
        let own = moq::FullTrackName::new(&[b"mocha_v1", b"acme"], b"msg_v1_0000002a");
        let own = MoqSetupChannel::new(MoqChannelType::Subscribe, own, TrackSource::Config);
        assert_eq!(link.setup_channel(&own), None);
        assert_eq!(table(&link).len(), 2);
        mpsc::init();
    }

    #[test]
    fn a_track_from_two_sources_has_one_channel_and_the_more_important_source() {
        let mut link = ready_link();
        link.on_track_available(&FullTrackName::new(&[&b"mocha_v1"[..], b"a"], b"3").unwrap());
        assert_eq!(link.channels[1].source, TrackSource::Discovered);
        assert_eq!(want(&mut link, TrackSource::Config, b"a", b"3"), Some(1));
        assert_eq!(link.channels[1].source, TrackSource::Config);
        // a less important source does not lower it
        assert_eq!(
            want(&mut link, TrackSource::Discovered, b"a", b"3"),
            Some(1)
        );
        assert_eq!(link.channels[1].source, TrackSource::Config);
        assert_eq!(table(&link).len(), 2);
        mpsc::init();
    }

    #[test]
    fn config_tracks_take_the_channels_of_discovered_tracks() {
        let (mut sender, receiver) = mpsc::channel();
        let mut link = ready_link();
        let namespace = [&b"mocha_v1"[..], b"a"];
        for id in 1..MAX_CHANNELS as u8 {
            let name = [b'd', id];
            link.on_track_available(&FullTrackName::new(&namespace, &name).unwrap());
            assert_eq!(link.channels[usize::from(id)].name.name(), name);
            link.channels[usize::from(id)].step = Step::Ready;
        }
        reported(&mut link);

        // the oldest discovered track goes first
        assert_eq!(
            want(&mut link, TrackSource::Config, b"a", b"alice"),
            Some(1)
        );
        assert_eq!(link.channels[1].source, TrackSource::Config);
        assert_eq!(link.channels[1].step, Step::Clearing);
        assert_eq!(link.channels[2].name.name(), [b'd', 2]);
        // the other tasks hear that the channel is being set up again
        link.report(&mut sender);
        assert!(receiver.recv() == status(1, MoqChannelState::Pending));

        // a discovered track can not take a channel back, and nor can another one
        link.on_track_available(&FullTrackName::new(&namespace, &[b'd', 1]).unwrap());
        assert!(!table(&link).iter().any(|(name, _)| name == &[b'd', 1]));
        assert_eq!(want(&mut link, TrackSource::Config, b"a", b"bob"), Some(2));
        mpsc::init();
    }

    #[test]
    fn a_full_table_gives_way_to_the_least_important_and_oldest_track() {
        let mut link = ready_link(); // channel 0 publishes
        let discovered = |link: &mut Link, name: &[u8]| {
            link.on_track_available(&FullTrackName::new(&[&b"mocha_v1"[..], b"a"], name).unwrap());
        };
        // the config tracks are older than the discovered ones
        for i in 1..=3 {
            want(&mut link, TrackSource::Config, b"a", &[b'c', i]);
        }
        let first_discovered = 4;
        for i in first_discovered..MAX_CHANNELS as u8 {
            discovered(&mut link, &[b'd', i]);
        }
        assert!(link.channels.iter().all(Channel::in_use));

        // a track of this device takes the oldest discovered track before any config one
        for i in first_discovered..MAX_CHANNELS as u8 {
            assert_eq!(
                want(&mut link, TrackSource::Own, b"a", &[b'o', i]),
                Some(u16::from(i))
            );
        }
        // then the oldest config one
        assert_eq!(want(&mut link, TrackSource::Own, b"a", b"o1"), Some(1));
        // a discovered track can not take a config track's channel
        discovered(&mut link, b"d0");
        assert!(!table(&link).iter().any(|(name, _)| name == b"d0"));
        // nothing takes the channel that publishes
        for name in [b"o2", b"o3"] {
            want(&mut link, TrackSource::Own, b"a", name);
        }
        assert_eq!(link.channels[0].source, TrackSource::Own);
        assert_eq!(link.channels[0].channel_type, MoqChannelType::Publish);
        // once only tracks of this device are left, another one is dropped
        assert_eq!(want(&mut link, TrackSource::Own, b"a", b"o4"), None);
        assert!(table(&link).iter().all(|(_, s)| *s == TrackSource::Own));

        // the age is counted across the wrap around of the count
        let mut link = ready_link();
        link.next_seq = u16::MAX;
        discovered(&mut link, b"old"); // seq u16::MAX
        for i in 2..MAX_CHANNELS as u8 {
            discovered(&mut link, &[b'n', i]); // seq 0..
        }
        want(&mut link, TrackSource::Config, b"a", b"new");
        assert_eq!(link.channels[1].name.name(), b"new");
        mpsc::init();
    }

    #[test]
    fn objects_and_ends_on_a_tid_being_set_up_are_for_its_old_track() {
        let (mut sender, receiver) = mpsc::channel();
        let mut link = room_link();
        let mut chip = NetChip::new();
        want(&mut link, TrackSource::Discovered, b"a", b"1");
        link.channels[1].step = Step::Ready;
        // channel 1 is taken over, and is clearing its TID
        for id in 2..MAX_CHANNELS as u8 {
            want(&mut link, TrackSource::Discovered, b"a", &[b'0', id]);
        }
        reported(&mut link);
        want(&mut link, TrackSource::Config, b"x", b"alice");
        assert_eq!(link.channels[1].step, Step::Clearing);
        let _ = chip.requests();

        // an object and the end of the old track arrive before the TID is clear
        poll(&mut link, &mut chip, true, &mut sender, 0);
        let find = chip
            .requests()
            .into_iter()
            .find(|(h, _)| h.ty == Type::FIND_MAIL)
            .unwrap()
            .0;
        mail_pending(
            &mut link,
            &mut chip,
            &find,
            1,
            Some(TID2),
            MailEvent::ObjectAvailable,
            &mut sender,
        );
        assert_eq!(link.channels[1].objects, 0, "not fetched");
        let find = chip
            .requests()
            .into_iter()
            .find(|(h, _)| h.ty == Type::FIND_MAIL)
            .unwrap()
            .0;
        let ended = MailEvent::SubscriptionEnded(Reason(1));
        mail(&mut link, &mut chip, &find, Some(TID2), ended, &mut sender);
        assert_eq!(link.channels[1].step, Step::Clearing, "still being set up");

        // and a late object of the old track is not delivered as the new one's
        let obj = Object {
            tid: TID2,
            group: 1,
            object: 1,
            data: b"old",
        };
        let mut buf = [0; halo::MAX_FRAME];
        let id = link.requester.start(Type::RECV_OBJ, 0).unwrap();
        let bytes = encode_frame(&mut buf, id, &Message::Obj(obj))
            .unwrap()
            .to_vec();
        let mut decoder = Decoder::new();
        let mut input = &bytes[..];
        let frame = decoder.feed(&mut input).unwrap().unwrap();
        link.on_frame(&frame, &mut chip.out(), &mut sender, 0);
        assert!(
            !drain(&receiver)
                .iter()
                .any(|m| matches!(m, Msg::MoqObject { .. }))
        );
        mpsc::init();
    }

    #[test]
    fn a_prefix_gets_the_objects_of_every_track_under_it_on_one_channel() {
        let (mut sender, receiver) = mpsc::channel();
        let mut link = ready_link();
        let mut chip = NetChip::new();
        let prefix = moq::FullTrackName::prefix(&ROOM);
        let rosters =
            MoqSetupChannel::new(MoqChannelType::SubscribeTracks, prefix, TrackSource::Own);
        assert_eq!(link.setup_channel(&rosters), Some(1));
        // asking again keeps the channel
        assert_eq!(link.setup_channel(&rosters), Some(1));

        // `ClearTrack`, then `SubscribeTracks` binds and subscribes at once
        poll(&mut link, &mut chip, false, &mut sender, 0);
        let requests = serve(&mut link, &mut chip, &mut sender);
        let types: std::vec::Vec<_> = requests.iter().map(|(h, _)| h.ty).collect();
        assert_eq!(types, [Type::CLEAR_TRACK, Type::SUBSCRIBE_TRACKS]);
        let (header, value) = &requests[1];
        let Ok(Message::SubscribeTracks { tid, prefix }) = Message::decode(header.ty, value) else {
            panic!("not SubscribeTracks");
        };
        assert_eq!(tid, TID2);
        assert_eq!(prefix, TrackNamespace::new(&ROOM).unwrap());
        assert_eq!(link.channels[1].step, Step::Ready);
        assert!(drain(&receiver).contains(&status(1, MoqChannelState::Ready)));

        // objects from any track under it arrive on the channel
        poll(&mut link, &mut chip, true, &mut sender, 0);
        let find = one(&mut chip, Type::FIND_MAIL);
        mail(
            &mut link,
            &mut chip,
            &find,
            Some(TID2),
            MailEvent::ObjectAvailable,
            &mut sender,
        );
        let recv = one_message(&mut chip, |m| assert_eq!(m, Message::RecvObj(TID2)));
        let obj = Object {
            tid: TID2,
            group: 1,
            object: 0,
            data: b"{}",
        };
        answer(&mut link, &mut chip, &recv, Message::Obj(obj), &mut sender);
        assert!(
            drain(&receiver)
                .iter()
                .any(|m| matches!(m, Msg::MoqObject { channel_id: 1, .. }))
        );

        // nothing can be published on it
        let publish = MoqPublishObject::new(1, 1, 0, b"x");
        link.publish_object(&publish, &mut chip.out(), 0);
        assert!(chip.requests().is_empty());
        mpsc::init();
    }

    #[test]
    fn a_track_that_is_no_longer_wanted_frees_its_channel() {
        let (mut sender, receiver) = mpsc::channel();
        let mut link = ready_link();
        let mut chip = NetChip::new();
        assert_eq!(
            want(&mut link, TrackSource::Discovered, b"a", b"b"),
            Some(1)
        );
        assert_eq!(want(&mut link, TrackSource::Config, b"a", b"c"), Some(2));
        poll(&mut link, &mut chip, false, &mut sender, 0);
        serve(&mut link, &mut chip, &mut sender);
        assert_eq!(link.channels[1].step, Step::Ready);
        drain(&receiver);

        // `ClearTrack` frees the TID, and then the channel
        let track = moq::FullTrackName::new(&[b"mocha_v1", b"a"], b"b");
        let b = MoqSetupChannel::new(MoqChannelType::Subscribe, track, TrackSource::Discovered);
        assert_eq!(link.release_channel(&b, &mut chip.out(), 0), Some(1));
        assert_eq!(link.release_channel(&b, &mut chip.out(), 0), None);
        let requests = serve(&mut link, &mut chip, &mut sender);
        let types: std::vec::Vec<_> = requests.iter().map(|(h, _)| h.ty).collect();
        assert_eq!(types, [Type::CLEAR_TRACK]);
        assert_eq!(link.channels[1].step, Step::Unused);
        poll(&mut link, &mut chip, false, &mut sender, 0);
        assert!(drain(&receiver).contains(&status(1, MoqChannelState::Unused)));

        // a track asked for by a more important source keeps its channel
        let track = moq::FullTrackName::new(&[b"mocha_v1", b"a"], b"c");
        let c = MoqSetupChannel::new(MoqChannelType::Subscribe, track, TrackSource::Discovered);
        assert_eq!(link.release_channel(&c, &mut chip.out(), 0), None);
        assert_eq!(link.channels[2].step, Step::Ready);
        mpsc::init();
    }

    #[test]
    fn a_name_that_does_not_fit_its_channel_type_gets_no_channel() {
        let mut link = ready_link();
        let namespace: [&[u8]; 1] = [b"mocha_v1"];
        // a track that is not a prefix, and a prefix that is, with the wrong type
        assert_eq!(
            link.want(
                MoqChannelType::SubscribeTracks,
                namespace.iter().copied(),
                b"t",
                TrackSource::Own
            ),
            None
        );
        assert_eq!(
            link.want(
                MoqChannelType::Subscribe,
                namespace.iter().copied(),
                b"",
                TrackSource::Own
            ),
            None
        );
        // nor does a track that NET reports with an empty name
        link.on_track_available(&FullTrackName::new(&namespace, b"").unwrap());
        assert_eq!(table(&link).len(), 1);
        mpsc::init();
    }

    #[test]
    fn the_channel_table_is_small() {
        // 32 channels with their names, and 2 prefixes, in static RAM
        assert!(size_of::<[Channel; MAX_CHANNELS]>() <= 6_900);
        assert!(size_of::<[NamespaceSub; MAX_NAMESPACES]>() <= 360);
        assert!(size_of::<Link>() <= 8_500);
    }

    #[test]
    fn nothing_is_lost_when_the_transport_is_full() {
        let mut link = Link::new();
        let mut full = |_: &[u8]| false;
        assert!(link.request(&mut full, &Message::Ping, 0).is_none());
        assert_eq!(
            link.requester.outstanding(),
            0,
            "the unsent request is forgotten"
        );
    }

    #[test]
    fn responses_without_a_request_are_ignored() {
        let (mut sender, _receiver) = mpsc::channel();
        let mut link = Link::new();
        let mut chip = NetChip::new();
        let stray = Header {
            version: 1,
            ty: Type::PONG,
            id: RequestId(99),
            len: 0,
        };
        answer(&mut link, &mut chip, &stray, Message::Pong, &mut sender);
        assert!(!link.up);
        mpsc::init();
    }

    #[test]
    fn encrypted_text_is_echoed() {
        let (mut sender, receiver) = mpsc::channel();
        let mut bsp = bsp::BSP::new();
        let mut task_data = TaskData::new();
        let mut metrics = Metrics::new();
        let msg = Msg::EncTxtMsgOut {
            object_id: 7,
            group_id: 3,
            track_alias: 1,
            key_id: 2,
            enc_text: Vec::new(0),
            auth_tag: 5,
        };
        recv(&msg, &mut sender, &mut bsp, &mut task_data, &mut metrics);
        let Msg::EncTxtMsgIn { enc_text, .. } = receiver.recv() else {
            panic!("no echo");
        };
        assert_eq!(&enc_text.data[..enc_text.len()], b"Hi");
        mpsc::init();
    }
}

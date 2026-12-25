//! The NetLink task: talks HALO (`doc/halo-protocol.md`) to the Net chip.
//!
//! Each run it decodes what the Net chip sent, then:
//! - pings the Net chip every second, and marks the link down if it stops
//!   answering;
//! - drains the mailbox with `FindMail` while the mailbox pin is high;
//! - sets up the chat track once the link is up;
//! - fetches objects the mailbox announces, and passes chat to the Crypto task.
//!
//! See `doc/halo-integration-design.md` for how the bytes get here.

use super::{Task, TaskData};
use crate::metrics::Metrics;
use crate::msg::Msg;
use crate::tasks::TaskInfo;
use halo::{
    Decoder, Frame, FullTrackName, Mail, MailEvent, Message, Object, Requester, RxError, Tid, Type,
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

/// The chat track. Until chat track names are defined, chat goes through the
/// Net chip's `loopback` service (§6.3.3), which sends each message back: the
/// same echo the UI had before, but over the real link.
const CHAT_TID: Tid = Tid::new(1).unwrap();
const CHAT_NAMESPACE: &[&[u8]] = &[b".local", b"loopback"];
const CHAT_NAME: &[u8] = b"";

/// Chat object data: key ID, auth tag, then the encrypted text.
const CHAT_HEADER_LEN: usize = 4 + 16;
const CHAT_TEXT_MAX: usize = 160;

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
}

/// Setting up the chat track, one request at a time: each waits for the
/// previous response, as the Net chip need not answer in order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Chat {
    /// Waiting for the link to come up.
    Idle,
    /// Releasing the TID in case the Net chip still has it from before a
    /// UI reset. An `Error` here is fine.
    Clearing,
    Binding,
    Publishing,
    Subscribing,
    /// Waiting for `PublishReady` in the mailbox.
    WaitingForRelay,
    Ready,
    /// A step failed or got no answer. Retried after the next `Pong`, about
    /// a second later, so a busy link or a refusal does not spin.
    Failed,
}

/// Sends a frame; returns false if there is no room to send it now.
type Transport<'t> = &'t mut dyn FnMut(&[u8]) -> bool;

/// The HALO side of the task. It never touches hardware: bytes go out
/// through a `Transport` and come in as decoded frames, so tests can drive it.
pub struct Link {
    requester: Requester,
    tx: [u8; halo::MAX_FRAME],
    up: bool,
    last_ping_ms: u32,
    chat: Chat,
}

impl Link {
    const fn new() -> Self {
        Link {
            requester: Requester::new(),
            tx: [0; halo::MAX_FRAME],
            up: false,
            last_ping_ms: 0,
            chat: Chat::Idle,
        }
    }

    /// Sends a request. Returns false if it could not be sent now; the
    /// caller tries again on a later run.
    fn request(&mut self, out: Transport, msg: &Message, now: u32) -> bool {
        let Some(id) = self.requester.start(msg.ty(), now) else {
            debug!("NetLink has 8 requests outstanding");
            return false;
        };
        let sent = match halo::encode_frame(&mut self.tx, id, msg) {
            Ok(frame) => out(frame),
            Err(_) => {
                warn!("NetLink could not encode type {}", msg.ty().0);
                false
            }
        };
        if !sent {
            self.requester.cancel(id);
        }
        sent
    }

    /// Timeouts, the keepalive ping, the mailbox, and the chat set up.
    fn poll(&mut self, out: Transport, mail_waiting: bool, now: u32) {
        while let Some(lost) = self.requester.expired(now, RESPONSE_TIMEOUT_MS) {
            warn!("NetLink got no response to type {}", lost.ty.0);
            if lost.ty == Type::PING {
                self.set_up(false);
            } else if self.chat != Chat::Ready {
                self.chat = Chat::Failed;
            }
        }

        let ping_due = now.wrapping_sub(self.last_ping_ms) >= PING_EVERY_MS;
        if ping_due && !self.requester.is_pending(Type::PING) {
            self.last_ping_ms = now;
            self.request(out, &Message::Ping, now);
        }

        if mail_waiting && self.up && !self.requester.is_pending(Type::FIND_MAIL) {
            self.request(out, &Message::FindMail, now);
        }

        if self.up
            && self.chat == Chat::Idle
            && self.request(out, &Message::ClearTrack(CHAT_TID), now)
        {
            self.chat = Chat::Clearing;
        }
    }

    fn set_up(&mut self, up: bool) {
        if up != self.up {
            info!("NetLink to the Net chip is {}", up_down(up));
        }
        self.up = up;
        if !up {
            self.chat = Chat::Idle;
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
        let Ok(msg) = frame.message() else {
            warn!("NetLink could not decode type {}", frame.header.ty.0);
            return;
        };
        match msg {
            Message::Pong => {
                self.set_up(true);
                if self.chat == Chat::Failed {
                    self.chat = Chat::Idle;
                }
            }
            Message::Mail(mail) => self.on_mail(mail, out, sender, now),
            Message::Obj(obj) => deliver_chat(&obj, sender),
            Message::Error { .. } if request == Type::CLEAR_TRACK => {
                // the TID was not bound: nothing to clear
                self.next_chat_step(Chat::Clearing, out, now);
            }
            Message::Error { request, code, .. } => {
                warn!("NetLink type {} failed with error {}", request.0, code.0);
                if !matches!(self.chat, Chat::Ready | Chat::Idle) {
                    self.chat = Chat::Failed;
                }
            }
            Message::ClearTrackOk(_) => self.next_chat_step(Chat::Clearing, out, now),
            Message::SetTrackOk(_) => self.next_chat_step(Chat::Binding, out, now),
            Message::PublishOk(_) => self.next_chat_step(Chat::Publishing, out, now),
            Message::SubscribeOk(_) => self.next_chat_step(Chat::Subscribing, out, now),
            _ => debug!("NetLink ignored type {}", frame.header.ty.0),
        }
    }

    /// Sends the next chat set up request, if `done` is the current step.
    fn next_chat_step(&mut self, done: Chat, out: Transport, now: u32) {
        if self.chat != done {
            return;
        }
        let (next, msg) = match done {
            Chat::Clearing => {
                let Ok(name) = FullTrackName::new(CHAT_NAMESPACE, CHAT_NAME) else {
                    return;
                };
                (
                    Chat::Binding,
                    Message::SetTrack {
                        tid: CHAT_TID,
                        name,
                    },
                )
            }
            Chat::Binding => (Chat::Publishing, Message::Publish(CHAT_TID)),
            Chat::Publishing => (Chat::Subscribing, Message::Subscribe(CHAT_TID)),
            Chat::Subscribing => {
                self.chat = Chat::WaitingForRelay;
                return;
            }
            _ => return,
        };
        self.chat = if self.request(out, &msg, now) {
            next
        } else {
            Chat::Failed
        };
    }

    fn on_mail(
        &mut self,
        mail: Mail,
        out: Transport,
        sender: &mut crate::mpsc::Sender<Msg>,
        now: u32,
    ) {
        let tid = mail.tid.map_or(0, Tid::get);
        match mail.event {
            MailEvent::ObjectAvailable => {
                if let Some(tid) = mail.tid {
                    self.request(out, &Message::RecvObj(tid), now);
                }
            }
            MailEvent::PublishReady if mail.tid == Some(CHAT_TID) => {
                info!("NetLink chat track is ready");
                self.chat = Chat::Ready;
            }
            MailEvent::PublishEnded(reason) | MailEvent::SubscriptionEnded(reason) => {
                warn!("NetLink track {} ended, reason {}", tid, reason.0);
                if mail.tid == Some(CHAT_TID) {
                    // set it up again from the start
                    self.chat = Chat::Idle;
                }
            }
            MailEvent::WifiStatus(status) => sender.send(Msg::WifiStatus(status.is_up())),
            MailEvent::RelayStatus(status) => {
                info!("NetLink relay is {}", up_down(status.is_up()));
            }
            _ => {}
        }
        if mail.pending > 0 {
            self.request(out, &Message::FindMail, now);
        }
    }

    /// Sends one chat message as an object on the chat track.
    fn send_chat(&mut self, msg: &Msg, out: Transport, now: u32) {
        let Msg::EncTxtMsgOut {
            object_id,
            group_id,
            key_id,
            enc_text,
            auth_tag,
            ..
        } = msg
        else {
            return;
        };
        if self.chat != Chat::Ready {
            warn!("NetLink chat track is not ready, message dropped");
            return;
        }
        // The object data is three fields, so it is put together once here.
        let text = &enc_text.data[..enc_text.len()];
        let mut data = [0; CHAT_HEADER_LEN + CHAT_TEXT_MAX];
        data[..4].copy_from_slice(&key_id.to_be_bytes());
        data[4..CHAT_HEADER_LEN].copy_from_slice(&auth_tag.to_be_bytes());
        data[CHAT_HEADER_LEN..CHAT_HEADER_LEN + text.len()].copy_from_slice(text);
        let obj = Object {
            tid: CHAT_TID,
            group: u64::from(*group_id),
            object: u64::from(*object_id),
            data: &data[..CHAT_HEADER_LEN + text.len()],
        };
        if !self.request(out, &Message::SendObj(obj), now) {
            warn!("NetLink could not send chat now, message dropped");
        }
    }
}

/// Passes a received chat object to the Crypto task.
fn deliver_chat(obj: &Object, sender: &mut crate::mpsc::Sender<Msg>) {
    if obj.tid != CHAT_TID {
        debug!("NetLink ignored an object on track {}", obj.tid.get());
        return;
    }
    let fields = obj
        .data
        .split_first_chunk::<4>()
        .and_then(|(key_id, rest)| Some((key_id, rest.split_first_chunk::<16>()?)));
    let Some((key_id, (auth_tag, text))) =
        fields.filter(|_| obj.data.len() <= CHAT_HEADER_LEN + CHAT_TEXT_MAX)
    else {
        warn!("NetLink chat object has {} bytes, dropped", obj.data.len());
        return;
    };
    let mut enc_text = Vec::<u8, CHAT_TEXT_MAX>::new(0);
    for byte in text {
        enc_text.push(*byte);
    }
    sender.send(Msg::EncTxtMsgIn {
        object_id: obj.object as u32,
        group_id: obj.group as u32,
        track_alias: u128::from(CHAT_TID.get()),
        key_id: u32::from_be_bytes(*key_id),
        enc_text,
        auth_tag: u128::from_be_bytes(*auth_tag),
    });
}

fn up_down(up: bool) -> &'static [u8] {
    if up { b"up" } else { b"down" }
}

/// Milliseconds, wrapping, for the requester's timeouts.
fn now_ms() -> u32 {
    (hal::timer::current_time().as_u64() / 1000) as u32
}

pub fn recv(
    msg: &Msg,
    sender: &mut crate::mpsc::Sender<Msg>,
    bsp: &mut bsp::BSP,
    task_data: &mut TaskData,
    _metrics: &mut Metrics,
) {
    if let Msg::EncTxtMsgOut { .. } = msg {
        if !bsp.netlink.present() {
            echo(msg, sender);
            return;
        }
        let net = &bsp.netlink;
        let mut out = |frame: &[u8]| net.send(frame);
        task_data.netlink.link.send_chat(msg, &mut out, now_ms());
    }
}

/// Boards without a Net chip, such as the simulator, echo chat straight back.
fn echo(msg: &Msg, sender: &mut crate::mpsc::Sender<Msg>) {
    let Msg::EncTxtMsgOut {
        object_id,
        group_id,
        track_alias,
        key_id,
        auth_tag,
        ..
    } = msg
    else {
        return;
    };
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

        link.poll(&mut out, net.mail_waiting(), now);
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
    use halo::{ErrorCode, Header, RequestId, encode_frame};

    /// Plays the Net chip: decodes what the UI sent and answers it.
    struct NetChip {
        sent: std::vec::Vec<std::vec::Vec<u8>>,
    }

    impl NetChip {
        /// The UI's requests since the last call, as (header, message type).
        fn requests(&mut self) -> std::vec::Vec<(Header, std::vec::Vec<u8>)> {
            let mut decoder = Decoder::new();
            let mut all = std::vec::Vec::new();
            for bytes in self.sent.drain(..) {
                let mut input = &bytes[..];
                let frame = decoder.feed(&mut input).unwrap().unwrap();
                all.push((frame.header, frame.value.to_vec()));
            }
            all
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
        let mut out = |f: &[u8]| {
            chip.sent.push(f.to_vec());
            true
        };
        link.on_frame(&frame, &mut out, sender, 0);
    }

    fn poll(link: &mut Link, chip: &mut NetChip, mail: bool, now: u32) {
        let mut out = |f: &[u8]| {
            chip.sent.push(f.to_vec());
            true
        };
        link.poll(&mut out, mail, now);
    }

    /// The one request the UI sent, checked to be of type `ty`.
    fn one(chip: &mut NetChip, ty: Type) -> Header {
        let requests = chip.requests();
        assert_eq!(requests.len(), 1, "{requests:?}");
        assert_eq!(requests[0].0.ty, ty);
        requests[0].0
    }

    #[test]
    fn brings_up_the_link_and_chat_and_echoes_through_the_net_chip() {
        let (mut sender, receiver) = mpsc::channel();
        let mut link = Link::new();
        let mut chip = NetChip {
            sent: std::vec::Vec::new(),
        };

        // ping first; nothing else until the Net chip answers
        poll(&mut link, &mut chip, true, 1_000);
        let ping = one(&mut chip, Type::PING);
        answer(&mut link, &mut chip, &ping, Message::Pong, &mut sender);
        assert!(link.up);

        // chat set up, one step per response
        poll(&mut link, &mut chip, false, 1_010);
        let clear = one(&mut chip, Type::CLEAR_TRACK);
        let not_bound = Message::Error {
            request: Type::CLEAR_TRACK,
            code: ErrorCode::INVALID_STATE,
            reason: b"",
        };
        answer(&mut link, &mut chip, &clear, not_bound, &mut sender);
        let (set_track, value) = chip.requests().remove(0);
        let Ok(Message::SetTrack { tid, name }) = Message::decode(set_track.ty, &value) else {
            panic!("expected SetTrack");
        };
        assert_eq!(tid, CHAT_TID);
        assert!(name.is_local());
        answer(
            &mut link,
            &mut chip,
            &set_track,
            Message::SetTrackOk(CHAT_TID),
            &mut sender,
        );
        let publish = one(&mut chip, Type::PUBLISH);
        answer(
            &mut link,
            &mut chip,
            &publish,
            Message::PublishOk(CHAT_TID),
            &mut sender,
        );
        let subscribe = one(&mut chip, Type::SUBSCRIBE);
        answer(
            &mut link,
            &mut chip,
            &subscribe,
            Message::SubscribeOk(CHAT_TID),
            &mut sender,
        );
        assert_eq!(link.chat, Chat::WaitingForRelay);

        // the mailbox pin brings FindMail; PublishReady makes chat ready
        poll(&mut link, &mut chip, true, 1_020);
        let find = one(&mut chip, Type::FIND_MAIL);
        let ready = Mail {
            pending: 0,
            tid: Some(CHAT_TID),
            event: MailEvent::PublishReady,
        };
        answer(
            &mut link,
            &mut chip,
            &find,
            Message::Mail(ready),
            &mut sender,
        );
        assert_eq!(link.chat, Chat::Ready);

        // chat out becomes SendObj on the chat track
        let mut text = Vec::<u8, 160>::new(0);
        text.push(b'y');
        text.push(b'o');
        let chat = Msg::EncTxtMsgOut {
            object_id: 7,
            group_id: 3,
            track_alias: 0,
            key_id: 0xA1B2C3D4,
            enc_text: text,
            auth_tag: 0x55,
        };
        let mut out = |f: &[u8]| {
            chip.sent.push(f.to_vec());
            true
        };
        link.send_chat(&chat, &mut out, 1_030);
        let (send_obj, value) = chip.requests().remove(0);
        let Ok(Message::SendObj(obj)) = Message::decode(send_obj.ty, &value) else {
            panic!("expected SendObj");
        };
        assert_eq!((obj.tid, obj.group, obj.object), (CHAT_TID, 3, 7));
        answer(
            &mut link,
            &mut chip,
            &send_obj,
            Message::SendObjOk(CHAT_TID),
            &mut sender,
        );

        // loopback: the mail announces it, RecvObj fetches it, Crypto gets it
        let echoed = obj.data.to_vec();
        poll(&mut link, &mut chip, true, 1_040);
        let find = one(&mut chip, Type::FIND_MAIL);
        let available = Mail {
            pending: 0,
            tid: Some(CHAT_TID),
            event: MailEvent::ObjectAvailable,
        };
        answer(
            &mut link,
            &mut chip,
            &find,
            Message::Mail(available),
            &mut sender,
        );
        let recv = one(&mut chip, Type::RECV_OBJ);
        let obj = Object {
            tid: CHAT_TID,
            group: 3,
            object: 7,
            data: &echoed,
        };
        answer(&mut link, &mut chip, &recv, Message::Obj(obj), &mut sender);

        let Msg::EncTxtMsgIn {
            object_id,
            group_id,
            key_id,
            enc_text,
            auth_tag,
            ..
        } = receiver.recv()
        else {
            panic!("no chat delivered");
        };
        assert_eq!(
            (object_id, group_id, key_id, auth_tag),
            (7, 3, 0xA1B2C3D4, 0x55)
        );
        assert_eq!(&enc_text.data[..enc_text.len()], b"yo");
        assert!(receiver.recv() == Msg::None);
        mpsc::init(); // clean up after test
    }

    #[test]
    fn wifi_events_reach_the_status_task_and_mail_is_drained() {
        let (mut sender, receiver) = mpsc::channel();
        let mut link = Link::new();
        link.up = true;
        link.chat = Chat::Ready;
        let mut chip = NetChip {
            sent: std::vec::Vec::new(),
        };
        poll(&mut link, &mut chip, true, 0);
        let find = chip
            .requests()
            .into_iter()
            .find(|(h, _)| h.ty == Type::FIND_MAIL)
            .unwrap()
            .0;
        let wifi = Mail {
            pending: 2,
            tid: None,
            event: MailEvent::WifiStatus(halo::Status::DOWN),
        };
        answer(
            &mut link,
            &mut chip,
            &find,
            Message::Mail(wifi),
            &mut sender,
        );
        assert!(receiver.recv() == Msg::WifiStatus(false));
        // two more events pending: ask again straight away
        one(&mut chip, Type::FIND_MAIL);
        mpsc::init();
    }

    #[test]
    fn link_goes_down_when_pings_go_unanswered() {
        let mut link = Link::new();
        link.up = true;
        link.chat = Chat::Ready;
        let mut chip = NetChip {
            sent: std::vec::Vec::new(),
        };
        poll(&mut link, &mut chip, false, 5_000);
        one(&mut chip, Type::PING);
        poll(&mut link, &mut chip, false, 5_000 + RESPONSE_TIMEOUT_MS + 1);
        assert!(!link.up);
        assert_eq!(link.chat, Chat::Idle);
    }

    #[test]
    fn a_failed_chat_set_up_is_retried_after_the_next_pong() {
        let (mut sender, _receiver) = mpsc::channel();
        let mut link = Link::new();
        link.up = true;
        link.chat = Chat::Clearing;
        let mut chip = NetChip {
            sent: std::vec::Vec::new(),
        };
        let mut full = |_: &[u8]| false;
        link.next_chat_step(Chat::Clearing, &mut full, 0);
        assert_eq!(link.chat, Chat::Failed);

        poll(&mut link, &mut chip, false, 2_000);
        let ping = one(&mut chip, Type::PING);
        answer(&mut link, &mut chip, &ping, Message::Pong, &mut sender);
        poll(&mut link, &mut chip, false, 2_010);
        one(&mut chip, Type::CLEAR_TRACK);
        assert_eq!(link.chat, Chat::Clearing);
        mpsc::init();
    }

    #[test]
    fn nothing_is_lost_when_the_transport_is_full() {
        let mut link = Link::new();
        let mut full = |_: &[u8]| false;
        assert!(!link.request(&mut full, &Message::Ping, 0));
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
        let mut chip = NetChip {
            sent: std::vec::Vec::new(),
        };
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
}

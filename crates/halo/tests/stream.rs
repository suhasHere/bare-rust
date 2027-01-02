//! The decoder against hostile byte streams (§3.6), and the requester (§3.8).

use halo::*;

/// A small fixed-seed PRNG, so the tests need no dependencies.
struct XorShift(u32);

impl XorShift {
    fn next(&mut self) -> u32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        self.0
    }

    fn bytes(&mut self, n: usize) -> Vec<u8> {
        (0..n).map(|_| self.next() as u8).collect()
    }
}

fn tid(v: u16) -> Tid {
    Tid::new(v).unwrap()
}

fn frame(id: u16, msg: &Message) -> Vec<u8> {
    let mut buf = [0; MAX_FRAME];
    encode_frame(&mut buf, RequestId(id), msg).unwrap().to_vec()
}

fn sample_frames() -> Vec<Vec<u8>> {
    let data: Vec<u8> = (0..=255).collect();
    vec![
        frame(1, &Message::Ping),
        frame(2, &Message::Subscribe(tid(3))),
        frame(
            3,
            &Message::Obj(Object {
                tid: tid(3),
                group: 7,
                object: 9,
                data: &data,
            }),
        ),
        frame(
            4,
            &Message::Logs {
                more: false,
                text: b"HALO in the text",
            },
        ),
        frame(
            6,
            &Message::Mail(Mail {
                pending: 1,
                tid: None,
                event: MailEvent::TrackAvailable(
                    FullTrackName::new(&[b"chat", b"HALO"], b"HALO").unwrap(),
                ),
            }),
        ),
        frame(
            7,
            &Message::SubscribeNamespace(TrackNamespace::new(&[b"chat"]).unwrap()),
        ),
        frame(
            5,
            &Message::Unknown {
                ty: Type(0xFF00),
                value: &[0; 1024],
            },
        ),
    ]
}

/// What the decoder produced, in a form that can be compared.
#[derive(Debug, PartialEq)]
enum Out {
    Frame(Header, Vec<u8>),
    Err(RxError),
}

/// Feeds `input` in chunks of `chunk` bytes and collects everything.
fn run(decoder: &mut Decoder, input: &[u8], chunk: usize) -> Vec<Out> {
    let mut out = Vec::new();
    for mut piece in input.chunks(chunk) {
        while let Some(result) = decoder.feed(&mut piece) {
            out.push(match result {
                Ok(f) => Out::Frame(f.header, f.value.to_vec()),
                Err(e) => Out::Err(e),
            });
        }
        assert!(piece.is_empty());
    }
    out
}

fn frames_only(out: &[Out]) -> Vec<&Out> {
    out.iter().filter(|o| matches!(o, Out::Frame(..))).collect()
}

#[test]
fn any_chunk_size_gives_the_same_frames() {
    let stream: Vec<u8> = sample_frames().concat();
    let whole = run(&mut Decoder::new(), &stream, stream.len());
    assert_eq!(whole.len(), sample_frames().len());
    assert!(whole.iter().all(|o| matches!(o, Out::Frame(..))));
    for chunk in 1..=64 {
        assert_eq!(
            run(&mut Decoder::new(), &stream, chunk),
            whole,
            "chunk {chunk}"
        );
    }
    for chunk in [100, 1039, 1040, 1041] {
        assert_eq!(
            run(&mut Decoder::new(), &stream, chunk),
            whole,
            "chunk {chunk}"
        );
    }
}

#[test]
fn noise_between_frames_loses_nothing() {
    let mut rng = XorShift(0x1234_5678);
    let frames = sample_frames();
    let mut stream = rng.bytes(300);
    for f in &frames {
        stream.extend_from_slice(f);
        let gap = (rng.next() % 50) as usize;
        stream.extend(rng.bytes(gap));
        stream.extend_from_slice(b"HAL"); // a partial Sync Word
    }
    let clean = run(&mut Decoder::new(), &frames.concat(), 4096);
    for chunk in [1, 7, 512] {
        let mut decoder = Decoder::new();
        let out = run(&mut decoder, &stream, chunk);
        assert_eq!(frames_only(&out), frames_only(&clean), "chunk {chunk}");
        assert_eq!(decoder.stats().frames, frames.len() as u32);
        assert!(decoder.stats().skipped > 300);
    }
}

#[test]
fn any_single_bit_flip_is_caught_and_the_next_frame_survives() {
    let first = frame(
        1,
        &Message::SendObj(Object {
            tid: tid(2),
            group: 1,
            object: 2,
            data: b"payload",
        }),
    );
    let next = frame(2, &Message::Ping);
    for bit in 0..first.len() * 8 {
        let mut stream = first.clone();
        stream[bit / 8] ^= 1 << (bit % 8);
        stream.extend_from_slice(&next);
        // A flipped Length bit can make the frame look longer; the bytes that
        // follow on a live link complete it, its checksum fails, and the
        // decoder rescans the buffered bytes.
        stream.extend_from_slice(&[0; MAX_FRAME]);
        let out = run(&mut Decoder::new(), &stream, 1);
        let frames = frames_only(&out);
        assert_eq!(frames.len(), 1, "bit {bit}: {out:?}");
        assert_eq!(
            frames[0],
            &Out::Frame(
                Header {
                    version: 1,
                    ty: Type::PING,
                    id: RequestId(2),
                    len: 0
                },
                vec![]
            )
        );
    }
}

#[test]
fn bad_length_is_rejected_from_the_header_alone() {
    let mut ping = frame(1, &Message::Ping);
    ping[10..12].copy_from_slice(&0x0401u16.to_be_bytes());
    let mut decoder = Decoder::new();
    let mut header_only = &ping[..12];
    let Some(Err(RxError::BadLength(header))) = decoder.feed(&mut header_only) else {
        panic!("length 1025 accepted");
    };
    assert_eq!(header.len, 0x0401);
    assert_eq!(decoder.stats().bad_length, 1);
}

#[test]
fn bad_checksum_is_reported() {
    let mut ping = frame(1, &Message::Ping);
    *ping.last_mut().unwrap() ^= 0xFF;
    let out = run(&mut Decoder::new(), &ping, 16);
    assert!(
        matches!(out[..], [Out::Err(RxError::BadChecksum(_))]),
        "{out:?}"
    );
}

#[test]
fn a_frame_hidden_in_a_corrupt_frame_is_found() {
    // §3.6 step 6: Value can hold a whole frame. When the outer frame fails,
    // scanning resumes inside it.
    let inner = frame(9, &Message::SetTrackOk(tid(7)));
    let mut outer = frame(1, &Message::StoreData { data: &inner });
    let last = outer.len() - 1;
    outer[last] ^= 1; // break the outer checksum
    let out = run(&mut Decoder::new(), &outer, 5);
    let frames = frames_only(&out);
    assert_eq!(frames.len(), 1, "{out:?}");
    let Out::Frame(header, value) = frames[0] else {
        unreachable!()
    };
    assert_eq!(header.id, RequestId(9));
    assert_eq!(
        Message::decode(header.ty, value),
        Ok(Message::SetTrackOk(tid(7)))
    );
}

#[test]
fn sync_word_inside_a_good_frame_is_just_data() {
    let msg = Message::StoreData {
        data: b"HALOHALOHAL",
    };
    let out = run(&mut Decoder::new(), &frame(1, &msg), 3);
    assert_eq!(out.len(), 1);
    let Out::Frame(header, value) = &out[0] else {
        panic!("{out:?}")
    };
    assert_eq!(Message::decode(header.ty, value), Ok(msg));
}

#[test]
fn other_versions_are_reported_and_consumed_whole() {
    let mut ping = frame(5, &Message::Ping);
    ping[4] = 2;
    let crc = crc32(&ping[4..12]);
    ping[12..].copy_from_slice(&crc.to_be_bytes());
    ping.extend_from_slice(&frame(6, &Message::Pong));
    let out = run(&mut Decoder::new(), &ping, 1);
    assert!(matches!(
        out[0],
        Out::Err(RxError::VersionMismatch(Header {
            version: 2,
            id: RequestId(5),
            ..
        }))
    ));
    assert!(matches!(
        out[1],
        Out::Frame(Header { ty: Type::PONG, .. }, _)
    ));
    assert_eq!(out.len(), 2);
}

#[test]
fn reset_drops_a_partial_frame() {
    let ping = frame(1, &Message::Ping);
    let mut decoder = Decoder::new();
    let mut half = &ping[..8];
    assert!(decoder.feed(&mut half).is_none());
    decoder.reset();
    assert_eq!(run(&mut decoder, &ping, 16).len(), 1);
}

#[test]
fn random_input_never_panics() {
    let mut rng = XorShift(42);
    let mut decoder = Decoder::new();
    for _ in 0..200 {
        let mut noise = rng.bytes(2000);
        // plant sync words and plausible headers so the deep paths run
        for _ in 0..10 {
            let at = (rng.next() % 1980) as usize;
            noise[at..at + 4].copy_from_slice(&SYNC);
            noise[at + 4] = 1;
        }
        let chunk = 1 + (rng.next() % 300) as usize;
        for result in run(&mut decoder, &noise, chunk) {
            if let Out::Frame(header, value) = result {
                let _ = Message::decode(header.ty, &value);
            }
        }
    }
    // Every Type with every Value length decodes or fails cleanly.
    for ty in 0..=0x0410u16 {
        for len in [0, 1, 2, 3, 5, 6, 17, 18, 19, 100, 1024] {
            let _ = Message::decode(Type(ty), &rng.bytes(len));
        }
    }
}

#[test]
fn requester_ids_wrap_and_skip_outstanding_ones() {
    let mut req = Requester::new();
    let first = req.start(Type::PING, 0).unwrap();
    assert_eq!(first, RequestId(0));
    // free it, then run the counter around until it is back at 0
    let pong = Header {
        version: 1,
        ty: Type::PONG,
        id: first,
        len: 0,
    };
    let held = req.start(Type::FIND_MAIL, 0).unwrap(); // ID 1 stays outstanding
    assert_eq!(req.finish(&pong), Ok(Type::PING));
    for _ in 2..=0xFFFF {
        let id = req.start(Type::PING, 0).unwrap();
        req.finish(&Header {
            version: 1,
            ty: Type::PONG,
            id,
            len: 0,
        })
        .unwrap();
    }
    assert_eq!(req.start(Type::PING, 0), Some(RequestId(0)));
    assert_eq!(
        req.start(Type::PING, 0),
        Some(RequestId(2)),
        "skips held ID {held:?}"
    );
}

#[test]
fn requester_allows_eight_and_matches_out_of_order() {
    let mut req = Requester::new();
    let ids: Vec<_> = (0..8)
        .map(|i| req.start(Type::SUBSCRIBE, i).unwrap())
        .collect();
    assert_eq!(req.start(Type::PING, 9), None);
    assert_eq!(req.outstanding(), 8);
    assert!(req.is_pending(Type::SUBSCRIBE) && !req.is_pending(Type::PING));

    let reply = |id, ty| Header {
        version: 1,
        ty,
        id,
        len: 0,
    };
    assert_eq!(
        req.finish(&reply(ids[5], Type::SUBSCRIBE_OK)),
        Ok(Type::SUBSCRIBE)
    );
    assert_eq!(req.finish(&reply(ids[2], Type::ERROR)), Ok(Type::SUBSCRIBE));
    assert_eq!(
        req.finish(&reply(ids[3], Type::PONG)),
        Err(MatchError::WrongType {
            request: Type::SUBSCRIBE,
            response: Type::PONG
        })
    );
    assert_eq!(
        req.finish(&reply(ids[5], Type::SUBSCRIBE_OK)),
        Err(MatchError::UnknownId(ids[5]))
    );
    assert_eq!(req.outstanding(), 6, "a wrong Type keeps the slot");
    req.cancel(ids[3]);
    assert_eq!(req.outstanding(), 5);
    assert_eq!(
        req.finish(&reply(ids[3], Type::SUBSCRIBE_OK)),
        Err(MatchError::UnknownId(ids[3]))
    );
    assert_eq!(req.start(Type(0), 0), None);
}

#[test]
fn requester_times_out_old_requests_across_wrap() {
    let mut req = Requester::new();
    let old = req.start(Type::PING, u32::MAX - 10).unwrap();
    let new = req.start(Type::FIND_MAIL, 5).unwrap();
    assert_eq!(req.expired(15, 100), None);
    assert_eq!(
        req.expired(100, 100),
        Some(Timeout {
            id: old,
            ty: Type::PING
        })
    );
    assert_eq!(req.expired(100, 100), None);
    assert_eq!(
        req.expired(106, 100),
        Some(Timeout {
            id: new,
            ty: Type::FIND_MAIL
        })
    );
    assert_eq!(req.outstanding(), 0);
}

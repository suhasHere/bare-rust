//! Encoding and decoding every message: the protocol's vectors, round trips,
//! and the size limits.

use halo::*;

fn tid(v: u16) -> Tid {
    Tid::new(v).unwrap()
}

fn encode(id: u16, msg: &Message) -> Vec<u8> {
    let mut buf = [0; MAX_FRAME];
    encode_frame(&mut buf, RequestId(id), msg).unwrap().to_vec()
}

fn decode_one(bytes: &[u8]) -> (Header, Vec<u8>) {
    let mut decoder = Decoder::new();
    let mut input = bytes;
    let frame = decoder.feed(&mut input).unwrap().unwrap();
    assert!(input.is_empty());
    (frame.header, frame.value.to_vec())
}

fn hex(s: &str) -> Vec<u8> {
    s.split_whitespace()
        .map(|b| u8::from_str_radix(b, 16).unwrap())
        .collect()
}

const TONE: &[&[u8]] = &[b".local", b"tone"];
const ROOM: &[&[u8]] = &[b"chat", b"room1"];
const ALICE: &[&[u8]] = &[b"chat", b"room1", b"alice"];
const TONE_PARAMS: &[u8] = b"rate=8000;freq=1000;pps=100;dur=10";

/// The frames of `doc/halo-protocol.md` §3.7 and the implementation vectors.
#[test]
fn protocol_vectors() {
    let vectors: [(u16, Message, &str); 9] = [
        (
            1,
            Message::Ping,
            "48 41 4C 4F 01 00 00 01 00 01 00 00 95 2A 9C 70",
        ),
        (
            1,
            Message::Pong,
            "48 41 4C 4F 01 00 00 02 00 01 00 00 D2 8A E6 A0",
        ),
        (
            2,
            Message::SetTrack {
                tid: tid(7),
                name: FullTrackName::new(TONE, TONE_PARAMS).unwrap(),
            },
            "48 41 4C 4F 01 00 01 01 00 02 00 35 00 07
             02 00 06 2E 6C 6F 63 61 6C 00 04 74 6F 6E 65
             00 22 72 61 74 65 3D 38 30 30 30 3B 66 72 65 71
             3D 31 30 30 30 3B 70 70 73 3D 31 30 30 3B 64 75
             72 3D 31 30 32 3B F7 D1",
        ),
        (
            2,
            Message::SetTrackOk(tid(7)),
            "48 41 4C 4F 01 00 01 02 00 02 00 02 00 07 B0 5D 00 52",
        ),
        (
            3,
            Message::Mail(Mail {
                pending: 1,
                tid: Some(tid(7)),
                event: MailEvent::SubscriptionEnded(Reason::TRACK_ENDED),
            }),
            "48 41 4C 4F 01 00 01 12 00 03 00 08 00 01 00 02 00 07 00 00 F0 45 A2 6B",
        ),
        (
            0xFFFF,
            Message::SendObj(Object {
                tid: tid(4),
                group: 1,
                object: 2,
                data: b"hi",
            }),
            "48 41 4C 4F 01 00 01 0F FF FF 00 14
             00 04 00 00 00 00 00 00 00 01 00 00 00 00 00 00 00 02 68 69
             1D B2 94 69",
        ),
        (
            4,
            Message::SubscribeNamespace(TrackNamespace::new(ROOM).unwrap()),
            "48 41 4C 4F 01 00 01 17 00 04 00 0E
             02 00 04 63 68 61 74 00 05 72 6F 6F 6D 31
             E5 91 7C FB",
        ),
        (
            5,
            Message::Mail(Mail {
                pending: 0,
                tid: None,
                event: MailEvent::TrackAvailable(FullTrackName::new(ALICE, b"msg").unwrap()),
            }),
            "48 41 4C 4F 01 00 01 12 00 05 00 20 00 00 00 08 00 00
             03 00 04 63 68 61 74 00 05 72 6F 6F 6D 31 00 05 61 6C 69 63 65
             00 03 6D 73 67 D7 58 46 7D",
        ),
        (
            6,
            Message::SubscribeTracks {
                tid: tid(1),
                prefix: TrackNamespace::new(ROOM).unwrap(),
            },
            "48 41 4C 4F 01 00 01 1B 00 06 00 10
             00 01 02 00 04 63 68 61 74 00 05 72 6F 6F 6D 31
             EB 42 06 5E",
        ),
    ];
    for (id, msg, bytes) in vectors {
        let bytes = hex(bytes);
        assert_eq!(encode(id, &msg), bytes, "encoding {msg:?}");
        let (header, value) = decode_one(&bytes);
        assert_eq!(header.id, RequestId(id));
        assert_eq!(Message::decode(header.ty, &value), Ok(msg));
    }
}

/// `CurrentTime` (§5.3): TID 0 and the time as 8 big-endian bytes.
#[test]
fn current_time_mail_is_eight_bytes_of_ms() {
    let mail = Message::Mail(Mail {
        pending: 0,
        tid: None,
        event: MailEvent::CurrentTime(0x0000_0194_1A2B_3C4D),
    });
    let (header, value) = decode_one(&encode(5, &mail));
    assert_eq!(header.ty, Type::MAIL);
    assert_eq!(value, hex("00 00 00 07 00 00 00 00 01 94 1A 2B 3C 4D"));
    assert_eq!(Message::decode(header.ty, &value), Ok(mail));
    // too short for the time
    assert!(Message::decode(header.ty, &value[..13]).is_err());
}

#[test]
fn decoded_track_name_is_a_view_with_the_same_fields() {
    let bytes = encode(
        2,
        &Message::SetTrack {
            tid: tid(7),
            name: FullTrackName::new(TONE, TONE_PARAMS).unwrap(),
        },
    );
    let (header, value) = decode_one(&bytes);
    let Ok(Message::SetTrack { name, .. }) = Message::decode(header.ty, &value) else {
        panic!("not SetTrack");
    };
    assert!(name.is_local());
    assert_eq!(name.namespace().collect::<Vec<_>>(), TONE);
    assert_eq!(name.name(), TONE_PARAMS);
    assert_eq!(name.encoded_len(), 51); // §6.1
    assert_eq!(
        format!("{name:?}"),
        format!(
            "FullTrackName {{ namespace: [\".local\", \"tone\"], name: {:?} }}",
            core::str::from_utf8(TONE_PARAMS).unwrap()
        )
    );
}

/// One of every message, with variable fields both empty and filled.
fn every_message<'a>(
    name: FullTrackName<'a>,
    metrics: &'a [Metric],
    data: &'a [u8],
) -> Vec<Message<'a>> {
    let t = tid(9);
    let obj = Object {
        tid: t,
        group: u64::MAX,
        object: 1 << 40,
        data,
    };
    let mut all = vec![
        Message::Ping,
        Message::Pong,
        Message::SetTrack { tid: t, name },
        Message::SetTrackOk(t),
        Message::ClearTrack(t),
        Message::ClearTrackOk(t),
        Message::Subscribe(t),
        Message::SubscribeOk(t),
        Message::Unsubscribe(t),
        Message::UnsubscribeOk(t),
        Message::Pause(t),
        Message::PauseOk(t),
        Message::Unpause(t),
        Message::UnpauseOk(t),
        Message::Publish(t),
        Message::PublishOk(t),
        Message::Unpublish(t),
        Message::UnpublishOk(t),
        Message::SendObj(obj),
        Message::SendObjOk(t),
        Message::FindMail,
        Message::RecvObj(t),
        Message::Obj(obj),
        Message::SubscribeNamespace(name.track_namespace()),
        Message::SubscribeNamespaceOk,
        Message::UnsubscribeNamespace(name.track_namespace()),
        Message::UnsubscribeNamespaceOk,
        Message::SubscribeTracks {
            tid: t,
            prefix: name.track_namespace(),
        },
        Message::SubscribeTracksOk(t),
        Message::GetWifiStatus,
        Message::WifiStatus {
            status: Status::UP,
            rssi: -67,
            ssid: data,
        },
        Message::GetMoqRelayStats,
        Message::MoqRelayStats(RelayStats {
            status: Status::DOWN,
            uptime: 1,
            sent: 2,
            received: 3,
            dropped: u32::MAX,
        }),
        Message::GetLogs(LogLevel::WARN),
        Message::Logs {
            more: true,
            text: data,
        },
        Message::Logs {
            more: false,
            text: data,
        },
        Message::GetMetrics,
        Message::Metrics(MetricList::new(metrics)),
        Message::SetWifiConfig {
            ssid: data,
            password: Secret(b"hunter2"),
        },
        Message::SetWifiConfigOk,
        Message::GetWifiConfig,
        Message::WifiConfig { ssid: data },
        Message::SetRelayConfig { url: data },
        Message::SetRelayConfigOk,
        Message::GetRelayConfig,
        Message::RelayConfig { url: data },
        Message::SetStoreData {
            key: b"volume",
            data,
        },
        Message::SetStoreDataOk,
        Message::GetStoreData { key: data },
        Message::StoreData { data },
        Message::SetTestMode {
            mode: TestMode::BURN_JTAG,
            confirm: TestMode::JTAG_CONFIRM,
        },
        Message::SetTestModeOk,
        Message::GetTestMode,
        Message::TestMode(TestMode::BLASTER),
        Message::InjectEvent(LinkEvent::RELAY_DOWN),
        Message::InjectEventOk,
        Message::Error {
            request: Type::SUBSCRIBE,
            code: ErrorCode::INVALID_STATE,
            reason: data,
        },
        Message::Unknown {
            ty: Type(0x0501),
            value: data,
        },
    ];
    for event in [
        MailEvent::None,
        MailEvent::ObjectAvailable,
        MailEvent::SubscriptionEnded(Reason::RELAY_LOST),
        MailEvent::WifiStatus(Status::UP),
        MailEvent::RelayStatus(Status::DOWN),
        MailEvent::PublishReady,
        MailEvent::PublishEnded(Reason::INTERNAL_ERROR),
        MailEvent::CurrentTime(0x0102_0304_0506_0708),
        MailEvent::TrackAvailable(name),
        MailEvent::Unknown { kind: 0x0042, data },
    ] {
        all.push(Message::Mail(Mail {
            pending: 3,
            tid: Some(t),
            event,
        }));
        all.push(Message::Mail(Mail {
            pending: 0,
            tid: None,
            event,
        }));
    }
    all
}

#[test]
fn every_message_round_trips() {
    let metrics = [
        Metric { id: 1, value: 2 },
        Metric {
            id: 0xFFFF,
            value: u32::MAX,
        },
    ];
    let ns: &[&[u8]] = &[b"moq", b"", b"chat"];
    for data in [&b""[..], b"hello"] {
        for name in [
            FullTrackName::new(TONE, b"").unwrap(),
            FullTrackName::new(ns, data).unwrap(),
        ] {
            for metrics in [&metrics[..], &[]] {
                for msg in every_message(name, metrics, data) {
                    let bytes = encode(0x1234, &msg);
                    assert_eq!(bytes.len(), 16 + msg.encoded_len());
                    let (header, value) = decode_one(&bytes);
                    assert_eq!(header.ty, msg.ty());
                    assert_eq!(Message::decode(header.ty, &value), Ok(msg), "{msg:?}");
                }
            }
        }
    }
}

#[test]
fn every_known_type_decodes_to_its_own_variant() {
    for msg in every_message(FullTrackName::new(TONE, b"").unwrap(), &[], b"") {
        if let Message::Unknown { .. } = msg {
            continue;
        }
        assert!(msg.ty().name().is_some(), "{msg:?}");
    }
}

#[test]
fn short_values_are_errors_and_extra_bytes_are_ignored() {
    let data = [0xAB; 40];
    for msg in every_message(
        FullTrackName::new(TONE, b"x").unwrap(),
        &[Metric { id: 1, value: 1 }],
        b"abc",
    ) {
        let mut buf = [0; MAX_FRAME];
        let len = msg.encoded_len();
        let frame = encode_frame(&mut buf, RequestId(0), &msg).unwrap();
        let value = &frame[12..12 + len];

        // Every proper prefix either fails or (for a field that fills the rest
        // of Value) decodes to a shorter message. It never panics.
        for cut in 0..len {
            let _ = Message::decode(msg.ty(), &value[..cut]);
        }

        // Fixed-size messages ignore bytes after their last field (§4).
        let fixed = !matches!(
            msg,
            Message::SendObj(_)
                | Message::Obj(_)
                | Message::Mail(_)
                | Message::Logs { .. }
                | Message::SetStoreData { .. }
                | Message::StoreData { .. }
                | Message::Error { .. }
                | Message::Unknown { .. }
        );
        if fixed {
            let mut longer = value.to_vec();
            longer.extend_from_slice(&data);
            assert_eq!(Message::decode(msg.ty(), &longer), Ok(msg), "{msg:?}");
            if len > 0 {
                assert!(
                    Message::decode(msg.ty(), &value[..len - 1]).is_err(),
                    "{msg:?}"
                );
            }
        }
    }
}

#[test]
fn value_limits() {
    let mut buf = [0; MAX_FRAME];
    let data = [7; MAX_OBJECT_DATA + 1];

    // Object Data: 1006 bytes fit, 1007 do not (§4.3.8).
    let obj = |n| {
        Message::SendObj(Object {
            tid: tid(1),
            group: 0,
            object: 0,
            data: &data[..n],
        })
    };
    assert_eq!(
        encode_frame(&mut buf, RequestId(0), &obj(MAX_OBJECT_DATA))
            .unwrap()
            .len(),
        MAX_FRAME
    );
    assert_eq!(
        encode_frame(&mut buf, RequestId(0), &obj(MAX_OBJECT_DATA + 1)),
        Err(EncodeError::TooLong)
    );

    // A Value of exactly 1024 bytes decodes.
    let frame = encode_frame(&mut buf, RequestId(0), &obj(MAX_OBJECT_DATA))
        .unwrap()
        .to_vec();
    let (header, _) = decode_one(&frame);
    assert_eq!(usize::from(header.len), MAX_VALUE);

    // Log text: 1023 bytes (§4.4.3).
    let text = [b'a'; 1024];
    let logs = |n| Message::Logs {
        more: false,
        text: &text[..n],
    };
    assert!(encode_frame(&mut buf, RequestId(0), &logs(1023)).is_ok());
    assert_eq!(
        encode_frame(&mut buf, RequestId(0), &logs(1024)),
        Err(EncodeError::TooLong)
    );

    // 170 metrics fit, 171 do not (§4.4.4).
    let metrics = [Metric { id: 0, value: 0 }; 171];
    let list = |n| Message::Metrics(MetricList::new(&metrics[..n]));
    assert!(encode_frame(&mut buf, RequestId(0), &list(170)).is_ok());
    assert_eq!(
        encode_frame(&mut buf, RequestId(0), &list(171)),
        Err(EncodeError::TooLong)
    );
}

#[test]
fn track_name_field_limits() {
    let fields = [&b"f"[..]; 33];
    assert_eq!(
        FullTrackName::new(&[], b"n").err(),
        Some(EncodeError::BadTrackName)
    );
    assert!(FullTrackName::new(&fields[..32], b"n").is_ok());
    assert_eq!(
        FullTrackName::new(&fields[..33], b"n").err(),
        Some(EncodeError::BadTrackName)
    );

    // Decoding checks the count too: 0 and 33 fields are rejected.
    for count in [0u8, 33] {
        let mut value = vec![0, 1, count];
        for _ in 0..count {
            value.extend_from_slice(&[0, 1, b'f']);
        }
        value.extend_from_slice(&[0, 0]);
        assert_eq!(
            Message::decode(Type::SET_TRACK, &value),
            Err(DecodeError::BadTrackName)
        );
    }
    // A field longer than the Value left is short, not a panic.
    assert_eq!(
        Message::decode(Type::SET_TRACK, &[0, 1, 1, 0xFF, 0xFF, 1]),
        Err(DecodeError::Short)
    );
}

#[test]
fn tid_zero_is_rejected_but_mail_allows_no_track() {
    assert_eq!(
        Message::decode(Type::SUBSCRIBE, &[0, 0]),
        Err(DecodeError::ZeroTid)
    );
    let mail = Message::decode(Type::MAIL, &[0, 0, 0, 0, 0, 0]).unwrap();
    assert_eq!(
        mail,
        Message::Mail(Mail {
            pending: 0,
            tid: None,
            event: MailEvent::None
        })
    );
}

#[test]
fn password_never_shows_in_debug_output() {
    let msg = Message::SetWifiConfig {
        ssid: b"home",
        password: Secret(b"hunter2"),
    };
    let text = format!("{msg:?}");
    assert!(text.contains("***") && !text.contains("104, 117"), "{text}");
}

#[test]
fn error_response_copies_the_request_id_and_type() {
    let request = decode_one(&encode(77, &Message::Subscribe(tid(3)))).0;
    let mut buf = [0; MAX_FRAME];
    let bytes = encode_error(&mut buf, &request, ErrorCode::INVALID_STATE, b"not bound")
        .unwrap()
        .to_vec();
    let (header, value) = decode_one(&bytes);
    assert_eq!(header.id, RequestId(77));
    assert_eq!(
        Message::decode(header.ty, &value),
        Ok(Message::Error {
            request: Type::SUBSCRIBE,
            code: ErrorCode::INVALID_STATE,
            reason: b"not bound"
        })
    );
}

/// `TrackAvailable` (§5.3): TID 0, and a name that borrows the frame.
#[test]
fn track_available_mail_is_a_view_of_the_name() {
    let bytes = encode(
        5,
        &Message::Mail(Mail {
            pending: 2,
            tid: None,
            event: MailEvent::TrackAvailable(FullTrackName::new(ALICE, b"msg").unwrap()),
        }),
    );
    let (header, value) = decode_one(&bytes);
    let Ok(Message::Mail(mail)) = Message::decode(header.ty, &value) else {
        panic!("not Mail");
    };
    assert_eq!(
        (mail.pending, mail.tid, mail.event.kind()),
        (2, None, 0x0008)
    );
    let MailEvent::TrackAvailable(name) = mail.event else {
        panic!("not TrackAvailable");
    };
    assert_eq!(name.namespace().collect::<Vec<_>>(), ALICE);
    assert_eq!(name.name(), b"msg");
    // the name points into the Value, after the 6-byte Mail header
    let alice = name.namespace().nth(2).unwrap();
    assert!(value.as_ptr_range().contains(&alice.as_ptr()));
    assert!(!name.is_local());

    // a bad name in the event is an error, not an empty or unknown event
    let mut bad = value.clone();
    bad[6] = 0; // no namespace fields
    assert_eq!(
        Message::decode(Type::MAIL, &bad),
        Err(DecodeError::BadTrackName)
    );
    assert_eq!(
        Message::decode(Type::MAIL, &value[..value.len() - 1]),
        Err(DecodeError::Short)
    );
}

#[test]
fn namespace_prefixes_match_whole_fields() {
    let room = TrackNamespace::new(ROOM).unwrap();
    let alice = FullTrackName::new(ALICE, b"msg").unwrap();
    assert!(room.is_prefix_of(&alice));
    assert!(alice.track_namespace().is_prefix_of(&alice));
    assert!(
        TrackNamespace::new(&[b"chat"])
            .unwrap()
            .is_prefix_of(&alice)
    );
    // a field that only starts the same does not match
    assert!(!TrackNamespace::new(&[b"cha"]).unwrap().is_prefix_of(&alice));
    assert!(
        !TrackNamespace::new(&[b"chat", b"room2"])
            .unwrap()
            .is_prefix_of(&alice)
    );
    // longer than the name's namespace
    let deeper: &[&[u8]] = &[b"chat", b"room1", b"alice", b"x"];
    assert!(!TrackNamespace::new(deeper).unwrap().is_prefix_of(&alice));
    assert_eq!(room.field_count(), 2);
    assert_eq!(room.encoded_len(), 14);

    // a decoded prefix compares equal to the one it was made from
    let bytes = encode(9, &Message::UnsubscribeNamespace(room));
    let (header, value) = decode_one(&bytes);
    assert_eq!(header.ty, Type::UNSUBSCRIBE_NAMESPACE);
    let Ok(Message::UnsubscribeNamespace(decoded)) = Message::decode(header.ty, &value) else {
        panic!("not UnsubscribeNamespace");
    };
    assert_eq!(decoded, room);
    assert!(decoded.is_prefix_of(&alice));
    assert_eq!(format!("{decoded:?}"), r#"["chat", "room1"]"#);
}

#[test]
fn namespace_field_limits() {
    let fields = [&b"f"[..]; 33];
    assert_eq!(
        TrackNamespace::new(&[]).err(),
        Some(EncodeError::BadTrackName)
    );
    assert!(TrackNamespace::new(&fields[..32]).is_ok());
    assert_eq!(
        TrackNamespace::new(&fields[..33]).err(),
        Some(EncodeError::BadTrackName)
    );
    for ty in [Type::SUBSCRIBE_NAMESPACE, Type::UNSUBSCRIBE_NAMESPACE] {
        for count in [0u8, 33] {
            let mut value = vec![count];
            for _ in 0..count {
                value.extend_from_slice(&[0, 1, b'f']);
            }
            assert_eq!(Message::decode(ty, &value), Err(DecodeError::BadTrackName));
        }
        assert_eq!(Message::decode(ty, &[]), Err(DecodeError::Short));
        assert_eq!(
            Message::decode(ty, &[1, 0xFF, 0xFF, 1]),
            Err(DecodeError::Short)
        );
    }

    // a prefix fills at most the whole Value: one field of 1021 bytes
    let big = [b'n'; 1022];
    let mut buf = [0; MAX_FRAME];
    let prefix = |n| [&big[..n]];
    let fits = prefix(1021);
    let msg = Message::SubscribeNamespace(TrackNamespace::new(&fits).unwrap());
    assert_eq!(msg.encoded_len(), MAX_VALUE);
    assert!(encode_frame(&mut buf, RequestId(0), &msg).is_ok());
    let too_long = prefix(1022);
    let msg = Message::SubscribeNamespace(TrackNamespace::new(&too_long).unwrap());
    assert_eq!(
        encode_frame(&mut buf, RequestId(0), &msg),
        Err(EncodeError::TooLong)
    );

    // with the TID of `SubscribeTracks`, two bytes less
    let subscribe_tracks = |fields| Message::SubscribeTracks {
        tid: tid(1),
        prefix: TrackNamespace::new(fields).unwrap(),
    };
    let fits = prefix(1019);
    assert_eq!(subscribe_tracks(&fits).encoded_len(), MAX_VALUE);
    assert!(encode_frame(&mut buf, RequestId(0), &subscribe_tracks(&fits)).is_ok());
    let too_long = prefix(1020);
    assert_eq!(
        encode_frame(&mut buf, RequestId(0), &subscribe_tracks(&too_long)),
        Err(EncodeError::TooLong)
    );
    assert_eq!(
        Message::decode(Type::SUBSCRIBE_TRACKS, &[0, 1, 0]),
        Err(DecodeError::BadTrackName)
    );
    assert_eq!(
        Message::decode(Type::SUBSCRIBE_TRACKS, &[0, 0, 1, 0, 1, b'f']),
        Err(DecodeError::ZeroTid)
    );
}

/// A Full Track Name is at most 1018 bytes (§4.1), so the longest one fills a
/// `TrackAvailable` mail exactly, and fits in `SetTrack`.
#[test]
fn full_track_name_fits_in_track_available() {
    let big = [b'n'; 1024];
    // 1 count + (2 + 1) field + 2 + n name
    let name = |n| FullTrackName::new(&[b"f"], &big[..n]);
    assert_eq!(name(1012).unwrap().encoded_len(), MAX_FULL_TRACK_NAME);
    assert_eq!(name(1013).err(), Some(EncodeError::TooLong));

    let mut buf = [0; MAX_FRAME];
    let longest = name(1012).unwrap();
    let mail = Message::Mail(Mail {
        pending: 0,
        tid: None,
        event: MailEvent::TrackAvailable(longest),
    });
    assert_eq!(mail.encoded_len(), MAX_VALUE);
    let frame = encode_frame(&mut buf, RequestId(0), &mail)
        .unwrap()
        .to_vec();
    let (header, value) = decode_one(&frame);
    assert_eq!(Message::decode(header.ty, &value), Ok(mail));
    let set = Message::SetTrack {
        tid: tid(1),
        name: longest,
    };
    assert!(encode_frame(&mut buf, RequestId(0), &set).is_ok());

    // a longer name in SetTrack fits in the Value but breaks the limit
    let mut value = vec![0, 1, 1, 0, 1, b'f'];
    value.extend_from_slice(&1013u16.to_be_bytes());
    value.extend_from_slice(&big[..1013]);
    assert_eq!(value.len(), 2 + MAX_FULL_TRACK_NAME + 1);
    assert_eq!(
        Message::decode(Type::SET_TRACK, &value),
        Err(DecodeError::BadTrackName)
    );
}

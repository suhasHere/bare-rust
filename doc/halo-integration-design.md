# HALO integration design

How the UI firmware moves HALO frames (`doc/halo-protocol.md`, cited as §N)
between the UI chip (STM32F405) and the Net chip (ESP32).

## 1. Layers

```
 ui    tasks/netlink_task.rs   Link: requests, responses, mailbox, MoQ
         │      ▲                    (no hardware: testable on the host)
         ▼      │
 halo  encode_frame · Decoder · Requester · Message      no_std, no unsafe,
         │      ▲                                        no deps, zero-copy
         ▼      │
 bsp   netlink.rs   send(frame) · receive(f) · mail_waiting() · allow_media()
         │      ▲
         ▼      │
 hal   uart.rs  USART2 + DMA1 stream 6 (TX) / stream 5 (RX), 2 KiB rings
         │      ▲
         ▼      │
       PA2/PA3 at 1 Mbaud 8N1 ──── ESP32       PC3 mailbox ◀── · PC2 media ──▶
```

Each layer has one job, and only `hal` uses `unsafe`. `halo` never sees
hardware and `hal` never sees HALO: they meet at a byte slice.

## 2. Receive: no interrupt, one copy

```
 USART2 ──DMA1 S5──▶ RX ring [2048] ──receive2──▶ Decoder.buf [1040]
         circular,        ▲          lends a           │ the one copy
         no CPU           │          slice             ▼
                    NDTR: how far          Frame { header, value: &buf }
                    the DMA wrote                      │ views, no copy
                                                       ▼
                                       Message::Obj { data: &[u8], .. }
```

1. Stream 5 writes every received byte into the RX ring in a loop. Nothing
   interrupts the CPU.
2. Every 10 ms the NetLink task calls `receive2`. It reads NDTR, publishes the
   new bytes with `commit_to_position`, and lends them as a slice, in two
   pieces when they wrap.
3. `Decoder::feed` copies each byte once into its frame buffer, checks Length
   (before reading Value), the CRC, then Version, and returns a `Frame` that
   borrows that buffer.
4. `Message::decode` returns views into the frame: object data, strings and
   track names are not copied.

## 3. Transmit: no waiting, one copy

```
 Message ──encode_frame──▶ Link.tx [1040] ──send2──▶ TX ring [2048]
          each field                      memcpy          │
          written once                                    ▼
                          ISRDma1Stream6:  ◀──done── DMA1 S6 ──▶ USART2
                          consume, start next run
```

1. `encode_frame` writes the header, each field, then the CRC, straight into
   `Link.tx`. The Value length is known up front, so nothing is moved later.
2. `send2` copies the frame into the TX ring, or refuses all of it if there
   is no room, so a frame is never sent in part.
3. If stream 6 is idle, `send2` starts it on the ring's oldest bytes. When
   it finishes, its interrupt releases those bytes and starts the next run.
   The task never waits for the ~10 ms a full frame takes on the wire.

Sending straight from `Link.tx` would save the memcpy (about 2 µs for 1040
bytes), but the DMA would then have to own that buffer until done, which
safe Rust cannot express across the task boundary.

## 4. Timing and sizes

| Item             | Value       | Why                                      |
|------------------|-------------|------------------------------------------|
| Baud             | 1 Mbaud 8N1 | 100 KB/s each way (§2); 42 MHz divides   |
|                  |             | exactly                                  |
| Largest frame    | 1040 bytes  | 10.4 ms on the wire                      |
| RX ring          | 2048 bytes  | 20 ms of input at full rate              |
| NetLink period   | 10 ms       | half the RX ring's time: it never laps   |
| TX ring          | 2048 bytes  | a full frame queued while one is sent    |
| Response timeout | 500 ms      | provisional (§8 item 6)                  |
| Ping             | every 1 s   | link up/down                             |

RAM, all static (no heap, nothing frame-sized on the stack):

| Owner                   | Bytes | What                                   |
|-------------------------|-------|----------------------------------------|
| `halo::Decoder`         | 1068  | frame buffer, state, counters          |
| `Link.tx`               | 1040  | the frame being encoded                |
| `halo::Requester`       |   68  | 8 outstanding requests (§3.8)          |
| `Link.channels`         | ~6800 | 32 channels, each with its full track  |
|                         |       | name: 10 × 16-byte fields + 32 bytes   |
| `Link.namespaces`       |  ~350 | 2 namespace prefixes (10 × 16 bytes)   |
| `Link.owners`           |   ~64 | which channel sent each request        |
| `hal` RX and TX rings   | 4112  | DMA targets, in SRAM (not CCM)         |

## 5. NetLink task

Each run: decode everything received, then `poll` handles timeouts, the 1 s
ping, the mailbox pin, and the next set-up requests.

The ChatMocha task asks for MoQ through `moq.rs`: `MoqSetupChannel` names a
track, its channel type (publish, subscribe, or `SubscribeTracks` for a
namespace prefix) and where the name came from (its `TrackSource`), and
NetLink answers with the channel id it gave it;
`MoqSubscribeNamespace` asks for the tracks under a prefix, and
`MoqPublishObject` sends an object. ChatMocha calls
`netlink_task::setup_channel`, `release_channel`, `subscribe_namespace` and
`publish_object` directly, so an object's payload goes from ChatMocha's buffer straight
into the frame, with no message in between.

**Channels.** `Link.channels` is a fixed table of `MAX_CHANNELS` (32, as
on `main`).
Channel `n` is TID `n + 1` (TID 0 is reserved, §4.1), so the TID is the
UI's choice and needs no lookup. NetLink gives out the channels, and a
channel number says nothing about its track. Each channel keeps its
channel type, its full track name in fixed buffers (sized by the limits in
`moq.rs`), its source and when it was given out, the step of its set up, and
how many announced objects it still has to fetch:

```
               setup_channel or TrackAvailable
 Unused ──────────────────────────────▶ Clearing ─ClearTrack─▶ Binding
   ▲                                   (Error is fine)            │
   │ ClearTrackOk                                         SetTrack│
   │                                                              ▼
 Releasing                     WaitingForRelay ◀──Publish──── Starting
   │                                 ·     SubscribeTracks in Binding
   │                                 ·     goes straight to Ready ·
   ▲ fetch what is left,             │ PublishReady              │
   │ then ClearTrack                 ▼                  Subscribe│
   └─── SubscriptionEnded or ────── Ready ◀────── SubscribeOk ───┘
        PublishEnded

 Error or no answer on a step ──▶ Failed ──next Pong──▶ Clearing
 Ping timeout: every channel in use ──▶ Clearing (set up again by name)
```

A channel has at most one request outstanding, the one for its step. The
Requester's 8 (§3.8) are shared: background requests (set up, namespaces,
`RecvObj`) use at most 6, so `Ping` and `FindMail` always have room, and a
step that finds no room is sent on a later run. `Link.owners` maps each
request's ID to its channel and step: an `Error` carries no TID, and a late
answer to an old step is ignored.

**Where tracks come from.** When the relay is up, ChatMocha asks for the
tracks it wants, each with its `TrackSource`:

| Source       | Tracks                                               |
|--------------|------------------------------------------------------|
| `Own`        | the chat and roster tracks of this device, published, |
|              | and the rosters of the room (`SubscribeTracks`)      |
| `Config`     | the configured tracks (none yet)                     |
| `Discovered` | the chat track of each device whose roster arrives,  |
|              | and each `TrackAvailable` under the room's prefix    |

NetLink keeps up to `MAX_NAMESPACES` (2) prefixes, and sends each again
whenever the link comes back after a ping timeout, or ChatMocha asks again
when the relay is back (§4.3.11).

A track whose name already has a channel keeps it, with the more important
of the two sources, so the track of device 3 that is in a roster and is also
reported by the Net chip uses one channel. A name is never both published and
subscribed to. A new track takes the lowest free channel. With all 32 in use
it takes the channel of the oldest track from the least important source that
is less important than its own, in the order `Discovered` < `Config` < `Own`.
If there is none, the new track is dropped with a warning. The three channels
of this device leave 29 for the chat tracks of other devices, as many as the
27 of `main` plus the two it leaves unused.

**Roster.** Once the roster track is `Ready` and the Net chip has sent the
time, ChatMocha publishes one roster object on it (section 8 of the MOCHA
chat draft): JSON with the user ID, display name, device ID, time of joining
and status, compressed as on `main` (`json.rs`, scheme A), in a new group
whose ID is the time in ms. It does so again every 30 s, and each time the
relay comes back, so devices that join later get it.

**Chat.** Text is published as a compressed MOCHA chat message, as on
`main`: JSON with a random version 4 UUID, the time, the sender and the
text, up to `MAX_PAYLOAD_SIZE` (227) bytes once compressed. HALO carries up
to `halo::MAX_OBJECT_DATA` in a `SendObj`, so the limit is `main`'s, not the
link's. A message that arrives is printed only if it is valid, has text
(type 1 or 2), and names the device whose chat track it came on; ChatMocha
finds that device from the client id in the track name.

The rosters of everyone in the room arrive on one channel, set up with
`SubscribeTracks` (§4.3.13) for the roster namespace without the client id.
An `Obj` carries only the TID, but a roster says its `dev_id`, so ChatMocha
needs no more than that: for each active roster of another device it asks
for that device's chat track, as `Discovered`. A `departed` roster lets go
of that track with `release_channel`: NetLink fetches the objects still
waiting, frees the TID with `ClearTrack`, and the channel is free for the
next device. On `main` a channel is kept until restart, so at most 27
devices are heard from per boot. Its own roster is ignored.

A channel that is taken over is set up from the beginning: its
`ClearTrack` ends the old track (§4.3.2), and objects or an end on its TID
before it is `Ready` are for the old track, so they are ignored. The old
track is not asked for again until its roster arrives again, or the
namespace is subscribed again.

```
 UI (NetLink)                       Net chip
   │ Ping                              │
   │◀─────────────────────────── Pong ─┤ link up, media pin high
   │ FindMail                          │
   │◀────────── Mail [RelayStatus up] ─┤ → MoqRelayStatus → ChatMocha:
   │                                   │   its own chat track (channel 0),
   │                                   │   and the room prefix (its roster
   │                                   │   and rosters channels left out)
   │ ClearTrack 1, SetTrack 1, Publish 1
   │ SubscribeNamespace (room)         │
   │◀───────── Mail [PublishReady 1] ──┤ → channel 0 Ready
   │◀─ Mail [TrackAvailable, 2a] ──────┤ channel 1 is free
   │ ClearTrack 2, SetTrack 2 (2a),    │
   │ Subscribe 2                       │
   │◀──────────────── SubscribeOk 2 ───┤ → channel 1 Ready
   │◀── Mail [ObjectAvailable 2] ──────┤
   │ RecvObj 2 → Obj                   │ → MoqObject channel 1 → ChatMocha
   │                                   │   prints "42< …"
   │◀── Mail [SubscriptionEnded 2] ────┤ → channel 1 Unused
   │ ClearTrack 2 → ClearTrackOk       │ channel 1 free again
```

| From the Net chip           | Becomes                                    |
|-----------------------------|--------------------------------------------|
| `Pong`, or a ping timeout   | link up/down, media-allowed pin            |
| `Mail` with `Pending > 0`   | another `FindMail` straight away           |
| `ObjectAvailable` on TID n  | `RecvObj` n, now or when there is room     |
| `Obj` on TID `n`            | `Msg::MoqObject` for channel `n - 1`       |
| `TrackAvailable`            | a channel subscribes to the track          |
| `WifiStatus`                | `Msg::WifiStatus` to the Status task (LED) |
| `RelayStatus`               | `Msg::MoqRelayStatus` to Status, ChatMocha |
| `CurrentTime`               | `Msg::CurrentTime` to Status, ChatMocha    |
|                             | and Random                                 |
| `PublishReady` or           | `MoqChannelStatus` Ready                   |
| `SubscribeOk`               |                                            |
| `SubscriptionEnded` or      | `MoqChannelStatus` Unused, then            |
| `PublishEnded`              | `ClearTrack` frees the channel             |
| a failed step               | `MoqChannelStatus` Error; again after the  |
|                             | next `Pong`                                |

Channel states reach the other tasks as `MoqChannelStatus`, at most 3 per
run: the dispatcher's queue holds 10 messages, and a link going down changes
every channel at once. A state that changes and changes back before it is
reported is not reported. ChatMocha reads a channel's track name with
`netlink_task::Data::channel_track`, to find whose chat track an object came
on.

The HALO logic is in `Link`, which sends through a closure and is handed
decoded frames. Its tests play the Net chip and run the exchanges above on
the host, including 9 tracks arriving at once and tracks of every source
competing for a full table. Boards without a Net chip
(the simulator) send nothing.

## 6. Concurrency

| Data            | Writer           | Reader                              |
|-----------------|------------------|-------------------------------------|
| RX ring         | DMA stream 5     | `receive2`, in the NetLink task     |
| TX ring         | `send2`, in the  | `start_tx`: from `send2` while      |
|                 | NetLink task and | stream 6 is idle, else from its ISR |
|                 | ChatMocha's call |                                     |
| `Decoder`,      | the NetLink task, in `TaskData`                        |
| `Link`          |                                                        |

Each ring has one writer and one reader at a time, as `nstd::RingBuffer`
requires. A `Frame` borrows the decoder, so the borrow checker stops it
outliving the next `feed`.

## 7. The MGMT link

USART1 to the MGMT chip carries the same frames, with the messages of §9.
Traffic is a few small frames a second, so it keeps its interrupt driver.

```
 MGMT ──USART1 IRQ──▶ RX ring [256] ──read1──▶ Decoder ──▶ MgmtLink task
                                                               │ reply
 MGMT ◀──USART1 IRQ── TX ring [32] ◀─write1── mgmt::write ◀────┘
                                      ▲
               console log line ──────┘ (a `Log` notification)
```

- **No frame buffer on transmit.** `mgmt::write` hands the header, the fixed
  fields, the trailing text and the CRC to `write1` in turn, working out the
  CRC as it goes. Log lines are not copied.
- **One format on the wire.** Console logs become `Log` notifications, so
  MGMT parses only HALO, not HALO and LINK mixed.
- **Roles reversed.** MGMT asks and the UI answers, and notifications
  (battery, USB power, logs) get no response (§9.2).

## 8. Decided here, to confirm

- **Pins.** Checked against the EV19 board files in `Quicr/hactar`
  (`hardware/ev19`, `ev19.1`, `ev19.2` at `5b73cd0`; all three agree):

  | UI pin | EV19 net      | ESP32 | Used as                       |
  |--------|---------------|-------|-------------------------------|
  | PA2    | `UI_TX2_NET`  | IO18  | USART2 TX                     |
  | PA3    | `UI_RX2_NET`  | IO17  | USART2 RX                     |
  | PC3    | `NET_READY`   | IO8   | mailbox input (`NET_READY`)   |
  | PC2    | `UI_READY`    | IO9   | media-allowed output (`UI_READY`) |

  PC2 and PC3 each go through 1 kΩ (R49, R50). PA0 and PA1 (`UI_CTS2_NET`,
  `UI_RTS2_NET`, to ESP32 IO20 and IO19) are USART2's flow-control lines;
  the link runs without flow control and leaves them alone.
- **MoQ over HALO.** HALO replaces the LINK TLVs that carried the MoQ
  messages (`MoqSetupChannel` and the rest) on USART2. `MoqSetupChannel`
  became `ClearTrack`, `SetTrack` and `Publish` or `Subscribe`;
  `MoqGotObject` and `MoqGetObject` became `ObjectAvailable` and
  `RecvObj`, which NetLink sends itself; `CurrentTime` became a mail event
  (§5.3). USART2 moved from the byte-at-a-time interrupt driver to DMA
  (§2, §3).
- **Provisional numbers.** Error Codes (`halo::ErrorCode`, §8 item 2) and the
  500 ms timeout (§8 item 6) are placeholders, each defined in one place.
- **Net chip firmware** must run USART2 at 1 Mbaud and answer HALO instead
  of LINK TLVs; until it does, NetLink keeps pinging and reports the link
  down.
- **MGMT firmware and `ctl`** (in the `link` repo) must switch from LINK to
  HALO with this change, or the console and MgmtLink go quiet.

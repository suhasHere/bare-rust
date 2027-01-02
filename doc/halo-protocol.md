# HALO — Half-duplex Asynchronous Link for Objects

HALO is primarily a request/response link protocol, with the **UI chip** as the
requester and the **Net chip** as the responder. HALO also defines mailbox
semantics: the Net chip asynchronously notifies the UI chip when new messages
are waiting on the Net chip for the UI to consume.

Through these exchanges, the UI treats the Net chip as its
**MoQ relay and object store**: the UI publishes and subscribes to 
MoQ tracks, sends and receives objects, and reads and writes stored data. 
All of this goes through the Net chip, and the UI never talks to 
the network directly.

The name describes how the link behaves:

- **Half-duplex**: control flows one way. Every exchange is started by the
  UI, and the Net chip only answers, it never sends anything the UI did not
  ask for. Even asynchronous events are pulled by the UI with `FindMail`
  (§5). The UI can have several requests in flight (§3.8), but each data
  transfer is still triggered by the UI.
- **Asynchronous**: the Net chip signals pending data on the mailbox GPIO
  instead of sending unsolicited frames.
- **Objects**: the protocol payload corresponding to commands, 
  objects and alike.

---

## 1. Roles

| Direction      | Purpose                                                   |
|----------------|-----------------------------------------------------------|
| **UI → Net**   | Ping, Media ops (tracks, discovery, pub/sub, objects),    |
|                | config, storage, diagnostics                              |
| **Net → UI**   | Async events via the mailbox (§5): incoming objects,      |
|                | tracks discovered, subscription ended, Wi-Fi and relay    |
|                | status                                                    |

---

## 2. Hardware model

```
 ┌──────────┐   serial (requests / responses)   ┌──────────┐
 │          │ ────────────────────────────────▶ │          │
 │  UI chip │ ◀──────────────────────────────── │ Net chip │
 │          │                                   │ (relay + │
 │          │ ◀──── GPIO: mailbox flag ──────── │ storage) │
 │          │ ───── GPIO: media-allowed ──────▶ │          │
 └──────────┘                                   └──────────┘
```

- **The UI is the only initiator.** The UI sends requests and the Net chip
  responds to each one. The UI does not have to wait for a response before
  sending the next request (§3.8). The Net chip doesnot send requests to
  the UI.
- **Net → UI signaling uses a mailbox flag on a GPIO.** When the Net chip has
  something for the UI (for example an incoming object or a status change), it
  queues an event and holds the *mailbox* GPIO high. The UI then reads the
  events with `FindMail` (§5).
- **The UI raises a pin to allow media.** A UI-driven GPIO tells the Net chip
  that the UI is ready to accept media (flow control / gating).
- Transport: **serial** (UART) at **1,000,000 baud**, 8 data bits, no parity,
  1 stop bit (8N1). Both chips MUST use this rate; a mismatch shows up only
  as a stream of CRC failures. At 10 bits per byte that is 100,000 bytes per
  second in each direction, the figure the bandwidth numbers in §6 use.

---

## 3. Framing

HALO is a binary protocol. Every message on the serial link is carried in a
single frame.

### 3.1 Conventions

Frame and message layouts use the notation of RFC 9000, Section 1.3:

- `x (A)`: field x is A bits long.
- `x (A) = C`: field x is A bits long and has the fixed value C.
- `x (..)`: field x has a variable length, given by another field.
- `x (8 * L)`: field x is L bytes long.

All multi-byte integers are sent in network byte order (big-endian), most
significant byte first.

### 3.2 Frame format

```
HALO Frame {
  Sync Word (32) = 0x48414C4F,
  Version (8),
  Reserved (8),
  Type (16),
  Request ID (16),
  Length (16),
  Value (8 * Length),
  Checksum (32),
}
```

The fields are:

- **Sync Word:** Marks the start of a frame. The value 0x48414C4F is the ASCII
  string "HALO", which makes frames easy to spot in a hex dump.
- **Version:** The HALO protocol version the sender is using (§3.3). This
  document defines version 1.
- **Reserved:** Reserved for future use, such as flags. Senders MUST set it to
  0, and receivers MUST ignore it.
- **Type:** Identifies the message carried in Value (§3.4).
- **Request ID:** Matches a response to its request (§3.8). The UI sets it in
  each request, and the Net chip copies it into the response.
- **Length:** Length of the Value field in bytes. A Length of 0 means the
  message has no payload. The frame is 16 bytes longer than Length (4 Sync
  Word, 1 Version, 1 Reserved, 2 Type, 2 Request ID, 2 Length, 4 Checksum).
- **Value:** The message payload. Its layout depends on Type and is defined for
  each message in §4.
- **Checksum:** A CRC-32 computed over every field after the Sync Word
  (Version, Reserved, Type, Request ID, Length, and Value), in the order they
  are sent (§3.5). The Sync Word is not included.

**Maximum size.** Value is at most 1024 bytes in every message, request or
response, so a frame is at most 1040 bytes. A sender MUST NOT send a frame
with Length greater than 1024, and a receiver MUST discard one (§3.6). This
keeps receive buffers small and fixed on both chips. Length stays 16 bits
wide so a later version can raise the limit without changing the frame
layout.

### 3.3 Version

There is exactly one active version of HALO, and the UI and Net chips MUST use
the same one. This document defines version 1. Version 0 is reserved and MUST
NOT be sent.

A receiver MUST check Version only after the Checksum passes (§3.6), so a
corrupted byte is not mistaken for a version mismatch.

If the Version differs from the receiver's own version, the frame is an error:

- The Net chip MUST NOT process the request. It MUST send an `Error` response
  (§3.4) with Error Code `VersionMismatch`, using its own version in the
  frame's Version field.
- The UI MUST discard a response with a different version.
- Either chip SHOULD report the mismatch (for example in its logs). The fix is
  to update the firmware so both chips run the same version.

### 3.4 Type field

Type is a 16-bit value that identifies the message. Every message, request or
response, has its own Type value. 

Type 0xFFFF is reserved for `Error`. The Net chip sends a response with this
Type instead of the normal response when it cannot process a request:

```
Error Response {
  Request Type (16),
  Error Code (16),
  Reason (..),
}
```

Request Type is the Type of the failed request, and Error Code says why it
failed. Reason is optional UTF-8 text that fills the rest of Value and MAY be
empty. It is at most 1020 bytes, so the message fits in 1024 (§3.2).

This document names these Error Codes: `VersionMismatch` (§3.3),
`UnknownType` (the receiver does not know the request's Type, §4.7),
`Malformed` (a field is missing or out of range), `InvalidState` (the
request is valid but not allowed now, for example on a TID that is not
bound), `LimitReached` (the Net chip has no room for another one, §4.3.11)
and `Failed` (the request is valid but carrying it out failed, §9). Their
values are not assigned yet (§8).

Type values are assigned in §4.7.

### 3.5 Checksum

The Checksum is CRC-32/ISO-HDLC, the same CRC-32 used by Ethernet, zlib, and
PNG:

| Parameter     | Value      |
|---------------|------------|
| Width         | 32         |
| Polynomial    | 0x04C11DB7 |
| Initial value | 0xFFFFFFFF |
| Reflect in    | yes        |
| Reflect out   | yes        |
| Final XOR     | 0xFFFFFFFF |
| Check value   | 0xCBF43926 |

The check value is the CRC of the ASCII string "123456789". The Checksum field
is sent big-endian, like every other integer field.

These parameters are taken from the CRC-32/ISO-HDLC entry in Greg Cook's
[Catalogue of parametrised CRC algorithms][crc-catalogue]. The underlying
standards are ISO/IEC 13239 (HDLC) and [ITU-T V.42][v42], Section 8.1.1.6.2.
[RFC 1952, Section 8][rfc1952] has sample C code for the same CRC.

[crc-catalogue]: https://reveng.sourceforge.io/crc-catalogue/17plus.htm
[v42]: https://www.itu.int/rec/T-REC-V.42
[rfc1952]: https://www.rfc-editor.org/rfc/rfc1952#section-8

This algorithm is easy to implement on both chips:

- **Net chip (ESP32):** `esp_rom_crc32_le()` in ROM.
- **UI chip (STM32F405):** either the table-driven software CRC or the
  hardware CRC unit, see [Appendix A](#appendix-a-crc-32-code). The hardware
  unit uses the same polynomial but processes bits in the opposite order and
  has no final XOR, so on its own it computes a different CRC (CRC-32/MPEG-2).
  Reversing the bits of each input word and of the result with the Cortex-M4
  `RBIT` instruction makes it produce this CRC (§A.5).
- **Host tools:** Python `zlib.crc32()`, or the Rust `crc` crate with
  `CRC_32_ISO_HDLC`.

### 3.6 Receiving frames

A receiver MUST process the incoming byte stream as follows:

1. Scan for the 4-byte Sync Word.
2. Read Version, Reserved, Type, Request ID, and Length. If Length is larger
   than 1024 (§3.2), discard the frame and go back to step 1.
3. Read Value and Checksum.
4. Compute the CRC-32 over Version, Reserved, Type, Request ID, Length, and
   Value. If it does not match Checksum, discard the frame. Reference C++ and
   Rust code is in [Appendix A](#appendix-a-crc-32-code).
5. Check Version. If it differs from the receiver's version, handle it as in
   §3.3.
6. If the frame was discarded, resume scanning at the byte after the first
   byte of the discarded Sync Word, not after the whole frame. Value can
   contain the bytes 0x48414C4F, so a false sync is possible, and the real
   frame may start inside the discarded one.

A receiver SHOULD also discard a partial frame when no new byte arrives within
an inter-byte timeout, so a lost byte cannot stall the link. The timeout value
is not yet defined.

### 3.7 Example

A `Ping` request (Type 0x0001) with Request ID 1 and an empty payload:

```
48 41 4C 4F    Sync Word ("HALO")
01             Version    (1)
00             Reserved
00 01          Type       (Ping)
00 01          Request ID (1)
00 00          Length     (0)
               Value      (empty)
95 2A 9C 70    Checksum   (CRC-32 of 01 00 00 01 00 01 00 00)
```

The matching `Pong` response (Type 0x0002), echoing Request ID 1:

```
48 41 4C 4F    Sync Word ("HALO")
01             Version    (1)
00             Reserved
00 02          Type       (Pong)
00 01          Request ID (1)
00 00          Length     (0)
D2 8A E6 A0    Checksum   (CRC-32 of 01 00 00 02 00 01 00 00)
```

### 3.8 Multiple outstanding requests

The UI MAY send a request without waiting for the responses to earlier ones.
The Request ID ties each response to its request:

- The UI MUST give each outstanding request a different Request ID. A simple
  way is a 16-bit counter that increases by 1 for each request and wraps from
  0xFFFF to 0.
- The Net chip MUST send exactly one response for each request it receives,
  including `Error` responses, with the request's Request ID.
- The Net chip does not wait for the network before responding. Work that
  depends on the relay or Wi-Fi is reported later through the mailbox (§5),
  so every response comes back quickly.
- The UI MUST NOT have more than 8 requests outstanding at once, so the Net
  chip's receive buffer cannot overflow.

A request or response can be lost if its frame is corrupted, because the
receiver discards it (§3.6). The UI SHOULD therefore treat a request as lost
if no response arrives within a response timeout, and MAY send it again with
a new Request ID. Resending a `SendObj` can deliver the object twice; the
Group ID and Object ID let the receiving side detect the duplicate.

```
 UI chip                                    Net chip
    │  Subscribe   (id=10, TID=3)              │
    ├─────────────────────────────────────────▶│
    │  Publish     (id=11, TID=4)              │
    ├─────────────────────────────────────────▶│
    │  FindMail    (id=12)                     │
    ├─────────────────────────────────────────▶│
    │◀───────────────── SubscribeOk (id=10) ───┤
    │◀───────────────── PublishOk   (id=11) ───┤
    │◀───────────────── Mail        (id=12) ───┤
```

---

## 4. Messages

The UI sends each request and the Net chip replies with the matching response,
or with `Error` (§3.4) if it cannot process the request.

Each subsection below covers one category of messages and defines the Value
of every message in it, using the notation from §3.1. Some rules apply to all
of them:

- Fields appear in Value in the order listed, with no padding between them.
- A message with no fields has an empty Value (Length 0), shown as `{}`.
- A field marked `(..)` with no length prefix fills the rest of Value. Only
  the last field of a message can do this.
- A receiver MUST ignore bytes after the last field it knows. This lets a
  later revision append fields to a message without a new Version (§3.3).
- If Value is shorter than the fields require, the Net chip MUST respond with
  `Error`, and the UI MUST discard the response.
- Every message MUST fit in 1024 bytes of Value (§3.2). This caps the
  variable-length fields; each message gives its own limit where it matters.

### 4.1 Common structures

**TID.** A Track ID is a 16-bit alias for a full track name, so messages do
not have to repeat the name:

```
TID (16)
```

The UI assigns TIDs. It gives each unique full track name it learns about
(from configuration, or dynamically from a namespace subscription, §4.3.11)
the next value of a counter that starts at 1, and binds it with `SetTrack`
(§4.3.1). A TID can instead stand for every track under a namespace prefix,
bound with `SubscribeTracks` (§4.3.13).
A TID stays bound until the UI releases it with `ClearTrack` (§4.3.2) or
`Unpublish` (§4.3.7). TID 0 is reserved and means "no track".

**Bytes.** An opaque byte sequence with a length prefix. HALO does not
interpret the contents:

```
Bytes {
  Length (16),
  Value (8 * Length),
}
```

**String.** Text: a `Bytes` whose contents MUST be valid UTF-8. Strings are
not NUL-terminated.

**Track Namespace.** A MoQ track namespace, structured the same way as in
MoQT: one or more fields. MoQT treats every field as raw bytes, not text, so
they use `Bytes`:

```
Track Namespace {
  Namespace Field Count (8),
  Namespace Field (Bytes) ...,
}
```

Namespace Field repeats Namespace Field Count times.

**Full Track Name.** A MoQ track name: a namespace followed by the name,
which is raw bytes too:

```
Full Track Name {
  Track Namespace,
  Track Name (Bytes),
}
```

HALO fixes these limits:

- Namespace Field Count MUST be between 1 and 32.
- The encoded `Full Track Name`, including its length prefixes, MUST be at
  most 1018 bytes. That is what fits in a `TrackAvailable` mail event after
  the 6-byte Mail header (§5.2), so every name the UI can bind with
  `SetTrack` (2-byte TID, §4.3.1) can also be reported by the Net chip.
- A `Track Namespace` sent on its own, as the prefix of a namespace
  subscription (§4.3.11, §4.3.13), MUST fit in the message: at most 1024
  bytes, or 1022 with the TID of `SubscribeTracks`.

The Net chip MUST respond with `Error`, Error Code `Malformed`, to a request
that carries a `Track Namespace` or `Full Track Name` outside these limits,
and the UI MUST discard a mail event that carries one.

**Prefix.** A `Track Namespace` P is a prefix of a Full Track Name when the
name's namespace has at least as many fields as P, and its first fields are
byte for byte the fields of P. Matching is by whole fields: `"chat"` is a
prefix of `"chat", "room1"` but not of `"chatter"`.

The Net chip copies the fields and name into MoQT messages unchanged; only
the length encoding differs (HALO uses fixed 16-bit lengths, MoQT uses
variable-length integers). The exception is a namespace that starts with
`.local`: the Net chip serves that track itself and never sends it to the
relay (§6).

**Status.** One byte for a link that is either up or down:

| Value | Meaning |
|-------|---------|
| 0     | Down    |
| 1     | Up      |

### 4.2 Link messages (0x00xx)

| Request | Type   | Response | Type   | Purpose                    |
|---------|--------|----------|--------|----------------------------|
| `Ping`  | 0x0001 | `Pong`   | 0x0002 | Check the Net chip answers |

#### 4.2.1 Ping

Ping checks that the Net chip is running and that the serial
link works in both directions. The UI can send it at start-up, after a reset
of either chip, or periodically as a keep-alive. The Net chip answers
immediately and changes no state.

```
Ping {}

Pong {}
```

If no `Pong` arrives within a timeout, the UI SHOULD assume the Net chip or
the link is down.

### 4.3 Media messages (0x01xx)

These messages let the UI use the Net chip as its MoQ relay: name tracks,
discover them, subscribe and publish, and send and receive objects.

| Request       | Type   | Response        | Type   | Purpose                  |
|---------------|--------|-----------------|--------|--------------------------|
| `SetTrack`    | 0x0101 | `SetTrackOk`    | 0x0102 | Bind a TID to a track    |
| `ClearTrack`  | 0x0115 | `ClearTrackOk`  | 0x0116 | Release a TID            |
| `Subscribe`   | 0x0103 | `SubscribeOk`   | 0x0104 | Start receiving a track  |
| `Unsubscribe` | 0x0105 | `UnsubscribeOk` | 0x0106 | Stop receiving a track   |
| `Pause`       | 0x0107 | `PauseOk`       | 0x0108 | Hold delivery of a track |
| `Unpause`     | 0x0109 | `UnpauseOk`     | 0x010A | Resume delivery          |
| `Publish`     | 0x010B | `PublishOk`     | 0x010C | Start sending a track    |
| `Unpublish`   | 0x010D | `UnpublishOk`   | 0x010E | Stop sending, free TID   |
| `SendObj`     | 0x010F | `SendObjOk`     | 0x0110 | Send one object          |
| `FindMail`    | 0x0111 | `Mail`          | 0x0112 | Read the oldest event    |
| `RecvObj`     | 0x0113 | `Obj`           | 0x0114 | Fetch a received object  |

Tracks under a namespace prefix: learn their names (§4.3.11), or receive
their objects on one TID (§4.3.13).

| Request                | Type   | Response                 | Type   |
|------------------------|--------|--------------------------|--------|
| `SubscribeNamespace`   | 0x0117 | `SubscribeNamespaceOk`   | 0x0118 |
| `UnsubscribeNamespace` | 0x0119 | `UnsubscribeNamespaceOk` | 0x011A |
| `SubscribeTracks`      | 0x011B | `SubscribeTracksOk`      | 0x011C |

#### 4.3.1 SetTrack

SetTrack binds a TID to a full track name, so later messages can refer to the
track by its 2-byte TID. A TID can be bound to only one track at a time: if the
TID is already bound, the Net chip MUST respond with `Error` and keep the
existing binding. To reuse a TID, release it first with `ClearTrack` (§4.3.2).

```
SetTrack {
  TID (16),
  Full Track Name (..),
}

SetTrackOk {
  TID (16),
}
```

The Net chip responds with `Error` if TID is 0, is duplicate or the 
Full Track Name breaks the limits in §4.1.

#### 4.3.2 ClearTrack

ClearTrack releases a TID so it can be bound again with `SetTrack`.
If the track is still subscribed or published, the Net chip first ends the
subscription and the publication, as if the UI had sent `Unsubscribe` and
`Unpublish`. It then discards any objects for the TID that the UI has not
fetched, removes any mailbox events for the TID that have not been read, and
unbinds the TID.

```
ClearTrack {
  TID (16),
}

ClearTrackOk {
  TID (16),
}
```

After `ClearTrackOk`, nothing for the old track can arrive under that TID, so
the UI can bind it to a new track straight away. No further events 
are reported on the old track. The Net chip responds with `Error` 
if the TID is not bound.

#### 4.3.3 Subscribe

Subscribe starts receiving objects on a track. The Net chip sends a
MoQ SUBSCRIBE for the TID's track to the relay (or starts a local service,
§6). From then on, each object that arrives is queued for the UI and
announced with an `ObjectAvailable` mailbox event (§5).

```
Subscribe {
  TID (16),
}

SubscribeOk {
  TID (16),
}
```

`SubscribeOk` means the Net chip accepted the request. If the relay later
rejects or ends the subscription, the UI learns this from a
`SubscriptionEnded` event (§5.3). That includes the relay telling the Net
chip that the remote publisher stopped or ended the track. The Net chip
responds with `Error` if the TID is not bound. A `Subscribe` for a TID that
is already subscribed changes nothing and gets `SubscribeOk`.

#### 4.3.4 Unsubscribe

Unsubscribe stops receiving a track. The Net chip ends the MoQ
subscription and discards any objects for the TID that the UI has not
fetched. The TID stays bound, so the UI can `Subscribe` again later.

```
Unsubscribe {
  TID (16),
}

UnsubscribeOk {
  TID (16),
}
```

The Net chip responds with `Error` if the TID is not subscribed.

#### 4.3.5 Pause and Unpause

`Pause` stops delivering a subscribed track to the UI
without ending the subscription. The Net chip keeps the 
MoQ subscription open but drops incoming objects (after a 
preconfigured object caching timeout) for that TID 
and queues no `ObjectAvailable` events. `Unpause`
resumes delivery from the next object that arrives.

```
Pause {
  TID (16),
}

PauseOk {
  TID (16),
}

Unpause {
  TID (16),
}

UnpauseOk {
  TID (16),
}
```

Pausing a paused track, or unpausing one that is not paused, succeeds and
changes nothing. The Net chip responds with `Error` if the TID is not
subscribed.

#### 4.3.6 Publish

Publish announces that the UI will send objects on a track. The Net chip sends
a MoQ PUBLISH (or equivalent announcement) for the TID's track to the relay
and responds with `PublishOk` straight away, without waiting for the relay.

The relay's answer arrives later through the mailbox (§5.3):

- `PublishReady` when the relay accepts the track. Only then can the UI send
  objects with `SendObj`.
- `PublishEnded` with a Reason if the relay rejects the track, the relay is
  not connected, or no reply arrives within the publish timeout.

For a local track (§6) there is no relay, so the Net chip queues
`PublishReady` immediately.

```
Publish {
  TID (16),
}

PublishOk {
  TID (16),
}
```

`PublishOk` means the Net chip accepted the request and sent it to the relay.
The Net chip responds with `Error` if the TID is not bound or is already
published.

#### 4.3.7 Unpublish

Unpublish stops publishing a track and releases its TID. The Net chip tells
the relay the track is done, then clears the TID exactly as `ClearTrack`
does (§4.3.2): it ends any subscription on the TID, discards objects and
removes unread mailbox events for it, and unbinds it.

```
Unpublish {
  TID (16),
}

UnpublishOk {
  TID (16),
}
```

After `UnpublishOk` the TID is free, so the UI can bind it to a new track
with `SetTrack` straight away. To publish the same track again, the UI sends
`SetTrack` and then `Publish`. The Net chip responds with `Error` if the TID
is not published.

#### 4.3.8 SendObj

**What it does:** sends one object on a published track. The Net chip
forwards it to the relay as a MoQ object.

```
SendObj {
  TID (16),
  Group ID (64),
  Object ID (64),
  Object Data (..),
}

SendObjOk {
  TID (16),
}
```

- **Group ID, Object ID:** the MoQ object location. The UI chooses them; for
  example, it can start a new group at each talk spurt and count objects
  within the group from 0.
- **Object Data:** the payload, such as one encoded audio frame. At most 1006
  bytes: 1024 minus 18 bytes for TID, Group ID, and Object ID (§3.2).

`SendObjOk` means the Net chip accepted the object, not that the relay
received it. The Net chip responds with `Error` if the TID is not published
or has not yet received `PublishReady`.

#### 4.3.9 FindMail

**What it does:** reads and removes the oldest event from the mailbox. The UI
sends it when the mailbox GPIO is high. The `Mail` response and the mailbox
rules are defined in §5.

```
FindMail {}
```

#### 4.3.10 RecvObj

**What it does:** fetches the oldest received object for a track, after an
`ObjectAvailable` event (§5.3). The Net chip returns the object and removes
it from its queue.

```
RecvObj {
  TID (16),
}

Obj {
  TID (16),
  Group ID (64),
  Object ID (64),
  Object Data (..),
}
```

The fields of `Obj` have the same meaning as in `SendObj`, and Object Data is
likewise at most 1006 bytes. The Net chip responds with `Error` if no object
is waiting for the TID.

Typical receive flow:

```
Net:  queue ObjectAvailable for TID 3, mailbox GPIO goes high
UI:   FindMail            → Mail [Pending=0, ObjectAvailable, TID=3]
Net:  mailbox empty, mailbox GPIO goes low
UI:   RecvObj TID=3       → Obj [TID=3, Group, Object, <object bytes>]
```

#### 4.3.11 SubscribeNamespace

**What it does:** asks the Net chip to discover the tracks whose names start
with a namespace prefix (§4.1), such as every participant's track in a chat
room. The Net chip sends a MoQ SUBSCRIBE_NAMESPACE for the prefix to the
relay and responds with `SubscribeNamespaceOk` straight away, without
waiting for the relay.

```
SubscribeNamespace {
  Track Namespace (..),
}

SubscribeNamespaceOk {}
```

Track Namespace is the prefix. From then on, the Net chip reports each track
the relay announces under the prefix with a `TrackAvailable` mailbox event
(§5.3), which carries the track's Full Track Name. Nothing is subscribed
yet: the UI picks the tracks it wants and, for each, binds a free TID with
`SetTrack` and sends `Subscribe`, as for a track it knows from
configuration (§4.1).

- **Once per subscription.** The Net chip reports each track once per
  namespace subscription, including the tracks the relay had already
  announced when the subscription started. A track that ends and is later
  announced again is reported again.
- **Not the UI's own.** The Net chip does not report a track that the UI
  publishes through it (§4.3.6).
- **Repeating it.** A `SubscribeNamespace` for a prefix that is already
  subscribed succeeds, keeps the subscription, and makes the Net chip
  report every track it knows under the prefix again. The UI can use this
  to rebuild its list of tracks.
- **Duplicates.** The UI can get the same name more than once: after it
  repeats a `SubscribeNamespace`, after the relay connection comes back, or
  when two of its prefixes overlap. The UI MUST ignore a reported name that
  it already has bound to a TID.
- **Relay connection.** The Net chip keeps namespace subscriptions while
  the relay connection is down, and subscribes again when it comes back,
  reporting the tracks the relay announces. A reset of the Net chip loses
  them, so the UI SHOULD send its namespace subscriptions again when the
  link comes back after a ping timeout (§4.2.1).
- **Full mailbox.** A `TrackAvailable` event is never dropped. If the
  mailbox has no room, the Net chip keeps the track as not yet reported and
  queues the event once there is room, in the order the tracks were
  announced. It already keeps the names it has reported, to report each
  once.
- **TIDs stay with the UI.** The Net chip binds no TID for a discovered
  track. `Subscribe` and every other request on a TID still need a
  `SetTrack` first, and the Net chip responds with `Error` to `Subscribe`
  or `Publish` on a TID that is not bound (§4.3.3, §4.3.6).

The Net chip responds with `Error`:

- Error Code `Malformed` if Track Namespace breaks the limits in §4.1.
- Error Code `LimitReached` if it already has as many namespace
  subscriptions as it supports. A Net chip MUST support at least 4.
- Error Code `InvalidState` if the prefix starts with `.local`. Local
  tracks (§6) are named by the UI, so there is nothing to discover.

If the relay refuses the namespace subscription, no tracks are reported for
it (§8).

#### 4.3.12 UnsubscribeNamespace

**What it does:** stops discovering tracks under a prefix. The Net chip
ends the MoQ namespace subscription and removes the unread `TrackAvailable`
events it queued for it. TIDs the UI already bound to tracks it discovered,
and subscriptions on them, are not affected.

```
UnsubscribeNamespace {
  Track Namespace (..),
}

UnsubscribeNamespaceOk {}
```

Track Namespace MUST equal, field for field, the prefix of a
`SubscribeNamespace`. The Net chip responds with `Error`, Error Code
`InvalidState`, if no namespace subscription has that prefix.

#### 4.3.13 SubscribeTracks

**What it does:** binds a TID to a namespace prefix (§4.1) and receives the
objects of every track under it on that TID, such as the roster track of
every participant in a chat room. The Net chip subscribes to each track the
relay announces under the prefix (MoQ SUBSCRIBE_NAMESPACE, then a
subscription per track), and queues each object that arrives on any of them
for the TID, announced with `ObjectAvailable` (§5.3). It responds with
`SubscribeTracksOk` straight away, without waiting for the relay.

```
SubscribeTracks {
  TID (16),
  Track Namespace (..),
}

SubscribeTracksOk {
  TID (16),
}
```

Use it when the objects say who sent them, as `Obj` carries only the TID:
the UI cannot tell which track under the prefix an object came from. Where
the sender matters and the payload does not say, use `SubscribeNamespace`
and a TID per track instead. One TID also means one channel however many
tracks there are, which suits a small UI.

- **Binding.** Like `SetTrack`, it needs a TID that is not bound, and the
  TID stays bound to the prefix until `ClearTrack` (§4.3.2), which ends
  every subscription under it. The Net chip does not bind a TID of its own
  to any of the tracks.
- **Not the UI's own.** The Net chip does not subscribe to a track that the
  UI publishes through it (§4.3.6), so the UI does not get its own objects.
- **Order.** Objects from one track are queued in the order they arrive.
  Objects from different tracks can be interleaved in any order.
- **Tracks that end.** A track under the prefix that ends does not end the
  TID, and no `SubscriptionEnded` is queued for it. A track announced again
  later is subscribed again.
- **Relay connection.** As for `SubscribeNamespace`, the Net chip keeps the
  prefix while the relay connection is down and subscribes again when it
  comes back. A reset of the Net chip loses it, so the UI sends
  `SubscribeTracks` again, after `ClearTrack`, when the link comes back after
  a ping timeout (§4.2.1).
- **Other requests.** `Unsubscribe`, `Pause` and `Unpause` act on all the
  tracks under the prefix, and after `Unsubscribe` or a `SubscriptionEnded`
  for the TID, `Subscribe` starts them all again. `Publish` and `SendObj`
  get `Error`, Error Code `InvalidState`.

The Net chip responds with `Error`:

- Error Code `InvalidState` if TID is 0 or is already bound, or if the prefix
  starts with `.local` (§6).
- Error Code `Malformed` if Track Namespace breaks the limits in §4.1.
- Error Code `LimitReached` if it has no room for another prefix. These
  count towards the namespace subscriptions of §4.3.11, of which a Net chip
  MUST support at least 4.

If the relay refuses the namespace subscription, no objects arrive (§8).

#### 4.3.14 Example: a chat room

The UI publishes its own track on TID 1, then discovers the other
participants under the room's prefix and subscribes to each with the next
free TID. Responses are shown only where they matter:

```
 UI chip                                          Net chip
    │ SetTrack TID=1 (room…, "me") / Publish TID=1   │
    ├───────────────────────────────────────────────▶│
    │◀──────────────── Mail [PublishReady, TID=1] ───┤ relay accepted
    │ SendObj TID=1 (my text)                        │
    ├───────────────────────────────────────────────▶│
    │ SubscribeNamespace (room prefix)               │
    ├───────────────────────────────────────────────▶│
    │◀──────────────────────── SubscribeNamespaceOk ─┤ SUBSCRIBE_NAMESPACE
    │◀ ─ ─ ─ ─ ─ ─ ─ ─ ─ mailbox GPIO high ─ ─ ─ ─ ─ ─┤ relay announces
    │ FindMail                                       │ "alice"
    ├───────────────────────────────────────────────▶│
    │◀──── Mail [TrackAvailable, TID=0, room…alice] ─┤
    │ SetTrack TID=2 (room…, "alice")                │ TID 2 is the
    ├───────────────────────────────────────────────▶│ UI's choice
    │◀───────────────────────────── SetTrackOk TID=2 ┤
    │ Subscribe TID=2                                │
    ├───────────────────────────────────────────────▶│
    │◀──────────────────────────── SubscribeOk TID=2 ┤
    │◀ ─ ─ ─ ─ ─ ─ ─ ─ ─ mailbox GPIO high ─ ─ ─ ─ ─ ─┤ alice sends
    │ FindMail                                       │
    ├───────────────────────────────────────────────▶│
    │◀────────────── Mail [ObjectAvailable, TID=2] ──┤
    │ RecvObj TID=2                                  │
    ├───────────────────────────────────────────────▶│
    │◀────────────────── Obj [TID=2, alice's text] ──┤ the UI knows it
    │                                                │ is from alice
    │◀ ─ ─ ─ ─ ─ ─ ─ ─ ─ mailbox GPIO high ─ ─ ─ ─ ─ ─┤ alice leaves
    │ FindMail                                       │
    ├───────────────────────────────────────────────▶│
    │◀── Mail [SubscriptionEnded, TID=2, TrackEnded] ┤
    │ ClearTrack TID=2                               │
    ├───────────────────────────────────────────────▶│
    │◀─────────────────────────── ClearTrackOk TID=2 ┤ TID 2 is free
```

A second `TrackAvailable` for "alice" while TID 2 is bound, for example
after the relay connection comes back, is ignored. Once TID 2 is cleared,
the UI can bind it to the next track it discovers.

### 4.4 Status messages (0x02xx)

These messages read the Net chip's state. None of them change anything,
except that `GetLogs` removes the log text it returns.

| Request            | Type   | Response        | Type   | Purpose          |
|--------------------|--------|-----------------|--------|------------------|
| `GetWifiStatus`    | 0x0201 | `WifiStatus`    | 0x0202 | Wi-Fi link state |
| `GetMoqRelayStats` | 0x0203 | `MoqRelayStats` | 0x0204 | Relay counters   |
| `GetLogs`          | 0x0205 | `Logs`          | 0x0206 | Read log text    |
| `GetMetrics`       | 0x0207 | `Metrics`       | 0x0208 | Read metrics     |

#### 4.4.1 GetWifiStatus

**What it does:** reports whether the Net chip is connected to Wi-Fi, to
which network, and how strong the signal is. The UI can use it for a status
icon.

```
GetWifiStatus {}

WifiStatus {
  Status (8),
  RSSI (8),
  SSID (String),
}
```

- **Status:** Up or Down (§4.1).
- **RSSI:** Signal strength in dBm, as a signed 8-bit integer. 0 when Down.
- **SSID:** The network the Net chip is connected to, or empty when Down.

#### 4.4.2 GetMoqRelayStats

**What it does:** reports whether the relay connection is up, and counters
since it was established. Useful for a diagnostics screen.

```
GetMoqRelayStats {}

MoqRelayStats {
  Status (8),
  Uptime (32),
  Objects Sent (32),
  Objects Received (32),
  Objects Dropped (32),
}
```

- **Status:** Up or Down (§4.1).
- **Uptime:** Seconds since the relay connection came up, or 0 when Down.
- **Objects Sent / Received:** Objects sent to and received from the relay.
- **Objects Dropped:** Received objects discarded because the UI did not
  fetch them in time.

#### 4.4.3 GetLogs

**What it does:** reads the Net chip's buffered log messages at or above a
level, so the UI can show or store them. The Net chip removes the text it
returns from its buffer.

```
GetLogs {
  Log Level (8),
}

Logs {
  More (8),
  Log Text (..),
}
```

| Log Level | Value |
|-----------|-------|
| Error     | 0     |
| Warn      | 1     |
| Info      | 2     |
| Debug     | 3     |
| Trace     | 4     |

Log Text is UTF-8 and fills the rest of Value, at most 1023 bytes per
response. More is 1 if more text is waiting, and the UI SHOULD send `GetLogs`
again until More is 0.

#### 4.4.4 GetMetrics

**What it does:** reads a list of numeric metrics, such as buffer levels or
error counts, for diagnostics.

```
GetMetrics {}

Metrics {
  Metric Count (8),
  Metric ...,
}

Metric {
  Metric ID (16),
  Metric Value (32),
}
```

Metric repeats Metric Count times. Each Metric is 6 bytes, so one response
carries at most 170 metrics (§3.2). Metric ID values have not been assigned
yet (§8).

### 4.5 Config messages (0x03xx)

These messages change and read settings stored on the Net chip. Settings
survive a reset.

| Request          | Type   | Response           | Type   | Purpose            |
|------------------|--------|--------------------|--------|--------------------|
| `SetWifiConfig`  | 0x0301 | `SetWifiConfigOk`  | 0x0302 | Set Wi-Fi network  |
| `GetWifiConfig`  | 0x0303 | `WifiConfig`       | 0x0304 | Read Wi-Fi network |
| `SetRelayConfig` | 0x0305 | `SetRelayConfigOk` | 0x0306 | Set relay URL      |
| `GetRelayConfig` | 0x0307 | `RelayConfig`      | 0x0308 | Read relay URL     |
| `SetStoreData`   | 0x0309 | `SetStoreDataOk`   | 0x030A | Store a value      |
| `GetStoreData`   | 0x030B | `StoreData`        | 0x030C | Read stored value  |

#### 4.5.1 SetWifiConfig and GetWifiConfig

**What they do:** `SetWifiConfig` saves the Wi-Fi network the Net chip joins
and makes it reconnect with the new settings. `GetWifiConfig` reads back the
saved network name. The password can be set but is never returned.

```
SetWifiConfig {
  SSID (String),
  Password (String),
}

SetWifiConfigOk {}

GetWifiConfig {}

WifiConfig {
  SSID (String),
}
```

`SetWifiConfigOk` means the settings were saved, not that the connection
succeeded. The UI learns the result from a `WifiStatus` event (§5.3).

#### 4.5.2 SetRelayConfig and GetRelayConfig

**What they do:** `SetRelayConfig` saves the MoQ relay URL, for example
`moqt://relay.example.com:4433`, and makes the Net chip reconnect to it.
`GetRelayConfig` reads it back.

```
SetRelayConfig {
  Relay URL (String),
}

SetRelayConfigOk {}

GetRelayConfig {}

RelayConfig {
  Relay URL (String),
}
```

As with Wi-Fi, the UI learns whether the connection succeeded from a
`RelayStatus` event (§5.3).

#### 4.5.3 SetStoreData and GetStoreData

**What they do:** give the UI a small key-value store on the Net chip, for
settings the UI wants to keep across resets, such as the user name or
volume. `SetStoreData` saves Data under Key, replacing any old value; an
empty Data deletes the key. `GetStoreData` reads a value back.

```
SetStoreData {
  Key (String),
  Data (..),
}

SetStoreDataOk {}

GetStoreData {
  Key (String),
}

StoreData {
  Data (..),
}
```

`GetStoreData` for a key that does not exist gets an `Error` response.

Because every message fits in 1024 bytes (§3.2), a stored value is at most
1024 bytes, and in `SetStoreData` the Key (with its 2-byte length) and Data
together are at most 1024 bytes.

### 4.6 Test messages (0x04xx)

These messages are for factory and development testing.

| Request       | Type   | Response        | Type   | Purpose                 |
|---------------|--------|-----------------|--------|-------------------------|
| `SetTestMode` | 0x0401 | `SetTestModeOk` | 0x0402 | Enter or leave a mode   |
| `GetTestMode` | 0x0403 | `TestMode`      | 0x0404 | Read the current mode   |
| `InjectEvent` | 0x0405 | `InjectEventOk` | 0x0406 | Simulate a link event   |

#### 4.6.1 SetTestMode and GetTestMode

**What they do:** `SetTestMode` puts the Net chip into a test mode or back to
normal. `GetTestMode` reads the current mode.

```
SetTestMode {
  Mode (8),
  Confirm (32),
}

SetTestModeOk {}

GetTestMode {}

TestMode {
  Mode (8),
}
```

| Mode       | Value | Meaning                                  |
|------------|-------|------------------------------------------|
| `Normal`   | 0     | No test mode                             |
| `Blaster`  | 1     | Send test traffic continuously           |
| `BurnJtag` | 2     | Permanently disable JTAG on the Net chip |

`BurnJtag` cannot be undone, so it is only accepted with Confirm set to
0x4A544147 (ASCII "JTAG"). For any other mode, Confirm MUST be 0. The Net chip
MUST respond with `Error` and do nothing if Confirm is wrong.

#### 4.6.2 InjectEvent

**What it does:** makes the Net chip behave as if a link event happened, so
the UI's reaction can be tested without unplugging anything. The Net chip
acts on the event as if it were real, including queuing the same mailbox
events (§5.3).

```
InjectEvent {
  Event (8),
}

InjectEventOk {}
```

| Event       | Value | Effect                                   |
|-------------|-------|------------------------------------------|
| `WifiDown`  | 0     | Act as if Wi-Fi disconnected             |
| `WifiUp`    | 1     | Act as if Wi-Fi reconnected              |
| `RelayDown` | 2     | Act as if the relay connection was lost  |
| `RelayUp`   | 3     | Act as if the relay connection came back |

### 4.7 Type values

Types are grouped by category. The high byte is the category and the low byte
numbers the messages in it. Each request has an odd Type, and its response
has the next even Type, so the pair is easy to recognise in a capture.

Requests that only need an acknowledgement still get their own response Type
(for example `SubscribeOk`), so every frame can be identified from its Type
alone.

A receiver MUST respond to a request whose Type it does not know with
`Error`, Error Code `UnknownType`, so a newer sender can tell an unsupported
request from a lost one.

| Category | Range         | Section |
|----------|---------------|---------|
| Link     | 0x0001–0x00FF | §4.2    |
| MoQ      | 0x0100–0x01FF | §4.3    |
| Status   | 0x0200–0x02FF | §4.4    |
| Config   | 0x0300–0x03FF | §4.5    |
| Test     | 0x0400–0x04FF | §4.6    |
| MGMT     | 0x0500–0x05FF | §9      |

| Request                | Type   | Response                 | Type   |
|------------------------|--------|--------------------------|--------|
| `Ping`                 | 0x0001 | `Pong`                   | 0x0002 |
| `SetTrack`             | 0x0101 | `SetTrackOk`             | 0x0102 |
| `Subscribe`            | 0x0103 | `SubscribeOk`            | 0x0104 |
| `Unsubscribe`          | 0x0105 | `UnsubscribeOk`          | 0x0106 |
| `Pause`                | 0x0107 | `PauseOk`                | 0x0108 |
| `Unpause`              | 0x0109 | `UnpauseOk`              | 0x010A |
| `Publish`              | 0x010B | `PublishOk`              | 0x010C |
| `Unpublish`            | 0x010D | `UnpublishOk`            | 0x010E |
| `SendObj`              | 0x010F | `SendObjOk`              | 0x0110 |
| `FindMail`             | 0x0111 | `Mail`                   | 0x0112 |
| `RecvObj`              | 0x0113 | `Obj`                    | 0x0114 |
| `ClearTrack`           | 0x0115 | `ClearTrackOk`           | 0x0116 |
| `SubscribeNamespace`   | 0x0117 | `SubscribeNamespaceOk`   | 0x0118 |
| `UnsubscribeNamespace` | 0x0119 | `UnsubscribeNamespaceOk` | 0x011A |
| `SubscribeTracks`      | 0x011B | `SubscribeTracksOk`      | 0x011C |
| `GetWifiStatus`        | 0x0201 | `WifiStatus`             | 0x0202 |
| `GetMoqRelayStats`     | 0x0203 | `MoqRelayStats`          | 0x0204 |
| `GetLogs`              | 0x0205 | `Logs`                   | 0x0206 |
| `GetMetrics`           | 0x0207 | `Metrics`                | 0x0208 |
| `SetWifiConfig`        | 0x0301 | `SetWifiConfigOk`        | 0x0302 |
| `GetWifiConfig`        | 0x0303 | `WifiConfig`             | 0x0304 |
| `SetRelayConfig`       | 0x0305 | `SetRelayConfigOk`       | 0x0306 |
| `GetRelayConfig`       | 0x0307 | `RelayConfig`            | 0x0308 |
| `SetStoreData`         | 0x0309 | `SetStoreDataOk`         | 0x030A |
| `GetStoreData`         | 0x030B | `StoreData`              | 0x030C |
| `SetTestMode`          | 0x0401 | `SetTestModeOk`          | 0x0402 |
| `GetTestMode`          | 0x0403 | `TestMode`               | 0x0404 |
| `InjectEvent`          | 0x0405 | `InjectEventOk`          | 0x0406 |

Reserved values:

| Type          | Use                                      |
|---------------|------------------------------------------|
| 0x0000        | Reserved, MUST NOT be sent               |
| 0x0600–0xFEFF | Unassigned, for future categories        |
| 0xFF00–0xFFFE | Reserved for experiments and debugging   |
| 0xFFFF        | `Error` (§3.4)                           |

---

## 5. Mailbox (Net → UI events)

The Net chip never sends a request, so it uses the mailbox to tell the UI
about things the UI did not ask for, such as an incoming object or a
subscription that ended. The UI collects these events with the normal
`FindMail` request, which keeps HALO strictly request/response.

### 5.1 Rules

- **Queue.** The Net chip keeps events in a first-in, first-out queue and MUST
  deliver them in the order they occurred.
- **Level-triggered GPIO.** The Net chip MUST hold the mailbox GPIO high while
  the queue has at least one event and MUST drive it low when the queue is
  empty. A level, unlike an edge, cannot be missed while the UI is busy.
- **Read removes.** Each `FindMail` returns the oldest event and removes it
  from the queue. The UI does not acknowledge events, and an event is never
  delivered twice.
- **Draining.** While the GPIO is high, the UI SHOULD keep sending `FindMail`
  until `Pending` is 0.
- **Empty mailbox.** If the queue is empty, the Net chip MUST respond with
  Event `None`. This is not an error.

### 5.2 Mail format

`Mail` (Type 0x0112) is the response to `FindMail`:

```
Mail {
  Pending (16),
  Event (16),
  TID (16),
  Event Data (..),
}
```

- **Pending:** Number of events still in the queue after this one.
- **Event:** The kind of event (§5.3).
- **TID:** The track the event is about, or 0 if it is not about a track.
- **Event Data:** Extra data for the event, filling the rest of Value. Its
  layout depends on Event, and it is empty for most events.

### 5.3 Events

| Event               | Value  | TID   | Event Data                  |
|---------------------|--------|-------|-----------------------------|
| `None`              | 0x0000 | 0     | —                           |
| `ObjectAvailable`   | 0x0001 | track | —                           |
| `SubscriptionEnded` | 0x0002 | track | `SubscriptionEnded` (below) |
| `WifiStatus`        | 0x0003 | 0     | Status (8)                  |
| `RelayStatus`       | 0x0004 | 0     | Status (8)                  |
| `PublishReady`      | 0x0005 | track | —                           |
| `PublishEnded`      | 0x0006 | track | `PublishEnded` (below)      |
| `CurrentTime`       | 0x0007 | 0     | Unix Time (64)              |
| `TrackAvailable`    | 0x0008 | 0     | Full Track Name (§4.1)      |

Values 0x0009–0xFFFF are unassigned. A new event kind can be added without
changing the protocol Version, because the UI ignores events it does not know.

**ObjectAvailable.** An object has arrived on a subscribed track, or on a
track under a prefix bound with `SubscribeTracks` (§4.3.13). The event
only announces it; the UI fetches the object with `RecvObj` (§4.3). Objects
are fetched separately because they can be large, while `Mail` stays small.

**SubscriptionEnded.** A subscription has ended without the UI asking. The
Net chip sends it whenever the relay tells it a subscription is over: for
example the remote publisher stopped or finished the track (`TrackEnded`),
or the relay closed the subscription:

```
SubscriptionEnded Event Data {
  Reason (16),
}
```

These Reason values are shared by `SubscriptionEnded` and `PublishEnded`:

| Reason           | Value  | Meaning                                    |
|------------------|--------|--------------------------------------------|
| `TrackEnded`     | 0x0000 | The publisher ended the track              |
| `Unauthorized`   | 0x0001 | The relay refused the track                |
| `NotFound`       | 0x0002 | The track does not exist                   |
| `RelayGoingAway` | 0x0003 | The relay is shutting down                 |
| `RelayLost`      | 0x0004 | The Net chip lost its relay connection     |
| `Expired`        | 0x0005 | Timed out, or no reply from the relay      |
| `InternalError`  | 0xFFFF | Any other failure                          |

After `SubscriptionEnded`:

- The TID is no longer subscribed. Its `SetTrack` binding stays, so the UI MAY
  send `Subscribe` again for the same TID.
- Every `ObjectAvailable` for that TID is queued before the `SubscriptionEnded`,
  so the UI sees all objects first. Those objects MUST stay available to
  `RecvObj` until the UI reads them.
- The UI does not need to send `Unsubscribe`.

**PublishReady.** The relay accepted a publication started with `Publish`
(§4.3.6). The UI can now send objects on the TID with `SendObj`.

**PublishEnded.** A publication was rejected, or ended without the UI asking:

```
PublishEnded Event Data {
  Reason (16),
}
```

Reason uses the same values as `SubscriptionEnded`. After `PublishEnded` the
TID is no longer published; its binding stays, so the UI MAY send `Publish`
again. `SendObj` on the TID gets `Error` until a new `PublishReady`.

**TrackAvailable.** The relay announced a track under a prefix the UI
subscribed to with `SubscribeNamespace` (§4.3.11):

```
TrackAvailable Event Data {
  Full Track Name (..),
}
```

The event carries the track's name, not a TID, and its TID field is 0,
because TIDs belong to the UI (§4.1). The Net chip does not know which TIDs
the UI has free, and the UI may not want the track at all, for example when
it has no room for another subscription. The UI decides, and binds a TID
with `SetTrack` only for the tracks it subscribes to. The name always fits,
as a Full Track Name is at most 1018 bytes (§4.1). The rules for reporting
tracks, including duplicates and a full mailbox, are in §4.3.11.

**WifiStatus** and **RelayStatus.** The Wi-Fi link or the relay connection
went up or down. Status is 1 for up and 0 for down.

**CurrentTime.** The real time, as milliseconds since 1970-01-01 00:00 UTC.
The Net chip queues it each time it gets the time from a time server, and
about once a minute after that, so the UI can keep a clock without one of
its own. The UI counts on from the last value between events.

The whiteboard also listed ping and MoQ stats as Net → UI notifications. In
HALO these are UI requests instead (`Ping`, `GetMoqRelayStats`), because the
UI can ask for them whenever it needs them.

### 5.4 Example

A subscription on TID 3 receives one more object and then ends:

```
Net:  queue ObjectAvailable (TID 3), mailbox GPIO goes high
Net:  queue SubscriptionEnded (TID 3, TrackEnded)
UI:   FindMail   → Mail [Pending=1, ObjectAvailable, TID=3]
UI:   FindMail   → Mail [Pending=0, SubscriptionEnded, TID=3, Reason=TrackEnded]
Net:  mailbox empty, mailbox GPIO goes low
UI:   RecvObj 3  → <object bytes>
UI:   (TID 3 is no longer subscribed; send Subscribe again if wanted)
```

---

## 6. Local tracks (`.local`)

A **local track** is a track that the Net chip serves itself instead of sending
it over MoQ. Local tracks let the UI exercise its whole media path (`SetTrack`,
`Subscribe`, mailbox, `RecvObj`, playback) with synthetic media, with no relay,
no Wi-Fi, and no second device.

The UI uses exactly the same messages for local and relay tracks. Only the
track name differs, so a test runs the same UI code as a real call.

```
                   ┌───────────────────── Net chip ─────────────────┐
                   │                                                │
 ┌─────────┐ HALO  │  ┌──────────┐  namespace[0]  ┌────────────┐    │
 │         │ ────▶ │  │  track   │ ──── other ──▶ │ MoQ client │ ───┼─▶ relay
 │ UI chip │       │  │  router  │                └────────────┘    │
 │         │ ◀──── │  └──────────┘                                  │
 └─────────┘       │       │ ".local"                               │
                   │       ▼                                        │
                   │  ┌──────────────────────────────────────────┐  │
                   │  │ local services                           │  │
                   │  │   tone      sine-wave audio generator    │  │
                   │  │   pattern   numbered test objects        │  │
                   │  │   loopback  echoes published objects     │  │
                   │  └──────────────────────────────────────────┘  │
                   └────────────────────────────────────────────────┘
```

### 6.1 Naming

A local track's Full Track Name (§4.1) is:

```
Namespace:  ".local", <service>
Track Name: <param>=<value>;<param>=<value>;...
```

- **Namespace field 0** is the 6 bytes `.local`. This is what makes the track
  local.
- **Namespace field 1** names the service, such as `tone` (§6.3).
- **Track Name** holds the service's parameters as ASCII `key=value` pairs
  separated by `;`. Keys are lowercase, values are unsigned decimal integers
  unless the service says otherwise, and there are no spaces. Pairs can be in
  any order. A missing parameter takes its default, and an empty Track Name
  means "all defaults".

The parameters go in the Track Name, not in extra namespace fields, so a
parameter can be left out or reordered without breaking anything. Each
different set of parameters is a different track, with its own TID.

Example: a 1 kHz tone at 8 kHz, 100 objects per second, for 10 seconds:

```
Namespace:  ".local", "tone"
Track Name: "rate=8000;freq=1000;pps=100;dur=10"
```

Encoded as a `Full Track Name`, this is 51 bytes:

```
02                         Namespace Field Count (2)
00 06 2E 6C 6F 63 61 6C    Namespace Field ".local"
00 04 74 6F 6E 65          Namespace Field "tone"
00 22 72 61 74 65 3D ...   Track Name (34 bytes) "rate=8000;..."
```

### 6.2 Rules

- The Net chip MUST treat a track as local when its first namespace field is
  exactly `.local`. It MUST NOT send any MoQ message or object for a local
  track to the relay.
- Local tracks MUST work when Wi-Fi and the relay are down.
- If the service is unknown, a parameter key is unknown or repeated, or a value
  is out of range, the Net chip MUST respond to `Subscribe` or `Publish` with
  `Error`.
- Each service says whether it supports `Subscribe`, `Publish`, or both. Any
  other request gets `Error`.
- Objects from a local track are delivered exactly like relay objects: an
  `ObjectAvailable` event in the mailbox (§5), then `RecvObj` (§4.3). They
  obey the media-allowed GPIO (§2), and objects the UI does not fetch in time
  are dropped and counted the same way.
- When a local track finishes on its own (for example its duration runs out),
  the Net chip queues `SubscriptionEnded` with Reason `TrackEnded` (§5.3).
- `Unsubscribe` stops a local track immediately.

### 6.3 Services

#### 6.3.1 `tone`: audio generator

Generates a sine wave as audio objects. Supports `Subscribe` only.

| Param   | Default | Range        | Meaning                                |
|---------|---------|--------------|----------------------------------------|
| `codec` | `pcm16` | `pcm16`      | Sample format (a text value)           |
| `rate`  | 16000   | 8000–48000   | Sample rate in Hz                      |
| `freq`  | 1000    | 1–(rate/2)   | Tone frequency in Hz                   |
| `level` | 50      | 0–100        | Amplitude, percent of full scale       |
| `pps`   | 50      | 1–1000       | Objects (packets) per second           |
| `dur`   | 0       | 0–86400      | Duration in seconds, 0 = no limit      |

`rate` MUST be a multiple of `pps`, so every object holds a whole number of
samples (rate / pps), and rate / pps MUST be at most 503, so an object fits
in the 1006-byte Object Data limit (§4.3.8). Otherwise the Net chip responds
with `Error`.

Each object holds rate / pps mono samples, as signed 16-bit little-endian
PCM. The defaults give 20 ms objects of 320 samples (640 bytes), the usual
framing for voice. Group ID is 0 and Object ID counts up from 0. The Net
chip emits objects in real time, one every 1 / pps seconds, so the UI can
also check timing.

Audio is large compared with the UART, so check the rate fits the link. Each
object costs the Net → UI direction a `Mail` frame (22 bytes) and an `Obj`
frame (34 bytes plus the samples), and the UI → Net direction a `FindMail`
and a `RecvObj` (34 bytes). The table uses `pps=50` where the object fits
in 1006 bytes, and otherwise the smallest `pps` that divides the rate and
fits:

| `rate` | `pps` | Bytes per object | Net → UI with framing | Share of 1 Mbaud |
|--------|-------|------------------|-----------------------|------------------|
| 8000   | 50    | 320              | 18.8 KB/s             | ~19%             |
| 16000  | 50    | 640              | 34.8 KB/s             | ~35%             |
| 44100  | 90    | 980              | 93.2 KB/s             | ~93%             |
| 48000  | 96    | 1000             | 101.4 KB/s            | ~101%            |

At 1 Mbaud the UART carries about 100 KB/s in each direction. 8 kHz and
16 kHz at 50 pps fit comfortably and are the right choice for playback
tests. 44.1 kHz nearly fills the Net → UI direction, and 48 kHz does not
fit: the Net chip generates objects faster than the UI can fetch them, and
the excess is dropped. Use those as stress tests of the link and the drop
path.

#### 6.3.2 `pattern`: numbered test objects

Generates objects with known contents, so the UI can check that nothing is
lost, reordered, or corrupted. Supports `Subscribe` only.

| Param   | Default | Range        | Meaning                                |
|---------|---------|--------------|----------------------------------------|
| `size`  | 64      | 4–1006       | Object Data size in bytes              |
| `pps`   | 10      | 1–1000       | Objects per second                     |
| `count` | 0       | 0–2^32−1     | Objects to send, 0 = no limit          |

Group ID is 0, and Object ID counts up from 0. Object Data is:

```
Pattern Object Data {
  Sequence (32),
  Fill (8 * (size - 4)),
}
```

Sequence equals the Object ID (modulo 2^32). Fill byte `i` (counting from 0)
is `(Sequence + i) & 0xFF`, so every object's contents differ and the UI can
recompute them to check each byte. A gap in Sequence means a dropped object.

#### 6.3.3 `loopback`: echo

Sends every object the UI publishes back to the UI. Supports `Publish` and
`Subscribe` on the same track: the UI binds one TID, sends `Publish` and
`Subscribe` for it, and each `SendObj` comes back as an `ObjectAvailable` and
`Obj` with the same Group ID, Object ID, and data.

| Param   | Default | Range        | Meaning                                |
|---------|---------|--------------|----------------------------------------|
| `delay` | 0       | 0–10000      | Delay before echoing, in milliseconds  |
| `drop`  | 0       | 0–100        | Percent of objects to drop at random   |

`delay` and `drop` let the UI test its jitter buffer and loss handling without
a real network. This replaces the whiteboard's "get/set loopback" setting.

### 6.4 Example: tone test

A test can be started from anywhere the UI takes commands, such as a button,
a debug console, or the management path. The UI subscribes to a local track,
and the Net chip generates the media and hands it back:

```
 trigger            UI chip                         Net chip
    │                  │                                │
    │  start tone test │                                │
    ├─────────────────▶│                                │
    │                  │  SetTrack TID=7                │
    │                  │   (".local","tone")            │
    │                  │   "rate=8000;freq=440;dur=2"   │
    │                  ├───────────────────────────────▶│
    │                  │◀────────── SetTrackOk TID=7 ───┤
    │                  │  Subscribe TID=7               │
    │                  ├───────────────────────────────▶│ ".local": handle
    │                  │◀───────── SubscribeOk TID=7 ───┤ locally, no relay
    │                  │                                │
    │                  │                                │ every 20 ms:
    │                  │◀ ─ ─ ─ ─ mailbox GPIO high ─ ─ ┤ generate 160
    │                  │  FindMail                      │ samples
    │                  ├───────────────────────────────▶│
    │                  │◀─ Mail [ObjectAvailable, 7] ───┤
    │                  │  RecvObj TID=7                 │
    │                  ├───────────────────────────────▶│
    │                  │◀─ Obj [7, 0, n, 320 bytes] ────┤
    │                  │  play / check samples          │
    │                  │        ... 100 objects ...     │
    │                  │                                │ dur reached
    │                  │◀ ─ ─ ─ ─ mailbox GPIO high ─ ─ ┤
    │                  │  FindMail                      │
    │                  ├───────────────────────────────▶│
    │                  │◀─ Mail [SubscriptionEnded, 7,  │
    │                  │         TrackEnded] ───────────┤
    │  result          │                                │
    │◀─────────────────┤                                │
```

The same flow works for `pattern` and `loopback`. Combine a local track with
`InjectEvent` (§4.6), for example `WifiDown`, to check that local tracks keep
working while the network is down.

## 7. Mgmt ⇄ Net (management path)

Commands available on the management interface to the Net chip:

- ping / CLI **(?)**
- add / get / clear Wi-Fi
- get / set relay URL
- get / set loopback
- log enable **(?)** (an earlier "get/set logs" was struck out)
- clear storage on Net
- get / set language
- get / set channel **(?)**
- test media **(?)**
- burn JTAG
- user ID / name

---

## 8. Open questions

1. The inter-byte timeout (§3.6).
2. Error Code values for the `Error` response (§3.4), for the names this
   document uses.
3. Semantics of the media-allowed GPIO: level vs edge, and whether it covers
   all tracks or individual ones.
4. Mailbox depth, and what the Net chip does when the queue is full (§5.1).
5. Fragmentation: how to carry objects larger than the 1006-byte Object
   Data limit (§4.3.8), for example video frames.
6. Timeouts: how long the UI waits for a response before treating a request
   as lost (§3.8), and how long the Net chip waits for the relay before
   queuing `PublishEnded` (§4.3.6).
7. Metric ID values for `Metrics` (§4.4).
8. What the UI does when the 16-bit TID counter wraps (§4.1).
9. Bottom-left whiteboard note "– bu…" is cut off and needs to be filled in.
10. How the Net chip tells the UI that the relay refused or ended a
    namespace subscription (§4.3.11, §4.3.13).

---

## 9. UI ⇄ MGMT link

The UI chip's USART1 goes to the MGMT chip (STM32F072), which bridges it to
USB for the console and the `ctl` host tool. This link uses HALO frames
(§3) unchanged, with its own message set. It replaces the LINK format the
link used before (§9.4).

### 9.1 Roles

- The roles are the reverse of the Net link: the **MGMT chip asks** and the
  **UI answers**. Every request gets exactly one response with the
  request's Request ID, or `Error` (§3.4).
- Either side can send notifications (§9.2) at any time.
- The link runs at the console rate (1,000,000 baud, 8N1, on EV19).

### 9.2 Notifications

Types 0x0580–0x05FF are notifications: one-way messages that get no
response, not even `Error`. The sender uses Request ID 0. A receiver
ignores a notification it does not know.

### 9.3 Messages (0x05xx)

| Request          | Type   | Response           | Type   | Purpose                |
|------------------|--------|--------------------|--------|------------------------|
| `Ping`           | 0x0001 | `Pong`             | 0x0002 | Check the UI is up     |
| `GetHwVersion`   | 0x0501 | `HwVersion`        | 0x0502 | Read EEPROM            |
| `SetHwVersion`   | 0x0503 | `SetHwVersionOk`   | 0x0504 | Write EEPROM           |
| `GetSframeKey`   | 0x0505 | `SframeKey`        | 0x0506 | Read the key           |
| `SetSframeKey`   | 0x0507 | `SetSframeKeyOk`   | 0x0508 | Write the key          |
| `GetDeviceId`    | 0x0509 | `DeviceId`         | 0x050A | Read the device ID     |
| `SetDeviceId`    | 0x050B | `SetDeviceIdOk`    | 0x050C | Write it               |
| `GetExtraRandom` | 0x050D | `ExtraRandom`      | 0x050E | Read the RNG seed part |
| `SetExtraRandom` | 0x050F | `SetExtraRandomOk` | 0x0510 | Write it               |

| Notification   | Type   | From | Purpose                       |
|----------------|--------|------|-------------------------------|
| `BatteryLevel` | 0x0581 | MGMT | Battery charge                |
| `UsbPower`     | 0x0582 | MGMT | USB power connected           |
| `Log`          | 0x0583 | UI   | One console log line          |

```
HwVersion, SetHwVersion {
  Version (16),
}

SframeKey, SetSframeKey {
  Key (128),
}

DeviceId, SetDeviceId {
  Device ID (32),
}

ExtraRandom, SetExtraRandom {
  Extra Random (128),
}

BatteryLevel {
  Percent (8),
}

UsbPower {
  Connected (8),
}

Log {
  Log Level (8),
  Log Text (..),
}
```

- **Version** is stored in 16 bits in the EEPROM.
- **Version** that `SetHwVersion` writes is 12 to 200; any other gets
  `Error` with `Malformed`.
- **Key** is the 16-byte AES-128 SFrame key.
- **Extra Random** is 16 bytes that the UI mixes into the seed of its random
  number generator. It is used from the next restart. Like the key, it is
  secret and never logged.
- **Percent** is 0 to 100; **Connected** is 0 or 1. Other values are
  ignored.
- **Log Level** uses the values of §4.4.3, and Log Text is one UTF-8 line,
  at most 1023 bytes.
- `Get…` requests and the `…Ok` responses have an empty Value.
- A request with a short Value gets `Error` with `Malformed`. The UI panics
  if its EEPROM can not be read or written, so it does not answer then, and
  reports the panic as below; a board with no EEPROM reads every value as 0
  and stores nothing. `Failed` is kept for requests that are valid but can
  not be carried out. (Error Code values are provisional, §8 item 2.)

**Panics and faults.** When the UI panics or the CPU has a fault, it turns
the LED red, turns interrupts off and sends its last lines as `Log` with
Log Level `Error`: what happened, then one or two lines of backtrace with
code addresses in hex, such as `BT 08001097 08001d1b`. It then stops until it
is reset. These lines are at most 128 bytes, and anything but printable
ASCII in them is sent as `?`.

The panic can come while only part of a frame has been sent. Before the
first of these lines, the UI sends 1040 spaces (the longest frame, §3.2).
A receiver in the middle of a frame takes them as the rest of it, its
checksum fails and it looks for the next `HALO` (§3.6); any spaces left are
skipped as they are not in a frame.

### 9.4 Compared with LINK

LINK framed each message as `"LINK"`, Tag (16), Length (32) and Value, with
no checksum and no Request ID. Each LINK tag maps to one HALO message. The
hardware version was a big-endian u32 in LINK and is a u16 here, the size
the EEPROM stores.

| LINK tag                         | HALO                                                |
|----------------------------------|-----------------------------------------------------|
| 0x20 Ping / 0x30 Pong            | `Ping` / `Pong` (no echoed data)                    |
| 0x22 / 0x23 Get/Set version      | `GetHwVersion` / `SetHwVersion`                     |
| 0x24 / 0x25 Get/Set SFrame key   | `GetSframeKey` / `SetSframeKey`                     |
| 0x81 / 0x8F Get/Set device ID    | `GetDeviceId` / `SetDeviceId`                       |
| 0x90 / 0x80 Get/Set extra random | `GetExtraRandom` / `SetExtraRandom`                 |
| 0x3B battery, 0x8E USB           | `BatteryLevel`, `UsbPower`                          |
| 0x32, 0x33, 0x42, 0x43 replies   | `HwVersion`, `SframeKey`, `DeviceId`, `ExtraRandom` |
| 0x34 Ack                         | the request's own `…Ok` response                    |
| 0x35 Error (text)                | `Error` (code and reason)                           |
| 0x37 console log, panic report   | `Log`                                               |

The LINK tags are the ones of `protocol.rs` in the `link` repository, which
also defines audio, loopback, volume, log and stack messages that this
profile does not have yet. The MGMT firmware and `ctl` must change to HALO at
the same time as the UI.

Reading the SFrame key over this link exposes it to anything on the USB
console, as it did with LINK. Whether `GetSframeKey` should exist at all is
an open question.

---

## Appendix A. CRC-32 code

Reference implementations of the HALO Checksum (§3.5) in C++ and Rust. Both
produce identical results and are tuned for the UI chip (Cortex-M4):

- **Slicing-by-8.** Each loop iteration consumes 8 bytes with 8 independent
  table lookups, instead of 8 dependent lookups in the classic byte-at-a-time
  loop. The 0–7 leftover bytes use the byte-at-a-time loop.
- **Tables built at compile time** (`constexpr` / `const fn`), so there is no
  start-up cost and the 8 KiB of tables live in flash. Linking them into CCM or
  SRAM avoids flash wait states on the lookups.
- **Incremental API.** `update()` can be called as bytes arrive, so a receiver
  can check the CRC without buffering the whole frame first.
- **Freestanding.** No heap, exceptions, or `unsafe`; the Rust version is
  `no_std`, and the C++ version needs only `<cstddef>` and `<cstdint>`.

On the Cortex-M4, the 8-byte loop compiles to two loads of the input, eight
table loads, and no bounds checks or branches besides the loop itself.

On the Net chip (ESP32), prefer the ROM function `esp_rom_crc32_le()`. A
one-shot call should be `esp_rom_crc32_le(0, data, len)`; confirm it against
the test vectors in A.4 before relying on it.

### A.1 C++ (C++17)

```cpp
// HALO frame checksum: CRC-32/ISO-HDLC, slicing-by-8.
// C++17, header-only, freestanding (no heap, no exceptions, no RTTI).
#pragma once

#include <cstddef>
#include <cstdint>

namespace halo {

namespace detail {

struct Tables {
    uint32_t t[8][256];
};

// Reflected polynomial 0x04C11DB7 -> 0xEDB88320. Built at compile time.
constexpr Tables make_tables() {
    Tables r{};
    auto& t = r.t;
    for (uint32_t i = 0; i < 256; ++i) {
        uint32_t c = i;
        for (int k = 0; k < 8; ++k) {
            c = (c >> 1) ^ (0xEDB88320u & (0u - (c & 1u)));
        }
        t[0][i] = c;
    }
    for (std::size_t s = 1; s < 8; ++s) {
        for (std::size_t i = 0; i < 256; ++i) {
            const uint32_t prev = t[s - 1][i];
            t[s][i] = (prev >> 8) ^ t[0][prev & 0xFFu];
        }
    }
    return r;
}

// 8 KiB in .rodata. On the STM32F405, linking this into CCM or SRAM avoids
// flash wait states on the table lookups.
inline constexpr Tables kTables = make_tables();

// Little-endian 32-bit load from any alignment. On Cortex-M4 the compiler
// merges this into a single unaligned LDR. On targets without unaligned
// loads (such as Xtensa) it stays as byte loads, which is still correct.
inline uint32_t load_le32(const uint8_t* p) {
    return uint32_t(p[0]) | (uint32_t(p[1]) << 8) |
           (uint32_t(p[2]) << 16) | (uint32_t(p[3]) << 24);
}

}  // namespace detail

// Incremental CRC: feed bytes as they arrive from the UART, then finalize().
class Crc32 {
public:
    void update(const uint8_t* data, std::size_t len) {
        const auto& t = detail::kTables.t;
        uint32_t c = state_;

        // 8 bytes per iteration: 8 independent table lookups, no loop-carried
        // dependency between them.
        while (len >= 8) {
            const uint32_t lo = c ^ detail::load_le32(data);
            const uint32_t hi = detail::load_le32(data + 4);
            c = t[7][lo & 0xFFu] ^ t[6][(lo >> 8) & 0xFFu] ^
                t[5][(lo >> 16) & 0xFFu] ^ t[4][lo >> 24] ^
                t[3][hi & 0xFFu] ^ t[2][(hi >> 8) & 0xFFu] ^
                t[1][(hi >> 16) & 0xFFu] ^ t[0][hi >> 24];
            data += 8;
            len -= 8;
        }
        // Tail: 0-7 bytes, one at a time.
        while (len--) {
            c = (c >> 8) ^ t[0][(c ^ *data++) & 0xFFu];
        }
        state_ = c;
    }

    uint32_t finalize() const { return state_ ^ 0xFFFFFFFFu; }
    void reset() { state_ = 0xFFFFFFFFu; }

private:
    uint32_t state_ = 0xFFFFFFFFu;
};

// One-shot CRC over a contiguous buffer.
inline uint32_t crc32(const uint8_t* data, std::size_t len) {
    Crc32 crc;
    crc.update(data, len);
    return crc.finalize();
}

}  // namespace halo
```

### A.2 Rust

```rust
//! HALO frame checksum: CRC-32/ISO-HDLC, slicing-by-8.
//! `no_std`, no allocation, no `unsafe`.

/// Reflected polynomial 0x04C11DB7 -> 0xEDB88320. Built at compile time.
const fn make_tables() -> [[u32; 256]; 8] {
    let mut t = [[0u32; 256]; 8];
    let mut i = 0;
    while i < 256 {
        let mut c = i as u32;
        let mut k = 0;
        while k < 8 {
            c = (c >> 1) ^ (0xEDB8_8320 & (c & 1).wrapping_neg());
            k += 1;
        }
        t[0][i] = c;
        i += 1;
    }
    let mut s = 1;
    while s < 8 {
        let mut i = 0;
        while i < 256 {
            let prev = t[s - 1][i];
            t[s][i] = (prev >> 8) ^ t[0][(prev & 0xFF) as usize];
            i += 1;
        }
        s += 1;
    }
    t
}

/// 8 KiB in `.rodata`. On the STM32F405, linking this into CCM or SRAM
/// avoids flash wait states on the table lookups.
static TABLES: [[u32; 256]; 8] = make_tables();

/// Incremental CRC: feed bytes as they arrive from the UART, then
/// `finalize()`.
#[derive(Clone, Copy)]
pub struct Crc32 {
    state: u32,
}

impl Crc32 {
    pub const fn new() -> Self {
        Self { state: 0xFFFF_FFFF }
    }

    #[inline]
    pub fn update(&mut self, data: &[u8]) {
        let t = &TABLES;
        let mut c = self.state;

        // 8 bytes per iteration: 8 independent table lookups, no
        // loop-carried dependency between them. `chunks_exact` lets the
        // compiler drop all bounds checks; the indices are masked to 0..=255.
        let mut chunks = data.chunks_exact(8);
        for ch in &mut chunks {
            let lo = c ^ u32::from_le_bytes([ch[0], ch[1], ch[2], ch[3]]);
            let hi = u32::from_le_bytes([ch[4], ch[5], ch[6], ch[7]]);
            c = t[7][(lo & 0xFF) as usize]
                ^ t[6][((lo >> 8) & 0xFF) as usize]
                ^ t[5][((lo >> 16) & 0xFF) as usize]
                ^ t[4][(lo >> 24) as usize]
                ^ t[3][(hi & 0xFF) as usize]
                ^ t[2][((hi >> 8) & 0xFF) as usize]
                ^ t[1][((hi >> 16) & 0xFF) as usize]
                ^ t[0][(hi >> 24) as usize];
        }
        // Tail: 0-7 bytes, one at a time.
        for &b in chunks.remainder() {
            c = (c >> 8) ^ t[0][((c ^ b as u32) & 0xFF) as usize];
        }
        self.state = c;
    }

    #[inline]
    pub const fn finalize(&self) -> u32 {
        self.state ^ 0xFFFF_FFFF
    }

    #[inline]
    pub fn reset(&mut self) {
        self.state = 0xFFFF_FFFF;
    }
}

impl Default for Crc32 {
    fn default() -> Self {
        Self::new()
    }
}

/// One-shot CRC over a contiguous buffer.
#[inline]
pub fn crc32(data: &[u8]) -> u32 {
    let mut crc = Crc32::new();
    crc.update(data);
    crc.finalize()
}
```

### A.3 Checking a received frame

The CRC covers every byte after the Sync Word, so feed the 8 header bytes
(Version, Reserved, Type, Request ID, Length) and then the Value. In C++:

```cpp
// frame points at the Sync Word; len is the decoded Length field.
halo::Crc32 crc;
crc.update(frame + 4, 8);      // Version .. Length (8 header bytes)
crc.update(frame + 12, len);   // Value
const uint8_t* cs = frame + 12 + len;
const uint32_t received = (uint32_t(cs[0]) << 24) | (uint32_t(cs[1]) << 16) |
                          (uint32_t(cs[2]) << 8) | uint32_t(cs[3]);
const bool ok = crc.finalize() == received;
```

In Rust:

```rust
// frame starts at the Sync Word; len is the decoded Length field.
let mut crc = Crc32::new();
crc.update(&frame[4..12]);         // Version .. Length (8 header bytes)
crc.update(&frame[12..12 + len]);  // Value
let cs = &frame[12 + len..16 + len];
let ok = crc.finalize() == u32::from_be_bytes([cs[0], cs[1], cs[2], cs[3]]);
```

### A.4 Test vectors

| Input (hex)                    | CRC-32     | Note                     |
|--------------------------------|------------|--------------------------|
| `31 32 33 34 35 36 37 38 39`   | 0xCBF43926 | ASCII "123456789"        |
| `01 00 00 01 00 01 00 00`      | 0x952A9C70 | `Ping` frame (§3.7)      |
| `01 00 00 02 00 01 00 00`      | 0xD28AE6A0 | `Pong` frame (§3.7)      |
| (empty)                        | 0x00000000 |                          |

Both implementations were checked against a bit-by-bit reference CRC for every
length from 0 to 299 bytes, at all 8 buffer alignments, and with the input
split across two `update()` calls at many points.

### A.5 STM32F405 hardware CRC unit

The UI chip can use its hardware CRC unit instead of the software tables.

The F405's CRC unit computes CRC-32/MPEG-2. It has the same polynomial and
initial value as HALO's CRC-32/ISO-HDLC, but:

| Parameter          | F405 CRC unit     | HALO (CRC-32/ISO-HDLC) |
|--------------------|-------------------|------------------------|
| Polynomial         | 0x04C11DB7        | 0x04C11DB7             |
| Initial value      | 0xFFFFFFFF        | 0xFFFFFFFF             |
| Input bit order    | MSB first         | LSB first (reflected)  |
| Output bit order   | as computed       | reversed (reflected)   |
| Final XOR          | none              | 0xFFFFFFFF             |
| Input size         | 32-bit words only | any number of bytes    |

On the F405 none of these settings can be changed. (Newer STM32 families such
as F0, F3, F7, L4, and G4 add `REV_IN`/`REV_OUT` bits that do the reflection
in hardware.) The code below converts between the two:

1. Load each 4 input bytes as a little-endian word, reverse its 32 bits with
   `RBIT`, and write it to `CRC->DR`. This feeds each byte LSB first.
2. To finish, read `CRC->DR` and reverse its bits with `RBIT`.
3. Run the 0–3 bytes that did not fill a whole word through the bit-at-a-time
   software loop, then XOR with 0xFFFFFFFF.

Things to know before using it:

- **One user at a time.** The CRC unit is a single peripheral and keeps its
  state in `CRC->DR`, which cannot be saved and restored. Only one `HwCrc32`
  may be active at a time, and an interrupt must not start another while one
  is in progress.
- **Clock.** Enable the CRC clock once at start-up with
  `hw_crc_enable_clock()` (RCC AHB1ENR bit 12, CRCEN).
- **No tables.** The software tail handles at most 3 bytes, so it uses the
  bit-at-a-time loop and needs no lookup table.
- **Streaming.** `update()` can still be called with any number of bytes. Up
  to 3 bytes are held until the next call completes a word.

| Version                     | Speed (estimate)   | Flash        |
|-----------------------------|--------------------|--------------|
| Software slicing-by-8 (A.1) | ~5 cycles/byte     | 8 KiB tables |
| Hardware unit (A.5)         | ~1 cycle/byte      | ~200 bytes   |

At 1 Mbaud the UART delivers about 100 KB/s, so either version uses well under
1% of the CPU. The hardware version mainly saves the 8 KiB of tables.

#### A.5.1 C++ (C++17, CMSIS)

```cpp
// HALO frame checksum on the STM32F405 hardware CRC unit.
// C++17, CMSIS. No lookup tables.
#pragma once

#include <cstddef>
#include <cstdint>

#include "stm32f4xx.h"  // CRC, RCC, __RBIT

namespace halo {

// Call once at start-up.
inline void hw_crc_enable_clock() { RCC->AHB1ENR |= RCC_AHB1ENR_CRCEN; }

// The F405 CRC unit computes CRC-32/MPEG-2 on 32-bit words: MSB first, no
// reflection, no final XOR. Bit-reversing each input word and the result
// (one RBIT each) turns it into CRC-32/ISO-HDLC. The unit only accepts whole
// words, so up to 3 trailing bytes are finished in software.
//
// The unit is a single shared peripheral: only one HwCrc32 may be in use at
// a time, and it must not be used from an interrupt while another is active.
class HwCrc32 {
public:
    HwCrc32() { CRC->CR = CRC_CR_RESET; }

    void update(const uint8_t* data, std::size_t len) {
        // Top up a partial word left over from the previous call.
        if (tail_len_ != 0) {
            while (tail_len_ < 4) {
                if (len == 0) return;
                tail_ |= uint32_t(*data++) << (8 * tail_len_++);
                --len;
            }
            CRC->DR = __RBIT(tail_);
            tail_ = 0;
            tail_len_ = 0;
        }
        // Whole words: one RBIT and one register write per 4 bytes.
        while (len >= 4) {
            CRC->DR = __RBIT(load_le32(data));
            data += 4;
            len -= 4;
        }
        // Keep 0-3 leftover bytes for the next call or finalize().
        while (len--) {
            tail_ |= uint32_t(*data++) << (8 * tail_len_++);
        }
    }

    uint32_t finalize() const {
        uint32_t c = __RBIT(CRC->DR);
        for (uint32_t i = 0; i < tail_len_; ++i) {
            c ^= (tail_ >> (8 * i)) & 0xFFu;
            for (int k = 0; k < 8; ++k) {
                c = (c >> 1) ^ (0xEDB88320u & (0u - (c & 1u)));
            }
        }
        return c ^ 0xFFFFFFFFu;
    }

private:
    static uint32_t load_le32(const uint8_t* p) {
        return uint32_t(p[0]) | (uint32_t(p[1]) << 8) |
               (uint32_t(p[2]) << 16) | (uint32_t(p[3]) << 24);
    }

    uint32_t tail_ = 0;      // pending bytes, little-endian
    uint32_t tail_len_ = 0;  // 0-3
};

// One-shot CRC over a contiguous buffer.
inline uint32_t hw_crc32(const uint8_t* data, std::size_t len) {
    HwCrc32 crc;
    crc.update(data, len);
    return crc.finalize();
}

}  // namespace halo
```

#### A.5.2 Rust

```rust
//! HALO frame checksum on the STM32F405 hardware CRC unit.
//! `no_std`, no lookup tables.

use core::ptr::{read_volatile, write_volatile};

const RCC_AHB1ENR: *mut u32 = 0x4002_3830 as *mut u32;
const RCC_AHB1ENR_CRCEN: u32 = 1 << 12;
const CRC_DR: *mut u32 = 0x4002_3000 as *mut u32;
const CRC_CR: *mut u32 = 0x4002_3008 as *mut u32;
const CRC_CR_RESET: u32 = 1 << 0;

/// Call once at start-up.
pub fn hw_crc_enable_clock() {
    // SAFETY: read-modify-write of a valid RCC register.
    unsafe {
        let v = read_volatile(RCC_AHB1ENR);
        write_volatile(RCC_AHB1ENR, v | RCC_AHB1ENR_CRCEN);
    }
}

#[inline(always)]
fn write_dr(word: u32) {
    // SAFETY: CRC_DR is the F405 CRC data register.
    unsafe { write_volatile(CRC_DR, word) }
}

#[inline(always)]
fn read_dr() -> u32 {
    // SAFETY: CRC_DR is the F405 CRC data register.
    unsafe { read_volatile(CRC_DR) }
}

/// The F405 CRC unit computes CRC-32/MPEG-2 on 32-bit words: MSB first, no
/// reflection, no final XOR. Bit-reversing each input word and the result
/// (`reverse_bits()` compiles to one RBIT) turns it into CRC-32/ISO-HDLC.
/// The unit only accepts whole words, so up to 3 trailing bytes are finished
/// in software.
///
/// The unit is a single shared peripheral: only one `HwCrc32` may be in use
/// at a time, and it must not be used from an interrupt while another is
/// active.
pub struct HwCrc32 {
    tail: u32,     // pending bytes, little-endian
    tail_len: u32, // 0-3
}

impl HwCrc32 {
    pub fn new() -> Self {
        // SAFETY: CRC_CR is the F405 CRC control register.
        unsafe { write_volatile(CRC_CR, CRC_CR_RESET) }
        Self { tail: 0, tail_len: 0 }
    }

    pub fn update(&mut self, mut data: &[u8]) {
        // Top up a partial word left over from the previous call.
        if self.tail_len != 0 {
            while self.tail_len < 4 {
                let Some((&b, rest)) = data.split_first() else {
                    return;
                };
                self.tail |= (b as u32) << (8 * self.tail_len);
                self.tail_len += 1;
                data = rest;
            }
            write_dr(self.tail.reverse_bits());
            self.tail = 0;
            self.tail_len = 0;
        }
        // Whole words: one RBIT and one register write per 4 bytes.
        let mut words = data.chunks_exact(4);
        for w in &mut words {
            let word = u32::from_le_bytes([w[0], w[1], w[2], w[3]]);
            write_dr(word.reverse_bits());
        }
        // Keep 0-3 leftover bytes for the next call or finalize().
        for &b in words.remainder() {
            self.tail |= (b as u32) << (8 * self.tail_len);
            self.tail_len += 1;
        }
    }

    pub fn finalize(&self) -> u32 {
        let mut c = read_dr().reverse_bits();
        for i in 0..self.tail_len {
            c ^= (self.tail >> (8 * i)) & 0xFF;
            for _ in 0..8 {
                c = (c >> 1) ^ (0xEDB8_8320 & (c & 1).wrapping_neg());
            }
        }
        !c
    }
}

/// One-shot CRC over a contiguous buffer.
pub fn hw_crc32(data: &[u8]) -> u32 {
    let mut crc = HwCrc32::new();
    crc.update(data);
    crc.finalize()
}
```

Both hardware versions were checked against the software CRC on a host model
of the F405 CRC unit, for every length from 0 to 299 bytes, at 4 buffer
alignments, with the input split three ways and fed one byte at a time. They
have not yet been run on F405 hardware.

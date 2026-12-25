# HALO integration design

How the UI firmware moves HALO frames (`doc/halo-protocol.md`, cited as §N)
between the UI chip (STM32F405) and the Net chip (ESP32).

## 1. Layers

```
 ui    tasks/netlink_task.rs   Link: requests, responses, mailbox, chat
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
| `hal` RX and TX rings   | 4112  | DMA targets, in SRAM (not CCM)         |

## 5. NetLink task

Each run: decode everything received, then `poll` handles timeouts, the 1 s
ping, the mailbox pin, and the next set-up step.

```
 UI (NetLink)                       Net chip
   │ Ping                              │
   ├──────────────────────────────────▶│
   │◀─────────────────────────── Pong ─┤ link up, media pin high
   │ ClearTrack 1  (Error is fine)     │
   │ SetTrack 1 (".local","loopback")  │ one step per response:
   │ Publish 1, then Subscribe 1       │ the Net chip need not
   │◀──────────── …Ok after each step ─┤ answer in order
   │◀─ ─ ─ ─ ─ mailbox pin high ─ ─ ─ ─┤
   │ FindMail                          │
   │◀───────── Mail [PublishReady 1] ──┤ chat ready
   │ SendObj 1 (chat from Crypto)      │
   │◀─ ─ ─ ─ ─ mailbox pin high ─ ─ ─ ─┤ loopback echoes it
   │ FindMail → Mail [ObjectAvailable] │
   │ RecvObj 1 → Obj                   │ → EncTxtMsgIn → Crypto
```

| From the Net chip           | Becomes                                    |
|-----------------------------|--------------------------------------------|
| `Pong`, or a ping timeout   | link up/down, media-allowed pin            |
| `Mail` with `Pending > 0`   | another `FindMail` straight away           |
| `ObjectAvailable`           | `RecvObj` for that track                   |
| `Obj` on the chat track     | `Msg::EncTxtMsgIn` to the Crypto task      |
| `WifiStatus`                | `Msg::WifiStatus` to the Status task (LED) |
| `PublishEnded`, `SubscriptionEnded` on chat | set the chat track up again |

The HALO logic is in `Link`, which sends through a closure and is handed
decoded frames. Its tests play the Net chip and run the whole exchange above
on the host. Boards without a Net chip (the simulator) keep the old local
echo.

## 6. Concurrency

| Data            | Writer           | Reader                              |
|-----------------|------------------|-------------------------------------|
| RX ring         | DMA stream 5     | `receive2`, in the NetLink task     |
| TX ring         | `send2`, in the  | `start_tx`: from `send2` while      |
|                 | NetLink task     | stream 6 is idle, else from its ISR |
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
- **Chat track.** Chat uses the Net chip's `.local/loopback` service until
  real chat track names exist. The object data is key ID (4), auth tag (16),
  then the encrypted text: a stand-in until the chat format is defined.
- **Provisional numbers.** Error Codes (`halo::ErrorCode`, §8 item 2) and the
  500 ms timeout (§8 item 6) are placeholders, each defined in one place.
- **Net chip firmware** must run USART2 at 1 Mbaud and answer HALO; until it
  does, NetLink keeps pinging and reports the link down.
- **MGMT firmware and `ctl`** (in the `link` repo) must switch from LINK to
  HALO with this change, or the console and MgmtLink go quiet.

# HALO on the UI ⇄ MGMT link

How the UI firmware speaks HALO (`doc/halo-protocol.md`) to the MGMT chip on
USART1, with the messages of §9.

## 1. Data path

USART1 to the MGMT chip carries the same frames as the Net link, with the
messages of §9. Traffic is a few small frames a second, so it keeps its
interrupt driver.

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
- **Receive ring.** The USART1 receive ring grows from 32 to 256 bytes, so
  several whole frames fit between two runs of the task.

## 2. Panics and faults

The panic and fault handler sends its report as `Log` frames at level
`Error` over the polled USART1 path (`uart::panic_begin1`, `panic_write1`,
`panic_flush1`). A panic can interrupt a frame half way, and the receiver
takes what follows as the rest of it, up to its Length. So before the first
line the handler sends `MAX_FRAME` (1040) spaces: they fill any frame that was
cut off, whose CRC then fails, and the receiver looks for the next `"HALO"`
(§3.6). After that every frame is sent whole. Bytes that are not printable
ASCII are sent as `?` (§9.3).

## 3. To confirm

- **MGMT firmware and `ctl`** (in the `link` repo) must switch from LINK to
  HALO with this change, or the console and MgmtLink go quiet.
- **The Rust MGMT firmware's bridge** (`crates/mgmt/src/main.rs`) drops every
  `0x00` byte. Every HALO frame has at least one (the Reserved byte), so every
  frame would fail its CRC on the host. It needs fixing, or the reference
  MGMT firmware, before this runs on hardware.

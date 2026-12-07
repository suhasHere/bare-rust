# EEPROM (M24C02) Specification

Status: Draft
Owner: @suhasHere
Issue: #173

## 1. Scope
A BSP driver for the EV19 configuration EEPROM, an ST M24C02-RMN (2 Kbit) on I2C1. It uses
the I2C1 HAL from specs/i2c/spec.md.

Sources:
- ST DS9398 Rev 8, the M24C02-R datasheet (doc/m24c02-r.pdf).
- EV19 wiring from Quicr/hactar `hardware/ev19.2/eeprom.kicad_sch` and `docs/board/hactar19-ioc.md`.

The C++ `m24c02_eeprom.hh` in Quicr/hactar was read only to learn the address and bus speed. It is
not a reference: its page logic limits every write to one page and always sends a full page.

Not in scope: what is stored in the EEPROM (the config layout), and wiring the driver into `BSP`.
Both come later.

## 2. Requirements

### M24C02 driver (`bsp::eeprom`)
- **REQ-EEPROM-001** The device address MUST be 0x50: device select code `1010 E2 E1 E0`
  (DS9398 Table 2 p.9), with E2..E0 tied low on EV19.
- **REQ-EEPROM-002** The memory is 256 bytes (2 Kbit). A read or write that would go past byte 255
  MUST return `Error::OutOfRange` without touching the bus. That includes offsets so large that
  `offset + len` would overflow.
- **REQ-EEPROM-003** `read(offset, buffer)` MUST perform one random-address sequential read:
  write the byte address, then a repeated START and read (DS9398 §5.2.1, p.15).
- **REQ-EEPROM-004** One `write` call MUST NOT cross a 16-byte page boundary. Bytes that would
  pass the end of a page roll over to the start of the same page (DS9398 §5.1.2 p.12). So
  `write(offset, data)` writes at most up to the end of the page and returns how many bytes it wrote.
- **REQ-EEPROM-005** `write` MUST NOT block for the internal write cycle (tW up to 5 ms,
  DS9398 p.23). It returns as soon as the bus transfer ends.
- **REQ-EEPROM-006** Completion MUST be detected by ACK polling (DS9398 §5.1.3 p.13).
  `is_ready()` sends the device select code. An ACK means ready (`Ok(true)`). An address NACK
  means busy (`Ok(false)`): "if the device is busy with the internal write cycle, no Ack is
  returned". Any other bus error is returned as `Err(Error::Bus)`. A `read` or `write` while a
  write cycle is still running MUST return `Error::Busy`.
- **REQ-EEPROM-009** The driver MUST assume a write cycle may be running whenever it cannot rule one
  out: after start-up (a reset may have happened during tW) and after any write that failed
  for a reason other than `WriteProtected`. A STOP after an acknowledged data byte starts tW
  (DS9398 p.10). In those states it ACK-polls before the next access, which costs nothing when the
  device is idle.
- **REQ-EEPROM-007** If the device NACKs a data byte of a write (Write Control high, DS9398 §2.4
  p.4), `write` MUST return `Error::WriteProtected`.
- **REQ-EEPROM-008** Bus errors from the HAL MUST be passed up as `Error::Bus`, and the driver MUST
  stay usable afterwards.

## 3. Interfaces
```
bsp::eeprom::M24c02<B: hal::i2c::I2c>: new(bus), read(offset, &mut buf),
                        write(offset, &data) -> usize, is_ready() -> Result<bool, Error>
```

## 4. Errors and timing
- A full page write (address + 1 + 16 bytes) takes about 1.6 ms on the bus. That's well inside a
  10 ms task slot.

## 5. Open questions
- WC (pin 7) wiring on EV19: is it tied low (always writable) or driven by a GPIO? The schematic
  label exists, but the net was not checked.

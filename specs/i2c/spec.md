# I2C1 HAL Specification

Status: Draft
Owner: @suhasHere
Issue: #173 (needed by the EEPROM driver), also used by #171 (ES8311 codec control on EV19)

## 1. Scope
A polling I2C1 master for the STM32F405 in standard mode, on the EV19 pins.

Sources:
- RM0090 Rev 21 chapter 27 (I2C).
- STM32F405 datasheet Table 9 (alternate functions).
- EV19 `docs/board/hactar19-ioc.md` (`UI_SCL1`, `UI_SDA1`), and the C++ `MX_I2C1_Init` for the bus speed.

Not in scope: fast mode, DMA, interrupts and slave mode.

## 2. Requirements
- **REQ-I2C-001** I2C1 MUST use PB6 (SCL) and PB7 (SDA) in alternate function 4, open-drain
  (STM32F405 datasheet Table 9 pp.62-63; hactar19-ioc.md `UI_SCL1`, `UI_SDA1`).
- **REQ-I2C-002** Standard mode, 100 kHz (C++ `MX_I2C1_Init` ClockSpeed 100000). With APB1 at
  42 MHz: CR2.FREQ = 42, CCR = 42 MHz / (2 x 100 kHz) = 210, TRISE = 1000 ns / 23.8 ns + 1 = 43
  (RM0090 §27.6.2 p.866, §27.6.8 p.873, §27.6.9 p.874).
- **REQ-I2C-003** Every wait on a status flag MUST be bounded. On timeout or any bus error, the
  driver MUST return an error, never hang and never panic. After a Timeout, Bus or ArbitrationLost
  error, it MUST reset the peripheral with CR1.SWRST and reprogram it, so later transfers can
  succeed. RM0090 §27.6.1 p.863: SWRST "can be used to reinitialize the peripheral after an error
  or a locked state".
- **REQ-I2C-009** The driver MUST NOT write I2C_CR1 while START or STOP is pending (RM0090 §27.6.1
  p.865 note: "risk of setting a second STOP, START or PEC request"). After requesting STOP, it
  waits (bounded) for CR1.STOP to clear. Before setting START, it waits (bounded) for SR2.BUSY = 0.
  It requests STOP at most once per transfer.
- **REQ-I2C-010** The SR1 error flags (AF, ARLO, BERR; rc_w0) MUST be cleared with one plain write
  that holds the other bits at 1. A read-modify-write could clear a flag that hardware set in between.
- **REQ-I2C-004** A transfer to an address that does not acknowledge MUST return
  `Error::NackAddress`. A data byte that is not acknowledged MUST return `Error::NackData`
  (SR1.AF, RM0090 §27.6.6).
- **REQ-I2C-005** Writes follow the master transmitter sequence (RM0090 §27.3.3 Figure 243, pp.851-852).
  The STOP is requested once TxE and BTF are both set. A zero-length write (address only) MUST be
  supported, because it is how ACK polling works.
- **REQ-I2C-006** Reads follow the master receiver sequence (RM0090 §27.3.3 p.852). For one byte,
  clear ACK before clearing ADDR and request STOP after it. For two or more bytes, clear ACK and
  request STOP right after reading the second-last byte.
- **REQ-I2C-007** `write_read` MUST use a repeated START between the write and the read, with no
  STOP in between.
- **REQ-I2C-008** The API mirrors embedded-hal's `I2c` trait: `write(address, bytes)` and
  `write_read(address, bytes, buffer)`, with 7-bit addresses. Drivers depend on the trait, not on
  I2C1, so they can be tested on the host with a fake bus.

## 3. Interfaces
```
hal::i2c::I2c (trait):  write(&mut self, addr: u8, bytes: &[u8]) -> Result<(), Error>
                        write_read(&mut self, addr: u8, bytes: &[u8], buf: &mut [u8]) -> Result<(), Error>
hal::i2c::I2c1:         init(scl, sda); implements I2c
hal::i2c::timing_for(apb1_hz, bus_hz) -> Timing;  read_config1() -> Config
```

## 4. Errors and timing
At 100 kHz a byte with its ACK takes 90 us. Each flag wait is bounded by a loop count of about
1 ms at 168 MHz (about 11 byte times). It is a loop count, not a timer deadline, so it also works
before TIM2 is started.

`write_read` needs at least one byte to write and one to read. Empty slices are not used by any
driver and are rejected in debug builds.

## 5. Open questions
- Reading 2 or more bytes clears ACK after the second-last RxNE. That needs the CPU to respond
  within about one byte time (RM0090 p.853 note 4, EV7_1). RM0090's BTF/POS procedures
  (pp.853-854) remove that timing dependency. Should they be used once interrupts are busier?
  ST errata ES0182 is not in doc/ yet.
- The transfer sequences (REQ-I2C-004 to 007) cannot be exercised on the host, where the
  simulator never sets SB. They need HIL (#164 USB slice) or a bench check with a logic analyser.

# ES8311 Audio Codec Control Specification

Status: Draft
Owner: @suhasHere
Issue: #171

## 1. Scope
The first slice of audio on EV19: a `bsp` driver that controls the Everest ES8311 codec over
I2C1. It covers reset, register write, read and write-verify, and the C++ init sequence for a
12 MHz MCLK and an 8 kHz LRCK. It is written against the `hal::i2c::I2c` trait (specs/i2c),
so it is tested on the host with a fake ES8311 modelled on the datasheet.

Not in this slice (follow-ups, each its own PR):
1. I2S3 full-duplex **slave** HAL on PC10 (CK), PA15 (WS), PB5 (SD), PB4 (I2S3_ext_SD), MSB
   (left-justified) standard, 16-bit data in a 32-bit frame (hactar19-ioc.md, I2S3 section).
2. DMA for I2S3 TX and I2S3_ext RX in circular mode (hactar19-ioc.md: I2S3_EXT_RX on
   DMA1_Stream0), with half and full transfer handling.
3. The audio task: init scheduling across task runs, buffers in `TaskData`, `Msg` types.
4. Volume control: DAC 0x78..0xC8 and ADC 0xBF..0xFF clamps (C++ `audio_chip.hh:108-111`).
5. Wiring I2C1 and the codec into `BSP::init` for board-hactar19, and sharing I2C1 with the EEPROM.
6. Bench check on EV19: I2C trace of the init sequence, chip ID read (0xFD = 0x83, 0xFE = 0x11),
   LRCK 8 kHz and BCLK on a scope.
7. Low-power mode (C++ `AudioChip::LowPowerMode` is a TODO).

Sources, in order of authority:
- ES8311 datasheet, Everest Semiconductor, Revision 8.0, May 2020 ("DS" below), Quicr/hactar
  `hardware/datasheets/es8311-ds.pdf`. Page numbers are the printed page numbers.
- EV19 configuration: docs/board/hactar19-ioc.md (I2S3 section, PH0 `MCLK`), docs/board/hactar19.md.
- C++ reference: Quicr/hactar `firmware/ui/src/audio_chip.cc`, `firmware/ui/inc/audio_chip.hh`,
  `firmware/shared_inc/constants.hh:12` (`Sample_Rate = _8khz`).

## 2. Requirements
- **REQ-AUDIO-001** The driver MUST address the ES8311 at 7-bit address 0x18. DS §5 p.8: the
  chip address is `0011 00x` with x = CE; EV19 ties CE low (C++ `audio_chip.hh:78`,
  `Es8311_I2c_Address = 0x18 << 1`).
- **REQ-AUDIO-002** A register write MUST be one I2C write of two bytes, register address then
  value (DS Table 1 p.8, Figure 1a p.9).
- **REQ-AUDIO-003** A register read MUST be one `write_read`: the register address, a repeated
  START, then one byte (DS Table 2 and Figure 1b p.9). This differs from the C++ driver, which
  sends a STOP between the two (`audio_chip.cc:222-227`); the datasheet wins.
- **REQ-AUDIO-004** A verified write MUST write the register, read it back, and return
  `Error::Verify { reg, wrote, read }` if the value read differs (C++ `WriteRegisterVerify`,
  `audio_chip.cc:184-203`).
- **REQ-AUDIO-005** Init MUST write and verify these registers in this order (C++ `Init`,
  `audio_chip.cc:25-72`, with `Sample_Rate = _8khz`). Field meanings are from the DS pages given.

  | # | Reg | Value | Meaning | DS |
  |---|-----|-------|---------|----|
  | 0 | 0x00 | 0x3F | reset: all blocks in reset, power-up sequence disabled, slave | p.14 |
  | 1 | 0x00 | 0x20 | release block resets, power-up sequence still disabled | p.14 |
  | 2 | 0x02 | 0x98 | DIV_PRE = 4 (/5), MULT_PRE = 3 (x8): dig_mclk = 12 MHz / 5 x 8 = 19.2 MHz | p.15 |
  | 3 | 0x03 | 0x10 | ADC single speed, ADC_OSR = 16 (64 x Fs) | p.15 |
  | 4 | 0x04 | 0x10 | DAC_OSR = 16 (64 x Fs) | p.15 |
  | 5 | 0x05 | 0x00 | ADC and DAC MCLK dividers = 1 | p.16 |
  | 6 | 0x06 | 0x54 | BCLK_CON = 1 (stop after data), DIV_BCLK = 20: BCLK = MCLK / 22 | p.16 |
  | 7 | 0x07 | 0x05 | DIV_LRCK[11:8] = 5 | p.16 |
  | 8 | 0x08 | 0xDB | DIV_LRCK[7:0]: DIV_LRCK = 1499, LRCK = 12 MHz / 1500 = 8 kHz | p.16 |
  | 9 | 0x01 | 0x3F | MCLK from the MCLK pin, MCLK, BCLK, ADC and DAC clocks on | pp.14-15 |
  | 10 | 0x09 | 0x11 | SDP in: 32-bit word, left-justified | p.17 |
  | 11 | 0x0A | 0x11 | SDP out: 32-bit word, left-justified | p.17 |
  | 12 | 0x0D | 0x05 | analog powered up, reference on, VMID normal-speed start-up | p.18 |
  | 13 | 0x0D | 0x06 | VMID normal operation | p.18 |
  | 14 | 0x0E | 0x0A | PGA and ADC modulator on, VROI low impedance | p.18 |
  | 15 | 0x0F | 0x00 | no low-power modes | p.19 |
  | 16 | 0x13 | 0x10 | HPSW = 1, headphone drive | p.20 |
  | 17 | 0x14 | 0x10 | LINSEL = 1 (MIC1P-MIC1N), PGA gain 0 dB | p.20 |
  | 18 | 0x16 | 0x04 | ADC_SCALE = 24 dB (the default) | pp.20-21 |
  | 19 | 0x17 | 0xE0 | ADC volume +16.5 dB (C++ `adc_volume` initial value) | p.21 |
  | 20 | 0x12 | 0x01 | DAC powered up, DAC output reference on | p.19 |
  | 21 | 0x31 | 0x00 | DAC unmuted | p.25 |
  | 22 | 0x32 | 0xAF | DAC volume -8 dB (C++ `dac_volume` initial value) | p.25 |
  | 23 | 0x37 | 0x08 | DAC ramp off, DACEQ bypassed | p.27 |
  | 24 | 0x44 | 0x00 | no ADC-to-DAC loop, ADCDAT = ADC + ADC | p.28 |
  | 25 | 0x00 | 0xC0 | CSM on, serial port **master**, resets released | p.14 |

- **REQ-AUDIO-006** The driver MUST NOT wait or busy-loop (CLAUDE.md rule 1). Each init step
  MUST return the time the caller waits before the next step, taken from the C++ delays:
  20 ms after step 0 (`audio_chip.cc:81`), 0 after step 1, 1 ms after steps 2-23
  (`WriteRegistersVerify`, `audio_chip.cc:213`), 20 ms after steps 24 and 25
  (`audio_chip.cc:321`, `:328`).
- **REQ-AUDIO-007** Init MUST stop at the first failing step and return its error. Running the
  sequence again from step 0 MUST be possible, because step 0 resets the codec. Asking for a
  step past the end MUST report that init is complete, with no bus traffic.
- **REQ-AUDIO-008** I2C errors MUST be returned as `Error::Bus(hal::i2c::Error)`. The driver MUST
  NOT panic on any bus error or on any value read back.
- **REQ-AUDIO-009** The clock settings in REQ-AUDIO-005 MUST match EV19: MCLK is the 12 MHz
  `MCLK` net (hactar19.md, HSE row; hactar19-ioc.md PH0), LRCK = MCLK / (DIV_LRCK + 1) is the
  8 kHz of hactar19-ioc.md I2S3 `AudioFreq`, BCLK = MCLK / 22 = 545.5 kHz is at least
  64 x 8 kHz = 512 kHz for two 32-bit slots, the codec is the serial port master because the
  STM32 I2S3 is a slave (`VirtualMode I2S_MODE_SLAVE`), and its left-justified format is the
  STM32 `I2S_STANDARD_MSB`.
- **REQ-AUDIO-010** The driver MUST depend only on the `hal::i2c::I2c` trait. It owns the bus
  and gives it back with `bus()` / `bus_mut()`, like `bsp::eeprom`.

## 3. Interfaces
```
bsp::es8311::ADDRESS: u8 = 0x18
bsp::es8311::Error:   Bus(hal::i2c::Error) | Verify { reg: u8, wrote: u8, read: u8 }
bsp::es8311::Step:    { reg: u8, value: u8, wait_ms: u32 }
bsp::es8311::INIT_SEQUENCE: [Step; 26]
bsp::es8311::Es8311<B: I2c>:
    new(bus) -> Self;  bus() -> &B;  bus_mut() -> &mut B
    write_register(reg, value) -> Result<(), Error>
    read_register(reg) -> Result<u8, Error>
    write_verify(reg, value) -> Result<(), Error>
    reset() -> Result<u32, Error>                      // step 0; returns the wait in ms
    init_step(index) -> Result<Option<u32>, Error>     // Some(wait_ms), or None when done
```
A caller runs `init_step(0)`, `init_step(1)`, ... and waits the returned time between calls,
across task runs, until it gets `None`.

## 4. Errors and timing
Each register access is one I2C transfer at 100 kHz (specs/i2c REQ-I2C-002), well inside the
ES8311 limit of 400 kHz (DS p.8, p.13). A verified write is two transfers, 7 bytes in all, under 1 ms. The
whole sequence is 26 verified writes plus 20 + 22 x 1 + 20 + 20 = 82 ms of waits.

A failed step leaves the codec partly configured. The caller retries from step 0.

## 5. Open questions
None is Blocking: the maintainer approved the slice (2026-12-06). These need a decision before
the spec is Approved.
- **Reset verify.** C++ `Reset` logs a failed verify of 0x00 = 0x3F and continues
  (`audio_chip.cc:76-79`). The DS describes 0x00 as plain control bits that keep their value
  (p.14), so this driver fails step 0 like any other. Options: (a) fail on mismatch
  (recommended); (b) ignore the mismatch like the C++ does.
- **Read framing.** REQ-AUDIO-003 uses a repeated START (DS p.9); the C++ uses STOP then START.
  Options: (a) repeated START, confirmed by the bench check (recommended); (b) copy the C++.
- **Register 0x13 bit 6.** The default is 0x40 and bit 6 is undocumented (DS p.20). The C++
  writes 0x10, which clears it, while its register notes say 0x50
  (`firmware/ui/docs/es8311-register-map.md`). Options: (a) 0x10 as the C++ runs on EV19
  (recommended); (b) 0x50, which keeps the default of the undocumented bit.
- **dig_mclk 19.2 MHz.** DS Rev 8.0 gives no limit on dig_mclk. The C++ notes cite an ES8311
  user guide (not in doc/) that asks for less than 10 MHz. Options: (a) keep 0x98, as the C++
  runs on EV19 (recommended); (b) get the user guide and revisit.
- **1 ms between writes.** The DS does not ask for it; it comes from the C++. Options: (a) keep it
  (recommended); (b) drop it, saving 22 ms.
- **Datasheet in doc/.** The maintainer approved adding es8311-ds.pdf to doc/ with an INDEX.md
  entry. Until that commit lands, the DS citations point at the Quicr/hactar copy.

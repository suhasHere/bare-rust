//! # ES8311 Module
//!
//! Control of the Everest ES8311 audio codec on EV19 over I2C (specs/audio/spec.md).
//! Source: ES8311 datasheet Rev 8.0 ("DS"), and the C++ `firmware/ui/src/audio_chip.cc`
//! for the init sequence and its delays.
//!
//! Nothing here waits. Each init step returns how long the caller waits before the next one,
//! so a task can spread the sequence over several runs (REQ-AUDIO-006).
//!

extern crate hal;

use hal::i2c::{self, I2c};

/// Chip address 0011 00 CE, CE low on EV19 (DS §5 p.8, REQ-AUDIO-001)
pub const ADDRESS: u8 = 0x18;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Error {
    /// The I2C transfer failed (REQ-AUDIO-008)
    Bus(i2c::Error),
    /// The value read back is not the value written (REQ-AUDIO-004)
    Verify { reg: u8, wrote: u8, read: u8 },
}

/// One init step: write and verify `value` in `reg`, then wait `wait_ms`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Step {
    pub reg: u8,
    pub value: u8,
    pub wait_ms: u32,
}

const fn step(reg: u8, value: u8, wait_ms: u32) -> Step {
    Step {
        reg,
        value,
        wait_ms,
    }
}

/// C++ `AudioChip::Init` for a 12 MHz MCLK and an 8 kHz LRCK (REQ-AUDIO-005, REQ-AUDIO-006).
/// The spec table decodes each value against the DS page given here.
pub const INIT_SEQUENCE: [Step; 26] = [
    step(0x00, 0x3F, 20), // DS p.14 reset: all blocks in reset
    step(0x00, 0x20, 0),  // DS p.14 release resets, power-up sequence off
    step(0x02, 0x98, 1),  // DS p.15 dig_mclk = 12 MHz / 5 x 8
    step(0x03, 0x10, 1),  // DS p.15 ADC_OSR 64 x Fs
    step(0x04, 0x10, 1),  // DS p.15 DAC_OSR 64 x Fs
    step(0x05, 0x00, 1),  // DS p.16 ADC and DAC MCLK dividers 1
    step(0x06, 0x54, 1),  // DS p.16 BCLK = MCLK / 22, stopped after data
    step(0x07, 0x05, 1),  // DS p.16 DIV_LRCK[11:8]
    step(0x08, 0xDB, 1),  // DS p.16 DIV_LRCK[7:0]: LRCK = 12 MHz / 1500
    step(0x01, 0x3F, 1),  // DS pp.14-15 MCLK pin, all clocks on
    step(0x09, 0x11, 1),  // DS p.17 SDP in: 32-bit, left justified
    step(0x0A, 0x11, 1),  // DS p.17 SDP out: 32-bit, left justified
    step(0x0D, 0x05, 1),  // DS p.18 analog up, VMID start-up
    step(0x0D, 0x06, 1),  // DS p.18 VMID normal operation
    step(0x0E, 0x0A, 1),  // DS p.18 PGA and ADC modulator on
    step(0x0F, 0x00, 1),  // DS p.19 no low-power modes
    step(0x13, 0x10, 1),  // DS p.20 headphone drive
    step(0x14, 0x10, 1),  // DS p.20 MIC1P-MIC1N input, PGA 0 dB
    step(0x16, 0x04, 1),  // DS pp.20-21 ADC scale 24 dB
    step(0x17, 0xE0, 1),  // DS p.21 ADC volume +16.5 dB
    step(0x12, 0x01, 1),  // DS p.19 DAC up, output reference on
    step(0x31, 0x00, 1),  // DS p.25 DAC unmuted
    step(0x32, 0xAF, 1),  // DS p.25 DAC volume -8 dB
    step(0x37, 0x08, 1),  // DS p.27 DACEQ bypassed
    step(0x44, 0x00, 20), // DS p.28 no ADC-to-DAC loop
    step(0x00, 0xC0, 20), // DS p.14 CSM on, serial port master
];

pub struct Es8311<B: I2c> {
    bus: B,
}

impl<B: I2c> Es8311<B> {
    /// Takes the I2C bus the codec is on (REQ-AUDIO-010).
    pub fn new(bus: B) -> Self {
        Es8311 { bus }
    }

    pub fn bus(&self) -> &B {
        &self.bus
    }

    pub fn bus_mut(&mut self) -> &mut B {
        &mut self.bus
    }

    /// Register address then value, one write (DS Table 1 p.8, REQ-AUDIO-002).
    pub fn write_register(&mut self, reg: u8, value: u8) -> Result<(), Error> {
        self.bus.write(ADDRESS, &[reg, value]).map_err(Error::Bus)
    }

    /// Register address, repeated START, one byte (DS Table 2 p.9, REQ-AUDIO-003).
    pub fn read_register(&mut self, reg: u8) -> Result<u8, Error> {
        let mut value = [0u8; 1];
        self.bus
            .write_read(ADDRESS, &[reg], &mut value)
            .map_err(Error::Bus)?;
        Ok(value[0])
    }

    /// Writes `value` and reads it back (REQ-AUDIO-004).
    pub fn write_verify(&mut self, reg: u8, value: u8) -> Result<(), Error> {
        self.write_register(reg, value)?;
        let read = self.read_register(reg)?;
        if read != value {
            return Err(Error::Verify {
                reg,
                wrote: value,
                read,
            });
        }
        Ok(())
    }

    /// Puts every block in reset (init step 0). Returns the wait in ms before the next step.
    pub fn reset(&mut self) -> Result<u32, Error> {
        self.run(&INIT_SEQUENCE[0])
    }

    /// Runs init step `index` and returns the wait in ms before the next one, or `None` once
    /// the sequence is done (REQ-AUDIO-005 to 007). Restart from 0 after an error.
    pub fn init_step(&mut self, index: usize) -> Result<Option<u32>, Error> {
        match INIT_SEQUENCE.get(index) {
            Some(s) => self.run(s).map(Some),
            None => Ok(None),
        }
    }

    fn run(&mut self, s: &Step) -> Result<u32, Error> {
        self.write_verify(s.reg, s.value)?;
        Ok(s.wait_ms)
    }
}

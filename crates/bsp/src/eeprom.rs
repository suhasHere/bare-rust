//! # EEPROM Module
//!
//! Driver for the ST M24C02 2-Kbit I2C EEPROM on EV19 (specs/eeprom/spec.md).
//! Source: ST DS9398 Rev 8 (doc/m24c02-r.pdf).
//!
//! Writes never block for the internal write cycle (tW, up to 5 ms). `write` returns as
//! soon as the bytes are on the bus, and `is_ready` uses ACK polling to tell when the
//! device can take the next command. Callers loop across task runs, not in a busy wait.
//!

extern crate hal;

use hal::i2c::{self, I2c};

/// Device select code 1010 E2 E1 E0, E pins low on EV19 (DS9398 Table 2 p.9, REQ-EEPROM-001)
pub const ADDRESS: u8 = 0x50;

/// 2 Kbit (REQ-EEPROM-002)
pub const SIZE: usize = 256;

/// Page write size (DS9398 §5.1.2 p.12, REQ-EEPROM-004)
pub const PAGE_SIZE: usize = 16;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Error {
    /// The access would go past the end of the memory (REQ-EEPROM-002)
    OutOfRange,
    /// An internal write cycle is still running (REQ-EEPROM-006)
    Busy,
    /// Data was not acknowledged because Write Control is high (REQ-EEPROM-007)
    WriteProtected,
    /// Any other bus error (REQ-EEPROM-008)
    Bus(i2c::Error),
}

pub struct M24c02<B: I2c> {
    bus: B,
    write_pending: bool,
}

impl<B: I2c> M24c02<B> {
    /// The device may still be in a write cycle if the MCU reset during tW, so the first
    /// access ACK-polls first (REQ-EEPROM-009).
    pub fn new(bus: B) -> Self {
        M24c02 {
            bus,
            write_pending: true,
        }
    }

    pub fn bus(&self) -> &B {
        &self.bus
    }

    pub fn bus_mut(&mut self) -> &mut B {
        &mut self.bus
    }

    /// Whether the device can take a command. While a write cycle runs the device does not
    /// acknowledge its address, so this sends only the address (DS9398 §5.1.3 p.13).
    /// An address NACK means busy; any other bus error is returned (REQ-EEPROM-006).
    pub fn is_ready(&mut self) -> Result<bool, Error> {
        if !self.write_pending {
            return Ok(true);
        }
        match self.bus.write(ADDRESS, &[]) {
            Ok(()) => {
                self.write_pending = false;
                Ok(true)
            }
            Err(i2c::Error::NackAddress) => Ok(false),
            Err(e) => Err(Error::Bus(e)),
        }
    }

    /// True if `len` bytes from `offset` fit in the memory, without overflowing (REQ-EEPROM-002).
    fn in_range(offset: usize, len: usize) -> bool {
        offset <= SIZE && len <= SIZE - offset
    }

    /// Reads `buffer.len()` bytes starting at `offset`: a random address read followed by a
    /// sequential read (DS9398 §5.2.1 p.15, REQ-EEPROM-003).
    pub fn read(&mut self, offset: usize, buffer: &mut [u8]) -> Result<(), Error> {
        if !Self::in_range(offset, buffer.len()) {
            return Err(Error::OutOfRange);
        }
        if buffer.is_empty() {
            return Ok(());
        }
        if !self.is_ready()? {
            return Err(Error::Busy);
        }
        self.bus
            .write_read(ADDRESS, &[offset as u8], buffer)
            .map_err(Error::Bus)
    }

    /// Starts writing `data` at `offset` and returns how many bytes were written: at most up
    /// to the end of the 16-byte page, so the device never rolls over (REQ-EEPROM-004).
    /// Does not wait for the write cycle (REQ-EEPROM-005); call `is_ready` before the next access.
    pub fn write(&mut self, offset: usize, data: &[u8]) -> Result<usize, Error> {
        if !Self::in_range(offset, data.len()) {
            return Err(Error::OutOfRange);
        }
        if data.is_empty() {
            return Ok(0);
        }
        if !self.is_ready()? {
            return Err(Error::Busy);
        }

        let room = PAGE_SIZE - offset % PAGE_SIZE;
        let n = if data.len() < room { data.len() } else { room };

        // byte address followed by the data (DS9398 Figure 6 p.11)
        let mut frame = [0u8; PAGE_SIZE + 1];
        frame[0] = offset as u8;
        frame[1..=n].copy_from_slice(&data[..n]);

        match self.bus.write(ADDRESS, &frame[..=n]) {
            Ok(()) => {
                self.write_pending = true;
                Ok(n)
            }
            Err(i2c::Error::NackData) => Err(Error::WriteProtected),
            Err(e) => {
                // the data may have been accepted and a STOP sent, which starts tW (DS9398 p.10)
                self.write_pending = true;
                Err(Error::Bus(e))
            }
        }
    }
}

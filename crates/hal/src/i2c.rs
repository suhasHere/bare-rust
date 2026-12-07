//! # I2C Module
//!
//! I2C1 master for the STM32F405 (RM0090 Rev 21 chapter 27), standard mode 100 kHz.
//! Polling only, and every wait is bounded, so a stuck bus returns `Error::Timeout`
//! instead of hanging (specs/eeprom/spec.md REQ-I2C-003).
//!
//! The `I2c` trait mirrors embedded-hal's `write` / `write_read` so drivers such as
//! `bsp::eeprom` can be tested on the host with a fake bus (REQ-I2C-008).

#[allow(unused_imports)]
use core::ptr;

#[allow(unused_imports)]
use super::cpu;
#[allow(unused_imports)]
use super::gpio;

#[cfg(feature = "stm32f405")]
pub use super::cpu::I2C as I2C1;
#[cfg(feature = "stm32f405")]
use super::cpu::*;

/// I2C transfer errors, named after embedded-hal's `ErrorKind`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Error {
    /// The address byte was not acknowledged (no device, or the device is busy)
    NackAddress,
    /// A data byte was not acknowledged
    NackData,
    /// A status flag did not appear in time
    Timeout,
    /// Misplaced START or STOP on the bus (SR1.BERR)
    Bus,
    /// Another master won arbitration (SR1.ARLO)
    ArbitrationLost,
}

/// A blocking I2C master with 7-bit addresses (REQ-I2C-008).
pub trait I2c {
    /// Sends `bytes` to `address`. An empty slice sends only the address (ACK polling).
    fn write(&mut self, address: u8, bytes: &[u8]) -> Result<(), Error>;

    /// Sends `bytes`, then a repeated START and reads `buffer.len()` bytes (REQ-I2C-007).
    fn write_read(&mut self, address: u8, bytes: &[u8], buffer: &mut [u8]) -> Result<(), Error>;
}

/// I2C_CR2.FREQ, I2C_CCR.CCR and I2C_TRISE values.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Timing {
    pub freq_mhz: u32,
    pub ccr: u32,
    pub trise: u32,
}

/// Standard-mode timing (REQ-I2C-002): CCR = fPCLK1 / (2 x fSCL) (RM0090 Rev 21 §27.6.8 p.873),
/// TRISE = 1000 ns / tPCLK1 + 1 = FREQ + 1 (§27.6.9 p.874).
pub fn timing_for(apb1_hz: u32, bus_hz: u32) -> Timing {
    assert!(
        bus_hz > 0 && bus_hz <= 100_000,
        "only standard mode is supported"
    );
    let freq_mhz = apb1_hz / 1_000_000;
    Timing {
        freq_mhz,
        ccr: apb1_hz / (2 * bus_hz),
        trise: freq_mhz + 1,
    }
}

/// I2C1 settings as read back from the registers.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Config {
    pub timing: Timing,
    /// I2C_CR1.PE
    pub enabled: bool,
    /// I2C_CCR.F_S: true is fast mode
    pub fast_mode: bool,
}

#[cfg(feature = "stm32f405")]
const APB1_HZ: u32 = 42_000_000; // see clock.rs: AHB 168 MHz / 4

#[cfg(feature = "stm32f405")]
const BUS_HZ: u32 = 100_000; // EV19 C++ MX_I2C1_Init ClockSpeed

/// Polls per wait. At 168 MHz this is several 100 kHz byte times (90 us each).
#[cfg(feature = "stm32f405")]
const TIMEOUT_LOOPS: u32 = 100_000;

/// Reads back the I2C1 configuration.
#[cfg(feature = "stm32f405")]
pub fn read_config1() -> Config {
    Config {
        timing: Timing {
            freq_mhz: cpu::read!(I2C1.cr2[FREQ;6]),
            ccr: cpu::read!(I2C1.ccr[CCR;12]),
            trise: cpu::read!(I2C1.trise[TRISE;6]),
        },
        enabled: cpu::read!(I2C1.cr1[PE;1]) == 1,
        fast_mode: cpu::read!(I2C1.ccr[F_S;1]) == 1,
    }
}

/// I2C1 master.
#[cfg(feature = "stm32f405")]
pub struct I2c1 {
    _private: (),
}

#[cfg(feature = "stm32f405")]
impl I2c1 {
    /// Configures I2C1 as a 100 kHz standard-mode master on `scl` / `sda` (REQ-I2C-001, 002).
    #[inline(never)]
    pub fn init(scl: gpio::Pin, sda: gpio::Pin) -> I2c1 {
        // RM0090 Rev 21 §7.3.13 RCC_APB1ENR
        cpu::write!(RCC.apb1enr[I2C1EN;1], 1);

        // STM32F405 datasheet Table 9: AF4 is I2C1/2/3. I2C lines are open-drain.
        scl.alt_fun_open_drain(4);
        sda.alt_fun_open_drain(4);

        // CCR and TRISE may only be written while PE = 0 (§27.6.8 p.873, §27.6.9 p.874)
        cpu::write!(I2C1.cr1[PE;1], 0);
        let t = timing_for(APB1_HZ, BUS_HZ);
        cpu::write!(I2C1.cr2[FREQ;6], t.freq_mhz); // §27.6.2 p.866
        cpu::write!(I2C1.ccr[F_S;1], 0); // standard mode
        cpu::write!(I2C1.ccr[CCR;12], t.ccr);
        cpu::write!(I2C1.trise[TRISE;6], t.trise);
        cpu::write!(I2C1.cr1[PE;1], 1);

        I2c1 { _private: () }
    }

    /// Waits for an SR1 flag. AF becomes `nack`; ARLO and BERR become their errors
    /// (§27.6.6 p.868). Bounded by TIMEOUT_LOOPS (REQ-I2C-003).
    fn wait_sr1(&self, flag: u8, nack: Error) -> Result<(), Error> {
        for _ in 0..TIMEOUT_LOOPS {
            let sr1 = cpu::read!(I2C1.sr1);
            if sr1 & (1 << I2C1::sr1::AF) != 0 {
                return Err(nack);
            }
            if sr1 & (1 << I2C1::sr1::ARLO) != 0 {
                return Err(Error::ArbitrationLost);
            }
            if sr1 & (1 << I2C1::sr1::BERR) != 0 {
                return Err(Error::Bus);
            }
            if sr1 & (1 << flag) != 0 {
                return Ok(());
            }
        }
        Err(Error::Timeout)
    }

    /// START (or repeated START) and the address byte: EV5 then EV6 up to ADDR = 1
    /// (§27.3.3 Figures 243/244, pp.851-852). Leaves ADDR set for the caller to clear.
    fn start(&self, address: u8, read: bool) -> Result<(), Error> {
        cpu::write!(I2C1.cr1[START;1], 1);
        self.wait_sr1(I2C1::sr1::SB, Error::NackAddress)?;
        cpu::write!(I2C1.dr, ((address << 1) | read as u8) as u32);
        self.wait_sr1(I2C1::sr1::ADDR, Error::NackAddress)
    }

    /// EV6: ADDR is cleared by reading SR1 then SR2.
    fn clear_addr(&self) {
        let _ = cpu::read!(I2C1.sr1);
        let _ = cpu::read!(I2C1.sr2);
    }

    fn stop(&self) {
        cpu::write!(I2C1.cr1[STOP;1], 1);
    }

    /// Sends the data bytes, then waits for TxE and BTF (EV8_2, p.852).
    fn send(&self, bytes: &[u8]) -> Result<(), Error> {
        for &b in bytes {
            self.wait_sr1(I2C1::sr1::TxE, Error::NackData)?;
            cpu::write!(I2C1.dr, b as u32);
        }
        if !bytes.is_empty() {
            self.wait_sr1(I2C1::sr1::BTF, Error::NackData)?;
        }
        Ok(())
    }

    /// Receives into `buffer` after the read address was acknowledged (REQ-I2C-006, p.852).
    fn receive(&self, buffer: &mut [u8]) -> Result<(), Error> {
        let n = buffer.len();
        if n == 1 {
            // single byte: ACK off before clearing ADDR, STOP after
            cpu::write!(I2C1.cr1[ACK;1], 0);
            self.clear_addr();
            self.stop();
            self.wait_sr1(I2C1::sr1::RxNE, Error::NackData)?;
            buffer[0] = cpu::read!(I2C1.dr) as u8;
            return Ok(());
        }
        cpu::write!(I2C1.cr1[ACK;1], 1);
        self.clear_addr();
        for i in 0..n {
            self.wait_sr1(I2C1::sr1::RxNE, Error::NackData)?;
            buffer[i] = cpu::read!(I2C1.dr) as u8;
            if i + 2 == n {
                // after the second-last byte: NACK the last one and request STOP
                cpu::write!(I2C1.cr1[ACK;1], 0);
                self.stop();
            }
        }
        Ok(())
    }

    /// On any error: STOP, and clear the error flags (rc_w0, §27.6.6) so the next transfer starts clean.
    fn finish(&self, result: Result<(), Error>) -> Result<(), Error> {
        if result.is_err() {
            self.stop();
            cpu::write!(I2C1.sr1[AF;1], 0);
            cpu::write!(I2C1.sr1[ARLO;1], 0);
            cpu::write!(I2C1.sr1[BERR;1], 0);
        }
        result
    }
}

#[cfg(feature = "stm32f405")]
impl I2c for I2c1 {
    /// Master transmitter (REQ-I2C-005).
    fn write(&mut self, address: u8, bytes: &[u8]) -> Result<(), Error> {
        let result = self.start(address, false).and_then(|_| {
            self.clear_addr();
            self.send(bytes)
        });
        if result.is_ok() {
            self.stop();
        }
        self.finish(result)
    }

    /// Write, repeated START, read (REQ-I2C-007).
    fn write_read(&mut self, address: u8, bytes: &[u8], buffer: &mut [u8]) -> Result<(), Error> {
        let result = self
            .start(address, false)
            .and_then(|_| {
                self.clear_addr();
                self.send(bytes)
            })
            .and_then(|_| self.start(address, true))
            .and_then(|_| {
                if buffer.is_empty() {
                    self.clear_addr();
                    self.stop();
                    Ok(())
                } else {
                    self.receive(buffer)
                }
            });
        self.finish(result)
    }
}

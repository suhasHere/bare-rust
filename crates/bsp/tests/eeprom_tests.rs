//! Tests for bsp::eeprom against specs/eeprom/spec.md, using a host model of the M24C02
//! that follows ST DS9398 Rev 8: page roll-over (§5.1.2 p.12), NACK while the internal write
//! cycle runs (§5.1.3 p.13) and NACK on data bytes when Write Control is high (§2.4 p.4).
#![no_std]

#[cfg(feature = "std")]
extern crate std;

#[cfg(test)]
mod tests {
    use bsp::eeprom::{Error, M24c02, ADDRESS, PAGE_SIZE, SIZE};
    use hal::i2c::{self, I2c};
    use std::vec::Vec;

    /// Number of ACK polls a write cycle stays busy for in the model.
    const BUSY_POLLS: u32 = 3;

    struct FakeM24c02 {
        mem: [u8; 256],
        counter: u8,
        busy_polls: u32,
        write_control_high: bool,
        fail_next: Option<i2c::Error>,
        /// Accept the data (so tW starts) but report this error, like a timeout on BTF
        fail_after_write: Option<i2c::Error>,
        log: Vec<(u8, usize, usize)>, // (address, bytes written, bytes read)
    }

    impl FakeM24c02 {
        fn new() -> Self {
            FakeM24c02 {
                mem: [0xFF; 256],
                counter: 0,
                busy_polls: 0,
                write_control_high: false,
                fail_next: None,
                fail_after_write: None,
                log: Vec::new(),
            }
        }

        /// Common start of every transfer: bus fault injection, address match, busy NACK.
        fn select(&mut self, address: u8) -> Result<(), i2c::Error> {
            if let Some(e) = self.fail_next.take() {
                return Err(e);
            }
            if address != 0x50 {
                return Err(i2c::Error::NackAddress);
            }
            if self.busy_polls > 0 {
                self.busy_polls -= 1;
                return Err(i2c::Error::NackAddress);
            }
            Ok(())
        }
    }

    impl I2c for FakeM24c02 {
        fn write(&mut self, address: u8, bytes: &[u8]) -> Result<(), i2c::Error> {
            self.log.push((address, bytes.len(), 0));
            self.select(address)?;
            if bytes.is_empty() {
                return Ok(()); // ACK poll
            }
            self.counter = bytes[0];
            let data = &bytes[1..];
            if data.is_empty() {
                return Ok(());
            }
            if self.write_control_high {
                return Err(i2c::Error::NackData);
            }
            // DS9398 §5.1.2: the address wraps inside the 16-byte page
            let page = self.counter & !0x0F;
            let mut in_page = self.counter & 0x0F;
            for &b in data {
                self.mem[(page | in_page) as usize] = b;
                in_page = (in_page + 1) & 0x0F;
            }
            // DS9398 p.10: the counter points to the byte after the last modified one
            self.counter = page | in_page;
            self.busy_polls = BUSY_POLLS;
            match self.fail_after_write.take() {
                Some(e) => Err(e),
                None => Ok(()),
            }
        }

        fn write_read(
            &mut self,
            address: u8,
            bytes: &[u8],
            buffer: &mut [u8],
        ) -> Result<(), i2c::Error> {
            self.log.push((address, bytes.len(), buffer.len()));
            self.select(address)?;
            self.counter = bytes[0];
            for b in buffer.iter_mut() {
                *b = self.mem[self.counter as usize];
                self.counter = self.counter.wrapping_add(1);
            }
            Ok(())
        }
    }

    fn eeprom() -> M24c02<FakeM24c02> {
        M24c02::new(FakeM24c02::new())
    }

    /// Writes all of `data`, waiting for each write cycle like a task would across runs.
    fn write_all(e: &mut M24c02<FakeM24c02>, mut offset: usize, mut data: &[u8]) {
        while !data.is_empty() {
            while !e.is_ready().unwrap() {}
            let n = e.write(offset, data).unwrap();
            offset += n;
            data = &data[n..];
        }
        while !e.is_ready().unwrap() {}
    }

    // REQ-EEPROM-001
    #[test]
    fn uses_device_address_0x50() {
        assert_eq!(ADDRESS, 0x50);
        let mut e = eeprom();
        let mut buf = [0u8; 1];
        e.read(0, &mut buf).unwrap();
        e.write(0, &[1]).unwrap();
        assert!(e.bus().log.iter().all(|&(a, _, _)| a == 0x50));
    }

    // REQ-EEPROM-002
    #[test]
    fn out_of_range_is_rejected_without_bus_traffic() {
        assert_eq!(SIZE, 256);
        let mut e = eeprom();
        let mut buf = [0u8; 10];
        assert_eq!(e.read(250, &mut buf), Err(Error::OutOfRange));
        assert_eq!(e.read(256, &mut buf[..1]), Err(Error::OutOfRange));
        assert_eq!(e.write(255, &[1, 2]), Err(Error::OutOfRange));
        assert!(e.bus().log.is_empty());
        assert!(e.read(246, &mut buf).is_ok()); // last 10 bytes are fine
    }

    // REQ-EEPROM-003
    #[test]
    fn read_is_one_random_address_sequential_read() {
        let mut e = eeprom();
        write_all(&mut e, 40, b"hactar");
        e.bus_mut().log.clear();
        let mut buf = [0u8; 6];
        e.read(40, &mut buf).unwrap();
        assert_eq!(&buf, b"hactar");
        assert_eq!(e.bus().log, [(0x50, 1, 6)]);
    }

    // REQ-EEPROM-004: a write stops at the page end instead of rolling over
    #[test]
    fn write_stops_at_page_boundary() {
        assert_eq!(PAGE_SIZE, 16);
        let mut e = eeprom();
        let n = e.write(14, &[1, 2, 3, 4]).unwrap();
        assert_eq!(n, 2);
        assert_eq!(e.bus().mem[14..16], [1, 2]);
        assert_eq!(
            e.bus().mem[0..2],
            [0xFF, 0xFF],
            "roll-over corrupted the page start"
        );
    }

    // REQ-EEPROM-004: long writes are split into page-sized pieces that land correctly
    #[test]
    fn multi_page_write_round_trips() {
        let mut e = eeprom();
        let data: Vec<u8> = (0..50u8).collect();
        write_all(&mut e, 7, &data);
        let mut buf = [0u8; 50];
        e.read(7, &mut buf).unwrap();
        assert_eq!(&buf[..], &data[..]);
        assert_eq!(e.bus().mem[6], 0xFF);
        assert_eq!(e.bus().mem[57], 0xFF);
    }

    // REQ-EEPROM-005, REQ-EEPROM-006
    #[test]
    fn write_returns_at_once_and_busy_is_reported_until_ack() {
        let mut e = eeprom();
        assert_eq!(e.is_ready(), Ok(true)); // start-up poll (REQ-EEPROM-009)
        e.bus_mut().log.clear();
        assert_eq!(e.write(0, &[9]), Ok(1));
        assert_eq!(e.bus().log.len(), 1, "write must not poll or wait");
        assert_eq!(e.write(1, &[9]), Err(Error::Busy));
        let mut buf = [0u8; 1];
        assert_eq!(e.read(0, &mut buf), Err(Error::Busy));
        let mut polls = 0;
        while !e.is_ready().unwrap() {
            polls += 1;
        }
        assert_eq!(polls, BUSY_POLLS - 2); // two polls were spent by the Busy calls above
        assert_eq!(e.write(1, &[8]), Ok(1));
    }

    // REQ-EEPROM-007
    #[test]
    fn write_control_high_is_write_protected() {
        let mut e = eeprom();
        e.bus_mut().write_control_high = true;
        assert_eq!(e.write(3, &[1, 2]), Err(Error::WriteProtected));
        assert_eq!(e.bus().mem[3], 0xFF);
        assert_eq!(
            e.is_ready(),
            Ok(true),
            "a rejected write starts no write cycle"
        );
    }

    // REQ-EEPROM-008
    #[test]
    fn bus_errors_are_reported_and_driver_recovers() {
        let mut e = eeprom();
        e.bus_mut().fail_next = Some(i2c::Error::Timeout);
        let mut buf = [0u8; 2];
        assert_eq!(e.read(0, &mut buf), Err(Error::Bus(i2c::Error::Timeout)));
        e.bus_mut().fail_next = Some(i2c::Error::ArbitrationLost);
        assert_eq!(
            e.write(0, &[5]),
            Err(Error::Bus(i2c::Error::ArbitrationLost))
        );
        write_all(&mut e, 0, &[5, 6]);
        e.read(0, &mut buf).unwrap();
        assert_eq!(buf, [5, 6]);
    }

    // REQ-EEPROM-002: offsets so large that offset + len would overflow
    #[test]
    fn huge_offsets_are_out_of_range() {
        let mut e = eeprom();
        let mut buf = [0u8; 1];
        assert_eq!(e.read(usize::MAX, &mut buf), Err(Error::OutOfRange));
        assert_eq!(e.write(usize::MAX, &[1]), Err(Error::OutOfRange));
        assert_eq!(e.write(257, &[]), Err(Error::OutOfRange));
        assert!(e.bus().log.is_empty());
    }

    // REQ-EEPROM-006: only an address NACK means busy; other poll errors are bus errors
    #[test]
    fn ack_poll_bus_error_is_reported_not_hidden_as_busy() {
        let mut e = eeprom();
        e.write(0, &[1]).unwrap();
        e.bus_mut().fail_next = Some(i2c::Error::Timeout);
        assert_eq!(e.is_ready(), Err(Error::Bus(i2c::Error::Timeout)));
        e.bus_mut().fail_next = Some(i2c::Error::Bus);
        let mut buf = [0u8; 1];
        assert_eq!(e.read(0, &mut buf), Err(Error::Bus(i2c::Error::Bus)));
    }

    // REQ-EEPROM-009: a write that fails after the data was accepted still started tW
    #[test]
    fn failed_write_still_waits_for_the_write_cycle() {
        let mut e = eeprom();
        assert_eq!(e.is_ready(), Ok(true));
        e.bus_mut().fail_after_write = Some(i2c::Error::Timeout);
        assert_eq!(e.write(0, &[7]), Err(Error::Bus(i2c::Error::Timeout)));
        let mut buf = [0u8; 1];
        assert_eq!(e.read(0, &mut buf), Err(Error::Busy));
        while !e.is_ready().unwrap() {}
        e.read(0, &mut buf).unwrap();
        assert_eq!(buf, [7]);
    }

    // REQ-EEPROM-009: after start-up the device may still be in a write cycle
    #[test]
    fn start_up_polls_before_the_first_access() {
        let mut fake = FakeM24c02::new();
        fake.busy_polls = 2; // a reset happened during tW
        let mut e = M24c02::new(fake);
        let mut buf = [0u8; 1];
        assert_eq!(e.read(0, &mut buf), Err(Error::Busy));
        assert_eq!(e.read(0, &mut buf), Err(Error::Busy));
        assert!(e.read(0, &mut buf).is_ok());
    }
}

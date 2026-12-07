//! Tests for bsp::es8311 against specs/audio/spec.md, using a host model of the ES8311 that
//! follows the datasheet (Everest ES8311 DS Rev 8.0): address 0011 00 CE (§5 p.8), one-byte
//! register writes (Table 1 p.8), register reads with a repeated START (Table 2 p.9), the
//! register defaults (§8 pp.14-29) and the read-only chip ID registers 0xFD/0xFE (p.29).
#![no_std]

#[cfg(feature = "std")]
extern crate std;

#[cfg(test)]
mod tests {
    use bsp::es8311::{Error, Es8311, ADDRESS, INIT_SEQUENCE};
    use hal::i2c::{self, I2c};
    use std::vec::Vec;

    #[derive(Debug, PartialEq)]
    enum Transfer {
        Write(u8, Vec<u8>),
        WriteRead(u8, Vec<u8>, usize),
    }

    struct FakeEs8311 {
        regs: [u8; 256],
        /// A register that ignores writes, to make a verify fail
        stuck: Option<u8>,
        fail_next: Option<i2c::Error>,
        log: Vec<Transfer>,
    }

    /// Register defaults from the DS §8 headings, pp.14-29. Unlisted registers default to 0.
    fn defaults() -> [u8; 256] {
        let mut r = [0u8; 256];
        let listed: [(u8, u8); 18] = [
            (0x00, 0x1F),
            (0x03, 0x10),
            (0x04, 0x10),
            (0x06, 0x03),
            (0x08, 0xFF),
            (0x0C, 0x20),
            (0x0D, 0xFC),
            (0x0E, 0x6A),
            (0x10, 0x13),
            (0x11, 0x7C),
            (0x12, 0x02),
            (0x13, 0x40),
            (0x14, 0x10),
            (0x16, 0x04),
            (0x1B, 0x0C),
            (0x1C, 0x4C),
            (0x37, 0x08),
            (0xFD, 0x83),
        ];
        for (reg, value) in listed {
            r[reg as usize] = value;
        }
        r[0xFE] = 0x11;
        r
    }

    /// 0xFC to 0xFF are flag and chip ID registers, read only (DS p.29).
    fn read_only(reg: u8) -> bool {
        reg >= 0xFC
    }

    impl FakeEs8311 {
        fn new() -> Self {
            FakeEs8311 {
                regs: defaults(),
                stuck: None,
                fail_next: None,
                log: Vec::new(),
            }
        }

        fn select(&mut self, address: u8) -> Result<(), i2c::Error> {
            if let Some(e) = self.fail_next.take() {
                return Err(e);
            }
            if address != 0x18 {
                return Err(i2c::Error::NackAddress);
            }
            Ok(())
        }

        fn writes(&self) -> Vec<(u8, u8)> {
            let mut out = Vec::new();
            for t in &self.log {
                if let Transfer::Write(_, bytes) = t {
                    out.push((bytes[0], bytes[1]));
                }
            }
            out
        }
    }

    impl I2c for FakeEs8311 {
        fn write(&mut self, address: u8, bytes: &[u8]) -> Result<(), i2c::Error> {
            self.log.push(Transfer::Write(address, bytes.to_vec()));
            self.select(address)?;
            if bytes.len() != 2 {
                return Ok(()); // only Table 1 writes change registers in this model
            }
            let (reg, value) = (bytes[0], bytes[1]);
            if read_only(reg) || self.stuck == Some(reg) {
                return Ok(());
            }
            self.regs[reg as usize] = value;
            Ok(())
        }

        fn write_read(
            &mut self,
            address: u8,
            bytes: &[u8],
            buffer: &mut [u8],
        ) -> Result<(), i2c::Error> {
            self.log
                .push(Transfer::WriteRead(address, bytes.to_vec(), buffer.len()));
            self.select(address)?;
            buffer[0] = self.regs[bytes[0] as usize];
            Ok(())
        }
    }

    fn codec() -> Es8311<FakeEs8311> {
        Es8311::new(FakeEs8311::new())
    }

    /// Runs the whole init sequence and returns the waits it asked for.
    /// Bounded: a driver whose init never ends fails here instead of growing `waits`
    /// until the host runs out of memory (a mutant of init_step did exactly that).
    fn run_init(c: &mut Es8311<FakeEs8311>) -> Result<Vec<u32>, Error> {
        let mut waits = Vec::new();
        for i in 0..=INIT_SEQUENCE.len() {
            match c.init_step(i)? {
                Some(wait) => waits.push(wait),
                None => return Ok(waits),
            }
        }
        panic!("init_step did not end after {} steps", INIT_SEQUENCE.len());
    }

    /// The init table of spec REQ-AUDIO-005: (register, value).
    const EXPECTED: [(u8, u8); 26] = [
        (0x00, 0x3F),
        (0x00, 0x20),
        (0x02, 0x98),
        (0x03, 0x10),
        (0x04, 0x10),
        (0x05, 0x00),
        (0x06, 0x54),
        (0x07, 0x05),
        (0x08, 0xDB),
        (0x01, 0x3F),
        (0x09, 0x11),
        (0x0A, 0x11),
        (0x0D, 0x05),
        (0x0D, 0x06),
        (0x0E, 0x0A),
        (0x0F, 0x00),
        (0x13, 0x10),
        (0x14, 0x10),
        (0x16, 0x04),
        (0x17, 0xE0),
        (0x12, 0x01),
        (0x31, 0x00),
        (0x32, 0xAF),
        (0x37, 0x08),
        (0x44, 0x00),
        (0x00, 0xC0),
    ];

    // REQ-AUDIO-001
    #[test]
    fn uses_address_0x18() {
        assert_eq!(ADDRESS, 0x18);
        let mut c = codec();
        c.write_register(0x32, 1).unwrap();
        c.read_register(0x32).unwrap();
        run_init(&mut c).unwrap();
        for t in &c.bus().log {
            match *t {
                Transfer::Write(a, _) | Transfer::WriteRead(a, _, _) => assert_eq!(a, 0x18),
            }
        }
    }

    // REQ-AUDIO-002
    #[test]
    fn register_write_is_one_two_byte_write() {
        let mut c = codec();
        c.write_register(0x32, 0xAF).unwrap();
        assert_eq!(c.bus().log, [Transfer::Write(0x18, std::vec![0x32, 0xAF])]);
        assert_eq!(c.bus().regs[0x32], 0xAF);
    }

    // REQ-AUDIO-003
    #[test]
    fn register_read_is_one_write_read_of_one_byte() {
        let mut c = codec();
        assert_eq!(c.read_register(0xFD), Ok(0x83));
        assert_eq!(c.read_register(0xFE), Ok(0x11));
        assert_eq!(c.read_register(0x0E), Ok(0x6A));
        assert_eq!(
            c.bus().log[0],
            Transfer::WriteRead(0x18, std::vec![0xFD], 1)
        );
        assert_eq!(c.bus().log.len(), 3);
    }

    // REQ-AUDIO-004
    #[test]
    fn verified_write_writes_then_reads_back() {
        let mut c = codec();
        assert_eq!(c.write_verify(0x17, 0xE0), Ok(()));
        assert_eq!(
            c.bus().log,
            [
                Transfer::Write(0x18, std::vec![0x17, 0xE0]),
                Transfer::WriteRead(0x18, std::vec![0x17], 1),
            ]
        );
    }

    // REQ-AUDIO-004: a read-only register does not take the value
    #[test]
    fn verified_write_reports_a_mismatch() {
        let mut c = codec();
        assert_eq!(
            c.write_verify(0xFD, 0x00),
            Err(Error::Verify {
                reg: 0xFD,
                wrote: 0x00,
                read: 0x83
            })
        );
        c.bus_mut().stuck = Some(0x06);
        assert_eq!(
            c.write_verify(0x06, 0x54),
            Err(Error::Verify {
                reg: 0x06,
                wrote: 0x54,
                read: 0x03
            })
        );
    }

    // REQ-AUDIO-005
    #[test]
    fn init_sequence_matches_the_spec_table() {
        assert_eq!(INIT_SEQUENCE.len(), EXPECTED.len());
        for (i, step) in INIT_SEQUENCE.iter().enumerate() {
            assert_eq!((step.reg, step.value), EXPECTED[i], "step {}", i);
        }
    }

    // REQ-AUDIO-005: every step is written in order and verified
    #[test]
    fn init_writes_and_verifies_every_step_in_order() {
        let mut c = codec();
        run_init(&mut c).unwrap();
        assert_eq!(c.bus().writes(), EXPECTED);
        assert_eq!(c.bus().log.len(), 2 * EXPECTED.len());
        for (i, &(reg, _)) in EXPECTED.iter().enumerate() {
            assert_eq!(
                c.bus().log[2 * i + 1],
                Transfer::WriteRead(0x18, std::vec![reg], 1),
                "step {} is not verified",
                i
            );
        }
        assert_eq!(c.bus().regs[0x00], 0xC0);
        assert_eq!(c.bus().regs[0x0D], 0x06);
        assert_eq!(c.bus().regs[0x32], 0xAF);
    }

    // REQ-AUDIO-006
    #[test]
    fn init_steps_return_the_c_plus_plus_waits() {
        let mut expected = [1u32; 26];
        expected[0] = 20;
        expected[1] = 0;
        expected[24] = 20;
        expected[25] = 20;
        let mut c = codec();
        let waits = run_init(&mut c).unwrap();
        assert_eq!(waits, expected);
        for (i, step) in INIT_SEQUENCE.iter().enumerate() {
            assert_eq!(step.wait_ms, expected[i], "step {}", i);
        }
        assert_eq!(waits.iter().sum::<u32>(), 82);
    }

    // REQ-AUDIO-006: reset is step 0
    #[test]
    fn reset_writes_0x3f_and_asks_for_20_ms() {
        let mut c = codec();
        assert_eq!(c.reset(), Ok(20));
        assert_eq!(c.bus().regs[0x00], 0x3F);
        assert_eq!(c.bus().writes(), [(0x00, 0x3F)]);
    }

    // REQ-AUDIO-007
    #[test]
    fn init_stops_at_the_first_failure_and_can_restart() {
        let mut c = codec();
        c.bus_mut().stuck = Some(0x06);
        let err = run_init(&mut c).unwrap_err();
        assert_eq!(
            err,
            Error::Verify {
                reg: 0x06,
                wrote: 0x54,
                read: 0x03
            }
        );
        assert_eq!(
            c.bus().writes().len(),
            7,
            "init went on after step 6 failed"
        );

        c.bus_mut().stuck = None;
        c.bus_mut().log.clear();
        run_init(&mut c).unwrap();
        assert_eq!(c.bus().writes(), EXPECTED);
    }

    // REQ-AUDIO-007
    #[test]
    fn step_past_the_end_is_done_without_bus_traffic() {
        let mut c = codec();
        assert_eq!(c.init_step(26), Ok(None));
        assert_eq!(c.init_step(usize::MAX), Ok(None));
        assert!(c.bus().log.is_empty());
        assert_eq!(c.init_step(25), Ok(Some(20)));
    }

    // REQ-AUDIO-008
    #[test]
    fn bus_errors_are_returned() {
        let mut c = codec();
        c.bus_mut().fail_next = Some(i2c::Error::Timeout);
        assert_eq!(
            c.write_register(0x01, 0),
            Err(Error::Bus(i2c::Error::Timeout))
        );
        c.bus_mut().fail_next = Some(i2c::Error::NackAddress);
        assert_eq!(
            c.read_register(0x01),
            Err(Error::Bus(i2c::Error::NackAddress))
        );
        c.bus_mut().fail_next = Some(i2c::Error::ArbitrationLost);
        assert_eq!(c.init_step(0), Err(Error::Bus(i2c::Error::ArbitrationLost)));
        c.bus_mut().fail_next = Some(i2c::Error::Bus);
        assert_eq!(c.reset(), Err(Error::Bus(i2c::Error::Bus)));
        assert_eq!(c.reset(), Ok(20), "driver recovers after a bus error");
    }

    // REQ-AUDIO-008: an error on the read-back is a bus error, not a mismatch
    #[test]
    fn bus_error_on_read_back_is_returned() {
        struct FailReads(FakeEs8311);
        impl I2c for FailReads {
            fn write(&mut self, a: u8, b: &[u8]) -> Result<(), i2c::Error> {
                self.0.write(a, b)
            }
            fn write_read(&mut self, _: u8, _: &[u8], _: &mut [u8]) -> Result<(), i2c::Error> {
                Err(i2c::Error::NackData)
            }
        }
        let mut c = Es8311::new(FailReads(FakeEs8311::new()));
        assert_eq!(
            c.write_verify(0x32, 0xAF),
            Err(Error::Bus(i2c::Error::NackData))
        );
        assert_eq!(c.bus().0.regs[0x32], 0xAF);
    }

    // REQ-AUDIO-008, REQ-AUDIO-010: with no codec on the bus every call fails cleanly
    #[test]
    fn no_device_fails_without_panic() {
        struct Empty;
        impl I2c for Empty {
            fn write(&mut self, _: u8, _: &[u8]) -> Result<(), i2c::Error> {
                Err(i2c::Error::NackAddress)
            }
            fn write_read(&mut self, _: u8, _: &[u8], _: &mut [u8]) -> Result<(), i2c::Error> {
                Err(i2c::Error::NackAddress)
            }
        }
        let mut c = Es8311::new(Empty);
        let nack = Err(Error::Bus(i2c::Error::NackAddress));
        assert_eq!(c.init_step(0).map(|_| ()), nack);
        assert_eq!(c.read_register(0xFD).map(|_| ()), nack);
    }

    const IOC: &str = include_str!("../../../docs/board/hactar19-ioc.md");

    /// Value cell of the `key` row in `section` of hactar19-ioc.md.
    fn ioc(section: &str, key: &str) -> &'static str {
        let mut in_section = false;
        for line in IOC.lines() {
            if line.starts_with('#') {
                in_section = line.trim_start_matches('#').trim() == section;
                continue;
            }
            let cells: Vec<&str> = line.split('|').map(str::trim).collect();
            if in_section && cells.len() > 2 && cells[1] == key {
                return cells[2];
            }
        }
        panic!("{} not found in {} of hactar19-ioc.md", key, section);
    }

    /// Value the init sequence leaves in `reg`.
    fn final_value(reg: u8) -> u8 {
        let mut value = None;
        for step in INIT_SEQUENCE.iter() {
            if step.reg == reg {
                value = Some(step.value);
            }
        }
        value.expect("register not in the init sequence")
    }

    // REQ-AUDIO-009
    #[test]
    fn clocks_match_ev19() {
        let mclk: u32 = ioc("Clocks (RCC)", "HSE_VALUE").parse().unwrap();
        assert_eq!(mclk, 12_000_000);

        // DS p.16: LRCK = MCLK / (DIV_LRCK + 1), DIV_LRCK = 0x07[3:0] : 0x08[7:0]
        let div_lrck = ((final_value(0x07) as u32 & 0x0F) << 8) | final_value(0x08) as u32;
        assert_eq!(ioc("I2S3", "AudioFreq"), "I2S_AUDIOFREQ_8K");
        assert_eq!(mclk / (div_lrck + 1), 8_000);
        assert_eq!(mclk % (div_lrck + 1), 0);

        // DS p.16: DIV_BCLK = 20 is MCLK / 22; two 32-bit slots per frame need 64 x LRCK
        assert_eq!(final_value(0x06) & 0x1F, 20);
        assert!(mclk / 22 >= 64 * 8_000);

        // DS p.14-15: MCLK from the MCLK pin and turned on
        assert_eq!(final_value(0x01) & 0x80, 0);
        assert_eq!(final_value(0x01) & 0x20, 0x20);
    }

    // REQ-AUDIO-009
    #[test]
    fn serial_port_matches_the_stm32_i2s3_slave() {
        // DS p.14: MSC = 1 is serial port master; the STM32 side is the slave
        assert_eq!(ioc("I2S3", "VirtualMode"), "I2S_MODE_SLAVE");
        assert_eq!(final_value(0x00) & 0x40, 0x40);
        // DS p.17: FMT = 1 is left justified, which is the STM32 MSB standard
        assert_eq!(ioc("I2S3", "Standard"), "I2S_STANDARD_MSB");
        assert_eq!(final_value(0x09) & 0x03, 1);
        assert_eq!(final_value(0x0A) & 0x03, 1);
        // DS p.17: WL = 4 is a 32-bit word, carrying 16-bit data (16B_EXTENDED)
        assert_eq!(ioc("I2S3", "DataFormat"), "I2S_DATAFORMAT_16B_EXTENDED");
        assert_eq!((final_value(0x09) >> 2) & 0x07, 4);
        assert_eq!((final_value(0x0A) >> 2) & 0x07, 4);
    }
}

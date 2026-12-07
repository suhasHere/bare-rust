#![no_std]

#[cfg(feature = "std")]
extern crate std;

#[cfg(test)]
mod tests {
    use hal::i2c::{timing_for, Error, I2c, I2c1, Timing};
    use hal::{cpu, gpio};

    const APB1_HZ: u32 = 42_000_000;

    /// Boots the simulated MCU and returns an initialized I2C1 on the EV19 pins.
    fn boot() -> I2c1 {
        hal::init(16_000_000);
        I2c1::init(gpio::Pin(cpu::GPIOB, 6), gpio::Pin(cpu::GPIOB, 7))
    }

    // REQ-I2C-002. RM0090 Rev 21 §27.6.8 p.873 (CCR), §27.6.9 p.874 (TRISE), §27.6.2 p.866 (FREQ)
    #[test]
    fn standard_mode_timing_for_42_mhz_apb1() {
        assert_eq!(
            timing_for(APB1_HZ, 100_000),
            Timing {
                freq_mhz: 42,
                ccr: 210,
                trise: 43
            }
        );
    }

    // REQ-I2C-002: the registers hold the computed values after init
    #[test]
    fn init_programs_timing_and_enables_peripheral() {
        let _bus = boot();
        let c = hal::i2c::read_config1();
        assert_eq!(c.timing, timing_for(APB1_HZ, 100_000));
        assert!(c.enabled, "PE must be 1");
        assert!(!c.fast_mode, "F/S must be 0 (standard mode)");
    }

    // REQ-I2C-001. STM32F405 datasheet Table 9 pp.62-63: I2C1 is AF4 on PB6/PB7
    #[test]
    fn pins_are_af4_open_drain() {
        let _bus = boot();
        for pin in [gpio::Pin(cpu::GPIOB, 6), gpio::Pin(cpu::GPIOB, 7)] {
            assert_eq!(pin.alternate_function(), Some(4));
            assert!(pin.is_open_drain());
        }
    }

    // REQ-I2C-003: on the host nothing ever sets SB, so every transfer must time out, not hang
    #[test]
    fn transfers_time_out_instead_of_hanging() {
        let mut bus = boot();
        assert_eq!(bus.write(0x50, &[0x00, 0xAB]), Err(Error::Timeout));
        assert_eq!(bus.write(0x50, &[]), Err(Error::Timeout));
        let mut buf = [0u8; 4];
        assert_eq!(bus.write_read(0x50, &[0x00], &mut buf), Err(Error::Timeout));
    }

    /// Pointer to I2C1_SR1 in the simulator's register map.
    fn sr1() -> *mut u32 {
        unsafe { core::ptr::addr_of_mut!((*cpu::I2C1).sr1) }
    }

    /// The driver left I2C1 configured and idle: no START or STOP pending, timing intact.
    fn assert_recovered() {
        let c = hal::i2c::read_config1();
        assert!(!c.start_pending, "START must not stay pending");
        assert!(!c.stop_pending, "STOP must not stay pending");
        assert!(c.enabled);
        assert_eq!(c.timing, timing_for(APB1_HZ, 100_000));
    }

    // REQ-I2C-003, REQ-I2C-009: after a timeout the peripheral is reset and reprogrammed
    #[test]
    fn timeout_resets_the_peripheral() {
        let mut bus = boot();
        assert_eq!(bus.write(0x50, &[0x00]), Err(Error::Timeout));
        assert_recovered();
        // and it is still usable: the next transfer fails cleanly again
        assert_eq!(bus.write(0x50, &[0x00]), Err(Error::Timeout));
        assert_recovered();
    }

    // REQ-I2C-004, REQ-I2C-009: an address NACK ends the transfer and clears AF
    #[test]
    fn address_nack_is_reported_and_cleared() {
        let mut bus = boot();
        hal::cpu::write_reg(sr1(), 1 << hal::i2c::I2C1::sr1::AF);
        assert_eq!(bus.write(0x50, &[]), Err(Error::NackAddress));
        assert_eq!(
            hal::cpu::read_reg(sr1()) & (1 << hal::i2c::I2C1::sr1::AF),
            0
        );
        assert_recovered();
    }

    // REQ-I2C-003: arbitration loss is reported and the peripheral recovers
    #[test]
    fn arbitration_loss_is_reported_and_recovered() {
        let mut bus = boot();
        hal::cpu::write_reg(sr1(), 1 << hal::i2c::I2C1::sr1::ARLO);
        let mut buf = [0u8; 2];
        assert_eq!(
            bus.write_read(0x50, &[0], &mut buf),
            Err(Error::ArbitrationLost)
        );
        assert_eq!(
            hal::cpu::read_reg(sr1()) & (1 << hal::i2c::I2C1::sr1::ARLO),
            0
        );
        assert_recovered();
    }
}

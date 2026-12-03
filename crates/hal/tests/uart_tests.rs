#![no_std]

#[cfg(feature = "std")]
extern crate std;

#[cfg(test)]
mod tests {
    use hal::uart::{brr_for, init1, init1_with, read_config1, Parity};
    use hal::{cpu, gpio};

    const APB2_HZ: u64 = 84_000_000;

    /// Boots the simulated MCU (the register map only exists after hal::init) and
    /// returns the USART1 pins.
    fn pins() -> (gpio::Pin, gpio::Pin) {
        hal::init(16_000_000);
        (gpio::Pin(cpu::GPIOA, 9), gpio::Pin(cpu::GPIOA, 10))
    }

    // REQ-EV19-011. RM0090 Rev 21 §30.3.4: USARTDIV = fCK / (16 x baud)
    #[test]
    fn brr_matches_hand_calculation() {
        assert_eq!(brr_for(APB2_HZ, 115_200), (45, 9)); // 45.57
        assert_eq!(brr_for(APB2_HZ, 460_800), (11, 6)); // 11.39
        assert_eq!(brr_for(APB2_HZ, 1_000_000), (5, 4)); // 5.25, exact
    }

    // REQ-EV19-011. RM0090 Rev 21 §30.3.4 p.982 examples: the fraction rounds to the nearest
    // 1/16 (25.62 -> 25 + 10/16) and carries into the mantissa (50.99 -> 51 + 0/16)
    #[test]
    fn brr_fraction_rounds_and_carries() {
        assert_eq!(brr_for(APB2_HZ, 204_918), (25, 10)); // USARTDIV 25.62
        assert_eq!(brr_for(APB2_HZ, 102_961), (51, 0)); // USARTDIV 50.99
    }

    // REQ-EV19-011. RM0090 Rev 21 §30.6.3: DIV_Mantissa is 12 bits
    #[test]
    #[should_panic]
    fn brr_rejects_mantissa_overflow() {
        brr_for(APB2_HZ, 1_000); // USARTDIV 5250 > 4095
    }

    // REQ-EV19-010, REQ-EV19-011. RM0090 Rev 21 §30.6.4 p.1014: M=1 (9-bit word),
    // PCE=1, PS=0 give 8 data bits plus even parity
    #[test]
    fn ev19_console_is_8e1_at_1_mbaud() {
        let (tx, rx) = pins();
        init1_with(1_000_000, Parity::Even, tx, rx);
        let c = read_config1();
        assert!(c.nine_bit_word, "M must be 1");
        assert!(c.parity_enabled, "PCE must be 1");
        assert!(!c.odd_parity, "PS must be 0 (even)");
        assert_eq!((c.mantissa, c.fraction), (5, 4));
    }

    // REQ-EV19-032: other boards keep 8N1, even after an 8E1 init
    #[test]
    fn default_init_is_8n1() {
        let (tx, rx) = pins();
        init1_with(1_000_000, Parity::Even, tx, rx);
        init1(115_200, tx, rx);
        let c = read_config1();
        assert!(!c.nine_bit_word, "M must be back to 0");
        assert!(!c.parity_enabled, "PCE must be 0");
        assert_eq!((c.mantissa, c.fraction), (45, 9));
    }
}

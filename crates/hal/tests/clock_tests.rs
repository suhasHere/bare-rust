#![no_std]

#[cfg(feature = "std")]
extern crate std;

#[cfg(test)]
mod tests {
    use hal::clock::{pll_config, PllConfig};

    const MHZ: u32 = 1_000_000;
    const SUPPORTED_HSE: [u32; 3] = [12 * MHZ, 16 * MHZ, 24 * MHZ]; // EV19, blinkA, hactar12

    fn config(hse: u32) -> PllConfig {
        pll_config(hse).expect("HSE frequency should be supported")
    }

    // REQ-EV19-003. RM0090 Rev 21 §7.3.2 p.229: VCO input 1 to 2 MHz, 2 MHz recommended; 2 <= PLLM <= 63
    #[test]
    fn vco_input_is_2_mhz() {
        for hse in SUPPORTED_HSE {
            let c = config(hse);
            assert!(c.m >= 2 && c.m <= 63, "PLLM {} for HSE {}", c.m, hse);
            assert_eq!(c.vco_input_hz(hse), 2 * MHZ, "HSE {}", hse);
        }
    }

    // REQ-EV19-003. RM0090 Rev 21 §7.3.2 p.229: VCO output 100 to 432 MHz; 50 <= PLLN <= 432
    #[test]
    fn vco_output_is_in_range() {
        for hse in SUPPORTED_HSE {
            let c = config(hse);
            let vco = c.vco_output_hz(hse);
            assert!(
                vco >= 100 * MHZ && vco <= 432 * MHZ,
                "VCO {} for HSE {}",
                vco,
                hse
            );
        }
    }

    // REQ-EV19-002. STM32F405 maximum system clock is 168 MHz
    #[test]
    fn sysclk_is_168_mhz() {
        for hse in SUPPORTED_HSE {
            assert_eq!(config(hse).sysclk_hz(hse), 168 * MHZ, "HSE {}", hse);
        }
    }

    // REQ-EV19-002, REQ-EV19-003. RM0090 Rev 21 §7.3.2 p.228: USB OTG FS needs 48 MHz; RNG and SDIO need <= 48 MHz
    #[test]
    fn pll48_clock_is_48_mhz() {
        for hse in SUPPORTED_HSE {
            let c = config(hse);
            assert!(c.q >= 2 && c.q <= 15, "PLLQ {}", c.q);
            assert_eq!(c.pll48_hz(hse), 48 * MHZ, "HSE {}", hse);
        }
    }

    #[test]
    fn unsupported_hse_is_rejected() {
        assert!(pll_config(8 * MHZ).is_none());
        assert!(pll_config(25 * MHZ).is_none());
    }

    // REQ-EV19-001. RM0090 Rev 21 §7.3.1 p.227: HSEBYP selects an external clock instead of a crystal.
    // Each hal::init_hse starts the simulator from reset, so HSE is off when HSEBYP is written.
    #[test]
    fn init_with_bypass_sets_hsebyp() {
        hal::init_hse(12 * MHZ, true);
        assert!(hal::clock::hse_bypassed());
        hal::init_hse(16 * MHZ, false);
        assert!(!hal::clock::hse_bypassed());
    }

    // REQ-EV19-001. RM0090 Rev 21 §7.3.1 p.227: "The HSEBYP bit can be written only if the HSE
    // oscillator is disabled." Re-running clock init with HSE on must fail loudly, not be ignored.
    #[test]
    #[should_panic]
    fn changing_bypass_with_hse_running_panics() {
        hal::init_hse(12 * MHZ, true); // HSE now on, in bypass
        hal::clock::init(12 * MHZ, false); // no reset in between
    }
}

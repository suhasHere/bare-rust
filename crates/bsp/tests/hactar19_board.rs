//! Conformance of `board-hactar19` with specs/board-hactar19/spec.md.
//! Pins and settings are checked against docs/board/hactar19-ioc.md, which is generated
//! from the EV19 CubeMX project, so a regenerated reference that disagrees fails here.
//! REQ-EV19-030 (EV19 firmware builds) is checked by `make build-19` in CI and check-all.
#![no_std]
#![cfg(feature = "board-hactar19")]

#[cfg(feature = "std")]
extern crate std;

#[cfg(test)]
mod tests {
    use bsp::board::info;
    use hal::{cpu, gpio, uart};

    const IOC: &str = include_str!("../../../docs/board/hactar19-ioc.md");

    /// First five cells of the markdown table row whose first or second cell is `key`,
    /// within `section`. Pin rows are: Pin, Label, Signal, Mode, Pull.
    fn row<'a>(section: &str, key: &str) -> [&'a str; 5]
    where
        'static: 'a,
    {
        let mut in_section = false;
        for line in IOC.lines() {
            if line.starts_with('#') {
                in_section = line.trim_start_matches('#').trim() == section;
                continue;
            }
            if !in_section || !line.starts_with('|') {
                continue;
            }
            // keep empty cells so columns stay aligned; drop the edges outside the first and last |
            let mut cells = line.split('|').map(str::trim).skip(1);
            let mut out = [""; 5];
            for cell in out.iter_mut() {
                *cell = cells.next().unwrap_or("");
            }
            if out[0] == key || out[1] == key {
                return out;
            }
        }
        panic!(
            "{} not found in section {} of hactar19-ioc.md",
            key, section
        );
    }

    /// Pin name ("PC6") for a label ("UI_LED_R") from the generated pin table.
    fn ioc_pin(label: &str) -> &'static str {
        row("Pins", label)[0]
    }

    fn name(pin: gpio::Pin) -> std::string::String {
        let port = if pin.0 == cpu::GPIOA {
            'A'
        } else if pin.0 == cpu::GPIOB {
            'B'
        } else if pin.0 == cpu::GPIOC {
            'C'
        } else {
            '?'
        };
        std::format!("P{}{}", port, pin.1)
    }

    fn check(label: &str, pin: gpio::Pin) {
        assert_eq!(
            name(pin),
            ioc_pin(label),
            "{} does not match hactar19-ioc.md",
            label
        );
    }

    // REQ-EV19-020
    #[test]
    fn existing_driver_pins_match_the_ev19_reference() {
        check("UI_LED_R", info::LED_RED_PIN);
        check("UI_LED_G", info::LED_GREEN_PIN);
        check("UI_LED_B", info::LED_BLUE_PIN);
        check("PTT_BTN", info::PTT_BUTTON);
        check("PTT_AI_BTN", info::AI_BUTTON);
        check("UI_TX1_MGMT", info::CONSOLE_TX);
        check("UI_RX1_MGMT", info::CONSOLE_RX);
        check("DISP_CS", info::DISP_CS);
        check("DISP_DC", info::DISP_DC);
        check("DISP_RST", info::DISP_NRST);
        check("DISP_BL", info::DISP_BL);
        check("SPI1_CLK", info::DISP_SCL);
        check("SPI1_MOSI", info::DISP_SDA);
    }

    // REQ-EV19-020
    #[test]
    fn new_driver_pins_match_the_ev19_reference() {
        let cols = ["KB_COL1", "KB_COL2", "KB_COL3", "KB_COL4", "KB_COL5"];
        for (i, label) in cols.iter().enumerate() {
            check(label, info::KB_COLS[i]);
        }
        let rows = [
            "KB_ROW1", "KB_ROW2", "KB_ROW3", "KB_ROW4", "KB_ROW5", "KB_ROW6", "KB_ROW7",
        ];
        for (i, label) in rows.iter().enumerate() {
            check(label, info::KB_ROWS[i]);
        }
        check("UI_TX2_NET", info::NET_TX);
        check("UI_RX2_NET", info::NET_RX);
        check("UI_READY", info::UI_READY);
        check("NET_READY", info::NET_READY);
        check("UI_SCL1", info::I2C1_SCL);
        check("UI_SDA1", info::I2C1_SDA);
        check("VOLUME_UP", info::VOLUME_UP);
        check("PLUG_DETECT", info::PLUG_DETECT);
    }

    // REQ-EV19-021 (LED polarity comes from led_control.cc, which the ioc does not record)
    #[test]
    fn leds_are_active_low() {
        assert!(info::LEDS_INVERTED);
    }

    // REQ-EV19-022
    #[test]
    fn button_pulls_match_the_ev19_reference() {
        assert!(info::HAS_PTT_BUTTON && info::HAS_AI_BUTTON);
        assert_eq!(row("Pins", "PTT_BTN")[2], "GPIO_Input");
        assert_eq!(
            row("Pins", "PTT_BTN")[4] == "PULLUP",
            info::PTT_BUTTON_PULL_UP
        );
        assert_eq!(
            row("Pins", "PTT_AI_BTN")[4] == "PULLUP",
            info::AI_BUTTON_PULL_UP
        );
    }

    // REQ-EV19-023
    #[test]
    fn debug_init_leaves_debug1_pin_alone() {
        assert_eq!(info::NUM_DEBUG_PINS, 0);
        hal::init_hse(info::CLOCK_HSE_FREQ, info::CLOCK_HSE_BYPASS);
        bsp::debug::Debug::new().init();
        assert!(!info::DEBUG1_PIN.is_output());
    }

    /// Columns are hi-Z: input mode, no pull (REQ-KEY-001, REQ-KEY-002).
    fn assert_columns_hi_z() {
        for pin in info::KB_COLS.iter() {
            assert!(!pin.is_output(), "unselected columns must not drive");
            assert!(
                !pin.is_pull_down() && !pin.is_pull_up(),
                "columns must float"
            );
        }
    }

    // REQ-KEY-002: after init, columns are hi-Z and rows are pull-down inputs
    #[test]
    fn keyboard_init_configures_the_matrix_pins() {
        hal::init_hse(info::CLOCK_HSE_FREQ, info::CLOCK_HSE_BYPASS);
        bsp::keyboard::Keyboard::new().init();
        assert_columns_hi_z();
        for pin in info::KB_ROWS.iter() {
            assert!(!pin.is_output());
            assert!(pin.is_pull_down(), "rows need pull-downs");
        }
        // REQ-KEY-032
        assert!(bsp::keyboard::HAS_MATRIX);
    }

    // REQ-KEY-001: a scan leaves every column hi-Z again
    #[test]
    fn scan_returns_columns_to_hi_z() {
        hal::init_hse(info::CLOCK_HSE_FREQ, info::CLOCK_HSE_BYPASS);
        let mut kb = bsp::keyboard::Keyboard::new();
        kb.init();
        kb.scan(hal::timer::MicroSeconds::new(0));
        assert_columns_hi_z();
    }

    // REQ-EV19-002
    #[test]
    fn pll_matches_the_ev19_reference() {
        let pll = hal::clock::pll_config(info::CLOCK_HSE_FREQ).expect("supported HSE");
        let field = |k: &str| -> u32 { row("Clocks (RCC)", k)[1].parse().unwrap() };
        assert_eq!(pll.m, field("PLLM"));
        assert_eq!(pll.n, field("PLLN"));
        assert_eq!(pll.q, field("PLLQ"));
        assert_eq!(
            pll.sysclk_hz(info::CLOCK_HSE_FREQ),
            field("SYSCLKFreq_VALUE")
        );
        assert_eq!(
            pll.pll48_hz(info::CLOCK_HSE_FREQ),
            field("48MHZClocksFreq_Value")
        );
    }

    // REQ-EV19-001
    #[test]
    fn clock_matches_the_ev19_reference() {
        let hse: u32 = row("Clocks (RCC)", "HSE_VALUE")[1].parse().unwrap();
        assert_eq!(info::CLOCK_HSE_FREQ, hse);
        assert!(info::CLOCK_HSE_BYPASS);
    }

    // REQ-EV19-010
    #[test]
    fn console_matches_the_ev19_reference() {
        let baud: u64 = row("USART1", "BaudRate")[1].parse().unwrap();
        assert_eq!(info::CONSOLE_BAUD, baud);
        assert_eq!(row("USART1", "Parity")[1], "PARITY_EVEN");
        // 9-bit word = 8 data bits + parity
        assert_eq!(row("USART1", "WordLength")[1], "WORDLENGTH_9B");
        assert_eq!(info::CONSOLE_PARITY, uart::Parity::Even);
    }
}

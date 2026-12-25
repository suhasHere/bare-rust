//! # Board Module
//!
//! This module provides board-specific configurations and initializations for different supported boards.
//! It ensures that only one board is specified as a feature during compilation and provides constants
//! and configurations specific to each board.
//!
//! ## Supported Boards
//!
//! - `board-hactar19`: Configuration for the Hactar EV19 UI board.
//! - `board-blinkA`: Configuration for the Blink Rev A board.
//! - `board-sim`: Configuration for the simulation of the board.
//!
//! ## Usage
//!
//! ## Board Information
//!
//! Each board configuration provides the following information:
//!
//! - `HAS_RCC`: Indicates if the board has an RCC (Reset and Clock Control).
//! - `IS_SIM`: Indicates if the board is a simulation.
//! - `CLOCK_PLL_M`: The PLL (Phase-Locked Loop) multiplier for the clock.
//! - `DEBUG1_PIN`: The pin used for debug signal output.
//! - `HAS_LED_PWM`: Indicates if the red, green, and blue LED pins are TIM3 channels 1, 2, and 3.
//! - `LEDS_INVERTED`: Indicates if the LEDs are on when their pins are low.
//! - `LED_RED_PIN`, `LED_GREEN_PIN`, `LED_BLUE_PIN`: Pins for the red, green, and blue LEDs.
//! - `HAS_PTT_BUTTON`: Indicates if the board has a PTT (Push-To-Talk) button.
//! - `PTT_BUTTON`: The pin for the PTT button.
//! - `PTT_BUTTON_PULL_UP`: Indicates if the PTT button has a pull-up resistor.
//! - `HAS_AI_BUTTON`: Indicates if the board has an AI (Artificial Intelligence) button.
//! - `AI_BUTTON`: The pin for the AI button.
//! - `AI_BUTTON_PULL_UP`: Indicates if the AI button has a pull-up resistor.
//! - `CONSOLE_TX`, `CONSOLE_RX`: Pins for the console serial TX and RX.
//!

#[cfg(not(any(
    feature = "board-hactar19",
    feature = "board-blinkA",
    feature = "board-sim"
)))]

compile_error!(
    "Must specify a board as compile feature. Try --features=bsp/board-sim,hal/stm32f405,hal/std,bsp/std,ui/std (see make run-sim)"
);

#[cfg(all(feature = "board-hactar19", feature = "board-sim"))]
compile_error!(
    "Must specify only a single board as a feature. Try --no-default-features --features=board-sim"
);

#[cfg(all(feature = "board-blinkA", feature = "board-sim"))]
compile_error!(
    "Must specify only a single board as a feature. Try --no-default-features --features=board-sim"
);

/// Hactar V19 UI pin assignments from `ui-peripherals-agents.md`.
#[cfg(feature = "board-hactar19")]
pub mod info {
    use hal::cpu;
    use hal::gpio;

    pub const CLOCK_HSE_FREQ: u32 = 12_000_000; // External HSE clock on PH0

    pub const NUM_DEBUG_PINS: usize = 0;
    pub const DEBUG1_PIN: gpio::Pin = gpio::Pin(cpu::GPIOD, 2); // Unused placeholder

    // The RGB LED is active low, on TIM3 channels 1 to 3.
    pub const HAS_LED_PWM: bool = true;
    pub const LEDS_INVERTED: bool = true;
    pub const LED_RED_PIN: gpio::Pin = gpio::Pin(cpu::GPIOC, 6);
    pub const LED_GREEN_PIN: gpio::Pin = gpio::Pin(cpu::GPIOC, 7);
    pub const LED_BLUE_PIN: gpio::Pin = gpio::Pin(cpu::GPIOC, 8);

    pub const HAS_PTT_BUTTON: bool = true;
    pub const PTT_BUTTON: gpio::Pin = gpio::Pin(cpu::GPIOC, 0);
    pub const PTT_BUTTON_PULL_UP: bool = false;

    pub const HAS_AI_BUTTON: bool = true;
    pub const AI_BUTTON: gpio::Pin = gpio::Pin(cpu::GPIOC, 1);
    pub const AI_BUTTON_PULL_UP: bool = false;

    pub const HAS_VOL_UP_BUTTON: bool = true;
    pub const VOL_UP_BUTTON: gpio::Pin = gpio::Pin(cpu::GPIOB, 10);
    pub const VOL_UP_PULL_UP: bool = false;

    pub const HAS_VOL_DOWN_BUTTON: bool = true;
    pub const VOL_DOWN_BUTTON: gpio::Pin = gpio::Pin(cpu::GPIOD, 2);
    pub const VOL_DOWN_PULL_UP: bool = false;

    pub const HAS_MIC_PTT_DETECT: bool = true;
    pub const MIC_PTT_ACTIVE_LOW: bool = true;
    pub const MIC_PTT_PIN: gpio::Pin = gpio::Pin(cpu::GPIOA, 4);
    pub const MIC_PTT_PULL_UP: bool = false;

    pub const HAS_PLUG_DETECT: bool = true;
    pub const PLUG_DETECT_PIN: gpio::Pin = gpio::Pin(cpu::GPIOB, 1);
    pub const PLUG_DETECT_PULL_UP: bool = false;

    // USART1 is connected to MGMT.
    pub const HAS_CONSOLE: bool = true;
    pub const CONSOLE_TX: gpio::Pin = gpio::Pin(cpu::GPIOA, 9);
    pub const CONSOLE_RX: gpio::Pin = gpio::Pin(cpu::GPIOA, 10);
    pub const CONSOLE_BAUD: u64 = 1_000_000; // 115_200; // 1_000_000 ;

    // Pins to MGMT
    pub const UI_STAT: gpio::Pin = gpio::Pin(cpu::GPIOC, 11);

    // USART2 is connected to net
    pub const HAS_NET: bool = true;
    pub const NET_TX: gpio::Pin = gpio::Pin(cpu::GPIOA, 2);
    pub const NET_RX: gpio::Pin = gpio::Pin(cpu::GPIOA, 3);
    pub const NET_BAUD: u64 = 1_000_000; // HALO link rate (doc/halo-protocol.md §2)

    // Pins to Net (doc/halo-protocol.md §2, §5.1). On EV19 each goes through
    // 1 kΩ to the ESP32: PC2 to IO9, PC3 to IO8. NET_READY is the HALO
    // mailbox, which the Net chip holds high while it has events waiting.
    // UI_READY is media-allowed, driven high when the UI can take media.
    pub const UI_READY: gpio::Pin = gpio::Pin(cpu::GPIOC, 2);
    pub const NET_READY: gpio::Pin = gpio::Pin(cpu::GPIOC, 3);

    // Keyboard
    pub const HAS_KBD: bool = true;
    pub const KBD_COL1: gpio::Pin = gpio::Pin(cpu::GPIOB, 11);
    pub const KBD_COL2: gpio::Pin = gpio::Pin(cpu::GPIOB, 12);
    pub const KBD_COL3: gpio::Pin = gpio::Pin(cpu::GPIOB, 13);
    pub const KBD_COL4: gpio::Pin = gpio::Pin(cpu::GPIOB, 14);
    pub const KBD_COL5: gpio::Pin = gpio::Pin(cpu::GPIOC, 15);
    pub const KBD_ROW1: gpio::Pin = gpio::Pin(cpu::GPIOC, 4);
    pub const KBD_ROW2: gpio::Pin = gpio::Pin(cpu::GPIOC, 5);
    pub const KBD_ROW3: gpio::Pin = gpio::Pin(cpu::GPIOC, 9);
    pub const KBD_ROW4: gpio::Pin = gpio::Pin(cpu::GPIOC, 12);
    pub const KBD_ROW5: gpio::Pin = gpio::Pin(cpu::GPIOC, 13);
    pub const KBD_ROW6: gpio::Pin = gpio::Pin(cpu::GPIOC, 14);
    pub const KBD_ROW7: gpio::Pin = gpio::Pin(cpu::GPIOB, 15);

    // SPI1
    pub const HAS_SPI1: bool = true;
    pub const SPI1_FREQ: u32 = 42_000_000;
    pub const SPI1_SCK: gpio::Pin = gpio::Pin(cpu::GPIOA, 5);
    pub const SPI1_MOSI: gpio::Pin = gpio::Pin(cpu::GPIOA, 7);
    pub const SPI1_MISO: gpio::Pin = gpio::Pin(cpu::GPIOA, 6);

    // DISPLAY
    pub const HAS_DISP: bool = true;
    pub const DISP_CS: gpio::Pin = gpio::Pin(cpu::GPIOB, 3); // Chip Select - low to select
    pub const DISP_DC: gpio::Pin = gpio::Pin(cpu::GPIOB, 8); // Data/Command - 0 command, 1 data
    pub const DISP_NRST: gpio::Pin = gpio::Pin(cpu::GPIOB, 9); // Reset - low to reset
    pub const DISP_BL: gpio::Pin = gpio::Pin(cpu::GPIOA, 8); // Backlight - 1 = on
    pub const DISP_NUM_COLS: usize = 320;
    pub const DISP_NUM_ROWS: usize = 240;

    // I2C1
    pub const HAS_I2C1: bool = true;
    pub const I2C1_SCL: gpio::Pin = gpio::Pin(cpu::GPIOB, 6);
    pub const I2C1_SDA: gpio::Pin = gpio::Pin(cpu::GPIOB, 7);

    // I2S3
    pub const HAS_I2S3: bool = true;
    pub const I2S3_BCK: gpio::Pin = gpio::Pin(cpu::GPIOC, 10);
    pub const I2S3_WS: gpio::Pin = gpio::Pin(cpu::GPIOA, 15);
    pub const I2S3_DAC: gpio::Pin = gpio::Pin(cpu::GPIOB, 5);
    pub const I2S3_ADC: gpio::Pin = gpio::Pin(cpu::GPIOB, 4);
    pub const I2S3_SAMPLERATE: usize = 8_000;

    // M24C02 EEPROM
    pub const HAS_EEPROM: bool = true;
    pub const M24C02_ADDR: u8 = 0x50 << 1;

    // ES8311
    pub const ES8311_ADDR: u8 = 0x18 << 1;
}

#[cfg(feature = "board-blinkA")]
pub mod info {
    use hal::cpu;
    use hal::gpio;

    pub const CLOCK_HSE_FREQ: u32 = 16_000_000; // set to 0 for simulation

    pub const NUM_DEBUG_PINS: usize = 1;
    pub const DEBUG1_PIN: gpio::Pin = gpio::Pin(cpu::GPIOA, 8);

    // PA12 has no timer output, so the LED can only be turned on and off.
    pub const HAS_LED_PWM: bool = false;
    pub const LEDS_INVERTED: bool = false;
    pub const LED_RED_PIN: gpio::Pin = gpio::Pin(cpu::GPIOA, 12);
    pub const LED_GREEN_PIN: gpio::Pin = gpio::Pin(cpu::GPIOA, 11);
    pub const LED_BLUE_PIN: gpio::Pin = gpio::Pin(cpu::GPIOB, 7);

    pub const HAS_PTT_BUTTON: bool = true;
    pub const PTT_BUTTON: gpio::Pin = gpio::Pin(cpu::GPIOC, 13);
    pub const PTT_BUTTON_PULL_UP: bool = false;

    pub const HAS_AI_BUTTON: bool = false;
    pub const AI_BUTTON: gpio::Pin = gpio::Pin(cpu::GPIOC, 13);
    pub const AI_BUTTON_PULL_UP: bool = false;

    pub const HAS_VOL_UP_BUTTON: bool = false;
    pub const VOL_UP_BUTTON: gpio::Pin = gpio::Pin(cpu::GPIOB, 10);
    pub const VOL_UP_PULL_UP: bool = false;

    pub const HAS_VOL_DOWN_BUTTON: bool = false;
    pub const VOL_DOWN_BUTTON: gpio::Pin = gpio::Pin(cpu::GPIOD, 2);
    pub const VOL_DOWN_PULL_UP: bool = false;

    pub const HAS_CONSOLE: bool = true;
    pub const CONSOLE_TX: gpio::Pin = gpio::Pin(cpu::GPIOA, 9);
    pub const CONSOLE_RX: gpio::Pin = gpio::Pin(cpu::GPIOA, 10);
    pub const CONSOLE_BAUD: u64 = 115_200;

    // Pins to MGMT
    pub const UI_STAT: gpio::Pin = gpio::Pin(cpu::GPIOC, 11);

    // USART2 is connected to net
    pub const HAS_NET: bool = false;
    pub const NET_TX: gpio::Pin = gpio::Pin(cpu::GPIOA, 2);
    pub const NET_RX: gpio::Pin = gpio::Pin(cpu::GPIOA, 3);
    pub const NET_BAUD: u64 = 1_000_000; // HALO link rate (doc/halo-protocol.md §2)

    // Pins to Net
    pub const UI_READY: gpio::Pin = gpio::Pin(cpu::GPIOC, 2);
    pub const NET_READY: gpio::Pin = gpio::Pin(cpu::GPIOC, 3);

    // Keyboard
    pub const HAS_KBD: bool = false;
    pub const KBD_COL1: gpio::Pin = gpio::Pin(cpu::GPIOB, 11);
    pub const KBD_COL2: gpio::Pin = gpio::Pin(cpu::GPIOB, 12);
    pub const KBD_COL3: gpio::Pin = gpio::Pin(cpu::GPIOB, 13);
    pub const KBD_COL4: gpio::Pin = gpio::Pin(cpu::GPIOB, 14);
    pub const KBD_COL5: gpio::Pin = gpio::Pin(cpu::GPIOC, 15);
    pub const KBD_ROW1: gpio::Pin = gpio::Pin(cpu::GPIOC, 4);
    pub const KBD_ROW2: gpio::Pin = gpio::Pin(cpu::GPIOC, 5);
    pub const KBD_ROW3: gpio::Pin = gpio::Pin(cpu::GPIOC, 9);
    pub const KBD_ROW4: gpio::Pin = gpio::Pin(cpu::GPIOC, 12);
    pub const KBD_ROW5: gpio::Pin = gpio::Pin(cpu::GPIOC, 13);
    pub const KBD_ROW6: gpio::Pin = gpio::Pin(cpu::GPIOC, 14);
    pub const KBD_ROW7: gpio::Pin = gpio::Pin(cpu::GPIOB, 15);

    // SPI1
    pub const HAS_SPI1: bool = false;
    pub const SPI1_FREQ: u32 = 42_000_000;
    pub const SPI1_SCK: gpio::Pin = gpio::Pin(cpu::GPIOA, 5);
    pub const SPI1_MOSI: gpio::Pin = gpio::Pin(cpu::GPIOA, 7);
    pub const SPI1_MISO: gpio::Pin = gpio::Pin(cpu::GPIOA, 6);

    // DISPLAY
    pub const HAS_DISP: bool = false;
    pub const DISP_CS: gpio::Pin = gpio::Pin(cpu::GPIOB, 3); // Chip Select - low to select
    pub const DISP_DC: gpio::Pin = gpio::Pin(cpu::GPIOB, 8); // Data/Command - 0 command, 1 data
    pub const DISP_NRST: gpio::Pin = gpio::Pin(cpu::GPIOB, 9); // Reset - low to reset
    pub const DISP_BL: gpio::Pin = gpio::Pin(cpu::GPIOA, 8); // Backlight - 1 = on
    pub const DISP_NUM_COLS: usize = 320;
    pub const DISP_NUM_ROWS: usize = 240;

    // I2C1
    pub const HAS_I2C1: bool = false;
    pub const I2C1_SCL: gpio::Pin = gpio::Pin(cpu::GPIOB, 6);
    pub const I2C1_SDA: gpio::Pin = gpio::Pin(cpu::GPIOB, 7);

    // I2S3
    pub const HAS_I2S3: bool = false;
    pub const I2S3_BCK: gpio::Pin = gpio::Pin(cpu::GPIOC, 10);
    pub const I2S3_WS: gpio::Pin = gpio::Pin(cpu::GPIOA, 15);
    pub const I2S3_DAC: gpio::Pin = gpio::Pin(cpu::GPIOB, 5);
    pub const I2S3_ADC: gpio::Pin = gpio::Pin(cpu::GPIOB, 4);
    pub const I2S3_SAMPLERATE: usize = 8_000;

    // M24C02 EEPROM
    pub const HAS_EEPROM: bool = false;
    pub const M24C02_ADDR: u8 = 0x50 << 1;

    // ES8311
    pub const ES8311_ADDR: u8 = 0x18 << 1;
}

#[cfg(feature = "board-sim")]
pub mod info {
    use hal::cpu;
    use hal::gpio;

    pub const CLOCK_HSE_FREQ: u32 = 0_000_000; // set to 0 for simulation

    pub const NUM_DEBUG_PINS: usize = 0;
    pub const DEBUG1_PIN: gpio::Pin = gpio::Pin(cpu::GPIOA, 11);

    // The pins are not all on TIM3, but that does not matter in simulation.
    pub const HAS_LED_PWM: bool = true;
    pub const LEDS_INVERTED: bool = false;
    pub const LED_RED_PIN: gpio::Pin = gpio::Pin(cpu::GPIOA, 6);
    pub const LED_GREEN_PIN: gpio::Pin = gpio::Pin(cpu::GPIOC, 5);
    pub const LED_BLUE_PIN: gpio::Pin = gpio::Pin(cpu::GPIOA, 1);

    pub const HAS_PTT_BUTTON: bool = false;
    pub const PTT_BUTTON: gpio::Pin = gpio::Pin(cpu::GPIOC, 0);
    pub const PTT_BUTTON_PULL_UP: bool = false;

    pub const HAS_AI_BUTTON: bool = false;
    pub const AI_BUTTON: gpio::Pin = gpio::Pin(cpu::GPIOC, 1);
    pub const AI_BUTTON_PULL_UP: bool = false;

    pub const HAS_VOL_UP_BUTTON: bool = false;
    pub const VOL_UP_BUTTON: gpio::Pin = gpio::Pin(cpu::GPIOB, 10);
    pub const VOL_UP_PULL_UP: bool = false;

    pub const HAS_VOL_DOWN_BUTTON: bool = false;
    pub const VOL_DOWN_BUTTON: gpio::Pin = gpio::Pin(cpu::GPIOD, 2);
    pub const VOL_DOWN_PULL_UP: bool = false;

    pub const HAS_CONSOLE: bool = true;
    pub const CONSOLE_TX: gpio::Pin = gpio::Pin(cpu::GPIOA, 9);
    pub const CONSOLE_RX: gpio::Pin = gpio::Pin(cpu::GPIOA, 10);
    pub const CONSOLE_BAUD: u64 = 115_200;

    // Pins to MGMT
    pub const UI_STAT: gpio::Pin = gpio::Pin(cpu::GPIOC, 11);

    // USART2 is connected to net
    pub const HAS_NET: bool = false;
    pub const NET_TX: gpio::Pin = gpio::Pin(cpu::GPIOA, 2);
    pub const NET_RX: gpio::Pin = gpio::Pin(cpu::GPIOA, 3);
    pub const NET_BAUD: u64 = 1_000_000; // HALO link rate (doc/halo-protocol.md §2)

    // Pins to Net
    pub const UI_READY: gpio::Pin = gpio::Pin(cpu::GPIOC, 2);
    pub const NET_READY: gpio::Pin = gpio::Pin(cpu::GPIOC, 3);

    // Keyboard
    pub const HAS_KBD: bool = false;
    pub const KBD_COL1: gpio::Pin = gpio::Pin(cpu::GPIOB, 11);
    pub const KBD_COL2: gpio::Pin = gpio::Pin(cpu::GPIOB, 12);
    pub const KBD_COL3: gpio::Pin = gpio::Pin(cpu::GPIOB, 13);
    pub const KBD_COL4: gpio::Pin = gpio::Pin(cpu::GPIOB, 14);
    pub const KBD_COL5: gpio::Pin = gpio::Pin(cpu::GPIOC, 15);
    pub const KBD_ROW1: gpio::Pin = gpio::Pin(cpu::GPIOC, 4);
    pub const KBD_ROW2: gpio::Pin = gpio::Pin(cpu::GPIOC, 5);
    pub const KBD_ROW3: gpio::Pin = gpio::Pin(cpu::GPIOC, 9);
    pub const KBD_ROW4: gpio::Pin = gpio::Pin(cpu::GPIOC, 12);
    pub const KBD_ROW5: gpio::Pin = gpio::Pin(cpu::GPIOC, 13);
    pub const KBD_ROW6: gpio::Pin = gpio::Pin(cpu::GPIOC, 14);
    pub const KBD_ROW7: gpio::Pin = gpio::Pin(cpu::GPIOB, 15);

    // SPI1
    pub const HAS_SPI1: bool = false;
    pub const SPI1_FREQ: u32 = 42_000_000;
    pub const SPI1_SCK: gpio::Pin = gpio::Pin(cpu::GPIOA, 5);
    pub const SPI1_MOSI: gpio::Pin = gpio::Pin(cpu::GPIOA, 7);
    pub const SPI1_MISO: gpio::Pin = gpio::Pin(cpu::GPIOA, 6);

    // DISPLAY
    pub const HAS_DISP: bool = false;
    pub const DISP_CS: gpio::Pin = gpio::Pin(cpu::GPIOB, 3); // Chip Select - low to select
    pub const DISP_DC: gpio::Pin = gpio::Pin(cpu::GPIOB, 8); // Data/Command - 0 command, 1 data
    pub const DISP_NRST: gpio::Pin = gpio::Pin(cpu::GPIOB, 9); // Reset - low to reset
    pub const DISP_BL: gpio::Pin = gpio::Pin(cpu::GPIOA, 8); // Backlight - 1 = on
    pub const DISP_NUM_COLS: usize = 320;
    pub const DISP_NUM_ROWS: usize = 240;

    // I2C1
    pub const HAS_I2C1: bool = false;
    pub const I2C1_SCL: gpio::Pin = gpio::Pin(cpu::GPIOB, 6);
    pub const I2C1_SDA: gpio::Pin = gpio::Pin(cpu::GPIOB, 7);

    // I2S3
    pub const HAS_I2S3: bool = false;
    pub const I2S3_BCK: gpio::Pin = gpio::Pin(cpu::GPIOC, 10);
    pub const I2S3_WS: gpio::Pin = gpio::Pin(cpu::GPIOA, 15);
    pub const I2S3_DAC: gpio::Pin = gpio::Pin(cpu::GPIOB, 5);
    pub const I2S3_ADC: gpio::Pin = gpio::Pin(cpu::GPIOB, 4);
    pub const I2S3_SAMPLERATE: usize = 8_000;

    // M24C02 EEPROM
    pub const HAS_EEPROM: bool = false;
    pub const M24C02_ADDR: u8 = 0x50 << 1;

    // ES8311
    pub const ES8311_ADDR: u8 = 0x18 << 1;
}

#[cfg(test)]
mod tests {
    use crate::*;

    #[test]
    fn test_board() {
        // make sure this file shows up in test coverage
        let freq = board::info::CLOCK_HSE_FREQ;
        assert_ne!(freq, 1);
    }
}

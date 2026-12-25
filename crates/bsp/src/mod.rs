//! # Board Support Package (BSP)
//!
//! This module provides the Board Support Package (BSP) for the project,
//! which includes initialization and validation of various hardware
//! components such as buttons, console, debug interface, and LEDs.
//!
//! ## Modules
//!
//! - `battery`: Provides battery information.
//! - `buttons`: Manages the hardware input button
//! - `console`: Manages the console interface to print debug messages.
//! - `debug`: Manages the debug interface that outputs signals to the debug pins
//! - `display`: Manages the display interface and provides methods to draw on the display.
//! - `info`: Provides information from the EEPROM.
//! - `keyboard`: Manages the keyboard interface, get key events.
//! - `led`: Manages the output of the LED on the board
//! - `mgmtlink`: Manages communication to the MGMT CPU
//! - `netlink`: Manages  communication to the NET CPU
//!
//! ## Structs
//!
//! - `BSP`: Represents the Board Support Package,
//!    providing methods to initialize and validate the hardware components.
//!
//! ## Usage
//!
//! To use this module, create an instance of `BSP` and
//! call the `init` method to initialize the hardware components.
//!
//! ## Example
//!
//! ```rust
//!  use bsp::BSP;
//!  use bsp::led;
//!
//!  let mut bsp = BSP::new();
//!  bsp.init();
//!
//!  led::set(led::Color::Green);
//! ```
//!

#![no_std]

extern crate hal;

use hal::{i2c, spi, timer, watch_dog};

pub mod battery;
pub mod board;
pub mod buttons;
pub mod console;
pub mod debug;
pub mod display;
pub mod info;
pub mod inject;
pub mod keyboard;
pub mod led;
pub mod mgmtlink;
pub mod netlink;
pub mod random;

pub struct BSP {
    pub battery: battery::Battery,
    pub buttons: buttons::Buttons,
    pub console: console::Console,
    pub debug: debug::Debug,
    pub display: display::Display,
    pub info: info::Info,
    pub keyboard: keyboard::Keyboard,
    pub led: led::Led,
    pub mgmtlink: mgmtlink::MgmtLink,
    pub netlink: netlink::NetLink,
    pub random: random::Random,
    pub inject: inject::Inject,
}

impl BSP {
    pub fn new() -> Self {
        BSP {
            battery: battery::Battery::new(),
            buttons: buttons::Buttons::new(),
            console: console::Console::new(),
            debug: debug::Debug::new(),
            display: display::Display::new(),
            info: info::Info::new(),
            keyboard: keyboard::Keyboard::new(),
            led: led::Led::new(),
            mgmtlink: mgmtlink::MgmtLink::new(),
            netlink: netlink::NetLink::new(),
            random: random::Random::new(),
            inject: inject::Inject::new(),
        }
    }

    pub fn init(&mut self) {
        hal::init(board::info::CLOCK_HSE_FREQ);

        // do soon after clock is up so we  can use console
        hal::uart::init1(
            board::info::CONSOLE_BAUD,
            board::info::CONSOLE_TX,
            board::info::CONSOLE_RX,
        );

        // do after uart is up
        watch_dog::init();

        // must be after GPIO is initialized
        spi::init1(
            board::info::SPI1_FREQ,
            board::info::SPI1_SCK,
            board::info::SPI1_MOSI,
        );

        // must be after GPIO is initialized
        if board::info::HAS_I2C1 {
            i2c::init1(board::info::I2C1_SCL, board::info::I2C1_SDA);
        }

        // Do last as this starts timer events
        timer::init2();

        // setup console early so other modules can use it
        self.console.init();

        self.led.init();

        self.debug.init();

        self.buttons.init();

        self.keyboard.init();

        self.random.init();

        self.inject.init();

        self.netlink.init();

        // do after timer and console is up
        self.display.init();

        // do after I2C1 and console are up
        self.info.init();
    }

    pub fn validate(&self) {
        hal::validate();

        self.buttons.validate();
    }
}

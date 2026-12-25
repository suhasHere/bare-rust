//! # Console Module
//!
//! This module provides functionality for printing debug information to the console.
//!
//! ## Traits
//!
//! - `Print`: A trait for printing data to the console.
//! Implemented for various data types such as `[u8]`, and `u64`
//!
//! ## Example
//!
//! ```rust
//!  use bsp::BSP;
//!  use bsp::console::Print;
//!  let mut bsp = BSP::new();
//!  bsp.init();
//!
//!  let message: &[u8] = b"Hello, world!";
//!  message.print_console();
//!
//!  let number: u64 = 42;
//!  number.print_console();
//! ```

extern crate hal;

use hal::uart;
use halo::mgmt::{self, Message};
use halo::{LogLevel, RequestId};

#[cfg(feature = "std")]
extern crate std;

pub struct Console {}

impl Console {
    #[inline(never)]
    pub fn new() -> Self {
        Console {}
    }

    #[inline(never)]
    pub fn init(&self) {}
}

/// Sends one log line to the MGMT CPU, which passes it to the host, as a
/// HALO `Log` notification (`doc/halo-protocol.md` §9). The frame is written
/// straight to the UART a piece at a time, so the line is not copied.
///
/// Do not call this from an interrupt handler: it shares the UART with the
/// MgmtLink task.
pub fn log(level: LogLevel, line: &[u8]) {
    if cfg!(feature = "std") {
        #[cfg(feature = "std")]
        for c in line {
            std::print!("{}", *c as char);
        }
        return;
    }
    let msg = Message::Log { level, text: line };
    let _ = mgmt::write(RequestId(0), &msg, &mut |bytes| {
        for &byte in bytes {
            uart::write1(byte);
        }
    });
}

pub trait Print {
    fn print_console(&self);
}

impl Print for [u8] {
    /// Prints a slice of `u8` to the console, as one `Info` log line.
    fn print_console(&self) {
        log(LogLevel::INFO, self);
    }
}

impl Print for u64 {
    /// Prints a `u64` to the console.
    fn print_console(&self) {
        let v = *self;
        let mut num = v;
        let mut buffer = [0u8; 20]; // u64 max is 20 digits
        let mut len: usize = 0;

        if num == 0 {
            buffer[len] = b'0';
            len += 1;
        } else {
            while num > 0 {
                buffer[len] = (num % 10) as u8 + b'0';
                num /= 10;
                len += 1;
            }
        }

        let slice = &mut buffer[0..len];
        slice.reverse();

        slice.print_console();
    }
}

impl Print for bool {
    /// Prints a `bool` to the console.
    fn print_console(&self) {
        if *self {
            b"true".print_console();
        } else {
            b"false".print_console();
        }
    }
}

impl Print for u32 {
    /// Prints a `u32` to the console.
    fn print_console(&self) {
        let v = *self as u64;
        v.print_console();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_print_console_u8_slice() {
        let message: &[u8] = b"OK";
        message.print_console();
    }

    #[test]
    fn test_print_console_u64() {
        let number: u64 = 42;
        number.print_console();
    }

    #[test]
    fn test_print_console_bool() {
        let value_true: bool = true;
        value_true.print_console();

        let value_false: bool = false;
        value_false.print_console();
    }

    #[test]
    fn test_num_digits() {
        assert_eq!(num_digits(0), 1);
        assert_eq!(num_digits(9), 1);
        assert_eq!(num_digits(10), 2);
        assert_eq!(num_digits(99), 2);
        assert_eq!(num_digits(100), 3);
        assert_eq!(num_digits(u32::MAX), 10);
    }

    #[test]
    fn test_print_console_u32() {
        let number: u32 = 123;
        number.print_console();
    }
}

/// Prints spaces to the console to pad the given value to the specified width.
///
/// # Arguments
///
/// * `v` - The value to be printed.
/// * `pad` - The total width to pad the value to.
pub fn print_pad(v: u32, pad: u32) {
    let digits = num_digits(v);

    // Calculate the number of spaces needed for padding
    if pad > digits {
        let mut spaces = pad - digits;

        // Print the padding to the console
        while spaces > 0 {
            spaces -= 1;
            b" ".print_console();
        }
    }
}

/// Returns how many decimal digits `v` takes to print (0 prints as "0", one digit).
fn num_digits(v: u32) -> u32 {
    let mut digits = 1;
    let mut rest = v / 10;
    while rest > 0 {
        digits += 1;
        rest /= 10;
    }
    digits
}

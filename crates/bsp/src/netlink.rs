//! # NetLink Module
//!
//! The wires to the NET CPU (ESP32): USART2, which carries HALO frames
//! (`doc/halo-protocol.md`), and two pins (§2):
//!
//! - the mailbox (`NET_READY`, PC3), which the Net chip holds high while it
//!   has events waiting, and
//! - media-allowed (`UI_READY`, PC2), which the UI drives high when it can
//!   take media.
//!
//! The UART runs without flow control.
//!
//! This module only moves bytes and reads pins. The NetLink task speaks HALO.
//! On a board without a Net chip every method does nothing.

extern crate hal;

use crate::board;
use hal::uart;

#[cfg(feature = "std")]
extern crate std;

pub struct NetLink {}

impl crate::netlink::NetLink {
    #[inline(never)]
    pub fn new() -> Self {
        crate::netlink::NetLink {}
    }

    /// Sets up USART2 and the two pins. Media is not allowed until the
    /// NetLink task has heard from the Net chip.
    #[inline(never)]
    pub fn init(&self) {
        if !board::info::HAS_NET {
            return;
        }
        uart::init2(
            board::info::NET_BAUD,
            board::info::NET_TX,
            board::info::NET_RX,
        );
        board::info::NET_READY.input_pulldown();
        board::info::UI_READY.output_push_pull();
        board::info::UI_READY.low();
    }

    /// True if the board has a Net chip.
    pub fn present(&self) -> bool {
        board::info::HAS_NET
    }

    /// Lends `f` the bytes received from the Net chip, oldest first, and
    /// drops as many as `f` returns. See `hal::uart::receive2`.
    pub fn receive(&self, f: impl FnMut(&[u8]) -> usize) {
        if board::info::HAS_NET {
            uart::receive2(f);
        }
    }

    /// Queues a whole frame to send to the Net chip. Returns false, and
    /// sends nothing, if there is no room for it yet.
    pub fn send(&self, frame: &[u8]) -> bool {
        board::info::HAS_NET && uart::send2(frame)
    }

    /// True while the Net chip has mailbox events waiting.
    pub fn mail_waiting(&self) -> bool {
        board::info::HAS_NET && board::info::NET_READY.read()
    }

    /// Tells the Net chip whether the UI can take media.
    pub fn allow_media(&self, allowed: bool) {
        if !board::info::HAS_NET {
            return;
        }
        if allowed {
            board::info::UI_READY.high();
        } else {
            board::info::UI_READY.low();
        }
    }
}

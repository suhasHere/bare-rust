//! # UART Module
//!
//! This module provides functionality for initializing and using the USART1 and USART2 peripherals for serial
//! communication. It includes methods for setting them up with a specified baud rate, and for sending and receiving data.
//!
//! ## Functions
//!
//! - `init1`: Initializes the USART1 peripheral with the specified baud rate.
//! - `write1`: Sends a byte of data through the USART1 interface.
//! - `read1`: Returns the next byte received on USART1, waiting for one if needed.
//! - `available1`: Returns how many received bytes `read1` can return without waiting (STM32F405 only).
//! - `flush_rx1`: Discards the received bytes that have not been read (STM32F405 only).
//! - `rx_capacity1`: Returns the most received bytes that can be waiting to be read (STM32F405 only).
//! - `empty1`: Returns true if there is no received byte to read.
//!
//! - `panic_begin1`, `panic_write1`, `panic_flush1`: Send on USART1 without interrupts, after a panic (STM32F405 only).
//! - `init2`, `receive2`, `send2`: USART2 to the Net chip, by DMA (STM32F405 only).
//!
//! On the STM32F405, `write1` puts the byte in a transmit ring buffer and the USART1 interrupt sends it.
//! The same interrupt puts received bytes in a receive ring buffer, which `read1` takes them from.
//! USART2 moves whole HALO frames by DMA instead: see the `usart2` module.
//! On the STM32F072, the write and read functions (`write2` and `read2` too) wait for the USART and move
//! the byte themselves.
//!
//! ## Usage
//!
//! The `init1` function should be called during system startup to configure the USART1 peripheral. The `write1` function
//! can be used to send data through the USART1 interface.
//!
//! ## Example
//!
//! ```rust
//! use crate::hal::*;
//! use crate::hal::clock;
//!
//! fn main() {
//!     clock::init( 16_000_000 );
//!
//!     let tx = gpio::Pin(cpu::GPIOA, 9);
//!     let rx = gpio::Pin(cpu::GPIOA, 10);
//!     let baud_rate: u32 = 115200;
//!     uart::init1(115200,rx,tx);
//!
//!     // Send a byte of data
//!     uart::write1(b'H');
//!     uart::write1(b'i');
//! }
//! ```

use core::ptr;

#[cfg(feature = "std")]
extern crate std;

//use super::board;
use super::cpu;
use super::cpu::*;
use super::gpio;

pub use super::cpu::USART as USART1;
pub use super::cpu::USART as USART2;

#[cfg(feature = "stm32f405")]
pub use super::cpu::DMA as DMA1;

#[cfg(feature = "stm32f405")]
pub use super::cpu::DMA as DMA2;

#[cfg(feature = "stm32f072")]
#[inline(never)]
pub fn init1(baud_rate: u64, tx_pin: gpio::Pin, rx_pin: gpio::Pin) {
    // Enable USART1 & GPIOA clock
    cpu::write!(RCC.apb2enr[USART1EN;1], 1);
    cpu::write!(RCC.ahbenr[IOPAEN;1], 1);

    tx_pin.alt_fun(1, false); // AF1 work for USART1 to 3
    rx_pin.alt_fun(1, false); // AF1 work for USART1 to 3

    // Set baud rate
    let apb_freq: u32 = 48_000_000; // APB clock frequency
    let usart_div: u32 = apb_freq / baud_rate as u32;
    cpu::write!(USART1.brr, usart_div);

    // Enable USART1, transmitter and receiver
    cpu::write!(USART1.cr1[UE;1], 1); // USART enable
    cpu::write!(USART1.cr1[TE;1], 1); // Transmitter enable
    cpu::write!(USART1.cr1[RE;1], 1); // Receiver enable
}

#[cfg(feature = "stm32f072")]
#[inline(never)]
pub fn init2(baud_rate: u64, tx_pin: gpio::Pin, rx_pin: gpio::Pin) {
    // Enable USART2 & GPIOA clock
    cpu::write!(RCC.apb1enr[USART2EN;1], 1);
    cpu::write!(RCC.ahbenr[IOPAEN;1], 1);

    tx_pin.alt_fun(1, false); // AF1 work for USART1 to 3
    rx_pin.alt_fun(1, false); // AF1 work for USART1 to 3

    // Set baud rate
    let apb_freq: u32 = 48_000_000; // APB clock frequency
    let usart_div: u32 = apb_freq / baud_rate as u32;
    cpu::write!(USART2.brr, usart_div);

    cpu::write!( USART2.cr1[M;1], 0); // 8 data bits
    let even_parity = false;
    if even_parity {
        cpu::write!( USART2.cr1[PCE;1], 1); // parity control enable
        cpu::write!( USART2.cr1[PS;1], 0); // even parity
    } else {
        cpu::write!( USART2.cr1[PCE;1], 0); // no parity
    }
    cpu::write!( USART2.cr2[STOP;2], 0b00); // 1 stop bit

    // Enable USART2, transmitter and receiver
    cpu::write!(USART2.cr1[UE;1], 1); // USART enable
    cpu::write!(USART2.cr1[TE;1], 1); // Transmitter enable
    cpu::write!(USART2.cr1[RE;1], 1); // Receiver enable
}

#[cfg(feature = "stm32f405")]
#[inline(never)]
pub fn init1(baud_rate: u64, tx_pin: gpio::Pin, rx_pin: gpio::Pin) {
    // enable USART1 & GPIO clock
    cpu::write!( RCC.apb2enr[USART1EN;1], 1);
    cpu::write!( RCC.ahb1enr[GPIOAEN;1], 1);

    tx_pin.alt_fun(7, false); // AF7 work for USART1 to 3
    rx_pin.alt_fun(7, false); // AF7 work for USART1 to 3

    // set baud rate
    // UART 1 is on APB2 bus, which is 84MHz
    let apb_freq: u64 = 84_000_000;
    let div_fixed3: u64 = 1000 * apb_freq / (16 * baud_rate);

    let mantissa: u64 = div_fixed3 / 1000;
    let frac: u64 = (div_fixed3 % 1000) * 16 / 1000;

    cpu::write!( USART1.brr[DIV_Mantissa;12], mantissa as u32); // bits 15:4
    cpu::write!( USART1.brr[DIV_Fraction;4], frac as u32);

    cpu::write!( USART1.cr1[M;1], 0); // 8 data bits
    let even_parity = false;
    if even_parity {
        cpu::write!( USART1.cr1[PCE;1], 1); // parity control enable
        cpu::write!( USART1.cr1[PS;1], 0); // even parity
    } else {
        cpu::write!( USART1.cr1[PCE;1], 0); // no parity
    }
    cpu::write!( USART1.cr2[STOP;2], 0b00); // 1 stop bit

    cpu::write!( USART1.cr1[TE;1], 1); // transmit enable
    cpu::write!( USART1.cr1[RE;1], 1); // receive enable
    cpu::write!( USART1.cr1[UE;1], 1); // uart enable

    cpu::write!( USART1.cr1[RXNEIE;1], 1); // interrupt when a byte is received

    // enable interrupt in NVIC: ISER1 covers interrupts 32 to 63
    cpu::write!(NVIC.iser1, 1 << (IRQ::USART1 - 32));
}

// The simulator has no interrupts to drain a ring buffer, so just write the register.
#[cfg(all(feature = "std", feature = "stm32f405"))]
pub fn write1(c: u8) {
    cpu::write!(USART1.dr[DR;8], c as u32);
}

/// USART1 transmit using the transmit register empty (TXE) interrupt.
#[cfg(all(not(feature = "std"), feature = "stm32f405"))]
mod usart1_tx {
    use super::*;
    use core::sync::atomic::{Ordering, fence};
    use nstd::ring::RingBuffer;

    /// Bytes waiting to be transmitted on USART1. `write1` is the only
    /// producer and `ISRUsart1` is the only consumer.
    pub(super) static USART1_TX_RING: RingBuffer<32> = RingBuffer::new();

    /// Sends the next byte from the ring buffer. Called by `ISRUsart1` when
    /// USART1 is ready for another byte. Turns the transmit interrupt off when
    /// there are no more.
    pub(super) fn send_next() {
        match USART1_TX_RING.pop_front() {
            // writing the data register clears TXE
            Some(c) => {
                cpu::write!(USART1.dr, c as u32);
            }
            // TXE stays set while idle, so the interrupt would fire forever
            None => {
                cpu::write!(USART1.cr1[TXEIE;1], 0);
            }
        }
    }

    /// Queues a byte to be sent on USART1 by the interrupt handler. Only waits
    /// if the ring buffer is full. Call `init1` first.
    ///
    /// Do not call this from an interrupt handler or with interrupts disabled:
    /// the ring buffer allows only one producer, and when it is full this waits
    /// for the USART1 interrupt to make space.
    pub fn write1(c: u8) {
        while USART1_TX_RING.push_back(c).is_err() {
            core::hint::spin_loop();
        }
        // the byte must be in the ring buffer before the interrupt looks for it
        fence(Ordering::SeqCst);
        // If the interrupt handler runs in the middle of this update and turns
        // TXEIE off, this turns it back on. That only costs one extra interrupt.
        cpu::write!(USART1.cr1[TXEIE;1], 1);
    }
}

#[cfg(all(not(feature = "std"), feature = "stm32f405"))]
pub use usart1_tx::write1;

/// USART1 transmit without interrupts, to report a panic. No wait in here can last
/// forever. Once `panic_begin1` has been called, do not use `write1` again.
#[cfg(all(not(feature = "std"), feature = "stm32f405"))]
mod usart1_panic {
    use super::*;

    /// How many times to check a flag before giving up. Each check takes several CPU
    /// cycles, so at 168 MHz this is over 1 ms. A byte takes 87 us at 115200 baud.
    const MAX_CHECKS: u32 = 100_000;

    /// Waits for a flag in the status register. Returns false if it was never set.
    fn wait_for(flag: u8) -> bool {
        for _ in 0..MAX_CHECKS {
            if cpu::read!(USART1.sr) & (1 << flag) != 0 {
                return true;
            }
        }
        false
    }

    /// Takes over USART1 from the interrupt handler, and sends the bytes that `write1`
    /// had queued. Returns false if USART1 can not be used, such as before `init1`.
    ///
    /// Turn interrupts off before calling this, and leave them off.
    pub fn panic_begin1() -> bool {
        // `init1` sets UE last
        if cpu::read!(RCC.apb2enr[USART1EN;1]) == 0 || cpu::read!(USART1.cr1[UE;1]) == 0 {
            return false;
        }
        cpu::write!(USART1.cr1[TXEIE;1], 0);
        cpu::write!(USART1.cr3[DMAT;1], 0);

        // The limit is in case the ring buffer has been overwritten
        for _ in 0..usart1_tx::USART1_TX_RING.capacity() {
            let Some(c) = usart1_tx::USART1_TX_RING.pop_front() else {
                break;
            };
            if !panic_write1(c) {
                return false;
            }
        }
        true
    }

    /// Sends a byte. Returns false if USART1 never became ready for it.
    // Not inlined, to save flash: it does not need to be fast.
    #[inline(never)]
    pub fn panic_write1(c: u8) -> bool {
        if !wait_for(USART1::sr::TXE) {
            return false;
        }
        cpu::write!(USART1.dr, c as u32);
        true
    }

    /// Waits until the last byte has left the chip. Returns false if it never did.
    pub fn panic_flush1() -> bool {
        wait_for(USART1::sr::TC)
    }
}

#[cfg(all(not(feature = "std"), feature = "stm32f405"))]
pub use usart1_panic::{panic_begin1, panic_flush1, panic_write1};

/// USART1 receive using the receive register not empty (RXNE) interrupt. In the
/// simulator there are no interrupts, so nothing is ever received.
#[cfg(feature = "stm32f405")]
mod usart1_rx {
    #[cfg(not(feature = "std"))]
    use super::*;
    use nstd::ring::RingBuffer;

    /// Bytes received on USART1 and not read yet. `ISRUsart1` is the only
    /// producer and `read1` is the only consumer.
    static USART1_RX_RING: RingBuffer<256> = RingBuffer::new();

    /// Moves the received byte to the ring buffer. Called by `ISRUsart1`.
    #[cfg(not(feature = "std"))]
    pub(super) fn receive_next(sr: u32) {
        // Always read the data register, even if there is no space, as that is
        // what clears RXNE and ORE. Otherwise the interrupt would fire forever.
        let c = cpu::read!(USART1.dr) as u8;
        if sr & (1 << USART1::sr::RXNE) != 0 {
            // the byte is dropped if the ring buffer is full
            let _ = USART1_RX_RING.push_back(c);
        }
    }

    /// The most received bytes that can be waiting to be read.
    pub const fn rx_capacity1() -> usize {
        USART1_RX_RING.capacity()
    }

    /// Number of received bytes that `read1` can return without waiting.
    pub fn available1() -> usize {
        USART1_RX_RING.len()
    }

    /// True if there are no received bytes to read.
    pub fn empty1() -> bool {
        USART1_RX_RING.is_empty()
    }

    /// Discards all the received bytes that have not been read. Like `read1`, do
    /// not call this from an interrupt handler.
    pub fn flush_rx1() {
        USART1_RX_RING.clear();
    }

    /// Returns the oldest received byte, waiting for one if there are none. Use
    /// `available1` or `empty1` first to avoid waiting. Call `init1` first.
    ///
    /// Bytes that arrive while the ring buffer is full are dropped, so call this
    /// often enough to keep up.
    ///
    /// Do not call this from an interrupt handler or with interrupts disabled:
    /// the ring buffer allows only one consumer, and when it is empty this waits
    /// for the USART1 interrupt to add a byte.
    pub fn read1() -> u8 {
        loop {
            if let Some(c) = USART1_RX_RING.pop_front() {
                return c;
            }
            core::hint::spin_loop();
        }
    }
}

#[cfg(feature = "stm32f405")]
pub use usart1_rx::{available1, empty1, flush_rx1, read1, rx_capacity1};

/// USART1 has one interrupt for both directions. Runs when a byte has been
/// received, and when USART1 is ready to send another one.
#[cfg(all(not(feature = "std"), feature = "stm32f405"))]
#[unsafe(no_mangle)]
#[inline(never)]
pub extern "C" fn ISRUsart1() {
    let sr = cpu::read!(USART1.sr);
    // ORE (overrun) also raises the receive interrupt
    if sr & ((1 << USART1::sr::RXNE) | (1 << USART1::sr::ORE)) != 0 {
        usart1_rx::receive_next(sr);
    }
    if sr & (1 << USART1::sr::TXE) != 0 {
        usart1_tx::send_next();
    }
}

#[cfg(any(feature = "std", not(feature = "stm32f405")))]
pub fn write1_dma(_data: &[u8]) {
    panic!("Not implemented");
}

/// USART1 transmit through DMA2 stream 7, channel 4 (RM0090 table 43).
#[cfg(all(not(feature = "std"), feature = "stm32f405"))]
mod usart1_dma {
    use super::*;
    use core::sync::atomic::{AtomicU8, Ordering, fence};

    const CHANNEL: u32 = 4;
    const STREAM7_FLAGS: u32 = (1 << DMA2::hifcr::CTCIF7)
        | (1 << DMA2::hifcr::CHTIF7)
        | (1 << DMA2::hifcr::CTEIF7)
        | (1 << DMA2::hifcr::CDMEIF7)
        | (1 << DMA2::hifcr::CFEIF7);

    const BUSY: u8 = 0;
    const DONE: u8 = 1;
    const ERROR: u8 = 2;

    /// How the current transfer is going. `write1_dma` sets BUSY and the
    /// interrupt handler, which alone clears the DMA flags, sets the result.
    static STATE: AtomicU8 = AtomicU8::new(DONE);

    #[unsafe(no_mangle)]
    #[cfg(not(feature = "std"))]
    #[cfg(feature = "stm32f405")]
    #[inline(never)]
    pub extern "C" fn ISRDma2Stream7() {
        let error = cpu::read!(DMA2.hisr[TEIF7;1]) != 0;
        let complete = cpu::read!(DMA2.hisr[TCIF7;1]) != 0;
        if error || complete {
            cpu::write!(DMA2.hifcr, STREAM7_FLAGS);
            STATE.store(if error { ERROR } else { DONE }, Ordering::Release);
        }
    }

    /// Sends `data` on USART1 using DMA, and returns once the last byte has
    /// been handed to the UART. Call `init1` first.
    ///
    /// Do not call this from an interrupt handler: it waits for the DMA
    /// interrupt, which could then never run. `data` must not be in CCM RAM,
    /// which the DMA can not reach.
    #[inline(never)]
    pub fn write1_dma(data: &[u8]) {
        // let bytes queued by `write1` go first, so the two do not get mixed
        while !usart1_tx::USART1_TX_RING.is_empty() {
            core::hint::spin_loop();
        }

        // turn on the DMA2 clock, and read back so it is running before use
        cpu::write!(RCC.ahb1enr[DMA2EN;1], 1);
        let _ = cpu::read!(RCC.ahb1enr);

        // ISER2 covers interrupts 64 to 95
        cpu::write!(NVIC.iser2, 1 << (IRQ::DMA2_Stream7 - 64));

        cpu::write!(USART1.cr3[DMAT;1], 1);

        // the transfer counter is only 16 bits
        for chunk in data.chunks(u16::MAX as usize) {
            // a stream can only be set up while it is disabled
            cpu::write!(DMA2.s7cr, 0);
            while cpu::read!(DMA2.s7cr[EN;1]) != 0 {}
            cpu::write!(DMA2.hifcr, STREAM7_FLAGS);

            cpu::write!(DMA2.s7par, unsafe { ptr::addr_of!((*USART1).dr) } as u32);
            cpu::write!(DMA2.s7m0ar, chunk.as_ptr() as u32);
            cpu::write!(DMA2.s7ndtr, chunk.len() as u32);

            // bytes, memory to peripheral, stop at the end (not circular)
            let cr: u32 = (CHANNEL << DMA2::s7cr::CHSEL)
                | (1 << DMA2::s7cr::MINC)
                | (0b01 << DMA2::s7cr::DIR)
                | (1 << DMA2::s7cr::TCIE)
                | (1 << DMA2::s7cr::TEIE);
            cpu::write!(DMA2.s7cr, cr);

            STATE.store(BUSY, Ordering::Relaxed);
            // `data` and STATE must be in RAM before the DMA starts
            fence(Ordering::SeqCst);
            cpu::write!(DMA2.s7cr, cr | (1 << DMA2::s7cr::EN));

            while STATE.load(Ordering::Acquire) == BUSY {
                core::hint::spin_loop();
            }
            if STATE.load(Ordering::Acquire) == ERROR {
                panic!("DMA transfer error");
            }
        }

        cpu::write!(USART1.cr3[DMAT;1], 0);
    }
}

#[cfg(all(not(feature = "std"), feature = "stm32f405"))]
pub use usart1_dma::write1_dma;

/// USART2, the link to the Net chip, with DMA in both directions: DMA1
/// channel 4, stream 5 receives and stream 6 transmits (RM0090 table 42).
///
/// Receive needs no interrupt. Stream 5 runs in circular mode over the
/// receive ring's storage, so bytes land in RAM with no CPU time, and
/// `receive2` reads the DMA's position (NDTR) to see how far it got.
///
/// Transmit never waits. `send2` copies a frame into the transmit ring and,
/// if stream 6 is idle, starts it on the ring's oldest bytes. The stream 6
/// interrupt releases the bytes it sent and starts the next run of them.
///
/// The simulator has no DMA and no interrupts: the registers are set up the
/// same way, but nothing is received, and stream 6 never finishes, so once
/// the transmit ring is full `send2` refuses more.
#[cfg(feature = "stm32f405")]
mod usart2 {
    use super::*;
    use core::sync::atomic::{AtomicUsize, Ordering, fence};
    use nstd::ring::RingBuffer;

    const CHANNEL: u32 = 4;

    /// 20 ms of input at 1 Mbaud, so the reader has that long between calls.
    const RX_SIZE: usize = 2048;
    /// Room for one largest HALO frame (1040 bytes) while another is sent.
    const TX_SIZE: usize = 2048;

    /// The receive DMA is the only producer and `receive2` the only consumer.
    static RX_RING: RingBuffer<RX_SIZE> = RingBuffer::new();
    /// `send2` is the only producer. The consumer is `start_tx`, run either
    /// by `send2` while stream 6 is idle or by `ISRDma1Stream6`, never both.
    static TX_RING: RingBuffer<TX_SIZE> = RingBuffer::new();
    /// Bytes stream 6 is sending, or 0 while it is idle.
    static TX_SENDING: AtomicUsize = AtomicUsize::new(0);

    const STREAM5_FLAGS: u32 = (1 << DMA1::hifcr::CTCIF5)
        | (1 << DMA1::hifcr::CHTIF5)
        | (1 << DMA1::hifcr::CTEIF5)
        | (1 << DMA1::hifcr::CDMEIF5)
        | (1 << DMA1::hifcr::CFEIF5);
    const STREAM6_FLAGS: u32 = (1 << DMA1::hifcr::CTCIF6)
        | (1 << DMA1::hifcr::CHTIF6)
        | (1 << DMA1::hifcr::CTEIF6)
        | (1 << DMA1::hifcr::CDMEIF6)
        | (1 << DMA1::hifcr::CFEIF6);

    /// Sets up USART2 for 8N1 at `baud_rate` and starts the receive DMA.
    #[inline(never)]
    pub fn init2(baud_rate: u64, tx_pin: gpio::Pin, rx_pin: gpio::Pin) {
        cpu::write!( RCC.apb1enr[USART2EN;1], 1);
        cpu::write!( RCC.ahb1enr[GPIOAEN;1], 1);
        cpu::write!( RCC.ahb1enr[DMA1EN;1], 1);
        // read back so the clocks are running before use
        let _ = cpu::read!(RCC.ahb1enr);

        tx_pin.alt_fun(7, false); // AF7 work for USART1 to 3
        rx_pin.alt_fun(7, false);

        // USART2 is on APB1, which is 42 MHz: 1 Mbaud divides exactly
        let apb_freq: u64 = 42_000_000;
        let div_fixed3: u64 = 1000 * apb_freq / (16 * baud_rate);
        let mantissa: u64 = div_fixed3 / 1000;
        let frac: u64 = (div_fixed3 % 1000) * 16 / 1000;
        cpu::write!( USART2.brr[DIV_Mantissa;12], mantissa as u32);
        cpu::write!( USART2.brr[DIV_Fraction;4], frac as u32);

        cpu::write!( USART2.cr1[M;1], 0); // 8 data bits
        cpu::write!( USART2.cr1[PCE;1], 0); // no parity
        cpu::write!( USART2.cr2[STOP;2], 0b00); // 1 stop bit
        cpu::write!( USART2.cr3[DMAR;1], 1); // receive by DMA
        cpu::write!( USART2.cr3[DMAT;1], 1); // transmit by DMA

        // Receive: stream 5, peripheral to memory, circular over the whole
        // ring, so it never stops and needs no interrupt.
        cpu::write!(DMA1.s5cr, 0);
        while cpu::read!(DMA1.s5cr[EN;1]) != 0 {}
        cpu::write!(DMA1.hifcr, STREAM5_FLAGS);
        cpu::write!(DMA1.s5par, unsafe { ptr::addr_of!((*USART2).dr) } as u32);
        cpu::write!(DMA1.s5m0ar, RX_RING.as_mut_ptr() as u32);
        cpu::write!(DMA1.s5ndtr, RX_SIZE as u32);
        let cr: u32 =
            (CHANNEL << DMA1::s5cr::CHSEL) | (1 << DMA1::s5cr::MINC) | (1 << DMA1::s5cr::CIRC);
        cpu::write!(DMA1.s5cr, cr);
        fence(Ordering::SeqCst);
        cpu::write!(DMA1.s5cr, cr | (1 << DMA1::s5cr::EN));

        // Transmit: stream 6 is set up for each run of bytes by `start_tx`.
        // ISER0 covers interrupts 0 to 31
        cpu::write!(NVIC.iser0, 1 << IRQ::DMA1_Stream6);

        cpu::write!( USART2.cr1[TE;1], 1); // transmit enable
        cpu::write!( USART2.cr1[RE;1], 1); // receive enable
        cpu::write!( USART2.cr1[UE;1], 1); // uart enable
    }

    /// Lends `f` the bytes received and not yet read, oldest first, and drops
    /// as many as `f` returns. `f` is called once, or twice when the bytes
    /// wrap around the end of the ring. Call `init2` first.
    ///
    /// The DMA only reaches unread bytes if this is called less often than
    /// the ring fills (20 ms at 1 Mbaud). Then it overwrites them, and the
    /// HALO checksum rejects the damaged frames.
    ///
    /// Do not call this from an interrupt handler: the ring allows only one
    /// reader.
    pub fn receive2(mut f: impl FnMut(&[u8]) -> usize) {
        let ndtr = cpu::read!(DMA1.s5ndtr) as usize;
        RX_RING.commit_to_position(RX_SIZE - ndtr);
        for _ in 0..2 {
            let (start, len) = RX_RING.used_region();
            if len == 0 {
                return;
            }
            // SAFETY: the region is published bytes inside the ring's static
            // storage, and the DMA writes after them, not into them.
            let bytes = unsafe { core::slice::from_raw_parts(start, len) };
            let used = f(bytes);
            RX_RING.consume(used);
            if used < len {
                return;
            }
        }
    }

    /// Queues `data` to be sent on USART2 by DMA and returns at once. Returns
    /// false, and queues nothing, if the ring does not have room for all of
    /// it, so a frame is never sent in part.
    ///
    /// Do not call this from an interrupt handler: the ring allows only one
    /// writer.
    pub fn send2(data: &[u8]) -> bool {
        if TX_RING.free() < data.len() {
            return false;
        }
        TX_RING.push_slice(data);
        // While stream 6 is busy its interrupt will pick these bytes up. When
        // it is idle no interrupt is pending, so starting it here is safe.
        if TX_SENDING.load(Ordering::Acquire) == 0 {
            start_tx();
        }
        true
    }

    /// Starts stream 6 on the oldest contiguous bytes in the transmit ring,
    /// if there are any.
    fn start_tx() {
        let (start, len) = TX_RING.used_region();
        TX_SENDING.store(len, Ordering::Release);
        if len == 0 {
            return;
        }
        // a stream can only be set up while it is disabled
        cpu::write!(DMA1.s6cr, 0);
        while cpu::read!(DMA1.s6cr[EN;1]) != 0 {}
        cpu::write!(DMA1.hifcr, STREAM6_FLAGS);

        cpu::write!(DMA1.s6par, unsafe { ptr::addr_of!((*USART2).dr) } as u32);
        cpu::write!(DMA1.s6m0ar, start as u32);
        cpu::write!(DMA1.s6ndtr, len as u32); // at most TX_SIZE

        // bytes, memory to peripheral, stop at the end (not circular)
        let cr: u32 = (CHANNEL << DMA1::s6cr::CHSEL)
            | (1 << DMA1::s6cr::MINC)
            | (0b01 << DMA1::s6cr::DIR)
            | (1 << DMA1::s6cr::TCIE)
            | (1 << DMA1::s6cr::TEIE);
        cpu::write!(DMA1.s6cr, cr);
        // the bytes must be in RAM before the DMA reads them
        fence(Ordering::SeqCst);
        cpu::write!(DMA1.s6cr, cr | (1 << DMA1::s6cr::EN));
    }

    /// Runs when stream 6 has handed its last byte to USART2, or failed.
    /// Either way the bytes are done with: a lost frame is caught by the HALO
    /// response timeout.
    #[cfg(not(feature = "std"))]
    #[unsafe(no_mangle)]
    #[inline(never)]
    pub extern "C" fn ISRDma1Stream6() {
        let flags = cpu::read!(DMA1.hisr);
        if flags & ((1 << DMA1::hisr::TCIF6) | (1 << DMA1::hisr::TEIF6)) == 0 {
            return;
        }
        cpu::write!(DMA1.hifcr, STREAM6_FLAGS);
        TX_RING.consume(TX_SENDING.load(Ordering::Acquire));
        start_tx();
    }
}

#[cfg(feature = "stm32f405")]
pub use usart2::{init2, receive2, send2};

#[cfg(feature = "stm32f072")]
pub fn write1(c: u8) {
    // Wait until transmit data register is empty
    while cpu::read!(USART1.isr[TXE;1]) == 0 {}
    // Write the byte to the data register
    cpu::write!(USART1.tdr, c as u32);
}

#[cfg(feature = "stm32f072")]
pub fn write2(c: u8) {
    // Wait until transmit data register is empty
    while cpu::read!(USART2.isr[TXE;1]) == 0 {}
    // Write the byte to the data register
    cpu::write!(USART2.tdr, c as u32);
}

#[cfg(feature = "stm32f072")]
pub fn empty2() -> bool {
    // Wait until transmit data register is empty
    cpu::read!(USART2.isr[RXNE;1]) == 0
}

#[cfg(feature = "stm32f072")]
pub fn empty1() -> bool {
    // Wait until transmit data register is empty
    cpu::read!(USART1.isr[RXNE;1]) == 0
}

#[cfg(feature = "stm32f072")]
pub fn read2() -> u8 {
    // Wait until receive data register is empty
    while cpu::read!(USART2.isr[RXNE;1]) == 0 {}
    // Write the byte to the data register
    cpu::read!(USART2.rdr) as u8
}

#[cfg(feature = "stm32f072")]
pub fn read1() -> u8 {
    // Wait until receive data register is empty
    while cpu::read!(USART1.isr[RXNE;1]) == 0 {}
    // Write the byte to the data register
    cpu::read!(USART1.rdr) as u8
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::clock;

    #[test]
    fn test_uart() {
        clock::init(16_000_000);

        let tx = gpio::Pin(cpu::GPIOA, 9);
        let rx = gpio::Pin(cpu::GPIOA, 10);
        let baud_rate: u64 = 115200;

        init1(baud_rate, tx, rx);
        write1(b'O');
        write1(b'K');
    }
}

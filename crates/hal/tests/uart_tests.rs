#![no_std]

#[cfg(feature = "std")]
extern crate std;

#[cfg(test)]
mod tests {
    use core::ptr;
    use hal::cpu::{self, DMA1, GPIOA, IRQ, NVIC, RCC, USART2};
    use hal::{gpio, uart};

    fn init2() {
        hal::init(0);
        uart::init2(1_000_000, gpio::Pin(GPIOA, 2), gpio::Pin(GPIOA, 3));
    }

    #[test]
    fn test_init2_registers() {
        init2();

        // USART2EN, and DMA1EN for the two streams
        assert_eq!(hal::read!(RCC.apb1enr[17;1]), 1);
        assert_eq!(hal::read!(RCC.ahb1enr[21;1]), 1);

        // 42 MHz / (16 * 1000000) = 2.625, which is 2 and 10/16
        assert_eq!(hal::read!(USART2.brr), (2 << 4) | 10);

        // UE, TE and RE, with 8 data bits, no parity and no interrupts
        let cr1 = (1 << 13) | (1 << 3) | (1 << 2);
        assert_eq!(hal::read!(USART2.cr1), cr1);
        // 1 stop bit
        assert_eq!(hal::read!(USART2.cr2), 0);
        // DMAT and DMAR
        assert_eq!(hal::read!(USART2.cr3), (1 << 7) | (1 << 6));

        // stream 5 receives on channel 4, circular over the 2 KiB ring
        assert_eq!(hal::read!(DMA1.s5ndtr), 2048);
        let s5cr = (4 << 25) | (1 << 10) | (1 << 8) | 1;
        assert_eq!(hal::read!(DMA1.s5cr), s5cr);

        // only the transmit stream interrupts
        assert_eq!(hal::read!(NVIC.iser0), 1 << IRQ::DMA1_Stream6);
        assert_eq!(hal::read!(NVIC.iser1) & (1 << (IRQ::USART2 - 32)), 0);
    }

    #[test]
    fn test_init2_pins() {
        init2();

        // PA2 and PA3 are in alternate function mode, using AF7
        assert_eq!(hal::read!(GPIOA.moder[4;4]), 0b1010);
        assert_eq!(hal::read!(GPIOA.afrl[8;8]), 0x77);
    }

    #[test]
    fn test_send2_starts_stream6() {
        init2();
        assert!(uart::send2(b"HALO"));
        // memory to peripheral on channel 4, with the transfer complete and
        // error interrupts, for the 4 bytes
        assert_eq!(hal::read!(DMA1.s6ndtr), 4);
        let s6cr = (4 << 25) | (1 << 10) | (0b01 << 6) | (1 << 4) | (1 << 2) | 1;
        assert_eq!(hal::read!(DMA1.s6cr), s6cr);
        // a frame that does not fit is refused whole
        assert!(!uart::send2(&[0; 4096]));
    }

    #[test]
    fn test_receive2_starts_empty() {
        init2();
        let mut called = false;
        uart::receive2(|bytes| {
            called = true;
            bytes.len()
        });
        assert!(!called);
    }
}

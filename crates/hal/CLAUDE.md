# hal crate

- Register access only through `cpu::read!` / `cpu::write!`.
- The width in `cpu::write!(RCC.pllcfgr[PLLM;6], v)` is typed by hand. Check it against the
  register table in the reference manual every time. Past bugs were exactly this:
  PLLM (6 bits), DMA CHSEL (3 bits), USART BRR mantissa (12 bits).
- Field offsets come from the generated `svd_stm32f405.rs` / `svd_stm32f0x2.rs`. Do not edit them.
- GPIO: configure OTYPER/OSPEEDR/PUPDR/AFR first and set MODER last (see gpio.rs).
- Enable the peripheral clock in RCC before touching the peripheral, and set the enable bit
  (SPE, UE, ...) only after configuration.
- Code under `#[cfg(feature = "stm32f405")]` and `#[cfg(feature = "stm32f072")]` must both build:
  run `make build` and `make build-mgmt`.
- Each public fn gets a doc comment naming the reference-manual section it implements.
- References: STM32F405 = doc/rm0090-stm32f405-ref-manual.pdf, pins and AF = doc/stm32f405zg.pdf;
  STM32F072 = doc/rm0091-stm32f0x2-ref-manual.pdf, doc/stm32f072c8.pdf;
  Cortex-M4 core = doc/pm0214-cortexm4-programming-manual.pdf.

# hactar19 (EV19) Board Support Specification

Status: Draft
Owner: @suhasHere
Issue: #161 (uses the hardware reference from #165)

## 1. Scope
What the UI firmware (STM32F405RG) must do to run on EV19, selected with the
`bsp/board-hactar19` feature. The source of truth for pins and peripheral settings is
docs/board/hactar19-ioc.md. It is generated from Quicr/hactar `firmware/ui/ui.ioc` and must not
be edited by hand. Electrical limits come from RM0090 Rev 21.

In scope: clocks, console UART, pin assignment for existing drivers (LEDs, buttons, display),
and the pins later drivers need, as constants.

Effect on other boards: REQ-EV19-003 changes PLLQ from 4 to 7 on every STM32F405 board.
On hactar12 and blinkA, PLL48CK moves from 84 MHz (above the RM0090 limit) to 48 MHz.
SYSCLK, AHB, APB1 and APB2 are unchanged. No current code uses USB, SDIO or the RNG. Not in scope: new drivers for the keyboard (#172),
NET UART (#162), I2C EEPROM (#173) and audio (#171). Each of those gets its own spec.

## 2. Requirements

### Clock
- **REQ-EV19-001** The board MUST start from a 12 MHz HSE in bypass mode (external clock on PH0),
  as in ui.ioc `RCC.HSE_VALUE` and the C++ `RCC_HSE_BYPASS` setting.
- **REQ-EV19-002** The main PLL MUST use M=6, N=168, P=2, Q=7, giving a 2 MHz VCO input,
  336 MHz VCO, 168 MHz SYSCLK and 48 MHz PLL48CK (ui.ioc `RCC.PLL*`).
- **REQ-EV19-003** For every supported HSE, the PLL settings MUST respect RM0090 Rev 21 §7.3.2:
  VCO input 1 to 2 MHz, VCO output 100 to 432 MHz, PLL48CK at most 48 MHz.

### Console
- **REQ-EV19-010** The console MUST use USART1 on PA9 (TX) and PA10 (RX) at 1 000 000 baud,
  8 data bits, even parity, 1 stop bit, matching ui.ioc `USART1.*` and the MGMT link firmware.
- **REQ-EV19-011** USART1 BRR MUST be computed per RM0090 Rev 21 §30.3.4. At 84 MHz APB2,
  1 Mbaud is mantissa 5, fraction 4.

### Pins
- **REQ-EV19-020** Every pin constant in `board::info` for `board-hactar19` MUST be the pin whose
  label in docs/board/hactar19-ioc.md matches it. A test reads the generated table and compares.
- **REQ-EV19-021** The LEDs (UI_LED_R/G/B) are active low. `LEDS_INVERTED` MUST be true.
- **REQ-EV19-022** PTT_BTN and PTT_AI_BTN have pull-ups and read low when pressed.
  `PTT_BUTTON_PULL_UP` and `AI_BUTTON_PULL_UP` MUST be true.
- **REQ-EV19-023** EV19 has no debug pin. The BSP MUST NOT drive `DEBUG1_PIN` when
  `NUM_DEBUG_PINS` is 0.

### Build
- **REQ-EV19-030** `make build-19` MUST build the UI firmware for EV19, and CI MUST run it.
- **REQ-EV19-031** Exactly one board feature MUST be selected. Combining `board-hactar19` with
  another board MUST fail to compile.
- **REQ-EV19-032** Existing boards (hactar12, blinkA, sim) MUST keep their pins, and their
  existing tests MUST still pass.

## 3. Interfaces
`bsp::board::info` constants for `board-hactar19`: the same set every board defines, plus EV19
pins for upcoming drivers. The upcoming-driver pins are `KB_COLS`, `KB_ROWS`, `NET_TX`, `NET_RX`, `UI_READY`, `NET_READY`,
`I2C1_SCL`, `I2C1_SDA`, `VOLUME_UP` and `PLUG_DETECT`.

## 4. Errors and timing
If HSE never becomes ready, startup waits forever. That matches the other boards. A watchdog
reset is a separate question.

## 5. Open questions
- `hal::uart::write1_dma` (experimental, only called under `if false`) forces 115200 8N1 and
  overwrites RCC_AHB1ENR / RCC_APB2ENR. It must not be enabled on EV19 until it is rewritten
  with read-modify-write and the board's console settings.
- PD2 (VOLUME_DOWN) needs a GPIOD base address. The generated `svd_stm32f405.rs` defines only
  GPIOA to GPIOC, so svd2rusty must emit GPIOD (#167) before it can be used.
- Answered: the 12 MHz MCLK is shared with the audio codec, which on EV19 is the ES8311, not the
  WM8960 (Quicr/hactar `hardware/ev19.2/audio.kicad_sch`, `firmware/ui/docs/ui-peripherals.md:163`).
- Should USART1 use RTS/CTS? The schematic routes them, but ui.ioc doesn't enable them.

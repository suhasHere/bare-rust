# hactar19 (EV19) board

The UI MCU (STM32F405RG) setup on EV19, and what it means for hactar-rust. The complete pin,
clock, UART, timer, DMA and interrupt tables are generated in [hactar19-ioc.md](hactar19-ioc.md),
from the C++ firmware's CubeMX project in Quicr/hactar. Physical wiring between chips comes from
the EV19.2 schematic labels (Quicr/hactar `hardware/ev19.2`).

## What changes from hactar12

| Item | hactar12 (`board-hactar12`) | EV19 (`board-hactar19`) | Source |
|------|-----------------------------|-------------------------|--------|
| HSE | 24 MHz crystal | 12 MHz external clock on PH0 (net `MCLK`), HSE **bypass** | ui.ioc `RCC.HSE_VALUE`, main.c `RCC_HSE_BYPASS` |
| PLL | M=12, N=168, P=2, Q=4 | M=6, N=168, P=2, Q=7 | ui.ioc `RCC.PLL*` |
| PLL48CK (USB, RNG, SDIO) | 84 MHz, above the 48 MHz limit | 48 MHz | RM0090 Rev 21 §7.3.2 p.228, PLLQ caution |
| LEDs | PA6 / PC5 / PA1, active low | PC6 / PC7 / PC8, active low (TIM3 CH1-3 in the C++ build) | ui.ioc; `LedROn()` writes LOW |
| PTT, AI buttons | PC0, PC1, pull-up | PC0, PC1, pull-up (unchanged) | ui.ioc |
| Display CS / DC / RST / BL | PB8 / PB9 / PC13 / PC14 | PB3 / PB8 / PB9 / PA8 | ui.ioc |
| Display SPI | SPI1 PA5 SCK, PA7 MOSI | same; PA6 is now SPI1 MISO | ui.ioc |
| Display controller | ILI9341 | ILI9341 (C++ driver `graphics/ili9341.cc`) | Quicr/hactar firmware/ui |
| USART1 (to MGMT, console) | PA9 / PA10, 115200 8N1 | PA9 / PA10, **1 000 000 baud, 8 data + even parity** | ui.ioc `USART1.*` |
| Debug pin | PA11 | none | ui.ioc (no free debug pin) |

## New on EV19 (no driver in hactar-rust yet)

| Function | Pins | Issue |
|----------|------|-------|
| Keyboard matrix, 5 columns (outputs) x 7 rows (inputs, pull-down) | COL1-5: PB11, PB12, PB13, PB14, PC15. ROW1-7: PC4, PC5, PC9, PC12, PC13, PC14, PB15 | #172 |
| USART2 to NET | PA2 TX, PA3 RX (pull-down), 460800 8N1, DMA1 streams 5/6 | #162 |
| UI_READY (out) / NET_READY (in, EXTI3) | PC2 / PC3 | #162 |
| I2C1: EEPROM and ES8311 codec control | PB6 SCL, PB7 SDA | #173, #171 |
| I2S3 full duplex slave, to the ES8311 | PC10 BCLK, PA15 LRC, PB5 DAC data, PB4 ADC data | #171 |
| Volume up / down, plug detect, mic IO | PB10 / PD2, PB1, PA4 | |
| UI_STAT (out), UI_BOOT1 (in) | PC11, PB2 | |

## Bring-up notes
- MGMT on EV19 runs the `link` firmware (Quicr/hactar `link` submodule). It talks to the UI over
  USART1 at 1 Mbaud 8E1. The UI must use the same settings, or the console bridge to USB shows nothing.
- PH0 and PH1 are the oscillator pins. They cannot be used as GPIO.
- The C++ build drives the LEDs with TIM3 PWM. hactar-rust drives them as plain GPIO outputs,
  which works on the same pins.

## Open questions
- Audio codec: EV19 has an **ES8311** (`hardware/ev19.2/audio.kicad_sch`; the C++ driver uses
  7-bit address 0x18, `firmware/ui/inc/audio_chip.hh:78`). The WM8960 was on hactar12. Its master
  clock is the same 12 MHz `MCLK` net that feeds PH0 (C++ `firmware/ui/docs/ui-peripherals.md:163`).
- Does MGMT need the UI's RTS/CTS lines (`UI_RTS1_MGMT`, `UI_CTS1_MGMT`)? The ioc doesn't enable
  hardware flow control on USART1.

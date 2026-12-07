#!/bin/bash
# Regenerate the register constants in src/svd_*.rs. Never edit those files by hand.
# Needs svd2rusty with I2C/GPIOD support (Quicr/svd2rusty branch i2c-gpiod, commit 6a1c0f3 or later)
# and the SVD files from that repo:
#   SVD2RUSTY=/path/to/svd2rusty/target/release/svd2rusty SVD_DIR=/path/to/svd2rusty crates/hal/gen.sh
set -euo pipefail
cd "$(dirname "$0")"
SVD_DIR=${SVD_DIR:?set SVD_DIR to a checkout of Quicr/svd2rusty}
SVD2RUSTY=${SVD2RUSTY:-svd2rusty}

"$SVD2RUSTY" "$SVD_DIR/STM32F405.svd" RCC FLASH WWDG DBG -USART6 +USART1 SPI1 TIM1 TIM2 DMA2 \
    GPIOA +GPIOB +GPIOC +GPIOD -I2C3 +I2C1 | rustfmt > src/svd_stm32f405.rs
"$SVD2RUSTY" "$SVD_DIR/STM32F0x2.svd" RCC FLASH WWDG DBGMCU USART1 +USART2 GPIOA +GPIOB \
    | rustfmt > src/svd_stm32f0x2.rs

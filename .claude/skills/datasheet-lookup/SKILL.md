---
name: datasheet-lookup
description: Find register addresses, bit fields, widths, reset values, timings, pin alternate functions or LCD commands in the Hactar datasheets and return them with page citations. Use whenever code depends on a hardware fact.
---

# Datasheet lookup

Sources are docs/datasheets/*.md, the text of doc/*.pdf with a `=== page N ===` line before each page.
If they are missing, run `scripts/datasheets-to-text.sh` first (about 2 minutes).
docs/datasheets/INDEX.md says which document covers which chip, and its revision.

1. Pick the document:
   - STM32F405 registers: rm0090. RCC for the F405/407 is chapter 7. Chapter 6 is F42x/43x and reads almost the same, so check the chapter title above your hit.
   - STM32F405 pins and AF numbers: stm32f405zg (alternate function mapping table).
   - STM32F072 registers: rm0091. Pins and AF: stm32f072c8.
   - Cortex-M4 core (NVIC, SysTick, SCB): pm0214. Boot pins and system bootloader: an2606.
   - LCD controller commands: ILI9341.
2. Search for the register name and its section title, e.g.
   `grep -n 'RCC PLL configuration register (RCC_PLLCFGR)' docs/datasheets/rm0090-*.md`.
   Skip the table-of-contents hits near the top of the file.
3. Read the whole register table with `sed -n 'A,Bp'`, not just the matching line.
4. Find the page with
   `awk '/^=== page /{p=$3} NR==LINE{print p}' FILE`.
5. Report each fact as: value | document §section, table or figure | page N.
6. Bit-field diagrams often extract badly. If the bit positions are unclear, or two sources
   disagree, say so and quote both. Never fill a gap from memory.

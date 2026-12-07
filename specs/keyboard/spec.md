# Keyboard Matrix Specification

Status: Draft
Owner: @suhasHere
Issue: #172

## 1. Scope
Scanning the EV19 Q10 keyboard (5 x 7 matrix) and turning key presses into characters for
`KeyboardTask`.

Sources:
- Pins: docs/board/hactar19-ioc.md (`KB_COL1-5` outputs, `KB_ROW1-7` inputs with pull-down) and
  `board::info::KB_COLS` / `KB_ROWS`.
- Key layout: the physical Q10 matrix as encoded in Quicr/hactar `firmware/ui/inc/keyboard.hh:11-91`
  (Base_Char_Map, Symb_Char_Map, modifier positions). There is no datasheet for this keyboard.
- Scan method: Quicr/hactar `firmware/ui/src/keyboard.cc:30-61` (drive a column high, read the rows),
  changed so unselected columns are hi-Z instead of driven low (decision in section 5).

The C++ timing (200 ms debounce, 300 ms repeat, `app_main.cc:160`) is recorded below as a reference
only. This spec sets its own values.

Not in scope: Alt combinations, caps lock and symbol lock, and what Mic and Speaker do. They are
reported as modifiers and produce no character.

## 2. Requirements

### Scanning
- **REQ-KEY-001** A scan selects one column at a time. The selected column is a push-pull output
  driven high, and every other column is an input with no pull (hi-Z), so two held keys in one row
  never connect a high output to a low one. All 7 rows are then read. A row that reads high is a
  pressed key at (column, row). Rows have pull-downs, so an open switch reads low.
- **REQ-KEY-002** Column i (0-4) is `KB_COLS[i]` (KB_COL1-5) and row j (0-6) is `KB_ROWS[j]`
  (KB_ROW1-7). Between scans, and after `init`, every column is a hi-Z input with no pull. Rows are
  inputs with pull-down.
- **REQ-KEY-003** A scan is one pass over the 5 columns, with no delays. `KeyboardTask` calls it
  every 10 ms (its existing period).

### Debounce and repeat
- **REQ-KEY-010** A change of a key's state (press or release) is accepted only if at least
  `DEBOUNCE_US` (20 ms) has passed since that key's last accepted change. Changes inside the
  window are ignored. A key that has never changed is accepted at once.
- **REQ-KEY-011** A character key that stays pressed repeats its character every `REPEAT_US`
  (300 ms) after the last time it was reported. Modifier keys never repeat.
- **REQ-KEY-012** Time comes from `hal::timer::MicroSeconds`, and differences use its wrap-aware `sub`.

### Characters
- **REQ-KEY-020** Letters are lowercase. While either Shift key (col 1 row 6, col 2 row 3) is held,
  they are uppercase.
- **REQ-KEY-021** While Sym (col 0 row 2) is held, the symbol map is used (for example col 0 row 0
  gives `#`, and col 0 row 1 gives `1`).
- **REQ-KEY-022** Sym, Alt (col 0 row 4), both Shifts, Mic (col 0 row 6, base map) and Speaker
  (col 4 row 4, symbol map) produce no character.
- **REQ-KEY-023** Enter (col 3 row 3) gives 0x0D, Backspace (col 4 row 3) gives 0x08, Space
  (col 0 row 5) gives 0x20, and the `$` key (col 4 row 4, base map) gives `$`.

### Output
- **REQ-KEY-030** Characters go into a FIFO of 16. When it is full, new characters are dropped.
  `Keyboard::get_key()` returns the oldest character, or 0 when the FIFO is empty.
- **REQ-KEY-031** Scanning runs only on `board-hactar19`. Other boards keep their current
  `get_key` behaviour.
- **REQ-KEY-032** On a board with a keyboard matrix, the PTT button MUST NOT also type characters.
  `KeyboardTask` currently mocks a keyboard with PTT on boards without one, typing `A` and Enter.
  `bsp::keyboard::HAS_MATRIX` tells the task which kind of board it is on.

## 3. Interfaces
```
bsp::keyboard::Matrix (trait): select(col, high), rows() -> u8 (bit j = row j)
bsp::keyboard::Scanner:        new(), scan(&mut matrix, now: MicroSeconds), pop() -> u8
bsp::keyboard::Keyboard:       init(), scan(now) [hactar19], get_key() -> u8
```
The scanner logic is behind the `Matrix` trait so it can be tested on the host with a fake matrix.

## 4. Errors and timing
- Reading a row right after driving a column relies on GPIO input sampling every AHB clock. The C++
  firmware does the same with no settle time.
- A full scan is 5 column writes and 5 row reads (about 1 us at 168 MHz).

## 5. Open questions
- Decided 2026-12-06 (@suhasHere): option (a), hi-Z unselected columns. The C++ scheme drove every
  unselected column low, push-pull. With two keys held in the same row (Shift+A, Shift+F, Sym+5 …)
  that connected a high output to a low output through the switches, unless the Q10 matrix has
  diodes (unknown). KB_COL5 is PC15, which must not source current (STM32F405 datasheet Table 7
  note 3, p.60). With hi-Z columns, only the selected column drives anything. Holding several keys
  can still cause ghosting (a phantom key in a rectangle of three held keys); that needs diodes to
  avoid. Confirm on the bench.
- Debounce of 20 ms or the C++ 200 ms? 200 ms limits how fast the same key can be retyped.
- First repeat at 300 ms, or a longer initial delay (500 ms is common)?
- The C++ code sets `Spk_Col = 0`, but Speaker is in column 4 of its own symbol map. That looks like a
  C++ bug. This spec uses column 4.
- Does the rows' settle time need a short delay on real hardware? Check on the bench.

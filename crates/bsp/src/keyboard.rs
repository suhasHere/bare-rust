//! # Keyboard Module
//!
//! Scans the Q10 keyboard matrix and turns key presses into characters
//! (specs/keyboard/spec.md).
//!
//! The keyboard is a matrix of 5 columns and 7 rows. A scan drives one column high at a time
//! and reads the rows: a row that reads high is a pressed key (REQ-KEY-001). Unselected
//! columns are hi-Z inputs, so two held keys in one row never connect a driven-high column to
//! a driven-low one. Rows are inputs with pull-downs.
//!
//! The scanning logic (`Scanner`) works on any `Matrix`, so it can be tested on the host.
//! On `board-hactar19` the `Keyboard` scans the real pins; other boards have no matrix yet.
//!

extern crate hal;

#[cfg(feature = "std")]
extern crate std;

use hal::timer::MicroSeconds;

/// True on boards with a keyboard matrix; KeyboardTask then stops mocking keys with PTT
/// (REQ-KEY-032).
pub const HAS_MATRIX: bool = cfg!(feature = "board-hactar19");

pub const COLS: usize = 5;
pub const ROWS: usize = 7;

/// A key's state change is accepted at most once per 20 ms (REQ-KEY-010)
pub const DEBOUNCE_US: u64 = 20_000;

/// A held character key repeats every 300 ms (REQ-KEY-011)
pub const REPEAT_US: u64 = 300_000;

/// Characters waiting for `get_key` (REQ-KEY-030)
pub const QUEUE_LEN: usize = 16;

/// Drives columns and reads rows.
pub trait Matrix {
    /// Drives column `col` high (selected) or releases it to hi-Z.
    fn select(&mut self, col: usize, high: bool);
    /// Row levels for the column that is high: bit j is row j.
    fn rows(&mut self) -> u8;
}

// Key positions as (column, row), from Quicr/hactar firmware/ui/inc/keyboard.hh:11-36.
// Speaker is column 4 (the C++ Spk_Col = 0 looks like a bug; see the spec's open questions).
const SYM: (usize, usize) = (0, 2);
const ALT: (usize, usize) = (0, 4);
const LEFT_SHIFT: (usize, usize) = (1, 6);
const RIGHT_SHIFT: (usize, usize) = (2, 3);
const MODIFIERS: [(usize, usize); 4] = [SYM, ALT, LEFT_SHIFT, RIGHT_SHIFT];

const NONE: u8 = 0; // key gives no character (REQ-KEY-022)
const ENT: u8 = 0x0D; // REQ-KEY-023
const BAK: u8 = 0x08;
const SPC: u8 = b' ';

/// Base layer, [column][row], from keyboard.hh:78-84. Mic (0,6) gives no character.
const BASE_CHAR_MAP: [[u8; ROWS]; COLS] = [
    [b'Q', b'W', NONE, b'A', NONE, SPC, NONE],  // col1
    [b'E', b'S', b'D', b'P', b'X', b'Z', NONE], // col2
    [b'R', b'G', b'T', NONE, b'V', b'C', b'F'], // col3
    [b'U', b'H', b'Y', ENT, b'B', b'N', b'J'],  // col4
    [b'O', b'L', b'I', BAK, b'$', b'M', b'K'],  // col5
];

/// Symbol layer while Sym is held, from keyboard.hh:86-92. Speaker (4,4) gives no character.
const SYMB_CHAR_MAP: [[u8; ROWS]; COLS] = [
    [b'#', b'1', NONE, b'*', NONE, SPC, b'0'],  // col1
    [b'2', b'4', b'5', b'@', b'8', b'7', NONE], // col2
    [b'3', b'/', b'(', NONE, b'?', b'9', b'6'], // col3
    [b'_', b':', b')', ENT, b'!', b',', b';'],  // col4
    [b'+', b'"', b'-', BAK, NONE, b'.', b'\''], // col5
];

/// Debounce, repeat, modifier and queue logic for one keyboard.
pub struct Scanner {
    /// Accepted state: bit j of latched[i] is key (i, j) pressed
    latched: [u8; COLS],
    /// When each key last changed state or repeated; None if it never has
    last: [[Option<MicroSeconds>; ROWS]; COLS],
    queue: [u8; QUEUE_LEN],
    head: usize,
    len: usize,
}

impl Scanner {
    pub const fn new() -> Self {
        Scanner {
            latched: [0; COLS],
            last: [[None; ROWS]; COLS],
            queue: [0; QUEUE_LEN],
            head: 0,
            len: 0,
        }
    }

    /// One pass over the matrix (REQ-KEY-001, REQ-KEY-003). All columns are read first, then
    /// modifiers are updated before character keys, so Shift and a letter pressed in the same
    /// scan give an uppercase letter.
    pub fn scan<M: Matrix>(&mut self, matrix: &mut M, now: MicroSeconds) {
        let mut levels = [0u8; COLS];
        for (col, level) in levels.iter_mut().enumerate() {
            matrix.select(col, true);
            *level = matrix.rows();
            matrix.select(col, false);
        }

        for &(col, row) in MODIFIERS.iter() {
            self.update(col, row, levels[col] & (1 << row) != 0, now);
        }
        for col in 0..COLS {
            for row in 0..ROWS {
                if !MODIFIERS.contains(&(col, row)) {
                    self.update(col, row, levels[col] & (1 << row) != 0, now);
                }
            }
        }
    }

    /// Next character, or 0 if none is waiting (REQ-KEY-030).
    pub fn pop(&mut self) -> u8 {
        if self.len == 0 {
            return 0;
        }
        let c = self.queue[self.head];
        self.head = (self.head + 1) % QUEUE_LEN;
        self.len -= 1;
        c
    }

    fn is_latched(&self, (col, row): (usize, usize)) -> bool {
        self.latched[col] & (1 << row) != 0
    }

    /// REQ-KEY-010, REQ-KEY-011, REQ-KEY-012
    fn update(&mut self, col: usize, row: usize, pressed: bool, now: MicroSeconds) {
        let was = self.is_latched((col, row));
        let since = self.last[col][row].map(|t| now.sub(t).as_u64());
        let settled = since.map_or(true, |us| us >= DEBOUNCE_US);

        if pressed != was {
            if !settled {
                return; // a bounce inside the debounce window
            }
            self.last[col][row] = Some(now);
            if pressed {
                self.latched[col] |= 1 << row;
                self.type_key(col, row);
            } else {
                self.latched[col] &= !(1 << row);
            }
        } else if pressed && since.map_or(false, |us| us >= REPEAT_US) {
            if self.character(col, row) != NONE {
                self.last[col][row] = Some(now);
                self.type_key(col, row);
            }
        }
    }

    /// The character for a key under the current modifiers (REQ-KEY-020 to 023).
    fn character(&self, col: usize, row: usize) -> u8 {
        if MODIFIERS.contains(&(col, row)) {
            return NONE;
        }
        if self.is_latched(SYM) {
            return SYMB_CHAR_MAP[col][row];
        }
        let c = BASE_CHAR_MAP[col][row];
        let shift = self.is_latched(LEFT_SHIFT) || self.is_latched(RIGHT_SHIFT);
        if c.is_ascii_uppercase() && !shift {
            c.to_ascii_lowercase()
        } else {
            c
        }
    }

    /// Queues the key's character; drops it if the queue is full (REQ-KEY-030).
    fn type_key(&mut self, col: usize, row: usize) {
        let c = self.character(col, row);
        if c == NONE || self.len == QUEUE_LEN {
            return;
        }
        self.queue[(self.head + self.len) % QUEUE_LEN] = c;
        self.len += 1;
    }
}

/// The EV19 matrix on the board's KB_COLS / KB_ROWS pins (REQ-KEY-002).
#[cfg(feature = "board-hactar19")]
struct PinMatrix;

#[cfg(feature = "board-hactar19")]
impl Matrix for PinMatrix {
    /// REQ-KEY-001: only the selected column drives; the others stay hi-Z.
    fn select(&mut self, col: usize, high: bool) {
        let pin = crate::board::info::KB_COLS[col];
        if high {
            // output_push_pull starts the pin low; no other column drives, so that is harmless
            pin.output_push_pull();
            pin.high();
        } else {
            pin.input_floating();
        }
    }

    fn rows(&mut self) -> u8 {
        let mut bits = 0;
        for (row, pin) in crate::board::info::KB_ROWS.iter().enumerate() {
            if pin.read() {
                bits |= 1 << row;
            }
        }
        bits
    }
}

pub struct Keyboard {
    scanner: Scanner,
}

impl crate::keyboard::Keyboard {
    #[inline(never)]
    pub fn new() -> Self {
        crate::keyboard::Keyboard {
            scanner: Scanner::new(),
        }
    }

    /// Configures the matrix pins: columns hi-Z, rows pull-down inputs (REQ-KEY-002).
    #[inline(never)]
    pub fn init(&self) {
        #[cfg(feature = "board-hactar19")]
        {
            for pin in crate::board::info::KB_COLS.iter() {
                pin.input_floating();
            }
            for pin in crate::board::info::KB_ROWS.iter() {
                pin.input_pulldown();
            }
        }
    }

    /// Scans the matrix once. Does nothing on boards without a keyboard matrix (REQ-KEY-031).
    pub fn scan(&mut self, now: MicroSeconds) {
        #[cfg(feature = "board-hactar19")]
        self.scanner.scan(&mut PinMatrix, now);
        #[cfg(not(feature = "board-hactar19"))]
        let _ = now;
    }

    /// Gets the key that has been pressed. This will return just one key at a time.
    ///
    /// # Returns
    /// A `u8` representing the key pressed. Returns 0 if no key has been pressed.
    pub fn get_key(&mut self) -> u8 {
        self.scanner.pop()
    }
}

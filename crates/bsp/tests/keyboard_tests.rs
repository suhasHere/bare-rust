//! Tests for the keyboard matrix scanner against specs/keyboard/spec.md, using a fake matrix.
#![no_std]

#[cfg(feature = "std")]
extern crate std;

#[cfg(test)]
mod tests {
    use bsp::keyboard::{Matrix, Scanner, COLS, DEBOUNCE_US, QUEUE_LEN, REPEAT_US, ROWS};
    use hal::timer::{MicroSeconds, TIME_WRAP_AROUND};

    /// Physical switches plus a check of the scan protocol (REQ-KEY-001).
    struct FakeMatrix {
        pressed: [[bool; ROWS]; COLS],
        high: [bool; COLS],
        reads_per_col: [u32; COLS],
    }

    impl FakeMatrix {
        fn new() -> Self {
            FakeMatrix {
                pressed: [[false; ROWS]; COLS],
                high: [false; COLS],
                reads_per_col: [0; COLS],
            }
        }
        fn hold(&mut self, col: usize, row: usize) {
            self.pressed[col][row] = true;
        }
        fn let_go(&mut self, col: usize, row: usize) {
            self.pressed[col][row] = false;
        }
    }

    impl Matrix for FakeMatrix {
        fn select(&mut self, col: usize, high: bool) {
            self.high[col] = high;
        }
        fn rows(&mut self) -> u8 {
            let driven: std::vec::Vec<usize> = (0..COLS).filter(|&c| self.high[c]).collect();
            assert_eq!(
                driven.len(),
                1,
                "exactly one column must be high when rows are read"
            );
            let col = driven[0];
            self.reads_per_col[col] += 1;
            let mut bits = 0u8;
            for row in 0..ROWS {
                if self.pressed[col][row] {
                    bits |= 1 << row;
                }
            }
            bits
        }
    }

    fn ms(t: u64) -> MicroSeconds {
        MicroSeconds::new(t * 1000)
    }

    /// Everything the scanner has queued, as a string.
    /// Bounded: a queue that never empties fails here instead of growing `out`
    /// until the host runs out of memory (a mutant of pop returning 1 would).
    fn drain(s: &mut Scanner) -> std::string::String {
        let mut out = std::string::String::new();
        for _ in 0..=QUEUE_LEN {
            match s.pop() {
                0 => return out,
                c => out.push(c as char),
            }
        }
        panic!("queue did not empty after {} pops", QUEUE_LEN);
    }

    /// Press (col,row) alone at time t, release 50 ms later, scanning at both points.
    fn tap(s: &mut Scanner, m: &mut FakeMatrix, col: usize, row: usize, t: u64) -> u64 {
        m.hold(col, row);
        s.scan(m, ms(t));
        m.let_go(col, row);
        s.scan(m, ms(t + 50));
        t + 100
    }

    // REQ-KEY-032: the simulator has no matrix, so the PTT keyboard mock stays on there
    #[test]
    fn simulator_has_no_matrix() {
        assert!(!bsp::keyboard::HAS_MATRIX);
    }

    // REQ-KEY-001, REQ-KEY-003
    #[test]
    fn scan_drives_each_column_once_and_leaves_all_low() {
        let mut s = Scanner::new();
        let mut m = FakeMatrix::new();
        s.scan(&mut m, ms(0));
        assert_eq!(m.reads_per_col, [1; COLS]);
        assert_eq!(m.high, [false; COLS]);
    }

    // REQ-KEY-001, REQ-KEY-020
    #[test]
    fn single_press_gives_one_lowercase_letter() {
        let mut s = Scanner::new();
        let mut m = FakeMatrix::new();
        m.hold(0, 0); // Q
        s.scan(&mut m, ms(0));
        s.scan(&mut m, ms(10));
        s.scan(&mut m, ms(20));
        assert_eq!(drain(&mut s), "q");
    }

    // REQ-KEY-010: bounces inside the debounce window do not produce extra characters
    #[test]
    fn bounces_are_ignored() {
        let mut s = Scanner::new();
        let mut m = FakeMatrix::new();
        m.hold(1, 1); // S
        s.scan(&mut m, ms(0));
        m.let_go(1, 1);
        s.scan(&mut m, ms(5)); // bounce open
        m.hold(1, 1);
        s.scan(&mut m, ms(10)); // bounce closed
        s.scan(&mut m, ms(30));
        assert_eq!(drain(&mut s), "s");
        assert!(DEBOUNCE_US == 20_000);
    }

    // REQ-KEY-010: a real release and press after the window types the key again
    #[test]
    fn retyping_after_debounce_works() {
        let mut s = Scanner::new();
        let mut m = FakeMatrix::new();
        let mut t = 0;
        t = tap(&mut s, &mut m, 3, 6, t); // J
        tap(&mut s, &mut m, 3, 6, t);
        assert_eq!(drain(&mut s), "jj");
    }

    // REQ-KEY-011
    #[test]
    fn held_key_repeats_every_repeat_interval() {
        assert_eq!(REPEAT_US, 300_000);
        let mut s = Scanner::new();
        let mut m = FakeMatrix::new();
        m.hold(4, 0); // O
        for t in (0..=650).step_by(10) {
            s.scan(&mut m, ms(t));
        }
        assert_eq!(drain(&mut s), "ooo"); // at 0, 300 and 600 ms
    }

    // REQ-KEY-011, REQ-KEY-020, REQ-KEY-022: Shift held for a long time never repeats or types
    #[test]
    fn shift_gives_uppercase_and_never_repeats() {
        let mut s = Scanner::new();
        let mut m = FakeMatrix::new();
        m.hold(1, 6); // left shift
        s.scan(&mut m, ms(0));
        let t = tap(&mut s, &mut m, 0, 1, 100); // W
        for t in (t..t + 700).step_by(10) {
            s.scan(&mut m, ms(t));
        }
        m.let_go(1, 6);
        m.hold(2, 3); // right shift
        s.scan(&mut m, ms(2000));
        tap(&mut s, &mut m, 0, 0, 2100); // Q
        assert_eq!(drain(&mut s), "WQ");
    }

    // REQ-KEY-021
    #[test]
    fn sym_selects_the_symbol_map() {
        let mut s = Scanner::new();
        let mut m = FakeMatrix::new();
        m.hold(0, 2); // Sym
        s.scan(&mut m, ms(0));
        let t = tap(&mut s, &mut m, 0, 0, 100); // # on Q
        tap(&mut s, &mut m, 0, 1, t); // 1 on W
        assert_eq!(drain(&mut s), "#1");
    }

    // REQ-KEY-022
    #[test]
    fn modifiers_produce_no_character() {
        let mut s = Scanner::new();
        let mut m = FakeMatrix::new();
        let mut t = 0;
        for (col, row) in [(0, 2), (0, 4), (1, 6), (2, 3), (0, 6)] {
            t = tap(&mut s, &mut m, col, row, t); // Sym, Alt, LShift, RShift, Mic
        }
        m.hold(0, 2); // Sym + Speaker
        s.scan(&mut m, ms(t));
        tap(&mut s, &mut m, 4, 4, t + 100);
        assert_eq!(drain(&mut s), "");
    }

    // REQ-KEY-023
    #[test]
    fn enter_backspace_space_and_dollar() {
        let mut s = Scanner::new();
        let mut m = FakeMatrix::new();
        let mut t = 0;
        for (col, row) in [(3, 3), (4, 3), (0, 5), (4, 4)] {
            t = tap(&mut s, &mut m, col, row, t);
        }
        assert_eq!(drain(&mut s), "\r\x08 $");
    }

    // REQ-KEY-030: with distinct keys, the first 16 are kept and the rest dropped
    #[test]
    fn queue_keeps_oldest_and_drops_newest_when_full() {
        assert_eq!(QUEUE_LEN, 16);
        let mut s = Scanner::new();
        let mut m = FakeMatrix::new();
        // 20 different letters, in a fixed order
        let keys = [
            (0, 0),
            (0, 1),
            (0, 3),
            (1, 0),
            (1, 1),
            (1, 2),
            (1, 3),
            (1, 4),
            (1, 5),
            (2, 0),
            (2, 1),
            (2, 2),
            (2, 4),
            (2, 5),
            (2, 6),
            (3, 0),
            (3, 1),
            (3, 2),
            (3, 4),
            (3, 5),
        ];
        let mut t = 0;
        for (col, row) in keys {
            t = tap(&mut s, &mut m, col, row, t);
        }
        assert_eq!(drain(&mut s), "qwaesdpxzrgtvcfuhybn"[..16]);
        assert_eq!(s.pop(), 0);
    }

    // REQ-KEY-020: Shift pressed in the same scan as a letter still applies (modifiers first)
    #[test]
    fn shift_in_the_same_scan_applies() {
        let mut s = Scanner::new();
        let mut m = FakeMatrix::new();
        m.hold(0, 0); // Q, column 0
        m.hold(1, 6); // left shift, column 1 (scanned after Q)
        s.scan(&mut m, ms(0));
        assert_eq!(drain(&mut s), "Q");
    }

    // REQ-KEY-021: Sym pressed in the same scan as a key still applies
    #[test]
    fn sym_in_the_same_scan_applies() {
        let mut s = Scanner::new();
        let mut m = FakeMatrix::new();
        m.hold(0, 0); // Q -> '#'
        m.hold(0, 2); // Sym
        s.scan(&mut m, ms(0));
        assert_eq!(drain(&mut s), "#");
    }

    // REQ-KEY-010: a bounce on release (open, then closed again inside 20 ms) types nothing extra
    #[test]
    fn release_bounce_is_ignored() {
        let mut s = Scanner::new();
        let mut m = FakeMatrix::new();
        m.hold(1, 1); // S
        s.scan(&mut m, ms(0));
        m.let_go(1, 1);
        s.scan(&mut m, ms(100)); // real release, accepted
        m.hold(1, 1);
        s.scan(&mut m, ms(105)); // bounce closed inside the window
        m.let_go(1, 1);
        s.scan(&mut m, ms(110));
        s.scan(&mut m, ms(200));
        assert_eq!(drain(&mut s), "s");
    }

    // REQ-KEY-012: debounce across the hourly timer wrap
    #[test]
    fn debounce_uses_wrap_aware_time() {
        let wrap = TIME_WRAP_AROUND as u64;
        let mut s = Scanner::new();
        let mut m = FakeMatrix::new();
        m.hold(2, 1); // G
        s.scan(&mut m, MicroSeconds::new(wrap - 5_000)); // 5 ms before the wrap
        m.let_go(2, 1);
        s.scan(&mut m, MicroSeconds::new(10_000)); // 15 ms later: still inside the window
        m.hold(2, 1);
        s.scan(&mut m, MicroSeconds::new(12_000));
        // still held 45 ms after the press: no repeat yet. A plain wrapping_sub would have
        // accepted the release at 10 ms and typed a second "g" here.
        s.scan(&mut m, MicroSeconds::new(40_000));
        assert_eq!(drain(&mut s), "g");
    }
}

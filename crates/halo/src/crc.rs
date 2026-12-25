//! The frame Checksum: CRC-32/ISO-HDLC, the CRC-32 of Ethernet, zlib and PNG
//! (§3.5).
//!
//! One table lookup per byte, with a 1 KiB table built at compile time and
//! kept in flash. A 1040-byte frame takes about 10k cycles, small next to the
//! ~10 ms the UART needs to carry it, so the 8 KiB slicing-by-8 tables of
//! Appendix A are not worth the flash.

/// The reflected polynomial 0x04C11DB7.
const POLY: u32 = 0xEDB8_8320;

static TABLE: [u32; 256] = make_table();

// Runs at compile time, where an out-of-bounds index is a build error.
#[allow(clippy::indexing_slicing)]
const fn make_table() -> [u32; 256] {
    let mut table = [0; 256];
    let mut i = 0;
    while i < 256 {
        let mut c = i as u32;
        let mut bit = 0;
        while bit < 8 {
            c = (c >> 1) ^ (POLY & (c & 1).wrapping_neg());
            bit += 1;
        }
        table[i] = c;
        i += 1;
    }
    table
}

/// An incremental CRC-32/ISO-HDLC. Feed bytes with [`update`](Crc32::update)
/// as they become available, then read the result with
/// [`finish`](Crc32::finish).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Crc32 {
    state: u32,
}

impl Crc32 {
    /// Starts a new CRC.
    pub const fn new() -> Self {
        Crc32 { state: !0 }
    }

    /// Adds `data` to the CRC.
    pub fn update(&mut self, data: &[u8]) {
        let mut c = self.state;
        for &byte in data {
            // The index is a u8 and the table has 256 entries.
            #[allow(clippy::indexing_slicing)]
            let entry = TABLE[usize::from(c as u8 ^ byte)];
            c = (c >> 8) ^ entry;
        }
        self.state = c;
    }

    /// The CRC of all the bytes added so far.
    pub const fn finish(&self) -> u32 {
        !self.state
    }
}

impl Default for Crc32 {
    fn default() -> Self {
        Crc32::new()
    }
}

/// The CRC of `data`.
pub fn crc32(data: &[u8]) -> u32 {
    let mut crc = Crc32::new();
    crc.update(data);
    crc.finish()
}

#[cfg(test)]
#[allow(clippy::indexing_slicing)]
mod tests {
    use super::*;

    /// Bit by bit, straight from the definition, to check the table.
    fn reference(data: &[u8]) -> u32 {
        let mut c = !0u32;
        for &byte in data {
            c ^= u32::from(byte);
            for _ in 0..8 {
                c = if c & 1 != 0 { (c >> 1) ^ POLY } else { c >> 1 };
            }
        }
        !c
    }

    #[test]
    fn appendix_a4_vectors() {
        assert_eq!(crc32(b"123456789"), 0xCBF4_3926);
        assert_eq!(crc32(&[1, 0, 0, 1, 0, 1, 0, 0]), 0x952A_9C70);
        assert_eq!(crc32(&[1, 0, 0, 2, 0, 1, 0, 0]), 0xD28A_E6A0);
        assert_eq!(crc32(&[]), 0);
    }

    #[test]
    fn matches_reference_and_any_split() {
        let mut data = [0u8; 300];
        for (i, b) in data.iter_mut().enumerate() {
            *b = (i as u8).wrapping_mul(37).wrapping_add(11);
        }
        for len in 0..data.len() {
            let whole = crc32(&data[..len]);
            assert_eq!(whole, reference(&data[..len]));
            for split in (0..=len).step_by(7) {
                let mut crc = Crc32::new();
                crc.update(&data[..split]);
                crc.update(&data[split..len]);
                assert_eq!(crc.finish(), whole);
            }
        }
    }
}

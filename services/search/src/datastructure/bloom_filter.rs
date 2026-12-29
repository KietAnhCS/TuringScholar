//! Bit-array Bloom filter with double hashing; bit positions match the Java implementation.

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum BloomError {
    #[error("expected_items must be positive")]
    ExpectedItems,
    #[error("false_positive_rate must be in (0, 1)")]
    FalsePositiveRate,
}

#[derive(Debug, Clone)]
pub struct BloomFilter {
    bits: Vec<u64>,
    num_bits: u32,
    num_hashes: u32,
}

impl BloomFilter {
    pub fn new(expected_items: usize, false_positive_rate: f64) -> Result<Self, BloomError> {
        if expected_items == 0 {
            return Err(BloomError::ExpectedItems);
        }
        if !(false_positive_rate > 0.0 && false_positive_rate < 1.0) {
            return Err(BloomError::FalsePositiveRate);
        }
        let n = expected_items as f64;
        let ln2 = std::f64::consts::LN_2;
        let m = (-n * false_positive_rate.ln() / (ln2 * ln2)).ceil();
        let num_bits = (m.min(i32::MAX as f64) as u32).max(64);
        let num_hashes = ((num_bits as f64 / n * ln2).round() as u32).max(1);
        let words = (num_bits as usize + 63) / 64;
        Ok(Self { bits: vec![0; words], num_bits, num_hashes })
    }

    pub fn num_bits(&self) -> u32 {
        self.num_bits
    }

    pub fn num_hashes(&self) -> u32 {
        self.num_hashes
    }

    pub fn add(&mut self, item: &str) {
        let (h1, h2) = (hash1(item), hash2(item));
        for i in 0..self.num_hashes {
            let idx = self.index(h1, h2, i);
            self.bits[idx / 64] |= 1 << (idx % 64);
        }
    }

    pub fn might_contain(&self, item: &str) -> bool {
        let (h1, h2) = (hash1(item), hash2(item));
        (0..self.num_hashes).all(|i| {
            let idx = self.index(h1, h2, i);
            self.bits[idx / 64] & (1 << (idx % 64)) != 0
        })
    }

    fn index(&self, h1: u64, h2: u64, i: u32) -> usize {
        let combined = h1.wrapping_add((i as u64).wrapping_mul(h2));
        // Signed floorMod, as in Java.
        (combined as i64).rem_euclid(self.num_bits as i64) as usize
    }
}

/// FNV-1a 64 over UTF-8 bytes.
fn hash1(item: &str) -> u64 {
    item.bytes().fold(0xcbf2_9ce4_8422_2325, |h, b| (h ^ b as u64).wrapping_mul(0x100_0000_01b3))
}

/// Polynomial hash over UTF-16 units with a final mix.
fn hash2(item: &str) -> u64 {
    let mut h = item
        .encode_utf16()
        .fold(1_125_899_906_842_597u64, |h, c| h.wrapping_mul(31).wrapping_add(c as u64));
    h ^= h >> 33;
    h = h.wrapping_mul(0xff51_afd7_ed55_8ccd);
    h ^ (h >> 33)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizing_and_hash_parity() {
        let f = BloomFilter::new(1000, 0.01).unwrap();
        assert_eq!((f.num_bits(), f.num_hashes()), (9586, 7));
        assert_eq!(hash1(""), 0xcbf29ce484222325);
        assert_eq!(hash1("a"), 0xaf63dc4c8601ec8c);
    }

    #[test]
    fn invalid_args() {
        assert_eq!(BloomFilter::new(0, 0.01).unwrap_err(), BloomError::ExpectedItems);
        for p in [0.0, 1.0, -1.0, f64::NAN] {
            assert!(BloomFilter::new(10, p).is_err());
        }
    }

    #[test]
    fn membership_and_false_positive_rate() {
        let mut f = BloomFilter::new(10_000, 0.01).unwrap();
        assert!(!f.might_contain("https://vnexpress.net/thời-sự"));
        for i in 0..10_000 {
            f.add(&format!("https://vnexpress.net/bài-viết/{i}"));
        }
        assert!((0..10_000).all(|i| f.might_contain(&format!("https://vnexpress.net/bài-viết/{i}"))));
        let fp = (0..10_000).filter(|i| f.might_contain(&format!("https://other.vn/{i}"))).count();
        assert!(fp < 300, "{fp}");
    }
}

//! Exact `java.util.Random` and `Collections.shuffle`, shared by the frontier, simulator and eval.

const MULTIPLIER: u64 = 0x5DEE_CE66D;
const MASK: u64 = (1 << 48) - 1;

#[derive(Debug, Clone)]
pub struct JavaRandom {
    seed: u64,
}

impl JavaRandom {
    pub fn new(seed: i64) -> Self {
        Self { seed: (seed as u64 ^ MULTIPLIER) & MASK }
    }

    fn next(&mut self, bits: u32) -> i32 {
        self.seed = self.seed.wrapping_mul(MULTIPLIER).wrapping_add(0xB) & MASK;
        (self.seed >> (48 - bits)) as i32
    }

    pub fn next_long(&mut self) -> i64 {
        ((self.next(32) as i64) << 32).wrapping_add(self.next(32) as i64)
    }

    /// Panics if `bound <= 0`.
    pub fn next_int(&mut self, bound: i32) -> i32 {
        assert!(bound > 0, "bound must be positive");
        let m = bound - 1;
        if bound & m == 0 {
            return ((bound as i64 * self.next(31) as i64) >> 31) as i32;
        }
        loop {
            let u = self.next(31);
            let r = u % bound;
            if u.wrapping_sub(r).wrapping_add(m) >= 0 {
                return r;
            }
        }
    }
}

pub fn java_shuffle<T>(items: &mut [T], rng: &mut JavaRandom) {
    for i in (2..=items.len()).rev() {
        items.swap(i - 1, rng.next_int(i as i32) as usize);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_jdk() {
        assert_eq!(JavaRandom::new(42).next_long(), -5025562857975149833);
        assert_eq!(JavaRandom::new(42).next_int(10), 0);
    }
}

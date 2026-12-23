//! Deterministic SplitMix64 RNG keyed by explicit save seed + domain label.

pub struct DeterministicRng {
    state: u64,
}

impl DeterministicRng {
    pub fn from_label(seed: &str, label: &str) -> Self {
        let mut hash: u64 = 0xcbf29ce484222325;
        for b in seed.bytes().chain([b':']).chain(label.bytes()) {
            hash ^= u64::from(b);
            hash = hash.wrapping_mul(0x100000001b3);
        }
        Self { state: hash }
    }

    pub fn next_u64(&mut self) -> u64 {
        self.state = self.state.wrapping_add(0x9e3779b97f4a7c15);
        let mut z = self.state;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d049bb133111eb);
        z ^ (z >> 31)
    }

    pub fn randrange(&mut self, bound: u32) -> u32 {
        assert!(bound > 0, "bound must be positive");
        (self.next_u64() % u64::from(bound)) as u32
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn deterministic_draws_match() {
        let mut a = DeterministicRng::from_label("seed-1", "home:1");
        let mut b = DeterministicRng::from_label("seed-1", "home:1");
        for _ in 0..16 {
            assert_eq!(a.next_u64(), b.next_u64());
        }
    }
}

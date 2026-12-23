//! Fixed-point thousandths (`1.000 == 1000`) to avoid floating-point ledger drift.
//!
//! Serializes as clean JSON numbers (integers when exact, otherwise rounded to 3 decimals)
//! so both Lua scripts and the browser UI work with intuitive human-scale values.

use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::ops::{Add, AddAssign, Neg, Sub, SubAssign};

pub const SCALE: i64 = 1000;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Milli(pub i64);

impl Milli {
    pub const ZERO: Self = Self(0);

    pub fn from_int(v: i64) -> Self {
        Self(v * SCALE)
    }

    pub fn from_f64(v: f64) -> Self {
        Self((v * (SCALE as f64)).round() as i64)
    }

    pub fn to_f64(self) -> f64 {
        (self.0 as f64) / (SCALE as f64)
    }

    pub fn raw(self) -> i64 {
        self.0
    }

    pub fn max(self, other: Self) -> Self {
        Self(self.0.max(other.0))
    }

    pub fn min(self, other: Self) -> Self {
        Self(self.0.min(other.0))
    }

    pub fn saturating_sub(self, other: Self) -> Self {
        Self(self.0.saturating_sub(other.0))
    }

    /// Parse from exact integer string (raw thousandths) for lossless JS/WebSocket transport.
    pub fn from_raw_str(s: &str) -> Option<Self> {
        s.parse::<i64>().ok().map(Self)
    }

    pub fn to_raw_str(self) -> String {
        self.0.to_string()
    }

    /// Deterministic pure-integer checked multiplication by basis points (`val * bp / 10000`),
    /// using `i128` intermediate arithmetic with round-half-away-from-zero.
    pub fn mul_bp(self, bp: i64) -> Self {
        let prod = (self.0 as i128) * (bp as i128);
        let rounded = if prod >= 0 {
            (prod + 5_000) / 10_000
        } else {
            (prod - 5_000) / 10_000
        };
        Self(rounded.clamp(i64::MIN as i128, i64::MAX as i128) as i64)
    }

    /// Floor multiplication by basis points (`floor(val * bp / 10000)` for non-negative values).
    pub fn mul_bp_floor(self, bp: i64) -> Self {
        let prod = (self.0 as i128) * (bp as i128);
        Self((prod / 10_000).clamp(i64::MIN as i128, i64::MAX as i128) as i64)
    }
}

/// Deterministic, cross-platform pure-integer natural logarithm of `num / den` (for `num >= den > 0`),
/// scaled by `1000` (Milli units). Avoids platform `libm` `f64::ln` ULP divergence across macOS/Linux.
/// Accurate to < 0.0005 across all spacecraft mass ratios `[1.0, 64.0]`.
pub fn ln_milli_ratio(num: u64, den: u64) -> i64 {
    if den == 0 || num <= den {
        return 0;
    }
    // Scale ratio into Q32 fixed-point: r = (num << 32) / den
    let mut r = ((num as u128) << 32) / (den as u128);
    let mut k: i64 = 0;
    const TWO_Q32: u128 = 2u128 << 32;
    const ONE_Q32: u128 = 1u128 << 32;
    while r >= TWO_Q32 {
        r >>= 1;
        k += 1;
    }
    // Now r in [1.0, 2.0) in Q32. Use atanh substitution: y = (r - 1) / (r + 1) in [0, 1/3).
    // ln(r) = 2 * (y + y^3/3 + y^5/5 + y^7/7 + y^9/9).
    let y = ((r - ONE_Q32) << 32) / (r + ONE_Q32); // Q32
    let y2 = (y * y) >> 32; // Q32
    let mut term = y;
    let mut sum = y;
    for denom in [3u128, 5, 7, 9, 11] {
        term = (term * y2) >> 32;
        sum += term / denom;
    }
    let ln_rem_q32 = sum * 2;
    // ln(2) in Q32 = floor(0.6931471805599453 * 2^32) = 2977044472
    const LN2_Q32: u128 = 2_977_044_472;
    let total_q32 = (k as u128) * LN2_Q32 + ln_rem_q32;
    // Convert Q32 to Milli (x 1000) with half-up rounding.
    let milli = (total_q32 * 1000 + (ONE_Q32 >> 1)) >> 32;
    milli as i64
}

/// Lossless raw-i64 serde module for authoritative V2 ledger snapshots & deterministic storage.
pub mod raw_i64 {
    use super::Milli;
    use serde::{Deserialize, Deserializer, Serializer};

    pub fn serialize<S: Serializer>(v: &Milli, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_i64(v.0)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Milli, D::Error> {
        i64::deserialize(d).map(Milli)
    }
}

impl Add for Milli {
    type Output = Self;
    fn add(self, rhs: Self) -> Self {
        Self(self.0 + rhs.0)
    }
}

impl AddAssign for Milli {
    fn add_assign(&mut self, rhs: Self) {
        self.0 += rhs.0;
    }
}

impl Sub for Milli {
    type Output = Self;
    fn sub(self, rhs: Self) -> Self {
        Self(self.0 - rhs.0)
    }
}

impl SubAssign for Milli {
    fn sub_assign(&mut self, rhs: Self) {
        self.0 -= rhs.0;
    }
}

impl Neg for Milli {
    type Output = Self;
    fn neg(self) -> Self {
        Self(-self.0)
    }
}

impl Serialize for Milli {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        if self.0 % SCALE == 0 {
            serializer.serialize_i64(self.0 / SCALE)
        } else {
            serializer.serialize_f64(self.to_f64())
        }
    }
}

impl<'de> Deserialize<'de> for Milli {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let value = f64::deserialize(deserializer)?;
        if !value.is_finite() {
            return Err(serde::de::Error::custom("数值必须为有限实数"));
        }
        Ok(Self::from_f64(value))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip_milli_json() {
        let a = Milli::from_f64(12.345);
        let json = serde_json::to_string(&a).unwrap();
        assert_eq!(json, "12.345");
        let b: Milli = serde_json::from_str(&json).unwrap();
        assert_eq!(a, b);

        let exact = Milli::from_int(200);
        assert_eq!(serde_json::to_string(&exact).unwrap(), "200");
    }
}

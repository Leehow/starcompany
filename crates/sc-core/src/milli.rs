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

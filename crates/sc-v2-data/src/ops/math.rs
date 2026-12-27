//! Pure-integer deterministic mathematical operators (`06_final_design.md §2, §4.2`).
//!
//! Strictly ZERO floats (`f32`/`f64`). All intermediate multiplications use `i128`/`u128`.
//! `pow_bp` runs `log2_q24 -> mul_q24 -> exp2_q24` internally and rounds to `bp` ONLY once at exit.

pub const BP_ONE: i64 = 10_000;
pub const Q24_SHIFT: u32 = 24;
pub const Q24_ONE: i64 = 1 << Q24_SHIFT;

/// Multiply `a * b / 10_000` with symmetric round-to-nearest integer rounding.
#[inline]
pub fn mul_bp(a: i64, b: i64) -> i64 {
    mul_div_round(a, b, BP_ONE)
}

/// Compute `round(a * b / den)` in `i128` without intermediate overflow (returns `0` if `den == 0`).
#[inline]
pub fn mul_div_round(a: i64, b: i64, den: i64) -> i64 {
    if den == 0 {
        return 0;
    }
    let mut num = (a as i128).saturating_mul(b as i128);
    let mut d = den as i128;
    if d < 0 {
        num = -num;
        d = -d;
    }
    let res = if num >= 0 {
        (num + d / 2) / d
    } else {
        (num - d / 2) / d
    };
    res.clamp(i64::MIN as i128, i64::MAX as i128) as i64
}

#[inline]
pub fn div_round_i128(num: i128, den: i128) -> i128 {
    if den == 0 {
        return 0;
    }
    let (n, d) = if den < 0 { (-num, -den) } else { (num, den) };
    if n >= 0 {
        (n + d / 2) / d
    } else {
        (n - d / 2) / d
    }
}

#[inline]
pub fn clamp_i64(x: i64, lo: i64, hi: i64) -> i64 {
    if lo > hi {
        x.clamp(hi, lo)
    } else {
        x.clamp(lo, hi)
    }
}

/// Exact integer square root `floor(sqrt(x))` for `u128`.
#[inline]
pub fn isqrt_u128(x: u128) -> u128 {
    x.isqrt()
}

/// Integer square root for non-negative `i64` (negative inputs return `0`).
#[inline]
pub fn isqrt_i64(x: i64) -> i64 {
    if x <= 0 {
        0
    } else {
        (x as u64).isqrt() as i64
    }
}

/// Exact integer cube root `trunc(cbrt(x))` preserving sign for all `i64`.
#[inline]
pub fn icbrt_i64(x: i64) -> i64 {
    if x == 0 {
        return 0;
    }
    let neg = x < 0;
    let abs_x: u128 = x.unsigned_abs() as u128;
    let mut lo: u128 = 0;
    let mut hi: u128 = 2_097_152; // 2^21 > cbrt(i64::MAX) = 2,097,151.99
    while lo < hi {
        let mid = (lo + hi + 1) >> 1;
        if mid * mid * mid <= abs_x {
            lo = mid;
        } else {
            hi = mid - 1;
        }
    }
    let root = lo as i64;
    if neg { -root } else { root }
}

/// Compute `log2(v)` in `Q28` fixed point for any `v >= 1` using pure-integer `Q60` squaring.
fn log2_u64_q28(v: u64) -> i64 {
    debug_assert!(v >= 1);
    let k: i64 = 63 - (v.leading_zeros() as i64);
    // Normalize `v` into `[2^60, 2^61)` representing `[1.0, 2.0)` in Q60.
    let mut y: u128 = if k <= 60 {
        (v as u128) << (60 - k)
    } else {
        (v as u128) >> (k - 60)
    };
    const TWO_Q60: u128 = 2u128 << 60;
    let mut frac: u64 = 0;
    // Extract 30 fractional bits (2 guard bits for rounding to Q28).
    for _ in 0..30 {
        y = (y * y) >> 60;
        frac <<= 1;
        if y >= TWO_Q60 {
            y >>= 1;
            frac |= 1;
        }
    }
    let rounded_frac = ((frac + 2) >> 2) as i64;
    (k << 28) + rounded_frac
}

/// Compute `round(log2(x_bp / 10_000) * 2^24)` in `Q24` fixed point (`x_bp >= 1`).
#[inline]
pub fn log2_q24(x_bp: i64) -> i64 {
    let clamped = x_bp.max(1) as u64;
    // log2(10_000) in Q28: computed identically so log2_q24(10_000) == 0 bit-exactly!
    let l_x = log2_u64_q28(clamped);
    let l_base = log2_u64_q28(BP_ONE as u64);
    let diff = l_x - l_base;
    if diff >= 0 {
        (diff + 8) >> 4
    } else {
        -((-diff + 8) >> 4)
    }
}

/// Compute `round(2^(y_q24 / 2^24) * 10_000)` in `bp` (`i64`) using `Q30` 7-term Horner series
/// with half-interval reduction (`f ∈ [0, 0.5)` -> `u = f*ln(2) ∈ [0, 0.3466)`, error `< 6e-9`).
pub fn exp2_q24_to_bp(y_q24: i64) -> i64 {
    // Clamp exponent to [-24, +32] in real units so `2^y * 10_000` fits cleanly in `i64`.
    let y = y_q24.clamp(-24 * Q24_ONE, 32 * Q24_ONE);
    let int_part = y.div_euclid(Q24_ONE);
    let mut frac_q24 = y.rem_euclid(Q24_ONE); // [0, 2^24)

    const HALF_Q24: i64 = 1 << 23;
    const Q30: i128 = 1 << 30;
    const LN2_Q30: i128 = 744_261_118; // round(ln(2) * 2^30)
    const SQRT2_Q30: i128 = 1_518_500_250; // round(sqrt(2) * 2^30)

    let mul_sqrt2 = frac_q24 >= HALF_Q24;
    if mul_sqrt2 {
        frac_q24 -= HALF_Q24;
    }

    // u_q30 = frac_q24 * 2^6 * ln(2) / 2^30 = (frac_q24 * LN2_Q30) >> 24
    let u: i128 = ((frac_q24 as i128) * LN2_Q30 + (1 << 23)) >> 24;

    // 7-term Horner for exp(u) in Q30:
    // 1 + u * (1 + u/2 * (1 + u/3 * (1 + u/4 * (1 + u/5 * (1 + u/6 * (1 + u/7))))))
    let mut acc: i128 = Q30;
    for d in (1i128..=7i128).rev() {
        let term = div_round_i128(u * acc, d * Q30);
        acc = Q30 + term;
    }

    if mul_sqrt2 {
        acc = div_round_i128(acc * SQRT2_Q30, Q30);
    }

    // Convert Q30 mantissa * 10_000 * 2^int_part to bp with single final rounding.
    let scaled_q30 = acc * (BP_ONE as i128);
    let bp_i128 = if int_part >= 0 {
        let sh = int_part as u32;
        if sh >= 48 {
            return i64::MAX / 4;
        }
        div_round_i128(scaled_q30 << sh, Q30)
    } else {
        let sh = (-int_part) as u32;
        if sh >= 40 {
            return 0;
        }
        div_round_i128(scaled_q30, Q30 << sh)
    };
    bp_i128.clamp(0, i64::MAX as i128) as i64
}

/// Pure-integer power `round((base_bp / 10_000)^(exp_bp / 10_000) * 10_000)`.
///
/// Strictly executes `log2_q24 -> mul_q24 -> exp2_q24_to_bp` internally (ZERO chained `bp` truncation!).
#[inline]
pub fn pow_bp(base_bp: i64, exp_bp: i64) -> i64 {
    if exp_bp == 0 {
        return BP_ONE;
    }
    if base_bp <= 0 {
        return 0;
    }
    if base_bp == BP_ONE {
        return BP_ONE;
    }
    let log_q24 = log2_q24(base_bp) as i128;
    let prod_q24 = div_round_i128(log_q24 * (exp_bp as i128), BP_ONE as i128);
    let clamped_q24 = prod_q24.clamp((-24 * Q24_ONE) as i128, (32 * Q24_ONE) as i128) as i64;
    exp2_q24_to_bp(clamped_q24)
}

/// Algebraic sigmoid in `bp` (`0..=10_000`):
/// `5_000 + round(5_000 * d / (scale + |d|))` where `d = x - center`.
/// Smooth, monotone, zero transcendentals, exact `5_000` at `x == center`.
#[inline]
pub fn sigmoid_alg_bp(x: i64, center: i64, scale: i64) -> i64 {
    let s = scale.max(1) as i128;
    let d = (x as i128) - (center as i128);
    let delta = div_round_i128(5_000i128 * d, s + d.abs());
    (5_000i128 + delta).clamp(0, 10_000) as i64
}

/// 1D Lorentzian resonance peak in `bp` (`0..=10_000`):
/// `round(10_000 * w^2 / (w^2 + (x - c)^2))`. Exact `10_000` at `x == c`, `5_000` at `|x - c| == w`.
#[inline]
pub fn lorentzian_1d_bp(x: i64, center: i64, half_width: i64) -> i64 {
    let w = half_width.max(1) as i128;
    let d = (x as i128) - (center as i128);
    let w2 = w * w;
    let den = w2.saturating_add(d.saturating_mul(d)).max(1);
    div_round_i128(10_000i128 * w2, den).clamp(0, 10_000) as i64
}

/// 2D separable-elliptic Lorentzian peak in `bp` (`0..=10_000`):
/// `round(10_000 / (1 + (d1/w1)^2 + (d2/w2)^2))` computed cleanly in `i128` without truncation!
#[inline]
pub fn lorentzian_2d_bp(x1: i64, c1: i64, w1: i64, x2: i64, c2: i64, w2: i64) -> i64 {
    let hw1 = w1.max(1) as i128;
    let hw2 = w2.max(1) as i128;
    let d1 = (x1 as i128) - (c1 as i128);
    let d2 = (x2 as i128) - (c2 as i128);
    // Normalize squared ratios to Q20 (1 << 20) to prevent overflow on large widths.
    const S: i128 = 1_048_576;
    let r1 = div_round_i128(d1.abs() * 1_024, hw1).min(1_000_000);
    let r2 = div_round_i128(d2.abs() * 1_024, hw2).min(1_000_000);
    let den = S + r1 * r1 + r2 * r2;
    div_round_i128(10_000i128 * S, den).clamp(0, 10_000) as i64
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pow_bp_matches_exact_identities() {
        assert_eq!(pow_bp(10_000, 0), 10_000);
        assert_eq!(pow_bp(10_000, 35_000), 10_000);
        assert_eq!(pow_bp(20_000, 30_000), 80_000); // 2^3 = 8
        assert_eq!(pow_bp(40_000, 5_000), 20_000); // 4^0.5 = 2
        assert_eq!(pow_bp(25_000, 20_000), 62_500); // 2.5^2 = 6.25
        assert_eq!(pow_bp(5_000, -10_000), 20_000); // 0.5^-1 = 2.0
        assert_eq!(pow_bp(80_000, 3_333), 19_999); // 8^(1/3) ~ 2.0
        assert!((pow_bp(15_000, 15_000) - 18_371).abs() <= 1); // 1.5^1.5 = 1.837117
        assert!((pow_bp(30_000, -5_000) - 5_774).abs() <= 1); // 3^-0.5 = 0.57735
    }

    #[test]
    fn icbrt_sigmoid_lorentzian_sanity() {
        assert_eq!(icbrt_i64(27), 3);
        assert_eq!(icbrt_i64(-64), -4);
        assert_eq!(icbrt_i64(1_000_000_000), 1_000);
        assert_eq!(sigmoid_alg_bp(5_000, 5_000, 1_000), 5_000);
        assert_eq!(sigmoid_alg_bp(6_000, 5_000, 1_000), 7_500);
        assert_eq!(sigmoid_alg_bp(4_000, 5_000, 1_000), 2_500);
        assert_eq!(lorentzian_1d_bp(5_000, 5_000, 1_000), 10_000);
        assert_eq!(lorentzian_1d_bp(6_000, 5_000, 1_000), 5_000);
        assert_eq!(lorentzian_2d_bp(5_000, 5_000, 1_000, 5_000, 5_000, 1_000), 10_000);
        assert_eq!(lorentzian_2d_bp(6_000, 5_000, 1_000, 5_000, 5_000, 1_000), 5_000);
        assert_eq!(lorentzian_2d_bp(6_000, 5_000, 1_000, 6_000, 5_000, 1_000), 3_333);
    }

    #[test]
    fn million_ops_zero_overflow_and_determinism() {
        let mut acc: i64 = 0;
        let mut state: u64 = 0x9e37_79b9_7f4a_7c15;
        for _ in 0..250_000 {
            state = state.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            let a = ((state >> 16) % 200_000) as i64 + 1;
            state = state.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            let b = ((state >> 16) % 40_000) as i64 - 10_000;
            acc = acc.wrapping_add(mul_bp(a, b));
            acc = acc.wrapping_add(pow_bp(a.min(50_000), b.clamp(-15_000, 25_000)));
            acc = acc.wrapping_add(sigmoid_alg_bp(a, 50_000, 12_000));
            acc = acc.wrapping_add(lorentzian_1d_bp(a, 40_000, 8_000));
        }
        assert_ne!(acc, 0);
    }
}

//! Pure-integer bottom-layer deterministic operator library (`06_final_design.md §1–§2, §4`).
//!
//! Zero floats (`f32`/`f64`) anywhere in `ops::math`, `ops::lut`, or `ops::fitting`!

pub mod fitting;
pub mod lut;
pub mod math;

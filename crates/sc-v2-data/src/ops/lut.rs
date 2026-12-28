//! Contract 2 (`BakedFunction`): Vectorized native Rust batch-baked LUTs from pure-integer
//! Lua `FormulaExprDag` graphs (`06_final_design.md §2`, closing `C-B2`, `M1`, `C-M3`).
//!
//! Guarantees:
//! - Lua is invoked ONCE per formula at bootstrap/hot-reload to emit a bounded acyclic `FormulaExprDag`.
//! - Rust evaluates all grid points natively (`< 3 ms` total across the full bank, ZERO per-point FFI!).
//! - `BakedLut1D`: `1025` `i32` samples + up to 2 explicit hard discontinuities (piecewise linear per side).
//! - `BakedLut2D`: `129×129` base grid + up to `255` residual-ranked `4×4` refinement subtiles (`16 KB` `u8`
//!   index) + boundary-vertex linear projection locking out T-junction cracks + fail-closed residual check!
//! - `BakedMatrix2D`: dense `N×N` (`N <= 128`) matrix.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::ops::math::{
    clamp_i64, div_round_i128, icbrt_i64, isqrt_i64, lorentzian_1d_bp, lorentzian_2d_bp, mul_bp,
    mul_div_round, pow_bp, sigmoid_alg_bp,
};
use crate::DataCompileError;

pub const MAX_EXPR_DAG_NODES: usize = 256;
pub const LUT1D_CELLS: usize = 1024;
pub const LUT1D_SAMPLES: usize = LUT1D_CELLS + 1; // 1025
pub const LUT1D_MAX_BREAKPOINTS: usize = 2;

pub const LUT2D_CELLS: usize = 128;
pub const LUT2D_SAMPLES: usize = LUT2D_CELLS + 1; // 129
pub const LUT2D_SUB_CELLS: usize = 4;
pub const LUT2D_SUB_SAMPLES: usize = LUT2D_SUB_CELLS + 1; // 5 (5x5 = 25 points)
pub const LUT2D_MAX_SUBTILES: usize = 255;

/// Pure-integer acyclic expression node emitted once by Lua (`EXPR` builder).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum ExprNode {
    InputX,
    InputY,
    Const { value: i64 },
    Add { a: u16, b: u16 },
    Sub { a: u16, b: u16 },
    Mul { a: u16, b: u16 },
    MulBp { a: u16, b: u16 },
    DivRound { a: u16, b: u16 },
    Min { a: u16, b: u16 },
    Max { a: u16, b: u16 },
    Clamp { x: u16, lo: u16, hi: u16 },
    Abs { x: u16 },
    /// If `lhs < rhs` return `then_v`, else `else_v`.
    SelectLt { lhs: u16, rhs: u16, then_v: u16, else_v: u16 },
    /// If `lhs <= rhs` return `then_v`, else `else_v`.
    SelectLe { lhs: u16, rhs: u16, then_v: u16, else_v: u16 },
    Isqrt { x: u16 },
    Icbrt { x: u16 },
    PowBp { base: u16, exp: u16 },
    SigmoidAlgBp { x: u16, center: u16, scale: u16 },
    Lorentzian1dBp { x: u16, center: u16, half_width: u16 },
    Lorentzian2dBp { x1: u16, c1: u16, w1: u16, x2: u16, c2: u16, w2: u16 },
}

/// Bounded acyclic topological pure-integer formula graph.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FormulaExprDag {
    pub nodes: Vec<ExprNode>,
    pub root: u16,
}

impl FormulaExprDag {
    pub fn validate(&self, name: &str) -> Result<(), DataCompileError> {
        if self.nodes.is_empty() || self.nodes.len() > MAX_EXPR_DAG_NODES {
            return Err(DataCompileError::LutBake {
                name: name.to_string(),
                message: format!(
                    "FormulaExprDag node count {} out of bounds 1..={MAX_EXPR_DAG_NODES}",
                    self.nodes.len()
                ),
            });
        }
        if (self.root as usize) >= self.nodes.len() {
            return Err(DataCompileError::LutBake {
                name: name.to_string(),
                message: format!("root index {} >= nodes.len() {}", self.root, self.nodes.len()),
            });
        }
        // Strict topological order: every child index MUST be strictly less than current node index!
        for (idx, node) in self.nodes.iter().enumerate() {
            let check = |child: u16| -> Result<(), DataCompileError> {
                if (child as usize) >= idx {
                    Err(DataCompileError::LutBake {
                        name: name.to_string(),
                        message: format!(
                            "non-DAG or out-of-range child reference {child} at node {idx}"
                        ),
                    })
                } else {
                    Ok(())
                }
            };
            match *node {
                ExprNode::InputX | ExprNode::InputY | ExprNode::Const { .. } => {}
                ExprNode::Add { a, b }
                | ExprNode::Sub { a, b }
                | ExprNode::Mul { a, b }
                | ExprNode::MulBp { a, b }
                | ExprNode::DivRound { a, b }
                | ExprNode::Min { a, b }
                | ExprNode::Max { a, b }
                | ExprNode::PowBp { base: a, exp: b } => {
                    check(a)?;
                    check(b)?;
                }
                ExprNode::Abs { x } | ExprNode::Isqrt { x } | ExprNode::Icbrt { x } => check(x)?,
                ExprNode::Clamp { x, lo, hi } => {
                    check(x)?;
                    check(lo)?;
                    check(hi)?;
                }
                ExprNode::SelectLt { lhs, rhs, then_v, else_v }
                | ExprNode::SelectLe { lhs, rhs, then_v, else_v } => {
                    check(lhs)?;
                    check(rhs)?;
                    check(then_v)?;
                    check(else_v)?;
                }
                ExprNode::SigmoidAlgBp { x, center, scale } => {
                    check(x)?;
                    check(center)?;
                    check(scale)?;
                }
                ExprNode::Lorentzian1dBp { x, center, half_width } => {
                    check(x)?;
                    check(center)?;
                    check(half_width)?;
                }
                ExprNode::Lorentzian2dBp { x1, c1, w1, x2, c2, w2 } => {
                    check(x1)?;
                    check(c1)?;
                    check(w1)?;
                    check(x2)?;
                    check(c2)?;
                    check(w2)?;
                }
            }
        }
        Ok(())
    }

    /// Evaluate the validated DAG natively in Rust (`O(N)` straight-line integer array).
    #[inline]
    pub fn eval(&self, x: i64, y: i64) -> i64 {
        let mut vals = [0i64; MAX_EXPR_DAG_NODES];
        for (i, node) in self.nodes.iter().enumerate() {
            vals[i] = match *node {
                ExprNode::InputX => x,
                ExprNode::InputY => y,
                ExprNode::Const { value } => value,
                ExprNode::Add { a, b } => vals[a as usize].saturating_add(vals[b as usize]),
                ExprNode::Sub { a, b } => vals[a as usize].saturating_sub(vals[b as usize]),
                ExprNode::Mul { a, b } => vals[a as usize].saturating_mul(vals[b as usize]),
                ExprNode::MulBp { a, b } => mul_bp(vals[a as usize], vals[b as usize]),
                ExprNode::DivRound { a, b } => mul_div_round(vals[a as usize], 1, vals[b as usize]),
                ExprNode::Min { a, b } => vals[a as usize].min(vals[b as usize]),
                ExprNode::Max { a, b } => vals[a as usize].max(vals[b as usize]),
                ExprNode::Clamp { x, lo, hi } => {
                    clamp_i64(vals[x as usize], vals[lo as usize], vals[hi as usize])
                }
                ExprNode::Abs { x } => vals[x as usize].saturating_abs(),
                ExprNode::SelectLt { lhs, rhs, then_v, else_v } => {
                    if vals[lhs as usize] < vals[rhs as usize] {
                        vals[then_v as usize]
                    } else {
                        vals[else_v as usize]
                    }
                }
                ExprNode::SelectLe { lhs, rhs, then_v, else_v } => {
                    if vals[lhs as usize] <= vals[rhs as usize] {
                        vals[then_v as usize]
                    } else {
                        vals[else_v as usize]
                    }
                }
                ExprNode::Isqrt { x } => isqrt_i64(vals[x as usize]),
                ExprNode::Icbrt { x } => icbrt_i64(vals[x as usize]),
                ExprNode::PowBp { base, exp } => pow_bp(vals[base as usize], vals[exp as usize]),
                ExprNode::SigmoidAlgBp { x, center, scale } => {
                    sigmoid_alg_bp(vals[x as usize], vals[center as usize], vals[scale as usize])
                }
                ExprNode::Lorentzian1dBp { x, center, half_width } => lorentzian_1d_bp(
                    vals[x as usize],
                    vals[center as usize],
                    vals[half_width as usize],
                ),
                ExprNode::Lorentzian2dBp { x1, c1, w1, x2, c2, w2 } => lorentzian_2d_bp(
                    vals[x1 as usize],
                    vals[c1 as usize],
                    vals[w1 as usize],
                    vals[x2 as usize],
                    vals[c2 as usize],
                    vals[w2 as usize],
                ),
            };
        }
        vals[self.root as usize]
    }
}

/// Explicit hard discontinuity breakpoint inside a 1D LUT cell (prevents cliff smearing!).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Break1D {
    pub x_bp: i64,
    pub cell_idx: u16,
    pub left_val: i32,
    pub right_val: i32,
}

/// 1D baked lookup table: 1025 `i32` samples (4 KB) + up to 2 explicit hard discontinuities.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BakedLut1D {
    pub x_min: i64,
    pub x_max: i64,
    pub y_min: i32,
    pub y_max: i32,
    pub samples: Vec<i32>, // length == LUT1D_SAMPLES (1025)
    pub breakpoints: Vec<Break1D>,
    pub max_observed_residual: i32,
}

impl BakedLut1D {
    pub fn bake_from_dag(
        name: &str,
        dag: &FormulaExprDag,
        x_min: i64,
        x_max: i64,
        y_min: i32,
        y_max: i32,
        max_residual: i32,
        explicit_breaks_x: &[i64],
    ) -> Result<Self, DataCompileError> {
        dag.validate(name)?;
        if x_max <= x_min {
            return Err(DataCompileError::LutBake {
                name: name.to_string(),
                message: format!("invalid 1D LUT domain [{x_min}, {x_max}]"),
            });
        }
        if explicit_breaks_x.len() > LUT1D_MAX_BREAKPOINTS {
            return Err(DataCompileError::LutBake {
                name: name.to_string(),
                message: format!(
                    "breakpoint count {} exceeds max {LUT1D_MAX_BREAKPOINTS}",
                    explicit_breaks_x.len()
                ),
            });
        }

        let span = (x_max as i128) - (x_min as i128);
        let mut samples = Vec::with_capacity(LUT1D_SAMPLES);
        for i in 0..LUT1D_SAMPLES {
            let x = (x_min as i128) + div_round_i128(span * (i as i128), LUT1D_CELLS as i128);
            let y = dag.eval(x as i64, 0);
            if y < (y_min as i64) || y > (y_max as i64) {
                return Err(DataCompileError::LutBake {
                    name: name.to_string(),
                    message: format!(
                        "sample at x={x} produced y={y} outside envelope [{y_min}, {y_max}]"
                    ),
                });
            }
            samples.push(y as i32);
        }

        let mut breakpoints = Vec::with_capacity(explicit_breaks_x.len());
        for &bx in explicit_breaks_x {
            if bx <= x_min || bx >= x_max {
                continue;
            }
            // Find the exact cell `c` whose interval satisfies `x0 < bx && bx <= x1`.
            // If `bx` lands squarely on interior grid vertex `x[k]`, it belongs to cell `k - 1`
            // so `[x[k-1], bx)` interpolates cleanly to `left_val` while `x >= bx` starts at `samples[k] = right_val`!
            let approx = (((bx as i128) - (x_min as i128)) * (LUT1D_CELLS as i128)) / span;
            let mut c = approx.clamp(0, (LUT1D_CELLS - 1) as i128) as usize;
            let cell_x = |idx: usize| -> i128 {
                (x_min as i128) + div_round_i128(span * (idx as i128), LUT1D_CELLS as i128)
            };
            while c > 0 && (bx as i128) <= cell_x(c) {
                c -= 1;
            }
            while c + 1 < LUT1D_CELLS && (bx as i128) > cell_x(c + 1) {
                c += 1;
            }
            let left_val = dag.eval(bx.saturating_sub(1), 0).clamp(y_min as i64, y_max as i64) as i32;
            let right_val = dag.eval(bx, 0).clamp(y_min as i64, y_max as i64) as i32;
            breakpoints.push(Break1D {
                x_bp: bx,
                cell_idx: c as u16,
                left_val,
                right_val,
            });
        }
        breakpoints.sort_by_key(|b| b.x_bp);

        let mut lut = Self {
            x_min,
            x_max,
            y_min,
            y_max,
            samples,
            breakpoints,
            max_observed_residual: 0,
        };

        // Residual verification at cell midpoints (skipping exact discontinuity cells' jump point).
        let mut worst: i32 = 0;
        for c in 0..LUT1D_CELLS {
            let x0 = (x_min as i128) + div_round_i128(span * (c as i128), LUT1D_CELLS as i128);
            let x1 = (x_min as i128) + div_round_i128(span * ((c + 1) as i128), LUT1D_CELLS as i128);
            let xm = ((x0 + x1) / 2) as i64;
            let exact = dag.eval(xm, 0) as i32;
            let approx = lut.eval(xm);
            let err = (exact - approx).abs();
            if err > worst {
                worst = err;
            }
        }
        lut.max_observed_residual = worst;
        if worst > max_residual {
            return Err(DataCompileError::LutBake {
                name: name.to_string(),
                message: format!(
                    "1D LUT midpoint residual {worst} exceeds tolerance {max_residual}"
                ),
            });
        }
        Ok(lut)
    }

    /// Ultra-fast `< 3 ns` pure-integer evaluation (piecewise linear with hard cliff support).
    #[inline]
    pub fn eval(&self, x: i64) -> i32 {
        if x <= self.x_min {
            return self.samples[0];
        }
        if x >= self.x_max {
            return self.samples[LUT1D_CELLS];
        }
        let span = (self.x_max as i128) - (self.x_min as i128);
        let dx = (x as i128) - (self.x_min as i128);
        // Scaled index in Q16 cell units: idx = floor(dx * 1024 / span)
        let scaled = (dx * ((LUT1D_CELLS as i128) << 16)) / span;
        let idx = (scaled >> 16) as usize;
        if idx >= LUT1D_CELLS {
            return self.samples[LUT1D_CELLS];
        }
        // Check explicit cliff breakpoint inside this cell (max 2 items -> branchless-friendly).
        for bp in &self.breakpoints {
            if bp.cell_idx as usize == idx {
                let x0 = (self.x_min as i128) + div_round_i128(span * (idx as i128), LUT1D_CELLS as i128);
                let x1 = (self.x_min as i128) + div_round_i128(span * ((idx + 1) as i128), LUT1D_CELLS as i128);
                let bx = bp.x_bp as i128;
                if (x as i128) < bx {
                    let y0 = self.samples[idx] as i128;
                    let y1 = bp.left_val as i128;
                    let seg = (bx - x0).max(1);
                    return (y0 + div_round_i128((y1 - y0) * ((x as i128) - x0), seg)) as i32;
                } else {
                    let y0 = bp.right_val as i128;
                    let y1 = self.samples[idx + 1] as i128;
                    let seg = (x1 - bx).max(1);
                    return (y0 + div_round_i128((y1 - y0) * ((x as i128) - bx), seg)) as i32;
                }
            }
        }
        let frac = scaled & 0xFFFF;
        let y0 = self.samples[idx] as i128;
        let y1 = self.samples[idx + 1] as i128;
        (y0 + (((y1 - y0) * frac + 32_768) >> 16)) as i32
    }
}

/// 5x5 subtile for a single refined 2D coarse cell (25 `i32` = 100 bytes).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Subtile2D {
    pub samples: [i32; LUT2D_SUB_SAMPLES * LUT2D_SUB_SAMPLES],
}

/// 2D baked lookup table: `129×129` base grid + up to `255` residual-ranked `4×4` subtiles
/// with `16 KB` `u8` index and boundary-vertex linear projection eliminating T-junction cracks!
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BakedLut2D {
    pub x_min: i64,
    pub x_max: i64,
    pub y_min: i64,
    pub y_max: i64,
    pub v_min: i32,
    pub v_max: i32,
    pub coarse: Vec<i32>,        // 129 * 129 = 16,641 i32
    pub subtile_index: Vec<u8>,  // 128 * 128 = 16,384 u8 (0 = coarse, 1..=255 = subtile_id)
    pub subtiles: Vec<Subtile2D>,
    pub max_observed_residual: i32,
}

impl BakedLut2D {
    #[allow(clippy::too_many_arguments)]
    pub fn bake_from_dag(
        name: &str,
        dag: &FormulaExprDag,
        x_min: i64,
        x_max: i64,
        y_min: i64,
        y_max: i64,
        v_min: i32,
        v_max: i32,
        max_residual: i32,
        max_subtiles: usize,
    ) -> Result<Self, DataCompileError> {
        dag.validate(name)?;
        if x_max <= x_min || y_max <= y_min {
            return Err(DataCompileError::LutBake {
                name: name.to_string(),
                message: "invalid 2D LUT domain".to_string(),
            });
        }
        let subtile_cap = max_subtiles.min(LUT2D_MAX_SUBTILES);
        let x_span = (x_max as i128) - (x_min as i128);
        let y_span = (y_max as i128) - (y_min as i128);

        let grid_x = |ix: usize| -> i64 {
            ((x_min as i128) + div_round_i128(x_span * (ix as i128), LUT2D_CELLS as i128)) as i64
        };
        let grid_y = |iy: usize| -> i64 {
            ((y_min as i128) + div_round_i128(y_span * (iy as i128), LUT2D_CELLS as i128)) as i64
        };

        let mut coarse = vec![0i32; LUT2D_SAMPLES * LUT2D_SAMPLES];
        for iy in 0..LUT2D_SAMPLES {
            let yv = grid_y(iy);
            for ix in 0..LUT2D_SAMPLES {
                let xv = grid_x(ix);
                let val = dag.eval(xv, yv);
                if val < (v_min as i64) || val > (v_max as i64) {
                    return Err(DataCompileError::LutBake {
                        name: name.to_string(),
                        message: format!(
                            "2D sample ({xv},{yv}) -> {val} outside envelope [{v_min}, {v_max}]"
                        ),
                    });
                }
                coarse[iy * LUT2D_SAMPLES + ix] = val as i32;
            }
        }

        // Rank coarse cells by max(center residual, 4 edge-midpoint residuals) descending.
        let mut cell_residuals: Vec<(i32, usize, usize)> = Vec::new();
        for cy in 0..LUT2D_CELLS {
            let y0 = grid_y(cy);
            let y1 = grid_y(cy + 1);
            let ym = ((y0 as i128 + y1 as i128) / 2) as i64;
            for cx in 0..LUT2D_CELLS {
                let x0 = grid_x(cx);
                let x1 = grid_x(cx + 1);
                let xm = ((x0 as i128 + x1 as i128) / 2) as i64;
                let v00 = coarse[cy * LUT2D_SAMPLES + cx] as i128;
                let v10 = coarse[cy * LUT2D_SAMPLES + cx + 1] as i128;
                let v01 = coarse[(cy + 1) * LUT2D_SAMPLES + cx] as i128;
                let v11 = coarse[(cy + 1) * LUT2D_SAMPLES + cx + 1] as i128;

                let res_c = (dag.eval(xm, ym) as i32 - div_round_i128(v00 + v10 + v01 + v11, 4) as i32).abs();
                let res_b = (dag.eval(xm, y0) as i32 - div_round_i128(v00 + v10, 2) as i32).abs();
                let res_t = (dag.eval(xm, y1) as i32 - div_round_i128(v01 + v11, 2) as i32).abs();
                let res_l = (dag.eval(x0, ym) as i32 - div_round_i128(v00 + v01, 2) as i32).abs();
                let res_r = (dag.eval(x1, ym) as i32 - div_round_i128(v10 + v11, 2) as i32).abs();
                let res = res_c.max(res_b).max(res_t).max(res_l).max(res_r);
                if res > max_residual {
                    cell_residuals.push((res, cx, cy));
                }
            }
        }
        cell_residuals.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.2.cmp(&b.2)).then_with(|| a.1.cmp(&b.1)));

        let mut subtile_index = vec![0u8; LUT2D_CELLS * LUT2D_CELLS];
        let mut subtiles = Vec::new();
        let mut refined_cells = std::collections::BTreeSet::new();
        for &(_res, cx, cy) in cell_residuals.iter().take(subtile_cap) {
            refined_cells.insert((cx, cy));
        }

        for &(_res, cx, cy) in cell_residuals.iter().take(subtile_cap) {
            let x0 = grid_x(cx) as i128;
            let x1 = grid_x(cx + 1) as i128;
            let y0 = grid_y(cy) as i128;
            let y1 = grid_y(cy + 1) as i128;
            let c00 = coarse[cy * LUT2D_SAMPLES + cx] as i128;
            let c10 = coarse[cy * LUT2D_SAMPLES + cx + 1] as i128;
            let c01 = coarse[(cy + 1) * LUT2D_SAMPLES + cx] as i128;
            let c11 = coarse[(cy + 1) * LUT2D_SAMPLES + cx + 1] as i128;

            // Check neighbor refinement status to lock outer boundary edges to coarse linear
            // interpolation whenever an adjacent cell is unrefined (ZERO T-junction cracks!).
            let left_refined = cx > 0 && refined_cells.contains(&(cx - 1, cy));
            let right_refined = cx + 1 < LUT2D_CELLS && refined_cells.contains(&(cx + 1, cy));
            let bottom_refined = cy > 0 && refined_cells.contains(&(cx, cy - 1));
            let top_refined = cy + 1 < LUT2D_CELLS && refined_cells.contains(&(cx, cy + 1));

            let mut samples = [0i32; LUT2D_SUB_SAMPLES * LUT2D_SUB_SAMPLES];
            for sy in 0..LUT2D_SUB_SAMPLES {
                let yv = (y0 + div_round_i128((y1 - y0) * (sy as i128), LUT2D_SUB_CELLS as i128)) as i64;
                for sx in 0..LUT2D_SUB_SAMPLES {
                    let xv = (x0 + div_round_i128((x1 - x0) * (sx as i128), LUT2D_SUB_CELLS as i128)) as i64;
                    let val = if sx == 0 && sy == 0 {
                        c00 as i32
                    } else if sx == LUT2D_SUB_CELLS && sy == 0 {
                        c10 as i32
                    } else if sx == 0 && sy == LUT2D_SUB_CELLS {
                        c01 as i32
                    } else if sx == LUT2D_SUB_CELLS && sy == LUT2D_SUB_CELLS {
                        c11 as i32
                    } else if sy == 0 && !bottom_refined {
                        (c00 + div_round_i128((c10 - c00) * (sx as i128), LUT2D_SUB_CELLS as i128)) as i32
                    } else if sy == LUT2D_SUB_CELLS && !top_refined {
                        (c01 + div_round_i128((c11 - c01) * (sx as i128), LUT2D_SUB_CELLS as i128)) as i32
                    } else if sx == 0 && !left_refined {
                        (c00 + div_round_i128((c01 - c00) * (sy as i128), LUT2D_SUB_CELLS as i128)) as i32
                    } else if sx == LUT2D_SUB_CELLS && !right_refined {
                        (c10 + div_round_i128((c11 - c10) * (sy as i128), LUT2D_SUB_CELLS as i128)) as i32
                    } else {
                        dag.eval(xv, yv).clamp(v_min as i64, v_max as i64) as i32
                    };
                    samples[sy * LUT2D_SUB_SAMPLES + sx] = val;
                }
            }
            subtiles.push(Subtile2D { samples });
            subtile_index[cy * LUT2D_CELLS + cx] = subtiles.len() as u8;
        }

        let mut lut = Self {
            x_min,
            x_max,
            y_min,
            y_max,
            v_min,
            v_max,
            coarse,
            subtile_index,
            subtiles,
            max_observed_residual: 0,
        };

        // Fail-closed post-refinement residual check across all 128x128 cell centers!
        let mut worst: i32 = 0;
        for cy in 0..LUT2D_CELLS {
            let ym = ((grid_y(cy) as i128 + grid_y(cy + 1) as i128) / 2) as i64;
            for cx in 0..LUT2D_CELLS {
                let xm = ((grid_x(cx) as i128 + grid_x(cx + 1) as i128) / 2) as i64;
                let exact = dag.eval(xm, ym) as i32;
                let approx = lut.eval(xm, ym);
                let err = (exact - approx).abs();
                if err > worst {
                    worst = err;
                }
            }
        }
        lut.max_observed_residual = worst;
        if worst > max_residual {
            return Err(DataCompileError::LutBake {
                name: name.to_string(),
                message: format!(
                    "2D LUT residual {worst} exceeds tolerance {max_residual} after {} subtiles (fail-closed)",
                    lut.subtiles.len()
                ),
            });
        }
        Ok(lut)
    }

    #[inline]
    pub fn eval(&self, x: i64, y: i64) -> i32 {
        let xc = x.clamp(self.x_min, self.x_max);
        let yc = y.clamp(self.y_min, self.y_max);
        let x_span = (self.x_max as i128) - (self.x_min as i128);
        let y_span = (self.y_max as i128) - (self.y_min as i128);
        let sx = (((xc as i128) - (self.x_min as i128)) * ((LUT2D_CELLS as i128) << 16)) / x_span;
        let sy = (((yc as i128) - (self.y_min as i128)) * ((LUT2D_CELLS as i128) << 16)) / y_span;

        let cx = ((sx >> 16) as usize).min(LUT2D_CELLS - 1);
        let cy = ((sy >> 16) as usize).min(LUT2D_CELLS - 1);
        let fx = if (sx >> 16) as usize >= LUT2D_CELLS { 65_536i128 } else { sx & 0xFFFF };
        let fy = if (sy >> 16) as usize >= LUT2D_CELLS { 65_536i128 } else { sy & 0xFFFF };

        let sub_id = self.subtile_index[cy * LUT2D_CELLS + cx];
        if sub_id != 0 {
            let sub = &self.subtiles[(sub_id - 1) as usize];
            let sub_x = fx * (LUT2D_SUB_CELLS as i128);
            let sub_y = fy * (LUT2D_SUB_CELLS as i128);
            let ix = ((sub_x >> 16) as usize).min(LUT2D_SUB_CELLS - 1);
            let iy = ((sub_y >> 16) as usize).min(LUT2D_SUB_CELLS - 1);
            let lx = if (sub_x >> 16) as usize >= LUT2D_SUB_CELLS { 65_536 } else { sub_x & 0xFFFF };
            let ly = if (sub_y >> 16) as usize >= LUT2D_SUB_CELLS { 65_536 } else { sub_y & 0xFFFF };
            let v00 = sub.samples[iy * LUT2D_SUB_SAMPLES + ix] as i128;
            let v10 = sub.samples[iy * LUT2D_SUB_SAMPLES + ix + 1] as i128;
            let v01 = sub.samples[(iy + 1) * LUT2D_SUB_SAMPLES + ix] as i128;
            let v11 = sub.samples[(iy + 1) * LUT2D_SUB_SAMPLES + ix + 1] as i128;
            return bilerp_q16(v00, v10, v01, v11, lx, ly);
        }

        let v00 = self.coarse[cy * LUT2D_SAMPLES + cx] as i128;
        let v10 = self.coarse[cy * LUT2D_SAMPLES + cx + 1] as i128;
        let v01 = self.coarse[(cy + 1) * LUT2D_SAMPLES + cx] as i128;
        let v11 = self.coarse[(cy + 1) * LUT2D_SAMPLES + cx + 1] as i128;
        bilerp_q16(v00, v10, v01, v11, fx, fy)
    }
}

#[inline]
fn bilerp_q16(v00: i128, v10: i128, v01: i128, v11: i128, fx: i128, fy: i128) -> i32 {
    let top = v00 + (((v10 - v00) * fx + 32_768) >> 16);
    let bot = v01 + (((v11 - v01) * fx + 32_768) >> 16);
    (top + (((bot - top) * fy + 32_768) >> 16)) as i32
}

/// Dense `rows x cols` (`<= 128x128`) pure-integer interaction matrix.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BakedMatrix2D {
    pub rows: usize,
    pub cols: usize,
    pub values: Vec<i32>,
}

impl BakedMatrix2D {
    pub fn new(rows: usize, cols: usize, values: Vec<i32>) -> Result<Self, DataCompileError> {
        if rows > 128 || cols > 128 || values.len() != rows * cols {
            return Err(DataCompileError::LutBake {
                name: "matrix_2d".to_string(),
                message: format!("invalid BakedMatrix2D dimensions {rows}x{cols}"),
            });
        }
        Ok(Self { rows, cols, values })
    }

    #[inline]
    pub fn get(&self, r: usize, c: usize) -> i32 {
        if r < self.rows && c < self.cols {
            self.values[r * self.cols + c]
        } else {
            10_000
        }
    }
}

/// Shared immutable `Arc<BakedLutBank>` resident in L2 cache (`< 650 KB`) for daily hot paths.
#[derive(Debug, Clone)]
pub struct BakedLutBank {
    pub combat_heavy_armor_deflect_1d: BakedLut1D,
    pub market_price_target_1d: BakedLut1D,
    pub extra_1d: BTreeMap<String, BakedLut1D>,
    pub extra_2d: BTreeMap<String, BakedLut2D>,
    pub matrices: BTreeMap<String, BakedMatrix2D>,
    /// Derived daily rule/formula tables evaluated by Lua (`formulas/baked_rules.lua`) on load & `lua-reload`.
    pub baked_rules: serde_json::Value,
    pub bake_us: u64,
}

impl BakedLutBank {
    /// Evaluate a named 1D baked LUT from `extra_1d` (or core fields).
    #[inline]
    pub fn eval_1d(&self, name: &str, x: i64) -> Option<i64> {
        match name {
            "combat_heavy_armor_deflect_1d" => Some(self.combat_heavy_armor_deflect_1d.eval(x) as i64),
            "market_price_target_1d" => Some(self.market_price_target_1d.eval(x) as i64),
            _ => self.extra_1d.get(name).map(|l| l.eval(x) as i64),
        }
    }

    /// Evaluate a named 1D baked LUT, returning `fallback` if absent.
    #[inline]
    pub fn eval_1d_or(&self, name: &str, x: i64, fallback: i64) -> i64 {
        self.eval_1d(name, x).unwrap_or(fallback)
    }

    /// Evaluate a named 2D baked LUT from `extra_2d`.
    #[inline]
    pub fn eval_2d(&self, name: &str, x: i64, y: i64) -> Option<i64> {
        self.extra_2d.get(name).map(|l| l.eval(x, y) as i64)
    }

    /// Evaluate a named 2D baked LUT, returning `fallback` if absent.
    #[inline]
    pub fn eval_2d_or(&self, name: &str, x: i64, y: i64, fallback: i64) -> i64 {
        self.eval_2d(name, x, y).unwrap_or(fallback)
    }

    /// Read a JSON pointer inside `baked_rules` (pre-evaluated by Lua on bundle compile / `lua-reload`).
    #[inline]
    pub fn rule_at(&self, pointer: &str) -> Option<&serde_json::Value> {
        crate::types::fast_json_pointer(&self.baked_rules, pointer)
    }

    /// Read an `i64` parameter inside `baked_rules`, returning `fallback` if absent.
    #[inline]
    pub fn rule_i64(&self, pointer: &str, fallback: i64) -> i64 {
        crate::types::fast_json_pointer(&self.baked_rules, pointer)
            .and_then(serde_json::Value::as_i64)
            .unwrap_or(fallback)
    }

    /// Compute total resident LUT memory footprint in bytes (telemetry gate `< 650 KB`).
    pub fn memory_bytes(&self) -> usize {
        let mut total = self.combat_heavy_armor_deflect_1d.samples.len() * 4
            + self.market_price_target_1d.samples.len() * 4;
        for l in self.extra_1d.values() {
            total += l.samples.len() * 4;
        }
        for l in self.extra_2d.values() {
            total += l.coarse.len() * 4
                + l.subtile_index.len()
                + l.subtiles.len() * (LUT2D_SUB_SAMPLES * LUT2D_SUB_SAMPLES * 4);
        }
        for m in self.matrices.values() {
            total += m.values.len() * 4;
        }
        total
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lut1d_preserves_hard_discontinuity_without_smearing() {
        // Step function: 1000 for x < 5000, 9000 for x >= 5000.
        let dag = FormulaExprDag {
            nodes: vec![
                ExprNode::InputX,
                ExprNode::Const { value: 5_000 },
                ExprNode::Const { value: 1_000 },
                ExprNode::Const { value: 9_000 },
                ExprNode::SelectLt { lhs: 0, rhs: 1, then_v: 2, else_v: 3 },
            ],
            root: 4,
        };
        let lut = BakedLut1D::bake_from_dag("step", &dag, 0, 10_000, 0, 10_000, 10, &[5_000]).unwrap();
        assert_eq!(lut.eval(4_999), 1_000);
        assert_eq!(lut.eval(5_000), 9_000);
    }

    #[test]
    fn lut2d_subtiles_refine_sharp_peak_and_fail_closed_if_budget_zero() {
        // Sharp 2D Lorentzian peak centered at (5000, 5000) with narrow width 120.
        let dag = FormulaExprDag {
            nodes: vec![
                ExprNode::InputX,
                ExprNode::InputY,
                ExprNode::Const { value: 5_000 },
                ExprNode::Const { value: 120 },
                ExprNode::Lorentzian2dBp { x1: 0, c1: 2, w1: 3, x2: 1, c2: 2, w2: 3 },
            ],
            root: 4,
        };
        // With 0 subtiles and tight tolerance 30 bp, MUST fail-closed!
        assert!(BakedLut2D::bake_from_dag("sharp", &dag, 0, 10_000, 0, 10_000, 0, 10_000, 30, 0).is_err());
        // With up to 255 subtiles, succeeds cleanly within residual!
        let lut = BakedLut2D::bake_from_dag("sharp", &dag, 0, 10_000, 0, 10_000, 0, 10_000, 30, 255).unwrap();
        assert!(!lut.subtiles.is_empty());
        assert!(lut.max_observed_residual <= 30);
        assert_eq!(lut.eval(5_000, 5_000), 10_000);
    }
}

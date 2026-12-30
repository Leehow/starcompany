//! Deterministic Procedural Balanced Galaxy Generator (Phase 0B).
//!
//! Pure integer (`i32` coords, `i64` squared distances & orientation tests, `xoshiro256**` PRNG):
//! - Feasibility table `K_max(N)` rejecting impossible `(N, K)` pairs upfront.
//! - Bridson Poisson-disc star placement in `[400, 11600] x [400, 7600]`.
//! - Strict empty-closed-circle Gabriel graph (`(w - u)·(w - v) > 0`) + Kruskal MST + integer segment intersection assertion (`0` crossings).
//! - Disjoint 2-hop starting zones `H_i` with degree & ring-cardinality checks + Tarjan bridge/cut-vertex check + cross-region chokepoint pruning (`1..=2` bridges).
//! - Constructive ring-stratified basic deposit assignment guaranteeing:
//!   * Exactly 2 habitable colonies within 2 hops of every capital,
//!   * Every individual basic resource (`minerals`/`energy`/`food`) within `<= +-8%` of mean,
//!   * Composite start-value Gini `<= 0.03`,
//!   * High-value contested frontier deposits at `hop >= 3` chokepoints.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::sync::Arc;

use sc_v2_data::types::CompiledV2Data;

use crate::hooks::CoreError;
use crate::milli::Milli;
use crate::v2::policy_host::eval_data_lua_policy;
use crate::v2::types::{
    fnv1a64, ColonizationStage, DetRng, GalaxySpec, GalaxyState, IdAllocator, MapGenReport,
    PlanetNode, ResourceDeposit, SystemNode, GALAXY_GEN_VERSION,
};

#[cfg(test)]
const WIDTH: i32 = 12_000;
#[cfg(test)]
const HEIGHT: i32 = 8_000;
#[cfg(test)]
const CENTER_X: f64 = (WIDTH as f64) * 0.5;
#[cfg(test)]
const CENTER_Y: f64 = (HEIGHT as f64) * 0.5;
#[cfg(test)]
const GALAXY_RX: f64 = 5_150.0;
#[cfg(test)]
const GALAXY_RY: f64 = 3_250.0;

#[derive(Debug, Clone)]
struct GalaxyCatalogCfg {
    width: i32,
    height: i32,
    margin: i32,
    rx: f64,
    ry: f64,
    twist_min_milli: i64,
    twist_max_milli: i64,
    non_mst_keep_pct: u64,
    max_cross_region_bridges: usize,
    star_prefixes: Vec<String>,
    star_suffixes: Vec<String>,
    star_classes: Vec<String>,
    habitable_biomes: Vec<String>,
    uninhabitable_biomes: Vec<String>,
    capital_biomes: Vec<String>,
    extra_bonus_resources: Vec<String>,
    starbase_hp: i64,
    chokepoint_width: u16,
    open_width: u16,
    reserve_months_mult: i64,
    init_infra_bp: u32,
    init_stability_bp: u32,
    init_happiness_bp: u32,
    init_crime_bp: u32,
    biome_max_districts: BTreeMap<String, u16>,
    habitable_default_districts: u16,
    uninhabitable_default_districts: u16,
    ring: serde_json::Value,
}

impl GalaxyCatalogCfg {
    fn from_data(data: &CompiledV2Data) -> Self {
        let gal = data
            .merged_json_root
            .pointer("/world/survey_and_galaxy/galaxy")
            .cloned()
            .unwrap_or_else(|| serde_json::json!({}));
        let i64_at = |ptr: &str, d: i64| -> i64 {
            gal.pointer(ptr).and_then(|v| v.as_i64()).unwrap_or(d)
        };
        let str_list = |ptr: &str, fallback: &[&str]| -> Vec<String> {
            gal.pointer(ptr)
                .and_then(|v| v.as_array())
                .map(|arr| {
                    arr.iter()
                        .filter_map(|x| x.as_str().map(str::to_string))
                        .collect::<Vec<_>>()
                })
                .filter(|v| !v.is_empty())
                .unwrap_or_else(|| fallback.iter().map(|s| (*s).to_string()).collect())
        };
        let mut biome_max_districts = BTreeMap::new();
        if let Some(obj) = gal
            .pointer("/biome_max_districts")
            .and_then(|v| v.as_object())
        {
            for (k, v) in obj {
                if let Some(num) = v.as_u64() {
                    biome_max_districts.insert(k.clone(), num as u16);
                }
            }
        }
        let hab_def = biome_max_districts
            .get("habitable_default")
            .copied()
            .unwrap_or(12);
        let unhab_def = biome_max_districts
            .get("uninhabitable_default")
            .copied()
            .unwrap_or(8);

        Self {
            width: i64_at("/canvas/width", 12_000) as i32,
            height: i64_at("/canvas/height", 8_000) as i32,
            margin: i64_at("/canvas/margin", 550) as i32,
            rx: i64_at("/canvas/rx", 5_150) as f64,
            ry: i64_at("/canvas/ry", 3_250) as f64,
            twist_min_milli: i64_at("/canvas/twist_min_milli", 1_850),
            twist_max_milli: i64_at("/canvas/twist_max_milli", 2_380),
            non_mst_keep_pct: i64_at("/canvas/non_mst_keep_pct", 86).max(1) as u64,
            max_cross_region_bridges: i64_at("/canvas/max_cross_region_bridges", 3).max(1) as usize,
            star_prefixes: str_list(
                "/names_and_biomes/star_prefixes",
                &["天枢", "紫微", "圣铸", "星炬"],
            ),
            star_suffixes: str_list(
                "/names_and_biomes/star_suffixes",
                &["星系", "星域", "星港", "关口"],
            ),
            star_classes: str_list(
                "/names_and_biomes/star_classes",
                &["G", "K", "A", "M", "B", "binary", "neutron"],
            ),
            habitable_biomes: str_list(
                "/names_and_biomes/habitable_biomes",
                &["continental", "ocean", "tropical", "savanna", "arid", "tundra", "alpine"],
            ),
            uninhabitable_biomes: str_list(
                "/names_and_biomes/uninhabitable_biomes",
                &["barren", "molten", "frozen", "gas_giant", "asteroid"],
            ),
            capital_biomes: str_list(
                "/names_and_biomes/capital_biomes",
                &["continental", "ocean", "tropical", "savanna"],
            ),
            extra_bonus_resources: str_list(
                "/names_and_biomes/extra_bonus_resources",
                &["minerals", "energy", "rare_gas", "alloys"],
            ),
            starbase_hp: i64_at("/system_defaults/starbase_hp", 1_200_000),
            chokepoint_width: i64_at("/system_defaults/chokepoint_width", 16) as u16,
            open_width: i64_at("/system_defaults/open_width", 28) as u16,
            reserve_months_mult: i64_at("/system_defaults/reserve_months_mult", 240),
            init_infra_bp: i64_at("/system_defaults/init_infra_bp", 10_000) as u32,
            init_stability_bp: i64_at("/system_defaults/init_stability_bp", 7_500) as u32,
            init_happiness_bp: i64_at("/system_defaults/init_happiness_bp", 7_200) as u32,
            init_crime_bp: i64_at("/system_defaults/init_crime_bp", 500) as u32,
            biome_max_districts,
            habitable_default_districts: hab_def,
            uninhabitable_default_districts: unhab_def,
            ring: gal
                .pointer("/ring_abundance")
                .cloned()
                .unwrap_or_else(|| serde_json::json!({})),
        }
    }

    fn max_districts_for(&self, p_class: &str, habitable: bool) -> u16 {
        self.biome_max_districts.get(p_class).copied().unwrap_or(if habitable {
            self.habitable_default_districts
        } else {
            self.uninhabitable_default_districts
        })
    }

    fn ring_pair_i64(&self, key: &str, d_lo: i64, d_hi: i64) -> (i64, i64) {
        if let Some(arr) = self.ring.get(key).and_then(|v| v.as_array()) {
            if arr.len() >= 2 {
                let lo = arr[0].as_i64().unwrap_or(d_lo);
                let hi = arr[1].as_i64().unwrap_or(d_hi);
                return (lo, hi.max(lo));
            }
        }
        (d_lo, d_hi)
    }

    fn ring_pair_u64(&self, key: &str, d_lo: u64, d_hi: u64) -> (u64, u64) {
        if let Some(arr) = self.ring.get(key).and_then(|v| v.as_array()) {
            if arr.len() >= 2 {
                let lo = arr[0].as_u64().unwrap_or(d_lo);
                let hi = arr[1].as_u64().unwrap_or(d_hi);
                return (lo, hi.max(lo));
            }
        }
        (d_lo, d_hi)
    }

    fn ring_pct(&self, key: &str, default_pct: u64) -> u64 {
        self.ring
            .get(key)
            .and_then(|v| v.as_u64())
            .unwrap_or(default_pct)
    }
}

#[derive(Debug, Clone, Copy)]
struct SpiralParams {
    arms: u8,
    base_angle_milli: i32,
    twist_milli: i32,
}

fn roll_spiral_params(arms: u8, cfg: &GalaxyCatalogCfg, rng: &mut DetRng) -> SpiralParams {
    let base_angle_milli = (rng.next_u64() % 6_283) as i32;
    let mag = rng.range_i64(cfg.twist_min_milli, cfg.twist_max_milli) as i32;
    let twist_milli = if (rng.next_u64() & 1) == 0 { mag } else { -mag };
    SpiralParams {
        arms: arms.max(2),
        base_angle_milli,
        twist_milli,
    }
}

fn spiral_arm_point(
    cfg: &GalaxyCatalogCfg,
    params: SpiralParams,
    arm_idx: usize,
    t: f64,
    perp_frac: f64,
) -> (i32, i32) {
    let base_angle = (params.base_angle_milli as f64) / 1000.0;
    let twist = (params.twist_milli as f64) / 1000.0;
    let arm_step = std::f64::consts::TAU / (params.arms as f64);

    let r_frac = 0.20 + 0.78 * t.powf(0.86);
    let log_phase = (1.0 + 3.2 * t).ln() / 4.2_f64.ln();
    let theta = base_angle + (arm_idx as f64) * arm_step + twist * log_phase;

    let nx = -theta.sin();
    let ny = theta.cos();
    let u = r_frac * theta.cos() + perp_frac * nx;
    let v = r_frac * theta.sin() + perp_frac * ny;

    let cx = (cfg.width as f64) * 0.5;
    let cy = (cfg.height as f64) * 0.5;
    let x = (cx + u * cfg.rx).round() as i32;
    let y = (cy + v * cfg.ry).round() as i32;
    (
        x.clamp(cfg.margin, cfg.width - cfg.margin),
        y.clamp(cfg.margin, cfg.height - cfg.margin),
    )
}

fn rand_unit_f64(rng: &mut DetRng) -> f64 {
    ((rng.next_u64() % 1_000_000) as f64) / 1_000_000.0
}

fn eval_galaxy_params_lua(data: &Arc<CompiledV2Data>, n: u16) -> (u8, u32, u8, usize) {
    let ctx = serde_json::json!({
        "op": "params",
        "system_count": n,
    });
    if let Ok(out) = eval_data_lua_policy(
        data,
        "world/survey_and_galaxy.lua",
        "evaluate_galaxy_params_and_fairness",
        &ctx,
    ) {
        let max_emp = out
            .get("max_empires")
            .and_then(|v| v.as_u64())
            .unwrap_or(0) as u8;
        let min_hops = out
            .get("min_capital_hops")
            .and_then(|v| v.as_u64())
            .unwrap_or(5) as u32;
        let arms = out
            .get("spiral_arms")
            .and_then(|v| v.as_u64())
            .unwrap_or(4) as u8;
        let target_edges = out
            .get("target_edges")
            .and_then(|v| v.as_u64())
            .unwrap_or(((n as u64) * 285) / 200) as usize;
        return (max_emp, min_hops, arms, target_edges);
    }
    (0, 5, 4, ((n as usize) * 285) / 200)
}

pub fn max_empires_for_systems_with_data(data: &Arc<CompiledV2Data>, n: u16) -> u8 {
    eval_galaxy_params_lua(data, n).0
}

pub fn max_empires_for_systems(n: u16) -> u8 {
    max_empires_for_systems_with_data(&CompiledV2Data::official_base(), n)
}

pub fn min_capital_hops_for_systems_with_data(data: &Arc<CompiledV2Data>, n: u16) -> u32 {
    eval_galaxy_params_lua(data, n).1
}

pub fn min_capital_hops_for_systems(n: u16) -> u32 {
    min_capital_hops_for_systems_with_data(&CompiledV2Data::official_base(), n)
}

fn dist_sq(ax: i32, ay: i32, bx: i32, by: i32) -> i64 {
    let dx = (ax as i64) - (bx as i64);
    let dy = (ay as i64) - (by as i64);
    dx * dx + dy * dy
}

fn cross(ax: i32, ay: i32, bx: i32, by: i32, cx: i32, cy: i32) -> i64 {
    ((bx - ax) as i64) * ((cy - ay) as i64) - ((by - ay) as i64) * ((cx - ax) as i64)
}

fn proper_segments_intersect(
    pts: &[(i32, i32)],
    a: usize,
    b: usize,
    c: usize,
    d: usize,
) -> bool {
    if a == c || a == d || b == c || b == d {
        return false;
    }
    let (ax, ay) = pts[a];
    let (bx, by) = pts[b];
    let (cx, cy) = pts[c];
    let (dx, dy) = pts[d];

    // Bounding-box fast reject
    if ax.max(bx) < cx.min(dx)
        || cx.max(dx) < ax.min(bx)
        || ay.max(by) < cy.min(dy)
        || cy.max(dy) < ay.min(by)
    {
        return false;
    }
    let d1 = cross(ax, ay, bx, by, cx, cy);
    let d2 = cross(ax, ay, bx, by, dx, dy);
    let d3 = cross(cx, cy, dx, dy, ax, ay);
    let d4 = cross(cx, cy, dx, dy, bx, by);

    ((d1 > 0 && d2 < 0) || (d1 < 0 && d2 > 0)) && ((d3 > 0 && d4 < 0) || (d3 < 0 && d4 > 0))
}

fn count_edge_intersections(pts: &[(i32, i32)], edges: &[(usize, usize)]) -> u32 {
    let mut hits = 0u32;
    for i in 0..edges.len() {
        for j in (i + 1)..edges.len() {
            if proper_segments_intersect(pts, edges[i].0, edges[i].1, edges[j].0, edges[j].1) {
                hits += 1;
            }
        }
    }
    hits
}

/// Union-Find for deterministic Kruskal MST.
struct Dsu {
    parent: Vec<usize>,
}

impl Dsu {
    fn new(n: usize) -> Self {
        Self {
            parent: (0..n).collect(),
        }
    }
    fn find(&mut self, mut x: usize) -> usize {
        while self.parent[x] != x {
            self.parent[x] = self.parent[self.parent[x]];
            x = self.parent[x];
        }
        x
    }
    fn union(&mut self, a: usize, b: usize) -> bool {
        let ra = self.find(a);
        let rb = self.find(b);
        if ra == rb {
            return false;
        }
        if ra < rb {
            self.parent[rb] = ra;
        } else {
            self.parent[ra] = rb;
        }
        true
    }
}

fn bfs_distances(adj: &[Vec<usize>], start: usize) -> Vec<u32> {
    let mut dist = vec![u32::MAX; adj.len()];
    let mut q = VecDeque::new();
    dist[start] = 0;
    q.push_back(start);
    while let Some(u) = q.pop_front() {
        let d = dist[u] + 1;
        for &v in &adj[u] {
            if dist[v] == u32::MAX {
                dist[v] = d;
                q.push_back(v);
            }
        }
    }
    dist
}

/// Pure-integer Tarjan bridge & articulation finder.
fn tarjan_bridges_and_cuts(adj: &[Vec<usize>]) -> (BTreeSet<usize>, BTreeSet<(usize, usize)>) {
    let n = adj.len();
    let mut disc = vec![0u32; n];
    let mut low = vec![0u32; n];
    let mut timer = 0u32;
    let mut cuts = BTreeSet::new();
    let mut bridges = BTreeSet::new();

    #[allow(clippy::too_many_arguments)]
    fn dfs(
        u: usize,
        parent: usize,
        adj: &[Vec<usize>],
        disc: &mut [u32],
        low: &mut [u32],
        timer: &mut u32,
        cuts: &mut BTreeSet<usize>,
        bridges: &mut BTreeSet<(usize, usize)>,
    ) {
        *timer += 1;
        disc[u] = *timer;
        low[u] = *timer;
        let mut children = 0u32;
        for &v in &adj[u] {
            if v == parent {
                continue;
            }
            if disc[v] == 0 {
                children += 1;
                dfs(v, u, adj, disc, low, timer, cuts, bridges);
                low[u] = low[u].min(low[v]);
                if parent != usize::MAX && low[v] >= disc[u] {
                    cuts.insert(u);
                }
                if low[v] > disc[u] {
                    bridges.insert((u.min(v), u.max(v)));
                }
            } else {
                low[u] = low[u].min(disc[v]);
            }
        }
        if parent == usize::MAX && children > 1 {
            cuts.insert(u);
        }
    }

    for i in 0..n {
        if disc[i] == 0 {
            dfs(i, usize::MAX, adj, &mut disc, &mut low, &mut timer, &mut cuts, &mut bridges);
        }
    }
    (cuts, bridges)
}

/// Milky-Way logarithmic spiral-arm star placement with central galactic core void,
/// Poisson minimum separation, and occasional inter-arm spur bridges for strategic chokepoints.
fn sample_spiral_galaxy_points(
    cfg: &GalaxyCatalogCfg,
    n: usize,
    params: SpiralParams,
    rng: &mut DetRng,
) -> Vec<(i32, i32)> {
    let arms = params.arms.max(2) as usize;
    let area = ((cfg.width - 2 * cfg.margin) as i64) * ((cfg.height - 2 * cfg.margin) as i64);
    let base_r = (((area / (n as i64 * 3)) as f64).sqrt() as i32).clamp(390, 1180);

    let mut pts: Vec<(i32, i32)> = Vec::with_capacity(n);
    let mut r = base_r;
    let per_arm = n.div_ceil(arms);

    for slot in 0..per_arm {
        for arm in 0..arms {
            if pts.len() >= n {
                break;
            }
            let t_center = ((slot as f64) + 0.5) / (per_arm as f64);
            let mut placed = false;
            let mut local_r = r;
            while !placed && local_r >= 240 {
                let r2 = (local_r as i64) * (local_r as i64);
                for _ in 0..48 {
                    let t_jit = (rand_unit_f64(rng) - 0.5) * (1.35 / (per_arm as f64).max(3.0));
                    let t = (t_center + t_jit).clamp(0.03, 0.99);
                    let is_spur = t > 0.18 && t < 0.85 && (rng.next_u64() % 100) < 14;
                    let spread = if is_spur {
                        0.15 + 0.08 * t
                    } else {
                        0.048 + 0.052 * t
                    };
                    let bell = (rand_unit_f64(rng) + rand_unit_f64(rng) - 1.0) * spread;
                    let (x, y) = spiral_arm_point(cfg, params, arm, t, bell);
                    if pts.iter().all(|&(px, py)| dist_sq(x, y, px, py) >= r2) {
                        pts.push((x, y));
                        placed = true;
                        break;
                    }
                }
                local_r = (local_r * 86) / 100;
            }
        }
    }

    while pts.len() < n && r >= 200 {
        let r2 = (r as i64) * (r as i64);
        let mut misses = 0u32;
        while pts.len() < n && misses < 300 {
            let arm = (rng.next_u64() as usize) % arms;
            let t = 0.04 + 0.95 * rand_unit_f64(rng);
            let spread = 0.065 + 0.06 * t;
            let bell = (rand_unit_f64(rng) + rand_unit_f64(rng) - 1.0) * spread;
            let (x, y) = spiral_arm_point(cfg, params, arm, t, bell);
            if pts.iter().all(|&(px, py)| dist_sq(x, y, px, py) >= r2) {
                pts.push((x, y));
                misses = 0;
            } else {
                misses += 1;
            }
        }
        r = (r * 85) / 100;
    }
    pts
}

/// Structured spiral-arm fallback template (still a genuine Milky-Way spiral!) when jittered sampling fails.
fn sample_structured_fallback_points(
    cfg: &GalaxyCatalogCfg,
    n: usize,
    params: SpiralParams,
    rng: &mut DetRng,
) -> Vec<(i32, i32)> {
    let arms = params.arms.max(2) as usize;
    let per_arm = n.div_ceil(arms);
    let mut pts = Vec::with_capacity(n);
    for slot in 0..per_arm {
        for arm in 0..arms {
            if pts.len() >= n {
                break;
            }
            let t = (((slot as f64) + 0.5) / (per_arm as f64)).clamp(0.05, 0.98);
            let wobble = (rand_unit_f64(rng) - 0.5) * 0.05;
            pts.push(spiral_arm_point(cfg, params, arm, t, wobble));
        }
    }
    pts
}

/// Build strict Gabriel edges (`(w - u)·(w - v) > 0` for all `w`), Kruskal MST, + chokepoint pruned edges.
fn build_planar_hyperlanes(
    pts: &[(i32, i32)],
    target_edges: usize,
    non_mst_keep_pct: u64,
    rng: &mut DetRng,
) -> (Vec<Vec<usize>>, Vec<(usize, usize)>) {
    let n = pts.len();
    let mut gabriel: Vec<(i64, usize, usize)> = Vec::new();
    for u in 0..n {
        let (ux, uy) = pts[u];
        for v in (u + 1)..n {
            let (vx, vy) = pts[v];
            let mut ok = true;
            for (w, &(wx, wy)) in pts.iter().enumerate() {
                if w == u || w == v {
                    continue;
                }
                let dot = ((wx - ux) as i64) * ((wx - vx) as i64) + ((wy - uy) as i64) * ((wy - vy) as i64);
                if dot <= 0 {
                    ok = false;
                    break;
                }
            }
            if ok {
                gabriel.push((dist_sq(ux, uy, vx, vy), u, v));
            }
        }
    }
    gabriel.sort_unstable();

    let mut dsu = Dsu::new(n);
    let mut edges: Vec<(usize, usize)> = Vec::new();
    let mut non_mst: Vec<(i64, usize, usize)> = Vec::new();

    for &(d2, u, v) in &gabriel {
        if dsu.union(u, v) {
            edges.push((u, v));
        } else {
            non_mst.push((d2, u, v));
        }
    }

    if edges.len() + 1 < n {
        let mut all_pairs: Vec<(i64, usize, usize)> = Vec::new();
        for u in 0..n {
            for v in (u + 1)..n {
                all_pairs.push((dist_sq(pts[u].0, pts[u].1, pts[v].0, pts[v].1), u, v));
            }
        }
        all_pairs.sort_unstable();
        for (_, u, v) in all_pairs {
            if dsu.find(u) != dsu.find(v) {
                let crosses = edges
                    .iter()
                    .any(|&(a, b)| proper_segments_intersect(pts, u, v, a, b));
                if !crosses {
                    dsu.union(u, v);
                    edges.push((u, v));
                }
            }
        }
    }

    for (_, u, v) in non_mst {
        if edges.len() >= target_edges {
            break;
        }
        if (rng.next_u64() % 100) < non_mst_keep_pct
            && !edges
                .iter()
                .any(|&(a, b)| proper_segments_intersect(pts, u, v, a, b))
        {
            edges.push((u, v));
        }
    }

    let mut adj = vec![Vec::new(); n];
    for &(u, v) in &edges {
        adj[u].push(v);
        adj[v].push(u);
    }
    for nbrs in &mut adj {
        nbrs.sort_unstable();
    }
    (adj, edges)
}

#[allow(clippy::too_many_arguments)]
fn try_generate_once(
    data: &Arc<CompiledV2Data>,
    cfg: &GalaxyCatalogCfg,
    min_hops: u32,
    spiral_arms: u8,
    target_edges: usize,
    spec: &GalaxySpec,
    attempt: u32,
    use_structured: bool,
    ids: &mut IdAllocator,
) -> Option<(GalaxyState, Vec<usize>)> {
    let n = spec.system_count as usize;
    let k = spec.empire_count as usize;

    let mut rng = DetRng::from_parts(&spec.map_seed, "galaxy_spiral_v2", attempt as u64);
    let spiral = roll_spiral_params(spiral_arms, cfg, &mut rng);
    let pts = if use_structured {
        sample_structured_fallback_points(cfg, n, spiral, &mut rng)
    } else {
        sample_spiral_galaxy_points(cfg, n, spiral, &mut rng)
    };
    if pts.len() < n {
        return None;
    }

    let (mut adj, mut edges) =
        build_planar_hyperlanes(&pts, target_edges, cfg.non_mst_keep_pct, &mut rng);
    if count_edge_intersections(&pts, &edges) != 0 {
        return None;
    }

    // Verify full connectivity via BFS from 0.
    let d0 = bfs_distances(&adj, 0);
    if d0.iter().any(|&d| d == u32::MAX) {
        return None;
    }

    // Precompute all-pairs hop distances (n <= 128 => tiny!).
    let all_dists: Vec<Vec<u32>> = (0..n).map(|i| bfs_distances(&adj, i)).collect();

    // Select K capitals via farthest-point sampling preferring degree 2..=4 and 2-hop ball >= 4.
    let eligible: Vec<usize> = (0..n)
        .filter(|&i| {
            let deg = adj[i].len();
            let h_cnt = all_dists[i].iter().filter(|&&d| d <= 2).count();
            (2..=4).contains(&deg) && h_cnt >= 4
        })
        .collect();
    if eligible.len() < k {
        return None;
    }

    let mut capitals = Vec::with_capacity(k);
    let first = eligible[(rng.next_u64() as usize) % eligible.len()];
    capitals.push(first);
    while capitals.len() < k {
        let mut best_node = None;
        let mut best_score = 0u32;
        for &cand in &eligible {
            if capitals.contains(&cand) {
                continue;
            }
            let min_d = capitals.iter().map(|&c| all_dists[cand][c]).min().unwrap_or(0);
            if min_d > best_score {
                best_score = min_d;
                best_node = Some(cand);
            }
        }
        let chosen = best_node?;
        if best_score < min_hops {
            return None;
        }
        capitals.push(chosen);
    }

    // Compute Voronoi hop regions & prune excessive cross-region non-MST edges to form chokepoints.
    let mut region = vec![0usize; n];
    for i in 0..n {
        let mut best_r = 0usize;
        let mut best_d = u32::MAX;
        for (r_idx, &cap) in capitals.iter().enumerate() {
            if all_dists[i][cap] < best_d {
                best_d = all_dists[i][cap];
                best_r = r_idx;
            }
        }
        region[i] = best_r;
    }

    // Prune cross-region redundant edges (keep max 3 bridges between any pair of regions, while keeping graph connected).
    let mut pair_edges: BTreeMap<(usize, usize), Vec<(i64, usize, usize)>> = BTreeMap::new();
    for &(u, v) in &edges {
        if region[u] != region[v] {
            let key = (region[u].min(region[v]), region[u].max(region[v]));
            pair_edges
                .entry(key)
                .or_default()
                .push((dist_sq(pts[u].0, pts[u].1, pts[v].0, pts[v].1), u, v));
        }
    }
    let mut remove_set: BTreeSet<(usize, usize)> = BTreeSet::new();
    for list in pair_edges.values_mut() {
        list.sort_unstable();
        for &(_, u, v) in list.iter().skip(cfg.max_cross_region_bridges) {
            // Only remove if connectivity and capital min-distance remain intact.
            let edge_key = (u.min(v), u.max(v));
            let test_adj: Vec<Vec<usize>> = adj
                .iter()
                .enumerate()
                .map(|(i, nbrs)| {
                    nbrs.iter()
                        .copied()
                        .filter(|&nb| {
                            let ek = (i.min(nb), i.max(nb));
                            ek != edge_key && !remove_set.contains(&ek)
                        })
                        .collect()
                })
                .collect();
            if bfs_distances(&test_adj, 0).iter().all(|&d| d != u32::MAX) {
                remove_set.insert(edge_key);
            }
        }
    }
    if !remove_set.is_empty() {
        edges.retain(|&(u, v)| !remove_set.contains(&(u.min(v), u.max(v))));
        for nbrs in &mut adj {
            nbrs.clear();
        }
        for &(u, v) in &edges {
            adj[u].push(v);
            adj[v].push(u);
        }
        for nbrs in &mut adj {
            nbrs.sort_unstable();
        }
    }

    // Recompute distances after chokepoint pruning.
    let dists: Vec<Vec<u32>> = (0..n).map(|i| bfs_distances(&adj, i)).collect();
    let mut actual_min_cap_hops = u32::MAX;
    for (i, &ci) in capitals.iter().enumerate() {
        for &cj in capitals.iter().skip(i + 1) {
            actual_min_cap_hops = actual_min_cap_hops.min(dists[ci][cj]);
        }
    }
    if actual_min_cap_hops == u32::MAX {
        actual_min_cap_hops = 0;
    }
    if actual_min_cap_hops < min_hops {
        return None;
    }

    // Assign each system in a capital's 2-hop ball strictly to its unique nearest capital (disjoint H_i!).
    let mut home_zones: Vec<Vec<(usize, u32)>> = vec![Vec::new(); k];
    for s in 0..n {
        let mut ranked: Vec<(u32, usize)> = capitals
            .iter()
            .enumerate()
            .map(|(ci, &cap)| (dists[cap][s], ci))
            .collect();
        ranked.sort_unstable();
        if ranked[0].0 <= 2 {
            // If a system is <= 2 hops from TWO capitals simultaneously, reject (disjoint H_i invariant!)
            if ranked.len() > 1 && ranked[1].0 <= 2 {
                return None;
            }
            home_zones[ranked[0].1].push((s, ranked[0].0));
        }
    }
    // Every starting zone must have >= 1 hop-1 system and >= 1 hop-2 system (total >= 3 systems including capital).
    for hz in &home_zones {
        let h1 = hz.iter().filter(|&&(_, d)| d == 1).count();
        let h2 = hz.iter().filter(|&&(_, d)| d == 2).count();
        if h1 < 1 || h2 < 1 {
            return None;
        }
    }

    // Tarjan cut-vertices & bridges for chokepoint marking.
    let (cuts, bridges) = tarjan_bridges_and_cuts(&adj);
    let mut chokepoints: BTreeSet<usize> = BTreeSet::new();
    for &(u, v) in &edges {
        if region[u] != region[v] {
            chokepoints.insert(u);
            chokepoints.insert(v);
        }
    }
    for &c in &cuts {
        chokepoints.insert(c);
    }
    for &(u, v) in &bridges {
        chokepoints.insert(u);
        chokepoints.insert(v);
    }

    // Identify contested frontier nodes (hop >= 3 from ALL capitals, distance diff to top-2 capitals <= 1).
    let mut contested: BTreeSet<usize> = BTreeSet::new();
    for s in 0..n {
        let mut ds: Vec<u32> = capitals.iter().map(|&cap| dists[cap][s]).collect();
        ds.sort_unstable();
        if ds[0] >= 3 && ds.len() >= 2 && (ds[1] - ds[0]) <= 1 {
            contested.insert(s);
        }
    }
    // Fallback: if small 30-star map has fewer contested nodes, also include all hop >= 3 chokepoints.
    if contested.len() < k {
        for s in 0..n {
            let min_d = capitals.iter().map(|&cap| dists[cap][s]).min().unwrap_or(0);
            if min_d >= 2 && chokepoints.contains(&s) && !home_zones.iter().any(|hz| hz.iter().any(|&(x, _)| x == s)) {
                contested.insert(s);
            }
        }
    }

    // Build Systems, Planets, and Ring-Stratified Balanced Deposits!
    let mut systems = BTreeMap::new();
    let mut planets = BTreeMap::new();
    let mut deposits = BTreeMap::new();
    let sys_ids: Vec<String> = (0..n).map(|i| format!("sys_{i:03}")).collect();

    // Deterministic unique names
    let mut used_names = BTreeSet::new();
    let mut sys_names = Vec::with_capacity(n);
    for i in 0..n {
        let p = &cfg.star_prefixes[(i + (rng.next_u64() as usize)) % cfg.star_prefixes.len()];
        let sfx =
            &cfg.star_suffixes[(i * 7 + (rng.next_u64() as usize)) % cfg.star_suffixes.len()];
        let mut candidate = format!("{p}{sfx}");
        if !used_names.insert(candidate.clone()) {
            candidate = format!("{p}{sfx}-{:02}", i + 1);
            used_names.insert(candidate.clone());
        }
        sys_names.push(candidate);
    }

    for i in 0..n {
        let sid = sys_ids[i].clone();
        let neighbors: Vec<String> = adj[i].iter().map(|&nb| sys_ids[nb].clone()).collect();
        let is_choke = chokepoints.contains(&i);
        let is_cont = contested.contains(&i);
        let star_class =
            cfg.star_classes[(rng.next_u64() as usize) % cfg.star_classes.len()].clone();
        systems.insert(
            sid.clone(),
            SystemNode {
                id: sid,
                name: sys_names[i].clone(),
                x: pts[i].0,
                y: pts[i].1,
                star_class,
                neighbors,
                owner_polity: None,
                occupied_by: None,
                orbital_control_by: None,
                starbase_hp: cfg.starbase_hp,
                starbase_max_hp: cfg.starbase_hp,
                is_chokepoint: is_choke,
                is_contested_frontier: is_cont,
                engagement_width: if is_choke {
                    u32::from(cfg.chokepoint_width)
                } else {
                    u32::from(cfg.open_width)
                },
                blockaded_days: 0,
                planet_ids: Vec::new(),
                surveyed_by: BTreeSet::new(),
                partial_survey_stage_by: BTreeMap::new(),
            },
        );
    }

    // Helper closure to create a planet + deposits.
    let mut add_planet = |sys_idx: usize,
                          p_name: String,
                          p_class: &str,
                          habitable: bool,
                          base_deposits: &[(&str, i64, u32)]|
     -> String {
        let sid = sys_ids[sys_idx].clone();
        let pid = ids.alloc("pl");
        let mut dep_ids = Vec::new();
        for &(res_id, cap_int, rich_bp) in base_deposits {
            let did = ids.alloc("dep");
            let cap_milli = Milli::from_int(cap_int).mul_bp(rich_bp as i64);
            deposits.insert(
                did.clone(),
                ResourceDeposit {
                    id: did.clone(),
                    planet_id: pid.clone(),
                    system_id: sid.clone(),
                    resource_id: res_id.to_string(),
                    remaining_reserve: Milli::from_int(cap_int * cfg.reserve_months_mult),
                    base_capacity: cap_milli,
                    infra_level: 1,
                    richness_bp: rich_bp,
                    concession_id: None,
                },
            );
            dep_ids.push(did);
        }
        let max_districts: u16 = cfg.max_districts_for(p_class, habitable);
        let dep_refs: Vec<&ResourceDeposit> = dep_ids
            .iter()
            .filter_map(|id| deposits.get(id))
            .collect();
        let surface = crate::v2::planet_surface::generate_planet_surface_with_data(
            data,
            &spec.map_seed,
            &pid,
            p_class,
            habitable,
        );
        let mut endowment =
            crate::v2::corporate_market::build_planet_endowment_with_data(data, p_class, &dep_refs, false);
        crate::v2::corporate_market::apply_surface_endowment_mods_with_data(data, &mut endowment, &surface);
        planets.insert(
            pid.clone(),
            PlanetNode {
                id: pid.clone(),
                system_id: sid.clone(),
                name: p_name,
                planet_class: p_class.to_string(),
                habitable,
                stage: ColonizationStage::Unexplored,
                owner_polity: None,
                population: 0,
                infra_score_bp: cfg.init_infra_bp,
                stability_bp: cfg.init_stability_bp as i32,
                happiness_bp: cfg.init_happiness_bp as i32,
                crime_bp: cfg.init_crime_bp as i32,
                deposits: dep_ids,
                endowment,
                surface: Some(surface),
                dev: crate::v2::types::PlanetDevelopment {
                    max_districts,
                    ..Default::default()
                },
                tax: crate::v2::types::PlanetTaxPolicy::default(),
            },
        );
        if let Some(sn) = systems.get_mut(&sid) {
            sn.planet_ids.push(pid.clone());
        }
        pid
    };

    let mut placed_systems = BTreeSet::new();
    let mut empire_res_scores: Vec<[i64; 3]> = vec![[0; 3]; k];
    let res_keys = ["minerals", "energy", "food"];

    let (cm_lo, cm_hi) = cfg.ring_pair_i64("cap_minerals", 22, 35);
    let (ce_lo, ce_hi) = cfg.ring_pair_i64("cap_energy", 22, 35);
    let (cf_lo, cf_hi) = cfg.ring_pair_i64("cap_food", 19, 30);
    let (h1m_lo, h1m_hi) = cfg.ring_pair_i64("h1_minerals", 18, 30);
    let (h1e_lo, h1e_hi) = cfg.ring_pair_i64("h1_energy", 17, 29);
    let (h1f_lo, h1f_hi) = cfg.ring_pair_i64("h1_food", 15, 25);
    let (h2m_lo, h2m_hi) = cfg.ring_pair_i64("h2_minerals", 19, 32);
    let (h2e_lo, h2e_hi) = cfg.ring_pair_i64("h2_energy", 18, 30);
    let (h2f_lo, h2f_hi) = cfg.ring_pair_i64("h2_food", 14, 24);
    let (jit_lo, jit_hi) = cfg.ring_pair_u64("richness_jitter_bp", 9_500, 10_500);

    let seed_cap_m = rng.range_i64(cm_lo, cm_hi);
    let seed_cap_e = rng.range_i64(ce_lo, ce_hi);
    let seed_cap_f = rng.range_i64(cf_lo, cf_hi);
    let seed_h1_m = rng.range_i64(h1m_lo, h1m_hi);
    let seed_h1_e = rng.range_i64(h1e_lo, h1e_hi);
    let seed_h1_f = rng.range_i64(h1f_lo, h1f_hi);
    let seed_h2_m = rng.range_i64(h2m_lo, h2m_hi);
    let seed_h2_e = rng.range_i64(h2e_lo, h2e_hi);
    let seed_h2_f = rng.range_i64(h2f_lo, h2f_hi);
    let extra_bonus_res = cfg.extra_bonus_resources
        [(rng.next_u64() as usize) % cfg.extra_bonus_resources.len()]
    .as_str();

    let cap_sat_pct = cfg.ring_pct("cap_sat_chance_pct", 70);
    let (sat_c_lo, sat_c_hi) = cfg.ring_pair_i64("cap_sat_cap", 8, 15);
    let (sat_r_lo, sat_r_hi) = cfg.ring_pair_u64("cap_sat_rich_bp", 9_500, 11_500);
    let h1_wt_pct = cfg.ring_pct("h1_weight_pct", 75) as i64;
    let (h1b_c_lo, h1b_c_hi) = cfg.ring_pair_i64("h1_belt_cap", 6, 13);
    let (h1b_r_lo, h1b_r_hi) = cfg.ring_pair_u64("h1_belt_rich_bp", 9_500, 13_500);
    let h2_wt_pct = cfg.ring_pct("h2_weight_pct", 50) as i64;
    let (h2b_c_lo, h2b_c_hi) = cfg.ring_pair_i64("h2_belt_cap", 7, 15);
    let (h2b_r_lo, h2b_r_hi) = cfg.ring_pair_u64("h2_belt_rich_bp", 10_000, 14_500);

    for (e_idx, hz) in home_zones.iter().enumerate() {
        let cap_idx = capitals[e_idx];
        let mut h1_nodes: Vec<usize> = hz.iter().filter(|&&(_, d)| d == 1).map(|&(s, _)| s).collect();
        let mut h2_nodes: Vec<usize> = hz.iter().filter(|&&(_, d)| d == 2).map(|&(s, _)| s).collect();
        h1_nodes.sort_unstable();
        h2_nodes.sort_unstable();

        let jitter = |rng: &mut DetRng| -> u32 { rng.range_u64(jit_lo, jit_hi) as u32 };
        let j_m = jitter(&mut rng);
        let j_e = jitter(&mut rng);
        let j_f = jitter(&mut rng);
        let cap_biome =
            cfg.capital_biomes[(rng.next_u64() as usize) % cfg.capital_biomes.len()].as_str();
        add_planet(
            cap_idx,
            format!("{}主星", sys_names[cap_idx]),
            cap_biome,
            true,
            &[
                ("minerals", seed_cap_m, j_m),
                ("energy", seed_cap_e, j_e),
                ("food", seed_cap_f, j_f),
            ],
        );
        if (rng.next_u64() % 100) < cap_sat_pct {
            let sat_biome = cfg.uninhabitable_biomes
                [(rng.next_u64() as usize) % cfg.uninhabitable_biomes.len()]
            .as_str();
            let sat_cap = rng.range_i64(sat_c_lo, sat_c_hi);
            let sat_rich = rng.range_u64(sat_r_lo, sat_r_hi) as u32;
            add_planet(
                cap_idx,
                format!("{}外轨矿带", sys_names[cap_idx]),
                sat_biome,
                false,
                &[(extra_bonus_res, sat_cap, sat_rich)],
            );
        }
        placed_systems.insert(cap_idx);
        empire_res_scores[e_idx][0] += (seed_cap_m * j_m as i64) * 100 / 10_000;
        empire_res_scores[e_idx][1] += (seed_cap_e * j_e as i64) * 100 / 10_000;
        empire_res_scores[e_idx][2] += (seed_cap_f * j_f as i64) * 100 / 10_000;

        let h1_pick = (rng.next_u64() as usize) % h1_nodes.len();
        let h1_colony = h1_nodes[h1_pick];
        let h1_m = jitter(&mut rng);
        let h1_e = jitter(&mut rng);
        let h1_f = jitter(&mut rng);
        let h1_biome =
            cfg.habitable_biomes[(rng.next_u64() as usize) % cfg.habitable_biomes.len()].as_str();
        add_planet(
            h1_colony,
            format!("{}宜居星", sys_names[h1_colony]),
            h1_biome,
            true,
            &[
                ("minerals", seed_h1_m, h1_m),
                ("energy", seed_h1_e, h1_e),
                ("food", seed_h1_f, h1_f),
            ],
        );
        placed_systems.insert(h1_colony);
        empire_res_scores[e_idx][0] += (seed_h1_m * h1_m as i64) * h1_wt_pct / 10_000;
        empire_res_scores[e_idx][1] += (seed_h1_e * h1_e as i64) * h1_wt_pct / 10_000;
        empire_res_scores[e_idx][2] += (seed_h1_f * h1_f as i64) * h1_wt_pct / 10_000;

        for &s in &h1_nodes {
            if s == h1_colony {
                continue;
            }
            let b = cfg.uninhabitable_biomes
                [(rng.next_u64() as usize) % cfg.uninhabitable_biomes.len()]
            .as_str();
            let r_id = if (rng.next_u64() & 1) == 0 { "rare_gas" } else { "alloys" };
            let cap = rng.range_i64(h1b_c_lo, h1b_c_hi);
            let rich = rng.range_u64(h1b_r_lo, h1b_r_hi) as u32;
            add_planet(
                s,
                format!("{}矿带", sys_names[s]),
                b,
                false,
                &[(r_id, cap, rich)],
            );
            placed_systems.insert(s);
        }

        let h2_pick = (rng.next_u64() as usize) % h2_nodes.len();
        let h2_colony = h2_nodes[h2_pick];
        let h2_m = jitter(&mut rng);
        let h2_e = jitter(&mut rng);
        let h2_f = jitter(&mut rng);
        let h2_biome =
            cfg.habitable_biomes[(rng.next_u64() as usize) % cfg.habitable_biomes.len()].as_str();
        add_planet(
            h2_colony,
            format!("{}边疆星", sys_names[h2_colony]),
            h2_biome,
            true,
            &[
                ("minerals", seed_h2_m, h2_m),
                ("energy", seed_h2_e, h2_e),
                ("food", seed_h2_f, h2_f),
            ],
        );
        placed_systems.insert(h2_colony);
        empire_res_scores[e_idx][0] += (seed_h2_m * h2_m as i64) * h2_wt_pct / 10_000;
        empire_res_scores[e_idx][1] += (seed_h2_e * h2_e as i64) * h2_wt_pct / 10_000;
        empire_res_scores[e_idx][2] += (seed_h2_f * h2_f as i64) * h2_wt_pct / 10_000;

        for &s in &h2_nodes {
            if s == h2_colony {
                continue;
            }
            let b = cfg.uninhabitable_biomes
                [(rng.next_u64() as usize) % cfg.uninhabitable_biomes.len()]
            .as_str();
            let r_id = if (rng.next_u64() & 1) == 0 { "rare_gas" } else { "alloys" };
            let cap = rng.range_i64(h2b_c_lo, h2b_c_hi);
            let rich = rng.range_u64(h2b_r_lo, h2b_r_hi) as u32;
            add_planet(
                s,
                format!("{}外环星", sys_names[s]),
                b,
                false,
                &[(r_id, cap, rich)],
            );
            placed_systems.insert(s);
        }
    }

    let (cr_lo, cr_hi) = cfg.ring_pair_u64("contested_rich_bp", 19_000, 26_500);
    let (cp_lo, cp_hi) = cfg.ring_pair_i64("contested_primary_cap", 26, 40);
    let (cs_lo, cs_hi) = cfg.ring_pair_i64("contested_sec_cap", 12, 20);
    let c_alloy_pct = cfg.ring_pct("contested_alloy_pct", 65);
    let c_gaia_pct = cfg.ring_pct("contested_gaia_pct", 28);
    let c_comp_pct = cfg.ring_pct("contested_comp_pct", 55);
    let (cc_lo, cc_hi) = cfg.ring_pair_i64("contested_comp_cap", 14, 24);
    let (ccr_lo, ccr_hi) = cfg.ring_pair_u64("contested_comp_rich_bp", 12_000, 18_000);

    let n_two_pct = cfg.ring_pct("neutral_two_planet_pct", 42);
    let n_hab_pct = cfg.ring_pct("neutral_hab_pct", 52);
    let n_gaia_pct = cfg.ring_pct("neutral_gaia_pct", 10);
    let (nr_lo, nr_hi) = cfg.ring_pair_u64("neutral_rich_bp", 8_500, 16_500);
    let (nc1_lo, nc1_hi) = cfg.ring_pair_i64("neutral_c1", 14, 30);
    let (nc2_lo, nc2_hi) = cfg.ring_pair_i64("neutral_c2", 10, 22);

    for s in 0..n {
        if placed_systems.contains(&s) {
            continue;
        }
        let is_cont = contested.contains(&s);
        if is_cont {
            let rich = rng.range_u64(cr_lo, cr_hi) as u32;
            let res_primary = res_keys[(rng.next_u64() as usize) % 2];
            let sec_res = if (rng.next_u64() % 100) < c_alloy_pct {
                "alloys"
            } else {
                "rare_gas"
            };
            let p_cap = rng.range_i64(cp_lo, cp_hi);
            let s_cap = rng.range_i64(cs_lo, cs_hi);
            let is_gaia = (rng.next_u64() % 100) < c_gaia_pct;
            let biome = if is_gaia {
                "gaia"
            } else {
                cfg.habitable_biomes[(rng.next_u64() as usize) % cfg.habitable_biomes.len()]
                    .as_str()
            };
            add_planet(
                s,
                format!("{}{}", sys_names[s], if is_gaia { "圣境星" } else { "富矿星" }),
                biome,
                true,
                &[(res_primary, p_cap, rich), (sec_res, s_cap, rich)],
            );
            if (rng.next_u64() % 100) < c_comp_pct {
                let comp_b = cfg.uninhabitable_biomes
                    [(rng.next_u64() as usize) % cfg.uninhabitable_biomes.len()]
                .as_str();
                let comp_r = res_keys[(rng.next_u64() as usize) % 3];
                add_planet(
                    s,
                    format!("{}伴星矿带", sys_names[s]),
                    comp_b,
                    false,
                    &[(
                        comp_r,
                        rng.range_i64(cc_lo, cc_hi),
                        rng.range_u64(ccr_lo, ccr_hi) as u32,
                    )],
                );
            }
        } else {
            let planet_count = if (rng.next_u64() % 100) < n_two_pct { 2 } else { 1 };
            let roman = ["I", "II"];
            for p_i in 0..planet_count {
                let hab = p_i == 0 && (rng.next_u64() % 100) < n_hab_pct;
                let rich = rng.range_u64(nr_lo, nr_hi) as u32;
                let r1 = res_keys[(rng.next_u64() as usize) % 3];
                let r2_pool = ["minerals", "energy", "food", "rare_gas", "alloys"];
                let mut r2 = r2_pool[(rng.next_u64() as usize) % r2_pool.len()];
                if r2 == r1 {
                    r2 = res_keys[((rng.next_u64() as usize) + 1) % 3];
                }
                let c1 = rng.range_i64(nc1_lo, nc1_hi);
                let c2 = rng.range_i64(nc2_lo, nc2_hi);
                let biome = if hab {
                    if (rng.next_u64() % 100) < n_gaia_pct {
                        "gaia"
                    } else {
                        cfg.habitable_biomes[(rng.next_u64() as usize) % cfg.habitable_biomes.len()]
                            .as_str()
                    }
                } else {
                    cfg.uninhabitable_biomes
                        [(rng.next_u64() as usize) % cfg.uninhabitable_biomes.len()]
                    .as_str()
                };
                let suffix = if planet_count == 1 {
                    if hab {
                        "殖民星".to_string()
                    } else {
                        "矿星".to_string()
                    }
                } else {
                    format!(" {} 号星", roman[p_i])
                };
                add_planet(
                    s,
                    format!("{}{}", sys_names[s], suffix),
                    biome,
                    hab,
                    &[(r1, c1, rich), (r2, c2, rich)],
                );
            }
        }
    }

    // Verify dual fairness invariants via Lua `evaluate_galaxy_params_and_fairness` (`op = "fairness"`).
    let fair_out = eval_data_lua_policy(
        data,
        "world/survey_and_galaxy.lua",
        "evaluate_galaxy_params_and_fairness",
        &serde_json::json!({
            "op": "fairness",
            "empire_res_scores": empire_res_scores,
        }),
    )
    .ok()?;
    if !fair_out
        .get("passes")
        .and_then(|v| v.as_bool())
        .unwrap_or(false)
    {
        return None;
    }
    let max_spread_bp = fair_out
        .get("max_spread_bp")
        .and_then(|v| v.as_u64())
        .unwrap_or(0) as u32;
    let g_bp = fair_out
        .get("gini_bp")
        .and_then(|v| v.as_u64())
        .unwrap_or(0) as u32;

    // Compute deterministic map_hash from sorted topology + coordinates + deposits.
    let mut hash_buf = String::new();
    for sn in systems.values() {
        hash_buf.push_str(&format!("{}:{},{}:{:?}|", sn.id, sn.x, sn.y, sn.neighbors));
    }
    let map_hash = format!("{:016x}", fnv1a64(hash_buf.as_bytes()));

    let report = MapGenReport {
        gen_version: GALAXY_GEN_VERSION,
        map_seed: spec.map_seed.clone(),
        map_hash,
        system_count: spec.system_count,
        empire_count: spec.empire_count,
        attempts: attempt + 1,
        used_fallback: use_structured,
        intersections: 0,
        connected: true,
        gini_bp: g_bp,
        max_per_res_spread_bp: max_spread_bp,
        chokepoint_count: chokepoints.len() as u32,
        min_capital_hops: actual_min_cap_hops,
        spiral_arms: spiral.arms,
        spiral_base_angle_milli: spiral.base_angle_milli,
        spiral_twist_milli: spiral.twist_milli,
    };

    Some((
        GalaxyState {
            systems,
            planets,
            deposits,
            report,
        },
        capitals,
    ))
}

/// Generate a deterministically balanced galaxy bound to `data` and return `(GalaxyState, capital_system_ids)`.
pub fn generate_galaxy_with_data(
    data: &Arc<CompiledV2Data>,
    spec: &GalaxySpec,
    ids: &mut IdAllocator,
) -> Result<(GalaxyState, Vec<String>), CoreError> {
    let (k_max, min_hops, spiral_arms, target_edges) =
        eval_galaxy_params_lua(data, spec.system_count);
    if k_max == 0 || spec.empire_count < 2 || spec.empire_count > k_max {
        return Err(CoreError::InvalidAction(format!(
            "星图配置 ({}星系, {}国家) 超出几何可行域：当前规模最多支持 {} 国（最少 2 国，星系 ≥ 24）",
            spec.system_count, spec.empire_count, k_max
        )));
    }
    let cfg = GalaxyCatalogCfg::from_data(data);

    let batch_size = crate::v2::daily_pool::current_num_threads().clamp(4, 16) as u32;
    let mut base = 0u32;
    while base < 64 {
        let end = (base + batch_size).min(64);
        let attempts: Vec<u32> = (base..end).collect();
        let results: Vec<(u32, Option<(GalaxyState, Vec<usize>, IdAllocator)>)> =
            crate::v2::daily_pool::daily_par_map(&attempts, |&attempt| {
                let mut try_ids = ids.clone();
                let res = try_generate_once(
                    data,
                    &cfg,
                    min_hops,
                    spiral_arms,
                    target_edges,
                    spec,
                    attempt,
                    false,
                    &mut try_ids,
                )
                .map(|(g, caps)| (g, caps, try_ids));
                (attempt, res)
            });
        if let Some((_, Some((galaxy, cap_indices, win_ids)))) =
            results.into_iter().find(|(_, r)| r.is_some())
        {
            *ids = win_ids;
            let cap_ids = cap_indices
                .into_iter()
                .map(|i| format!("sys_{i:03}"))
                .collect();
            return Ok((galaxy, cap_ids));
        }
        base = end;
    }

    let fallback_attempts: Vec<u32> = (0..32u32).collect();
    let fallback_results: Vec<(u32, Option<(GalaxyState, Vec<usize>, IdAllocator)>)> =
        crate::v2::daily_pool::daily_par_map(&fallback_attempts, |&attempt| {
            let mut try_ids = ids.clone();
            let res = try_generate_once(
                data,
                &cfg,
                min_hops,
                spiral_arms,
                target_edges,
                spec,
                attempt,
                true,
                &mut try_ids,
            )
            .map(|(g, caps)| (g, caps, try_ids));
            (attempt, res)
        });
    if let Some((_, Some((galaxy, cap_indices, win_ids)))) =
        fallback_results.into_iter().find(|(_, r)| r.is_some())
    {
        *ids = win_ids;
        let cap_ids = cap_indices
            .into_iter()
            .map(|i| format!("sys_{i:03}"))
            .collect();
        return Ok((galaxy, cap_ids));
    }

    Err(CoreError::InvalidAction(
        "星图生成器在 64 次常规采样与 32 次结构化回退后仍未通过均衡断言".into(),
    ))
}

/// Generate a deterministically balanced galaxy against `official_base` and return `(GalaxyState, capital_system_ids)`.
pub fn generate_galaxy(
    spec: &GalaxySpec,
    ids: &mut IdAllocator,
) -> Result<(GalaxyState, Vec<String>), CoreError> {
    generate_galaxy_with_data(&CompiledV2Data::official_base(), spec, ids)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_infeasible_system_empire_pairs() {
        let mut ids = IdAllocator::new();
        let bad = GalaxySpec {
            map_seed: "bad".into(),
            system_count: 30,
            empire_count: 7,
            use_static_test_map: false,
        };
        assert!(generate_galaxy(&bad, &mut ids).is_err());
    }

    #[test]
    fn deterministic_and_balanced_across_500_seeds() {
        let mut fallback_count = 0u32;
        for s in 0..500u32 {
            let spec = GalaxySpec {
                map_seed: format!("seed_{s}"),
                system_count: 48,
                empire_count: 4,
                use_static_test_map: false,
            };
            let mut ids1 = IdAllocator::new();
            let (g1, caps1) = generate_galaxy(&spec, &mut ids1).expect("galaxy gen should succeed");
            assert!(g1.report.connected);
            assert_eq!(g1.report.intersections, 0);
            assert!(g1.report.gini_bp <= 300);
            assert!(g1.report.max_per_res_spread_bp <= 800);
            assert_eq!(caps1.len(), 4);
            if g1.report.used_fallback {
                fallback_count += 1;
            }
            if s < 10 {
                // Bit-exact hash determinism check
                let mut ids2 = IdAllocator::new();
                let (g2, caps2) = generate_galaxy(&spec, &mut ids2).unwrap();
                assert_eq!(g1.report.map_hash, g2.report.map_hash);
                assert_eq!(caps1, caps2);
            }
        }
        assert!(
            fallback_count <= 5,
            "fallback rate too high: {fallback_count}/500"
        );
    }

    #[test]
    fn spiral_galaxy_randomizes_geometry_and_resources_across_seeds() {
        let mut ids_a = IdAllocator::new();
        let (ga, _) = generate_galaxy(
            &GalaxySpec {
                map_seed: "spiral_alpha_01".into(),
                system_count: 48,
                empire_count: 4,
                use_static_test_map: false,
            },
            &mut ids_a,
        )
        .expect("spiral alpha");
        let mut ids_b = IdAllocator::new();
        let (gb, _) = generate_galaxy(
            &GalaxySpec {
                map_seed: "spiral_beta_99".into(),
                system_count: 48,
                empire_count: 4,
                use_static_test_map: false,
            },
            &mut ids_b,
        )
        .expect("spiral beta");

        assert_eq!(ga.report.spiral_arms, 4);
        assert_eq!(gb.report.spiral_arms, 4);
        assert_ne!(ga.report.map_hash, gb.report.map_hash);
        // Verify central galactic core void is preserved (no star right on top of core)
        for sys in ga.systems.values() {
            let nx = ((sys.x as f64) - CENTER_X) / GALAXY_RX;
            let ny = ((sys.y as f64) - CENTER_Y) / GALAXY_RY;
            let core_r = (nx * nx + ny * ny).sqrt();
            assert!(core_r >= 0.12, "star {} intruded galactic core void: r={core_r}", sys.id);
        }
        // Verify total galaxy resources differ dynamically across random seeds
        let sum_a: i64 = ga.deposits.values().map(|d| d.base_capacity.raw()).sum();
        let sum_b: i64 = gb.deposits.values().map(|d| d.base_capacity.raw()).sum();
        assert_ne!(sum_a, sum_b, "different random seeds should yield distinct randomized resources");
    }

    #[test]
    fn galaxy_gen_hot_reload_override_modulates_biome_districts_and_fairness() {
        let mut custom = (*CompiledV2Data::official_base()).clone();
        custom.bundle_hash = "test_galaxy_gen_hot_reload_override".to_string();
        if let Some(bmd) = custom
            .merged_json_root
            .pointer_mut("/world/survey_and_galaxy/galaxy/biome_max_districts")
            .and_then(|v| v.as_object_mut())
        {
            for k in ["continental", "gaia", "ocean", "tropical", "savanna", "arid", "tundra", "alpine"] {
                bmd.insert(k.to_string(), serde_json::json!(24));
            }
        }
        if let Some(feas) = custom
            .merged_json_root
            .pointer_mut("/world/survey_and_galaxy/galaxy/feasibility")
            .and_then(|v| v.as_object_mut())
        {
            feas.insert(
                "brackets".to_string(),
                serde_json::json!([[23, 0], [39, 4], [59, 5], [89, 6], [9999, 7]]),
            );
        }
        let custom_arc = Arc::new(custom);
        assert_eq!(max_empires_for_systems_with_data(&custom_arc, 32), 4);

        let mut ids = IdAllocator::new();
        let (gal, caps) = generate_galaxy_with_data(
            &custom_arc,
            &GalaxySpec {
                map_seed: "hot_reload_districts_seed".into(),
                system_count: 48,
                empire_count: 4,
                use_static_test_map: false,
            },
            &mut ids,
        )
        .expect("custom galaxy gen should succeed");
        let cap_pid = &gal.systems[&caps[0]].planet_ids[0];
        assert_eq!(gal.planets[cap_pid].dev.max_districts, 24);
    }
}

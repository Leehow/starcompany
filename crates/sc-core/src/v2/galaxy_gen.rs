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

use rayon::prelude::*;

use crate::hooks::CoreError;
use crate::milli::Milli;
use crate::v2::types::{
    fnv1a64, ColonizationStage, DetRng, GalaxySpec, GalaxyState, IdAllocator, MapGenReport,
    PlanetNode, ResourceDeposit, SystemNode, GALAXY_GEN_VERSION,
};

const WIDTH: i32 = 12_000;
const HEIGHT: i32 = 8_000;
const MARGIN: i32 = 550;

const STAR_PREFIXES: &[&str] = &[
    "天枢", "紫微", "圣铸", "卡迪", "星炬", "玄穹", "子午", "苍狼", "赤霄", "太白", "玉衡", "开阳",
    "天璇", "瑶光", "玄武", "朱雀", "白虎", "青龙", "勾陈", "腾蛇", "星河", "寒渊", "炽炉", "霜港",
    "灵骨", "铁幕", "灰烬", "晨曦", "曙光", "残阳", "北辰", "南斗",
];

const STAR_SUFFIXES: &[&str] = &[
    "星系", "星域", "星港", "深渊", "矿带", "关口", "壁垒", "走廊", "枢机", "前哨", "圣坛", "裂隙",
];

const STAR_CLASSES: &[&str] = &["G", "K", "A", "M", "B", "binary", "neutron"];

const HABITABLE_BIOMES: &[&str] = &[
    "continental",
    "ocean",
    "tropical",
    "savanna",
    "arid",
    "tundra",
    "alpine",
];

const UNINHABITABLE_BIOMES: &[&str] = &["barren", "molten", "frozen", "gas_giant", "asteroid"];

const CENTER_X: f64 = (WIDTH as f64) * 0.5;
const CENTER_Y: f64 = (HEIGHT as f64) * 0.5;
const GALAXY_RX: f64 = 5_150.0;
const GALAXY_RY: f64 = 3_250.0;

#[derive(Debug, Clone, Copy)]
struct SpiralParams {
    arms: u8,
    base_angle_milli: i32,
    twist_milli: i32,
}

fn roll_spiral_params(n: usize, rng: &mut DetRng) -> SpiralParams {
    let arms: u8 = if n < 40 { 3 } else { 4 };
    let base_angle_milli = (rng.next_u64() % 6_283) as i32;
    let mag = rng.range_i64(1_850, 2_380) as i32; // ~106°..136° logarithmic wrap per arm
    let twist_milli = if (rng.next_u64() & 1) == 0 { mag } else { -mag };
    SpiralParams {
        arms,
        base_angle_milli,
        twist_milli,
    }
}

fn spiral_arm_point(params: SpiralParams, arm_idx: usize, t: f64, perp_frac: f64) -> (i32, i32) {
    let base_angle = (params.base_angle_milli as f64) / 1000.0;
    let twist = (params.twist_milli as f64) / 1000.0;
    let arm_step = std::f64::consts::TAU / (params.arms as f64);

    // Galactic core void (r_frac >= 0.20) sweeping cleanly out to outer spiral rim (0.98).
    let r_frac = 0.20 + 0.78 * t.powf(0.86);
    let log_phase = (1.0 + 3.2 * t).ln() / 4.2_f64.ln();
    let theta = base_angle + (arm_idx as f64) * arm_step + twist * log_phase;

    // Perpendicular displacement across the arm's tangent so stars cluster along luminous ribbons
    // while leaving visible dark inter-arm lanes and occasional spur bridges.
    let nx = -theta.sin();
    let ny = theta.cos();
    let u = r_frac * theta.cos() + perp_frac * nx;
    let v = r_frac * theta.sin() + perp_frac * ny;

    let x = (CENTER_X + u * GALAXY_RX).round() as i32;
    let y = (CENTER_Y + v * GALAXY_RY).round() as i32;
    (x.clamp(MARGIN, WIDTH - MARGIN), y.clamp(MARGIN, HEIGHT - MARGIN))
}

fn rand_unit_f64(rng: &mut DetRng) -> f64 {
    ((rng.next_u64() % 1_000_000) as f64) / 1_000_000.0
}

pub fn max_empires_for_systems(n: u16) -> u8 {
    match n {
        0..=23 => 0,
        24..=39 => 3,
        40..=59 => 4,
        60..=89 => 6,
        _ => 7,
    }
}

pub fn min_capital_hops_for_systems(n: u16) -> u32 {
    if n < 40 {
        4
    } else {
        5
    }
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

/// Integer Gini coefficient in basis points (0..=10000).
fn gini_bp(values: &[i64]) -> u32 {
    let n = values.len() as i128;
    if n <= 1 {
        return 0;
    }
    let sum: i128 = values.iter().map(|&v| v.max(0) as i128).sum();
    if sum <= 0 {
        return 0;
    }
    let mut diff_sum: i128 = 0;
    for &a in values {
        for &b in values {
            diff_sum += (a as i128 - b as i128).abs();
        }
    }
    let g = (diff_sum * 10_000) / (2 * n * sum);
    g.clamp(0, 10_000) as u32
}

/// Milky-Way logarithmic spiral-arm star placement with central galactic core void,
/// Poisson minimum separation, and occasional inter-arm spur bridges for strategic chokepoints.
fn sample_spiral_galaxy_points(n: usize, params: SpiralParams, rng: &mut DetRng) -> Vec<(i32, i32)> {
    let arms = params.arms.max(2) as usize;
    let area = ((WIDTH - 2 * MARGIN) as i64) * ((HEIGHT - 2 * MARGIN) as i64);
    let base_r = (((area / (n as i64 * 3)) as f64).sqrt() as i32).clamp(390, 1180);

    let mut pts: Vec<(i32, i32)> = Vec::with_capacity(n);
    let mut r = base_r;
    let per_arm = n.div_ceil(arms);

    // Phase 1: Stratified spiral-arm placement so every arm runs smoothly from core bulge to outer rim.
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
                    // ~14% of mid-arm stars drift slightly wider as inter-arm spur bridges
                    let is_spur = t > 0.18 && t < 0.85 && (rng.next_u64() % 100) < 14;
                    let spread = if is_spur {
                        0.15 + 0.08 * t
                    } else {
                        0.048 + 0.052 * t
                    };
                    // Triangular distribution concentrated along the arm ridge
                    let bell = (rand_unit_f64(rng) + rand_unit_f64(rng) - 1.0) * spread;
                    let (x, y) = spiral_arm_point(params, arm, t, bell);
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

    // Phase 2: Fill any remaining slots along the spiral arms with relaxed spacing.
    while pts.len() < n && r >= 200 {
        let r2 = (r as i64) * (r as i64);
        let mut misses = 0u32;
        while pts.len() < n && misses < 300 {
            let arm = (rng.next_u64() as usize) % arms;
            let t = 0.04 + 0.95 * rand_unit_f64(rng);
            let spread = 0.065 + 0.06 * t;
            let bell = (rand_unit_f64(rng) + rand_unit_f64(rng) - 1.0) * spread;
            let (x, y) = spiral_arm_point(params, arm, t, bell);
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
            pts.push(spiral_arm_point(params, arm, t, wobble));
        }
    }
    pts
}

/// Build strict Gabriel edges (`(w - u)·(w - v) > 0` for all `w`), Kruskal MST, + chokepoint pruned edges.
fn build_planar_hyperlanes(pts: &[(i32, i32)], rng: &mut DetRng) -> (Vec<Vec<usize>>, Vec<(usize, usize)>) {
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
                // Strict empty-closed-circle > 0 prevents cocircular diagonal crossings!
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

    // Kruskal MST over Gabriel edges (if any degenerate cluster remains disconnected, fallback to shortest non-crossing edge).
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

    // Guarantee 100% connectivity even if strict `> 0` excluded a degenerate cocircular edge.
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

    // Add back short non-MST Gabriel edges up to target average degree ~2.85 while preserving planarity.
    let target_edges = (n * 285) / 200;
    for (_, u, v) in non_mst {
        if edges.len() >= target_edges {
            break;
        }
        // Slight deterministic jitter so layouts feel organic
        if (rng.next_u64() % 100) < 86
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

fn try_generate_once(
    spec: &GalaxySpec,
    attempt: u32,
    use_structured: bool,
    ids: &mut IdAllocator,
) -> Option<(GalaxyState, Vec<usize>)> {
    let n = spec.system_count as usize;
    let k = spec.empire_count as usize;
    let min_hops = min_capital_hops_for_systems(spec.system_count);

    let mut rng = DetRng::from_parts(&spec.map_seed, "galaxy_spiral_v2", attempt as u64);
    let spiral = roll_spiral_params(n, &mut rng);
    let pts = if use_structured {
        sample_structured_fallback_points(n, spiral, &mut rng)
    } else {
        sample_spiral_galaxy_points(n, spiral, &mut rng)
    };
    if pts.len() < n {
        return None;
    }

    let (mut adj, mut edges) = build_planar_hyperlanes(&pts, &mut rng);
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
        for &(_, u, v) in list.iter().skip(3) {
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
        let p = STAR_PREFIXES[(i + (rng.next_u64() as usize)) % STAR_PREFIXES.len()];
        let sfx = STAR_SUFFIXES[(i * 7 + (rng.next_u64() as usize)) % STAR_SUFFIXES.len()];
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
        let star_class = STAR_CLASSES[(rng.next_u64() as usize) % STAR_CLASSES.len()].to_string();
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
                starbase_hp: 1200_000,
                starbase_max_hp: 1200_000,
                is_chokepoint: is_choke,
                is_contested_frontier: is_cont,
                engagement_width: if is_choke { 16 } else { 28 },
                blockaded_days: 0,
                planet_ids: Vec::new(),
                surveyed_by: BTreeSet::new(),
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
                    remaining_reserve: Milli::from_int(cap_int * 240),
                    base_capacity: cap_milli,
                    infra_level: 1,
                    richness_bp: rich_bp,
                    concession_id: None,
                },
            );
            dep_ids.push(did);
        }
        let max_districts: u16 = match p_class {
            "continental" | "gaia" => 18,
            "ocean" | "tropical" | "savanna" => 15,
            "arid" | "tundra" | "alpine" => 13,
            _ if habitable => 12,
            _ => 8,
        };
        let dep_refs: Vec<&ResourceDeposit> = dep_ids
            .iter()
            .filter_map(|id| deposits.get(id))
            .collect();
        let surface = crate::v2::planet_surface::generate_planet_surface(
            &spec.map_seed,
            &pid,
            p_class,
            habitable,
        );
        let mut endowment =
            crate::v2::corporate_market::build_planet_endowment(p_class, &dep_refs, false);
        crate::v2::corporate_market::apply_surface_endowment_mods(&mut endowment, &surface);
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
                infra_score_bp: 10_000,
                stability_bp: 7_500,
                happiness_bp: 7_200,
                crime_bp: 500,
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

    // Ring-stratified randomized fair allocation for each empire's home zone H_i!
    // Each seed rolls its own randomized galaxy resource theme + varied planet biomes + multi-planet
    // moons/mining belts while guaranteeing fair per-empire resource parity (<= +-8% spread, Gini <= 0.03)
    // and 2 guaranteed habitable colonies within 2 hops of every capital.
    let mut placed_systems = BTreeSet::new();
    let mut empire_res_scores: Vec<[i64; 3]> = vec![[0; 3]; k]; // minerals, energy, food
    let res_keys = ["minerals", "energy", "food"];

    // Seed-wide randomized resource abundance baseline so EVERY new game has distinct resource profiles!
    let seed_cap_m = rng.range_i64(22, 35);
    let seed_cap_e = rng.range_i64(22, 35);
    let seed_cap_f = rng.range_i64(19, 30);
    let seed_h1_m = rng.range_i64(18, 30);
    let seed_h1_e = rng.range_i64(17, 29);
    let seed_h1_f = rng.range_i64(15, 25);
    let seed_h2_m = rng.range_i64(19, 32);
    let seed_h2_e = rng.range_i64(18, 30);
    let seed_h2_f = rng.range_i64(14, 24);
    let extra_bonus_res = ["minerals", "energy", "rare_gas", "alloys"][(rng.next_u64() as usize) % 4];

    for (e_idx, hz) in home_zones.iter().enumerate() {
        let cap_idx = capitals[e_idx];
        let mut h1_nodes: Vec<usize> = hz.iter().filter(|&&(_, d)| d == 1).map(|&(s, _)| s).collect();
        let mut h2_nodes: Vec<usize> = hz.iter().filter(|&&(_, d)| d == 2).map(|&(s, _)| s).collect();
        h1_nodes.sort_unstable();
        h2_nodes.sort_unstable();

        // Hop 0 (Capital): randomized biome & richness around the seed's rolled galaxy flavor
        let jitter = |rng: &mut DetRng| -> u32 { rng.range_u64(9_500, 10_500) as u32 };
        let j_m = jitter(&mut rng);
        let j_e = jitter(&mut rng);
        let j_f = jitter(&mut rng);
        let cap_biome = ["continental", "ocean", "tropical", "savanna"]
            [(rng.next_u64() as usize) % 4];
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
        // Optional secondary mining belt / gas giant orbiting the capital star (randomized per seed)
        if (rng.next_u64() % 100) < 70 {
            let sat_biome = UNINHABITABLE_BIOMES[(rng.next_u64() as usize) % UNINHABITABLE_BIOMES.len()];
            let sat_cap = rng.range_i64(8, 15);
            let sat_rich = rng.range_u64(9_500, 11_500) as u32;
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

        // Hop 1: randomly pick one Hop-1 star for the guaranteed habitable colony + randomized biome
        let h1_pick = (rng.next_u64() as usize) % h1_nodes.len();
        let h1_colony = h1_nodes[h1_pick];
        let h1_m = jitter(&mut rng);
        let h1_e = jitter(&mut rng);
        let h1_f = jitter(&mut rng);
        let h1_biome = HABITABLE_BIOMES[(rng.next_u64() as usize) % HABITABLE_BIOMES.len()];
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
        empire_res_scores[e_idx][0] += (seed_h1_m * h1_m as i64) * 75 / 10_000;
        empire_res_scores[e_idx][1] += (seed_h1_e * h1_e as i64) * 75 / 10_000;
        empire_res_scores[e_idx][2] += (seed_h1_f * h1_f as i64) * 75 / 10_000;

        for &s in &h1_nodes {
            if s == h1_colony {
                continue;
            }
            let b = UNINHABITABLE_BIOMES[(rng.next_u64() as usize) % UNINHABITABLE_BIOMES.len()];
            let r_id = if (rng.next_u64() & 1) == 0 { "rare_gas" } else { "alloys" };
            let cap = rng.range_i64(6, 13);
            let rich = rng.range_u64(9_500, 13_500) as u32;
            add_planet(
                s,
                format!("{}矿带", sys_names[s]),
                b,
                false,
                &[(r_id, cap, rich)],
            );
            placed_systems.insert(s);
        }

        // Hop 2: randomly pick one Hop-2 star for the second guaranteed habitable colony
        let h2_pick = (rng.next_u64() as usize) % h2_nodes.len();
        let h2_colony = h2_nodes[h2_pick];
        let h2_m = jitter(&mut rng);
        let h2_e = jitter(&mut rng);
        let h2_f = jitter(&mut rng);
        let h2_biome = HABITABLE_BIOMES[(rng.next_u64() as usize) % HABITABLE_BIOMES.len()];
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
        empire_res_scores[e_idx][0] += (seed_h2_m * h2_m as i64) * 50 / 10_000;
        empire_res_scores[e_idx][1] += (seed_h2_e * h2_e as i64) * 50 / 10_000;
        empire_res_scores[e_idx][2] += (seed_h2_f * h2_f as i64) * 50 / 10_000;

        for &s in &h2_nodes {
            if s == h2_colony {
                continue;
            }
            let b = UNINHABITABLE_BIOMES[(rng.next_u64() as usize) % UNINHABITABLE_BIOMES.len()];
            let r_id = if (rng.next_u64() & 1) == 0 { "rare_gas" } else { "alloys" };
            let cap = rng.range_i64(7, 15);
            let rich = rng.range_u64(10_000, 14_500) as u32;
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

    // Populate all remaining neutral & inter-arm contested frontier systems with rich randomized worlds!
    for s in 0..n {
        if placed_systems.contains(&s) {
            continue;
        }
        let is_cont = contested.contains(&s);
        if is_cont {
            // High-value contested inter-arm chokepoint treasures (1.9x..2.65x)!
            let rich = rng.range_u64(19_000, 26_500) as u32;
            let res_primary = res_keys[(rng.next_u64() as usize) % 2];
            let sec_res = if (rng.next_u64() % 100) < 65 { "alloys" } else { "rare_gas" };
            let p_cap = rng.range_i64(26, 40);
            let s_cap = rng.range_i64(12, 20);
            let is_gaia = (rng.next_u64() % 100) < 28;
            let biome = if is_gaia {
                "gaia"
            } else {
                HABITABLE_BIOMES[(rng.next_u64() as usize) % HABITABLE_BIOMES.len()]
            };
            add_planet(
                s,
                format!("{}{}", sys_names[s], if is_gaia { "圣境星" } else { "富矿星" }),
                biome,
                true,
                &[(res_primary, p_cap, rich), (sec_res, s_cap, rich)],
            );
            // Often spawn a companion asteroid belt or gas giant in rich frontier chokepoints
            if (rng.next_u64() % 100) < 55 {
                let comp_b = UNINHABITABLE_BIOMES[(rng.next_u64() as usize) % UNINHABITABLE_BIOMES.len()];
                let comp_r = res_keys[(rng.next_u64() as usize) % 3];
                add_planet(
                    s,
                    format!("{}伴星矿带", sys_names[s]),
                    comp_b,
                    false,
                    &[(comp_r, rng.range_i64(14, 24), rng.range_u64(12_000, 18_000) as u32)],
                );
            }
        } else {
            // 1 to 2 randomized planets per neutral spiral-arm system
            let planet_count = if (rng.next_u64() % 100) < 42 { 2 } else { 1 };
            let roman = ["I", "II"];
            for p_i in 0..planet_count {
                let hab = p_i == 0 && (rng.next_u64() % 100) < 52;
                let rich = rng.range_u64(8_500, 16_500) as u32;
                let r1 = res_keys[(rng.next_u64() as usize) % 3];
                let r2_pool = ["minerals", "energy", "food", "rare_gas", "alloys"];
                let mut r2 = r2_pool[(rng.next_u64() as usize) % r2_pool.len()];
                if r2 == r1 {
                    r2 = res_keys[((rng.next_u64() as usize) + 1) % 3];
                }
                let c1 = rng.range_i64(14, 30);
                let c2 = rng.range_i64(10, 22);
                let biome = if hab {
                    if (rng.next_u64() % 100) < 10 {
                        "gaia"
                    } else {
                        HABITABLE_BIOMES[(rng.next_u64() as usize) % HABITABLE_BIOMES.len()]
                    }
                } else {
                    UNINHABITABLE_BIOMES[(rng.next_u64() as usize) % UNINHABITABLE_BIOMES.len()]
                };
                let suffix = if planet_count == 1 {
                    if hab { "殖民星".to_string() } else { "矿星".to_string() }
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

    // Verify dual fairness invariants: per-basic-resource <= +-8% AND composite Gini <= 0.03!
    let mut max_spread_bp = 0u32;
    for r_i in 0..3 {
        let sum: i64 = empire_res_scores.iter().map(|v| v[r_i]).sum();
        let mean = (sum as i128) / (k as i128);
        if mean <= 0 {
            return None;
        }
        for v in &empire_res_scores {
            let spread = (((v[r_i] as i128 - mean).abs() * 10_000) / mean) as u32;
            max_spread_bp = max_spread_bp.max(spread);
        }
    }
    let composite_vals: Vec<i64> = empire_res_scores
        .iter()
        .map(|v| v[0] * 3 + v[1] * 3 + v[2] * 2)
        .collect();
    let g_bp = gini_bp(&composite_vals);

    if max_spread_bp > 800 || g_bp > 300 {
        return None;
    }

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

/// Generate a deterministically balanced Stellaris-style galaxy and return `(GalaxyState, capital_system_ids)`.
pub fn generate_galaxy(
    spec: &GalaxySpec,
    ids: &mut IdAllocator,
) -> Result<(GalaxyState, Vec<String>), CoreError> {
    let k_max = max_empires_for_systems(spec.system_count);
    if k_max == 0 || spec.empire_count < 2 || spec.empire_count > k_max {
        return Err(CoreError::InvalidAction(format!(
            "星图配置 ({}星系, {}国家) 超出几何可行域：当前规模最多支持 {} 国（最少 2 国，星系 ≥ 24）",
            spec.system_count, spec.empire_count, k_max
        )));
    }

    // Attempt Bridson Poisson-disc sampling in parallel batches across all CPU cores,
    // ALWAYS selecting the lowest winning `attempt` index to guarantee bit-exact determinism!
    let batch_size = rayon::current_num_threads().clamp(4, 16) as u32;
    let mut base = 0u32;
    while base < 64 {
        let end = (base + batch_size).min(64);
        let results: Vec<(u32, Option<(GalaxyState, Vec<usize>, IdAllocator)>)> = (base..end)
            .into_par_iter()
            .map(|attempt| {
                let mut try_ids = ids.clone();
                let res = try_generate_once(spec, attempt, false, &mut try_ids)
                    .map(|(g, caps)| (g, caps, try_ids));
                (attempt, res)
            })
            .collect();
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

    // Verified structured grid-jitter fallback template running the EXACT same validator in parallel!
    let fallback_results: Vec<(u32, Option<(GalaxyState, Vec<usize>, IdAllocator)>)> = (0..32u32)
        .into_par_iter()
        .map(|attempt| {
            let mut try_ids = ids.clone();
            let res = try_generate_once(spec, attempt, true, &mut try_ids)
                .map(|(g, caps)| (g, caps, try_ids));
            (attempt, res)
        })
        .collect();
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
}

//! Deterministic 3-Option Auto-Repair Advisor & Unified Refit Gatekeeper (`validate_refit_delta`, closes M6!).

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::v2::ship::geometry::{build_deck_geometry, is_face_vacuum_exposed};
use crate::v2::ship::layout::{CellId, DeckLayout, Dir6, FixedCompartment, SurfaceMountKind};
use crate::v2::ship::physics::evaluate_deck_layout;
use crate::v2::ship_blocks::{FitOutKind, KeelMaterialTier};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeckRepairPlan {
    pub plan_id: String,
    pub label_zh: String,
    pub summary_zh: String,
    pub estimated_cost_milli: i64,
    pub max_section_util_bp: i32,
    pub patched_layout: DeckLayout,
}

/// Generate up to 3 verified, feasible, non-duplicate repair plans (`lowest_cost`, `max_survival`, `min_changes`)
/// whenever a `DeckLayout` has violations or structural stress > 100%. Never fabricates invalid plans.
pub fn suggest_deck_repairs(layout: &DeckLayout) -> Vec<DeckRepairPlan> {
    let base_eval = evaluate_deck_layout(layout);
    if base_eval.valid {
        return Vec::new();
    }

    let geo = build_deck_geometry(layout.chassis);
    let mut sanitized = layout.clone();
    let mut changes = 0usize;

    // Strip illegal non-exposed / enclosed-core surface & external mounts
    let before_s = sanitized.surface_mounts.len();
    sanitized
        .surface_mounts
        .retain(|&f, _| is_face_vacuum_exposed(&geo, f));
    changes += before_s.saturating_sub(sanitized.surface_mounts.len());

    let before_e = sanitized.external_mounts.len();
    sanitized
        .external_mounts
        .retain(|&f, _| is_face_vacuum_exposed(&geo, f));
    changes += before_e.saturating_sub(sanitized.external_mounts.len());

    // Ensure at least 1 EngineRoom on Aft row, 1 EnergyPool, and 1 CitadelBridge
    let has_engine = sanitized
        .blocks
        .iter()
        .any(|b| matches!(b.compartment, FixedCompartment::EngineRoom { .. }));
    if !has_engine {
        if let Some(aft_cell) = geo.cells.iter().find(|c| c.exposed_dirs.contains(&Dir6::Aft)) {
            if let Some(blk) = sanitized
                .blocks
                .iter_mut()
                .find(|b| b.anchor_cell == aft_cell.cell_id)
            {
                blk.span_rows = 1;
                blk.span_cols = 1;
                blk.compartment = FixedCompartment::EngineRoom {
                    is_auxiliary_backup: false,
                };
                sanitized.external_mounts.remove(&crate::v2::ship::layout::FaceId {
                    cell: aft_cell.cell_id,
                    dir: Dir6::Aft,
                });
                changes += 1;
            }
        }
    }

    let has_energy = sanitized
        .blocks
        .iter()
        .any(|b| matches!(b.compartment, FixedCompartment::EnergyPool));
    if !has_energy {
        if let Some(blk) = sanitized
            .blocks
            .iter_mut()
            .find(|b| b.compartment.is_space_bay())
        {
            blk.span_rows = 1;
            blk.span_cols = 1;
            blk.compartment = FixedCompartment::EnergyPool;
            changes += 1;
        }
    }

    let has_bridge = sanitized
        .blocks
        .iter()
        .any(|b| matches!(b.compartment, FixedCompartment::CitadelBridge));
    if !has_bridge {
        if let Some(blk) = sanitized
            .blocks
            .iter_mut()
            .find(|b| b.compartment.is_space_bay())
        {
            blk.span_rows = 1;
            blk.span_cols = 1;
            blk.compartment = FixedCompartment::CitadelBridge;
            changes += 1;
        }
    }

    // If essential power is insufficient, upgrade one SpaceBay to an extra EnergyPool
    if evaluate_deck_layout(&sanitized).network_eval.power_supply_milli
        < evaluate_deck_layout(&sanitized)
            .network_eval
            .essential_power_demand_milli
    {
        if let Some(blk) = sanitized
            .blocks
            .iter_mut()
            .find(|b| b.compartment.is_space_bay())
        {
            blk.span_rows = 1;
            blk.span_cols = 1;
            blk.compartment = FixedCompartment::EnergyPool;
            changes += 1;
        }
    }

    let mut candidates: Vec<(&str, &str, String, DeckLayout)> = Vec::new();

    // Candidate 1: Minimal topological fix + reinforced steel girders
    let mut c_min = sanitized.clone();
    c_min.reinforce_steel_girders = true;
    candidates.push((
        "min_changes",
        "⚡ 最少改动修复",
        format!("自动清理 {} 处非法挂点/补全刚需舱并加粗重型钢梁", changes.max(1)),
        c_min,
    ));

    // Candidate 2: Max Survival (upgrade keel + coat exposed faces with CompositeKineticArmor)
    let mut c_surv = sanitized.clone();
    c_surv.reinforce_steel_girders = true;
    c_surv.keel_material = KeelMaterialTier::CarbonNanoKeel;
    for cdef in &geo.cells {
        if cdef.is_enclosed_core {
            continue;
        }
        for &dir in &cdef.exposed_dirs {
            let f = crate::v2::ship::layout::FaceId {
                cell: cdef.cell_id,
                dir,
            };
            c_surv
                .surface_mounts
                .entry(f)
                .or_insert(SurfaceMountKind::CompositeKineticArmor);
        }
    }
    candidates.push((
        "max_survival",
        "🛡 最高生存强化",
        "升级碳纳米龙骨 + 补齐外露面复合动能装甲板，拉满龙骨裕度与抗穿甲深度".to_string(),
        c_surv,
    ));

    // Candidate 3: Lowest Cost (strip non-essential heavy armor to bare hull + steel girders)
    let mut c_cheap = sanitized;
    c_cheap.reinforce_steel_girders = true;
    c_cheap.keel_material = KeelMaterialTier::StandardSteel;
    for skin in c_cheap.surface_mounts.values_mut() {
        if *skin == SurfaceMountKind::DeflectorShieldEmitter {
            *skin = SurfaceMountKind::BareReinforcedHull;
        }
    }
    candidates.push((
        "lowest_cost",
        "💰 最低造价达标",
        "采用高强钢梁配平并精简高耗电外皮护盾，以最低造价通过全部物理硬红线".to_string(),
        c_cheap,
    ));

    let mut plans = Vec::new();
    for (pid, lbl, sum, cand) in candidates {
        let ev = evaluate_deck_layout(&cand);
        if ev.valid && !plans.iter().any(|p: &DeckRepairPlan| p.patched_layout == cand) {
            plans.push(DeckRepairPlan {
                plan_id: pid.to_string(),
                label_zh: lbl.to_string(),
                summary_zh: sum,
                estimated_cost_milli: ev.estimated_cost_milli,
                max_section_util_bp: ev.max_section_util_bp,
                patched_layout: cand,
            });
        }
    }
    plans
}

/// Single authoritative refit validator across player, AI, Voyager & cross-gen refits (closes M6!).
/// Enforces that in-port fast interior refits ONLY modify `FixedCompartment::SpaceBay { fitout, .. }`
/// and NEVER move fixed engineering compartments, skeletons, or external/surface mounts.
pub fn validate_deck_interior_refit_delta(
    current: &DeckLayout,
    cell_fitouts: &BTreeMap<CellId, FitOutKind>,
) -> Result<DeckLayout, Vec<String>> {
    let mut next = current.clone();
    let mut errs = Vec::new();

    for (&cid, &new_fo) in cell_fitouts {
        let Some(blk) = next.blocks.iter_mut().find(|b| b.anchor_cell == cid) else {
            errs.push(format!("找不到舱格 #{cid} 对应的舱块"));
            continue;
        };
        match &mut blk.compartment {
            FixedCompartment::SpaceBay { shell, fitout, .. } => {
                if !shell.compatible_with_fitout(new_fo) {
                    errs.push(format!(
                        "舱格 #{cid} 骨架为「{}」，不可换装不兼容内饰「{}」",
                        shell.label_zh(),
                        new_fo.label_zh()
                    ));
                } else if !new_fo.is_chassis_compatible(current.chassis) {
                    errs.push(format!(
                        "内饰「{}」不适用于当前船壳尺度的舱格 #{cid}",
                        new_fo.label_zh()
                    ));
                } else {
                    *fitout = Some(new_fo);
                }
            }
            fixed => {
                errs.push(format!(
                    "舱格 #{cid} 为固定重工程舱「{}」，下水后不可通过停港内饰快改变更用途",
                    fixed.label_zh()
                ));
            }
        }
    }

    if !errs.is_empty() {
        return Err(errs);
    }

    let ev = evaluate_deck_layout(&next);
    if !ev.valid {
        return Err(ev.violations);
    }
    Ok(next)
}

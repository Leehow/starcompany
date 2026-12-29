//! Deterministic 3-Option Auto-Repair Advisor & Unified Refit Gatekeeper (`validate_refit_delta`).
//! Candidate repair plan rules live in `data/v2/shipbuilding/modules_3d_catalog.json` (`repair_advisor_3d`)
//! and `scripts/v2/shipbuilding/multideck_eval.lua::plan_deck_repairs`.

use std::collections::BTreeMap;
use std::sync::Arc;

use sc_v2_data::types::CompiledV2Data;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::v2::ship::geometry::{build_deck_geometry_with_data, is_face_vacuum_exposed};
use crate::v2::ship::layout::{
    CellId, DeckLayout, Dir6, FaceId, FixedCompartment, SurfaceMountKind,
};
use crate::v2::ship::physics::evaluate_deck_layout_with_data;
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

/// Generate up to 3 verified, feasible, non-duplicate repair plans from `multideck_eval.lua::plan_deck_repairs`.
pub fn suggest_deck_repairs_with_data(
    data: &Arc<CompiledV2Data>,
    layout: &DeckLayout,
) -> Vec<DeckRepairPlan> {
    let base_eval = evaluate_deck_layout_with_data(data, layout);
    if base_eval.valid {
        return Vec::new();
    }

    let geo = build_deck_geometry_with_data(data, layout.chassis);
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

    let min_eng = data.hull_topologies.placement_rules.min_engines as usize;
    let min_en = data.hull_topologies.placement_rules.min_energy_pools as usize;
    let min_br = data.hull_topologies.placement_rules.min_bridges as usize;

    while sanitized
        .blocks
        .iter()
        .filter(|b| matches!(b.compartment, FixedCompartment::EngineRoom { .. }))
        .count()
        < min_eng
    {
        let placed = if let Some(aft_cell) = geo.cells.iter().find(|c| {
            c.exposed_dirs.contains(&Dir6::Aft)
                && sanitized
                    .blocks
                    .iter()
                    .any(|b| b.anchor_cell == c.cell_id && !matches!(b.compartment, FixedCompartment::EngineRoom { .. }))
        }) {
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
                sanitized.external_mounts.remove(&FaceId {
                    cell: aft_cell.cell_id,
                    dir: Dir6::Aft,
                });
                changes += 1;
                true
            } else {
                false
            }
        } else {
            false
        };
        if !placed {
            break;
        }
    }

    while sanitized
        .blocks
        .iter()
        .filter(|b| matches!(b.compartment, FixedCompartment::EnergyPool))
        .count()
        < min_en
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
        } else {
            break;
        }
    }

    while sanitized
        .blocks
        .iter()
        .filter(|b| matches!(b.compartment, FixedCompartment::CitadelBridge))
        .count()
        < min_br
    {
        if let Some(blk) = sanitized
            .blocks
            .iter_mut()
            .find(|b| b.compartment.is_space_bay())
        {
            blk.span_rows = 1;
            blk.span_cols = 1;
            blk.compartment = FixedCompartment::CitadelBridge;
            changes += 1;
        } else {
            break;
        }
    }

    let san_eval = evaluate_deck_layout_with_data(data, &sanitized);
    if san_eval.network_eval.power_supply_milli < san_eval.network_eval.essential_power_demand_milli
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

    let lua_plans = crate::v2::policy_host::eval_data_lua_policy(
        data,
        "shipbuilding/multideck_eval.lua",
        "plan_deck_repairs",
        &json!({ "changes_count": changes.max(1) as i64 }),
    )
    .ok();

    let mut plans = Vec::new();
    if let Some(arr) = lua_plans
        .as_ref()
        .and_then(|v| v.get("plans"))
        .and_then(Value::as_array)
    {
        for p in arr {
            let pid = p.get("plan_id").and_then(Value::as_str).unwrap_or("fix");
            let lbl = p.get("label_zh").and_then(Value::as_str).unwrap_or("修复方案");
            let sum = p.get("summary_zh").and_then(Value::as_str).unwrap_or("");
            let mut cand = sanitized.clone();
            if p.get("reinforce_steel_girders")
                .and_then(Value::as_bool)
                .unwrap_or(false)
            {
                cand.reinforce_steel_girders = true;
            }
            if let Some(km_str) = p.get("keel_material").and_then(Value::as_str) {
                if let Some(km) = KeelMaterialTier::from_key(km_str) {
                    cand.keel_material = km;
                }
            }
            if let Some(armor_str) = p.get("coat_exposed_armor").and_then(Value::as_str) {
                if let Some(armor_kind) = SurfaceMountKind::from_key(armor_str) {
                    for cdef in &geo.cells {
                        if cdef.is_enclosed_core {
                            continue;
                        }
                        for &dir in &cdef.exposed_dirs {
                            cand.surface_mounts
                                .entry(FaceId {
                                    cell: cdef.cell_id,
                                    dir,
                                })
                                .or_insert(armor_kind);
                        }
                    }
                }
            }
            if p.get("strip_shields_to_bare")
                .and_then(Value::as_bool)
                .unwrap_or(false)
            {
                for skin in cand.surface_mounts.values_mut() {
                    if *skin == SurfaceMountKind::DeflectorShieldEmitter {
                        *skin = SurfaceMountKind::BareReinforcedHull;
                    }
                }
            }

            let ev = evaluate_deck_layout_with_data(data, &cand);
            if ev.valid && !plans.iter().any(|existing: &DeckRepairPlan| existing.patched_layout == cand) {
                plans.push(DeckRepairPlan {
                    plan_id: pid.to_string(),
                    label_zh: lbl.to_string(),
                    summary_zh: sum.to_string(),
                    estimated_cost_milli: ev.estimated_cost_milli,
                    max_section_util_bp: ev.max_section_util_bp,
                    patched_layout: cand,
                });
            }
        }
    }
    plans
}

pub fn suggest_deck_repairs(layout: &DeckLayout) -> Vec<DeckRepairPlan> {
    suggest_deck_repairs_with_data(&CompiledV2Data::official_base(), layout)
}

/// Single authoritative refit validator across player, AI, Voyager & cross-gen refits.
pub fn validate_deck_interior_refit_delta_with_data(
    data: &Arc<CompiledV2Data>,
    current: &DeckLayout,
    cell_fitouts: &BTreeMap<CellId, FitOutKind>,
) -> Result<DeckLayout, Vec<String>> {
    evaluate_interior_refit(data, current, cell_fitouts).map(|(layout, _)| layout)
}

pub(crate) fn evaluate_interior_refit(
    data: &Arc<CompiledV2Data>,
    current: &DeckLayout,
    cell_fitouts: &BTreeMap<CellId, FitOutKind>,
) -> Result<(DeckLayout, super::DeckEvaluation), Vec<String>> {
    let mut next = current.clone();
    let mut errs = Vec::new();

    for (&cid, &new_fo) in cell_fitouts {
        let Some(blk) = next.blocks.iter_mut().find(|b| b.anchor_cell == cid) else {
            errs.push(format!("找不到舱格 #{cid} 对应的舱块"));
            continue;
        };
        match &mut blk.compartment {
            FixedCompartment::SpaceBay { shell, fitout, .. } => {
                if !shell.compatible_with_fitout_with_data(data, new_fo) {
                    errs.push(format!(
                        "舱格 #{cid} 骨架为「{}」，不可换装不兼容内饰「{}」",
                        shell.label_zh_with_data(data),
                        new_fo.label_zh_with_data(data)
                    ));
                } else if !new_fo.is_chassis_compatible_with_data(data, current.chassis) {
                    errs.push(format!(
                        "内饰「{}」不适用于当前船壳尺度的舱格 #{cid}",
                        new_fo.label_zh_with_data(data)
                    ));
                } else {
                    *fitout = Some(new_fo);
                }
            }
            fixed => {
                errs.push(format!(
                    "舱格 #{cid} 为固定重工程舱「{}」，下水后不可通过停港内饰快改变更用途",
                    fixed.label_zh_with_data(data)
                ));
            }
        }
    }

    if !errs.is_empty() {
        return Err(errs);
    }

    let ev = evaluate_deck_layout_with_data(data, &next);
    if !ev.valid {
        return Err(ev.violations);
    }
    Ok((next, ev))
}

pub fn validate_deck_interior_refit_delta(
    current: &DeckLayout,
    cell_fitouts: &BTreeMap<CellId, FitOutKind>,
) -> Result<DeckLayout, Vec<String>> {
    validate_deck_interior_refit_delta_with_data(
        &CompiledV2Data::official_base(),
        current,
        cell_fitouts,
    )
}

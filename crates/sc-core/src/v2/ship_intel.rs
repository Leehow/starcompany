//! Ship Interior Structure Intelligence & Fog-of-War (`06_final_design.md §5.1`).
//!
//! Strict Invariants:
//! - Separates persistent historical structure knowledge (`known_layout_mask: u64`) from live
//!   tactical vision (`visible_now_mask: u64`). Peacetime leaks & spies reveal architecture only,
//!   NEVER live enemy troop telepathy.
//! - Peacetime civilian exposure expands strictly 1-hop along whitelisted corridors (never recursive).
//! - Refitting `SpaceBay` interiors increments `fitout_rev`, turning rival `SpaceBay` intel into
//!   `stale_intel` (wartime refit deception!).
//! - Espionage (`infiltrate_ship_intel`) uses a persistent per-polity deterministic sequence counter
//!   (anti-save-scum), blueprint-family cooldown (`180d`), and 100% SFC-conserved `Polity -> Households` fee.
//! - Zero `HashMap`/`HashSet`, zero floats, sparse storage (zero masks omitted).

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::hooks::CoreError;
use crate::milli::Milli;
use crate::v2::ship::boarding_graph::{BoardingGraph};
use crate::v2::types::{AccountId, BlueprintId, DetRng, OwnerId, PolityId, ShipId, WorldV2};

/// Per-ship rival intel delta (tracks fitout revision for refit deception!).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ShipIntelDeltaRecord {
    pub fitout_rev: u32,
    pub known_mask: u64,
    pub stale_spacebay_mask: u64,
}

/// Sparse galaxy-wide ship interior intelligence ledger (stored in `GovernanceBook`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ShipInteriorIntelBook {
    /// Public civilian-accessible bays + 1-hop whitelisted corridor leaked during peacetime commercial ops.
    #[serde(default)]
    pub public_civilian_masks: BTreeMap<ShipId, u64>,
    /// Shared blueprint-class structural intel (`(viewer_polity, blueprint_id)` -> fixed skeleton/engineering cell mask).
    #[serde(default, with = "crate::v2::types::map_as_vec")]
    pub class_intel: BTreeMap<(PolityId, BlueprintId), u64>,
    /// Single-ship extra discoveries & refit staleness tracking (`(viewer_polity, ship_id)`).
    #[serde(default, with = "crate::v2::types::map_as_vec")]
    pub ship_deltas: BTreeMap<(PolityId, ShipId), ShipIntelDeltaRecord>,
    /// Current per-ship `SpaceBay` interior fitout revision counter (incremented on every port refit).
    #[serde(default)]
    pub ship_fitout_rev: BTreeMap<ShipId, u32>,
    /// Persistent monotonic espionage operation sequence per polity (prevents save-scum rerolling).
    #[serde(default)]
    pub espionage_seq_by_polity: BTreeMap<PolityId, u64>,
    /// Cooldown expiry day grouped by `(actor_polity, target_blueprint_family)` (`180d` prevents sister-ship spam).
    #[serde(default, with = "crate::v2::types::map_as_vec")]
    pub espionage_cooldown_until_day: BTreeMap<(PolityId, String), u64>,
}

/// Fog-of-war classification for a single cell when viewed by `viewer_polity`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CellIntelFogState {
    Revealed,
    StaleIntel,
    FogUnknown,
}

impl CellIntelFogState {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Revealed => "revealed",
            Self::StaleIntel => "stale_intel",
            Self::FogUnknown => "fog_unknown",
        }
    }
}

/// Refresh peacetime civilian-accessible public exposure for `ship_id`.
/// Called when a ship enters `PortCommercialLease` / `ArmedMerchantCharter` or visits a foreign port.
pub fn refresh_public_civilian_exposure(world: &mut WorldV2, ship_id: &str) {
    let rules_data = world.data_arc();
    let Some(rt) = world.assets.ship_deck_states.get(ship_id) else {
        return;
    };
    let graph = crate::v2::ship::build_boarding_graph_from_deck_layout_with_data(&rules_data, &rt.layout);
    let exposed_mask = graph.civilian_public_intel_mask();
    if exposed_mask != 0 {
        world
            .governance
            .ship_intel
            .public_civilian_masks
            .entry(ship_id.to_string())
            .and_modify(|m| *m |= exposed_mask)
            .or_insert(exposed_mask);
    }
}

/// Mark all rival intel on a ship's `SpaceBay` cells as `stale_intel` whenever its interior is refitted at port!
/// Fixed engineering rooms (`CitadelBridge`, `EngineRoom`, `EnergyPool`, `OrdnanceMagazine`) remain accurate.
pub fn on_ship_interior_refitted(world: &mut WorldV2, ship_id: &str) {
    let rules_data = world.data_arc();
    let spacebay_mask = world
        .assets
        .ship_deck_states
        .get(ship_id)
        .map(|rt| crate::v2::ship::build_boarding_graph_from_deck_layout_with_data(&rules_data, &rt.layout).space_bay_mask)
        .unwrap_or(0);
    let next_rev = world
        .governance
        .ship_intel
        .ship_fitout_rev
        .entry(ship_id.to_string())
        .and_modify(|r| *r = r.saturating_add(1))
        .or_insert(1);
    let rev = *next_rev;

    // Clear stale public civilian exposure for refitted SpaceBays (only re-leaks if leased publicly again!)
    if let Some(pub_m) = world
        .governance
        .ship_intel
        .public_civilian_masks
        .get_mut(ship_id)
    {
        *pub_m &= !spacebay_mask;
        if *pub_m == 0 {
            world
                .governance
                .ship_intel
                .public_civilian_masks
                .remove(ship_id);
        }
    }

    for ((_, sid), delta) in &mut world.governance.ship_intel.ship_deltas {
        if sid == ship_id && delta.fitout_rev < rev {
            delta.stale_spacebay_mask |= delta.known_mask & spacebay_mask;
            delta.known_mask &= !spacebay_mask;
            delta.fitout_rev = rev;
        }
    }
}

/// Record live combat/boarding cell discoveries for `viewer_polity` on `ship_id`.
/// Fixed engineering rooms also propagate to `ClassIntel` for sister ships sharing the exact `blueprint_id`.
pub fn record_combat_cell_discovery(
    world: &mut WorldV2,
    viewer_polity: &str,
    ship_id: &str,
    discovered_mask: u64,
) {
    let rules_data = world.data_arc();
    if discovered_mask == 0 {
        return;
    }
    let Some(ship) = world.assets.ships.get(ship_id) else {
        return;
    };
    let bp_id = ship.blueprint_id.clone();
    let (fixed_mask, allows_class_intel) = world
        .assets
        .ship_deck_states
        .get(ship_id)
        .map(|rt| {
            let g = crate::v2::ship::build_boarding_graph_from_deck_layout_with_data(&rules_data, &rt.layout);
            (
                g.valid_cells_mask & !g.space_bay_mask,
                g.architecture_style.allows_class_intel_with_data(&rules_data),
            )
        })
        .unwrap_or((0, true));
    let cur_rev = world
        .governance
        .ship_intel
        .ship_fitout_rev
        .get(ship_id)
        .copied()
        .unwrap_or(0);

    let delta = world
        .governance
        .ship_intel
        .ship_deltas
        .entry((viewer_polity.to_string(), ship_id.to_string()))
        .or_insert_with(|| ShipIntelDeltaRecord {
            fitout_rev: cur_rev,
            known_mask: 0,
            stale_spacebay_mask: 0,
        });
    delta.known_mask |= discovered_mask;
    delta.stale_spacebay_mask &= !discovered_mask;
    delta.fitout_rev = cur_rev;

    let fixed_hits = discovered_mask & fixed_mask;
    // Per-hull randomized/organic ships (`IronfangScrap` & `VoidOrganism`) NEVER share `class_intel` (closes Codex B8!).
    if fixed_hits != 0 && allows_class_intel {
        world
            .governance
            .ship_intel
            .class_intel
            .entry((viewer_polity.to_string(), bp_id))
            .and_modify(|m| *m |= fixed_hits)
            .or_insert(fixed_hits);
    }
}

/// Resolve `(known_layout_mask, stale_mask)` for `viewer_polity` inspecting `ship_id`.
/// The ship's own polity always sees 100% of `valid_cells_mask` (`stale = 0`).
/// Rivals see ONLY `public_civilian_masks | class_intel | ship_deltas` (strict `vtruth` isolation!).
pub fn visible_structure_masks(
    world: &WorldV2,
    viewer_polity: &str,
    ship_id: &str,
    graph: &BoardingGraph,
) -> (u64, u64) {
    let Some(ship) = world.assets.ships.get(ship_id) else {
        return (0, 0);
    };
    let is_owner = match &ship.owner {
        OwnerId::Polity(pid) => pid == viewer_polity,
        OwnerId::NobleHouse(hid) => world
            .governance
            .houses
            .get(hid)
            .is_some_and(|h| h.polity_id == viewer_polity),
        OwnerId::Corp(cid) => world
            .corps
            .get(cid)
            .is_some_and(|c| c.host_polity_id == viewer_polity),
        _ => false,
    };
    if is_owner {
        return (graph.valid_cells_mask, 0);
    }

    let book = &world.governance.ship_intel;
    let pub_m = book.public_civilian_masks.get(ship_id).copied().unwrap_or(0);
    // Disable BOTH read AND write of `class_intel` for per-hull unique alien/bio hulls (closes Codex B8!).
    let class_m = if graph.architecture_style.allows_class_intel_with_data(world.data()) {
        book.class_intel
            .get(&(viewer_polity.to_string(), ship.blueprint_id.clone()))
            .copied()
            .unwrap_or(0)
            & !graph.space_bay_mask
    } else {
        0
    };
    let (delta_m, stale_m) = book
        .ship_deltas
        .get(&(viewer_polity.to_string(), ship_id.to_string()))
        .map(|d| (d.known_mask, d.stale_spacebay_mask))
        .unwrap_or((0, 0));

    let known = (pub_m | class_m | delta_m) & graph.valid_cells_mask;
    let stale = (stale_m & !known) & graph.valid_cells_mask;
    (known, stale)
}

/// Authoritative espionage action `SeatCommand::InfiltrateShipIntel`:
/// Debits SFC-conserved fee (`Polity -> Households`), checks blueprint-family `180d` cooldown,
/// and deterministically reveals `2–4` unrevealed internal structural cells on `target_ship_id`.
pub fn infiltrate_ship_intel(
    world: &mut WorldV2,
    actor_polity: &str,
    target_ship_id: &str,
    deep_core_probe: bool,
) -> Result<String, CoreError> {
    let rules_data = world.data_arc();
    let (target_name, bp_id, owner_polity_opt) = {
        let ship = world
            .assets
            .ships
            .get(target_ship_id)
            .ok_or_else(|| CoreError::InvalidAction(format!("找不到目标舰船: {target_ship_id}")))?;
        let owner_pol = match &ship.owner {
            OwnerId::Polity(p) => Some(p.clone()),
            OwnerId::NobleHouse(h) => world
                .governance
                .houses
                .get(h)
                .map(|ho| ho.polity_id.clone()),
            _ => None,
        };
        if owner_pol.as_deref() == Some(actor_polity) {
            return Err(CoreError::InvalidAction(
                "无需对本国舰船发动间谍渗透，本国已掌握全部内部结构图".into(),
            ));
        }
        (ship.name.clone(), ship.blueprint_id.clone(), owner_pol)
    };

    let Some(rt) = world.assets.ship_deck_states.get(target_ship_id).cloned() else {
        return Err(CoreError::InvalidAction(
            "目标舰船尚未装配三维多甲板结构，无法进行舱室蓝图渗透".into(),
        ));
    };
    let graph = crate::v2::ship::build_boarding_graph_from_deck_layout_with_data(&rules_data, &rt.layout);
    let (known_before, _) = visible_structure_masks(world, actor_polity, target_ship_id, &graph);
    let unknown_mask = graph.valid_cells_mask & !known_before;
    if unknown_mask == 0 {
        return Err(CoreError::InvalidAction(format!(
            "已掌握「{target_name}」全部 {} 个舱室的完整结构情报，无需重复渗透",
            graph.cell_count
        )));
    }

    let family_key = format!(
        "{}:{}",
        owner_polity_opt.as_deref().unwrap_or("unknown"),
        bp_id
    );
    let cd_key = (actor_polity.to_string(), family_key);
    let cd_until = world
        .governance
        .ship_intel
        .espionage_cooldown_until_day
        .get(&cd_key)
        .copied()
        .unwrap_or(0);
    if world.clock.day < cd_until {
        return Err(CoreError::InvalidAction(format!(
            "对该型舰蓝图家族的间谍网尚在潜伏冷却中（还剩 {} 日）",
            cd_until - world.clock.day
        )));
    }

    let esp_out = crate::v2::policy_host::eval_world_lua_policy(
        world,
        "combat/combat_rules.lua",
        "evaluate_espionage_probe",
        &serde_json::json!({
            "deep_core_focus": deep_core_probe,
        }),
    )?;
    let fee_milli = esp_out
        .get("fee_milli")
        .and_then(serde_json::Value::as_i64)
        .unwrap_or(if deep_core_probe { 520_000 } else { 280_000 })
        .max(0);
    let want = esp_out
        .get("max_reveal_cells")
        .and_then(serde_json::Value::as_u64)
        .unwrap_or(if deep_core_probe { 4 } else { 3 })
        .max(1) as usize;
    let cooldown_days = esp_out
        .get("cooldown_days")
        .and_then(serde_json::Value::as_u64)
        .unwrap_or(180);

    let fee = Milli(fee_milli);
    let pol_acc = AccountId::Polity(actor_polity.to_string());
    if world.ledger.balance(&pol_acc) < fee {
        return Err(CoreError::InvalidAction(format!(
            "国库余额不足（舰船结构间谍渗透需 {} Cr）",
            fee.raw() / 1_000
        )));
    }
    world.ledger.transfer(
        pol_acc,
        AccountId::Households(actor_polity.to_string()),
        fee,
        format!("舰船内构间谍渗透经费 ({target_name})"),
        None,
    )?;
    if let Some(p) = world.polities.get_mut(actor_polity) {
        p.last_monthly_expense += fee;
    }

    let seq = world
        .governance
        .ship_intel
        .espionage_seq_by_polity
        .entry(actor_polity.to_string())
        .and_modify(|s| *s = s.saturating_add(1))
        .or_insert(1);
    let seed_str = format!("spy:{actor_polity}:{target_ship_id}:{}", *seq);
    let mut rng = DetRng::from_parts(&seed_str, "ship_intel", *seq);

    // Build deterministic candidate list: deep_core_probe prioritizes core/engineering cells first!
    let priority_mask = if deep_core_probe {
        (graph.citadel_mask
            | graph.engine_mask
            | graph.energy_pool_mask
            | graph.magazine_mask
            | graph.barracks_mask)
            & unknown_mask
    } else {
        unknown_mask
    };
    let mut primary_cells = BoardingGraph::mask_to_cells(priority_mask);
    let mut secondary_cells = BoardingGraph::mask_to_cells(unknown_mask & !priority_mask);
    let mut revealed_mask = 0u64;
    let mut revealed_count = 0usize;

    while revealed_count < want && (!primary_cells.is_empty() || !secondary_cells.is_empty()) {
        let pool = if !primary_cells.is_empty() {
            &mut primary_cells
        } else {
            &mut secondary_cells
        };
        let pick_idx = (rng.next_u64() as usize) % pool.len();
        let cid = pool.remove(pick_idx);
        revealed_mask |= BoardingGraph::cell_bit(cid);
        revealed_count += 1;
    }

    record_combat_cell_discovery(world, actor_polity, target_ship_id, revealed_mask);
    world
        .governance
        .ship_intel
        .espionage_cooldown_until_day
        .insert(cd_key, world.clock.day + cooldown_days);

    let (known_after, _) = visible_structure_masks(world, actor_polity, target_ship_id, &graph);
    let cov_pct = (known_after.count_ones() * 100) / (graph.cell_count.max(1) as u32);
    Ok(format!(
        "间谍渗透成功：揭露「{target_name}」{revealed_count} 个关键内部舱室（总结构情报覆盖率 {cov_pct}%，同型蓝图 {cooldown_days} 日冷却）"
    ))
}

/// Prune intel delta records for a removed ship (called from `force_transfer::finalize_ship_removal`).
pub fn cleanup_ship_intel_on_removal(world: &mut WorldV2, ship_id: &str) {
    world
        .governance
        .ship_intel
        .public_civilian_masks
        .remove(ship_id);
    world.governance.ship_intel.ship_fitout_rev.remove(ship_id);
    world
        .governance
        .ship_intel
        .ship_deltas
        .retain(|(_, sid), _| sid != ship_id);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::v2::engine::new_world_v2;
    use crate::v2::policy_host::{PolicyHost, V2LuaPolicyHost};
    use crate::v2::types::{GalaxySpec, V2RulesConfig};
    use std::sync::Arc;

    #[test]
    fn ship_espionage_hot_reload_override_changes_fee_and_cooldown() {
        let mut w = new_world_v2(
            "ship_spy_override".into(),
            &GalaxySpec {
                map_seed: "ship_spy_seed".into(),
                system_count: 32,
                empire_count: 2,
                use_static_test_map: false,
            },
            "皇室".into(),
            "巨企".into(),
            false,
            false,
            V2RulesConfig::default(),
        )
        .unwrap();
        let pid = w.player_polity_id.clone();
        let rival_ship = w
            .assets
            .ships
            .values()
            .find(|s| s.owner != OwnerId::Polity(pid.clone()))
            .unwrap()
            .id
            .clone();

        let mut custom = (*sc_v2_data::types::CompiledV2Data::official_base()).clone();
        custom.bundle_hash = format!("{}-spy-override", custom.bundle_hash);
        *custom
            .merged_json_root
            .pointer_mut("/combat/intel_and_mobilization/ship_espionage/standard_fee_milli")
            .unwrap() = serde_json::json!(111_000);
        *custom
            .merged_json_root
            .pointer_mut("/combat/intel_and_mobilization/ship_espionage/cooldown_days")
            .unwrap() = serde_json::json!(45);
        let custom_arc = Arc::new(custom);
        let host = V2LuaPolicyHost::compile_and_bake(custom_arc.clone()).unwrap();
        w.bundle_hash = custom_arc.bundle_hash.clone();
        w.bind_runtime(custom_arc, host.luts());

        let bal_before = w.ledger.balance(&AccountId::Polity(pid.clone()));
        let msg = infiltrate_ship_intel(&mut w, &pid, &rival_ship, false).unwrap();
        let bal_after = w.ledger.balance(&AccountId::Polity(pid));
        assert_eq!(bal_before.raw() - bal_after.raw(), 111_000);
        assert!(msg.contains("45 日冷却"));
    }
}

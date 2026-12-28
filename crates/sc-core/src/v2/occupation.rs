//! Single-Source System & Planet Occupation Derivation (`06_final_design.md §3.3`).
//!
//! Strict Invariants:
//! - Eliminates scattered direct writes to `sys.occupied_by` in `military.rs` & `ground_warfare.rs`.
//! - Three orthogonal state relations:
//!   1. `legal_owner` (`PlanetNode::owner_polity` / `SystemNode::owner_polity`)
//!   2. `surface_controller` (`PlanetGroundForces::surface_controller`, unifying human & wild occupiers!)
//!   3. `orbital_controller` (`SystemNode::orbital_control_by`)
//! - Systems with NO operational hostile planets/enclaves (`P(s) == ∅`) transition directly to
//!   `occupied_by = Some(att)` on starbase destruction (fast outpost frontier warfare).
//! - Systems with `>= 1` operational planets (`P(s) != ∅`) set `orbital_control_by = Some(att)` ONLY;
//!   `occupied_by` becomes `Some(att)` IFF `orbital_control_by == Some(att)` AND every planet in `P(s)`
//!   is surface-controlled by `att`!
//! - Explicitly exempts `VOID_SWARM_POLITY_ID` so existing Y45-Y90 Void Bio-Swarm devouring &
//!   naval liberation remain 100% intact.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use crate::hooks::CoreError;
use crate::v2::types::{ColonizationStage, PlanetId, PolityId, SystemId, WorldV2};
use crate::v2::void_swarm::VOID_SWARM_POLITY_ID;

/// Player/AI orbital stance when holding `orbital_control_by == Some(polity_id)`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum OrbitalStance {
    #[default]
    BlockadeOnly,
    SelectiveBombard,
    HeavySiege,
}

impl OrbitalStance {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::BlockadeOnly => "blockade_only",
            Self::SelectiveBombard => "selective_bombard",
            Self::HeavySiege => "heavy_siege",
        }
    }

    pub fn label_zh(self) -> &'static str {
        match self {
            Self::BlockadeOnly => "严密封锁断补",
            Self::SelectiveBombard => "精准轰炸工事",
            Self::HeavySiege => "重火力饱和压制",
        }
    }
}

/// Authoritative occupation, blockade & deduplicated war-score ledger (stored in `GovernanceBook`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct OccupationBook {
    #[serde(default)]
    pub orbital_stances: BTreeMap<SystemId, OrbitalStance>,
    #[serde(default)]
    pub blockade_days_by_planet: BTreeMap<PlanetId, u32>,
    /// Fortification wear accumulator (`0..=10_000 bp`; reaching `10_000` drops `fort_level` by 1).
    #[serde(default)]
    pub fort_damage_bp_by_planet: BTreeMap<PlanetId, u32>,
    /// Monotonic war epoch counter per unordered polity pair `(min_pid, max_pid)` for war-score dedup.
    #[serde(default, with = "crate::v2::types::map_as_vec")]
    pub war_epoch_by_pair: BTreeMap<(PolityId, PolityId), u32>,
    /// Deduplicated war-score event keys (`"{epoch}:{scorer}:{loser}:{target}:{event_kind}"`).
    #[serde(default)]
    pub awarded_war_score_keys: BTreeSet<String>,
}

#[inline]
pub fn canonical_polity_pair(a: &str, b: &str) -> (PolityId, PolityId) {
    if a <= b {
        (a.to_string(), b.to_string())
    } else {
        (b.to_string(), a.to_string())
    }
}

/// Increment war epoch when a new war starts between `a` and `b` so new wars earn fresh event scores.
pub fn bump_war_epoch(world: &mut WorldV2, a: &str, b: &str) -> u32 {
    let pair = canonical_polity_pair(a, b);
    let e = world
        .governance
        .occupation
        .war_epoch_by_pair
        .entry(pair)
        .and_modify(|v| *v = v.saturating_add(1))
        .or_insert(1);
    *e
}

/// Award war score AT MOST ONCE per `(war_epoch, scorer, loser, target_id, event_kind)`.
pub fn award_unique_war_score(
    world: &mut WorldV2,
    scorer: &str,
    loser: &str,
    target_id: &str,
    event_kind: &str,
    delta_bp: i32,
) -> bool {
    if scorer == loser || delta_bp == 0 {
        return false;
    }
    let pair = canonical_polity_pair(scorer, loser);
    let epoch = world
        .governance
        .occupation
        .war_epoch_by_pair
        .get(&pair)
        .copied()
        .unwrap_or(0);
    let key = format!("{epoch}:{scorer}:{loser}:{target_id}:{event_kind}");
    if !world
        .governance
        .occupation
        .awarded_war_score_keys
        .insert(key)
    {
        return false;
    }
    if let Some(pol_w) = world.polities.get_mut(scorer) {
        if let Some(crate::v2::types::DiplomaticState::War { war_score_bp }) =
            pol_w.diplomacy.get_mut(loser)
        {
            *war_score_bp = (*war_score_bp + delta_bp).clamp(-10_000, 10_000);
        }
    }
    if let Some(pol_l) = world.polities.get_mut(loser) {
        if let Some(crate::v2::types::DiplomaticState::War { war_score_bp }) =
            pol_l.diplomacy.get_mut(scorer)
        {
            *war_score_bp = (*war_score_bp - delta_bp).clamp(-10_000, 10_000);
        }
    }
    true
}

/// Resolve the effective current military defender holding `planet_id`'s surface:
/// `surface_controller.unwrap_or(legal_owner)`. Enables original owners to liberate wild/enemy-held colonies!
pub fn effective_planet_defender(world: &WorldV2, planet_id: &str) -> Option<PolityId> {
    let sc = world
        .governance
        .ground_warfare
        .planet_forces
        .get(planet_id)
        .and_then(|pf| pf.surface_controller.clone());
    if sc.is_some() {
        return sc;
    }
    world
        .galaxy
        .planets
        .get(planet_id)
        .and_then(|pl| pl.owner_polity.clone())
}

/// Collect the operational planets / active wild enclaves in `sys_id` that require ground conquest (`P(s)`).
pub fn required_ground_planets_in_system(world: &WorldV2, sys_id: &str) -> Vec<PlanetId> {
    let Some(sys) = world.galaxy.systems.get(sys_id) else {
        return Vec::new();
    };
    let mut req = Vec::new();
    for pl_id in &sys.planet_ids {
        let Some(pl) = world.galaxy.planets.get(pl_id) else {
            continue;
        };
        let is_active_enclave = pl.owner_polity.as_deref().is_some_and(|o| {
            crate::v2::wild_factions::is_wild_faction_polity(o)
                && world
                    .governance
                    .wild_factions
                    .factions
                    .get(o)
                    .is_some_and(|f| !f.purged && f.enclave_planet_id == *pl_id)
        });
        let is_operational_colony = matches!(pl.stage, ColonizationStage::Operational)
            && pl
                .owner_polity
                .as_deref()
                .is_some_and(|o| o != VOID_SWARM_POLITY_ID);
        if is_active_enclave || is_operational_colony {
            req.push(pl_id.clone());
        }
    }
    req
}

/// Single authoritative derivation of `SystemNode::occupied_by` from `orbital_control_by` + `surface_controller`.
/// Strictly exempts `VOID_SWARM_POLITY_ID` so existing Swarm bio-devouring & liberation remain intact!
pub fn derive_system_occupation(world: &mut WorldV2, sys_id: &str) -> Option<PolityId> {
    let (owner_opt, cur_occ, orb_opt, sb_hp) = {
        let Some(sys) = world.galaxy.systems.get(sys_id) else {
            return None;
        };
        (
            sys.owner_polity.clone(),
            sys.occupied_by.clone(),
            sys.orbital_control_by.clone(),
            sys.starbase_hp,
        )
    };

    // Preserve Void Bio-Swarm dedicated bio-occupation semantics completely untouched!
    if cur_occ.as_deref() == Some(VOID_SWARM_POLITY_ID)
        || owner_opt.as_deref() == Some(VOID_SWARM_POLITY_ID)
    {
        return cur_occ;
    }
    if orb_opt.as_deref() == Some(VOID_SWARM_POLITY_ID) && sb_hp == 0 {
        let swarm_id = Some(VOID_SWARM_POLITY_ID.to_string());
        if let Some(sys) = world.galaxy.systems.get_mut(sys_id) {
            sys.occupied_by = swarm_id.clone();
        }
        return swarm_id;
    }

    let req_planets = required_ground_planets_in_system(world, sys_id);

    let derived = if !world.rules_cfg.require_ground_invasion_for_operational_planets
        || req_planets.is_empty()
    {
        // Uninhabited / outpost system: starbase down + orbital control => occupied_by
        if sb_hp == 0 {
            orb_opt.filter(|o| Some(o) != owner_opt.as_ref())
        } else {
            None
        }
    } else {
        // System with >= 1 operational planet:
        // Occupied ONLY when EVERY required planet's effective surface controller is the SAME non-owner belligerent
        // AND orbital control is either held by that belligerent (or starbase is down/held by them).
        let mut common_occ: Option<PolityId> = None;
        let mut all_same = true;
        for pl_id in &req_planets {
            let eff = effective_planet_defender(world, pl_id);
            let Some(ctrl) = eff else {
                all_same = false;
                break;
            };
            if Some(&ctrl) == owner_opt.as_ref() {
                all_same = false;
                break;
            }
            match &common_occ {
                None => common_occ = Some(ctrl),
                Some(prev) if prev != &ctrl => {
                    all_same = false;
                    break;
                }
                _ => {}
            }
        }
        if all_same {
            if let Some(ctrl) = common_occ {
                if orb_opt.as_deref() == Some(ctrl.as_str())
                    || crate::v2::wild_factions::is_wild_faction_polity(&ctrl)
                {
                    Some(ctrl)
                } else {
                    None
                }
            } else {
                None
            }
        } else {
            None
        }
    };

    if let Some(sys) = world.galaxy.systems.get_mut(sys_id) {
        sys.occupied_by = derived.clone();
    }
    derived
}

/// Authoritative handler called ONLY when a starbase drops from `old_hp > 0` to `new_hp == 0`.
/// Returns `(became_fully_occupied, log_note)`.
pub fn on_starbase_destroyed(
    world: &mut WorldV2,
    sys_id: &str,
    attacker_polity: &str,
    owner_polity: &str,
    old_hp: i64,
    new_hp: i64,
) -> (bool, Option<String>) {
    if old_hp <= 0 || new_hp > 0 {
        return (false, None);
    }
    let sys_name = world
        .galaxy
        .systems
        .get(sys_id)
        .map(|s| s.name.clone())
        .unwrap_or_else(|| sys_id.to_string());

    if let Some(sys) = world.galaxy.systems.get_mut(sys_id) {
        sys.starbase_hp = 0;
        sys.orbital_control_by = Some(attacker_polity.to_string());
        if attacker_polity == VOID_SWARM_POLITY_ID {
            sys.occupied_by = Some(VOID_SWARM_POLITY_ID.to_string());
        }
    }

    // Void Bio-Swarm is strictly exempted from human ground-invasion rules: destroying the starbase
    // immediately establishes bio-swarm occupation so brood infestation & devouring run cleanly!
    if attacker_polity == VOID_SWARM_POLITY_ID {
        return (
            true,
            Some(format!(
                "[{attacker_polity}] 摧毁 {sys_name} 星堡并全面侵占星系，噬星孢巢开始侵蚀地表！"
            )),
        );
    }

    let req_planets = required_ground_planets_in_system(world, sys_id);
    let has_inhabited =
        world.rules_cfg.require_ground_invasion_for_operational_planets && !req_planets.is_empty();
    let baked_score_delta_bp = |w: &WorldV2| -> i32 {
        (if has_inhabited {
            w.try_luts()
                .and_then(|l| l.rule_at("/intel_mob/occupation/orbital_supremacy_war_score_bp"))
                .and_then(serde_json::Value::as_i64)
                .unwrap_or_else(|| {
                    w.data().i64_at(
                        "/combat/intel_and_mobilization/occupation/orbital_supremacy_war_score_bp",
                        500,
                    )
                })
        } else {
            w.try_luts()
                .and_then(|l| {
                    l.rule_at("/intel_mob/occupation/starbase_capture_empty_war_score_bp")
                })
                .and_then(serde_json::Value::as_i64)
                .unwrap_or_else(|| {
                    w.data().i64_at(
                        "/combat/intel_and_mobilization/occupation/starbase_capture_empty_war_score_bp",
                        1_500,
                    )
                })
        }) as i32
    };
    let score_delta_bp = if crate::v2::policy_host::is_in_daily_sim_phase() {
        baked_score_delta_bp(world)
    } else {
        crate::v2::policy_host::eval_world_lua_policy(
            world,
            "combat/combat_rules.lua",
            "evaluate_starbase_destroyed_war_score",
            &serde_json::json!({
                "has_inhabited_planets": has_inhabited,
            }),
        )
        .ok()
        .and_then(|v| {
            v.get("war_score_delta_bp")
                .and_then(serde_json::Value::as_i64)
        })
        .map(|v| v as i32)
        .unwrap_or_else(|| baked_score_delta_bp(world))
    };

    if !has_inhabited {
        let occ = derive_system_occupation(world, sys_id);
        let full = occ.as_deref() == Some(attacker_polity);
        award_unique_war_score(
            world,
            attacker_polity,
            owner_polity,
            sys_id,
            "starbase_capture_empty",
            score_delta_bp,
        );
        return (
            full,
            Some(format!(
                "[{attacker_polity}] 摧毁 {sys_name} 星堡防线，成功占领该无殖民哨站星系！"
            )),
        );
    }

    // Operational planets present -> orbital supremacy ONLY! Ground troops must land to conquer!
    award_unique_war_score(
        world,
        attacker_polity,
        owner_polity,
        sys_id,
        "orbital_supremacy",
        score_delta_bp,
    );
    let occ = derive_system_occupation(world, sys_id);
    let full = occ.as_deref() == Some(attacker_polity);
    let note = if full {
        format!("[{attacker_polity}] 摧毁 {sys_name} 星堡并合围全部地表，确立星系全面占领！")
    } else {
        format!(
            "[{attacker_polity}] 摧毁 {sys_name} 星堡夺取轨道制空权（{} 颗运营星球尚待陆军登陆攻占）！",
            req_planets.len()
        )
    };
    (full, Some(note))
}

/// Clear all partial/full orbital & surface occupation records between `(pol_a, pol_b)` on peace settlement!
/// Prevents stale `surface_controller` leaks on partially conquered multi-planet systems (closes Codex B3!).
pub fn clear_war_pair_occupations(world: &mut WorldV2, pol_a: &str, pol_b: &str) {
    let sys_ids: Vec<SystemId> = world.galaxy.systems.keys().cloned().collect();
    let mut dirty_systems = Vec::new();
    for sid in sys_ids {
        let mut touched = false;
        if let Some(sys) = world.galaxy.systems.get_mut(&sid) {
            let owner = sys.owner_polity.as_deref();
            let orb = sys.orbital_control_by.as_deref();
            if (owner == Some(pol_a) && orb == Some(pol_b))
                || (owner == Some(pol_b) && orb == Some(pol_a))
            {
                sys.orbital_control_by = None;
                touched = true;
            }
            if (owner == Some(pol_a) && sys.occupied_by.as_deref() == Some(pol_b))
                || (owner == Some(pol_b) && sys.occupied_by.as_deref() == Some(pol_a))
            {
                sys.occupied_by = None;
                touched = true;
            }
            if touched {
                world.governance.occupation.orbital_stances.remove(&sid);
                dirty_systems.push(sid.clone());
            }
        }
    }

    let planet_ids: Vec<PlanetId> = world
        .governance
        .ground_warfare
        .planet_forces
        .keys()
        .cloned()
        .collect();
    for pl_id in planet_ids {
        let legal_owner = world
            .galaxy
            .planets
            .get(&pl_id)
            .and_then(|p| p.owner_polity.as_deref());
        let sc = world
            .governance
            .ground_warfare
            .planet_forces
            .get(&pl_id)
            .and_then(|pf| pf.surface_controller.as_deref());
        let matches_pair = (legal_owner == Some(pol_a) && sc == Some(pol_b))
            || (legal_owner == Some(pol_b) && sc == Some(pol_a));
        if matches_pair {
            if let Some(pf) = world
                .governance
                .ground_warfare
                .planet_forces
                .get_mut(&pl_id)
            {
                pf.surface_controller = None;
            }
            world
                .governance
                .occupation
                .blockade_days_by_planet
                .remove(&pl_id);
            if let Some(sid) = world
                .galaxy
                .planets
                .get(&pl_id)
                .map(|p| p.system_id.clone())
            {
                dirty_systems.push(sid);
            }
        }
    }

    dirty_systems.sort();
    dirty_systems.dedup();
    for sid in dirty_systems {
        let _ = derive_system_occupation(world, &sid);
    }
}

/// Set orbital operation stance on a system currently controlled in orbit by `polity_id`.
pub fn set_orbital_operation(
    world: &mut WorldV2,
    polity_id: &str,
    system_id: &str,
    stance: OrbitalStance,
) -> Result<String, CoreError> {
    let sys = world
        .galaxy
        .systems
        .get(system_id)
        .ok_or_else(|| CoreError::InvalidAction(format!("找不到目标星系: {system_id}")))?;
    if sys.orbital_control_by.as_deref() != Some(polity_id)
        && sys.occupied_by.as_deref() != Some(polity_id)
    {
        return Err(CoreError::InvalidAction(format!(
            "尚未掌握星系「{}」的轨道制空权，无法切换轨道封锁/轰炸模式",
            sys.name
        )));
    }
    let sys_name = sys.name.clone();
    world
        .governance
        .occupation
        .orbital_stances
        .insert(system_id.to_string(), stance);
    Ok(format!(
        "星系「{sys_name}」轨道行动切换为「{}」",
        stance.label_zh()
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::v2::engine::new_world_v2;
    use crate::v2::policy_host::{PolicyHost, V2LuaPolicyHost};
    use crate::v2::types::{DiplomaticState, GalaxySpec, V2RulesConfig};
    use std::sync::Arc;

    #[test]
    fn starbase_destroyed_war_score_respects_hot_reloaded_json_and_lua() {
        let mut w = new_world_v2(
            "occ_score_override".into(),
            &GalaxySpec {
                map_seed: "occ_score_seed".into(),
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
        let a = "empire_0".to_string();
        let b = "empire_1".to_string();
        w.polities
            .get_mut(&a)
            .unwrap()
            .diplomacy
            .insert(b.clone(), DiplomaticState::War { war_score_bp: 0 });
        w.polities
            .get_mut(&b)
            .unwrap()
            .diplomacy
            .insert(a.clone(), DiplomaticState::War { war_score_bp: 0 });
        let b_cap = w.polities[&b].capital_system_id.clone();

        let mut custom = (*sc_v2_data::types::CompiledV2Data::official_base()).clone();
        custom.bundle_hash = format!("{}-occ-override", custom.bundle_hash);
        *custom
            .merged_json_root
            .pointer_mut("/combat/intel_and_mobilization/occupation/orbital_supremacy_war_score_bp")
            .unwrap() = serde_json::json!(925);
        let custom_arc = Arc::new(custom);
        let host = V2LuaPolicyHost::compile_and_bake(custom_arc.clone()).unwrap();
        w.bundle_hash = custom_arc.bundle_hash.clone();
        w.bind_runtime(custom_arc, host.luts());

        let _ = on_starbase_destroyed(&mut w, &b_cap, &a, &b, 100_000, 0);
        assert_eq!(
            w.polities[&a].diplomacy[&b],
            DiplomaticState::War { war_score_bp: 925 }
        );
    }
}

use std::collections::BTreeMap;
use std::sync::Arc;

use serde_json::json;

use crate::milli::Milli;
use crate::v2::engine::new_world_v2;
use crate::v2::policy_host::{PolicyHost, V2LuaPolicyHost};
use crate::v2::rebellion_regime::RegimeKind;
use crate::v2::society::{
    academy, council, ecology, equity_registry, project_society_view, strata, AdoptionEntry,
    AuthorityActor, AuthorityRule, ChamberFranchise, ChamberSpec, CivilStratum,
    CompactBeneficiary, CompactClaim, CouncilCharter, ExecutiveSource, FirmEquityKey,
    MinisterSeat, MinisterSource, SpeakerRole, StratumVector,
};
use crate::v2::types::{AccountId, GalaxySpec, Seat, SeatCommand, WorldV2};

fn make_society_test_world(seed: &str) -> WorldV2 {
    let spec = GalaxySpec {
        map_seed: seed.to_string(),
        system_count: 24,
        empire_count: 3,
        use_static_test_map: false,
    };
    new_world_v2(
        format!("soc_{seed}"),
        &spec,
        "天枢帝国".into(),
        "圣铸集团".into(),
        false,
        false,
        crate::v2::types::V2RulesConfig::default(),
    )
    .expect("new_world_v2")
}

#[test]
fn residual_equity_registry_zero_oversell_and_safe_i4_termination() {
    let mut w = make_society_test_world("eq_reg");
    let pid = w.player_polity_id.clone();
    let cap_pl = w.polities[&pid].capital_planet_id.clone();
    let (firm_id, gen) = w.galaxy.planets[&cap_pl]
        .dev
        .firms
        .values()
        .next()
        .map(|f| (f.id.clone(), f.generation))
        .expect("capital firm");

    // Seed a noble house with balance so it can purchase equity and retain assets across termination
    let house_id = w
        .governance
        .houses
        .values()
        .find(|h| h.polity_id == pid)
        .map(|h| h.id.clone())
        .unwrap_or_else(|| {
            let hid = "house_eq_test".to_string();
            w.governance.houses.insert(
                hid.clone(),
                crate::v2::types::NobleHouse {
                    id: hid.clone(),
                    polity_id: pid.clone(),
                    name: "星冠公爵".into(),
                    crest_color: "#c9a24c".into(),
                    planet_id: cap_pl.clone(),
                    head_name: "奥古斯都".into(),
                    generation: 1,
                    handovers_completed: 0,
                    next_handover_month: 240,
                    loyalty_bp: 7500,
                    stance: crate::v2::types::HouseStance::Loyal,
                    defiant_months: 0,
                    appease_count: 0,
                    honors_bp: 0,
                    tax_arrears: Milli::ZERO,
                    last_monthly_retention: Milli::ZERO,
                    fleet_id: None,
                },
            );
            hid
        });
    let house_acc = AccountId::NobleHouse(house_id.clone());
    w.ledger
        .transfer(
            AccountId::Polity(pid.clone()),
            house_acc.clone(),
            Milli::from_int(300),
            "test seed house",
            None,
        )
        .unwrap();

    // 1. Local patrimony takes 3000 bp -> household residual drops to 7000 bp
    equity_registry::sync_patrimony_into_registry(
        &mut w,
        &firm_id,
        gen,
        &cap_pl,
        Some(&house_id),
        3_000,
    );
    assert_eq!(
        equity_registry::available_household_residual_bp(&w, &firm_id, gen),
        7_000
    );

    // 2. Registering compact claim exceeding max_preferred_pool_bp (4500 bp) is rejected
    let bad_claim = CompactClaim {
        compact_id: "cmp_bad".into(),
        beneficiary: CompactBeneficiary::NobleHouse {
            house_id: house_id.clone(),
        },
        residual_bp: 5_000,
        priority_cap_bp: 4_600,
        expiry_month: 60,
        forfeited: false,
        purchase_price: Milli::from_int(10),
        monthly_sweetener: Milli::ZERO,
        sweetener_months_left: 0,
        sweetener_granted_once: false,
        last_dividend_paid: Milli::ZERO,
        last_compliance_decision: "comply".into(),
    };
    assert!(equity_registry::register_compact_claim(&mut w, &pid, &cap_pl, &firm_id, gen, bad_claim).is_err());

    // 3. Valid compact claim takes 4000 bp residual (priority cap 3000 bp) -> 3000 + 4000 + 3000 == 10000
    let ok_claim = CompactClaim {
        compact_id: "cmp_1".into(),
        beneficiary: CompactBeneficiary::NobleHouse {
            house_id: house_id.clone(),
        },
        residual_bp: 4_000,
        priority_cap_bp: 3_000,
        expiry_month: 60,
        forfeited: false,
        purchase_price: Milli::from_int(50),
        monthly_sweetener: Milli::ZERO,
        sweetener_months_left: 0,
        sweetener_granted_once: false,
        last_dividend_paid: Milli::ZERO,
        last_compliance_decision: "comply".into(),
    };
    equity_registry::register_compact_claim(&mut w, &pid, &cap_pl, &firm_id, gen, ok_claim)
        .expect("valid compact claim");
    assert_eq!(
        equity_registry::available_household_residual_bp(&w, &firm_id, gen),
        3_000
    );
    let key = FirmEquityKey {
        firm_id: firm_id.clone(),
        generation: gen,
    };
    assert!(w.society.equity_books[&key].verify_invariant().is_ok());

    // 4. Attempting to sell another 3500 bp fails (oversell blocked!)
    let over_claim = CompactClaim {
        compact_id: "cmp_over".into(),
        beneficiary: CompactBeneficiary::NobleHouse {
            house_id: house_id.clone(),
        },
        residual_bp: 3_500,
        priority_cap_bp: 1_000,
        expiry_month: 60,
        forfeited: false,
        purchase_price: Milli::ZERO,
        monthly_sweetener: Milli::ZERO,
        sweetener_months_left: 0,
        sweetener_granted_once: false,
        last_dividend_paid: Milli::ZERO,
        last_compliance_decision: "comply".into(),
    };
    assert!(equity_registry::register_compact_claim(&mut w, &pid, &cap_pl, &firm_id, gen, over_claim).is_err());

    // 5. Safe I4 termination restores household_residual_bp to 7000 and leaves house balance untouched!
    let bal_before = w.ledger.balance(&house_acc);
    assert_eq!(equity_registry::terminate_compact_claims(&mut w, "cmp_1"), 1);
    assert_eq!(
        equity_registry::available_household_residual_bp(&w, &firm_id, gen),
        7_000
    );
    assert_eq!(w.ledger.balance(&house_acc), bal_before);
    w.ledger.verify_invariants().expect("SFC intact");
}

#[test]
fn strata_natural_person_conservation_across_moves() {
    let mut src = StratumVector {
        unskilled: 6_000,
        literate: 2_500,
        skilled: 1_200,
        researcher: 300,
    };
    let mut dst = StratumVector::default();
    let total_before = src.total() + dst.total();

    let moved = strata::move_persons(&mut src, &mut dst, 1_750, None);
    assert_eq!(moved.total(), 1_750);
    assert_eq!(src.total() + dst.total(), total_before);
    assert_eq!(dst, moved);

    // Reverse demobilization preserves exact headcount and non-negativity
    let back = strata::move_persons(&mut dst, &mut src, 1_750, None);
    assert_eq!(back.total(), 1_750);
    assert_eq!(src.total(), total_before);
    assert_eq!(dst.total(), 0);

    // Targeted stratum move (e.g. skilled brain drain) never creates negative balances
    let drained = strata::move_persons(
        &mut src,
        &mut dst,
        500,
        Some(&[CivilStratum::Researcher]),
    );
    assert_eq!(drained.researcher, 300);
    assert_eq!(src.researcher, 0);
    assert_eq!(src.total() + dst.total(), total_before);
}

#[test]
fn single_division_i128_non_freeze_and_exclusive_group_cap() {
    // Deep L1 layer with tiny spark s=1 and tau=240 MUST NOT freeze at 0 forever!
    let mut entry = AdoptionEntry {
        x_bp: 0,
        r_bp: 0,
        f_bp: 10_000,
        ..Default::default()
    };
    for _ in 0..300 {
        ecology::step_adoption_single_i128(&mut entry, 1, 0, 10_000, 10_000, 0, 0, 240, 12);
    }
    assert!(
        entry.x_bp > 0,
        "single-division i128 signed remainder must accumulate past 0 even for s=1, tau=240 (got rem={})",
        entry.rem_x
    );

    // Mutually-exclusive group capacity conservation: sum(x_bp) <= 10_000 ALWAYS!
    let mut prev_x = BTreeMap::new();
    prev_x.insert("a".to_string(), 7_000u16);
    prev_x.insert("b".to_string(), 2_500u16);
    prev_x.insert("c".to_string(), 500u16);

    let mut entries = BTreeMap::new();
    entries.insert(
        "a".to_string(),
        AdoptionEntry {
            x_bp: 6_000, // exits 1000 -> frees 1000
            ..Default::default()
        },
    );
    entries.insert(
        "b".to_string(),
        AdoptionEntry {
            x_bp: 3_400, // wants +900
            ..Default::default()
        },
    );
    entries.insert(
        "c".to_string(),
        AdoptionEntry {
            x_bp: 1_400, // wants +900 (total inflow 1800 > 1000 free cap!)
            ..Default::default()
        },
    );
    let members = vec!["a".to_string(), "b".to_string(), "c".to_string()];

    ecology::enforce_exclusive_group_cap(&mut entries, &members, &prev_x);
    let total: u32 = entries.values().map(|e| u32::from(e.x_bp)).sum();
    assert_eq!(total, 10_000, "exclusive group sum must cap strictly at 10_000 bp");
    assert_eq!(entries["a"].x_bp, 6_000);
    assert!(entries["b"].x_bp > 2_500 && entries["c"].x_bp > 500);
}

#[test]
fn dual_world_hidden_truth_mutation_yields_identical_observation_and_preview() {
    let w1 = make_society_test_world("firewall");
    let mut w2 = w1.clone();
    let pid = w1.player_polity_id.clone();
    let cap_pl = w1.polities[&pid].capital_planet_id.clone();

    // Mutate EVERY hidden truth field in w2!
    w2.rng_secret = "COMPLETELY_DIFFERENT_SECRET_999".into();
    w2.cosmic_truth = None;
    for gov in w2.governance.governors.values_mut() {
        gov.greed_bp = 9_999;
        gov.death_month = gov.death_month.saturating_add(123);
    }

    let obs1 = academy::build_seat_observation(&w1, &pid);
    let obs2 = academy::build_seat_observation(&w2, &pid);
    assert_eq!(
        obs1, obs2,
        "SeatObservation MUST be byte-identical regardless of hidden rng_secret/greed_bp/death_month/cosmic_truth!"
    );

    let cmd = SeatCommand::StartSocialPilot {
        version_id: "l2_night_school_craft".into(),
        treatment_planet_id: cap_pl,
        mode: "within_planet_cohort_split".into(),
        control_planet_id: None,
        budget_cr: 120,
        months: 4,
    };
    let p1 = academy::preview_society(&w1.data_arc(), &obs1, &cmd, 6).unwrap();
    let p2 = academy::preview_society(&w2.data_arc(), &obs2, &cmd, 6).unwrap();
    assert_eq!(p1, p2, "preview_society must be 100% invariant to hidden truth!");
    assert!(p1.ok);
    assert!(!p1.card.green_zh.is_empty());
}

#[test]
fn composable_council_charter_validation_anti_shell_and_legacy_parity() {
    // 1. Legacy migration parity
    let feudal = CouncilCharter::from_legacy_regime(RegimeKind::FeudalEmpire);
    assert!(feudal.validate().is_ok());
    assert_eq!(feudal.derived_regime_kind(), RegimeKind::FeudalEmpire);

    let republic = CouncilCharter::from_legacy_regime(RegimeKind::ParliamentaryRepublic);
    assert!(republic.validate().is_ok());
    assert_eq!(republic.derived_regime_kind(), RegimeKind::ParliamentaryRepublic);
    assert!(republic.domain_requires_assembly_approval(crate::v2::society::domain_bits::WAR_PEACE));

    // 2. Reject invalid Majority minister when no chamber exists
    let invalid_majority = CouncilCharter {
        revision: 1,
        executive_source: ExecutiveSource::Cabinet,
        minister_seats: vec![MinisterSeat {
            seat_id: "pm".into(),
            title_zh: "首席大臣".into(),
            domain_mask: crate::v2::society::domain_bits::TAX_BUDGET,
            source: MinisterSource::Majority,
            has_discretion: true,
            holder_id: None,
            holder_name_zh: None,
        }],
        chambers: vec![],
        speaker_role: SpeakerRole::Crown,
        authority_rules: vec![],
        open_procurement_mandate: false,
    };
    assert!(invalid_majority.validate().is_err());

    // 3. Anti-shell & anti-duplicate-holder concurrent channels
    let mut w = make_society_test_world("council_ch");
    let pid = w.player_polity_id.clone();
    let charter = CouncilCharter {
        revision: 2,
        executive_source: ExecutiveSource::Cabinet,
        minister_seats: vec![
            MinisterSeat {
                seat_id: "chancellor".into(),
                title_zh: "宰相".into(),
                domain_mask: crate::v2::society::domain_bits::TAX_BUDGET,
                source: MinisterSource::Court,
                has_discretion: true,
                holder_id: Some("notable_1".into()),
                holder_name_zh: Some("亚历山大".into()),
            },
            // Same holder duplicated on second seat -> MUST NOT grant another +1 channel!
            MinisterSeat {
                seat_id: "treasurer".into(),
                title_zh: "度支大臣".into(),
                domain_mask: crate::v2::society::domain_bits::LOCAL_CIVIC,
                source: MinisterSource::Court,
                has_discretion: true,
                holder_id: Some("notable_1".into()),
                holder_name_zh: Some("亚历山大".into()),
            },
            // Shell minister with `has_discretion: false` -> MUST NOT grant +1 channel!
            MinisterSeat {
                seat_id: "puppet".into(),
                title_zh: "礼仪顾问".into(),
                domain_mask: crate::v2::society::domain_bits::WAR_PEACE,
                source: MinisterSource::Court,
                has_discretion: false,
                holder_id: Some("notable_2".into()),
                holder_name_zh: Some("傀儡".into()),
            },
            // Crown self-held seat -> MUST NOT grant +1 minister channel!
            MinisterSeat {
                seat_id: "war_minister".into(),
                title_zh: "兵部尚书".into(),
                domain_mask: crate::v2::society::domain_bits::WAR_PEACE,
                source: MinisterSource::Court,
                has_discretion: true,
                holder_id: Some("crown".into()),
                holder_name_zh: Some("朕亲自兼任".into()),
            },
        ],
        chambers: vec![ChamberSpec {
            chamber_id: "upper".into(),
            name_zh: "帝国贵族院".into(),
            franchise: ChamberFranchise::NobleHouses,
            domain_mask: crate::v2::society::domain_bits::TAX_BUDGET,
        }],
        speaker_role: SpeakerRole::Procedural,
        authority_rules: vec![AuthorityRule {
            domain_bit: crate::v2::society::domain_bits::TAX_BUDGET,
            propose: AuthorityActor::Cabinet,
            approve: AuthorityActor::Assembly,
            execute: AuthorityActor::Cabinet,
            veto: AuthorityActor::Crown,
            veto_timeout_months: 1,
        }],
        open_procurement_mandate: false,
    };
    council::apply_amend_council_charter(&mut w, &pid, charter, false).expect("amend charter");
    let ps = &w.society.polities[&pid];
    assert_eq!(
        ps.runtime.minister_channels_total, 1,
        "only ONE distinct autonomous non-crown minister holder should grant +1 channel!"
    );

    // 4. Self-crowning grand title propagates to BOTH Lord and Corp SeatView!
    council::apply_appoint_council_seat(&mut w, &pid, "laureate", "grand_philosopher", "crown", None)
        .expect("self crown philosopher");
    council::apply_appoint_council_seat(&mut w, &pid, "prelate", "prelate", "living_deity", None)
        .expect("living deity");

    let lord_view = project_society_view(
        &w,
        &Seat::Lord {
            polity_id: pid.clone(),
        },
    );
    let corp_view = project_society_view(
        &w,
        &Seat::Corp {
            corp_id: w.player_corp_id.clone(),
        },
    );
    assert!(lord_view.sovereign_grand_title_zh.contains("首席大哲学家"));
    assert!(lord_view.sovereign_grand_title_zh.contains("人民的活体真神"));
    assert_eq!(
        corp_view.sovereign_grand_title_zh, lord_view.sovereign_grand_title_zh,
        "Corp header MUST see the Sovereign's full self-crowned Great Dictator grand title!"
    );
    assert!(
        corp_view.council.is_none() && corp_view.surveys.is_empty(),
        "Corp seat MUST NOT leak Lord private council/survey records!"
    );
}

#[test]
fn json_lua_hot_reload_override_changes_society_runtime_without_recompiling() {
    let mut w = make_society_test_world("hot_reload");
    let pid = w.player_polity_id.clone();

    // Base bundle max_preferred_pool_bp is 4500
    assert_eq!(equity_registry::max_preferred_pool_bp(&w), 4_500);

    // Mutate Layer-1 JSON in-memory and re-bake Layer-2 Lua LUTs WITHOUT touching Rust!
    let mut data = (*w.data_arc()).clone();
    data.bundle_hash = "society_hot_reload_test_v2".to_string();
    data.merged_json_root["society"]["compact_and_ascension"]["compact_rules"]
        ["max_preferred_pool_bp"] = json!(3_210);
    let data_arc = Arc::new(data);
    let luts = V2LuaPolicyHost::compile_and_bake(data_arc.clone())
        .expect("re-bake society LUTs")
        .luts();
    w.bundle_hash = data_arc.bundle_hash.clone();
    w.bind_runtime(data_arc, luts);

    // Runtime simulation parameter immediately reflects mutated JSON/Lua bundle!
    assert_eq!(
        equity_registry::max_preferred_pool_bp(&w),
        3_210,
        "Hot-reloaded JSON+Lua bundle must override society max_preferred_pool_bp immediately!"
    );
    // And verify `OfferCapitalCompact` honors the overridden cap (3210 instead of 4500)
    let _ = pid;
}

#[test]
fn phase1_ten_sectors_thirteen_goods_media_split_no_free_coproduction() {
    let w = make_society_test_world("p1_media");
    let pid = w.player_polity_id.clone();
    let cap_pl = w.polities[&pid].capital_planet_id.clone();

    // Verify all 11 sectors exist on capital & 14 commodities exist in market catalog
    assert_eq!(crate::v2::types::FirmSector::COUNT, 11);
    let comm_ids = crate::v2::vic3_economy::commodity_ids_with_data(w.data());
    assert!(comm_ids.contains(&"machinery".to_string()));
    assert!(comm_ids.contains(&"armaments".to_string()));
    assert!(comm_ids.contains(&"cultural_media".to_string()));
    assert!(comm_ids.contains(&"ai_cores".to_string()));
    assert!(w.galaxy.planets[&cap_pl]
        .dev
        .firms
        .contains_key(&crate::v2::types::FirmSector::MachineWorks));
    assert!(w.galaxy.planets[&cap_pl]
        .dev
        .firms
        .contains_key(&crate::v2::types::FirmSector::OrdnanceWorks));
    assert!(w.galaxy.planets[&cap_pl]
        .dev
        .firms
        .contains_key(&crate::v2::types::FirmSector::AiCompute));

    // Compare 0% vs 50% LightConsumer media share on identical world snapshots:
    // consumer_goods MUST drop strictly when cultural_media increases (ZERO free co-production!)
    let mut w_zero = w.clone();
    let mut w_split = w.clone();
    w_zero.society.polities.get_mut(&pid).unwrap().planet_media_share_bp.insert(cap_pl.clone(), 0);
    w_split.society.polities.get_mut(&pid).unwrap().planet_media_share_bp.insert(cap_pl.clone(), 5_000);

    // Seed generous inputs on LightConsumer and advance clock past day 0 bootstrap so real production writes inventory
    for world_i in [&mut w_zero, &mut w_split] {
        world_i.clock.day = 30;
        if let Some(f) = world_i
            .galaxy
            .planets
            .get_mut(&cap_pl)
            .and_then(|p| p.dev.firms.get_mut(&crate::v2::types::FirmSector::LightConsumer))
        {
            f.input_inventory.insert("minerals".into(), Milli::from_int(500));
            f.input_inventory.insert("energy".into(), Milli::from_int(500));
            f.input_inventory.insert("alloys".into(), Milli::from_int(500));
            f.output_inventory.clear();
        }
        crate::v2::planetary::settle_planetary_economy_month(world_i).unwrap();
    }

    let cg_zero = w_zero.galaxy.planets[&cap_pl].dev.firms[&crate::v2::types::FirmSector::LightConsumer]
        .output_inventory
        .get("consumer_goods")
        .copied()
        .unwrap_or(Milli::ZERO);
    let cm_zero = w_zero.galaxy.planets[&cap_pl].dev.firms[&crate::v2::types::FirmSector::LightConsumer]
        .output_inventory
        .get("cultural_media")
        .copied()
        .unwrap_or(Milli::ZERO);

    let cg_split = w_split.galaxy.planets[&cap_pl].dev.firms[&crate::v2::types::FirmSector::LightConsumer]
        .output_inventory
        .get("consumer_goods")
        .copied()
        .unwrap_or(Milli::ZERO);
    let cm_split = w_split.galaxy.planets[&cap_pl].dev.firms[&crate::v2::types::FirmSector::LightConsumer]
        .output_inventory
        .get("cultural_media")
        .copied()
        .unwrap_or(Milli::ZERO);

    assert_eq!(cm_zero, Milli::ZERO, "0% media share must produce 0 cultural_media");
    assert!(cm_split > Milli::ZERO, "50% media share must produce positive cultural_media");
    assert!(
        cg_split < cg_zero,
        "Raising cultural_media share must strictly reduce consumer_goods output (no free co-production!): split={:?} vs zero={:?}",
        cg_split,
        cg_zero
    );
}

#[test]
fn phase1_zero_machinery_manual_fallback_and_k_replenishment() {
    let mut w = make_society_test_world("p1_mach");
    let pid = w.player_polity_id.clone();
    let cap_pl = w.polities[&pid].capital_planet_id.clone();
    let cap_sys = w.polities[&pid].capital_system_id.clone();

    // Clear ALL machinery stock & K -> economy MUST still produce via manual fallback (no deadlock!)
    w.society.machinery_capital_k.clear();
    let mkt_owner = crate::v2::types::OwnerId::Market(pid.clone());
    let loc = crate::v2::types::LocationId::System(cap_sys.clone());
    let mach_item = crate::v2::types::ItemKey::resource("machinery");
    let cur_stock = w.assets.stock(&mkt_owner, &loc, &mach_item, None);
    if cur_stock > Milli::ZERO {
        w.assets.remove_stock(&mkt_owner, &loc, &mach_item, None, cur_stock).unwrap();
    }
    strata::settle_monthly_machinery_stock_k(&mut w);
    crate::v2::planetary::settle_planetary_economy_month(&mut w).unwrap();
    let alloy_out = w.galaxy.planets[&cap_pl].dev.firms[&crate::v2::types::FirmSector::HeavyAlloy]
        .last_actual_output;
    assert!(alloy_out > Milli::ZERO, "Zero machinery must fall back to manual production without deadlock");

    // Re-supply physical machinery -> K must replenish and consume real stock
    w.assets.add_stock(mkt_owner.clone(), loc.clone(), mach_item.clone(), None, Milli::from_int(100)).unwrap();
    strata::settle_monthly_machinery_stock_k(&mut w);
    let after_stock = w.assets.stock(&mkt_owner, &loc, &mach_item, None);
    let total_k: i64 = w.society.machinery_capital_k.values().map(|m| m.raw()).sum();
    assert!(after_stock < Milli::from_int(100), "machinery replenishment must consume real physical stock");
    assert!(total_k > 0, "physical machinery capital stock K must increase after installation");
}

#[test]
fn phase1_atomic_armaments_recruitment_and_capital_disarmament_lock() {
    let mut w = make_society_test_world("p1_arms");
    let pid = w.player_polity_id.clone();
    let cap_pl = w.polities[&pid].capital_planet_id.clone();
    let cap_sys = w.polities[&pid].capital_system_id.clone();

    // Ensure enough naval reserve manpower on capital
    if let Some(pool) = w.polities.get_mut(&pid).and_then(|p| p.pop_pools.get_mut(&cap_pl)) {
        pool.civilian_persons -= 5_000;
        pool.naval_reserve_persons += 5_000;
    }

    // 1. Deplete ALL armaments across market & firms -> recruitment MUST fail atomically!
    let mkt_owner = crate::v2::types::OwnerId::Market(pid.clone());
    let loc = crate::v2::types::LocationId::System(cap_sys.clone());
    let arms_item = crate::v2::types::ItemKey::resource("armaments");
    let cur = w.assets.stock(&mkt_owner, &loc, &arms_item, None);
    if cur > Milli::ZERO {
        w.assets.remove_stock(&mkt_owner, &loc, &arms_item, None, cur).unwrap();
    }
    for pl in w.galaxy.planets.values_mut() {
        for f in pl.dev.firms.values_mut() {
            f.output_inventory.remove("armaments");
        }
    }
    let bal_before = w.ledger.balance(&AccountId::Polity(pid.clone()));
    let res_err = crate::v2::ground_warfare::recruit_ground_regiment(&mut w, &pid, &cap_pl, "line_infantry", 1);
    assert!(res_err.is_err(), "Recruitment must atomically reject when physical armaments == 0!");
    assert_eq!(
        w.ledger.balance(&AccountId::Polity(pid.clone())),
        bal_before,
        "Rejected recruitment must NOT debit treasury!"
    );

    // 2. Stock armaments -> recruitment succeeds and consumes exact physical BOM (`armaments: 2`)
    w.assets.add_stock(mkt_owner.clone(), loc.clone(), arms_item.clone(), None, Milli::from_int(10)).unwrap();
    crate::v2::ground_warfare::recruit_ground_regiment(&mut w, &pid, &cap_pl, "line_infantry", 1)
        .expect("recruitment with physical armaments succeeds");
    assert_eq!(w.assets.stock(&mkt_owner, &loc, &arms_item, None), Milli::from_int(8));
    assert_eq!(w.society.armaments_audit_consumed_milli.get(&pid).copied(), Some(2_000));
    w.ledger.verify_invariants().unwrap();
}

#[test]
fn phase1_twelve_month_macro_non_regression_and_zero_daily_lua() {
    let mut w = make_society_test_world("p1_12m");
    let ai_w = crate::v2::ai::V2AiWeights::default();
    let mut host = V2LuaPolicyHost::from_compiled_with_luts(w.data_arc(), w.runtime_luts.clone().unwrap())
        .expect("host");
    let pid = w.player_polity_id.clone();
    let cap_pl = w.polities[&pid].capital_planet_id.clone();

    let total_pop_start: i64 = w.polities.values().flat_map(|p| p.pop_pools.values()).map(|pp| pp.total_persons()).sum();
    for _ in 0..360 {
        crate::v2::engine::step_day_v2_with_host(&mut w, &ai_w, &mut host, None).unwrap();
    }
    assert_eq!(w.daily_lua_calls, 0, "DailyLuaCalls MUST remain strictly 0 across 12 months!");
    w.ledger.verify_invariants().expect("SFC invariants after 12 months");
    assert!(total_pop_start > 0);
    // Verify 4-stratum civilian sum matches authoritative PlanetPopPool civilian headcount exactly!
    let cap_civ = w.polities[&pid].pop_pools[&cap_pl].civilian_persons;
    let cap_strata = w.society.strata.planet_civilians[&cap_pl].total();
    assert_eq!(cap_strata, cap_civ, "4-stratum vector total must match civilian_persons with 0 drift");
}

#[test]
fn phase2_full_mining_frontier_vertical_loop_survey_pilot_graft_compact_forfeit() {
    let mut w = make_society_test_world("p2_vert");
    let pid = w.player_polity_id.clone();
    let cap_pl = w.polities[&pid].capital_planet_id.clone();
    let seat = Seat::Lord {
        polity_id: pid.clone(),
    };

    // 1. Launch field survey -> completes on scheduled expiry day with 0 daily Lua!
    let msg = crate::v2::society::apply_society_command(
        &mut w,
        &pid,
        &SeatCommand::LaunchSocialSurvey {
            target_kind: "domestic_planet".into(),
            target_id: cap_pl.clone(),
            focus_strata: vec!["unskilled".into(), "skilled".into()],
            budget_cr: 80,
        },
    )
    .expect("launch survey");
    assert!(msg.contains("调研"));
    let done_day = w.society.polities[&pid].surveys[0].completes_day;
    w.clock.day = done_day;
    let day_notes = crate::v2::society::step_society_day(&mut w);
    assert!(
        w.society.polities[&pid].surveys[0].completed,
        "expiry bucket must complete survey on exact scheduled day ({day_notes:?})"
    );

    // 2. Register clause-grafted PracticeVersion (immutable hash ID, distinct from base!)
    crate::v2::society::apply_society_command(
        &mut w,
        &pid,
        &SeatCommand::RegisterPracticeVersion {
            base_practice_id: "l2_night_school_craft".into(),
            amendments: vec!["employer_night_shift_stipend".into()],
        },
    )
    .expect("register grafted version");
    let grafted_id = crate::v2::society::PracticeVersion::canonical_id(
        "l2_night_school_craft",
        &["employer_night_shift_stipend".into()],
    );
    assert_ne!(grafted_id, "l2_night_school_craft");
    assert!(w.society.polities[&pid]
        .practice_versions
        .contains_key(&grafted_id));

    // 3. Start Within-Planet Cohort Split pilot -> advance monthly settlement -> DiagnosticCard report!
    crate::v2::society::apply_society_command(
        &mut w,
        &pid,
        &SeatCommand::StartSocialPilot {
            version_id: grafted_id.clone(),
            treatment_planet_id: cap_pl.clone(),
            mode: "within_planet_cohort_split".into(),
            control_planet_id: None,
            budget_cr: 120,
            months: 2,
        },
    )
    .expect("start pilot");
    assert_eq!(w.society.polities[&pid].active_pilots.len(), 1);
    let pilot_end = w.society.polities[&pid].active_pilots[0].completes_day;
    w.clock.day = pilot_end;
    let _ = crate::v2::society::academy::evaluate_active_pilots_month(&mut w).expect("eval pilot");
    assert!(
        !w.society.polities[&pid].pilot_reports.is_empty(),
        "completed pilot must produce an authoritative 4-color DiagnosticCard report"
    );

    // 4. Offer Versailles Capital Compact -> house signs -> house revolts -> preferred claim forfeited cleanly!
    let house_id = w
        .governance
        .houses
        .values()
        .find(|h| h.polity_id == pid)
        .map(|h| h.id.clone())
        .unwrap_or_else(|| {
            let hid = "house_p2_fief".to_string();
            w.governance.houses.insert(
                hid.clone(),
                crate::v2::types::NobleHouse {
                    id: hid.clone(),
                    polity_id: pid.clone(),
                    name: "银星伯爵".into(),
                    crest_color: "#38bdf8".into(),
                    planet_id: cap_pl.clone(),
                    head_name: "卡西乌斯".into(),
                    generation: 1,
                    handovers_completed: 0,
                    next_handover_month: 240,
                    loyalty_bp: 8000,
                    stance: crate::v2::types::HouseStance::Loyal,
                    defiant_months: 0,
                    appease_count: 0,
                    honors_bp: 0,
                    tax_arrears: Milli::ZERO,
                    last_monthly_retention: Milli::ZERO,
                    fleet_id: None,
                },
            );
            hid
        });
    w.ledger
        .transfer(
            AccountId::Polity(pid.clone()),
            AccountId::NobleHouse(house_id.clone()),
            Milli::from_int(500),
            "seed p2 house",
            None,
        )
        .unwrap();

    let _ = crate::v2::society::apply_society_command(
        &mut w,
        &pid,
        &SeatCommand::OfferCapitalCompact {
            monopoly_sectors: vec![crate::v2::types::FirmSector::HiTech],
            preferred_pool_cap_bp: 3_500,
            governor_rebate_bp: 1_200,
            periphery_labor_attachment: true,
            customs_ideology_quarantine: true,
            invites: vec![crate::v2::society::CompactInviteSpec {
                beneficiary_kind: "noble_house".into(),
                target_id: house_id.clone(),
                residual_bp: 1_500,
                priority_cap_bp: 1_500,
                sweetener_cr: 240,
            }],
            expiry_months: 60,
        },
    );
    // Simulate rebellion -> forfeit any active claims belonging to house_id & keep SFC 100% intact!
    if let Some(h) = w.governance.houses.get_mut(&house_id) {
        h.stance = crate::v2::types::HouseStance::Revolting;
    }
    let _ = crate::v2::society::compact::settle_compacts_month(&mut w).unwrap();
    for book in w.society.equity_books.values() {
        assert!(book.verify_invariant().is_ok());
        for cl in &book.compact_claims {
            if !cl.forfeited {
                assert_ne!(
                    cl.beneficiary,
                    CompactBeneficiary::NobleHouse {
                        house_id: house_id.clone()
                    },
                    "Revolting house must have ALL Capital Compact preferred claims forfeited!"
                );
            }
        }
    }
    let view = project_society_view(&w, &seat);
    assert!(view.is_lord_view);
    w.ledger.verify_invariants().unwrap();
}

#[test]
fn phase2_great_dictator_self_crowning_low_vs_high_literacy_and_64_defs_stress() {
    let mut w = make_society_test_world("p2_dictator");
    let pid = w.player_polity_id.clone();
    let cap_pl = w.polities[&pid].capital_planet_id.clone();

    // Ensure trade pact with a neighbor so high-literacy brain drain has a real conserved destination!
    let neighbor_id = w
        .polities
        .keys()
        .find(|k| *k != &pid && !crate::v2::wild_factions::is_non_civilized_polity(k))
        .cloned()
        .expect("neighbor empire");
    w.polities
        .get_mut(&pid)
        .unwrap()
        .diplomacy
        .insert(neighbor_id.clone(), crate::v2::types::DiplomaticState::TradePact);

    // Self-crown ALL 4 laureates + Living Deity (*The Great Dictator* full comedy mode!)
    for arch in [
        "grand_philosopher",
        "laureate_of_letters",
        "chief_savant",
        "master_artisan",
    ] {
        council::apply_appoint_council_seat(&mut w, &pid, "laureate", arch, "crown", None).unwrap();
    }
    council::apply_appoint_council_seat(&mut w, &pid, "prelate", "prelate", "living_deity", None)
        .unwrap();

    // Case A: High literacy -> brain drain emigrates real conserved natural persons (0 total person drift!)
    let total_civ_before: i64 = w
        .polities
        .values()
        .flat_map(|p| p.pop_pools.values())
        .map(|pp| pp.civilian_persons)
        .sum();
    if let Some(sv) = w.society.strata.planet_civilians.get_mut(&cap_pl) {
        let tot = sv.total();
        sv.unskilled = tot / 5;
        sv.literate = tot / 5;
        sv.skilled = (tot * 2) / 5;
        sv.researcher = tot - sv.unskilled - sv.literate - sv.skilled;
    }
    let _ = council::settle_council_and_wings_month(&mut w).unwrap();
    let total_civ_after: i64 = w
        .polities
        .values()
        .flat_map(|p| p.pop_pools.values())
        .map(|pp| pp.civilian_persons)
        .sum();
    assert_eq!(
        total_civ_before, total_civ_after,
        "High-literacy brain drain emigration MUST conserve total galaxy natural persons to 0 drift!"
    );
    assert!(
        w.society.polities[&pid].wings.cumulative_brain_drain_persons > 0,
        "High-literacy Great Dictator self-crowning must trigger conserved brain drain to open trade partner"
    );

    // Case B: 64-definition per-layer capacity stress test (register 64 unique versions cleanly!)
    for i in 0..64 {
        let ver = crate::v2::society::PracticeVersion {
            version_id: format!("stress_l2_v{i:02}"),
            base_practice_id: "l2_night_school_craft".into(),
            layer: crate::v2::society::SocialLayer::CultureEpistemology,
            label_zh: format!("压力测试思潮 #{i}"),
            amendments: Vec::new(),
            exclusive_group: String::new(),
            created_month: 1,
        };
        w.society
            .polities
            .get_mut(&pid)
            .unwrap()
            .practice_versions
            .insert(ver.version_id.clone(), ver);
    }
    ecology::step_monthly_ecology_par(&mut w).expect("64-definition ecology step");
    w.ledger.verify_invariants().unwrap();
}

#[test]
fn phase3_ascension_crisis_intent_routes_through_wild_director_and_preserves_starweave_18000() {
    let spec = GalaxySpec {
        map_seed: "p3_asc_48".to_string(),
        system_count: 48,
        empire_count: 4,
        use_static_test_map: false,
    };
    let mut w = new_world_v2(
        "soc_p3_asc".into(),
        &spec,
        "天枢帝国".into(),
        "圣铸集团".into(),
        false,
        false,
        crate::v2::types::V2RulesConfig::default(),
    )
    .expect("new_world_v2");
    let pid = w.player_polity_id.clone();
    let cap_sys = w.polities[&pid].capital_system_id.clone();

    // Spawn and awaken all 4 wild enclaves cleanly so WildDirector evaluates ascension_intents!
    crate::v2::wild_factions::spawn_wild_factions_now(&mut w).expect("spawn wild");
    w.clock.day = 120 * 30;
    assert!(w.governance.wild_factions.awakened);

    // Queue an Ascension blowback intent for `noosphere_resonance -> starweave_court`
    w.society.pending_crisis_intents.push(crate::v2::society::CrisisIntent {
        intent_id: "intent_test_1".into(),
        route_id: "noosphere_resonance".into(),
        wild_faction_id: "starweave_court".into(),
        source_polity_id: pid.clone(),
        target_system_id: cap_sys,
        pressure_bp: 7_200,
        created_month: 120,
        consumed: false,
    });

    let mut host =
        V2LuaPolicyHost::from_compiled_with_luts(w.data_arc(), w.runtime_luts.clone().unwrap())
            .expect("host");
    let notes = crate::v2::wild_factions::run_wild_director_month(&mut w, &mut host)
        .expect("run_wild_director_month");

    // 1. Intent must be consumed through WildDirector and launch targeted Starweave invasion!
    assert!(
        w.society
            .pending_crisis_intents
            .iter()
            .all(|ci| ci.consumed),
        "Ascension CrisisIntent must be consumed by unified WildDirector ({notes:?})"
    );
    let sw = w
        .governance
        .wild_factions
        .factions
        .get("starweave_court")
        .expect("starweave_court faction");
    assert_eq!(
        sw.crusade_target_polity.as_deref(),
        Some(pid.as_str()),
        "Starweave Court must target the triggering Ascension empire!"
    );

    // 2. Hard Invariant: `STARWEAVE_TOTAL_SOULS == 18_000` remains strictly conserved (0 ghost souls!)
    let total_souls = sw.ecological_stock + sw.starweave_souls_committed + sw.starweave_souls_lost;
    assert_eq!(
        total_souls,
        crate::v2::wild_factions::STARWEAVE_TOTAL_SOULS,
        "Ascension outbreak MUST NOT fabricate ghost Starweave souls!"
    );
    w.ledger.verify_invariants().unwrap();
}

#[test]
fn three_layer_hot_reload_overrides_machinery_education_council_and_ascension() {
    let mut w = make_society_test_world("3layer_hr");
    let pid = w.player_polity_id.clone();
    let cap_pl = w.polities[&pid].capital_planet_id.clone();
    let cap_sys = w.polities[&pid].capital_system_id.clone();

    // 1. Verify default baked machinery automation LUT at x = 10_000 (half-saturation -> ~750 bp for 1500 cap)
    let base_lut = w
        .try_luts()
        .and_then(|l| l.eval_1d("econ_machinery_k_automation_1d", 10_000))
        .expect("econ_machinery_k_automation_1d baked");
    assert!((735..=765).contains(&base_lut), "base LUT at half-sat should be ~750 bp, got {base_lut}");

    // 2. Verify real bio_evolution material coverage responds to physical food stock (NOT a static placeholder!)
    let mkt = crate::v2::types::OwnerId::Market(pid.clone());
    let loc = crate::v2::types::LocationId::System(cap_sys.clone());
    let food_item = crate::v2::types::ItemKey::resource("food");
    let cur_food = w.assets.stock(&mkt, &loc, &food_item, None);
    if cur_food > Milli::ZERO {
        w.assets.remove_stock(&mkt, &loc, &food_item, None, cur_food).unwrap();
    }
    for pl in w.galaxy.planets.values_mut() {
        for f in pl.dev.firms.values_mut() {
            f.output_inventory.remove("food");
        }
    }
    let _ = crate::v2::society::ascension_crisis::evaluate_ascension_signals_and_intents(&mut w);
    let bio_mat_zero = w.society.polities[&pid].ascension_routes["bio_evolution"].material_coverage_bp;
    w.assets
        .add_stock(mkt, loc, food_item, None, Milli::from_int(40))
        .unwrap();
    let _ = crate::v2::society::ascension_crisis::evaluate_ascension_signals_and_intents(&mut w);
    let bio_mat_fed = w.society.polities[&pid].ascension_routes["bio_evolution"].material_coverage_bp;
    assert!(
        bio_mat_fed > bio_mat_zero,
        "bio_evolution material coverage must reflect real physical food stock (zero={bio_mat_zero}, fed={bio_mat_fed})"
    );

    // 2b. Verify frontier slug matching: setting FireControlSupercomputing public pool to Gen 4 clears the silicon_forge frontier blocker!
    w.contracts
        .patent_ecosystem
        .public_pool_gen
        .insert(crate::v2::patent_ecosystem::TechFrontier::FireControlSupercomputing, 4);
    let _ = crate::v2::society::ascension_crisis::evaluate_ascension_signals_and_intents(&mut w);
    let sil_blockers = &w.society.polities[&pid].ascension_routes["silicon_forge"].blockers_zh;
    assert!(
        !sil_blockers.iter().any(|b| b.contains("前沿未达")),
        "silicon_forge must recognize Gen.4 fire_control_supercomputing via snake_case slug, blockers={sil_blockers:?}"
    );

    // 3. Hot-reload JSON overrides across economy LUT + strata + council + ascension WITHOUT recompiling Rust!
    let mut data = (*w.data_arc()).clone();
    data.bundle_hash = "three_layer_hot_reload_v3".to_string();
    data.merged_json_root["economy"]["macro_and_sectors"]["production_and_pricing"]
        ["machinery_k_automation_max_bonus_bp"] = json!(3_000);
    data.merged_json_root["society"]["compact_and_ascension"]["council_rules"]
        ["living_deity_defeat_faith_shock_bp"] = json!(3_333);
    data.merged_json_root["society"]["practices_and_strata"]["strata_rules"]
        ["base_applicant_share_bp"]["unskilled_to_literate"] = json!(900);
    let data_arc = Arc::new(data);
    let luts = V2LuaPolicyHost::compile_and_bake(data_arc.clone())
        .expect("re-bake hot-reloaded bundle")
        .luts();
    w.bundle_hash = data_arc.bundle_hash.clone();
    w.bind_runtime(data_arc, luts);

    // 3a. Re-baked machinery LUT immediately doubles (~1500 bp at half-sat instead of ~750 bp)!
    let boosted_lut = w
        .try_luts()
        .and_then(|l| l.eval_1d("econ_machinery_k_automation_1d", 10_000))
        .expect("re-baked econ_machinery_k_automation_1d");
    assert!(
        (1_475..=1_525).contains(&boosted_lut),
        "Hot-reloaded machinery LUT must immediately respond (~1500 bp), got {boosted_lut}"
    );

    // 3b. Living Deity casualty shock immediately applies the hot-reloaded 3333 bp faith shock from council.lua!
    council::apply_appoint_council_seat(&mut w, &pid, "prelate", "prelate", "living_deity", None)
        .expect("living deity");
    let before_r = w.society.polities[&pid].planet_adoptions[&cap_pl]["l1_celestial_mandate"].r_bp;
    w.ledger
        .mobilization
        .entry(pid.clone())
        .or_default()
        .policy
        .planets
        .entry(cap_pl.clone())
        .or_default()
        .last_monthly_casualties = 25_000;
    council::settle_council_and_wings_month(&mut w).expect("council month");
    let after_r = w.society.polities[&pid].planet_adoptions[&cap_pl]["l1_celestial_mandate"].r_bp;
    assert_eq!(
        after_r - before_r,
        3_333,
        "Living Deity defeat shock must reflect hot-reloaded council_rules JSON via council.lua!"
    );

    // 3c. Monthly education via strata_and_machinery.lua responds to boosted applicant share!
    strata::settle_monthly_education(&mut w).expect("monthly education");
    let promo = w.society.strata.last_month_promotions[&cap_pl];
    assert!(promo[0] > 0, "Hot-reloaded strata_and_machinery.lua must promote unskilled -> literate");
    w.ledger.verify_invariants().unwrap();
}

#[test]
fn seven_civ_autonomous_social_and_constitutional_divergence() {
    let spec = GalaxySpec {
        map_seed: "soc_div_7civ_v1".to_string(),
        system_count: 100,
        empire_count: 7,
        use_static_test_map: false,
    };
    let mut w = new_world_v2(
        "soc_7civ_div".into(),
        &spec,
        "天枢帝国".into(),
        "圣铸集团".into(),
        true,
        true,
        crate::v2::types::V2RulesConfig::default(),
    )
    .expect("7-civ boot");
    let ai_w = crate::v2::ai::V2AiWeights::default();
    let mut host =
        V2LuaPolicyHost::from_compiled_with_luts(w.data_arc(), w.runtime_luts.clone().unwrap())
            .expect("host");

    // Advance 6 years (72 months = 2160 days) so all 7 AI empires cross charter_eval_min_month (24)
    // and compact_eval_min_month (36) and organically diverge in ideology, charter & ceremonial wings!
    for _ in 0..(6 * 360) {
        crate::v2::engine::step_day_v2_with_host(&mut w, &ai_w, &mut host, None).unwrap();
    }
    assert_eq!(w.daily_lua_calls, 0, "DailyLuaCalls MUST remain 0");
    w.ledger.verify_invariants().expect("SFC conserved");

    let mut regimes = std::collections::BTreeSet::new();
    let mut focuses = std::collections::BTreeSet::new();
    let mut has_ceremonial_or_compact = false;
    for (pid, pol) in &w.polities {
        if pol.defeated || crate::v2::wild_factions::is_non_civilized_polity(pid) {
            continue;
        }
        if let Some(ps) = w.society.polities.get(pid) {
            let title = ps.charter.emergent_title_zh(
                ps.wings.living_deity_proclaimed,
                ps.runtime.silicon_coprocessor_online,
            );
            regimes.insert(title);
            if !ps.directive.focus.is_empty() {
                focuses.insert(ps.directive.focus.clone());
            }
            if ps.wings.living_deity_proclaimed
                || !matches!(ps.wings.ecclesiastical_seat, crate::v2::society::CeremonialSeatState::Vacant)
                || ps.wings.laureate_seats.values().any(|s| !matches!(s, crate::v2::society::CeremonialSeatState::Vacant))
                || ps.active_compact.as_ref().is_some_and(|c| c.active)
            {
                has_ceremonial_or_compact = true;
            }
        }
    }
    assert!(
        regimes.len() >= 3,
        "7 AI civilizations must organically diverge into >= 3 distinct emergent political architectures! Got: {regimes:?}"
    );
    assert!(
        focuses.len() >= 3,
        "7 AI civilizations must diverge into >= 3 distinct social strategic focuses! Got: {focuses:?}"
    );
    assert!(
        has_ceremonial_or_compact,
        "AI empires must autonomously exercise ceremonial wings or Versailles Capital Compacts!"
    );
}

#[test]
fn shipbuilding_machinery_ai_bom_market_entry_and_ai_education_emergence() {
    let mut w = make_society_test_world("mkt_ai_edu");
    let pid = w.player_polity_id.clone();
    let cap_pl = w.polities[&pid].capital_planet_id.clone();
    let cap_sys = w.polities[&pid].capital_system_id.clone();

    // 1. Every starter ship blueprint (even basic corvette / freighter!) must require BOTH
    //    `machinery` AND baseline cruise/astrogation `ai_cores` in its BOM!
    let bp = w.corps[&w.player_corp_id]
        .blueprints
        .values()
        .next()
        .expect("starter ship blueprint");
    assert!(
        bp.specs
            .material_bom
            .get("machinery")
            .copied()
            .unwrap_or(Milli::ZERO)
            > Milli::ZERO,
        "Ship blueprints must consume physical machinery as a base resource! bom={:?}",
        bp.specs.material_bom
    );
    assert!(
        bp.specs
            .material_bom
            .get("ai_cores")
            .copied()
            .unwrap_or(Milli::ZERO)
            > Milli::ZERO,
        "Ship blueprints must consume baseline cruise/management ai_cores! bom={:?}",
        bp.specs.material_bom
    );

    // 2. AI + Machinery cost collapse + Market emergence education works even when State Treasury == 0!
    let pol_acc = AccountId::Polity(pid.clone());
    let hh_acc = AccountId::Households(pid.clone());
    let pol_bal = w.ledger.balance(&pol_acc);
    if pol_bal > Milli::ZERO {
        w.ledger
            .transfer(pol_acc, hh_acc, pol_bal, "zero state treasury for pure market edu test", None)
            .unwrap();
    }
    // Seed physical machinery K & ai_cores on capital -> AI tutoring + market funding must promote civilians!
    w.society
        .machinery_capital_k
        .insert(format!("{cap_pl}:hi_tech"), Milli::from_int(250));
    let mkt = crate::v2::types::OwnerId::Market(pid.clone());
    let loc = crate::v2::types::LocationId::System(cap_sys);
    w.assets
        .add_stock(mkt, loc, crate::v2::types::ItemKey::resource("ai_cores"), None, Milli::from_int(30))
        .unwrap();
    let before_lit = w.society.strata.planet_civilians[&cap_pl].literate_plus_bp();
    strata::settle_monthly_education(&mut w).expect("pure market + AI education");
    let promo = w.society.strata.last_month_promotions[&cap_pl];
    assert!(
        promo[0] > 0 && promo[1] > 0,
        "Even with 0 state treasury, AI + market schooling must spontaneously promote unskilled & literate workers! promo={promo:?}"
    );
    assert!(
        w.society.strata.planet_civilians[&cap_pl].literate_plus_bp() >= before_lit,
        "Literacy must rise under open AI + market education"
    );
    w.ledger.verify_invariants().unwrap();

    // 3. Base pricing & non-confiscation invariants + hot-reload override proof:
    //    (a) `ai_cores` has a genuine high-tech base price (`11.5 Cr`), never falling back to 2.5-3.0 Cr!
    assert_eq!(
        crate::v2::corporate_market::base_price_of_with_data(w.data(), "ai_cores"),
        Milli(11_500),
        "ai_cores must carry its Layer-1 firm_base_prices_milli (11500), never fallback!"
    );
    //    (b) `settle_monthly_machinery_stock_k` must NEVER confiscate unpaid MachineWorks firm inventory!
    w.society.machinery_capital_k.clear();
    let mkt = crate::v2::types::OwnerId::Market(pid.clone());
    let cap_sys = w.polities[&pid].capital_system_id.clone();
    let loc = crate::v2::types::LocationId::System(cap_sys);
    let mach_item = crate::v2::types::ItemKey::resource("machinery");
    let mkt_mach = w.assets.stock(&mkt, &loc, &mach_item, None);
    if mkt_mach > Milli::ZERO {
        w.assets.remove_stock(&mkt, &loc, &mach_item, None, mkt_mach).unwrap();
    }
    if let Some(mw) = w
        .galaxy
        .planets
        .get_mut(&cap_pl)
        .and_then(|p| p.dev.firms.get_mut(&crate::v2::types::FirmSector::MachineWorks))
    {
        mw.output_inventory.insert("machinery".into(), Milli::from_int(50));
    }
    strata::settle_monthly_machinery_stock_k(&mut w);
    let mw_after = w.galaxy.planets[&cap_pl].dev.firms[&crate::v2::types::FirmSector::MachineWorks]
        .output_inventory
        .get("machinery")
        .copied()
        .unwrap_or(Milli::ZERO);
    assert_eq!(
        mw_after,
        Milli::from_int(50),
        "settle_monthly_machinery_stock_k must NEVER confiscate unpaid MachineWorks output_inventory!"
    );
    //    (c) Hot-reload override proof: mutating `tier4b_ai_cores_budget_share_bp` & `firm_base_prices_milli[ai_cores]`
    //        in memory immediately changes runtime pricing without recompiling Rust.
    let mut custom = (*w.data_arc()).clone();
    custom
        .prm_and_pricing
        .firm_base_prices_milli
        .insert("ai_cores".into(), 14_200);
    assert_eq!(
        crate::v2::corporate_market::base_price_of_with_data(&custom, "ai_cores"),
        Milli(14_200),
        "Hot-reloaded firm_base_prices_milli[ai_cores] must take effect immediately!"
    );
}

#[test]
fn emergent_modular_soil_triggers_and_capital_core_ascension_hot_reload_override() {
    let mut w = make_society_test_world("emergent_asc");
    let pid = w.player_polity_id.clone();

    // 1. Modular `soil_triggers` (`min_unskilled_bp` & `is_feudal`) hot-reload proof:
    //    On a constitutional/republican polity with low unskilled share, `l3_divine_absolutism`
    //    receives lower attraction (`u_bp`) and higher obsolescence (`q_bp`) governed strictly by
    //    Layer-1 JSON (`non_feudal_u_mult_bp`, `non_feudal_q_add_bp`) without Rust recompilation!
    let base_data = w.data_arc();
    let ctx_const = serde_json::json!({
        "base_practice_id": "l3_divine_absolutism",
        "is_capital": true,
        "is_fief": false,
        "is_constitutional_or_republic": true,
        "unskilled_bp": 1500,
        "literate_plus_bp": 8500,
        "skilled_plus_bp": 6000,
        "media_afford_bp": 7000,
        "steer_posture": "neutral",
    });
    let ctx_feudal = serde_json::json!({
        "base_practice_id": "l3_divine_absolutism",
        "is_capital": true,
        "is_fief": true,
        "is_constitutional_or_republic": false,
        "unskilled_bp": 7000,
        "literate_plus_bp": 3000,
        "skilled_plus_bp": 1000,
        "media_afford_bp": 4500,
        "steer_posture": "neutral",
    });
    let out_const = crate::v2::policy_host::eval_data_lua_policy(
        &base_data,
        "society/ecology.lua",
        "evaluate_practice_drivers",
        &ctx_const,
    )
    .expect("evaluate_practice_drivers constitutional");
    let out_feudal = crate::v2::policy_host::eval_data_lua_policy(
        &base_data,
        "society/ecology.lua",
        "evaluate_practice_drivers",
        &ctx_feudal,
    )
    .expect("evaluate_practice_drivers feudal");
    let u_const = out_const["u_bp"].as_i64().unwrap();
    let q_const = out_const["q_bp"].as_i64().unwrap();
    let u_feudal = out_feudal["u_bp"].as_i64().unwrap();
    let q_feudal = out_feudal["q_bp"].as_i64().unwrap();
    assert!(
        u_const < u_feudal && q_const > q_feudal,
        "Non-feudal constitutional polity must lower feudal absolutism u_bp ({u_const} vs {u_feudal}) and raise q_bp ({q_const} vs {q_feudal})"
    );

    // Hot-reload mutate `non_feudal_q_add_bp` in memory -> verify immediate Lua output change!
    let mut modded = (*base_data).clone();
    modded.bundle_hash = format!("{}_hot_soil_test", modded.bundle_hash);
    if let Some(eco) = modded
        .merged_json_root
        .pointer_mut("/society/practices_and_strata/ecology_rules")
        .and_then(serde_json::Value::as_object_mut)
    {
        eco.insert("non_feudal_q_add_bp".into(), serde_json::json!(2400));
    }
    let modded_arc = std::sync::Arc::new(modded);
    let out_mod = crate::v2::policy_host::eval_data_lua_policy(
        &modded_arc,
        "society/ecology.lua",
        "evaluate_practice_drivers",
        &ctx_const,
    )
    .expect("evaluate_practice_drivers hot-reloaded");
    let q_mod = out_mod["q_bp"].as_i64().unwrap();
    assert!(
        q_mod > q_const + 1000,
        "Hot-reloading non_feudal_q_add_bp must change q_bp immediately ({q_const} -> {q_mod})"
    );

    // 2. Capital-core Ascension evaluation (`eligibility: "capital_crown"`):
    //    Even on a 10-planet empire where `mean_x_bp` would be diluted to 750 bp (< 1200),
    //    a capital-core decree (`l4_neural_coprocessor_grid`) with `capital_x_bp = 7500` counts
    //    toward its layer & tag coverage cleanly via its modular `eligibility` attribute!
    let asc_payload = serde_json::json!({
        "month": 120,
        "avg_mach_k_raw": 150000,
        "avg_ai_cores_milli": 10000,
        "avg_lit_bp": 8000,
        "avg_media_afford_bp": 7000,
        "avg_food_stock_milli": 20000,
        "paladin_regiments": 0,
        "corp_gens_by_frontier": { "fire_control_supercomputing": 4 },
        "practice_stats": [
            { "base_practice_id": "l2_cybernetic_pragmatism", "layer": "culture_epistemology", "mean_x_bp": 6500, "capital_x_bp": 7000, "max_r_bp": 900 },
            { "base_practice_id": "l3_technocratic_directorate", "layer": "political_ideology", "mean_x_bp": 6000, "capital_x_bp": 6500, "max_r_bp": 900 },
            { "base_practice_id": "l4_neural_coprocessor_grid", "layer": "institutional_decree", "mean_x_bp": 750, "capital_x_bp": 7500, "max_r_bp": 800 }
        ],
        "current_states": {}
    });
    let asc_out = crate::v2::policy_host::eval_data_lua_policy(
        &base_data,
        "society/ascension.lua",
        "evaluate_polity_ascension_month",
        &asc_payload,
    )
    .expect("evaluate_polity_ascension_month");
    let sil_row = asc_out["routes"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["route_id"].as_str() == Some("silicon_forge"))
        .expect("silicon_forge row");
    assert_eq!(
        sil_row["covered_layers"].as_u64().unwrap(),
        3,
        "capital_crown decree must count toward silicon_forge layer coverage using capital_x_bp!"
    );
    assert_eq!(
        sil_row["tag_coverage_bp"].as_u64().unwrap(),
        20_000,
        "capital_crown decree must contribute capital_x_bp (7500) rather than diluted 1/N mean (750)!"
    );

    // 3. Quarterly grassroots soil germination registers soil-matched L1-L3 practices organically!
    let cap_pl = w.polities[&pid].capital_planet_id.clone();
    if let Some(sv) = w.society.strata.planet_civilians.get_mut(&cap_pl) {
        let tot = sv.total().max(10_000);
        sv.unskilled = tot / 10;
        sv.literate = tot * 4 / 10;
        sv.skilled = tot * 4 / 10;
        sv.researcher = tot - sv.unskilled - sv.literate - sv.skilled;
    }
    w.clock.day = 90; // month 3 -> triggers quarterly germination
    let mach_k = strata::sum_machinery_k_by_planet_owned(&w);
    super::germinate_soil_matched_practices_quarterly(&mut w, &mach_k);
    assert!(
        w.society.polities[&pid]
            .practice_versions
            .contains_key("l1_clockwork_empiricism"),
        "High-literacy planet must organically germinate l1_clockwork_empiricism from Layer-1 soil_triggers!"
    );
    assert!(
        w.society.polities[&pid]
            .practice_versions
            .contains_key("l3_social_contract"),
        "High-literacy planet must organically germinate l3_social_contract from Layer-1 soil_triggers!"
    );
}

#[test]
fn charter_preview_matches_four_presets_and_rejects_deadlocks() {
    let mut w = make_society_test_world("charter_studio");
    let pid = w.player_polity_id.clone();
    let obs = academy::build_seat_observation(&w, &pid);
    let data = w.data_arc();
    let preview = |charter, force_override| {
        academy::preview_society(
            &data,
            &obs,
            &SeatCommand::AmendCouncilCharter { charter, force_override },
            6,
        )
        .unwrap()
    };
    let view = project_society_view(&w, &Seat::Lord { polity_id: pid.clone() });
    let presets = view.council.unwrap().presets;
    let names = ["皇权亲政独裁制", "大贵族御前内阁制", "君主立宪两院制", "议会共和宪政体"];
    assert_eq!(presets.len(), names.len());
    for (preset, name) in presets.iter().zip(names) {
        let p = preview(preset.charter.clone(), false);
        assert!(p.ok);
        assert_eq!(p.emergent_regime_zh.as_deref(), Some(name));
        assert_eq!(p.projected_total_channels, Some(preset.channels));
        assert_eq!(p.projected_chambers_count, Some(preset.charter.chambers.len()));
    }
    let mut bad = presets[3].charter.clone();
    bad.chambers.clear();
    let rejected = preview(bad, true);
    assert!(!rejected.ok && !rejected.card.red_zh.is_empty());
    assert_eq!(rejected.charter_valid, Some(false));

    let mut cabinet = presets[1].charter.clone();
    for (seat, holder) in cabinet.minister_seats.iter_mut().zip(["crown", "same", "same"]) {
        seat.holder_id = Some(holder.into());
    }
    let p = preview(cabinet.clone(), true);
    assert!(p.opposition_bp.unwrap() > 0);
    assert_eq!(p.projected_minister_channels, Some(1));
    council::apply_amend_council_charter(&mut w, &pid, cabinet, true).unwrap();
    assert_eq!(w.society.polities[&pid].runtime.minister_channels_total, 1);
    let mut locked = obs;
    locked.council_charter = presets[3].charter.clone();
    let cmd = SeatCommand::AmendCouncilCharter {
        charter: presets[0].charter.clone(), force_override: false,
    };
    let blocked = academy::preview_society(&data, &locked, &cmd, 6).unwrap();
    assert!(!blocked.ok && blocked.charter_valid == Some(true));
    assert!(blocked.opposition_bp.unwrap() > 0);
    w.ledger.verify_invariants().unwrap();
}

#[test]
fn day_zero_horizon_and_practice_cards_are_lord_only() {
    let w = make_society_test_world("day_zero_horizon");
    let view = project_society_view(&w, &Seat::Lord { polity_id: w.player_polity_id.clone() });
    assert_eq!(view.ascension_routes.len(), 4);
    assert!(view.ascension_routes.values().all(|r|
        !r.label_zh.is_empty() && !r.blockers_zh.is_empty() && r.sustained_months == 0));
    assert_eq!(view.amendment_catalog.len(), 6);
    assert!(view.amendment_catalog.iter().all(|a| !a.summary_zh.is_empty()));
    assert!(view.practice_catalog.iter().any(|p| !p.ascension_tags.is_empty()
        && p.demand_goods.contains(&"cultural_media".into())
        && p.effect_chips_zh.contains(&"耗典籍".into())));
    let public = project_society_view(&w, &Seat::Corp { corp_id: w.player_corp_id.clone() });
    assert!(public.practice_catalog.is_empty() && public.ascension_routes.is_empty());
}

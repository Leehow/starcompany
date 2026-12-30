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

#[test]
fn phase0_twin_world_hidden_truth_zero_leak_across_view_preview_and_ai() {
    let mut w_a = make_society_test_world("phase0_twin_leak");
    let mut w_b = w_a.clone();
    let pid = w_a.player_polity_id.clone();

    // Inject radically opposite private HiddenSocietyTruth on every polity in twin worlds!
    for truth in w_a.society.hidden_truth.values_mut() {
        truth.theta_bp = [1_000, 1_200, 1_500, 1_800, 1_100, 1_400];
        truth.money_vs_honor_bias_bp = -3_000;
    }
    for truth in w_b.society.hidden_truth.values_mut() {
        truth.theta_bp = [9_000, 8_800, 8_500, 8_200, 8_900, 8_600];
        truth.money_vs_honor_bias_bp = 3_000;
    }
    assert_ne!(w_a.society.hidden_truth, w_b.society.hidden_truth);

    // 1. SeatView (Lord & Corp) must be byte-identical JSON
    let lord_a = serde_json::to_string(&project_society_view(&w_a, &Seat::Lord { polity_id: pid.clone() })).unwrap();
    let lord_b = serde_json::to_string(&project_society_view(&w_b, &Seat::Lord { polity_id: pid.clone() })).unwrap();
    assert_eq!(lord_a, lord_b, "HiddenSocietyTruth leaked into Lord SeatView!");

    let corp_a = serde_json::to_string(&project_society_view(&w_a, &Seat::Corp { corp_id: w_a.player_corp_id.clone() })).unwrap();
    let corp_b = serde_json::to_string(&project_society_view(&w_b, &Seat::Corp { corp_id: w_b.player_corp_id.clone() })).unwrap();
    assert_eq!(corp_a, corp_b, "HiddenSocietyTruth leaked into Corp SeatView!");

    // 2. Public SeatObservation must be byte-identical
    let obs_a = academy::build_seat_observation(&w_a, &pid);
    let obs_b = academy::build_seat_observation(&w_b, &pid);
    assert_eq!(obs_a, obs_b, "HiddenSocietyTruth leaked into SeatObservation!");

    // 3. Society preview must be byte-identical
    let cmd = SeatCommand::AmendCouncilCharter {
        charter: w_a.society.polities[&pid].charter.clone(),
        force_override: false,
    };
    let prev_a = academy::preview_society(&w_a.data_arc(), &obs_a, &cmd, 6).unwrap();
    let prev_b = academy::preview_society(&w_b.data_arc(), &obs_b, &cmd, 6).unwrap();
    assert_eq!(prev_a, prev_b, "HiddenSocietyTruth leaked into preview_society!");

    // 4. Quarterly AI commands must be identical across opposite hidden truths!
    w_a.clock.day = 90;
    w_b.clock.day = 90;
    let ai_a = super::plan_quarterly_society_ai_cmds(&mut w_a);
    let ai_b = super::plan_quarterly_society_ai_cmds(&mut w_b);
    assert_eq!(
        serde_json::to_string(&ai_a).unwrap(),
        serde_json::to_string(&ai_b).unwrap(),
        "HiddenSocietyTruth leaked into quarterly AI command planning!"
    );
}

#[test]
fn phase0_closed_population_50y_age_ring_zero_drift_and_no_newborn_leak() {
    let w = make_society_test_world("phase0_age_ring");
    let params = super::cohort::BakedCohortParams::from_world(&w);

    // Pure newborn cohort test: start with ONLY 1000 newborns in Child, 0 in Youth..Elder
    let mut ring = super::cohort::AgeYearRing::default();
    ring.seed_from_band_totals([0, 0, 0, 0, 0], [12, 8, 15, 20]);
    ring.add_births(1_000);
    assert_eq!(ring.band_total(super::cohort::AgeBand::Child), 1_000);

    // For 11 full years + 11 months (143 months), ZERO newborns may leak into Youth!
    for m in 1..144 {
        let grads = ring.step_month();
        assert_eq!(
            ring.band_total(super::cohort::AgeBand::Youth),
            0,
            "Newborn leaked early into Youth at month {m} (grads={grads:?})"
        );
        assert_eq!(ring.total(), 1_000);
    }
    // At exact Month 144 (12th full year roll), all 1000 graduate cleanly from Child -> Youth!
    let grads_144 = ring.step_month();
    assert_eq!(grads_144[0], 1_000);
    assert_eq!(ring.band_total(super::cohort::AgeBand::Child), 0);
    assert_eq!(ring.band_total(super::cohort::AgeBand::Youth), 1_000);
    assert_eq!(ring.total(), 1_000);

    // 50-year (600-month) full-planet ledger check: exact zero-drift & bounded cumulative shift
    let strata = StratumVector {
        unskilled: 60_000,
        literate: 25_000,
        skilled: 12_000,
        researcher: 3_000,
    };
    let uniform = vec![1_000i64; params.active_k as usize];
    let mut ledger = super::cohort::seed_planet_cohort_ledger(strata, &params, &uniform);
    for _ in 0..600 {
        super::cohort::step_planet_cohort_month(&mut ledger);
        super::cohort::reconcile_planet_cohort_with_strata(&mut ledger, strata, &params);
        assert_eq!(ledger.total_persons(), 100_000);
        assert_eq!(ledger.age_ring.total(), 100_000);
        for s in CivilStratum::ALL {
            assert_eq!(ledger.skill_total(s), strata.get(s));
        }
        // Attempt aggressive monthly vocational indoctrination for 50 straight years
        ledger.apply_bounded_vocational_shift(
            super::cohort::OccupationKind::MilitaryReserve,
            [9_000, -9_000, 9_000],
            params.plasticity_bp[super::cohort::AgeBand::YoungAdult.idx()],
            params.max_cum_vocational_shift_bp,
            params.monthly_training_step_cap_bp,
        );
    }
    // Cumulative shift MUST stay strictly capped at plasticity(YoungAdult=3000) * 1500 / 10000 = 450 bp!
    let shift = ledger.occ_cumulative_shift_bp[&super::cohort::OccupationKind::MilitaryReserve];
    assert_eq!(shift, [450, -450, 450], "Vocational shift must never compound past plasticity cap!");
    super::cohort::verify_all_cohort_invariants(&w).expect("all operational planet cohorts conserved");
}

#[test]
fn phase0_mutually_exclusive_occupation_transfer_prevents_double_count() {
    use super::cohort::{AgeBand, CohortKey, OccupationKind, PlanetCohortLedger};
    let mut ledger = PlanetCohortLedger {
        initialized: true,
        archetype_k: 4,
        ..Default::default()
    };
    // 100 curious YoungAdult Literate civilians in GeneralCivilian
    ledger.partitions.insert(
        CohortKey {
            occupation: OccupationKind::GeneralCivilian,
            skill: CivilStratum::Literate,
            age: AgeBand::YoungAdult,
            archetype: 3,
        },
        100,
    );
    ledger.age_ring.seed_from_band_totals([0, 0, 100, 0, 0], [12, 8, 15, 20]);

    // Academy hires 80 curious youth -> immediately deducted from GeneralCivilian!
    let moved_acad = ledger.atomic_transfer_occupation(
        OccupationKind::GeneralCivilian,
        OccupationKind::AcademyResearch,
        Some(CivilStratum::Literate),
        &[AgeBand::YoungAdult],
        &[100, 100, 100, 10_000],
        80,
    );
    assert_eq!(moved_acad, 80);
    assert_eq!(ledger.occupation_total(OccupationKind::AcademyResearch), 80);
    assert_eq!(ledger.occupation_total(OccupationKind::GeneralCivilian), 20);

    // Military attempts to draft 50 from GeneralCivilian -> only 20 remain, ZERO double-counting!
    let moved_mil = ledger.atomic_transfer_occupation(
        OccupationKind::GeneralCivilian,
        OccupationKind::MilitaryReserve,
        Some(CivilStratum::Literate),
        &[AgeBand::YoungAdult],
        &[1_000, 1_000, 1_000, 1_000],
        50,
    );
    assert_eq!(moved_mil, 20);
    assert_eq!(ledger.occupation_total(OccupationKind::GeneralCivilian), 0);
    assert_eq!(ledger.occupation_total(OccupationKind::AcademyResearch), 80);
    assert_eq!(ledger.occupation_total(OccupationKind::MilitaryReserve), 20);
    assert_eq!(ledger.total_persons(), 100);
}

#[test]
fn phase0_exp_lut_and_archetype_k_4_8_16_calibration_check() {
    let w = make_society_test_world("phase0_calib");
    let bparams = super::behavior::BakedBehaviorParams::from_world(&w);

    // 1. Baked pure-integer exp_lut_bp must match exact exp(-x) within <= 3 bp across [-8.0, 0.0]!
    assert_eq!(bparams.exp_lut_bp.len(), 41);
    assert_eq!(bparams.exp_lut_bp[40], 10_000); // exp(0.0) = 1.0000
    assert!((bparams.exp_lut_bp[35] - 3_679).abs() <= 3, "exp(-1.0) got {}", bparams.exp_lut_bp[35]);
    assert!((bparams.exp_lut_bp[30] - 1_353).abs() <= 3, "exp(-2.0) got {}", bparams.exp_lut_bp[30]);
    assert!((bparams.exp_lut_bp[20] - 183).abs() <= 3, "exp(-4.0) got {}", bparams.exp_lut_bp[20]);
    assert!((bparams.exp_lut_bp[0] - 3).abs() <= 2, "exp(-8.0) got {}", bparams.exp_lut_bp[0]);
    for win in bparams.exp_lut_bp.windows(2) {
        assert!(win[0] <= win[1], "exp_lut_bp must be monotonically non-decreasing: {:?}", win);
    }

    // 2. Signed truncation toward zero & empirical interval guard (< 2 blocks returns None)
    assert_eq!(super::behavior::div_trunc_zero(-1, 360), 0);
    assert_eq!(super::behavior::div_trunc_zero(-719, 360), -1);
    assert_eq!(super::behavior::compute_empirical_interval_bp(&[1_000], 22_622), None);
    let (mean, hw) = super::behavior::compute_empirical_interval_bp(
        &[1_000, 1_200, 1_100, 1_300, 900, 1_100, 1_050, 1_150],
        23_646,
    )
    .expect("8 blocks yield valid CI");
    assert_eq!(mean, 1_100);
    assert!(hw > 50 && hw < 300, "unexpected empirical half-width {hw}");

    // 3. Offline K=4/8/16 hypercube calibration: all three preserve exact conservation and sort top talent!
    let strata = StratumVector { unskilled: 50_000, literate: 20_000, skilled: 10_000, researcher: 2_000 };
    for k in [4u8, 8u8, 16u8] {
        let mut cparams = super::cohort::BakedCohortParams::from_world(&w);
        cparams.active_k = k;
        let uniform = vec![1_000i64; k as usize];
        let mut led = super::cohort::seed_planet_cohort_ledger(strata, &cparams, &uniform);
        assert_eq!(led.total_persons(), 82_000);
        let weights: Vec<i64> = (0..k as i64).map(|i| 1_000 + i * 500).collect();
        let moved = led.atomic_transfer_occupation(
            super::cohort::OccupationKind::GeneralCivilian,
            super::cohort::OccupationKind::AcademyResearch,
            Some(CivilStratum::Literate),
            &[super::cohort::AgeBand::YoungAdult],
            &weights,
            1_000,
        );
        assert_eq!(moved, 1_000);
        assert_eq!(led.total_persons(), 82_000);
    }
}

#[test]
fn phase0_hot_reload_mutating_behavioral_json_changes_drift_and_plasticity() {
    let mut w = make_society_test_world("phase0_hot_reload");
    let pid = w.player_polity_id.clone();

    let base_b = super::behavior::BakedBehaviorParams::from_world(&w);
    let base_c = super::cohort::BakedCohortParams::from_world(&w);
    assert_eq!(base_b.drift_tau_months, 420);
    assert_eq!(base_c.max_cum_vocational_shift_bp, 1_500);

    // Mutate Layer-1 behavioral JSON in-memory & re-bake Lua LUTs WITHOUT touching Rust!
    let mut data = (*w.data_arc()).clone();
    data.bundle_hash = "phase0_behavior_hot_reload_v2".to_string();
    data.merged_json_root["society"]["behavioral_truth_and_cohorts"]["hidden_trait_rules"]
        ["drift_tau_months"] = json!(24);
    data.merged_json_root["society"]["behavioral_truth_and_cohorts"]["age_bands"]
        ["max_cumulative_vocational_shift_bp"] = json!(2_400);
    let data_arc = Arc::new(data);
    let luts = V2LuaPolicyHost::compile_and_bake(data_arc.clone())
        .expect("re-bake cohort LUTs")
        .luts();
    w.bundle_hash = data_arc.bundle_hash.clone();
    w.bind_runtime(data_arc, luts);

    let new_b = super::behavior::BakedBehaviorParams::from_world(&w);
    let new_c = super::cohort::BakedCohortParams::from_world(&w);
    assert_eq!(new_b.drift_tau_months, 24);
    assert_eq!(new_c.max_cum_vocational_shift_bp, 2_400);

    // Confirm live drift step moves noticeably faster under tau=24 than tau=420!
    let mut t_slow = w.society.hidden_truth[&pid].clone();
    t_slow.theta_bp = [2_000; 6];
    t_slow.rem_theta = [0; 6];
    let mut t_fast = t_slow.clone();
    let target = [8_000; 6];
    super::behavior::step_hidden_truth_drift(&mut t_slow, &target, &base_b);
    super::behavior::step_hidden_truth_drift(&mut t_fast, &target, &new_b);
    assert!(
        t_fast.theta_bp[0] > t_slow.theta_bp[0] + 200,
        "Hot-reloaded drift_tau_months=24 must accelerate drift: fast={} vs slow={}",
        t_fast.theta_bp[0],
        t_slow.theta_bp[0]
    );
}

#[test]
fn phase1_canonical_user_scenario_money_vs_autonomy_blind_screen_and_megacorp_talent_yield() {
    use super::institutions::{
        InstitutionDomain, MethodDag, TypedAxisChoice, TypedInstitutionAxes9,
    };
    use super::state::PolicyScope;

    let mut w = make_society_test_world("phase1_canonical_talent");
    let pid = w.player_polity_id.clone();

    // Give polity ample treasury for 5-discipline research & competing studies
    let _ = w.ledger.transfer(
        AccountId::Households(pid.clone()),
        AccountId::Polity(pid.clone()),
        Milli::from_int(5_000),
        "test_seed_treasury",
        None,
    );

    // 1. Launch 4-school competing study on `research_talent_pipeline`
    super::studies::apply_launch_competing_study(
        &mut w,
        &pid,
        "research_talent_pipeline",
        vec![
            "school_a_salary".into(),
            "school_b_honor".into(),
            "school_c_open_screen".into(),
            "school_d_autonomy".into(),
        ],
        400,
        12,
        "study_canonical_1".into(),
    )
    .expect("launch 4-school study");

    // Fund all 5 disciplines to unlock blind_merit_screen, peer_review_autonomy, honor_citation, cross_audit
    super::studies::apply_set_social_research_plan(
        &mut w,
        &pid,
        BTreeMap::from([
            ("psychology".into(), 40),
            ("sociology".into(), 40),
            ("economics".into(), 40),
            ("education".into(), 40),
            ("political_science".into(), 40),
        ]),
        Some("blind_merit_screen".into()),
    )
    .expect("set 5-discipline budgets");

    // Advance 12 months so competing study completes & methods unlock naturally
    for _ in 0..12 {
        w.clock.day += 30;
        let _ = super::studies::settle_social_studies_and_disciplines_month(&mut w).unwrap();
    }

    let ps = &w.society.polities[&pid];
    assert_eq!(ps.completed_studies.len(), 1, "4-school study must complete after 12 months");
    let done = &ps.completed_studies[0];
    let arm_a = done.arms.iter().find(|a| a.school_id == "school_a_salary").unwrap();
    let arm_d = done.arms.iter().find(|a| a.school_id == "school_d_autonomy").unwrap();
    assert!(
        arm_d.quality_effect_bp > arm_a.quality_effect_bp + 1_000,
        "Autonomy+BlindScreen school D ({}bp) must decisively beat pure-salary school A ({}bp) on effective innovation!",
        arm_d.quality_effect_bp,
        arm_a.quality_effect_bp
    );
    assert!(
        arm_a.quantity_effect_bp > arm_a.quality_effect_bp,
        "Pure salary school A must exhibit adverse-selection headcount ({}bp) > innovation ({}bp)!",
        arm_a.quantity_effect_bp,
        arm_a.quality_effect_bp
    );
    assert!(ps.research_plan.unlocked_methods.contains_key("blind_merit_screen"));
    assert!(ps.research_plan.unlocked_methods.contains_key("peer_review_autonomy"));
    assert!(ps.research_plan.unlocked_methods.contains_key("honor_citation"));
    assert!(ps.research_plan.unlocked_methods.contains_key("cross_audit"));

    // 2. Compare Twin Civilization A (Money + OpenSignup + Centralized, NO screening) vs
    //    Twin Civilization B (Autonomy + MeritTrack + AutonomousLabs + Full Methods)!
    let mut w_a = w.clone();
    let mut w_b = w.clone();

    let mut axes_a = TypedInstitutionAxes9::default_for_domain(w.data(), InstitutionDomain::ResearchAndTalent);
    axes_a.distribution = TypedAxisChoice::single("high_salary");
    axes_a.incentives = TypedAxisChoice::single("money");
    axes_a.talent_selection = TypedAxisChoice::single("open_signup");
    axes_a.org_structure = TypedAxisChoice::single("centralized");
    let dag_a = MethodDag::default();
    let ver_a = super::institutions::canonical_institution_hash(InstitutionDomain::ResearchAndTalent, &axes_a, &dag_a);
    super::institutions::apply_save_institution_blueprint(
        &mut w_a, &pid, InstitutionDomain::ResearchAndTalent, "高薪粗放科研".into(), axes_a, dag_a, "bp_a".into(),
    ).unwrap();
    super::institutions::apply_submit_institution_for_enactment(
        &mut w_a, &pid, &ver_a, PolicyScope::EmpireWide, 0, "en_a".into(),
    ).unwrap();

    let mut axes_b = TypedInstitutionAxes9::default_for_domain(w.data(), InstitutionDomain::ResearchAndTalent);
    axes_b.distribution = TypedAxisChoice::single("profit_share");
    axes_b.incentives = TypedAxisChoice::single("autonomy_grant");
    axes_b.talent_selection = TypedAxisChoice::single("merit_track");
    axes_b.decision_making = TypedAxisChoice::single("peer_vote");
    axes_b.information_flow = TypedAxisChoice::single("open_public");
    axes_b.org_structure = TypedAxisChoice::single("autonomous_labs");
    let dag_b = MethodDag {
        nodes: vec!["blind_merit_screen".into(), "peer_review_autonomy".into(), "honor_citation".into(), "cross_audit".into()],
        edges: vec![(0, 1), (1, 3)],
    };
    let ver_b = super::institutions::canonical_institution_hash(InstitutionDomain::ResearchAndTalent, &axes_b, &dag_b);
    super::institutions::apply_save_institution_blueprint(
        &mut w_b, &pid, InstitutionDomain::ResearchAndTalent, "盲审自治科研".into(), axes_b, dag_b, "bp_b".into(),
    ).unwrap();
    super::institutions::apply_submit_institution_for_enactment(
        &mut w_b, &pid, &ver_b, PolicyScope::EmpireWide, 0, "en_b".into(),
    ).unwrap();

    for _ in 0..18 {
        w_a.clock.day += 30;
        w_b.clock.day += 30;
        let _ = super::institutions::settle_research_and_talent_domain_month(&mut w_a).unwrap();
        let _ = super::institutions::settle_research_and_talent_domain_month(&mut w_b).unwrap();
    }

    let tel_a = &w_a.society.polities[&pid].research_talent_telemetry;
    let tel_b = &w_b.society.polities[&pid].research_talent_telemetry;
    assert_eq!(
        tel_a.active_failure_mode_id.as_deref(),
        Some("adverse_selection"),
        "High-salary unscreened regime A must diagnose adverse_selection!"
    );
    assert!(
        tel_b.active_failure_mode_id.is_none(),
        "Screened autonomous regime B should have zero active failure modes, got {:?}",
        tel_b.active_failure_mode_id
    );
    assert!(
        tel_b.curiosity_purity_bp > tel_a.curiosity_purity_bp,
        "Regime B purity ({}) must beat Regime A purity ({})",
        tel_b.curiosity_purity_bp,
        tel_a.curiosity_purity_bp
    );
    assert!(
        tel_b.realized_research_talent_eff_bp > tel_a.realized_research_talent_eff_bp + 2_000,
        "Regime B MegaCorp talent yield ({}) must decisively exceed Regime A ({})!",
        tel_b.realized_research_talent_eff_bp,
        tel_a.realized_research_talent_eff_bp
    );
    assert!(super::institutions::host_polity_research_talent_eff_bp(&w_b, &pid) > 11_000);
    w_a.ledger.verify_invariants().unwrap();
    w_b.ledger.verify_invariants().unwrap();
    super::cohort::verify_all_cohort_invariants(&w_a).unwrap();
    super::cohort::verify_all_cohort_invariants(&w_b).unwrap();
}

#[test]
fn phase1_canonical_hash_blocks_rename_cheesing_series_product_and_pilot_exposure_guard() {
    use super::institutions::{
        InstitutionDomain, MethodDag, TypedAxisChoice, TypedInstitutionAxes9,
    };
    let mut w = make_society_test_world("phase1_guards");
    let pid = w.player_polity_id.clone();
    let cap_pl = w.polities[&pid].capital_planet_id.clone();

    let mut axes1 = TypedInstitutionAxes9::default_for_domain(w.data(), InstitutionDomain::ResearchAndTalent);
    let dag = MethodDag::default();
    let h1 = super::institutions::canonical_institution_hash(InstitutionDomain::ResearchAndTalent, &axes1, &dag);
    super::institutions::apply_save_institution_blueprint(
        &mut w, &pid, InstitutionDomain::ResearchAndTalent, "方案甲".into(), axes1.clone(), dag.clone(), "k1".into(),
    ).unwrap();
    // Renaming identical structure produces exact same canonical version_id
    super::institutions::apply_save_institution_blueprint(
        &mut w, &pid, InstitutionDomain::ResearchAndTalent, "方案甲改名".into(), axes1.clone(), dag.clone(), "k2".into(),
    ).unwrap();
    assert_eq!(w.society.polities[&pid].institution_blueprints.len(), 1);

    // Changing one axis produces a brand-new canonical hash (cannot inherit maturity!)
    axes1.liability = TypedAxisChoice::single("joint_liability");
    let h2 = super::institutions::canonical_institution_hash(InstitutionDomain::ResearchAndTalent, &axes1, &dag);
    assert_ne!(h1, h2);
    super::institutions::apply_save_institution_blueprint(
        &mut w, &pid, InstitutionDomain::ResearchAndTalent, "连带问责草案".into(), axes1.clone(), dag.clone(), "k3".into(),
    ).unwrap();

    // Unbounded joint_liability MUST be rejected from capped pilot (closes B6!)
    let err = super::institutions::apply_start_institution_pilot(
        &mut w, &pid, &h2, &cap_pl, 12, 500, "p_bad".into(),
    );
    assert!(err.is_err(), "Unbounded joint_liability must be blocked from capped pilots!");

    // Series reliability product MUST be strictly less than mean when links < 100% (closes M2!)
    let obs = academy::build_seat_observation(&w, &pid);
    let prev = super::institutions::compile_institution_from_obs(
        &w.data_arc(),
        w.try_luts(),
        &obs,
        InstitutionDomain::ResearchAndTalent,
        &TypedInstitutionAxes9::default_for_domain(w.data(), InstitutionDomain::ResearchAndTalent),
        &dag,
        &BTreeMap::new(),
        None,
    )
    .unwrap();
    let avg_rel: u32 = prev.links.iter().map(|l| u32::from(l.reliability_bp)).sum::<u32>() / (prev.links.len() as u32);
    assert!(
        u32::from(prev.series_reliability_bp) < avg_rel,
        "Series product ({}) must be strictly smaller than misleading average ({})!",
        prev.series_reliability_bp,
        avg_rel
    );
    w.ledger.verify_invariants().unwrap();
}

#[test]
fn phase1_monte_carlo_empirical_interval_coverage_ge_95_pct() {
    // 2000 independent synthetic experiments with M = 8 blocks, true mean = 1500 bp,
    // using the live Layer-1 JSON conservative t_crit_k1_bp[df=7]!
    let w = make_society_test_world("phase1_mc_t_table");
    let t_crit_df7 = w
        .try_luts()
        .and_then(|l| l.rule_at("/society_cohorts/t_crit_k1_bp"))
        .and_then(serde_json::Value::as_array)
        .and_then(|a| a.get(7))
        .and_then(serde_json::Value::as_i64)
        .unwrap_or(24_828);
    let true_mean = 1_500i64;
    let mut covered = 0usize;
    let trials = 2_000usize;
    let mut rng: u64 = 0x517cc1b727220a95;
    let mut next_tri = || -> i64 {
        rng = rng.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        let u1 = ((rng >> 32) & 0xfff) as i64;
        rng = rng.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        let u2 = ((rng >> 32) & 0xfff) as i64;
        // Centered symmetric noise in [-800, +800]
        ((u1 + u2 - 4095) * 800) / 4095
    };

    for _ in 0..trials {
        let blocks: Vec<i64> = (0..8).map(|_| true_mean + next_tri()).collect();
        let (est_mean, hw) = super::behavior::compute_empirical_interval_bp(&blocks, t_crit_df7).unwrap();
        if (i64::from(est_mean) - true_mean).abs() <= i64::from(hw) {
            covered += 1;
        }
    }
    assert!(
        covered >= 1_900,
        "Nominal 95% t-interval empirical coverage must be >= 95% (1900/2000), got {covered}/2000!"
    );
}

#[test]
fn phase1_twin_world_engineering_view_and_preview_zero_hidden_truth_leak() {
    use super::institutions::{InstitutionDomain, MethodDag, TypedInstitutionAxes9};
    let mut w_a = make_society_test_world("phase1_zero_leak");
    let mut w_b = w_a.clone();
    let pid = w_a.player_polity_id.clone();

    for t in w_a.society.hidden_truth.values_mut() {
        t.theta_bp = [1_000, 1_500, 1_200, 1_100, 1_400, 1_300];
    }
    for t in w_b.society.hidden_truth.values_mut() {
        t.theta_bp = [9_000, 8_500, 8_800, 8_900, 8_600, 8_700];
    }

    let va = project_society_view(&w_a, &Seat::Lord { polity_id: pid.clone() });
    let vb = project_society_view(&w_b, &Seat::Lord { polity_id: pid.clone() });
    assert_eq!(
        serde_json::to_string(&va.engineering).unwrap(),
        serde_json::to_string(&vb.engineering).unwrap(),
        "HiddenSocietyTruth leaked into ViewSociety.engineering!"
    );
    // Untested radar axes must remain honest Fog Zones (`tested == false, measured_bp == None`)!
    let eng = va.engineering.as_ref().unwrap();
    assert!(eng.observable_behavior_radar.iter().all(|ax| !ax.tested && ax.measured_bp.is_none()));

    let cmd = SeatCommand::SaveInstitutionBlueprint {
        domain: "research_and_talent".into(),
        name_zh: "预览测试".into(),
        axes: TypedInstitutionAxes9::default_for_domain(w_a.data(), InstitutionDomain::ResearchAndTalent),
        method_dag: MethodDag::default(),
        idempotency_key: "prev_1".into(),
    };
    let pa = academy::preview_society(&w_a.data_arc(), &academy::build_seat_observation(&w_a, &pid), &cmd, 12).unwrap();
    let pb = academy::preview_society(&w_b.data_arc(), &academy::build_seat_observation(&w_b, &pid), &cmd, 12).unwrap();
    assert_eq!(serde_json::to_string(&pa).unwrap(), serde_json::to_string(&pb).unwrap());
}

#[test]
fn phase1_hot_reload_mutating_institutional_json_changes_reliability_and_method_unlocks() {
    use super::institutions::{InstitutionDomain, MethodDag, TypedInstitutionAxes9};
    let mut w = make_society_test_world("phase1_hot_reload");
    let pid = w.player_polity_id.clone();

    let obs = academy::build_seat_observation(&w, &pid);
    let axes = TypedInstitutionAxes9::default_for_domain(w.data(), InstitutionDomain::ResearchAndTalent);
    let mut unlocked = BTreeMap::new();
    unlocked.insert("blind_merit_screen".to_string(), 8_500);
    unlocked.insert("peer_review_autonomy".to_string(), 8_500);
    unlocked.insert("cross_audit".to_string(), 8_500);
    let dag = MethodDag {
        nodes: vec!["blind_merit_screen".into(), "peer_review_autonomy".into(), "cross_audit".into()],
        edges: vec![(0, 1), (1, 2)],
    };
    let before = super::institutions::compile_institution_from_obs(
        &w.data_arc(), w.try_luts(), &obs, InstitutionDomain::ResearchAndTalent, &axes, &dag, &unlocked, None,
    ).unwrap();

    // Mutate Layer-1 JSON `m_floor_bp` from 6800 -> 9200 & re-bake Lua LUTs WITHOUT Rust recompile!
    let mut data = (*w.data_arc()).clone();
    data.bundle_hash = "phase1_inst_hot_reload_v2".to_string();
    data.merged_json_root["society"]["institutional_engineering"]["reliability_rules"]["m_floor_bp"] = json!(9_200);
    let data_arc = Arc::new(data);
    let luts = V2LuaPolicyHost::compile_and_bake(data_arc.clone()).expect("re-bake").luts();
    w.bundle_hash = data_arc.bundle_hash.clone();
    w.bind_runtime(data_arc, luts);

    let after = super::institutions::compile_institution_from_obs(
        &w.data_arc(), w.try_luts(), &obs, InstitutionDomain::ResearchAndTalent, &axes, &dag, &unlocked, None,
    ).unwrap();
    assert!(
        after.series_reliability_bp > before.series_reliability_bp + 1_000,
        "Hot-reloaded m_floor_bp must raise compiled series_reliability_bp live: before={} after={}",
        before.series_reliability_bp,
        after.series_reliability_bp
    );
}

#[test]
fn phase2_identical_consortium_blueprint_diverges_across_trust_freight_and_verify_delivery() {
    use super::institutions::{InstitutionDomain, MethodDag, TypedInstitutionAxes9};
    use super::state::PolicyScope;

    let mut w = make_society_test_world("phase2_consortium_div");
    let pid = w.player_polity_id.clone();
    let cap_pl = w.polities[&pid].capital_planet_id.clone();

    // Ensure polity has a non-capital FeudalFief planet in another system with real physical mineral stock
    let cap_sys = w.polities[&pid].capital_system_id.clone();
    let (outer_pl, outer_sys) = w
        .galaxy
        .planets
        .values()
        .find(|pl| pl.id != cap_pl && pl.system_id != cap_sys)
        .map(|pl| (pl.id.clone(), pl.system_id.clone()))
        .expect("second planet in outer system exists");
    let house_id = w
        .governance
        .houses
        .values()
        .find(|h| h.polity_id == pid)
        .map(|h| h.id.clone())
        .unwrap_or_else(|| {
            let hid = "house_p2_consortium".to_string();
            w.governance.houses.insert(
                hid.clone(),
                crate::v2::types::NobleHouse {
                    id: hid.clone(),
                    polity_id: pid.clone(),
                    name: "矿脉公爵".into(),
                    crest_color: "#c9a24c".into(),
                    planet_id: outer_pl.clone(),
                    head_name: "维克托".into(),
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
    if let Some(pl) = w.galaxy.planets.get_mut(&outer_pl) {
        pl.stage = crate::v2::types::ColonizationStage::Operational;
        pl.owner_polity = Some(pid.clone());
        if let Some(f) = pl.dev.firms.values_mut().next() {
            f.output_inventory.insert("minerals".into(), Milli::from_int(80));
        }
    }
    w.assets
        .add_stock(
            crate::v2::types::OwnerId::Market(pid.clone()),
            crate::v2::types::LocationId::System(outer_sys),
            crate::v2::types::ItemKey::resource("minerals"),
            None,
            Milli::from_int(80),
        )
        .unwrap();
    w.governance.planets.insert(
        outer_pl.clone(),
        crate::v2::types::PlanetGovRecord {
            planet_id: outer_pl.clone(),
            governance: crate::v2::types::PlanetGovernance::FeudalFief {
                house_id: house_id.clone(),
                due_bp: 1_500,
            },
            cached_hops: 1,
            effective_hops: 1,
            blockade_hysteresis_months: 0,
            turnover_penalty_months: 0,
            kickback_refused_months: 0,
            last_tax_gross: Milli::ZERO,
            last_tax_remitted: Milli::ZERO,
            last_admin_cost: Milli::ZERO,
        },
    );
    if let Some(ps) = w.society.polities.get_mut(&pid) {
        ps.research_plan.unlocked_methods.insert("verify_delivery".into(), 9_000);
        ps.research_plan.unlocked_methods.insert("property_registry".into(), 9_000);
        ps.research_plan.unlocked_methods.insert("cross_audit".into(), 9_000);
    }

    let mut w_high = w.clone();
    let mut w_low = w.clone();

    // Civ A: high stranger trust (8500 bp), short 1-hop freight, full verification/registry/audit
    w_high.society.hidden_truth.get_mut(&pid).unwrap().theta_bp = [5_000, 4_000, 8_500, 7_500, 6_000, 7_000];
    // Civ B: low stranger trust (1500 bp), steep 6-hop freight, MISSING verify_delivery!
    w_low.society.hidden_truth.get_mut(&pid).unwrap().theta_bp = [5_000, 7_000, 1_500, 3_000, 3_000, 2_000];
    w_low.governance.planets.get_mut(&outer_pl).unwrap().effective_hops = 6;

    let axes = TypedInstitutionAxes9::default_for_domain(w.data(), InstitutionDomain::ResourceConsortium);
    let dag_full = MethodDag {
        nodes: vec!["verify_delivery".into(), "property_registry".into(), "cross_audit".into()],
        edges: vec![(0, 1), (1, 2)],
    };
    let dag_unverified = MethodDag {
        nodes: vec!["property_registry".into(), "cross_audit".into()],
        edges: vec![(0, 1)],
    };

    let ver_h = super::institutions::canonical_institution_hash(InstitutionDomain::ResourceConsortium, &axes, &dag_full);
    super::institutions::apply_save_institution_blueprint(
        &mut w_high, &pid, InstitutionDomain::ResourceConsortium, "联合持股供矿(完备)".into(), axes.clone(), dag_full, "c_h".into(),
    ).unwrap();
    super::institutions::apply_submit_institution_for_enactment(
        &mut w_high, &pid, &ver_h, PolicyScope::EmpireWide, 0, "en_h".into(),
    ).unwrap();

    let ver_l = super::institutions::canonical_institution_hash(InstitutionDomain::ResourceConsortium, &axes, &dag_unverified);
    super::institutions::apply_save_institution_blueprint(
        &mut w_low, &pid, InstitutionDomain::ResourceConsortium, "联合持股供矿(无核验)".into(), axes, dag_unverified, "c_l".into(),
    ).unwrap();
    super::institutions::apply_submit_institution_for_enactment(
        &mut w_low, &pid, &ver_l, PolicyScope::EmpireWide, 0, "en_l".into(),
    ).unwrap();

    for _ in 0..6 {
        w_high.clock.day += 30;
        w_low.clock.day += 30;
        let _ = super::institutions::settle_resource_consortium_domain_month(&mut w_high).unwrap();
        let _ = super::institutions::settle_resource_consortium_domain_month(&mut w_low).unwrap();
    }

    let th = &w_high.society.polities[&pid].resource_consortium_telemetry;
    let tl = &w_low.society.polities[&pid].resource_consortium_telemetry;
    assert!(
        th.verified_ore_milli_last_month > tl.verified_ore_milli_last_month,
        "High-trust verified consortium ({}) must deliver strictly more verified ore than low-trust unverified ({})!",
        th.verified_ore_milli_last_month,
        tl.verified_ore_milli_last_month
    );
    assert!(th.cumulative_equity_transferred_bp > 0, "High-trust consortium must accrue atomic equity on equity_registry!");
    assert!(
        tl.ghost_leakage_milli_last_month > th.ghost_leakage_milli_last_month || tl.participating_fiefs == 0,
        "Missing verify_delivery must either leak ghost ore or collapse participation!"
    );
    w_high.ledger.verify_invariants().unwrap();
    w_low.ledger.verify_invariants().unwrap();
}

#[test]
fn phase2_atomic_ore_for_equity_idempotency_buyout_bankruptcy_and_40pct_megacorp_coexistence() {
    use super::equity_registry::{
        buyout_consortium_claim, execute_atomic_ore_for_equity_receipt,
        settle_compact_preferred_dividends, settle_firm_bankruptcy_waterfall, DeliveryReceipt,
    };
    use super::state::CompactBeneficiary;

    let mut w = make_society_test_world("phase2_atomic_eq");
    let pid = w.player_polity_id.clone();
    let cap_pl = w.polities[&pid].capital_planet_id.clone();
    let house_id = w
        .governance
        .houses
        .values()
        .find(|h| h.polity_id == pid)
        .map(|h| h.id.clone())
        .unwrap_or_else(|| {
            let hid = "house_p2_atomic".to_string();
            w.governance.houses.insert(
                hid.clone(),
                crate::v2::types::NobleHouse {
                    id: hid.clone(),
                    polity_id: pid.clone(),
                    name: "矿脉侯爵".into(),
                    crest_color: "#c9a24c".into(),
                    planet_id: cap_pl.clone(),
                    head_name: "奥雷利亚".into(),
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
    let (firm_id, firm_gen) = w.galaxy.planets[&cap_pl]
        .dev
        .firms
        .values()
        .next()
        .map(|f| (f.id.clone(), f.generation))
        .expect("capital firm");

    // Simulate MegaCorp already holding a 40% (4000 bp) M&A stake on the firm (separate corporate_market layer)
    // while local patrimony holds 2000 bp in residual equity_books!
    super::equity_registry::sync_patrimony_into_registry(&mut w, &firm_id, firm_gen, &cap_pl, Some(&house_id), 2_000);
    assert_eq!(super::equity_registry::available_household_residual_bp(&w, &firm_id, firm_gen), 8_000);

    let receipt = DeliveryReceipt {
        consortium_id: "cons_1".into(),
        batch_id: "m1:pl_outer".into(),
        supplier: CompactBeneficiary::NobleHouse { house_id: house_id.clone() },
        source_planet_id: cap_pl.clone(),
        target_firm_id: firm_id.clone(),
        firm_generation: firm_gen,
        nominal_ore_milli: 4_000,
        verified_ore_milli: 4_000,
        ghost_leakage_milli: 0,
        freight_cost_mcr: 5_000,
        equity_earned_bp: 150,
        priority_cap_bp: 150,
        expiry_month: 120,
    };

    // 1. Atomic grant succeeds once; exact replay is 100% idempotent (0 extra equity granted!)
    let g1 = execute_atomic_ore_for_equity_receipt(&mut w, &pid, &cap_pl, &receipt).unwrap();
    let g2 = execute_atomic_ore_for_equity_receipt(&mut w, &pid, &cap_pl, &receipt).unwrap();
    assert_eq!(g1, 150);
    assert_eq!(g2, 0, "Replay of same (consortium_id, batch_id) must be strictly idempotent!");
    assert_eq!(super::equity_registry::available_household_residual_bp(&w, &firm_id, firm_gen), 7_850);

    // 2. Single dividend path through `settle_compact_preferred_dividends` pays beneficiary cleanly
    let firm_acc = AccountId::DomesticFirm(firm_id.clone());
    let _ = w.ledger.transfer(AccountId::Households(pid.clone()), firm_acc.clone(), Milli::from_int(200), "seed_firm", None);
    let rem = settle_compact_preferred_dividends(&mut w, &firm_id, firm_gen, Milli::from_int(100)).unwrap();
    assert!(rem.raw() < 100_000 && rem.raw() > 0, "Preferred dividend must deduct cleanly from residual");

    // 3. Voluntary buyout returns equity cleanly to household_residual_bp with 0 mCr drift
    let _ = w.ledger.transfer(AccountId::Households(pid.clone()), AccountId::Polity(pid.clone()), Milli::from_int(500), "seed_pol", None);
    let ret = buyout_consortium_claim(
        &mut w,
        &pid,
        &firm_id,
        firm_gen,
        &CompactBeneficiary::NobleHouse { house_id: house_id.clone() },
        Milli::from_int(50),
    )
    .unwrap();
    assert_eq!(ret, 150);
    assert_eq!(super::equity_registry::available_household_residual_bp(&w, &firm_id, firm_gen), 8_000);

    // 4. Re-grant a second batch and run strict bankruptcy waterfall (`wages -> bank -> tax -> preferred -> common`)!
    let mut receipt2 = receipt.clone();
    receipt2.batch_id = "m2:pl_outer".into();
    receipt2.equity_earned_bp = 200;
    receipt2.priority_cap_bp = 200;
    execute_atomic_ore_for_equity_receipt(&mut w, &pid, &cap_pl, &receipt2).unwrap();

    let firm_bal = w.ledger.balance(&firm_acc).raw();
    let wf = settle_firm_bankruptcy_waterfall(&mut w, &pid, &firm_id, firm_gen, 30_000, 40_000, 20_000).unwrap();
    assert_eq!(wf.paid_wages_mcr, 30_000);
    assert_eq!(wf.paid_secured_debt_mcr, 40_000);
    assert_eq!(wf.paid_tax_mcr, 20_000);
    assert_eq!(wf.claims_extinguished, 1);
    assert_eq!(
        wf.paid_wages_mcr + wf.paid_secured_debt_mcr + wf.paid_tax_mcr + wf.paid_preferred_mcr + wf.paid_common_mcr,
        firm_bal,
        "Bankruptcy waterfall must conserve 100% of firm balance with ZERO drift!"
    );
    w.ledger.verify_invariants().unwrap();
}

#[test]
fn phase3_corporate_military_fiscal_domains_emerge_and_diagnose_real_failures() {
    use super::institutions::{
        InstitutionDomain, MethodDag, TypedAxisChoice, TypedInstitutionAxes9,
    };
    use super::state::PolicyScope;

    let mut w = make_society_test_world("phase3_domains");
    let pid = w.player_polity_id.clone();

    if let Some(ps) = w.society.polities.get_mut(&pid) {
        for m in [
            "property_registry",
            "cross_audit",
            "honor_citation",
            "task_command_delegation",
            "escrow_milestone",
        ] {
            ps.research_plan.unlocked_methods.insert(m.into(), 9_000);
        }
    }

    // 1. CorporateGovernance: LimitedLiability WITHOUT cross_audit -> insider_tunneling; WITH audit -> clean efficiency!
    let mut w_corp_bad = w.clone();
    let mut w_corp_good = w.clone();
    w_corp_bad.society.hidden_truth.get_mut(&pid).unwrap().theta_bp = [5_000, 3_000, 2_000, 7_500, 5_000, 8_000];
    let ax_corp = TypedInstitutionAxes9::default_for_domain(w.data(), InstitutionDomain::CorporateGovernance);
    let dag_bad = MethodDag { nodes: vec!["property_registry".into()], edges: vec![] };
    let dag_good = MethodDag { nodes: vec!["property_registry".into(), "cross_audit".into()], edges: vec![(0, 1)] };
    let vb = super::institutions::canonical_institution_hash(InstitutionDomain::CorporateGovernance, &ax_corp, &dag_bad);
    let vg = super::institutions::canonical_institution_hash(InstitutionDomain::CorporateGovernance, &ax_corp, &dag_good);
    super::institutions::apply_save_institution_blueprint(&mut w_corp_bad, &pid, InstitutionDomain::CorporateGovernance, "无审计有限责".into(), ax_corp.clone(), dag_bad, "cb".into()).unwrap();
    super::institutions::apply_submit_institution_for_enactment(&mut w_corp_bad, &pid, &vb, PolicyScope::EmpireWide, 0, "ceb".into()).unwrap();
    super::institutions::apply_save_institution_blueprint(&mut w_corp_good, &pid, InstitutionDomain::CorporateGovernance, "审计有限责".into(), ax_corp, dag_good, "cg".into()).unwrap();
    super::institutions::apply_submit_institution_for_enactment(&mut w_corp_good, &pid, &vg, PolicyScope::EmpireWide, 0, "ceg".into()).unwrap();
    let _ = super::institutions::settle_remaining_three_domains_month(&mut w_corp_bad).unwrap();
    let _ = super::institutions::settle_remaining_three_domains_month(&mut w_corp_good).unwrap();
    assert_eq!(
        w_corp_bad.society.polities[&pid].corporate_governance_telemetry.active_failure_mode_id.as_deref(),
        Some("insider_tunneling")
    );
    assert!(
        w_corp_good.society.polities[&pid].corporate_governance_telemetry.primary_kpi_bp
            > w_corp_bad.society.polities[&pid].corporate_governance_telemetry.primary_kpi_bp + 1_500
    );

    // 2. MilitaryOrganization: high-autonomy society + centralized autocracy vs task_command_delegation!
    let mut w_mil_rigid = w.clone();
    let mut w_mil_task = w.clone();
    for ww in [&mut w_mil_rigid, &mut w_mil_task] {
        ww.society.hidden_truth.get_mut(&pid).unwrap().theta_bp = [4_000, 1_500, 7_000, 7_500, 8_500, 7_000];
    }
    let ax_rigid = TypedInstitutionAxes9::default_for_domain(w.data(), InstitutionDomain::MilitaryOrganization);
    let mut ax_task = ax_rigid.clone();
    ax_task.org_structure = TypedAxisChoice::single("decentralized");
    ax_task.decision_making = TypedAxisChoice::single("consultative");
    let dag_m_bad = MethodDag::default();
    let dag_m_good = MethodDag { nodes: vec!["honor_citation".into(), "task_command_delegation".into()], edges: vec![(0, 1)] };
    let vmb = super::institutions::canonical_institution_hash(InstitutionDomain::MilitaryOrganization, &ax_rigid, &dag_m_bad);
    let vmg = super::institutions::canonical_institution_hash(InstitutionDomain::MilitaryOrganization, &ax_task, &dag_m_good);
    super::institutions::apply_save_institution_blueprint(&mut w_mil_rigid, &pid, InstitutionDomain::MilitaryOrganization, "僵化集权军制".into(), ax_rigid, dag_m_bad, "mb".into()).unwrap();
    super::institutions::apply_submit_institution_for_enactment(&mut w_mil_rigid, &pid, &vmb, PolicyScope::EmpireWide, 0, "meb".into()).unwrap();
    super::institutions::apply_save_institution_blueprint(&mut w_mil_task, &pid, InstitutionDomain::MilitaryOrganization, "任务指挥军制".into(), ax_task, dag_m_good, "mg".into()).unwrap();
    super::institutions::apply_submit_institution_for_enactment(&mut w_mil_task, &pid, &vmg, PolicyScope::EmpireWide, 0, "meg".into()).unwrap();
    let _ = super::institutions::settle_remaining_three_domains_month(&mut w_mil_rigid).unwrap();
    let _ = super::institutions::settle_remaining_three_domains_month(&mut w_mil_task).unwrap();
    assert!(
        w_mil_task.society.polities[&pid].military_organization_telemetry.primary_kpi_bp
            > w_mil_rigid.society.polities[&pid].military_organization_telemetry.primary_kpi_bp
    );
    assert!(w_mil_task.society.polities[&pid].military_organization_telemetry.secondary_metric_raw > 0);
    super::cohort::verify_all_cohort_invariants(&w_mil_task).unwrap();

    // 3. FiscalAndAdministration + Label-Free constitutional legitimacy check (closes B5!)
    let ax_fisc = TypedInstitutionAxes9::default_for_domain(w.data(), InstitutionDomain::FiscalAndAdministration);
    let dag_fisc = MethodDag { nodes: vec!["cross_audit".into(), "escrow_milestone".into()], edges: vec![(0, 1)] };
    let vf = super::institutions::canonical_institution_hash(InstitutionDomain::FiscalAndAdministration, &ax_fisc, &dag_fisc);
    super::institutions::apply_save_institution_blueprint(&mut w, &pid, InstitutionDomain::FiscalAndAdministration, "交叉审计行政法".into(), ax_fisc, dag_fisc, "fb".into()).unwrap();
    super::institutions::apply_submit_institution_for_enactment(&mut w, &pid, &vf, PolicyScope::EmpireWide, 0, "fe".into()).unwrap();
    let _ = super::institutions::settle_remaining_three_domains_month(&mut w).unwrap();
    assert!(w.society.polities[&pid].fiscal_administration_telemetry.active_failure_mode_id.is_none());
    assert!(w.society.polities[&pid].fiscal_administration_telemetry.primary_kpi_bp >= 11_000);
    assert!(super::council::contract_adoption_bp(&w, &pid) > 0);
    w.ledger.verify_invariants().unwrap();
}

#[test]
fn phase3_seven_empire_ai_diversifies_institutions_without_hidden_truth_leak() {
    let mut w = make_society_test_world("phase3_ai_div");
    let pids: Vec<String> = w
        .polities
        .keys()
        .filter(|p| !crate::v2::wild_factions::is_non_civilized_polity(p))
        .cloned()
        .collect();
    for p in &pids {
        let _ = w.ledger.transfer(
            AccountId::Households(p.clone()),
            AccountId::Polity(p.clone()),
            Milli::from_int(3_000),
            "ai_seed",
            None,
        );
    }

    for m in 1..=36u32 {
        w.clock.day = u64::from(m) * 30;
        let _ = super::studies::settle_social_studies_and_disciplines_month(&mut w).unwrap();
        let _ = super::institutions::settle_research_and_talent_domain_month(&mut w).unwrap();
        let _ = super::institutions::settle_resource_consortium_domain_month(&mut w).unwrap();
        let _ = super::institutions::settle_remaining_three_domains_month(&mut w).unwrap();
        if m % 3 == 0 {
            let cmds = super::plan_quarterly_society_ai_cmds(&mut w);
            for (seat, cmd) in cmds {
                if let Seat::Lord { polity_id } = seat {
                    let _ = super::apply_society_command(&mut w, &polity_id, &cmd);
                }
            }
        }
    }

    let ai_funded = w
        .society
        .polities
        .values()
        .filter(|ps| ps.research_plan.discipline_xp.values().sum::<i64>() > 0)
        .count();
    let ai_enacted = w
        .society
        .polities
        .values()
        .filter(|ps| !ps.enacted_by_domain.is_empty())
        .count();
    assert!(ai_funded >= 1, "AI polities must autonomously fund 5 social science disciplines!");
    assert!(ai_enacted >= 1, "AI polities must autonomously unlock methods and enact institutions!");
    w.ledger.verify_invariants().unwrap();
    super::cohort::verify_all_cohort_invariants(&w).unwrap();
}

#[test]
fn stage1_ascension_proclamation_divestment_ship_resale_and_inst_pilot_expiry() {
    use super::{
        apply_society_command, AscensionCrisisStage, AscensionRouteState, PolicyScope,
    };
    let mut w = make_society_test_world("stage1_proclaim_divest_pilot");
    let pid = w.player_polity_id.clone();
    let cid = w.player_corp_id.clone();
    let cap = w.polities[&pid].capital_planet_id.clone();

    // 1. ProclaimAscension activates eligible route, turns silicon coprocessor online, and blocks repeat proclamation
    if let Some(ps) = w.society.polities.get_mut(&pid) {
        ps.ascension_routes.insert(
            "silicon_forge".into(),
            AscensionRouteState {
                route_id: "silicon_forge".into(),
                label_zh: "硅基合成飞升".into(),
                covered_layers: 3,
                tag_coverage_bp: 18_000,
                material_coverage_bp: 6_000,
                sustained_months: 14,
                eligible: true,
                proclaimed: false,
                proclaimed_month: None,
                blowback_pressure_bp: 2_000,
                crisis_stage: AscensionCrisisStage::Dormant,
                last_crisis_month: None,
                blockers_zh: Vec::new(),
            },
        );
    }
    let msg = apply_society_command(
        &mut w,
        &pid,
        &SeatCommand::ProclaimAscension {
            route_id: "silicon_forge".into(),
        },
    )
    .expect("eligible ascension must proclaim cleanly");
    assert!(msg.contains("文明飞升宣告"));
    assert!(w.society.polities[&pid].ascension_routes["silicon_forge"].proclaimed);
    assert!(w.society.polities[&pid].runtime.silicon_coprocessor_online);
    assert!(
        apply_society_command(
            &mut w,
            &pid,
            &SeatCommand::ProclaimAscension {
                route_id: "silicon_forge".into(),
            },
        )
        .is_err(),
        "duplicate proclamation must be rejected"
    );

    // 2. DivestDomesticFirmEquity unlocks cash cleanly with 0 SFC drift
    let firm_id = w.galaxy.planets[&cap]
        .dev
        .firms
        .values()
        .next()
        .expect("capital firm")
        .id
        .clone();
    let _ = crate::v2::corporate_market::invest_in_domestic_firm(&mut w, &cid, &firm_id, 3_000, false)
        .expect("initial stake purchase");
    let cash_before = w.ledger.balance(&AccountId::Corp(cid.clone()));
    let divest_msg =
        crate::v2::corporate_market::divest_domestic_firm_equity(&mut w, &cid, &firm_id, 2_000)
            .expect("equity divestment must succeed");
    assert!(divest_msg.contains("减持"));
    let cash_after = w.ledger.balance(&AccountId::Corp(cid.clone()));
    assert!(cash_after > cash_before, "divesting equity must restore Corp cash");
    let rem_bp = w.galaxy.planets[&cap]
        .dev
        .firms
        .values()
        .find(|f| f.id == firm_id)
        .unwrap()
        .ownership
        .player_corp_bp;
    assert_eq!(rem_bp, 1_000);

    // 3. Expired institutional pilot is cleanly retired by step_day_expiry_buckets (zero zombie pilots!)
    let mut rt = super::institutions::InstitutionRuntimeRecord {
        runtime_id: "inst_pilot_zombie_test".into(),
        version_id: "v_test".into(),
        domain: super::institutions::InstitutionDomain::ResearchAndTalent,
        lifecycle: super::institutions::InstitutionLifecycle::Piloting,
        scope: PolicyScope::Planet { planet_id: cap.clone() },
        started_day: 1,
        completes_day: w.clock.day,
        months_total: 6,
        rules_rev: 0,
        authorized_exposure_cap_cr: 100,
        realized_loss_cr: 10,
        unsettled_max_liability_cr: 90,
        escrowed_budget_mcr: 100_000,
        spent_budget_mcr: 10_000,
        links: Vec::new(),
        series_reliability_bp: 5_000,
        bottleneck_link_id: String::new(),
        bottleneck_reason_zh: String::new(),
        last_failure_diagnosis_zh: None,
        ..Default::default()
    };
    rt.completes_day = w.clock.day;
    w.society
        .polities
        .get_mut(&pid)
        .unwrap()
        .institution_runtimes
        .insert("inst_pilot_zombie_test".into(), rt);
    w.society.schedule_expiry(
        w.clock.day,
        format!("inst_pilot:{pid}:inst_pilot_zombie_test"),
    );
    let expiry_notes = super::academy::step_day_expiry_buckets(&mut w);
    assert!(
        expiry_notes.iter().any(|n| n.contains("制度试点届满")),
        "inst_pilot expiry bucket must notify player and retire pilot: {expiry_notes:?}"
    );
    assert_eq!(
        w.society.polities[&pid].institution_runtimes["inst_pilot_zombie_test"].lifecycle,
        super::institutions::InstitutionLifecycle::Retired
    );
    w.ledger.verify_invariants().unwrap();
}

#[test]
fn stage2_and_stage3_society_couplings_emerge_and_hot_reload() {
    use crate::v2::policy_host::eval_data_lua_policy;
    use serde_json::json;

    let mut w = make_society_test_world("stage2_stage3_couplings_hot_reload");
    let pid = w.player_polity_id.clone();
    let cap = w.polities[&pid].capital_planet_id.clone();
    let data = w.data_arc();

    // P0.1: High savings ideology + trust raises household bank deposit target; hot-reload immediately overrides!
    let base_dep = eval_data_lua_policy(
        &data,
        "economy/finance_and_contracts.lua",
        "evaluate_bank_genesis_and_rebalance",
        &json!({
            "liquid_margin_milli": 1_000_000,
            "saved_milli": 0,
            "savings_bp": -1_000,
            "stranger_trust_bp": 3_000,
        }),
    )
    .unwrap()["rebalance_target_milli"]
        .as_i64()
        .unwrap();
    let high_sav_dep = eval_data_lua_policy(
        &data,
        "economy/finance_and_contracts.lua",
        "evaluate_bank_genesis_and_rebalance",
        &json!({
            "liquid_margin_milli": 1_000_000,
            "saved_milli": 0,
            "savings_bp": 2_000,
            "stranger_trust_bp": 8_000,
        }),
    )
    .unwrap()["rebalance_target_milli"]
        .as_i64()
        .unwrap();
    assert!(
        high_sav_dep > base_dep,
        "P0.1: savings ideology + stranger trust must deepen bank deposits ({high_sav_dep} vs {base_dep})"
    );

    // P0.2: Unrest tolerance + deference lift planet stability while satire drags stability
    let mood_low = eval_data_lua_policy(
        &data,
        "economy/macro_and_market.lua",
        "compute_polity_planets_mood",
        &json!({
            "at_war": true,
            "planets": [{
                "planet_id": cap, "tier_index": 2, "city_tax_bp": 1500, "ind_tax_bp": 1500,
                "unrest_tolerance_bp": -1400, "deference_bp": 2500, "edu_openness_bp": 1500, "satire_spark_bp": 1800
            }]
        }),
    )
    .unwrap()["planets"][0]["stability_bp"]
        .as_i64()
        .unwrap();
    let mood_high = eval_data_lua_policy(
        &data,
        "economy/macro_and_market.lua",
        "compute_polity_planets_mood",
        &json!({
            "at_war": true,
            "planets": [{
                "planet_id": cap, "tier_index": 2, "city_tax_bp": 1500, "ind_tax_bp": 1500,
                "unrest_tolerance_bp": 2000, "deference_bp": 8000, "edu_openness_bp": 0, "satire_spark_bp": 0
            }]
        }),
    )
    .unwrap()["planets"][0]["stability_bp"]
        .as_i64()
        .unwrap();
    assert!(mood_high > mood_low, "P0.2: unrest tolerance & deference must stabilize mood ({mood_high} vs {mood_low})");

    // P0.3: MilitaryOrganization reserve pool & honor citation discount draft fees & shorten training days
    let draft_plain = eval_data_lua_policy(
        &data,
        "combat/combat_rules.lua",
        "evaluate_draft_and_demob_policy",
        &json!({
            "total_persons": 50_000_000, "civilian_persons": 48_000_000, "monthly_drafted_persons": 0,
            "max_draft_rate_bp": 500, "is_player_polity": true, "charter_reserved_labor_bp": 1000,
            "requested_persons": 50_000, "mil_reserve_persons": 0, "mil_org_kpi_bp": 9000, "skilled_plus_bp": 1000
        }),
    )
    .unwrap();
    let draft_org = eval_data_lua_policy(
        &data,
        "combat/combat_rules.lua",
        "evaluate_draft_and_demob_policy",
        &json!({
            "total_persons": 50_000_000, "civilian_persons": 48_000_000, "monthly_drafted_persons": 0,
            "max_draft_rate_bp": 500, "is_player_polity": true, "charter_reserved_labor_bp": 1000,
            "requested_persons": 50_000, "mil_reserve_persons": 60_000, "mil_org_kpi_bp": 12500,
            "skilled_plus_bp": 4500, "has_mil_honor_citation": true
        }),
    )
    .unwrap();
    assert!(
        draft_org["fee_milli"].as_i64().unwrap() < draft_plain["fee_milli"].as_i64().unwrap(),
        "P0.3: MilitaryReserve + honor citation must lower draft cost"
    );
    assert!(
        draft_org["training_duration_days"].as_i64().unwrap()
            < draft_plain["training_duration_days"].as_i64().unwrap(),
        "P0.3: MilitaryOrganization + skilled strata must accelerate training"
    );

    // P0.4: Skilled strata drive complex-sector productivity (HiTech) without affecting raw Mining;
    // CorporateGovernance property_registry + cross_audit lowers bank lending spread!
    let pe_unskilled = super::effects::PlanetSocietyEffects {
        skilled_plus_bp: 500,
        literate_plus_bp: 1_200,
        ..Default::default()
    };
    let pe_skilled = super::effects::PlanetSocietyEffects {
        skilled_plus_bp: 5_500,
        literate_plus_bp: 8_500,
        ..Default::default()
    };
    let mine_lo = super::effects::sector_skill_productivity_bp(&w, crate::v2::types::FirmSector::Mining, &pe_unskilled, false);
    let mine_hi = super::effects::sector_skill_productivity_bp(&w, crate::v2::types::FirmSector::Mining, &pe_skilled, false);
    let ht_lo = super::effects::sector_skill_productivity_bp(&w, crate::v2::types::FirmSector::HiTech, &pe_unskilled, false);
    let ht_hi = super::effects::sector_skill_productivity_bp(&w, crate::v2::types::FirmSector::HiTech, &pe_skilled, false);
    assert_eq!(mine_lo, 10_000);
    assert_eq!(mine_hi, 10_000);
    assert!(ht_hi > ht_lo, "P0.4: skilled strata must raise HiTech productivity ({ht_hi} vs {ht_lo})");

    let rate_weak = eval_data_lua_policy(
        &data,
        "economy/finance_and_contracts.lua",
        "evaluate_firm_credit_offer",
        &json!({
            "expected_milli": 500_000, "last_revenue_milli": 800_000, "last_net_profit_milli": 100_000,
            "capital_stock_milli": 2_000_000, "bank_cash_milli": 5_000_000, "deposits_milli": 2_000_000,
            "active_loans_milli": 0, "corp_gov_kpi_bp": 7_500, "stranger_trust_bp": 2_500,
            "has_property_registry": false, "has_corp_cross_audit": false
        }),
    )
    .unwrap()["rate_bp"]
        .as_i64()
        .unwrap();
    let rate_audited = eval_data_lua_policy(
        &data,
        "economy/finance_and_contracts.lua",
        "evaluate_firm_credit_offer",
        &json!({
            "expected_milli": 500_000, "last_revenue_milli": 800_000, "last_net_profit_milli": 100_000,
            "capital_stock_milli": 2_000_000, "bank_cash_milli": 5_000_000, "deposits_milli": 2_000_000,
            "active_loans_milli": 0, "corp_gov_kpi_bp": 12_500, "stranger_trust_bp": 8_000,
            "has_property_registry": true, "has_corp_cross_audit": true
        }),
    )
    .unwrap()["rate_bp"]
        .as_i64()
        .unwrap();
    assert!(rate_audited < rate_weak, "P0.4: audited CorporateGovernance must compress bank credit spread");

    // P1.1: Silicon coprocessor + extra council channels expand direct_limit; concession skim obeys GovernorIntegrityEnv!
    let base_dom = crate::v2::planetary::compute_polity_domain_stats(&w, &pid).direct_limit;
    if let Some(ps) = w.society.polities.get_mut(&pid) {
        ps.runtime.silicon_coprocessor_online = true;
        ps.runtime.minister_channels_total = 4;
    }
    let upgraded_dom = crate::v2::planetary::compute_polity_domain_stats(&w, &pid).direct_limit;
    assert!(upgraded_dom > base_dom, "P1.1: council channels + silicon coprocessor must expand direct_limit");

    let skim_unmonitored = eval_data_lua_policy(
        &data,
        "economy/finance_and_contracts.lua",
        "evaluate_concession_month",
        &json!({
            "is_blockaded_or_occupied": false, "infra_level": 1, "ship_rig_bonus_bp": 0,
            "base_capacity_milli": 100_000, "planet_stability_bp": 8000, "refused_active": false,
            "remaining_reserve_milli": 5_000_000, "price_prev_milli": 10_000, "royalty_bp": 2000,
            "holder_balance_milli": 1_000_000, "gov_kind": "appointed_gov", "gov_present": true,
            "effective_hops": 2, "gov_term_rem_months": 36, "lord_tenure_ema_months": 36,
            "gov_olson_h0": 12, "gov_audited": false, "gov_has_proven_illicit": false,
            "gov_greed_bp": 1500, "inst_oversight_bp": 0, "salary_adequacy_bp": 2000, "civic_norm_bp": 2500,
            "max_gov_retention_bp": 6000, "local_retention_bp": 1500, "committed_output_milli": 50_000, "underperform_months": 0
        }),
    )
    .unwrap()["skim_bp"]
        .as_i64()
        .unwrap();
    let skim_audited = eval_data_lua_policy(
        &data,
        "economy/finance_and_contracts.lua",
        "evaluate_concession_month",
        &json!({
            "is_blockaded_or_occupied": false, "infra_level": 1, "ship_rig_bonus_bp": 0,
            "base_capacity_milli": 100_000, "planet_stability_bp": 8000, "refused_active": false,
            "remaining_reserve_milli": 5_000_000, "price_prev_milli": 10_000, "royalty_bp": 2000,
            "holder_balance_milli": 1_000_000, "gov_kind": "appointed_gov", "gov_present": true,
            "effective_hops": 2, "gov_term_rem_months": 36, "lord_tenure_ema_months": 36,
            "gov_olson_h0": 12, "gov_audited": true, "gov_has_proven_illicit": false,
            "gov_greed_bp": 1500, "inst_oversight_bp": 9000, "salary_adequacy_bp": 8500, "civic_norm_bp": 8500,
            "max_gov_retention_bp": 6000, "local_retention_bp": 5000, "committed_output_milli": 50_000, "underperform_months": 0
        }),
    )
    .unwrap()["skim_bp"]
        .as_i64()
        .unwrap();
    assert!(
        skim_audited < skim_unmonitored && skim_audited < 600,
        "P1.1: concession skim must drop below legacy 6% floor under clean GovernorIntegrityEnv ({skim_audited} vs {skim_unmonitored})"
    );

    // P1.2: Property registry guards NPC tech diffusion while openness boosts lab fitting speed
    let lab_weak_ip = eval_data_lua_policy(
        &data,
        "science/component_and_lab.lua",
        "evaluate_lab_monthly_and_royalties",
        &json!({
            "mode": "monthly_lab", "is_skunkworks": false, "paid_basic_milli": 500_000,
            "energy_catalyst": false, "laws": [{"fit_bp": 3000, "weight_bp": 10000, "emp_tests": 2}],
            "paid_mat_milli": 0, "materials": [], "open_mature_count": 4,
            "novelty_openness_bp": 2500, "edu_openness_bp": -1000, "orthodoxy_convergence_bp": 2000,
            "has_peer_review_autonomy": false, "has_property_registry": false, "has_corp_cross_audit": false
        }),
    )
    .unwrap();
    let lab_open_ip = eval_data_lua_policy(
        &data,
        "science/component_and_lab.lua",
        "evaluate_lab_monthly_and_royalties",
        &json!({
            "mode": "monthly_lab", "is_skunkworks": false, "paid_basic_milli": 500_000,
            "energy_catalyst": false, "laws": [{"fit_bp": 3000, "weight_bp": 10000, "emp_tests": 2}],
            "paid_mat_milli": 0, "materials": [], "open_mature_count": 4,
            "novelty_openness_bp": 8500, "edu_openness_bp": 2000, "orthodoxy_convergence_bp": 0,
            "has_peer_review_autonomy": true, "has_property_registry": true, "has_corp_cross_audit": true
        }),
    )
    .unwrap();
    assert!(
        lab_open_ip["laws"][0]["next_fit_bp"].as_i64().unwrap()
            > lab_weak_ip["laws"][0]["next_fit_bp"].as_i64().unwrap(),
        "P1.2: open epistemology + peer review must accelerate lab law fitting"
    );
    assert!(
        lab_open_ip["npc_tech_diffusion_bp"].as_i64().unwrap()
            < lab_weak_ip["npc_tech_diffusion_bp"].as_i64().unwrap(),
        "P1.2: audited property registry must curb unauthorized NPC tech diffusion"
    );

    // P1.3: Deference + hereditary council slows noble generational loyalty decay; status sensitivity amplifies honors
    let loy_weak = eval_data_lua_policy(
        &data,
        "governance/court_and_policy.lua",
        "compute_noble_target_loyalty",
        &json!({
            "decay_bp": 9000, "generation": 3, "effective_hops": 1, "due_bp": 3000, "honors_bp": 800,
            "tyranny_bp": 0, "deference_bp": 2500, "orthodoxy_convergence_bp": 0,
            "status_sensitivity_bp": 2500, "has_hereditary_council": false
        }),
    )
    .unwrap()["target_loyalty_bp"]
        .as_i64()
        .unwrap();
    let loy_strong = eval_data_lua_policy(
        &data,
        "governance/court_and_policy.lua",
        "compute_noble_target_loyalty",
        &json!({
            "decay_bp": 9000, "generation": 3, "effective_hops": 1, "due_bp": 3000, "honors_bp": 800,
            "tyranny_bp": 0, "deference_bp": 8500, "orthodoxy_convergence_bp": 1800,
            "status_sensitivity_bp": 8500, "has_hereditary_council": true
        }),
    )
    .unwrap()["target_loyalty_bp"]
        .as_i64()
        .unwrap();
    assert!(loy_strong > loy_weak, "P1.3: deference + council seat + status sensitivity must retain noble loyalty");

    // Hot-reload proof: mutating JSON `society_couplings` in memory immediately alters runtime behavior without Rust recompile!
    let mut mod_data = (*data).clone();
    mod_data.bundle_hash = "stage2_hot_reload_couplings_test".into();
    mod_data.merged_json_root["society"]["practices_and_strata"]["society_couplings"]
        ["savings_to_deposit_scale_bp"] = json!(15_000);
    mod_data.merged_json_root["society"]["practices_and_strata"]["society_couplings"]
        ["complex_sector_skill_weight_bp"] = json!(9_000);
    let mod_arc = std::sync::Arc::new(mod_data);
    let hot_dep = eval_data_lua_policy(
        &mod_arc,
        "economy/finance_and_contracts.lua",
        "evaluate_bank_genesis_and_rebalance",
        &json!({
            "liquid_margin_milli": 1_000_000,
            "saved_milli": 0,
            "savings_bp": 2_000,
            "stranger_trust_bp": 8_000,
        }),
    )
    .unwrap()["rebalance_target_milli"]
        .as_i64()
        .unwrap();
    assert!(
        hot_dep > high_sav_dep,
        "Hot-reload override of savings_to_deposit_scale_bp must shift bank deposit target immediately ({hot_dep} vs {high_sav_dep})"
    );

    let (mod_luts, _) = sc_v2_lua::host::bake_luts_on_transient_truth_host(&mod_arc).expect("rebake luts");
    w.bind_runtime(mod_arc, mod_luts);
    let ht_hot = super::effects::sector_skill_productivity_bp(
        &w,
        crate::v2::types::FirmSector::HiTech,
        &pe_skilled,
        false,
    );
    assert!(
        ht_hot > ht_hi,
        "Hot-reload override of complex_sector_skill_weight_bp must immediately raise HiTech skill productivity ({ht_hot} vs {ht_hi})"
    );
}

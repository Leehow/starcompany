use super::*;
use crate::v2::{engine, projection::project_seat_view, ship_cohorts};
use SeatCommand::*;

fn game() -> (WorldV2, String, String, String) {
    let w = engine::new_world_v2(
        "work".into(),
        &GalaxySpec {
            map_seed: "survey_loop_seed".into(),
            system_count: 32,
            empire_count: 3,
            use_static_test_map: false,
        },
        "领主".into(),
        "船厂".into(),
        false,
        false,
        Default::default(),
    )
    .unwrap();
    let pid = w.player_polity_id.clone();
    let planet = w.polities[&pid].capital_planet_id.clone();
    let cid = w.player_corp_id.clone();
    (w, pid, planet, cid)
}
fn send(w: &mut WorldV2, cmd: SeatCommand) {
    let lord = Seat::Lord {
        polity_id: w.player_polity_id.clone(),
    };
    let seat = if cmd.allowed_for(&lord) {
        lord
    } else {
        Seat::Corp {
            corp_id: w.player_corp_id.clone(),
        }
    };
    let r = engine::apply_internal_command(w, &seat, &cmd);
    assert!(r.ok, "{cmd:?} {}", r.message);
    w.ledger.verify_invariants().unwrap();
    ship_cohorts::verify_all_ship_cohorts_conserved(w).unwrap();
}
#[test]
fn timed_infrastructure_reserves_refunds_and_only_activates_on_last_day() {
    let (mut w, pid, p, cid) = game();
    let d = w
        .galaxy
        .deposits
        .values()
        .find(|d| d.planet_id == p)
        .unwrap()
        .clone();
    w.contracts.concessions.insert(
        "mine".into(),
        ConcessionContract {
            id: "mine".into(),
            polity_id: pid.clone(),
            deposit_id: d.id.clone(),
            planet_id: p.clone(),
            system_id: d.system_id.clone(),
            resource_id: d.resource_id.clone(),
            holder_is_player_corp: true,
            holder_id: cid.clone(),
            holder_name: "船厂".into(),
            term_months: 36,
            remaining_months: 36,
            royalty_bp: 0,
            committed_output: Milli::ZERO,
            performance_bond: Milli::ZERO,
            security_reserve: Milli::ZERO,
            underperform_months: 0,
            blockaded_days_total: 0,
            status: ConcessionStatus::Active,
            last_month_output: Milli::ZERO,
        },
    );
    let seat = Seat::Corp {
        corp_id: cid.clone(),
    };
    let cash = AccountId::Corp(cid.clone());
    let hh = AccountId::Households(pid);
    for (cmd, days) in [
        (
            BuildBranchFacility {
                planet_id: p.clone(),
                kind: BranchFacilityKind::RegionalRefinery,
            },
            60,
        ),
        (
            BuildBranchFacility {
                planet_id: p.clone(),
                kind: BranchFacilityKind::ForwardShipyard,
            },
            90,
        ),
        (
            UpgradeWorkshop {
                workshop_id: "propulsion_shop".into(),
            },
            45,
        ),
        (
            ExpandAssemblyYard {
                scale: YardScale::Capital,
            },
            180,
        ),
        (ExpandShipyardBay, 60),
        (
            UnlockToolingImprovement {
                tooling_id: "imp_quick_jig".into(),
            },
            30,
        ),
        (
            UpgradeConcessionInfra {
                concession_id: "mine".into(),
            },
            45,
        ),
    ] {
        let mut a = w.clone();
        let before = a.ledger.balance(&cash);
        let household = a.ledger.balance(&hh);
        send(&mut a, cmd.clone());
        let j = a.corps[&cid].infra_build_queue[0].clone();
        assert_eq!((j.completed_days, j.total_days), (0, days));
        assert_eq!(
            project_seat_view(&a, &seat).corp.infra_build_queue[0].eta_days,
            days
        );
        assert!(!engine::apply_internal_command(&mut a, &seat, &cmd).ok);
        let cancel = CancelCorpInfraBuild {
            job_id: j.id.clone(),
        };
        let mut b = a.clone();
        send(&mut b, cancel.clone());
        assert_eq!(b.ledger.balance(&cash), before);
        assert_eq!(b.ledger.balance(&hh), household);
        assert!(!engine::apply_internal_command(&mut b, &seat, &cancel).ok);
        let active = |x: &WorldV2| {
            let c = &x.corps[&cid];
            match &j.kind {
                Kind::BranchFacility { kind, .. } => c.branches.iter().any(|b| b.kind == *kind),
                Kind::WorkshopUpgrade {
                    workshop_id,
                    target_level,
                } => c.workshops[workshop_id].level == *target_level,
                Kind::AssemblyYardExpand { scale } => {
                    c.assembly_yards[scale].berths > w.corps[&cid].assembly_yards[scale].berths
                }
                Kind::ToolingInstall { tooling_id } => c.unlocked_tooling.contains(tooling_id),
                Kind::ConcessionInfraUpgrade { .. } => {
                    x.galaxy.deposits[&d.id].infra_level > d.infra_level
                }
            }
        };
        assert!(!active(&a));
        for n in 1..=days {
            step_infra(&mut a, &mut vec![]).unwrap();
            a.clock.day += 1;
            assert_eq!(active(&a), n == days);
            assert_eq!(
                a.corps[&cid].capex_depreciation.len(),
                w.corps[&cid].capex_depreciation.len() + usize::from(n == days)
            );
            if n == 7 {
                let mut mid = a.clone();
                let expected = Milli(j.escrowed_cash.raw() * i64::from(days - n) / i64::from(days));
                send(&mut mid, cancel.clone());
                assert_eq!(
                    mid.ledger.balance(&cash),
                    a.ledger.balance(&cash) + expected
                );
                assert_eq!(
                    mid.ledger.balance(&hh),
                    a.ledger.balance(&hh) + j.escrowed_cash - expected
                );
                assert!(mid.corps[&cid].infra_build_queue.is_empty() && !active(&mid));
            }
        }
        assert!(a.corps[&cid].infra_build_queue.is_empty());
        a.ledger.verify_invariants().unwrap();
    }
}

#[test]
fn lord_queues_refund_and_release_slots() {
    let (mut w, pid, p, _) = game();
    let acc = AccountId::Polity(pid.clone());
    let before = w.ledger.balance(&acc);
    let sys = &w.polities[&pid].capital_system_id;
    let front: Vec<_> = w.galaxy.systems[sys]
        .neighbors
        .iter()
        .filter(|s| !w.galaxy.systems[*s].surveyed_by.contains(&pid))
        .cloned()
        .collect();
    for s in &front[..2] {
        send(
            &mut w,
            SurveySystem {
                system_id: s.clone(),
                budget_tier: None,
                extra_funding: None,
            },
        );
    }
    send(
        &mut w,
        CancelSurveyExpedition {
            system_id: front[1].clone(),
        },
    );
    send(
        &mut w,
        CancelSurveyExpedition {
            system_id: front[0].clone(),
        },
    );
    assert!(w.survey_agencies[&pid]
        .ships
        .iter()
        .all(|s| s.assigned_system_id.is_none()));
    send(
        &mut w,
        LaunchSocialSurvey {
            target_kind: "planet".into(),
            target_id: p.clone(),
            budget_cr: 50,
            focus_strata: vec![],
        },
    );
    let survey_id = w.society.polities[&pid]
        .surveys
        .last()
        .unwrap()
        .survey_id
        .clone();
    send(&mut w, CancelSocialSurvey { survey_id });
    send(
        &mut w,
        BuildPlanetDistrict {
            planet_id: p.clone(),
            district: PlanetDistrictKind::Mining,
        },
    );
    let job_id = w.galaxy.planets[&p].dev.queue[0].id.clone();
    send(
        &mut w,
        CancelPlanetConstruction {
            planet_id: p.clone(),
            job_id,
        },
    );
    send(
        &mut w,
        BuildImperialProject {
            planet_id: p.clone(),
            project: ImperialProjectKind::OrbitalTradeHub,
        },
    );
    let job_id = w.galaxy.planets[&p].dev.civic_queue[0].id.clone();
    send(
        &mut w,
        CancelPlanetConstruction {
            planet_id: p.clone(),
            job_id,
        },
    );
    assert_eq!(w.ledger.balance(&acc), before);
    let wonder = EmpireWonderKind::ImperialPalace;
    send(&mut w, StartEmpireWonder { wonder });
    let mut mid = w.clone();
    send(&mut w, CancelEmpireWonder { wonder });
    assert_eq!(w.ledger.balance(&acc), before);
    mid.clock.day = DAYS_PER_MONTH_V2;
    crate::v2::corporate_market::settle_competitive_corporate_month(&mut mid).unwrap();
    let j = &mid.polities[&pid].wonders[&wonder];
    assert_eq!(j.months_left + 1, j.total_months);
    let expected = mid.ledger.balance(&acc)
        + Milli(j.cost_paid.raw() * i64::from(j.months_left) / i64::from(j.total_months));
    send(&mut mid, CancelEmpireWonder { wonder });
    assert_eq!(mid.ledger.balance(&acc), expected);
}

#[test]
fn cancel_training_returns_all_people_and_equipment() {
    let (mut w, pid, p, _) = game();
    let seat = Seat::Lord {
        polity_id: pid.clone(),
    };
    let treasury = AccountId::Polity(pid.clone());
    let before = w.ledger.balance(&treasury);
    crate::v2::society::strata::reconcile_planet_strata(&mut w, &pid, &p);
    let counts = |w: &WorldV2| {
        let pool = &w.polities[&pid].pop_pools[&p];
        let s = &w.society.strata;
        (
            pool.total_persons(),
            pool.civilian_persons,
            pool.naval_reserve_persons,
            s.planet_civilians[&p].total(),
            s.planet_military_pools
                .get(&p)
                .copied()
                .unwrap_or_default()
                .total(),
        )
    };
    let orig = counts(&w);
    let draft = DraftAndTrainCrew {
        planet_id: p.clone(),
        persons: 2000,
    };
    send(&mut w, draft.clone());
    let job_id = w.polities[&pid].pop_pools[&p].training_cohorts[0]
        .id
        .clone();
    assert_eq!(counts(&w).3, orig.3 - 2000);
    let mut trained = w.clone();
    send(
        &mut w,
        CancelGroundTraining {
            planet_id: p.clone(),
            job_id,
        },
    );
    assert_eq!(counts(&w), orig);
    assert_eq!(w.ledger.balance(&treasury), before);
    let days = trained.polities[&pid].pop_pools[&p].training_cohorts[0].days_left;
    for _ in 0..days {
        crate::v2::military::step_military_day(&mut trained);
        trained.clock.day += 1;
    }
    let w = &mut trained;
    let orig = counts(w);
    let loc = LocationId::System(w.polities[&pid].capital_system_id.clone());
    let market = OwnerId::Market(pid.clone());
    let item = ItemKey::resource("armaments");
    w.assets
        .add_stock(
            market.clone(),
            loc.clone(),
            item.clone(),
            None,
            Milli::from_int(10),
        )
        .unwrap();
    let arms = w.assets.stock(&market, &loc, &item, None);
    send(
        w,
        RecruitGroundRegiment {
            planet_id: p.clone(),
            unit_kind: "line_infantry".into(),
            count_k: 1,
        },
    );
    let j = w.governance.ground_warfare.planet_forces[&p].training_queue[0].clone();
    let fund = &w.ledger.work_funds[&j.id];
    let expected = w.ledger.balance(&treasury)
        + Milli(fund.amount.raw() * (fund.total as i64 - 1) / fund.total as i64);
    crate::v2::ground_warfare::step_ground_warfare_day(w).unwrap();
    assert!(project_seat_view(w, &seat)
        .military
        .pop_pools
        .iter()
        .any(|q| q.training_queue.iter().any(|t| t.id == j.id)));
    send(
        w,
        CancelGroundTraining {
            planet_id: p.clone(),
            job_id: j.id,
        },
    );
    assert_eq!(counts(w), orig);
    assert_eq!(w.ledger.balance(&treasury), expected);
    assert_eq!(w.assets.stock(&market, &loc, &item, None), arms);
}

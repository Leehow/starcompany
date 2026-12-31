//! Seat-local read models. Only the current seat's published metrics may be explained.
use super::*;
use crate::v2::types::{CorpMaintenanceSummary, DAYS_PER_MONTH_V2};

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct SafetyReserve {
    pub threshold: i64,
    pub fixed: Option<i64>,
    pub research: Option<i64>,
    pub keel: Option<i64>,
    pub prepaid: Option<i64>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct ViewFocus {
    pub kind: String,
    pub id: String,
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct ViewRouteTarget {
    pub domain: String,
    pub subtab: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub focus: Option<ViewFocus>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lens: Option<String>,
}
fn route(domain: &str, subtab: &str) -> ViewRouteTarget {
    ViewRouteTarget {
        domain: domain.into(),
        subtab: subtab.into(),
        focus: None,
        lens: None,
    }
}
fn rule(id: &str) -> ViewRouteTarget {
    ViewRouteTarget {
        focus: Some(ViewFocus {
            kind: "planet".into(),
            id: id.into(),
        }),
        lens: Some("rule".into()),
        ..route("territory", "map")
    }
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct ExplainRef {
    pub kind: String,
    pub id: String,
}
fn reference(kind: &str, id: &str) -> ExplainRef {
    ExplainRef {
        kind: kind.into(),
        id: id.into(),
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct ViewScale {
    pub min: i64,
    pub max: i64,
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct ViewBand {
    pub from: i64,
    pub to: i64,
    pub tone: String,
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct ViewMarker {
    pub value: i64,
    pub label: String,
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct ViewGaugeSpec {
    pub availability: String,
    pub unit: String,
    pub scale: ViewScale,
    pub value_num: i64,
    pub bands: Vec<ViewBand>,
    pub markers: Vec<ViewMarker>,
}
fn gauge(value: i64, limit: i64, lower_safe: bool) -> ViewGaugeSpec {
    let max = limit.saturating_mul(2).max(value).max(1);
    let (low, high, label, unit) = if lower_safe {
        ("good", "danger", "直辖上限", "星")
    } else {
        ("danger", "good", "安全垫", "mCr")
    };
    ViewGaugeSpec {
        availability: "ok".into(),
        unit: unit.into(),
        scale: ViewScale { min: 0, max },
        value_num: value,
        bands: vec![
            ViewBand {
                from: 0,
                to: limit,
                tone: low.into(),
            },
            ViewBand {
                from: limit,
                to: max,
                tone: high.into(),
            },
        ],
        markers: vec![ViewMarker {
            value: limit,
            label: label.into(),
        }],
    }
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct ViewHudKpi {
    pub id: String,
    pub label: String,
    pub value_text: String,
    pub delta_text: String,
    pub tone: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gauge: Option<ViewGaugeSpec>,
    pub explain_ref: ExplainRef,
    pub route_target: ViewRouteTarget,
}
fn kpi(
    id: &str,
    label: &str,
    value_text: String,
    delta_text: String,
    route_target: ViewRouteTarget,
) -> ViewHudKpi {
    ViewHudKpi {
        id: id.into(),
        label: label.into(),
        value_text,
        delta_text,
        tone: "neutral".into(),
        gauge: None,
        explain_ref: reference("kpi", id),
        route_target,
    }
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub enum Severity {
    P0,
    P1,
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct ViewAlertItem {
    pub id: String,
    pub episode_id: u64,
    pub severity: Severity,
    pub intervention_required: bool,
    pub group_key: String,
    pub escalation_stage: u8,
    pub handled_state: String,
    pub title: String,
    pub due_day: Option<u64>,
    pub target: ViewRouteTarget,
    pub explain_ref: ExplainRef,
}
#[derive(Default, Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct ViewHudPulse {
    pub kpis: Vec<ViewHudKpi>,
    pub alerts: Vec<ViewAlertItem>,
}
impl ViewHudPulse {
    fn alert(&mut self, id: &str, title: String, severity: Severity, target: ViewRouteTarget) {
        if self.alerts.iter().any(|a| a.group_key == id) {
            return;
        }
        self.alerts.push(ViewAlertItem {
            id: id.into(),
            episode_id: 1,
            severity,
            intervention_required: true,
            group_key: id.into(),
            escalation_stage: if severity == Severity::P0 { 2 } else { 1 },
            handled_state: "open".into(),
            title,
            due_day: None,
            target,
            explain_ref: reference("alert", id),
        });
    }
}

#[derive(Default, Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct ViewSeries {
    pub unit: String,
    pub availability: String,
    pub points: Vec<(u64, i64)>,
}
type SeriesMap = BTreeMap<String, ViewSeries>;
#[derive(Default, Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct ViewHistorySeries {
    pub availability: String,
    pub kpis: SeriesMap,
    pub commodities: SeriesMap,
    pub filings: SeriesMap,
}
#[derive(Default, Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct MonthlyHistory {
    lord_id: String,
    corp_id: String,
    lord: SeriesMap,
    corp: SeriesMap,
    commodities: SeriesMap,
    filings: SeriesMap,
}
impl MonthlyHistory {
    pub(super) fn for_seat(&self, seat: &Seat) -> ViewHistorySeries {
        let (kpis, filings) = match seat {
            Seat::Lord { polity_id } if *polity_id == self.lord_id => {
                (&self.lord, SeriesMap::new())
            }
            Seat::Corp { corp_id } if *corp_id == self.corp_id => {
                (&self.corp, self.filings.clone())
            }
            _ => {
                return ViewHistorySeries {
                    availability: "pending".into(),
                    ..Default::default()
                }
            }
        };
        ViewHistorySeries {
            availability: "ok".into(),
            kpis: kpis.clone(),
            commodities: self.commodities.clone(),
            filings,
        }
    }
}

fn sample(series: &mut SeriesMap, key: &str, unit: &str, day: u64, n: i64, cap: usize) {
    let row = series.entry(key.into()).or_insert_with(|| ViewSeries {
        unit: unit.into(),
        availability: "ok".into(),
        points: vec![],
    });
    row.points.retain(|&(d, _)| d < day);
    row.points.push((day, n));
    if row.points.len() > cap {
        row.points.remove(0);
    }
}
fn margin(m: &CorpMaintenanceSummary) -> i64 {
    (m.last_month_sla_revenue - m.last_month_vendor_part_upkeep - m.last_month_inhouse_service_cost)
        .raw()
}
fn opportunity_counts(world: &WorldV2, id: &str, host: &str) -> [i64; 3] {
    let open = world
        .contracts
        .tenders
        .values()
        .filter(|t| t.status == RfqStatus::Open && tender_visible(world, t, host, id, true))
        .count();
    let pitches = world
        .contracts
        .pitch_book
        .proposals
        .values()
        .filter(|p| {
            p.corp_id == id
                && matches!(
                    p.stage,
                    crate::v2::ship_pitch::PitchStage::Pitched
                        | crate::v2::ship_pitch::PitchStage::CounterOffered { .. }
                )
        })
        .count();
    let lots = world
        .contracts
        .procurements
        .values()
        .filter(|p| p.seller_id == id && p.status == ProcurementStatus::Active)
        .flat_map(|p| &p.lots)
        .filter(|l| {
            matches!(
                l.status,
                DeliveryLotStatus::Queued | DeliveryLotStatus::InProduction
            )
        })
        .count();
    [open as i64, pitches as i64, lots as i64]
}
pub(super) fn tender_visible(
    world: &WorldV2,
    t: &crate::v2::types::RfqTender,
    host: &str,
    id: &str,
    corp: bool,
) -> bool {
    t.buyer_polity == host
        || (corp
            && (t.corp_quote_seller_id.as_deref() == Some(id)
                || world.ledger.demos.values().any(|d| {
                    d.home == host
                        && d.hull == t.spec.hull_class
                        && d.visible(world, &t.buyer_polity)
                })
                || crate::v2::vic3_economy::open_market_partners(world, host)
                    .contains(&t.buyer_polity)))
}

/// Called exactly once after the monthly close, including multi-day steps. No daily resampling.
pub(crate) fn record_month(world: &mut WorldV2) {
    let day = world.clock.day;
    debug_assert_eq!(day % DAYS_PER_MONTH_V2, 0);
    let pid = &world.player_polity_id;
    let cid = &world.player_corp_id;
    let Some(c) = world.corps.get(cid) else {
        return;
    };
    let used = crate::v2::planetary::compute_polity_domain_stats(world, pid).direct_used;
    let pop = world
        .galaxy
        .planets
        .values()
        .filter(|p| p.owner_polity.as_ref() == Some(pid))
        .map(|p| p.population)
        .sum::<i64>();
    let ships = world
        .assets
        .ships
        .values()
        .filter(|s| {
            matches!(&s.owner,OwnerId::Polity(id) if id==pid) && hud_warship(s.specs.hull_class)
        })
        .count();
    let opportunities = opportunity_counts(world, cid, &c.host_polity_id)
        .iter()
        .sum();
    let h = &mut world.markets.history;
    if h.lord_id != *pid || h.corp_id != *cid {
        *h = MonthlyHistory {
            lord_id: pid.clone(),
            corp_id: cid.clone(),
            ..Default::default()
        };
    }
    for (k, u, n) in [
        (
            "treasury",
            "mCr",
            world.ledger.balance(&AccountId::Polity(pid.clone())).raw(),
        ),
        ("population", "人", pop.saturating_mul(PERSONS_PER_POP)),
        ("fleet", "舰", ships as i64),
        ("domain", "星", i64::from(used)),
    ] {
        sample(&mut h.lord, k, u, day, n, 12);
    }
    let sla = margin(&c.science.maintenance_summary);
    for (k, u, n) in [
        (
            "cash",
            "mCr",
            world.ledger.balance(&AccountId::Corp(cid.clone())).raw(),
        ),
        (
            "yards",
            "泊位",
            c.shipyard_jobs
                .iter()
                .filter(|j| !j.is_in_layup_mooring())
                .count() as i64,
        ),
        ("opportunities", "项", opportunities),
        ("sla", "mCr", sla),
    ] {
        sample(&mut h.corp, k, u, day, n, 12);
    }
    if let Some(f) = c
        .filings
        .last()
        .filter(|f| f.month == world.clock.month_index())
    {
        for (k, n) in [
            ("revenue", f.revenue.raw()),
            ("gross_profit", f.gross_profit.raw()),
            ("sla", sla),
        ] {
            sample(&mut h.filings, k, "mCr", day, n, 8);
        }
    }
    if let Some(book) = world.markets.domestic.get(pid) {
        for (id, price) in &book.prices {
            sample(&mut h.commodities, id, "mCr", day, price.raw(), 12);
        }
    }
}
pub(super) fn hud_warship(class: HullClass) -> bool {
    matches!(
        class,
        HullClass::Corvette | HullClass::Destroyer | HullClass::Cruiser | HullClass::Battleship
    )
}

fn amount(n: i64) -> String {
    let v = n.unsigned_abs();
    format!(
        "{}{}.{:03} Cr",
        if n < 0 { "−" } else { "" },
        v / 1000,
        v % 1000
    )
}
fn compact(n: i64) -> String {
    let v = n.unsigned_abs();
    let (scale, suffix) = if v >= 100_000_000 {
        (100_000_000, "亿")
    } else if v >= 10_000 {
        (10_000, "万")
    } else {
        return n.to_string();
    };
    format!(
        "{}{}.{:02}{}",
        if n < 0 { "−" } else { "" },
        v / scale,
        (v % scale) * 100 / scale,
        suffix
    )
}
fn money(n: i64) -> String {
    if n.unsigned_abs() >= 10_000_000 {
        format!("{} Cr", compact(n / 1000))
    } else {
        amount(n)
    }
}
fn percent(n: i64) -> String {
    format!(
        "{}{}.{:02}%",
        if n < 0 { "−" } else { "+" },
        n.unsigned_abs() / 100,
        n.unsigned_abs() % 100
    )
}
fn planets<'a>(v: &'a SeatView, pid: &'a str) -> impl Iterator<Item = &'a ViewPlanet> {
    v.galaxy
        .systems
        .iter()
        .flat_map(|s| &s.planets)
        .filter(move |p| {
            p.owner_polity.as_deref() == Some(pid) && p.stage == ColonizationStage::Operational
        })
}
fn growth(v: &SeatView, pid: &str) -> Option<i64> {
    let (w, sum) = planets(v, pid).fold((0i128, 0i128), |(w, sum), p| {
        let n = i128::from(p.population.max(0));
        (
            w + n,
            sum + n * i128::from(p.economy.demographics.annualized_natural_bp),
        )
    });
    sum.checked_div(w).map(|x| x as i64)
}
fn finances(v: &SeatView) -> Option<[i64; 3]> {
    let f = &v.fiscal;
    Some([
        f.last_monthly_tax_revenue?.raw(),
        f.last_monthly_tariff_revenue?.raw(),
        -f.last_monthly_expense?.raw(),
    ])
}
fn reserve<'a>(w: &'a WorldV2, id: &str) -> Option<&'a SafetyReserve> {
    w.corps.get(id)?.filings.last()?.safety.as_ref()
}
pub(super) fn pulse(v: &SeatView, w: &WorldV2) -> ViewHudPulse {
    let mut h = ViewHudPulse::default();
    match &v.seat {
        Seat::Lord { polity_id: id } => {
            let Some(p) = v.polities.iter().find(|p| p.id == *id) else {
                return h;
            };
            let rev = finances(v)
                .filter(|_| v.month > 0)
                .map(|a| money(a.iter().sum()))
                .unwrap_or("待月结".into());
            h.kpis.push(kpi(
                "treasury",
                "皇家国库",
                v.fiscal
                    .treasury
                    .map(|n| money(n.raw()))
                    .unwrap_or("—".into()),
                rev,
                route("finance", "fiscal"),
            ));
            h.kpis.push(kpi(
                "population",
                "可工作人口",
                compact(p.total_population.saturating_mul(PERSONS_PER_POP)),
                growth(v, id).map(percent).unwrap_or("—".into()),
                route("finance", "population"),
            ));
            let fleets = v
                .military
                .fleets
                .iter()
                .filter(|f| f.owner_polity == *id)
                .count();
            h.kpis.push(kpi(
                "fleet",
                "军力与舰队",
                format!("{}舰 · {}队", p.warship_count, fleets),
                p.total_military_persons
                    .map(|n| format!("{}人", compact(n)))
                    .unwrap_or("—".into()),
                route("warroom", "fleet"),
            ));
            let target = planets(v, id)
                .filter(|pl| pl.id != p.capital_planet_id && pl.governance_mode == "direct_rule")
                .min_by_key(|pl| pl.direct_rule_eff_bp)
                .map(|pl| rule(&pl.id))
                .unwrap_or_else(|| route("territory", "planets"));
            let mut d = kpi(
                "domain",
                "直辖负载",
                format!("{}/{}", p.direct_domain_used, p.direct_domain_limit),
                String::new(),
                target.clone(),
            );
            d.gauge = Some(gauge(
                p.direct_domain_used.into(),
                p.direct_domain_limit.into(),
                true,
            ));
            if p.over_domain > 0 {
                d.tone = "warn".into();
                h.alert(
                    "domain",
                    format!("直辖超限 {} 星", p.over_domain),
                    Severity::P1,
                    target,
                );
            }
            h.kpis.push(d);
            if let Some(s) = v.galaxy.systems.iter().find(|s| {
                s.id == p.capital_system_id && s.occupied_by.as_ref().is_some_and(|o| o != id)
            }) {
                let mut target = route("territory", "map");
                target.focus = Some(ViewFocus {
                    kind: "system".into(),
                    id: s.id.clone(),
                });
                h.alert(
                    "capital",
                    "首都遭占领 · 调集援军".into(),
                    Severity::P0,
                    target,
                );
            }
        }
        Seat::Corp { corp_id: id } if *id == v.corp.id => {
            let c = &v.corp;
            let safety = reserve(w, id);
            let mut cash = kpi(
                "cash",
                "公司现金",
                c.cash.map(|n| money(n.raw())).unwrap_or("—".into()),
                safety
                    .map(|r| money(r.threshold))
                    .unwrap_or("待月结".into()),
                route("finance", "filings"),
            );
            if let (Some(r), Some(n)) = (safety, c.cash) {
                cash.gauge = Some(gauge(n.raw(), r.threshold, false));
                if n.raw() < r.threshold {
                    cash.tone = "warn".into();
                }
            }
            if c.receivership_active || cash.tone == "warn" {
                let (level, title) = if c.receivership_active {
                    (Severity::P0, "托管重整 · 核查偿付")
                } else {
                    (Severity::P1, "现金低于安全垫")
                };
                h.alert("cash", title.into(), level, cash.route_target.clone());
            }
            h.kpis.push(cash);
            let queued = c
                .workshop_tasks
                .iter()
                .filter(|t| t.completed_labor < t.total_labor)
                .count();
            h.kpis.push(kpi(
                "yards",
                "船坞泊位负载",
                format!(
                    "{}/{}",
                    c.shipyard_jobs
                        .iter()
                        .filter(|j| !j
                            .milestone_schedule
                            .as_ref()
                            .is_some_and(|m| m.in_layup_mooring))
                        .count(),
                    c.shipyard_bays
                ),
                format!("车间待制 {queued}"),
                route("production", "assembly_slipways"),
            ));
            let counts = opportunity_counts(w, id, &c.host_polity_id);
            h.kpis.push(kpi(
                "opportunities",
                "活跃商机与交付",
                format!("{} 项", counts.iter().sum::<i64>()),
                format!("{} 标 · {} 议 · {} 批", counts[0], counts[1], counts[2]),
                route("contracts", "orders"),
            ));
            let sla = c
                .science
                .as_ref()
                .filter(|_| v.month > 0)
                .map(|s| margin(&s.maintenance_summary));
            let mut k = kpi(
                "sla",
                "月度 SLA 净毛利",
                sla.map(money).unwrap_or("待月结".into()),
                if c.receivership_active {
                    "托管中".into()
                } else {
                    String::new()
                },
                route("finance", "filings"),
            );
            if sla.is_some_and(|v| v < 0) {
                k.tone = "danger".into()
            }
            h.kpis.push(k);
        }
        _ => {}
    }
    h
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct ViewFactor {
    pub label: String,
    pub value_num: i64,
    pub unit: String,
    pub display: String,
    pub tone: String,
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct ViewExplainResponse {
    pub availability: String,
    pub unit: String,
    pub scale: ViewScale,
    pub value_num: Option<i64>,
    pub composition_kind: String,
    pub bands: Vec<ViewBand>,
    pub markers: Vec<ViewMarker>,
    pub factors: Vec<ViewFactor>,
    pub fix_route: ViewRouteTarget,
}
impl ViewExplainResponse {
    fn new(value: Option<i64>, unit: &str, kind: &str, target: ViewRouteTarget) -> Self {
        Self {
            availability: if value.is_some() { "ok" } else { "pending" }.into(),
            unit: unit.into(),
            scale: ViewScale {
                min: 0,
                max: value.unwrap_or(1).max(1),
            },
            value_num: value,
            composition_kind: kind.into(),
            bands: vec![],
            markers: vec![],
            factors: vec![],
            fix_route: target,
        }
    }
    fn factor(&mut self, label: &str, n: i64, unit: &str) {
        let display = match unit {
            "mCr" => amount(n),
            "bp" => percent(n),
            _ => format!("{n} {unit}"),
        };
        self.factors.push(ViewFactor {
            label: label.into(),
            unit: unit.into(),
            value_num: n,
            display,
            tone: if n < 0 { "danger" } else { "neutral" }.into(),
        });
    }
    fn with_gauge(&mut self, g: &ViewGaugeSpec) {
        self.scale = g.scale.clone();
        self.bands = g.bands.clone();
        self.markers = g.markers.clone();
    }
}
// Limits are presentation domains, not additional game rules.
fn capacity(value: i64, limit: i64, unit: &str, label: &str) -> ViewGaugeSpec {
    ViewGaugeSpec {
        availability: if limit > 0 { "ok" } else { "pending" }.into(),
        unit: unit.into(),
        value_num: value,
        scale: ViewScale {
            min: 0,
            max: limit.max(value),
        },
        bands: vec![ViewBand {
            from: 0,
            to: limit,
            tone: "good".into(),
        }],
        markers: vec![ViewMarker {
            value: limit,
            label: label.into(),
        }],
    }
}
fn entity_explanation(
    v: &SeatView,
    w: &WorldV2,
    kind: &str,
    id: &str,
) -> Option<ViewExplainResponse> {
    match &v.seat {
        Seat::Corp { corp_id } if *corp_id == v.corp.id => match kind {
            "fom_ceiling" => {
                let f = v.patent_ecosystem.frontiers.iter().find(|f| f.id == id)?;
                let mut x = ViewExplainResponse::new(
                    Some(f.achievable_ceiling_bp),
                    "bp",
                    "constraint",
                    route("engineering", "focus"),
                );
                let mut g = capacity(
                    f.achievable_ceiling_bp,
                    f.achievable_ceiling_bp,
                    "bp",
                    "可达上限",
                );
                for (i, n) in v
                    .corp
                    .science
                    .as_ref()?
                    .fom_thresholds_bp
                    .iter()
                    .enumerate()
                {
                    g.scale.max = g.scale.max.max(*n);
                    g.markers.push(ViewMarker {
                        value: *n,
                        label: format!("第 {} 代", i + 2),
                    });
                }
                x.with_gauge(&g);
                x.factor("实测品质", f.figure_of_merit_bp, "bp");
                x.factor("研发占比", f.focus_share_bp.into(), "bp");
                x.factor("月度经费", f.monthly_budget.raw(), "mCr");
                x.factor("实证样本", f.empirical_samples.into(), "份");
                Some(x)
            }
            "duane" => {
                let c = v
                    .corp
                    .science
                    .as_ref()?
                    .components
                    .iter()
                    .find(|c| c.id == id)?;
                let mut x = ViewExplainResponse::new(
                    c.measured_specs
                        .as_ref()
                        .map(|m| i64::from(m.reliability_bp)),
                    "bp",
                    "bench_curve",
                    route("engineering", "laws_bench"),
                );
                if x.value_num.is_some() {
                    // Sample only the tested range, holding non-bench evidence fixed.
                    let end = c.bench_test_cycles;
                    let count = end.min(16);
                    for i in 0..=count {
                        let cycles =
                            (u64::from(end) * u64::from(i) / u64::from(count.max(1))) as u32;
                        let bp = crate::v2::types::compute_duane_matured_reliability_bp_with_bundle(
                            w.data(),
                            w.luts(),
                            c.initial_teething_rel_bp,
                            c.target_mature_rel_bp,
                            cycles,
                            c.sea_trial_cycles,
                            c.combat_stress_cycles,
                            c.fleet_operating_part_months,
                        );
                        x.factor(&format!("试车 {cycles} 次"), bp.into(), "bp");
                    }
                }
                Some(x)
            }
            "jit_quote" => {
                let bp = v.corp.blueprints.iter().find(|bp| bp.id == id)?;
                let q = crate::v2::corp_industry::quote_ship_build_jit(
                    w,
                    corp_id,
                    &bp.id,
                    None,
                    Some("export"),
                    Default::default(),
                );
                let mut x = ViewExplainResponse::new(
                    Some(q.grand_total_cash_due.raw()),
                    "mCr",
                    "cost",
                    route("production", "assembly_slipways"),
                );
                x.with_gauge(&capacity(
                    q.grand_total_cash_due.raw(),
                    q.corp_cash_available.raw(),
                    "mCr",
                    "可用现金",
                ));
                for (label, n) in [
                    ("材料小计", q.materials_total),
                    ("外协加价", q.components_oem_surcharge),
                    ("其中税关净额", q.tariff_net_total),
                    ("矿权节约", q.concession_savings),
                ] {
                    x.factor(label, n.raw(), "mCr");
                }
                x.factor("预计建造", q.estimated_build_days.into(), "日");
                Some(x)
            }
            _ => None,
        },
        Seat::Lord { polity_id } if kind == "court" && id == polity_id => {
            let r = &v.regime_and_parliament;
            if r.polity_id != *polity_id {
                return None;
            }
            let mut x = ViewExplainResponse::new(
                Some(i64::from(r.total_parliament_seats)),
                "席",
                "composition",
                route("court", "inner"),
            );
            x.factor("多数门槛", r.majority_parliament_seats.into(), "席");
            for delegation in &r.planet_seats {
                x.factor(&delegation.planet_name, delegation.seats.into(), "席");
            }
            x.factor(
                "已侦知地下同盟",
                r.visible_underground_pacts.len() as i64,
                "个",
            );
            x.factor("停战请愿", r.peace_petitions.len() as i64, "份");
            Some(x)
        }
        Seat::Lord { polity_id }
            if kind == "doctrine"
                && v.society.is_lord_view
                && v.society.polity_id == *polity_id =>
        {
            let e = v.society.engineering.as_ref()?;
            let axis = e
                .observable_behavior_radar
                .iter()
                .find(|a| a.axis_id == id)?;
            let mut x = ViewExplainResponse::new(
                Some(axis.ideal_bp.into()),
                "bp",
                "constraint",
                route("doctrine", "academy"),
            );
            x.factor("愿景目标", axis.ideal_bp.into(), "bp");
            if let Some(n) = axis.measured_bp {
                x.factor(
                    if axis.stale {
                        "历史观测"
                    } else {
                        "实测响应"
                    },
                    n.into(),
                    "bp",
                );
            }
            x.factor("不确定度", axis.uncertainty_bp.into(), "bp");
            Some(x)
        }
        Seat::Lord { polity_id } if kind == "diplomacy" && id != polity_id => {
            let p = v.polities.iter().find(|p| p.id == id && p.is_contacted)?;
            let mut target = route("diplomacy", "diplomacy");
            target.focus = Some(ViewFocus {
                kind: "polity".into(),
                id: id.into(),
            });
            let mut x = ViewExplainResponse::new(
                Some(p.owned_system_count.into()),
                "星系",
                "status",
                target,
            );
            x.factor("运营行星", p.operational_planet_count.into(), "星");
            x.factor("在役战舰", p.warship_count.into(), "艘");
            if let Some(war) = &p.active_war {
                x.factor("战前我方星系", war.original_own_systems.into(), "星系");
                x.factor("我方失守", war.occupied_own_systems.into(), "星系");
                x.factor("战前对方星系", war.original_enemy_systems.into(), "星系");
                x.factor("对方失守", war.occupied_enemy_systems.into(), "星系");
            }
            Some(x)
        }
        Seat::Lord { polity_id } if kind == "ship" => {
            let sh = v
                .military
                .ships
                .iter()
                .find(|s| s.id == id && s.owner_polity.as_ref() == Some(polity_id))?;
            let mut target = route("warroom", "refit");
            target.focus = Some(ViewFocus {
                kind: "ship".into(),
                id: id.into(),
            });
            let mut x = ViewExplainResponse::new(Some(sh.hp_milli), "耐久", "capacity", target);
            x.with_gauge(&capacity(sh.hp_milli, sh.max_hp_milli, "耐久", "完好"));
            x.factor("在舰", sh.crew_assigned.into(), "人");
            x.factor("最低编制", sh.crew_min.into(), "人");
            x.factor("补给", sh.supply_ratio_bp.into(), "bp");
            x.factor("训练", sh.training_bp.into(), "bp");
            Some(x)
        }
        _ => None,
    }
}

/// Explicit allow-list. Never infer hidden amounts by subtracting a counterparty's accounts.
pub fn explain(v: &SeatView, w: &WorldV2, kind: &str, id: &str) -> Option<ViewExplainResponse> {
    if kind == "alert" {
        let a = v.hud_pulse.alerts.iter().find(|a| a.id == id)?;
        if id == "capital" {
            let Seat::Lord { polity_id } = &v.seat else {
                return None;
            };
            let p = v.polities.iter().find(|p| p.id == *polity_id)?;
            let n = i64::from(p.capital_occupied_months);
            let mut x = ViewExplainResponse::new(Some(n), "月", "status", a.target.clone());
            x.factor("首都被占", n, "月");
            return Some(x);
        }
        return explain(v, w, "kpi", id);
    }
    if matches!(kind, "tax_efficiency" | "direct_rule_eff_bp") {
        let Seat::Lord { polity_id } = &v.seat else {
            return None;
        };
        let planet = planets(v, polity_id).find(|p| p.id == id)?;
        let p = v.polities.iter().find(|p| p.id == *polity_id)?;
        let mut x = ViewExplainResponse::new(
            Some(planet.direct_rule_eff_bp.into()),
            "bp",
            "constraint",
            rule(id),
        );
        x.scale.max = 10000;
        if let Some(n) = planet.cached_hops {
            x.factor("距首都", n.into(), "跳")
        }
        x.factor("直辖超限", p.over_domain.into(), "星");
        x.factor("直辖税效", planet.direct_rule_eff_bp.into(), "bp");
        x.factor("行政费估算", planet.direct_rule_admin_est.raw(), "mCr");
        return Some(x);
    }
    if !matches!(kind, "kpi" | "metric") {
        return entity_explanation(v, w, kind, id);
    }
    let key = match id {
        "c_safe" => "cash",
        "dock_load" => "yards",
        "sla_margin" => "sla",
        "cash_flow" | "taxes" => "treasury",
        "population_growth" => "population",
        "over_domain" => "domain",
        _ => id,
    };
    let k = v.hud_pulse.kpis.iter().find(|k| k.id == key)?;
    let new = |n, u, kind| ViewExplainResponse::new(n, u, kind, k.route_target.clone());
    let mut x = match &v.seat {
        Seat::Lord { polity_id } => {
            let p = v.polities.iter().find(|p| p.id == *polity_id)?;
            match id {
                "cash_flow" | "taxes" => {
                    let [tax, tariff, expense] = finances(v)?;
                    let mut x = new(
                        (v.month > 0).then_some(tax.saturating_add(tariff).saturating_add(expense)),
                        "mCr",
                        "cash_flow",
                    );
                    if v.month > 0 {
                        x.factor("税收", tax, "mCr");
                        x.factor("关税", tariff, "mCr");
                        x.factor("支出", expense, "mCr");
                        for (sector, bp) in &v.fiscal.sector_tax_bp {
                            x.factor(sector.zh_name(), (*bp).into(), "bp");
                        }
                    }
                    x
                }
                "treasury" => {
                    let mut x = new(Some(v.fiscal.treasury?.raw()), "mCr", "cash_flow");
                    if v.month > 0 {
                        for (label, n) in ["上月税收", "上月关税", "上月支出"]
                            .into_iter()
                            .zip(finances(v)?)
                        {
                            x.factor(label, n, "mCr")
                        }
                    }
                    x
                }
                "population" | "population_growth" => {
                    let rate = growth(v, polity_id);
                    let mut x = if id == "population_growth" {
                        new(rate, "bp", "weighted")
                    } else {
                        new(
                            Some(p.total_population.saturating_mul(PERSONS_PER_POP)),
                            "人",
                            "weighted",
                        )
                    };
                    if let Some(n) = rate {
                        x.factor("人口加权年化自然增速", n, "bp")
                    }
                    for pl in planets(v, polity_id) {
                        x.factor(
                            &format!(
                                "{} · {}人",
                                pl.name,
                                compact(pl.population.saturating_mul(PERSONS_PER_POP))
                            ),
                            pl.economy.demographics.annualized_natural_bp.into(),
                            "bp",
                        )
                    }
                    x
                }
                "fleet" => {
                    let mut x = new(Some(p.warship_count.into()), "舰", "summary");
                    x.factor(
                        "在编舰队",
                        v.military
                            .fleets
                            .iter()
                            .filter(|f| f.owner_polity == *polity_id)
                            .count() as i64,
                        "队",
                    );
                    x.factor("兵员合计", p.total_military_persons?, "人");
                    for (label, n) in [
                        (
                            "舰员",
                            v.military
                                .pop_pools
                                .iter()
                                .map(|p| p.assigned_ship_persons)
                                .sum(),
                        ),
                        (
                            "在训",
                            v.military
                                .pop_pools
                                .iter()
                                .map(|p| p.training_persons)
                                .sum(),
                        ),
                        (
                            "预备役",
                            v.military
                                .pop_pools
                                .iter()
                                .map(|p| p.naval_reserve_persons)
                                .sum(),
                        ),
                    ] {
                        x.factor(label, n, "人")
                    }
                    x
                }
                "domain" | "over_domain" => {
                    let mut x = new(
                        Some(
                            if id == "domain" {
                                p.direct_domain_used
                            } else {
                                p.over_domain
                            }
                            .into(),
                        ),
                        "星",
                        "constraint",
                    );
                    x.factor("直辖上限", p.direct_domain_limit.into(), "星");
                    x.factor("超出定额", p.over_domain.into(), "星");
                    for pl in planets(v, polity_id).filter(|p| p.governance_mode == "direct_rule") {
                        x.factor(
                            &format!("{} · 税效", pl.name),
                            pl.direct_rule_eff_bp.into(),
                            "bp",
                        )
                    }
                    x
                }
                _ => return None,
            }
        }
        Seat::Corp { corp_id } if *corp_id == v.corp.id => {
            let c = &v.corp;
            match id {
                "cash" | "c_safe" => {
                    let r = reserve(w, corp_id);
                    let mut x = new(
                        if id == "cash" {
                            Some(c.cash?.raw())
                        } else {
                            r.map(|r| r.threshold)
                        },
                        "mCr",
                        "constraint",
                    );
                    if let Some(r) = r {
                        x.factor("月结安全垫", r.threshold, "mCr");
                        for (label, n) in [
                            ("固定运维准备", r.fixed),
                            ("研发备付", r.research),
                            ("最小龙骨料款", r.keel),
                            ("排队预付", r.prepaid),
                        ] {
                            if let Some(n) = n {
                                x.factor(label, n, "mCr")
                            }
                        }
                    }
                    x
                }
                "yards" | "dock_load" => {
                    let mut x = new(
                        Some(
                            c.shipyard_jobs
                                .iter()
                                .filter(|j| {
                                    !j.milestone_schedule
                                        .as_ref()
                                        .is_some_and(|m| m.in_layup_mooring)
                                })
                                .count() as i64,
                        ),
                        "泊位",
                        "capacity",
                    );
                    for y in &c.assembly_yards {
                        x.factor(
                            &format!("{} · 共 {} 泊位", y.scale.label_zh(), y.berths),
                            c.shipyard_jobs
                                .iter()
                                .filter(|j| {
                                    j.yard_scale == y.scale
                                        && !j
                                            .milestone_schedule
                                            .as_ref()
                                            .is_some_and(|m| m.in_layup_mooring)
                                })
                                .count() as i64,
                            "泊位",
                        )
                    }
                    x.factor(
                        "待制工单",
                        c.workshop_tasks
                            .iter()
                            .filter(|t| t.completed_labor < t.total_labor)
                            .count() as i64,
                        "单",
                    );
                    x
                }
                "opportunities" => {
                    let counts = opportunity_counts(w, corp_id, &c.host_polity_id);
                    let mut x = new(Some(counts.iter().sum()), "项", "sum");
                    for (label, n) in ["开放招标", "路演议价", "交付批次"].into_iter().zip(counts)
                    {
                        x.factor(label, n, "项")
                    }
                    x
                }
                "sla" | "sla_margin" => {
                    let m = &c.science.as_ref()?.maintenance_summary;
                    let mut x = new((v.month > 0).then(|| margin(m)), "mCr", "sum");
                    if v.month > 0 {
                        x.factor("整舰维保收入", m.last_month_sla_revenue.raw(), "mCr");
                        x.factor("外购零件", -m.last_month_vendor_part_upkeep.raw(), "mCr");
                        x.factor("驻场维保", -m.last_month_inhouse_service_cost.raw(), "mCr")
                    }
                    x
                }
                _ => return None,
            }
        }
        _ => return None,
    };
    if key == "yards" {
        x.with_gauge(&capacity(
            x.value_num?,
            v.corp.shipyard_bays.into(),
            "泊位",
            "泊位总数",
        ));
    }
    if id == key || id == "c_safe" {
        if let Some(g) = &k.gauge {
            x.with_gauge(g)
        }
    }
    Some(x)
}

/// Occurrences last until the group clears. Revision is monotonically increasing per seat.
pub fn advance_alerts(
    prev: &SeatView,
    next: &mut SeatView,
    revision: u64,
    events: &mut Vec<String>,
) {
    let mut changed = false;
    for a in &mut next.hud_pulse.alerts {
        let old = prev
            .hud_pulse
            .alerts
            .iter()
            .find(|p| p.group_key == a.group_key);
        let id = old.map_or(revision, |p| p.episode_id);
        if id != a.episode_id {
            a.episode_id = id;
            changed = true
        }
        if old.is_none_or(|p| p.escalation_stage < a.escalation_stage) {
            events.push(format!("【态势】{:?} · {}", a.severity, a.title));
        }
    }
    if changed {
        next.view_hash.clear();
        next.view_hash = format!(
            "{:016x}",
            fnv1a64(&serde_json::to_vec(next).unwrap_or_default())
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::v2::{
        ai::V2AiWeights,
        engine::{new_world_v2, step_day_v2},
        types::{GalaxySpec, V2RulesConfig},
    };
    fn room() -> (WorldV2, Seat, Seat) {
        let w = new_world_v2(
            "hud_test".into(),
            &GalaxySpec {
                map_seed: "hud_read_model".into(),
                system_count: 30,
                empire_count: 3,
                use_static_test_map: false,
            },
            "晨星".into(),
            "远航".into(),
            false,
            false,
            V2RulesConfig::default(),
        )
        .unwrap();
        let lord = Seat::Lord {
            polity_id: w.player_polity_id.clone(),
        };
        let corp = Seat::Corp {
            corp_id: w.player_corp_id.clone(),
        };
        (w, lord, corp)
    }
    #[test]
    fn history_series_zero_dirty_on_ordinary_days() {
        let (mut w, l, c) = room();
        let mut prev = project_both_seats(&w, &l, &c);
        let mut days = 0;
        for day in 1..=390 {
            step_day_v2(&mut w, &V2AiWeights::default()).unwrap();
            if day > 110 && day % 30 != 0 {
                continue;
            }
            let next = project_both_seats(&w, &l, &c);
            for (a, b) in [(&prev.0, &next.0), (&prev.1, &next.1)] {
                let dirty = diff_seat_views(a, b);
                assert_eq!(dirty.iter().any(|k| k == "history_series"), day % 30 == 0);
                if day % 30 != 0 {
                    assert_eq!(a.history_series, b.history_series);
                }
            }
            if day % 30 != 0 {
                days += 1;
            }
            prev = next;
        }
        assert!(days >= 100);
        for v in [&prev.0, &prev.1] {
            assert_eq!(v.history_series.kpis.len(), 4);
            assert_eq!(v.history_series.commodities.len(), 14);
            for row in v
                .history_series
                .kpis
                .values()
                .chain(v.history_series.commodities.values())
            {
                assert_eq!(row.points.len(), 12);
                assert!(row.points.iter().all(|(d, _)| d % 30 == 0));
            }
        }
        assert!(prev.0.history_series.filings.is_empty());
        assert_eq!(prev.1.history_series.filings["sla"].points.len(), 8);
        assert_eq!(
            explain(&prev.1, &w, "kpi", "c_safe").unwrap().availability,
            "ok"
        );
    }
    #[test]
    fn demobilization_can_be_recalled_from_lord_projection_only() {
        let (mut w, l, c) = room();
        let id = w.player_polity_id.clone();
        let cap = w.polities[&id].capital_planet_id.clone();
        let (before, _) = project_both_seats(&w, &l, &c);
        crate::v2::military::demobilize_crew(&mut w, &id, &cap, 100).unwrap();
        let (lord, corp) = project_both_seats(&w, &l, &c);
        assert_ne!(before.military, lord.military);
        assert!(corp.military.pop_pools.is_empty());
        let pool = lord
            .military
            .pop_pools
            .iter()
            .find(|p| p.planet_id == cap)
            .unwrap();
        let job = &pool.demob_queue[0];
        assert_eq!(job.persons, 100);
        assert!(job.days_left > 0);
        crate::v2::military::cancel_demobilization(&mut w, &id, &pool.planet_id, &job.id).unwrap();
        let (after, _) = project_both_seats(&w, &l, &c);
        assert_eq!(before.military.pop_pools, after.military.pop_pools);
        w.ledger.verify_invariants().unwrap();
    }

    #[test]
    fn political_explanations_require_visible_lord_targets() {
        let (w, l, c) = room();
        let (mut lord, corp) = project_both_seats(&w, &l, &c);
        let id = lord.society.polity_id.clone();
        let axis = lord
            .society
            .engineering
            .as_ref()
            .unwrap()
            .observable_behavior_radar[0]
            .axis_id
            .clone();
        let other = lord.polities.iter_mut().find(|p| p.id != id).unwrap();
        other.is_contacted = false;
        let rival = other.id.clone();
        assert!(explain(&lord, &w, "diplomacy", &rival).is_none());
        lord.polities
            .iter_mut()
            .find(|p| p.id == rival)
            .unwrap()
            .is_contacted = true;
        for (kind, key) in [("court", &id), ("doctrine", &axis), ("diplomacy", &rival)] {
            let detail = explain(&lord, &w, kind, key).unwrap();
            assert_eq!(detail.fix_route.domain, kind);
            assert!(!detail.factors.is_empty());
            assert!(explain(&corp, &w, kind, key).is_none());
            assert!(explain(&lord, &w, kind, "missing").is_none());
        }
    }

    #[test]
    fn industrial_explanations_follow_seat_and_entity() {
        let (w, l, c) = room();
        let (lord, corp) = project_both_seats(&w, &l, &c);
        for (kind, id) in [
            ("metric", "dock_load"),
            ("metric", "sla_margin"),
            ("metric", "opportunities"),
            (
                "fom_ceiling",
                corp.patent_ecosystem.frontiers[0].id.as_str(),
            ),
            ("jit_quote", corp.corp.blueprints[0].id.as_str()),
            (
                "duane",
                corp.corp.science.as_ref().unwrap().components[0]
                    .id
                    .as_str(),
            ),
        ] {
            let x = explain(&corp, &w, kind, id).unwrap();
            if kind == "fom_ceiling" {
                assert_eq!(x.markers.len(), 6);
            }
            assert!(explain(&lord, &w, kind, id).is_none());
            assert!(explain(&corp, &w, kind, "missing").is_none());
        }
        for (kind, id) in [
            ("metric", "cash_flow"),
            ("ship", lord.military.ships[0].id.as_str()),
        ] {
            assert!(explain(&lord, &w, kind, id).is_some());
            assert!(explain(&corp, &w, kind, id).is_none());
        }
        assert!(lord.corp.blueprints.iter().all(|b| b.deck_layout.is_none()));
    }
    #[test]
    fn hud_pulse_alerts_and_explain_are_seat_private() {
        let (mut w, l, c) = room();
        let (lord, corp) = project_both_seats(&w, &l, &c);
        for (v, other) in [(&lord, &corp), (&corp, &lord)] {
            assert_eq!(v.hud_pulse.kpis.len(), 4);
            assert!(serde_json::to_vec(&v.hud_pulse).unwrap().len() < 1536);
            for k in &v.hud_pulse.kpis {
                assert!(explain(v, &w, "kpi", &k.id).is_some(), "{}", k.id);
                assert!(explain(other, &w, "kpi", &k.id).is_none());
            }
        }
        let mut changed = w.clone();
        changed
            .polities
            .get_mut(&w.player_polity_id)
            .unwrap()
            .last_monthly_tax_revenue = Milli(99123456);
        assert_eq!(project_seat_view(&changed, &c).hud_pulse, corp.hud_pulse);
        w.corps
            .get_mut(&w.player_corp_id)
            .unwrap()
            .receivership_active = true;
        let (lord2, mut corp2) = project_both_seats(&w, &l, &c);
        assert_eq!(lord.hud_pulse, lord2.hud_pulse);
        assert!(explain(&lord2, &w, "alert", "cash").is_none());
        assert!(explain(&lord2, &w, "kpi", "c_safe").is_none());
        assert!(explain(&corp2, &w, "alert", "cash").is_some());
        let mut events = vec![];
        advance_alerts(&corp, &mut corp2, 5, &mut events);
        let mut same = corp2.clone();
        advance_alerts(&corp2, &mut same, 6, &mut events);
        assert_eq!(events.len(), 1);
        assert_eq!(corp2.hud_pulse, same.hud_pulse);
        advance_alerts(&corp, &mut same, 9, &mut events);
        assert_eq!(events.len(), 2);
        assert_eq!(same.hud_pulse.alerts[0].episode_id, 9);
    }

    #[test]
    fn domain_alert_resolves_after_governor_appointment() {
        let (mut w, l, c) = room();
        let pid = w.player_polity_id.clone();
        let cap = w.polities[&pid].capital_planet_id.clone();
        let mut extra = w.galaxy.planets[&cap].clone();
        let id = "new_domain".to_string();
        extra.id = id.clone();
        let mut record = w.governance.planets[&cap].clone();
        record.planet_id = id.clone();
        w.governance.planets.insert(id.clone(), record);
        w.galaxy
            .systems
            .get_mut(&extra.system_id)
            .unwrap()
            .planet_ids
            .push(id.clone());
        w.galaxy.planets.insert(id.clone(), extra);
        let (before, other) = project_both_seats(&w, &l, &c);
        let alert = before
            .hud_pulse
            .alerts
            .iter()
            .find(|a| a.id == "domain")
            .unwrap();
        assert_eq!(alert.severity, Severity::P1);
        assert_eq!(alert.target, rule(&id));
        assert!(explain(&other, &w, "tax_efficiency", &id).is_none());
        assert!(explain(&other, &w, "alert", "domain").is_none());
        assert_eq!(
            explain(&before, &w, "kpi", "over_domain")
                .unwrap()
                .value_num,
            Some(1)
        );
        let candidate = before.governance.candidates[0].id.clone();
        crate::v2::governance::appoint_governor(&mut w, &pid, &id, &candidate, None).unwrap();
        let after = project_seat_view(&w, &l);
        assert!(explain(&after, &w, "alert", "domain").is_none());
        assert_eq!(
            explain(&after, &w, "kpi", "over_domain").unwrap().value_num,
            Some(0)
        );
        assert!(diff_seat_views(&before, &after)
            .iter()
            .any(|s| s == "hud_pulse"));
    }
}

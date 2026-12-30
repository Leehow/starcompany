//! Phase 1 — Typed 9-Axis Institutional Engineering Compiler, Per-Link Series Reliability,
//! Pre-Commitment Pilot Exposure Reservation & ResearchAndTalent 7-Stage Settlement.
//!
//! Hard Engineering Invariants (`06_final_design.md` §2.1–2.4, §3.3):
//! - 100% pure-integer (`i64`/`i128`/`Milli`/`bp`), deterministic `BTreeMap`/`BTreeSet` ONLY.
//! - Canonical hash identity over `(domain, typed_axes, method_dag, method_versions)` — renaming
//!   NEVER transfers per-link maturity!
//! - Series operational reliability `Π R_l / B^(k-1)` computed iteratively in `i128` (NEVER average!).
//! - `compile_institution_from_obs` accepts `&SeatObservation` ONLY — ZERO `&WorldV2` or `&HiddenSocietyTruth`!
//! - Pre-commitment pilot exposure reservation blocks unbounded `joint_liability` & caps max liability.

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::hooks::CoreError;
use crate::milli::Milli;
use crate::v2::policy_host::eval_data_lua_policy;
use crate::v2::society::behavior::{
    div_trunc_zero, BakedBehaviorParams, SocialTruthHost, BP_SCALE, HIDDEN_TRAIT_COUNT,
};
use crate::v2::society::cohort::{AgeBand, BakedCohortParams, OccupationKind};
use crate::v2::society::state::{
    DiagnosticCard, PolicyScope, SeatObservation, CivilStratum,
};
use crate::v2::types::{
    fnv1a64, AccountId, ColonizationStage, PolityId, WorldV2, DAYS_PER_MONTH_V2,
};

// ============================= 1. Core Strongly-Typed Institutional Structures =============================

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SocialDiscipline {
    Psychology,
    Sociology,
    Economics,
    Education,
    PoliticalScience,
}

impl SocialDiscipline {
    pub const ALL: [Self; 5] = [
        Self::Psychology,
        Self::Sociology,
        Self::Economics,
        Self::Education,
        Self::PoliticalScience,
    ];

    pub fn key(self) -> &'static str {
        match self {
            Self::Psychology => "psychology",
            Self::Sociology => "sociology",
            Self::Economics => "economics",
            Self::Education => "education",
            Self::PoliticalScience => "political_science",
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "psychology" | "psych" => Some(Self::Psychology),
            "sociology" | "soc" => Some(Self::Sociology),
            "economics" | "econ" => Some(Self::Economics),
            "education" | "edu" => Some(Self::Education),
            "political_science" | "politics" | "pol" => Some(Self::PoliticalScience),
            _ => None,
        }
    }

    pub fn label_zh(self) -> &'static str {
        match self {
            Self::Psychology => "心理学",
            Self::Sociology => "社会学",
            Self::Economics => "经济学",
            Self::Education => "教育学",
            Self::PoliticalScience => "政治学",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum InstitutionDomain {
    ResearchAndTalent,
    ResourceConsortium,
    CorporateGovernance,
    MilitaryOrganization,
    FiscalAndAdministration,
}

impl InstitutionDomain {
    pub const ALL: [Self; 5] = [
        Self::ResearchAndTalent,
        Self::ResourceConsortium,
        Self::CorporateGovernance,
        Self::MilitaryOrganization,
        Self::FiscalAndAdministration,
    ];

    pub fn key(self) -> &'static str {
        match self {
            Self::ResearchAndTalent => "research_and_talent",
            Self::ResourceConsortium => "resource_consortium",
            Self::CorporateGovernance => "corporate_governance",
            Self::MilitaryOrganization => "military_organization",
            Self::FiscalAndAdministration => "fiscal_and_administration",
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "research_and_talent" | "research" | "talent" => Some(Self::ResearchAndTalent),
            "resource_consortium" | "consortium" | "ore" => Some(Self::ResourceConsortium),
            "corporate_governance" | "corporate" | "corp" => Some(Self::CorporateGovernance),
            "military_organization" | "military" | "army" => Some(Self::MilitaryOrganization),
            "fiscal_and_administration" | "fiscal" | "admin" => Some(Self::FiscalAndAdministration),
            _ => None,
        }
    }

    pub fn label_zh(self) -> &'static str {
        match self {
            Self::ResearchAndTalent => "科研与人才培养",
            Self::ResourceConsortium => "跨星资源与封地协作",
            Self::CorporateGovernance => "企业治理与产权审计",
            Self::MilitaryOrganization => "军队组织与征募体系",
            Self::FiscalAndAdministration => "地方行政与财政监督",
        }
    }
}

/// Typed axis value supporting single choice or weighted pair (`primary_weight_bp ∈ 0..=10_000`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct TypedAxisChoice {
    pub primary: String,
    pub secondary: Option<String>,
    pub primary_weight_bp: u16,
}

impl Default for TypedAxisChoice {
    fn default() -> Self {
        Self {
            primary: String::new(),
            secondary: None,
            primary_weight_bp: 10_000,
        }
    }
}

impl TypedAxisChoice {
    pub fn single(id: impl Into<String>) -> Self {
        Self {
            primary: id.into(),
            secondary: None,
            primary_weight_bp: 10_000,
        }
    }

    pub fn canonical_repr(&self) -> String {
        let p = self.primary.trim().to_ascii_lowercase();
        let w = self.primary_weight_bp.min(10_000);
        match self.secondary.as_deref().map(str::trim).filter(|s| !s.is_empty() && w < 10_000) {
            Some(sec) => {
                let s = sec.to_ascii_lowercase();
                if s == p {
                    p
                } else {
                    format!("{p}:{w}+{s}:{}", 10_000 - w)
                }
            }
            None => p,
        }
    }
}

/// Strongly-typed 9-axis institutional configuration (closes PA-B4 / M1).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct TypedInstitutionAxes9 {
    pub ownership: TypedAxisChoice,
    pub distribution: TypedAxisChoice,
    pub incentives: TypedAxisChoice,
    pub decision_making: TypedAxisChoice,
    pub risk_bearing: TypedAxisChoice,
    pub talent_selection: TypedAxisChoice,
    pub information_flow: TypedAxisChoice,
    pub org_structure: TypedAxisChoice,
    pub liability: TypedAxisChoice,
}

impl TypedInstitutionAxes9 {
    pub fn default_for_domain(data: &sc_v2_data::types::CompiledV2Data, domain: InstitutionDomain) -> Self {
        let ptr = format!("/society/institutional_engineering/domains/{}/default_axes", domain.key());
        let get = |k: &str, fb: &str| -> TypedAxisChoice {
            let v = data
                .section(&ptr)
                .and_then(|o| o.get(k))
                .and_then(serde_json::Value::as_str)
                .unwrap_or(fb);
            TypedAxisChoice::single(v)
        };
        Self {
            ownership: get("ownership", "state_owned"),
            distribution: get("distribution", "fixed_salary"),
            incentives: get("incentives", "money"),
            decision_making: get("decision_making", "consultative"),
            risk_bearing: get("risk_bearing", "enterprise"),
            talent_selection: get("talent_selection", "open_signup"),
            information_flow: get("information_flow", "tiered_report"),
            org_structure: get("org_structure", "centralized"),
            liability: get("liability", "limited_liability"),
        }
    }

    pub fn pairs(&self) -> [(&'static str, &TypedAxisChoice); 9] {
        [
            ("ownership", &self.ownership),
            ("distribution", &self.distribution),
            ("incentives", &self.incentives),
            ("decision_making", &self.decision_making),
            ("risk_bearing", &self.risk_bearing),
            ("talent_selection", &self.talent_selection),
            ("information_flow", &self.information_flow),
            ("org_structure", &self.org_structure),
            ("liability", &self.liability),
        ]
    }

    pub fn canonical_repr(&self) -> String {
        self.pairs()
            .iter()
            .map(|(k, v)| format!("{k}={}", v.canonical_repr()))
            .collect::<Vec<_>>()
            .join("|")
    }
}

/// Ordered operational execution DAG of mounted `MethodSpec`s (strictly acyclic!).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct MethodDag {
    pub nodes: Vec<String>,
    pub edges: Vec<(u8, u8)>,
}

impl MethodDag {
    pub fn canonicalize(&mut self) {
        let mut clean_nodes: Vec<String> = Vec::new();
        let mut remap: BTreeMap<usize, u8> = BTreeMap::new();
        for (i, n) in self.nodes.iter().enumerate() {
            let k = n.trim().to_ascii_lowercase();
            if k.is_empty() {
                continue;
            }
            if let Some(pos) = clean_nodes.iter().position(|x| x == &k) {
                remap.insert(i, pos as u8);
            } else if clean_nodes.len() < 16 {
                remap.insert(i, clean_nodes.len() as u8);
                clean_nodes.push(k);
            }
        }
        let mut clean_edges: BTreeSet<(u8, u8)> = BTreeSet::new();
        for &(u, v) in &self.edges {
            if let (Some(&nu), Some(&nv)) = (remap.get(&(u as usize)), remap.get(&(v as usize))) {
                if nu < nv {
                    clean_edges.insert((nu, nv));
                }
            }
        }
        self.nodes = clean_nodes;
        self.edges = clean_edges.into_iter().collect();
    }

    pub fn has_method(&self, method_id: &str) -> bool {
        self.nodes.iter().any(|n| n == method_id)
    }

    pub fn canonical_repr(&self) -> String {
        let mut n = self.nodes.clone();
        n.sort();
        let e: Vec<String> = self.edges.iter().map(|(u, v)| format!("{u}->{v}")).collect();
        format!("N:[{}];E:[{}]", n.join(","), e.join(","))
    }
}

/// Immutable canonical institutional blueprint version.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct InstitutionVersion {
    pub version_id: String,
    pub domain: InstitutionDomain,
    pub name_zh: String,
    pub axes: TypedInstitutionAxes9,
    pub method_dag: MethodDag,
    pub created_month: u32,
}

impl Default for InstitutionVersion {
    fn default() -> Self {
        Self {
            version_id: String::new(),
            domain: InstitutionDomain::ResearchAndTalent,
            name_zh: String::new(),
            axes: TypedInstitutionAxes9::default(),
            method_dag: MethodDag::default(),
            created_month: 0,
        }
    }
}

/// Canonical operation-graph hash identity: renaming `name_zh` NEVER changes `version_id` or transfers maturity!
pub fn canonical_institution_hash(
    domain: InstitutionDomain,
    axes: &TypedInstitutionAxes9,
    dag: &MethodDag,
) -> String {
    let payload = format!("{}::{}::{}", domain.key(), axes.canonical_repr(), dag.canonical_repr());
    let h = fnv1a64(payload.as_bytes());
    format!("inst_{}_{:010x}", domain.key(), h & 0x00ff_ffff_ffff)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum InstitutionLifecycle {
    Draft,
    Piloting,
    Enacted,
    Retired,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct LinkMaturityState {
    pub link_id: String,
    pub label_zh: String,
    pub required_method_id: String,
    pub method_mounted: bool,
    pub exposure_accumulated: i64,
    pub verified_batches: u32,
    pub maturity_bp: u16,
    pub capability_bp: u16,
    pub reliability_bp: u16,
    pub active_failure_zh: Option<String>,
}

/// Active piloting or enacted runtime record for an `InstitutionVersion`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct InstitutionRuntimeRecord {
    pub runtime_id: String,
    pub version_id: String,
    pub domain: InstitutionDomain,
    pub lifecycle: InstitutionLifecycle,
    pub scope: PolicyScope,
    pub started_day: u64,
    pub completes_day: u64,
    pub months_total: u8,
    pub rules_rev: u32,
    /// Pre-commitment pilot exposure reservation (closes B6!).
    pub authorized_exposure_cap_cr: i64,
    pub realized_loss_cr: i64,
    pub unsettled_max_liability_cr: i64,
    pub escrowed_budget_mcr: i64,
    pub spent_budget_mcr: i64,
    /// Per-link operational maturity & reliability states.
    pub links: Vec<LinkMaturityState>,
    /// True series reliability `Π R_l / B^(k-1)` (`0..=10_000 bp`).
    pub series_reliability_bp: u16,
    pub bottleneck_link_id: String,
    pub bottleneck_reason_zh: String,
    pub last_failure_diagnosis_zh: Option<String>,
    /// Real coverage-scaled interstellar rollout duration (`0` = fully deployed / instant legacy).
    #[serde(default)]
    pub rollout_total_days: u32,
    #[serde(default)]
    pub rollout_days_left: u32,
    #[serde(default)]
    pub rollout_planets_done: u32,
    #[serde(default)]
    pub rollout_planets_total: u32,
}

impl Default for InstitutionRuntimeRecord {
    fn default() -> Self {
        Self {
            runtime_id: String::new(),
            version_id: String::new(),
            domain: InstitutionDomain::ResearchAndTalent,
            lifecycle: InstitutionLifecycle::Draft,
            scope: PolicyScope::EmpireWide,
            started_day: 0,
            completes_day: 0,
            months_total: 0,
            rules_rev: 1,
            authorized_exposure_cap_cr: 0,
            realized_loss_cr: 0,
            unsettled_max_liability_cr: 0,
            escrowed_budget_mcr: 0,
            spent_budget_mcr: 0,
            links: Vec::new(),
            series_reliability_bp: 0,
            bottleneck_link_id: String::new(),
            bottleneck_reason_zh: String::new(),
            last_failure_diagnosis_zh: None,
            rollout_total_days: 0,
            rollout_days_left: 0,
            rollout_planets_done: 0,
            rollout_planets_total: 0,
        }
    }
}

/// Real observable telemetry for `ResearchAndTalent` coupled directly to MegaCorp hiring (closes M5/PA-M2!).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ResearchTalentTelemetry {
    pub active_version_id: Option<String>,
    pub recruited_researchers_last_month: i64,
    pub academy_research_pool: i64,
    /// Realized intrinsic curiosity purity (`0..=10_000 bp`) of `AcademyResearch` cohorts.
    pub curiosity_purity_bp: u16,
    /// Realized effective innovation throughput multiplier (`7000..=15500 bp`, `10_000 = 1.0×`).
    /// Consumed directly by host polity's MegaCorp when hiring real local researchers!
    pub realized_research_talent_eff_bp: u16,
    /// Monthly fiscal wage/grant outflow spent on the active institution (`Milli` raw).
    pub monthly_talent_spend_mcr: i64,
    pub series_reliability_bp: u16,
    pub active_failure_mode_id: Option<String>,
    pub active_failure_zh: Option<String>,
    pub months_operating: u32,
}

impl Default for ResearchTalentTelemetry {
    fn default() -> Self {
        Self {
            active_version_id: None,
            recruited_researchers_last_month: 0,
            academy_research_pool: 0,
            curiosity_purity_bp: 5_000,
            realized_research_talent_eff_bp: 10_000,
            monthly_talent_spend_mcr: 0,
            series_reliability_bp: 0,
            active_failure_mode_id: None,
            active_failure_zh: None,
            months_operating: 0,
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ResourceConsortiumTelemetry {
    pub active_version_id: Option<String>,
    pub participating_fiefs: u32,
    pub verified_ore_milli_last_month: i64,
    pub ghost_leakage_milli_last_month: i64,
    pub cumulative_equity_transferred_bp: u32,
    pub series_reliability_bp: u16,
    pub active_failure_mode_id: Option<String>,
    pub active_failure_zh: Option<String>,
    pub months_operating: u32,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct DomainInstitutionalTelemetry {
    pub active_version_id: Option<String>,
    pub series_reliability_bp: u16,
    /// Domain primary KPI in `bp` (`10_000 = baseline`):
    /// - CorporateGovernance: domestic capital efficiency (`bp`)
    /// - MilitaryOrganization: recruitment & command readiness (`bp`)
    /// - FiscalAndAdministration: fiscal & telemetry fidelity (`bp`)
    pub primary_kpi_bp: u16,
    /// Domain secondary real quantity (e.g., recruited military reserve heads, tunneled mCr, or skim prevented mCr).
    pub secondary_metric_raw: i64,
    pub active_failure_mode_id: Option<String>,
    pub active_failure_zh: Option<String>,
    pub months_operating: u32,
}

// ============================= 2. Compiled Domain Flow Graph & Preview Types =============================

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct DomainFlowLinkView {
    pub link_id: String,
    pub label_zh: String,
    pub actor_from_zh: String,
    pub actor_to_zh: String,
    pub flow_label_zh: String,
    pub required_method_id: String,
    pub required_method_label_zh: String,
    pub method_mounted: bool,
    pub method_unlocked: bool,
    pub maturity_bp: u16,
    pub capability_bp: u16,
    pub reliability_bp: u16,
    pub is_bottleneck: bool,
    pub failure_mode_id: String,
    pub failure_label_zh: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct InstitutionCompilePreview {
    pub ok: bool,
    pub canonical_version_id: String,
    pub domain: String,
    pub has_unbounded_liability: bool,
    pub estimated_monthly_cost_cr: i64,
    pub theoretical_potential_low_bp: i32,
    pub theoretical_potential_high_bp: i32,
    pub series_reliability_bp: u16,
    pub bottleneck_link_id: String,
    pub bottleneck_reason_zh: String,
    pub links: Vec<DomainFlowLinkView>,
    pub card: DiagnosticCard,
}

#[derive(Debug, Clone, Copy, Default)]
pub struct CompiledAxisAggregate {
    pub cost_bp: i64,
    pub autonomy_bp: i64,
    pub curiosity_pull_bp: i64,
    pub extrinsic_pull_bp: i64,
    pub screening_bp: i64,
    pub audit_need_bp: i64,
    pub has_unbounded_liability: bool,
}

thread_local! {
    /// Deterministic bundle-hash-keyed cache eliminating repeated JSON array linear scans in hot loops!
    static AXIS_CATALOG_CACHE: RefCell<(String, BTreeMap<(String, String), CompiledAxisAggregate>)> =
        const { RefCell::new((String::new(), BTreeMap::new())) };
}

fn ensure_axis_cache_loaded(
    data: &sc_v2_data::types::CompiledV2Data,
    cache: &mut (String, BTreeMap<(String, String), CompiledAxisAggregate>),
) -> Result<(), CoreError> {
    if cache.0 == data.bundle_hash && !cache.1.is_empty() {
        return Ok(());
    }
    let Some(cat) = data
        .section("/society/institutional_engineering/axes_catalog")
        .and_then(serde_json::Value::as_object)
    else {
        return Err(CoreError::InvalidAction("制度九维属性库缺失".into()));
    };
    cache.1.clear();
    for (axis_key, axis_val) in cat {
        if let Some(opts) = axis_val.get("options").and_then(serde_json::Value::as_array) {
            for o in opts {
                if let Some(id) = o.get("id").and_then(serde_json::Value::as_str) {
                    let g = |f: &str| o.get(f).and_then(serde_json::Value::as_i64).unwrap_or(0);
                    cache.1.insert(
                        (axis_key.clone(), id.to_string()),
                        CompiledAxisAggregate {
                            cost_bp: g("cost_bp"),
                            autonomy_bp: g("autonomy_bp"),
                            curiosity_pull_bp: g("curiosity_pull_bp"),
                            extrinsic_pull_bp: g("extrinsic_pull_bp"),
                            screening_bp: g("screening_bp"),
                            audit_need_bp: g("audit_need_bp"),
                            has_unbounded_liability: g("unbounded_exposure") > 0,
                        },
                    );
                }
            }
        }
    }
    cache.0 = data.bundle_hash.clone();
    Ok(())
}

/// Pure-integer aggregation of all 9 typed axes strictly from Layer-1 JSON catalog (bundle-hash cached!).
pub fn aggregate_axes_from_data(
    data: &sc_v2_data::types::CompiledV2Data,
    axes: &TypedInstitutionAxes9,
) -> Result<CompiledAxisAggregate, CoreError> {
    AXIS_CATALOG_CACHE.with(|cell| {
        let mut cache = cell.borrow_mut();
        ensure_axis_cache_loaded(data, &mut cache)?;
        let mut agg = CompiledAxisAggregate::default();
        for (axis_key, choice) in axes.pairs() {
            let p_key = (axis_key.to_string(), choice.primary.trim().to_string());
            let Some(&p) = cache.1.get(&p_key) else {
                return Err(CoreError::InvalidAction(format!(
                    "制度轴 {axis_key} 不存在选项 {}",
                    choice.primary
                )));
            };
            let w1 = i64::from(choice.primary_weight_bp.min(10_000));
            let w2 = 10_000 - w1;
            let s_opt = if w2 > 0 {
                if let Some(sec_id) = choice.secondary.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
                    let s_key = (axis_key.to_string(), sec_id.to_string());
                    let Some(&s) = cache.1.get(&s_key) else {
                        return Err(CoreError::InvalidAction(format!(
                            "制度轴 {axis_key} 不存在选项 {sec_id}"
                        )));
                    };
                    Some(s)
                } else {
                    None
                }
            } else {
                None
            };
            let blend = |v1: i64, v2_opt: Option<i64>| -> i64 {
                match v2_opt {
                    Some(v2) => div_trunc_zero(i128::from(v1) * i128::from(w1) + i128::from(v2) * i128::from(w2), BP_SCALE) as i64,
                    None => v1,
                }
            };
            agg.cost_bp += blend(p.cost_bp, s_opt.map(|s| s.cost_bp));
            agg.autonomy_bp += blend(p.autonomy_bp, s_opt.map(|s| s.autonomy_bp));
            agg.curiosity_pull_bp += blend(p.curiosity_pull_bp, s_opt.map(|s| s.curiosity_pull_bp));
            agg.extrinsic_pull_bp += blend(p.extrinsic_pull_bp, s_opt.map(|s| s.extrinsic_pull_bp));
            agg.screening_bp += blend(p.screening_bp, s_opt.map(|s| s.screening_bp));
            agg.audit_need_bp += blend(p.audit_need_bp, s_opt.map(|s| s.audit_need_bp));
            if p.has_unbounded_liability || s_opt.is_some_and(|s| s.has_unbounded_liability) {
                agg.has_unbounded_liability = true;
            }
        }
        Ok(agg)
    })
}

/// Pure-integer maturity formula `M_l = M_floor + (M_ceil - M_floor) * E / (E + H)` (closes M2!).
#[inline]
pub fn compute_link_maturity_bp(exposure: i64, half_sat: i64, m_floor_bp: i64, m_ceil_bp: i64) -> u16 {
    let e = exposure.max(0);
    let h = half_sat.max(1);
    let span = (m_ceil_bp - m_floor_bp).max(0);
    let add = div_trunc_zero(i128::from(span) * i128::from(e), i128::from(e + h)) as i64;
    (m_floor_bp + add).clamp(0, 10_000) as u16
}

/// Compile & preview an institution blueprint strictly from public `&SeatObservation` (ZERO `&WorldV2` / hidden truth!).
pub fn compile_institution_from_obs(
    data: &std::sync::Arc<sc_v2_data::types::CompiledV2Data>,
    luts: Option<&sc_v2_data::ops::lut::BakedLutBank>,
    obs: &SeatObservation,
    domain: InstitutionDomain,
    axes: &TypedInstitutionAxes9,
    raw_dag: &MethodDag,
    unlocked_methods: &BTreeMap<String, u16>,
    existing_link_exposures: Option<&BTreeMap<String, i64>>,
) -> Result<InstitutionCompilePreview, CoreError> {
    let mut dag = raw_dag.clone();
    dag.canonicalize();
    let agg = aggregate_axes_from_data(data, axes)?;
    let canonical_version_id = canonical_institution_hash(domain, axes, &dag);

    let lut_i = |k: &str, json_ptr: &str, fb: i64| -> i64 {
        luts.and_then(|l| l.rule_at(&format!("/society_inst/{k}")))
            .and_then(serde_json::Value::as_i64)
            .unwrap_or_else(|| data.i64_at(json_ptr, fb))
    };
    let m_floor = lut_i("m_floor_bp", "/society/institutional_engineering/reliability_rules/m_floor_bp", 6_800);
    let m_ceil = lut_i("m_ceil_bp", "/society/institutional_engineering/reliability_rules/m_ceil_bp", 9_900);
    let def_half = lut_i("default_half_saturation_exposure", "/society/institutional_engineering/reliability_rules/default_half_saturation_exposure", 900);
    let base_q = lut_i("baseline_method_quality_bp", "/society/institutional_engineering/reliability_rules/baseline_method_quality_bp", 7_600);

    // Observable administrative & literacy adequacy purely from `SeatObservation` (zero hidden truth!)
    let mut total_pop = 0i128;
    let mut lit_pop = 0i128;
    for pl in obs.planets.values() {
        total_pop += i128::from(pl.strata.total().max(0));
        lit_pop += i128::from((pl.strata.literate + pl.strata.skilled + pl.strata.researcher).max(0));
    }
    let lit_bp = if total_pop > 0 {
        ((lit_pop * BP_SCALE) / total_pop).clamp(1_000, BP_SCALE) as i64
    } else {
        3_500
    };
    let staff_adequacy_bp = (7_200 + lit_bp / 4).clamp(6_800, 9_800);
    let total_channels = i64::from(obs.channel_rules.crown) + i64::from(obs.council_charter.minister_seats.len() as u8);
    let admin_cap_bp = (7_800 + total_channels * 350).clamp(7_500, 9_800);

    let req_links = data
        .section(&format!("/society/institutional_engineering/domains/{}/required_links", domain.key()))
        .and_then(serde_json::Value::as_array)
        .cloned()
        .unwrap_or_default();
    let methods_obj = data
        .section("/society/institutional_engineering/methods")
        .and_then(serde_json::Value::as_object);

    let mut links: Vec<DomainFlowLinkView> = Vec::with_capacity(req_links.len());
    let mut lua_links: Vec<serde_json::Value> = Vec::with_capacity(req_links.len());
    let mut series_acc: i128 = BP_SCALE;
    let mut worst_rel: u16 = 10_001;
    let mut worst_idx: Option<usize> = None;

    for (idx, lk) in req_links.iter().enumerate() {
        let link_id = lk.get("link_id").and_then(serde_json::Value::as_str).unwrap_or("").to_string();
        let label_zh = lk.get("label_zh").and_then(serde_json::Value::as_str).unwrap_or("").to_string();
        let actor_from_zh = lk.get("actor_from_zh").and_then(serde_json::Value::as_str).unwrap_or("").to_string();
        let actor_to_zh = lk.get("actor_to_zh").and_then(serde_json::Value::as_str).unwrap_or("").to_string();
        let flow_label_zh = lk.get("flow_label_zh").and_then(serde_json::Value::as_str).unwrap_or("").to_string();
        let req_method = lk.get("required_method_id").and_then(serde_json::Value::as_str).unwrap_or("").to_string();
        let half_sat = lk.get("half_saturation_exposure").and_then(serde_json::Value::as_i64).unwrap_or(def_half);
        let failure_mode_id = lk.get("failure_mode_id").and_then(serde_json::Value::as_str).unwrap_or("").to_string();
        let failure_label_zh = lk.get("failure_label_zh").and_then(serde_json::Value::as_str).unwrap_or("").to_string();
        let req_method_label_zh = methods_obj
            .and_then(|m| m.get(&req_method))
            .and_then(|v| v.get("short_zh").or_else(|| v.get("label_zh")))
            .and_then(serde_json::Value::as_str)
            .unwrap_or(&req_method)
            .to_string();

        let method_mounted = dag.has_method(&req_method);
        let method_unlocked = unlocked_methods.contains_key(&req_method);
        let method_q_bp = if method_mounted {
            i64::from(unlocked_methods.get(&req_method).copied().unwrap_or(base_q as u16))
        } else {
            // Missing required method leaves raw ad-hoc informal execution (`4800 bp`)!
            4_800
        };
        let exp = existing_link_exposures
            .and_then(|m| m.get(&link_id).copied())
            .unwrap_or(0);
        let maturity_bp = compute_link_maturity_bp(exp, half_sat, m_floor, m_ceil);
        let cap_bp = method_q_bp.min(staff_adequacy_bp).min(admin_cap_bp).clamp(1_500, 10_000) as u16;
        let rel_bp = div_trunc_zero(i128::from(maturity_bp) * i128::from(cap_bp), BP_SCALE).clamp(0, BP_SCALE) as u16;

        series_acc = div_trunc_zero(series_acc * i128::from(rel_bp), BP_SCALE);
        if rel_bp < worst_rel {
            worst_rel = rel_bp;
            worst_idx = Some(idx);
        }

        let bottleneck_zh = if !method_mounted {
            format!("缺【{req_method_label_zh}】→ {failure_label_zh}")
        } else {
            format!("{label_zh}（执行可靠度 {}%）", rel_bp / 100)
        };
        lua_links.push(json!({
            "link_id": link_id,
            "label_zh": label_zh,
            "reliability_bp": rel_bp,
            "method_missing": !method_mounted,
            "bottleneck_zh": bottleneck_zh,
        }));
        links.push(DomainFlowLinkView {
            link_id,
            label_zh,
            actor_from_zh,
            actor_to_zh,
            flow_label_zh,
            required_method_id: req_method,
            required_method_label_zh: req_method_label_zh,
            method_mounted,
            method_unlocked,
            maturity_bp,
            capability_bp: cap_bp,
            reliability_bp: rel_bp,
            is_bottleneck: false,
            failure_mode_id,
            failure_label_zh,
        });
    }

    if let Some(wi) = worst_idx {
        links[wi].is_bottleneck = true;
    }

    let mut method_upkeep_cr = 0i64;
    for nid in &dag.nodes {
        method_upkeep_cr += methods_obj
            .and_then(|m| m.get(nid))
            .and_then(|v| v.get("monthly_upkeep_cr"))
            .and_then(serde_json::Value::as_i64)
            .unwrap_or(5);
    }
    let estimated_monthly_cost_cr = (8 + agg.cost_bp / 280 + method_upkeep_cr).max(5);
    let audit_gap_bp = if dag.has_method("cross_audit") {
        (agg.audit_need_bp - 5_500).max(0)
    } else {
        agg.audit_need_bp
    };

    let lua_out = eval_data_lua_policy(
        data,
        "society/studies_and_institutions.lua",
        "evaluate_institution_preview",
        &json!({
            "domain": domain.key(),
            "link_previews": lua_links,
            "has_unbounded_liability": agg.has_unbounded_liability,
            "audit_gap_bp": audit_gap_bp,
        }),
    )?;

    let series_reliability_bp = series_acc.clamp(0, BP_SCALE) as u16;
    let theo_center = (agg.curiosity_pull_bp + agg.autonomy_bp + agg.screening_bp) / 4;
    let low_bp = (theo_center - 900).clamp(-3_500, 5_000) as i32;
    let high_bp = (theo_center + 1_100).clamp(-2_500, 6_500) as i32;

    Ok(InstitutionCompilePreview {
        ok: lua_out["ok"].as_bool().unwrap_or(true),
        canonical_version_id,
        domain: domain.key().to_string(),
        has_unbounded_liability: agg.has_unbounded_liability,
        estimated_monthly_cost_cr,
        theoretical_potential_low_bp: low_bp,
        theoretical_potential_high_bp: high_bp,
        series_reliability_bp,
        bottleneck_link_id: lua_out["bottleneck_link_id"].as_str().unwrap_or("").to_string(),
        bottleneck_reason_zh: lua_out["bottleneck_reason_zh"].as_str().unwrap_or("").to_string(),
        links,
        card: DiagnosticCard {
            headline_zh: lua_out["headline_zh"].as_str().unwrap_or("").to_string(),
            green_zh: lua_out["green_zh"].as_str().unwrap_or("").to_string(),
            red_zh: lua_out["red_zh"].as_str().unwrap_or("").to_string(),
            amber_zh: lua_out["amber_zh"].as_str().unwrap_or("").to_string(),
            white_zh: lua_out["white_zh"].as_str().unwrap_or("").to_string(),
            evidence_grade: "public_structural_preview".to_string(),
            actions: Vec::new(),
        },
    })
}

// ============================= 3. Authoritative Command Handlers =============================

pub fn apply_set_cultural_vision(
    world: &mut WorldV2,
    polity_id: &str,
    target_profile: BTreeMap<String, u16>,
) -> Result<String, CoreError> {
    let ps = world
        .society
        .polities
        .get_mut(polity_id)
        .ok_or_else(|| CoreError::InvalidAction("政权社会状态未初始化".into()))?;
    ps.cultural_vision_bp.clear();
    for (k, v) in target_profile {
        let ck = k.trim().to_ascii_lowercase();
        if !ck.is_empty() {
            ps.cultural_vision_bp.insert(ck, v.min(10_000));
        }
    }
    Ok("已更新文明主体愿景档案。".to_string())
}

pub fn apply_save_institution_blueprint(
    world: &mut WorldV2,
    polity_id: &str,
    domain: InstitutionDomain,
    name_zh: String,
    axes: TypedInstitutionAxes9,
    mut method_dag: MethodDag,
    _idempotency_key: String,
) -> Result<String, CoreError> {
    method_dag.canonicalize();
    let data = world.data_arc();
    // Validate axes against Layer-1 JSON & verify mounted methods exist in catalog
    let _agg = aggregate_axes_from_data(&data, &axes)?;
    let methods_obj = data
        .section("/society/institutional_engineering/methods")
        .and_then(serde_json::Value::as_object);
    for m_id in &method_dag.nodes {
        if methods_obj.is_none_or(|o| !o.contains_key(m_id)) {
            return Err(CoreError::InvalidAction(format!("未知组织方法 {m_id}")));
        }
    }

    let unlocked = world
        .society
        .polities
        .get(polity_id)
        .map(|ps| ps.research_plan.unlocked_methods.clone())
        .unwrap_or_default();
    for m_id in &method_dag.nodes {
        if !unlocked.contains_key(m_id) {
            return Err(CoreError::InvalidAction(format!(
                "组织方法【{m_id}】尚未在社会科研院解锁，请先投入对应学科研究解锁后再挂载。"
            )));
        }
    }

    let version_id = canonical_institution_hash(domain, &axes, &method_dag);
    let clean_name = if name_zh.trim().is_empty() {
        format!("{}方案", domain.label_zh())
    } else {
        name_zh.trim().chars().take(48).collect()
    };
    let month = world.clock.month_index();

    let ps = world
        .society
        .polities
        .get_mut(polity_id)
        .ok_or_else(|| CoreError::InvalidAction("政权社会状态未初始化".into()))?;
    let is_existing = ps.institution_blueprints.contains_key(&version_id);
    if !is_existing {
        ps.institution_blueprints.insert(
            version_id.clone(),
            InstitutionVersion {
                version_id: version_id.clone(),
                domain,
                name_zh: clean_name.clone(),
                axes,
                method_dag,
                created_month: month,
            },
        );
    } else if let Some(existing) = ps.institution_blueprints.get_mut(&version_id) {
        // Renaming label is allowed, while canonical hash & link maturity identity remain unchanged!
        existing.name_zh = clean_name.clone();
    }

    Ok(format!(
        "已保存制度蓝图【{clean_name}】（{} · 规范版本 {}）。",
        domain.label_zh(),
        version_id
    ))
}

pub fn apply_start_institution_pilot(
    world: &mut WorldV2,
    polity_id: &str,
    blueprint_version_id: &str,
    planet_id: &str,
    months: u8,
    authorized_exposure_cap_cr: i64,
    idempotency_key: String,
) -> Result<String, CoreError> {
    if !idempotency_key.is_empty()
        && world
            .society
            .polities
            .get(polity_id)
            .is_some_and(|ps| ps.seen_idempotency_keys.contains(&idempotency_key))
    {
        return Ok("该试点请求已处理（幂等重放跳过）。".to_string());
    }

    let data = world.data_arc();
    let min_m = data.i64_at("/society/institutional_engineering/reliability_rules/pilot_min_months", 6) as u8;
    let max_m = data.i64_at("/society/institutional_engineering/reliability_rules/pilot_max_months", 60) as u8;
    if months < min_m || months > max_m {
        return Err(CoreError::InvalidAction(format!(
            "试点周期须在 {min_m}–{max_m} 个月之间。"
        )));
    }
    if authorized_exposure_cap_cr < 30 {
        return Err(CoreError::InvalidAction(
            "试点授权敞口上限不得低于 30 Cr。".into(),
        ));
    }
    let pl_ok = world.galaxy.planets.get(planet_id).is_some_and(|pl| {
        pl.stage == ColonizationStage::Operational && pl.owner_polity.as_deref() == Some(polity_id)
    });
    if !pl_ok {
        return Err(CoreError::InvalidAction("所选试点行星非本国在营领土。".into()));
    }

    let (bp, unlocked) = {
        let ps = world
            .society
            .polities
            .get(polity_id)
            .ok_or_else(|| CoreError::InvalidAction("政权社会状态未初始化".into()))?;
        let bp = ps
            .institution_blueprints
            .get(blueprint_version_id)
            .cloned()
            .ok_or_else(|| CoreError::InvalidAction("找不到指定制度蓝图版本。".into()))?;
        (bp, ps.research_plan.unlocked_methods.clone())
    };

    let obs = crate::v2::society::academy::build_seat_observation(world, polity_id);
    let existing_exp = world
        .society
        .polities
        .get(polity_id)
        .and_then(|ps| ps.version_link_exposures.get(&bp.version_id).cloned());
    let preview = compile_institution_from_obs(
        &data,
        world.try_luts(),
        &obs,
        bp.domain,
        &bp.axes,
        &bp.method_dag,
        &unlocked,
        existing_exp.as_ref(),
    )?;

    // Hard B6 Gate: unbounded joint liability contracts CANNOT enter capped pilots!
    if preview.has_unbounded_liability {
        return Err(CoreError::InvalidAction(
            "【试点安全熔断】连带问责机制的最大财政敞口无法封顶，禁止进入限额试点；请改用个人担责或有限责任。".into(),
        ));
    }

    let est_commitment_cr = (preview.estimated_monthly_cost_cr * i64::from(months)).max(20);
    if est_commitment_cr > authorized_exposure_cap_cr {
        return Err(CoreError::InvalidAction(format!(
            "【敞口预扣校验】预计全期试点承诺支出约 {est_commitment_cr} Cr，超出授权敞口上限 {authorized_exposure_cap_cr} Cr，请提高敞口上限或缩短试点月数。"
        )));
    }

    let pol_acc = AccountId::Polity(polity_id.to_string());
    let escrow_need = Milli::from_int(authorized_exposure_cap_cr);
    if world.ledger.balance(&pol_acc) < escrow_need {
        return Err(CoreError::InvalidAction(format!(
            "国库余额不足以预留试点敞口上限 {authorized_exposure_cap_cr} Cr。"
        )));
    }
    // Pre-commit upfront reservation via real SFC transfer (`Polity -> Households` initial pilot setup / reserve)
    let upfront_setup = Milli::from_int((authorized_exposure_cap_cr / 4).max(10));
    world.ledger.transfer(
        pol_acc,
        AccountId::Households(polity_id.to_string()),
        upfront_setup,
        "society_institution_pilot_setup",
        None,
    )?;

    let runtime_id = world.society.alloc_id("inst_pilot");
    let start_day = world.clock.day;
    let end_day = start_day + u64::from(months) * DAYS_PER_MONTH_V2;
    let links: Vec<LinkMaturityState> = preview
        .links
        .iter()
        .map(|l| LinkMaturityState {
            link_id: l.link_id.clone(),
            label_zh: l.label_zh.clone(),
            required_method_id: l.required_method_id.clone(),
            method_mounted: l.method_mounted,
            exposure_accumulated: existing_exp.as_ref().and_then(|m| m.get(&l.link_id).copied()).unwrap_or(0),
            verified_batches: 0,
            maturity_bp: l.maturity_bp,
            capability_bp: l.capability_bp,
            reliability_bp: l.reliability_bp,
            active_failure_zh: None,
        })
        .collect();

    let rec = InstitutionRuntimeRecord {
        runtime_id: runtime_id.clone(),
        version_id: bp.version_id.clone(),
        domain: bp.domain,
        lifecycle: InstitutionLifecycle::Piloting,
        scope: PolicyScope::Planet { planet_id: planet_id.to_string() },
        started_day: start_day,
        completes_day: end_day,
        months_total: months,
        rules_rev: world.rules_cfg.lua_revision as u32,
        authorized_exposure_cap_cr,
        realized_loss_cr: upfront_setup.raw() / 1_000,
        unsettled_max_liability_cr: est_commitment_cr.saturating_sub(upfront_setup.raw() / 1_000),
        escrowed_budget_mcr: escrow_need.raw(),
        spent_budget_mcr: upfront_setup.raw(),
        links,
        series_reliability_bp: preview.series_reliability_bp,
        bottleneck_link_id: preview.bottleneck_link_id,
        bottleneck_reason_zh: preview.bottleneck_reason_zh,
        last_failure_diagnosis_zh: None,
        rollout_total_days: 0,
        rollout_days_left: 0,
        rollout_planets_done: 1,
        rollout_planets_total: 1,
    };

    if let Some(ps) = world.society.polities.get_mut(polity_id) {
        if !idempotency_key.is_empty() {
            ps.seen_idempotency_keys.insert(idempotency_key);
        }
        ps.institution_runtimes.insert(runtime_id.clone(), rec);
    }
    world.society.schedule_expiry(end_day, format!("inst_pilot:{polity_id}:{runtime_id}"));
    Ok(format!(
        "已在选定行星启动制度试点【{}】（周期 {} 个月，敞口封顶 {} Cr，串联初始可靠度 {}%）。",
        bp.name_zh,
        months,
        authorized_exposure_cap_cr,
        preview.series_reliability_bp / 100
    ))
}

pub fn apply_cancel_institution_pilot(
    world: &mut WorldV2,
    polity_id: &str,
    pilot_id: &str,
) -> Result<String, CoreError> {
    let end_day = {
        let ps = world
            .society
            .polities
            .get_mut(polity_id)
            .ok_or_else(|| CoreError::InvalidAction("政权社会状态未初始化".into()))?;
        let Some(rec) = ps.institution_runtimes.get_mut(pilot_id) else {
            return Err(CoreError::InvalidAction("找不到指定制度试点记录。".into()));
        };
        if rec.lifecycle != InstitutionLifecycle::Piloting {
            return Err(CoreError::InvalidAction("该制度记录当前不在试点状态。".into()));
        }
        rec.lifecycle = InstitutionLifecycle::Retired;
        rec.unsettled_max_liability_cr = 0;
        rec.completes_day
    };
    world
        .society
        .remove_expiry(end_day, &format!("inst_pilot:{polity_id}:{pilot_id}"));
    Ok("已提前终止该项制度试点并释放剩余敞口额度。".to_string())
}

pub fn apply_submit_institution_for_enactment(
    world: &mut WorldV2,
    polity_id: &str,
    blueprint_version_id: &str,
    scope: PolicyScope,
    rules_rev: u32,
    idempotency_key: String,
) -> Result<String, CoreError> {
    if !idempotency_key.is_empty()
        && world
            .society
            .polities
            .get(polity_id)
            .is_some_and(|ps| ps.seen_idempotency_keys.contains(&idempotency_key))
    {
        return Ok("该颁布请求已处理（幂等重放跳过）。".to_string());
    }
    if rules_rev != 0 && u64::from(rules_rev) != world.rules_cfg.lua_revision {
        return Err(CoreError::InvalidAction(format!(
            "规则版本已热更新（请求 r{rules_rev} vs 当前 r{}），请刷新预览后重新提交颁布。",
            world.rules_cfg.lua_revision
        )));
    }

    let data = world.data_arc();
    let (bp, unlocked) = {
        let ps = world
            .society
            .polities
            .get(polity_id)
            .ok_or_else(|| CoreError::InvalidAction("政权社会状态未初始化".into()))?;
        let bp = ps
            .institution_blueprints
            .get(blueprint_version_id)
            .cloned()
            .ok_or_else(|| CoreError::InvalidAction("找不到指定制度蓝图版本。".into()))?;
        (bp, ps.research_plan.unlocked_methods.clone())
    };

    let obs = crate::v2::society::academy::build_seat_observation(world, polity_id);
    let existing_exp = world
        .society
        .polities
        .get(polity_id)
        .and_then(|ps| ps.version_link_exposures.get(&bp.version_id).cloned());
    let preview = compile_institution_from_obs(
        &data,
        world.try_luts(),
        &obs,
        bp.domain,
        &bp.axes,
        &bp.method_dag,
        &unlocked,
        existing_exp.as_ref(),
    )?;

    let runtime_id = world.society.alloc_id("inst_law");
    let links: Vec<LinkMaturityState> = preview
        .links
        .iter()
        .map(|l| LinkMaturityState {
            link_id: l.link_id.clone(),
            label_zh: l.label_zh.clone(),
            required_method_id: l.required_method_id.clone(),
            method_mounted: l.method_mounted,
            exposure_accumulated: existing_exp.as_ref().and_then(|m| m.get(&l.link_id).copied()).unwrap_or(0),
            verified_batches: 0,
            maturity_bp: l.maturity_bp,
            capability_bp: l.capability_bp,
            reliability_bp: l.reliability_bp,
            active_failure_zh: None,
        })
        .collect();

    let cap_sys = world
        .polities
        .get(polity_id)
        .map(|p| p.capital_system_id.clone())
        .unwrap_or_default();
    let scoped_planet_sys: Vec<String> = match &scope {
        PolicyScope::Planet { planet_id } => world
            .galaxy
            .planets
            .get(planet_id)
            .map(|p| vec![p.system_id.clone()])
            .unwrap_or_default(),
        PolicyScope::CapitalCore => vec![cap_sys.clone()],
        PolicyScope::PeripheryFiefs => world
            .galaxy
            .planets
            .values()
            .filter(|p| {
                p.stage == ColonizationStage::Operational
                    && p.owner_polity.as_deref() == Some(polity_id)
                    && p.system_id != cap_sys
            })
            .map(|p| p.system_id.clone())
            .collect(),
        PolicyScope::EmpireWide => world
            .galaxy
            .planets
            .values()
            .filter(|p| {
                p.stage == ColonizationStage::Operational
                    && p.owner_polity.as_deref() == Some(polity_id)
            })
            .map(|p| p.system_id.clone())
            .collect(),
    };
    let planets_total = (scoped_planet_sys.len() as u32).max(1);
    let max_comm_days: u32 = scoped_planet_sys
        .iter()
        .map(|sid| {
            if !cap_sys.is_empty() && sid != &cap_sys {
                crate::v2::spacetime::comm_link_between(world, polity_id, &cap_sys, sid).days
            } else {
                0
            }
        })
        .max()
        .unwrap_or(0);
    let base_rollout = data
        .u32_at(
            "/world/timed_operations/institution_rollout/base_days",
            18,
        )
        .max(5);
    let per_planet_rollout = data
        .u32_at(
            "/world/timed_operations/institution_rollout/per_planet_days",
            10,
        )
        .max(2);
    let rollout_total_days = base_rollout
        .saturating_add(max_comm_days)
        .saturating_add(planets_total.saturating_sub(1).saturating_mul(per_planet_rollout))
        .clamp(6, 240);

    let rec = InstitutionRuntimeRecord {
        runtime_id: runtime_id.clone(),
        version_id: bp.version_id.clone(),
        domain: bp.domain,
        lifecycle: InstitutionLifecycle::Enacted,
        scope,
        started_day: world.clock.day,
        completes_day: world.clock.day + u64::from(rollout_total_days),
        months_total: 0,
        rules_rev: world.rules_cfg.lua_revision as u32,
        authorized_exposure_cap_cr: 0,
        realized_loss_cr: 0,
        unsettled_max_liability_cr: 0,
        escrowed_budget_mcr: 0,
        spent_budget_mcr: 0,
        links,
        series_reliability_bp: preview.series_reliability_bp,
        bottleneck_link_id: preview.bottleneck_link_id,
        bottleneck_reason_zh: preview.bottleneck_reason_zh,
        last_failure_diagnosis_zh: None,
        rollout_total_days,
        rollout_days_left: rollout_total_days,
        rollout_planets_done: 1.min(planets_total),
        rollout_planets_total: planets_total,
    };

    if let Some(ps) = world.society.polities.get_mut(polity_id) {
        if !idempotency_key.is_empty() {
            ps.seen_idempotency_keys.insert(idempotency_key);
        }
        // Retire previous enacted institution in the same domain cleanly (sole executor per domain!)
        for old in ps.institution_runtimes.values_mut() {
            if old.domain == bp.domain && old.lifecycle == InstitutionLifecycle::Enacted {
                old.lifecycle = InstitutionLifecycle::Retired;
                old.rollout_days_left = 0;
            }
        }
        ps.enacted_by_domain.insert(bp.domain, runtime_id.clone());
        ps.institution_runtimes.insert(runtime_id, rec);
    }

    match bp.domain {
        InstitutionDomain::ResearchAndTalent => world.society.migration_flags.research_and_talent_v2 = true,
        InstitutionDomain::ResourceConsortium => world.society.migration_flags.resource_consortium_v2 = true,
        InstitutionDomain::CorporateGovernance => world.society.migration_flags.corporate_governance_v2 = true,
        InstitutionDomain::MilitaryOrganization => world.society.migration_flags.military_organization_v2 = true,
        InstitutionDomain::FiscalAndAdministration => world.society.migration_flags.fiscal_administration_v2 = true,
    }
    if world
        .society
        .polities
        .get(polity_id)
        .is_some_and(|ps| ps.enacted_by_domain.len() >= 2)
    {
        world.society.migration_flags.ascension_label_free_v2 = true;
    }

    Ok(format!(
        "已下诏推行制度【{}】（{} · 覆盖 {} 颗在营星 · 预计推行 {} 日，串联初始可靠度 {}%，推行期间可随时中止撤回）。",
        bp.name_zh,
        bp.domain.label_zh(),
        planets_total,
        rollout_total_days,
        preview.series_reliability_bp / 100
    ))
}

/// Pure-Rust daily tick advancing active interstellar institution rollouts (`DailyLuaCalls == 0`).
pub fn step_institution_rollouts_day(world: &mut WorldV2) -> Vec<String> {
    let mut notes = Vec::new();
    let player_pid = world.player_polity_id.clone();
    for (pid, ps) in &mut world.society.polities {
        for rt in ps.institution_runtimes.values_mut() {
            if rt.lifecycle == InstitutionLifecycle::Enacted && rt.rollout_days_left > 0 {
                rt.rollout_days_left = rt.rollout_days_left.saturating_sub(1);
                let total_d = rt.rollout_total_days.max(1);
                let done_d = total_d.saturating_sub(rt.rollout_days_left);
                let total_p = rt.rollout_planets_total.max(1);
                rt.rollout_planets_done = if rt.rollout_days_left == 0 {
                    total_p
                } else {
                    ((u64::from(done_d) * u64::from(total_p)) / u64::from(total_d))
                        .clamp(1, u64::from(total_p)) as u32
                };
                if rt.rollout_days_left == 0 && pid == &player_pid {
                    let bp_name = ps
                        .institution_blueprints
                        .get(&rt.version_id)
                        .map(|b| b.name_zh.as_str())
                        .unwrap_or("制度方案");
                    notes.push(format!(
                        "[LORD_ONLY] 📜 制度【{bp_name}】已完成全境 {} 颗星球的行政推行与对接！",
                        total_p
                    ));
                }
            }
        }
    }
    notes
}

pub fn apply_cancel_institution_rollout(
    world: &mut WorldV2,
    polity_id: &str,
    runtime_id: &str,
) -> Result<String, CoreError> {
    let ps = world
        .society
        .polities
        .get_mut(polity_id)
        .ok_or_else(|| CoreError::InvalidAction("政权社会状态未初始化".into()))?;
    let Some(rec) = ps.institution_runtimes.get_mut(runtime_id) else {
        return Err(CoreError::InvalidAction("找不到指定制度推行记录。".into()));
    };
    if rec.lifecycle != InstitutionLifecycle::Enacted || rec.rollout_days_left == 0 {
        return Err(CoreError::InvalidAction(
            "该制度已全面落地或未处于推行阶段，无法撤回推行（可使用废止指令）。".into(),
        ));
    }
    let dom = rec.domain;
    let done = rec.rollout_planets_done;
    let total = rec.rollout_planets_total.max(1);
    rec.lifecycle = InstitutionLifecycle::Retired;
    rec.rollout_days_left = 0;
    if ps.enacted_by_domain.get(&dom).map(String::as_str) == Some(runtime_id) {
        ps.enacted_by_domain.remove(&dom);
    }
    Ok(format!(
        "已紧急中止该制度的跨星推行（原已对接 {done}/{total} 星），全境恢复原制度运行。"
    ))
}

pub fn apply_retire_institution(
    world: &mut WorldV2,
    polity_id: &str,
    institution_id: &str,
) -> Result<String, CoreError> {
    let ps = world
        .society
        .polities
        .get_mut(polity_id)
        .ok_or_else(|| CoreError::InvalidAction("政权社会状态未初始化".into()))?;
    let Some(rec) = ps.institution_runtimes.get_mut(institution_id) else {
        return Err(CoreError::InvalidAction("找不到指定制度记录。".into()));
    };
    let dom = rec.domain;
    rec.lifecycle = InstitutionLifecycle::Retired;
    if ps.enacted_by_domain.get(&dom).map(String::as_str) == Some(institution_id) {
        ps.enacted_by_domain.remove(&dom);
    }
    Ok("已正式废止该项制度方案。".to_string())
}

// ============================= 4. Vertical Slice #1: ResearchAndTalent 7-Stage Monthly Settlement =============================

#[derive(Debug, Clone, Copy)]
struct BakedInstRules {
    m_floor_bp: i64,
    m_ceil_bp: i64,
    max_exp_per_mo: i64,
    base_q: i64,
    min_eff: i64,
    max_eff: i64,
    ore_eq_bp_per_k: i64,
    max_batch_eq_bp: i64,
    max_firm_eq_bp: u32,
    hop_cost_bp: i64,
    freight_mcr_per_k_hop: i64,
    max_freight_mcr: i64,
    min_deliv: i64,
    max_deliv: i64,
}

thread_local! {
    static BAKED_INST_RULES_CACHE: RefCell<(String, u64, Option<BakedInstRules>)> =
        const { RefCell::new((String::new(), 0, None)) };
}

impl BakedInstRules {
    fn from_world(world: &WorldV2) -> Self {
        let bh = &world.data().bundle_hash;
        let ep = world.script_epoch;
        if let Some(hit) = BAKED_INST_RULES_CACHE.with(|c| {
            let b = c.borrow();
            if b.0 == *bh && b.1 == ep {
                b.2
            } else {
                None
            }
        }) {
            return hit;
        }
        let data = world.data();
        let lut_i = |lut_ptr: &str, json_ptr: &str, fb: i64| -> i64 {
            world
                .try_luts()
                .and_then(|l| l.rule_at(lut_ptr))
                .and_then(serde_json::Value::as_i64)
                .unwrap_or_else(|| data.i64_at(json_ptr, fb))
        };
        let min_deliv = lut_i(
            "/society_inst/min_delivery_milli_per_fief",
            "/society/institutional_engineering/consortium_rules/min_delivery_milli_per_fief",
            1_000,
        )
        .max(100);
        let built = Self {
            m_floor_bp: lut_i("/society_inst/m_floor_bp", "/society/institutional_engineering/reliability_rules/m_floor_bp", 6_800),
            m_ceil_bp: lut_i("/society_inst/m_ceil_bp", "/society/institutional_engineering/reliability_rules/m_ceil_bp", 9_900),
            max_exp_per_mo: lut_i("/society_inst/max_monthly_exposure_per_counterparty", "/society/institutional_engineering/reliability_rules/max_monthly_exposure_per_counterparty", 240),
            base_q: lut_i("/society_inst/baseline_method_quality_bp", "/society/institutional_engineering/reliability_rules/baseline_method_quality_bp", 7_600),
            min_eff: lut_i("/society_inst/research_talent_min_eff_bp", "/society/institutional_engineering/reliability_rules/research_talent_min_eff_bp", 7_000),
            max_eff: lut_i("/society_inst/research_talent_max_eff_bp", "/society/institutional_engineering/reliability_rules/research_talent_max_eff_bp", 15_500),
            ore_eq_bp_per_k: lut_i("/society_inst/ore_unit_equity_bp_per_1000_milli", "/society/institutional_engineering/consortium_rules/ore_unit_equity_bp_per_1000_milli", 25).max(5),
            max_batch_eq_bp: lut_i("/society_inst/max_single_batch_equity_bp", "/society/institutional_engineering/consortium_rules/max_single_batch_equity_bp", 250).max(20),
            max_firm_eq_bp: lut_i("/society_inst/max_total_consortium_equity_bp_per_firm", "/society/institutional_engineering/consortium_rules/max_total_consortium_equity_bp_per_firm", 3_500).clamp(500, 5_000) as u32,
            hop_cost_bp: lut_i("/society_inst/freight_hop_cost_bp_per_hop", "/society/institutional_engineering/consortium_rules/freight_hop_cost_bp_per_hop", 650).max(100),
            freight_mcr_per_k_hop: lut_i("/society_inst/freight_mcr_per_1000_milli_per_hop", "/society/institutional_engineering/consortium_rules/freight_mcr_per_1000_milli_per_hop", 180).max(0),
            max_freight_mcr: lut_i("/society_inst/max_freight_mcr_per_batch", "/society/institutional_engineering/consortium_rules/max_freight_mcr_per_batch", 6_000).max(0),
            min_deliv,
            max_deliv: lut_i("/society_inst/max_delivery_milli_per_fief", "/society/institutional_engineering/consortium_rules/max_delivery_milli_per_fief", 12_000).max(min_deliv),
        };
        BAKED_INST_RULES_CACHE.with(|c| {
            *c.borrow_mut() = (bh.clone(), ep, Some(built));
        });
        built
    }
}

/// Authoritative 7-stage monthly execution of `ResearchAndTalent` institutions across all polities:
/// `[1] PublicSnapshot -> [2] CandidateActions -> [3] PrivateBatchSample(SocialTruthHost ONLY)
///  -> [4] Atomic Occupation Transfer -> [5] DomainCommit (Realized MegaCorp Hiring Efficiency + SFC Wage)
///  -> [6] ObservableRecords -> [7] Per-Link Maturity & Series Reliability Update`.
/// Pure-integer Rust + `BakedLutBank` (`< 0.10ms/month`, ZERO daily Lua calls, ZERO hardcoded labels!).
pub fn settle_research_and_talent_domain_month(world: &mut WorldV2) -> Result<Vec<String>, CoreError> {
    let mut notes = Vec::new();
    let data = world.data_arc();
    let rules = BakedInstRules::from_world(world);
    let m_floor = rules.m_floor_bp;
    let m_ceil = rules.m_ceil_bp;
    let max_exp_per_mo = rules.max_exp_per_mo;
    let base_q = rules.base_q;
    let min_eff = rules.min_eff;
    let max_eff = rules.max_eff;

    // Collect polities that have an enacted or piloting ResearchAndTalent institution
    let mut active_polities: Vec<(PolityId, String, InstitutionVersion, bool)> = Vec::new();
    for (pid, ps) in &world.society.polities {
        if crate::v2::wild_factions::is_non_civilized_polity(pid) {
            continue;
        }
        if let Some(rt_id) = ps.enacted_by_domain.get(&InstitutionDomain::ResearchAndTalent) {
            if let Some(rt) = ps.institution_runtimes.get(rt_id) {
                if rt.lifecycle == InstitutionLifecycle::Enacted {
                    if let Some(bp) = ps.institution_blueprints.get(&rt.version_id) {
                        active_polities.push((pid.clone(), rt_id.clone(), bp.clone(), false));
                        continue;
                    }
                }
            }
        }
        // Otherwise check if there is an active pilot for ResearchAndTalent
        if let Some((rt_id, rt)) = ps.institution_runtimes.iter().find(|(_, r)| {
            r.domain == InstitutionDomain::ResearchAndTalent
                && r.lifecycle == InstitutionLifecycle::Piloting
        }) {
            if let Some(bp) = ps.institution_blueprints.get(&rt.version_id) {
                active_polities.push((pid.clone(), rt_id.clone(), bp.clone(), true));
            }
        }
    }

    if active_polities.is_empty() {
        return Ok(notes);
    }
    let bparams = BakedBehaviorParams::from_world(world);
    let cparams = BakedCohortParams::from_world(world);

    for (pid, rt_id, bp, is_pilot) in active_polities {
        let Ok(agg) = aggregate_axes_from_data(&data, &bp.axes) else {
            continue;
        };
        let Some(cap_pl) = world.polities.get(&pid).map(|p| p.capital_planet_id.clone()) else {
            continue;
        };
        let target_planet = match world
            .society
            .polities
            .get(&pid)
            .and_then(|ps| ps.institution_runtimes.get(&rt_id))
            .map(|r| r.scope.clone())
        {
            Some(PolicyScope::Planet { planet_id }) => planet_id,
            _ => cap_pl.clone(),
        };

        // Step 1–2: Public snapshot & candidate actions (zero hidden truth yet)
        let food_milli = crate::v2::society::strata::planet_real_resource_stock_milli(
            world,
            &pid,
            &target_planet,
            "food",
        );
        let food_shortage = food_milli < 3_000;
        let has_blind_screen = bp.method_dag.has_method("blind_merit_screen");
        let has_peer_review = bp.method_dag.has_method("peer_review_autonomy");
        let has_honor_cite = bp.method_dag.has_method("honor_citation");
        let has_cross_audit = bp.method_dag.has_method("cross_audit");

        let unlocked = world
            .society
            .polities
            .get(&pid)
            .map(|ps| ps.research_plan.unlocked_methods.clone())
            .unwrap_or_default();
        let screen_q = if has_blind_screen {
            i64::from(unlocked.get("blind_merit_screen").copied().unwrap_or(base_q as u16))
        } else {
            4_800
        };
        let peer_q = if has_peer_review {
            i64::from(unlocked.get("peer_review_autonomy").copied().unwrap_or(base_q as u16))
        } else {
            4_800
        };
        let audit_q = if has_cross_audit {
            i64::from(unlocked.get("cross_audit").copied().unwrap_or(base_q as u16))
        } else {
            4_800
        };

        // Candidate actions for eligible Literate/Skilled young adults: JoinAcademy vs StayCivilian (zero heap alloc!)
        let join_traits: [i32; HIDDEN_TRAIT_COUNT] = [
            -400,
            (-agg.autonomy_bp / 2).clamp(-6_000, 6_000) as i32,
            (agg.screening_bp / 2).clamp(-6_000, 6_000) as i32,
            (if has_honor_cite { 2_400 } else { 800 } + agg.curiosity_pull_bp / 4).clamp(-6_000, 6_000) as i32,
            (agg.curiosity_pull_bp + if has_peer_review { 1_800 } else { 0 }).clamp(-6_000, 6_000) as i32,
            (agg.autonomy_bp / 3).clamp(-6_000, 6_000) as i32,
        ];
        let join_mat = (agg.extrinsic_pull_bp / 2 + agg.cost_bp / 4).clamp(-4_000, 6_000) as i32;
        let join_high = agg.extrinsic_pull_bp < agg.curiosity_pull_bp;
        let stay_traits: [i32; HIDDEN_TRAIT_COUNT] = [600, 400, 0, 0, -400, -600];

        // Step 3: Strictly transient `SocialTruthHost` zero-allocation private batch sample across K archetypes!
        let k_cnt = cparams.corners_bp.len().max(1);
        let mut recruit_weights_by_arch = vec![100i64; k_cnt];
        let mut applicant_pull_bp: i64 = 0;
        {
            if let Some(truth_host) = SocialTruthHost::open_for_settlement(world, &pid, &bparams) {
                let mut sum_share = 0i64;
                for (a_idx, corner) in cparams.corners_bp.iter().enumerate() {
                    let bias: [i32; HIDDEN_TRAIT_COUNT] = [
                        0,
                        (corner[0] - 5_000) as i32,
                        0,
                        (corner[1] - 5_000) as i32,
                        (corner[2] - 5_000) as i32,
                        ((corner[2] - 5_000) / 2) as i32,
                    ];
                    let share = i64::from(truth_host.sample_binary_choice_bp(
                        &bias,
                        food_shortage,
                        &join_traits,
                        join_mat,
                        1_200,
                        join_high,
                        &stay_traits,
                        1_100,
                        0,
                        false,
                    ));
                    // Screening precision weights high-openness (`corner[2]`) & autonomous (`10000 - corner[0]`) candidates!
                    let curiosity_score = (corner[2] * 7 + (10_000 - corner[0]) * 3) / 10;
                    let screen_strength = (agg.screening_bp + if has_blind_screen { screen_q / 2 } else { -1_500 })
                        .clamp(-3_000, 8_000);
                    let screened_w = if screen_strength > 0 {
                        (share * (10_000 + (curiosity_score - 5_000) * screen_strength / 6_000)).max(50) / 10_000
                    } else {
                        // Weak screening + high money lets extrinsic applicants flood in disproportionately!
                        let extrinsic_score = corner[1];
                        (share * (10_000 + (extrinsic_score - 5_000) * (-screen_strength) / 6_000)).max(50) / 10_000
                    };
                    recruit_weights_by_arch[a_idx] = screened_w.max(20);
                    sum_share += share;
                }
                applicant_pull_bp = sum_share / (k_cnt as i64);
            }
        } // `SocialTruthHost` DROPPED HERE — zero hidden truth survives past Step 3!

        // Step 4: Atomic mutually-exclusive occupation transfer `GeneralCivilian -> AcademyResearch`!
        let mut recruited_heads = 0i64;
        let mut academy_total = 0i64;
        let mut curiosity_purity_bp: u16 = 5_000;
        if let Some(ledger) = world.society.planet_cohorts.get_mut(&target_planet) {
            let eligible_civ: i64 = ledger
                .partitions
                .iter()
                .filter(|(k, _)| {
                    k.occupation == OccupationKind::GeneralCivilian
                        && matches!(k.skill, CivilStratum::Literate | CivilStratum::Skilled)
                        && matches!(k.age, AgeBand::Youth | AgeBand::YoungAdult)
                })
                .map(|(_, &v)| v)
                .sum();
            // Monthly recruitment volume bounded by real institutional intake rate (0.2%..1.6% of eligible pool)
            let rate_bp = (20 + (applicant_pull_bp * 140) / 10_000).clamp(15, 180);
            let want_heads = ((i128::from(eligible_civ) * i128::from(rate_bp)) / BP_SCALE) as i64;
            if want_heads > 0 {
                recruited_heads += ledger.atomic_transfer_occupation(
                    OccupationKind::GeneralCivilian,
                    OccupationKind::AcademyResearch,
                    Some(CivilStratum::Skilled),
                    &[AgeBand::YoungAdult, AgeBand::Youth],
                    &recruit_weights_by_arch,
                    (want_heads * 6) / 10,
                );
                recruited_heads += ledger.atomic_transfer_occupation(
                    OccupationKind::GeneralCivilian,
                    OccupationKind::AcademyResearch,
                    Some(CivilStratum::Literate),
                    &[AgeBand::YoungAdult, AgeBand::Youth],
                    &recruit_weights_by_arch,
                    want_heads - recruited_heads,
                );
            }

            // Compute realized intrinsic curiosity purity strictly from actual `AcademyResearch` cohort composition!
            let mut cur_weighted: i128 = 0;
            for (k, &v) in &ledger.partitions {
                if k.occupation == OccupationKind::AcademyResearch && v > 0 {
                    academy_total += v;
                    let c = cparams.corners_bp.get(k.archetype as usize).copied().unwrap_or([5_000, 5_000, 5_000]);
                    let purity = (c[2] * 7 + (10_000 - c[0]) * 3) / 10;
                    cur_weighted += i128::from(v) * i128::from(purity);
                }
            }
            if academy_total > 0 {
                curiosity_purity_bp = (cur_weighted / i128::from(academy_total)).clamp(1_000, 9_500) as u16;
            }
        }

        // Step 5: Real SFC monthly budget spend (strictly within balance & pilot pre-commitment cap!)
        let desired_cost_cr = (8 + agg.cost_bp / 280 + (bp.method_dag.nodes.len() as i64) * 5).max(5);
        let pol_acc = AccountId::Polity(pid.clone());
        let avail_mcr = world.ledger.balance(&pol_acc).raw().max(0);
        let spendable_mcr = (avail_mcr - 150_000).max(0);
        let mut spend_mcr = (desired_cost_cr * 1_000).min(spendable_mcr / 10);
        if is_pilot {
            if let Some(rt) = world
                .society
                .polities
                .get(&pid)
                .and_then(|ps| ps.institution_runtimes.get(&rt_id))
            {
                let remaining_cap_mcr = (rt.authorized_exposure_cap_cr * 1_000 - rt.spent_budget_mcr).max(0);
                spend_mcr = spend_mcr.min(remaining_cap_mcr);
            }
        }
        if spend_mcr > 0 {
            let _ = world.ledger.transfer(
                pol_acc,
                AccountId::Households(pid.clone()),
                Milli(spend_mcr),
                "society_research_institution_upkeep",
                None,
            );
        }

        // Step 6–7: Exposure-weighted link maturity accumulation, series reliability & failure diagnosis
        let exp_add = ((recruited_heads / 200).max(1) * 18).min(max_exp_per_mo);
        let mut series_acc = BP_SCALE;
        let mut active_failure_id: Option<String> = None;
        let mut active_failure_zh: Option<String> = None;

        // Compute observable literacy/admin adequacy for link capability
        let sv = world
            .society
            .strata
            .planet_civilians
            .get(&target_planet)
            .copied()
            .unwrap_or_default();
        let staff_adeq = (7_200 + i64::from(sv.literate_plus_bp()) / 4).clamp(6_800, 9_800);
        let admin_cap = world
            .society
            .polities
            .get(&pid)
            .map(|ps| {
                7_800 + i64::from(ps.runtime.crown_channels_total + ps.runtime.minister_channels_total) * 350
            })
            .unwrap_or(8_200)
            .clamp(7_500, 9_800);

        if let Some(ps) = world.society.polities.get_mut(&pid) {
            let ver_exp_map = ps.version_link_exposures.entry(bp.version_id.clone()).or_default();
            let mut worst_rel = 10_001u16;
            let mut worst_id = String::new();
            let mut worst_zh = String::new();

            if let Some(rt) = ps.institution_runtimes.get_mut(&rt_id) {
                rt.spent_budget_mcr = rt.spent_budget_mcr.saturating_add(spend_mcr);
                rt.realized_loss_cr = rt.spent_budget_mcr / 1_000;
                if is_pilot {
                    rt.unsettled_max_liability_cr =
                        (rt.authorized_exposure_cap_cr - rt.realized_loss_cr).max(0);
                }

                for lk in &mut rt.links {
                    let e_slot = ver_exp_map.entry(lk.link_id.clone()).or_insert(0);
                    *e_slot = e_slot.saturating_add(exp_add);
                    lk.exposure_accumulated = *e_slot;
                    lk.verified_batches = lk.verified_batches.saturating_add(1);
                    let m_q = match lk.required_method_id.as_str() {
                        "blind_merit_screen" => screen_q,
                        "peer_review_autonomy" => peer_q,
                        "cross_audit" => audit_q,
                        other => {
                            if lk.method_mounted {
                                i64::from(unlocked.get(other).copied().unwrap_or(base_q as u16))
                            } else {
                                2_600
                            }
                        }
                    };
                    lk.maturity_bp = compute_link_maturity_bp(*e_slot, 1_000, m_floor, m_ceil);
                    lk.capability_bp = m_q.min(staff_adeq).min(admin_cap).clamp(1_500, 10_000) as u16;
                    lk.reliability_bp = div_trunc_zero(
                        i128::from(lk.maturity_bp) * i128::from(lk.capability_bp),
                        BP_SCALE,
                    )
                    .clamp(0, BP_SCALE) as u16;
                    series_acc = div_trunc_zero(series_acc * i128::from(lk.reliability_bp), BP_SCALE);

                    if lk.reliability_bp < worst_rel {
                        worst_rel = lk.reliability_bp;
                        worst_id = lk.link_id.clone();
                        worst_zh = if !lk.method_mounted {
                            format!("缺配套方法（{}可靠度仅{}%）", lk.label_zh, lk.reliability_bp / 100)
                        } else {
                            format!("{}（可靠度{}%）", lk.label_zh, lk.reliability_bp / 100)
                        };
                    }
                }
                rt.series_reliability_bp = series_acc.clamp(0, BP_SCALE) as u16;
                rt.bottleneck_link_id = worst_id;
                rt.bottleneck_reason_zh = worst_zh;

                // Diagnosable emergent failure modes (zero arbitrary buffs!)
                if agg.extrinsic_pull_bp >= 2_500 && !has_blind_screen {
                    active_failure_id = Some("adverse_selection".to_string());
                    active_failure_zh = Some(
                        "逆向选择警报：高额金钱激励且缺乏盲审筛选，大量外驱型申请者稀释了真实科研纯度。".to_string(),
                    );
                } else if agg.autonomy_bp < 0 && !has_peer_review {
                    active_failure_id = Some("authority_chilling".to_string());
                    active_failure_zh = Some(
                        "权威压制警报：高度集中决策且缺乏同行自治，研究者趋向安全平庸选题。".to_string(),
                    );
                } else if !has_cross_audit && agg.audit_need_bp >= 3_500 {
                    active_failure_id = Some("grant_rent_seeking".to_string());
                    active_failure_zh = Some(
                        "经费套利警报：缺乏独立交叉审计，部分科研预算被低效消耗。".to_string(),
                    );
                }
                rt.last_failure_diagnosis_zh = active_failure_zh.clone();

                // Retire completed pilot cleanly on expiry
                if is_pilot && world.clock.day >= rt.completes_day {
                    rt.lifecycle = InstitutionLifecycle::Retired;
                    rt.unsettled_max_liability_cr = 0;
                    notes.push(format!(
                        "制度试点【{}】期满结项：串联可靠度已成长至 {}%，可决定正式颁布或修订蓝图。",
                        bp.name_zh,
                        rt.series_reliability_bp / 100
                    ));
                }
            }

            // Realized effective research talent yield (`7000..=15500 bp`) fed directly into MegaCorp hiring!
            // Combines genuine cohort curiosity purity + autonomy + series reliability (penalizing adverse selection!).
            let series_bp = series_acc.clamp(0, BP_SCALE) as i64;
            let purity_delta = (i64::from(curiosity_purity_bp) - 5_000) * 65 / 100;
            let autonomy_delta = (agg.autonomy_bp * series_bp) / (BP_SCALE as i64 * 3);
            let failure_drag = if active_failure_id.is_some() { -900 } else { 0 };
            let eff_bp = (9_500 + purity_delta + autonomy_delta + (series_bp - 4_000) / 3 + failure_drag)
                .clamp(min_eff, max_eff) as u16;

            ps.research_talent_telemetry = ResearchTalentTelemetry {
                active_version_id: Some(bp.version_id.clone()),
                recruited_researchers_last_month: recruited_heads,
                academy_research_pool: academy_total,
                curiosity_purity_bp,
                realized_research_talent_eff_bp: eff_bp,
                monthly_talent_spend_mcr: spend_mcr,
                series_reliability_bp: series_bp as u16,
                active_failure_mode_id: active_failure_id,
                active_failure_zh,
                months_operating: ps.research_talent_telemetry.months_operating.saturating_add(1),
            };
        }
    }

    Ok(notes)
}

/// Public read helper for `patent_ecosystem.rs`: returns a host polity's realized research talent
/// productivity multiplier (`10_000 = 1.0×` when `ResearchAndTalent` v2 is inactive!).
pub fn host_polity_research_talent_eff_bp(world: &WorldV2, polity_id: &str) -> i64 {
    let Some(ps) = world.society.polities.get(polity_id) else {
        return 10_000;
    };
    if ps.research_talent_telemetry.active_version_id.is_none()
        || ps.research_talent_telemetry.months_operating == 0
    {
        return 10_000;
    }
    i64::from(ps.research_talent_telemetry.realized_research_talent_eff_bp).clamp(7_000, 15_500)
}

// ============================= 5. Vertical Slice #2: ResourceConsortium Atomic Ore-for-Equity =============================

/// Authoritative 7-stage monthly execution of `ResourceConsortium` institutions (`06_final_design.md` §2.3, B2):
/// Evaluates outer fief/governor voluntary ore supply via transient `SocialTruthHost` (genuine trust × hop freight ×
/// capital dividend yield × mounted verification methods), executes atomic `DeliveryReceipt -> CompactClaim` on
/// `equity_registry` (strictly idempotent, `sum <= 10_000 bp`), diagnoses ghost-delivery / title-dispute /
/// insider-tunneling failures, and accumulates exposure-weighted per-link maturity!
pub fn settle_resource_consortium_domain_month(world: &mut WorldV2) -> Result<Vec<String>, CoreError> {
    let mut notes = Vec::new();
    let data = world.data_arc();
    let month = world.clock.month_index();
    let rules = BakedInstRules::from_world(world);
    let m_floor = rules.m_floor_bp;
    let m_ceil = rules.m_ceil_bp;
    let max_exp_per_mo = rules.max_exp_per_mo;
    let base_q = rules.base_q;
    let ore_eq_bp_per_k = rules.ore_eq_bp_per_k;
    let max_batch_eq_bp = rules.max_batch_eq_bp;
    let max_firm_eq_bp = rules.max_firm_eq_bp;
    let hop_cost_bp = rules.hop_cost_bp;
    let freight_unit_mcr = rules.freight_mcr_per_k_hop;
    let max_freight_mcr = rules.max_freight_mcr;
    let min_deliv = rules.min_deliv;
    let max_deliv = rules.max_deliv;

    // Collect polities with enacted or piloting `ResourceConsortium`
    let mut active_polities: Vec<(PolityId, String, InstitutionVersion, bool)> = Vec::new();
    for (pid, ps) in &world.society.polities {
        if crate::v2::wild_factions::is_non_civilized_polity(pid) {
            continue;
        }
        if let Some(rt_id) = ps.enacted_by_domain.get(&InstitutionDomain::ResourceConsortium) {
            if let Some(rt) = ps.institution_runtimes.get(rt_id) {
                if rt.lifecycle == InstitutionLifecycle::Enacted {
                    if let Some(bp) = ps.institution_blueprints.get(&rt.version_id) {
                        active_polities.push((pid.clone(), rt_id.clone(), bp.clone(), false));
                        continue;
                    }
                }
            }
        }
        if let Some((rt_id, rt)) = ps.institution_runtimes.iter().find(|(_, r)| {
            r.domain == InstitutionDomain::ResourceConsortium
                && r.lifecycle == InstitutionLifecycle::Piloting
        }) {
            if let Some(bp) = ps.institution_blueprints.get(&rt.version_id) {
                active_polities.push((pid.clone(), rt_id.clone(), bp.clone(), true));
            }
        }
    }
    if active_polities.is_empty() {
        return Ok(notes);
    }
    let bparams = BakedBehaviorParams::from_world(world);
    let max_pref_pool = u32::from(crate::v2::society::equity_registry::max_preferred_pool_bp(world));

    // Single pass over operational planets to index real surplus mineral suppliers per polity!
    let ore_item = crate::v2::types::ItemKey::resource("minerals");
    let mut suppliers_by_pol: BTreeMap<PolityId, Vec<(crate::v2::society::state::CompactBeneficiary, String, i64, i64)>> =
        BTreeMap::new();
    for pl in world.galaxy.planets.values() {
        if pl.stage != ColonizationStage::Operational {
            continue;
        }
        let Some(owner) = pl.owner_polity.as_deref() else {
            continue;
        };
        if crate::v2::wild_factions::is_non_civilized_polity(owner) {
            continue;
        }
        let Some((cap_pl_id, cap_sys_id)) = world
            .polities
            .get(owner)
            .map(|p| (p.capital_planet_id.as_str(), p.capital_system_id.as_str()))
        else {
            continue;
        };
        if cap_pl_id == pl.id {
            continue;
        }
        let firm_ore: i64 = pl
            .dev
            .firms
            .values()
            .filter_map(|f| f.output_inventory.get("minerals").map(|q| q.raw().max(0)))
            .sum();
        let sys_ore: i64 = if pl.system_id != cap_sys_id {
            world
                .assets
                .stock(
                    &crate::v2::types::OwnerId::Market(owner.to_string()),
                    &crate::v2::types::LocationId::System(pl.system_id.clone()),
                    &ore_item,
                    None,
                )
                .raw()
                .max(0)
        } else {
            0
        };
        let ore_avail = firm_ore.saturating_add(sys_ore);
        // Genuine physical backing ONLY: never fabricate phantom deliveries from 0-mineral planets!
        if ore_avail < min_deliv {
            continue;
        }
        let hops = world
            .governance
            .planets
            .get(&pl.id)
            .map(|g| i64::from(g.effective_hops.max(1)))
            .unwrap_or(1);
        let beneficiary = match world.governance.planets.get(&pl.id).map(|g| &g.governance) {
            Some(crate::v2::types::PlanetGovernance::FeudalFief { house_id, .. }) => {
                if world
                    .governance
                    .houses
                    .get(house_id)
                    .is_some_and(|h| h.stance != crate::v2::types::HouseStance::Revolting)
                {
                    Some(crate::v2::society::state::CompactBeneficiary::NobleHouse {
                        house_id: house_id.clone(),
                    })
                } else {
                    None
                }
            }
            Some(crate::v2::types::PlanetGovernance::AppointedGov { .. }) => {
                Some(crate::v2::society::state::CompactBeneficiary::ProvincialSeat {
                    planet_id: pl.id.clone(),
                })
            }
            _ => None,
        };
        if let Some(ben) = beneficiary {
            suppliers_by_pol.entry(owner.to_string()).or_default().push((
                ben,
                pl.id.clone(),
                hops,
                ore_avail.min(max_deliv),
            ));
        }
    }

    for (pid, rt_id, bp, is_pilot) in active_polities {
        let Ok(agg) = aggregate_axes_from_data(&data, &bp.axes) else {
            continue;
        };
        let Some(cap_pl) = world.polities.get(&pid).map(|p| p.capital_planet_id.clone()) else {
            continue;
        };
        // Find primary capital high-value refining/processing firm (HeavyAlloy / HiTech / MachineWorks)
        let cap_firm = world.galaxy.planets.get(&cap_pl).and_then(|pl| {
            [
                crate::v2::types::FirmSector::HiTech,
                crate::v2::types::FirmSector::HeavyAlloy,
                crate::v2::types::FirmSector::MachineWorks,
            ]
            .into_iter()
            .find_map(|sec| pl.dev.firms.get(&sec))
            .or_else(|| pl.dev.firms.values().next())
            .map(|f| (f.id.clone(), f.generation, f.last_net_profit.raw().max(15_000)))
        });
        let Some((target_firm_id, firm_gen, cap_profit_mcr)) = cap_firm else {
            continue;
        };

        let has_verify = bp.method_dag.has_method("verify_delivery");
        let has_registry = bp.method_dag.has_method("property_registry");
        let has_audit = bp.method_dag.has_method("cross_audit");
        let unlocked = world
            .society
            .polities
            .get(&pid)
            .map(|ps| ps.research_plan.unlocked_methods.clone())
            .unwrap_or_default();
        let verify_q = if has_verify { i64::from(unlocked.get("verify_delivery").copied().unwrap_or(base_q as u16)) } else { 4_200 };
        let reg_q = if has_registry { i64::from(unlocked.get("property_registry").copied().unwrap_or(base_q as u16)) } else { 4_000 };
        let audit_q = if has_audit { i64::from(unlocked.get("cross_audit").copied().unwrap_or(base_q as u16)) } else { 4_200 };

        // Check whether target capital firm still has available consortium equity headroom
        let eq_key = crate::v2::society::state::FirmEquityKey {
            firm_id: target_firm_id.clone(),
            generation: firm_gen,
        };
        let has_equity_room = world
            .society
            .equity_books
            .get(&eq_key)
            .is_none_or(|b| {
                b.household_residual_bp > 0
                    && b.active_compact_bp() < max_firm_eq_bp
                    && b.active_priority_cap_bp() < max_pref_pool
            });

        let empty_vec = Vec::new();
        let suppliers = if has_equity_room {
            suppliers_by_pol.get(&pid).unwrap_or(&empty_vec)
        } else {
            &empty_vec
        };

        // Step 3: Open transient `SocialTruthHost` ONLY for voluntary supply share sampling!
        let mut planned_deliveries: Vec<(crate::v2::society::state::CompactBeneficiary, String, i64, i64, i64)> = Vec::new();
        if !suppliers.is_empty() {
            if let Some(truth_host) = SocialTruthHost::open_for_settlement(world, &pid, &bparams) {
                for (ben, src_pl, hops, cap_milli) in suppliers {
                    let freight_penalty = (hops * hop_cost_bp).clamp(0, 6_000) as i32;
                    let dividend_pull = ((cap_profit_mcr / 80).clamp(400, 3_500)
                        + if bp.axes.distribution.primary == "equity_dividend" { 1_400 } else { 400 }
                        + if has_registry { 1_200 } else { -1_400 }
                        + if has_audit { 900 } else { -900 }) as i32;
                    let supply_traits = [
                        0,
                        0,
                        if has_registry { 2_800 } else { 3_600 },
                        (agg.curiosity_pull_bp / 3 + 800).clamp(-4_000, 4_000) as i32,
                        0,
                        (1_200 - freight_penalty / 3).clamp(-4_000, 4_000),
                    ];
                    let hold_traits = [0, 800, -1_200, 0, 0, -800];
                    let share_bp = i64::from(truth_host.sample_binary_choice_bp(
                        &[0; HIDDEN_TRAIT_COUNT],
                        false,
                        &supply_traits,
                        (dividend_pull - freight_penalty).clamp(-5_000, 6_000),
                        600,
                        bp.axes.incentives.primary == "honor",
                        &hold_traits,
                        1_100,
                        0,
                        false,
                    ));
                    if share_bp >= 1_200 {
                        let nom = ((i128::from(*cap_milli) * i128::from(share_bp)) / BP_SCALE) as i64;
                        let nom_clamped = nom.clamp(min_deliv, *cap_milli);
                        planned_deliveries.push((ben.clone(), src_pl.clone(), *hops, nom_clamped, share_bp));
                    }
                }
            }
        } // `SocialTruthHost` DROPPED HERE!

        // Step 4–5: Verify delivery & execute atomic `DeliveryReceipt -> CompactClaim` on `equity_registry`!
        let mut total_verified_milli = 0i64;
        let mut total_ghost_milli = 0i64;
        let mut total_eq_granted_bp = 0u32;
        let mut total_freight_mcr = 0i64;

        let cap_sv = world.society.strata.planet_civilians.get(&cap_pl).copied().unwrap_or_default();
        let staff_adeq = (7_200 + i64::from(cap_sv.literate_plus_bp()) / 4).clamp(6_800, 9_800);
        let admin_cap = world
            .society
            .polities
            .get(&pid)
            .map(|ps| 7_800 + i64::from(ps.runtime.crown_channels_total + ps.runtime.minister_channels_total) * 350)
            .unwrap_or(8_200)
            .clamp(7_500, 9_800);

        // Compute current verify reliability `R_verify` from link maturity × capability
        let cur_verify_exp = world
            .society
            .polities
            .get(&pid)
            .and_then(|ps| ps.version_link_exposures.get(&bp.version_id))
            .and_then(|m| m.get("ore_delivery_verify").copied())
            .unwrap_or(0);
        let cur_verify_mat = i64::from(compute_link_maturity_bp(cur_verify_exp, 1_200, m_floor, m_ceil));
        let cur_verify_cap = verify_q.min(staff_adeq).min(admin_cap);
        let r_verify_bp = div_trunc_zero(i128::from(cur_verify_mat) * i128::from(cur_verify_cap), BP_SCALE) as i64;

        for (ben, src_pl, hops, nominal_milli, _) in &planned_deliveries {
            // Missing `verify_delivery` causes authentic ghost-delivery leakage proportional to `(1 - R_verify)`!
            let verified_ratio_bp = if has_verify {
                (8_200 + r_verify_bp * 18 / 100).clamp(8_000, 9_950)
            } else {
                (4_800 + r_verify_bp * 25 / 100).clamp(4_500, 7_200)
            };
            let verified_milli = div_trunc_zero(i128::from(*nominal_milli) * i128::from(verified_ratio_bp), BP_SCALE) as i64;
            let ghost_milli = (*nominal_milli - verified_milli).max(0);
            // Unit-proportional inter-system freight from Layer-1 JSON (`freight_mcr_per_1000_milli_per_hop`)!
            let freight_mcr = div_trunc_zero(
                i128::from(verified_milli) * i128::from(*hops) * i128::from(freight_unit_mcr),
                1_000,
            )
            .clamp(0, i128::from(max_freight_mcr)) as i64;
            // Pilot exposure cap check (B6)
            if is_pilot {
                if let Some(rt) = world
                    .society
                    .polities
                    .get(&pid)
                    .and_then(|ps| ps.institution_runtimes.get(&rt_id))
                {
                    let rem_cap = (rt.authorized_exposure_cap_cr * 1_000 - rt.spent_budget_mcr - total_freight_mcr).max(0);
                    if freight_mcr > rem_cap {
                        continue;
                    }
                }
            }
            // Equity earned is based on nominal claimed delivery (so ghost delivery leaks unearned equity if unverified!)
            let raw_eq_bp = div_trunc_zero(i128::from(*nominal_milli) * i128::from(ore_eq_bp_per_k), 1_000)
                .clamp(5, i128::from(max_batch_eq_bp)) as u16;
            let receipt = crate::v2::society::equity_registry::DeliveryReceipt {
                consortium_id: rt_id.clone(),
                batch_id: format!("m{month}:{src_pl}"),
                supplier: ben.clone(),
                source_planet_id: src_pl.clone(),
                target_firm_id: target_firm_id.clone(),
                firm_generation: firm_gen,
                nominal_ore_milli: *nominal_milli,
                verified_ore_milli: verified_milli,
                ghost_leakage_milli: ghost_milli,
                freight_cost_mcr: freight_mcr,
                equity_earned_bp: raw_eq_bp,
                priority_cap_bp: raw_eq_bp,
                expiry_month: month.saturating_add(60),
            };
            if let Ok(granted) = crate::v2::society::equity_registry::execute_atomic_ore_for_equity_receipt(
                world, &pid, &cap_pl, &receipt,
            ) {
                total_verified_milli += verified_milli;
                total_ghost_milli += ghost_milli;
                total_eq_granted_bp += u32::from(granted);
                total_freight_mcr += freight_mcr;
            }
        }

        // Step 6–7: Exposure-weighted link maturity update, series reliability & failure mode diagnosis
        let exp_add = ((total_verified_milli / 1_000).max(1) * 16).min(max_exp_per_mo);
        let mut series_acc = BP_SCALE;
        let mut active_failure_id: Option<String> = None;
        let mut active_failure_zh: Option<String> = None;

        if let Some(ps) = world.society.polities.get_mut(&pid) {
            let ver_exp_map = ps.version_link_exposures.entry(bp.version_id.clone()).or_default();
            let mut worst_rel = 10_001u16;
            let mut worst_id = String::new();
            let mut worst_zh = String::new();

            if let Some(rt) = ps.institution_runtimes.get_mut(&rt_id) {
                rt.spent_budget_mcr = rt.spent_budget_mcr.saturating_add(total_freight_mcr);
                rt.realized_loss_cr = rt.spent_budget_mcr / 1_000;
                if is_pilot {
                    rt.unsettled_max_liability_cr = (rt.authorized_exposure_cap_cr - rt.realized_loss_cr).max(0);
                }
                for lk in &mut rt.links {
                    let e_slot = ver_exp_map.entry(lk.link_id.clone()).or_insert(0);
                    *e_slot = e_slot.saturating_add(exp_add);
                    lk.exposure_accumulated = *e_slot;
                    lk.verified_batches = lk.verified_batches.saturating_add(planned_deliveries.len() as u32);
                    let m_q = match lk.required_method_id.as_str() {
                        "verify_delivery" => verify_q,
                        "property_registry" => reg_q,
                        "cross_audit" => audit_q,
                        other => if lk.method_mounted { i64::from(unlocked.get(other).copied().unwrap_or(base_q as u16)) } else { 4_200 },
                    };
                    lk.maturity_bp = compute_link_maturity_bp(*e_slot, 1_200, m_floor, m_ceil);
                    lk.capability_bp = m_q.min(staff_adeq).min(admin_cap).clamp(1_500, 10_000) as u16;
                    lk.reliability_bp = div_trunc_zero(i128::from(lk.maturity_bp) * i128::from(lk.capability_bp), BP_SCALE).clamp(0, BP_SCALE) as u16;
                    series_acc = div_trunc_zero(series_acc * i128::from(lk.reliability_bp), BP_SCALE);
                    if lk.reliability_bp < worst_rel {
                        worst_rel = lk.reliability_bp;
                        worst_id = lk.link_id.clone();
                        worst_zh = if !lk.method_mounted {
                            format!("缺配套方法（{}可靠度仅{}%）", lk.label_zh, lk.reliability_bp / 100)
                        } else {
                            format!("{}（可靠度{}%）", lk.label_zh, lk.reliability_bp / 100)
                        };
                    }
                }
                rt.series_reliability_bp = series_acc.clamp(0, BP_SCALE) as u16;
                rt.bottleneck_link_id = worst_id;
                rt.bottleneck_reason_zh = worst_zh;

                if !has_verify && total_ghost_milli > 0 {
                    active_failure_id = Some("ghost_delivery".to_string());
                    active_failure_zh = Some(format!(
                        "虚报交货警报：未挂载独立过磅核验，本月发生 {} 单位原矿虚报渗漏！",
                        total_ghost_milli / 1_000
                    ));
                } else if !has_registry {
                    active_failure_id = Some("title_dispute".to_string());
                    active_failure_zh = Some("产权扯皮警报：缺少星际产权登记，外围贵族担忧股权违约而削减供矿。".to_string());
                } else if !has_audit {
                    active_failure_id = Some("insider_tunneling".to_string());
                    active_failure_zh = Some("账目失信警报：缺少独立交叉审计，封地怀疑首都藏匿分红利润。".to_string());
                }
                rt.last_failure_diagnosis_zh = active_failure_zh.clone();

                if is_pilot && world.clock.day >= rt.completes_day {
                    rt.lifecycle = InstitutionLifecycle::Retired;
                    rt.unsettled_max_liability_cr = 0;
                    notes.push(format!(
                        "跨星资源协作试点【{}】期满结项：串联可靠度 {}%，可决定正式颁布。",
                        bp.name_zh,
                        rt.series_reliability_bp / 100
                    ));
                }
            }

            let prev_cum = ps.resource_consortium_telemetry.cumulative_equity_transferred_bp;
            let prev_mo = ps.resource_consortium_telemetry.months_operating;
            ps.resource_consortium_telemetry = ResourceConsortiumTelemetry {
                active_version_id: Some(bp.version_id.clone()),
                participating_fiefs: planned_deliveries.len() as u32,
                verified_ore_milli_last_month: total_verified_milli,
                ghost_leakage_milli_last_month: total_ghost_milli,
                cumulative_equity_transferred_bp: prev_cum.saturating_add(total_eq_granted_bp),
                series_reliability_bp: series_acc.clamp(0, BP_SCALE) as u16,
                active_failure_mode_id: active_failure_id,
                active_failure_zh,
                months_operating: prev_mo.saturating_add(1),
            };
        }
    }

    Ok(notes)
}

// ============================= 6. Phase 3: CorporateGovernance, MilitaryOrganization & FiscalAndAdministration =============================

/// Authoritative monthly execution for the remaining 3 concrete domains (`06_final_design.md` §2.3):
/// - `CorporateGovernance`: diagnoses insider tunneling under weak audit + limited liability (SFC-conserved
///   diversion to rentier households) vs. clean audited capital efficiency!
/// - `MilitaryOrganization`: recruits strictly from non-occupied `GeneralCivilian` into `MilitaryReserve`
///   via atomic cohort transfers; diagnoses recruitment shortfall & rigid command paralysis in high-autonomy
///   societies lacking `task_command_delegation` + `honor_citation`!
/// - `FiscalAndAdministration`: partners strictly WITH `CouncilCharter` (never bypassing approval/veto!),
///   diagnosing governor skim & telemetry sycophancy when lacking `cross_audit` / `escrow_milestone`!
pub fn settle_remaining_three_domains_month(world: &mut WorldV2) -> Result<Vec<String>, CoreError> {
    let mut notes = Vec::new();
    // Sweep ALL expired institutional pilots across all 5 domains (even when an upgraded
    // blueprint has already been enacted for the same domain) so no expired pilot ever lingers.
    let today = world.clock.day;
    let player_pid = world.player_polity_id.clone();
    for (pid, ps) in &mut world.society.polities {
        let mut retired_labels: Vec<(String, u16)> = Vec::new();
        for rt in ps.institution_runtimes.values_mut() {
            if rt.lifecycle == InstitutionLifecycle::Piloting && today >= rt.completes_day {
                rt.lifecycle = InstitutionLifecycle::Retired;
                rt.unsettled_max_liability_cr = 0;
                let bp_name = ps
                    .institution_blueprints
                    .get(&rt.version_id)
                    .map(|b| b.name_zh.clone())
                    .unwrap_or_else(|| "制度试点".to_string());
                retired_labels.push((bp_name, rt.series_reliability_bp));
            }
        }
        if pid == &player_pid {
            for (bp_name, rel_bp) in retired_labels {
                notes.push(format!(
                    "[LORD_ONLY] 制度试点【{bp_name}】期满结项（串联可靠度 {}.{}%）。",
                    rel_bp / 100,
                    (rel_bp % 100) / 10
                ));
            }
        }
    }
    let data = world.data_arc();
    let rules = BakedInstRules::from_world(world);
    let m_floor = rules.m_floor_bp;
    let m_ceil = rules.m_ceil_bp;
    let max_exp_per_mo = rules.max_exp_per_mo;
    let base_q = rules.base_q;

    let target_domains = [
        InstitutionDomain::CorporateGovernance,
        InstitutionDomain::MilitaryOrganization,
        InstitutionDomain::FiscalAndAdministration,
    ];

    let mut active_items: Vec<(PolityId, InstitutionDomain, String, InstitutionVersion, bool)> = Vec::new();
    for (pid, ps) in &world.society.polities {
        if crate::v2::wild_factions::is_non_civilized_polity(pid) {
            continue;
        }
        for &dom in &target_domains {
            if let Some(rt_id) = ps.enacted_by_domain.get(&dom) {
                if let Some(rt) = ps.institution_runtimes.get(rt_id) {
                    if rt.lifecycle == InstitutionLifecycle::Enacted {
                        if let Some(bp) = ps.institution_blueprints.get(&rt.version_id) {
                            active_items.push((pid.clone(), dom, rt_id.clone(), bp.clone(), false));
                            continue;
                        }
                    }
                }
            }
            if let Some((rt_id, rt)) = ps
                .institution_runtimes
                .iter()
                .find(|(_, r)| r.domain == dom && r.lifecycle == InstitutionLifecycle::Piloting)
            {
                if let Some(bp) = ps.institution_blueprints.get(&rt.version_id) {
                    active_items.push((pid.clone(), dom, rt_id.clone(), bp.clone(), true));
                }
            }
        }
    }
    if active_items.is_empty() {
        return Ok(notes);
    }
    let bparams = BakedBehaviorParams::from_world(world);
    let mut op_planets_by_pol: BTreeMap<PolityId, i64> = BTreeMap::new();
    for pl in world.galaxy.planets.values() {
        if pl.stage == ColonizationStage::Operational {
            if let Some(owner) = pl.owner_polity.as_deref() {
                *op_planets_by_pol.entry(owner.to_string()).or_insert(0) += 1;
            }
        }
    }

    for (pid, dom, rt_id, bp, is_pilot) in active_items {
        let Ok(agg) = aggregate_axes_from_data(&data, &bp.axes) else {
            continue;
        };
        let Some(cap_pl) = world.polities.get(&pid).map(|p| p.capital_planet_id.clone()) else {
            continue;
        };
        let unlocked = world
            .society
            .polities
            .get(&pid)
            .map(|ps| ps.research_plan.unlocked_methods.clone())
            .unwrap_or_default();
        let cap_sv = world.society.strata.planet_civilians.get(&cap_pl).copied().unwrap_or_default();
        let staff_adeq = (7_200 + i64::from(cap_sv.literate_plus_bp()) / 4).clamp(6_800, 9_800);
        let admin_cap = world
            .society
            .polities
            .get(&pid)
            .map(|ps| 7_800 + i64::from(ps.runtime.crown_channels_total + ps.runtime.minister_channels_total) * 350)
            .unwrap_or(8_200)
            .clamp(7_500, 9_800);

        let mut primary_kpi_bp: u16 = 10_000;
        let mut secondary_raw: i64 = 0;
        let mut active_fail_id: Option<String> = None;
        let mut active_fail_zh: Option<String> = None;
        let mut exp_add: i64 = 120;

        match dom {
            InstitutionDomain::CorporateGovernance => {
                let has_reg = bp.method_dag.has_method("property_registry");
                let has_aud = bp.method_dag.has_method("cross_audit");
                let limited = bp.axes.liability.primary == "limited_liability";

                // Step 3: transient `SocialTruthHost` check for opportunistic insider tunneling under weak audit
                let mut tunnel_share_bp: i64 = 0;
                if limited && !has_aud {
                    if let Some(th) = SocialTruthHost::open_for_settlement(world, &pid, &bparams) {
                        tunnel_share_bp = i64::from(th.sample_binary_choice_bp(
                            &[0; HIDDEN_TRAIT_COUNT],
                            false,
                            &[0, -800, -2_800, 1_400, 0, 1_800],
                            2_800,
                            300,
                            false,
                            &[0, 800, 2_400, 0, 0, -600],
                            1_200,
                            0,
                            false,
                        ));
                    }
                }
                // SFC-conserved tunneling diversion across ALL scoped operational planets' domestic firms,
                // scaled cleanly by rollout coverage (`rollout_planets_done / rollout_planets_total`)!
                let (rt_scope, cov_bp) = world
                    .society
                    .polities
                    .get(&pid)
                    .and_then(|ps| ps.institution_runtimes.get(&rt_id))
                    .map(|rt| {
                        let cov = if rt.rollout_days_left == 0 || rt.rollout_planets_total == 0 {
                            10_000i64
                        } else {
                            ((i64::from(rt.rollout_planets_done.max(1)) * 10_000)
                                / i64::from(rt.rollout_planets_total.max(1)))
                            .clamp(1_000, 10_000)
                        };
                        (rt.scope.clone(), cov)
                    })
                    .unwrap_or((PolicyScope::EmpireWide, 10_000));
                let scoped_firms: Vec<String> = world
                    .galaxy
                    .planets
                    .values()
                    .filter(|pl| {
                        pl.stage == ColonizationStage::Operational
                            && pl.owner_polity.as_deref() == Some(pid.as_str())
                            && match &rt_scope {
                                PolicyScope::EmpireWide => true,
                                PolicyScope::Planet { planet_id } => pl.id == *planet_id,
                                PolicyScope::CapitalCore => pl.id == cap_pl,
                                PolicyScope::PeripheryFiefs => pl.id != cap_pl,
                            }
                    })
                    .flat_map(|pl| pl.dev.firms.values().map(|f| f.id.clone()))
                    .collect();
                if tunnel_share_bp >= 2_500 {
                    let mut total_divert = 0i64;
                    let firm_cnt = (scoped_firms.len() as i128).max(1);
                    for fid in &scoped_firms {
                        let f_acc = AccountId::DomesticFirm(fid.clone());
                        let f_bal = world.ledger.balance(&f_acc).raw().max(0);
                        let divert = ((i128::from(f_bal)
                            * i128::from(tunnel_share_bp)
                            * i128::from(cov_bp))
                            / (BP_SCALE * BP_SCALE * 40 * firm_cnt.min(4)))
                            as i64;
                        if divert >= 1_000 {
                            if world
                                .ledger
                                .transfer(
                                    f_acc,
                                    AccountId::Households(pid.clone()),
                                    Milli(divert),
                                    "企业治理缺审计-内部利益输送",
                                    None,
                                )
                                .is_ok()
                            {
                                total_divert = total_divert.saturating_add(divert);
                            }
                        }
                    }
                    secondary_raw = total_divert;
                    active_fail_id = Some("insider_tunneling".into());
                    active_fail_zh = Some("内部掏空警报：有限责任缺乏独立交叉审计，多星企业高管转移利润导致融资效率下挫。".into());
                    let raw_kpi = (8_800 - tunnel_share_bp / 6).clamp(6_500, 9_500);
                    primary_kpi_bp = (10_000 + ((raw_kpi - 10_000) * cov_bp) / 10_000) as u16;
                } else if !has_reg {
                    active_fail_id = Some("capital_flight".into());
                    active_fail_zh = Some("产权缺失警报：缺少星际产权登记，民间资本投资意愿低迷。".into());
                    primary_kpi_bp = (10_000 + ((8_600 - 10_000) * cov_bp) / 10_000) as u16;
                } else {
                    let full_kpi = (10_800 + if has_aud { 1_100 } else { 0 } + agg.autonomy_bp / 12)
                        .clamp(9_500, 13_500);
                    primary_kpi_bp = (10_000 + ((full_kpi - 10_000) * cov_bp) / 10_000) as u16;
                    exp_add = (120 + (scoped_firms.len() as i64) * 18).min(max_exp_per_mo);
                }
            }
            InstitutionDomain::MilitaryOrganization => {
                let has_honor = bp.method_dag.has_method("honor_citation");
                let has_task_cmd = bp.method_dag.has_method("task_command_delegation");
                let rigid = bp.axes.org_structure.primary == "centralized"
                    || bp.axes.decision_making.primary == "autocratic";

                // Step 3: transient `SocialTruthHost` sampling of voluntary military enlistment!
                let mut enlist_share_bp: i64 = 2_000;
                {
                    if let Some(th) = SocialTruthHost::open_for_settlement(world, &pid, &bparams) {
                        let enlist_traits = [
                            0,
                            if rigid && !has_task_cmd { 3_400 } else { 400 },
                            600,
                            if has_honor { 2_800 } else { 600 },
                            if has_task_cmd { 2_200 } else { -1_600 },
                            1_800,
                        ];
                        let stay_traits = [600, -600, 0, 0, 800, -800];
                        enlist_share_bp = i64::from(th.sample_binary_choice_bp(
                            &[0; HIDDEN_TRAIT_COUNT],
                            false,
                            &enlist_traits,
                            (1_000 + agg.extrinsic_pull_bp / 3 + if has_task_cmd { 1_200 } else { 0 }).clamp(-3_000, 5_000) as i32,
                            if rigid && !has_task_cmd { 1_800 } else { 900 },
                            has_honor,
                            &stay_traits,
                            1_400,
                            0,
                            false,
                        ));
                    }
                } // `SocialTruthHost` DROPPED HERE!

                // Atomic transfer strictly from non-occupied `GeneralCivilian` -> `MilitaryReserve` (zero double-counting!)
                let mut drafted = 0i64;
                if let Some(led) = world.society.planet_cohorts.get_mut(&cap_pl) {
                    let avail_civ: i64 = led
                        .partitions
                        .iter()
                        .filter(|(k, _)| {
                            k.occupation == OccupationKind::GeneralCivilian
                                && k.age == AgeBand::YoungAdult
                        })
                        .map(|(_, &v)| v)
                        .sum();
                    let rate_bp = (10 + (enlist_share_bp * 90) / 10_000).clamp(5, 110);
                    let want = ((i128::from(avail_civ) * i128::from(rate_bp)) / BP_SCALE) as i64;
                    if want > 0 {
                        drafted = led.atomic_transfer_occupation(
                            OccupationKind::GeneralCivilian,
                            OccupationKind::MilitaryReserve,
                            None,
                            &[AgeBand::YoungAdult],
                            &[1_000; 8],
                            want,
                        );
                    }
                }
                secondary_raw = drafted;
                exp_add = ((drafted / 400).max(1) * 20).min(max_exp_per_mo);

                if rigid && !has_task_cmd && enlist_share_bp < 4_200 {
                    active_fail_id = Some("rigid_paralysis".into());
                    active_fail_zh = Some("僵化征募受阻：高自主倾向社会抗拒硬性集权服从，建议引入任务式指挥与荣誉激励。".into());
                    primary_kpi_bp = (7_500 + enlist_share_bp / 3).clamp(6_500, 9_400) as u16;
                } else if !has_honor && enlist_share_bp < 3_500 {
                    active_fail_id = Some("recruitment_shortfall".into());
                    active_fail_zh = Some("兵源吸引力不足：缺少军人荣誉谱系，适龄青年自愿从军率偏低。".into());
                    primary_kpi_bp = (8_200 + enlist_share_bp / 3).clamp(7_000, 9_600) as u16;
                } else {
                    primary_kpi_bp = (9_800 + enlist_share_bp / 3 + if has_task_cmd { 1_000 } else { 0 }).clamp(9_500, 14_000) as u16;
                }
            }
            InstitutionDomain::FiscalAndAdministration => {
                let has_aud = bp.method_dag.has_method("cross_audit");
                let has_escrow = bp.method_dag.has_method("escrow_milestone");
                let op_planets = op_planets_by_pol.get(&pid).copied().unwrap_or(0);
                exp_add = (op_planets * 35).clamp(40, max_exp_per_mo);

                if !has_aud {
                    active_fail_id = Some("governor_skim".into());
                    active_fail_zh = Some("税款跑冒滴漏警报：地方行政缺乏独立交叉审计，边疆财政透明度偏低。".into());
                    primary_kpi_bp = 8_300;
                } else if !has_escrow {
                    active_fail_id = Some("telemetry_sycophancy".into());
                    active_fail_zh = Some("奏报失真警报：缺乏分期托管考核，地方易报喜不报忧。".into());
                    primary_kpi_bp = 9_200;
                } else {
                    primary_kpi_bp = (11_200 + agg.screening_bp / 10).clamp(10_200, 13_800) as u16;
                    secondary_raw = op_planets;
                }
            }
            _ => {}
        }

        // Update link maturities, series reliability & domain telemetry
        let mut series_acc = BP_SCALE;
        if let Some(ps) = world.society.polities.get_mut(&pid) {
            let ver_exp_map = ps.version_link_exposures.entry(bp.version_id.clone()).or_default();
            let mut worst_rel = 10_001u16;
            let mut worst_id = String::new();
            let mut worst_zh = String::new();

            if let Some(rt) = ps.institution_runtimes.get_mut(&rt_id) {
                for lk in &mut rt.links {
                    let e_slot = ver_exp_map.entry(lk.link_id.clone()).or_insert(0);
                    *e_slot = e_slot.saturating_add(exp_add.min(max_exp_per_mo));
                    lk.exposure_accumulated = *e_slot;
                    lk.verified_batches = lk.verified_batches.saturating_add(1);
                    let m_q = if lk.method_mounted {
                        i64::from(unlocked.get(&lk.required_method_id).copied().unwrap_or(base_q as u16))
                    } else {
                        4_200
                    };
                    lk.maturity_bp = compute_link_maturity_bp(*e_slot, 1_100, m_floor, m_ceil);
                    lk.capability_bp = m_q.min(staff_adeq).min(admin_cap).clamp(1_500, 10_000) as u16;
                    lk.reliability_bp = div_trunc_zero(i128::from(lk.maturity_bp) * i128::from(lk.capability_bp), BP_SCALE).clamp(0, BP_SCALE) as u16;
                    series_acc = div_trunc_zero(series_acc * i128::from(lk.reliability_bp), BP_SCALE);
                    if lk.reliability_bp < worst_rel {
                        worst_rel = lk.reliability_bp;
                        worst_id = lk.link_id.clone();
                        worst_zh = if !lk.method_mounted {
                            format!("缺配套方法（{}可靠度仅{}%）", lk.label_zh, lk.reliability_bp / 100)
                        } else {
                            format!("{}（可靠度{}%）", lk.label_zh, lk.reliability_bp / 100)
                        };
                    }
                }
                rt.series_reliability_bp = series_acc.clamp(0, BP_SCALE) as u16;
                rt.bottleneck_link_id = worst_id;
                rt.bottleneck_reason_zh = worst_zh;
                rt.last_failure_diagnosis_zh = active_fail_zh.clone();
                if is_pilot && world.clock.day >= rt.completes_day {
                    rt.lifecycle = InstitutionLifecycle::Retired;
                    rt.unsettled_max_liability_cr = 0;
                    notes.push(format!(
                        "制度试点【{}】期满结项（串联可靠度 {}%）。",
                        bp.name_zh,
                        rt.series_reliability_bp / 100
                    ));
                }
            }

            let target_tel = match dom {
                InstitutionDomain::CorporateGovernance => &mut ps.corporate_governance_telemetry,
                InstitutionDomain::MilitaryOrganization => &mut ps.military_organization_telemetry,
                InstitutionDomain::FiscalAndAdministration => &mut ps.fiscal_administration_telemetry,
                _ => continue,
            };
            let prev_mo = target_tel.months_operating;
            *target_tel = DomainInstitutionalTelemetry {
                active_version_id: Some(bp.version_id.clone()),
                series_reliability_bp: series_acc.clamp(0, BP_SCALE) as u16,
                primary_kpi_bp,
                secondary_metric_raw: secondary_raw,
                active_failure_mode_id: active_fail_id,
                active_failure_zh: active_fail_zh,
                months_operating: prev_mo.saturating_add(1),
            };
        }
    }

    Ok(notes)
}

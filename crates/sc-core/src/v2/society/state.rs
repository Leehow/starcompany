//! Authoritative pure-integer state structures for StarCompany Lord Social Science,
//! Living 4-Layer Ideology Ecosystem, Social Academy, Unified Residual Equity / Capital Compact,
//! Composable Royal Council Chamber, Ceremonial Wings, and Ascension-Crisis Intents.
//!
//! Hard Engineering Invariants:
//! - 100% pure-integer arithmetic (`Milli(i64)`, `i64`, `i128`, `u16`/`u32` bp), ZERO floats.
//! - Deterministic `BTreeMap` / `BTreeSet` ONLY (ZERO `HashMap` / `HashSet`).
//! - 100% backward-compatible with legacy saves (`#[serde(default)]` on all new fields).

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use crate::milli::Milli;
use crate::v2::rebellion_regime::RegimeKind;
use crate::v2::types::{
    fnv1a64, AccountId, CharId, FirmSector, HouseId, PlanetId, PolityId, SystemId,
};

// ============================= 1. Four-Stratum Natural-Person Conservation =============================

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CivilStratum {
    Unskilled,
    Literate,
    Skilled,
    Researcher,
}

impl CivilStratum {
    pub const ALL: [Self; 4] = [
        Self::Unskilled,
        Self::Literate,
        Self::Skilled,
        Self::Researcher,
    ];

    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "unskilled" | "labor" | "laborer" => Some(Self::Unskilled),
            "literate" | "burgher" => Some(Self::Literate),
            "skilled" | "technician" | "tech" => Some(Self::Skilled),
            "researcher" | "scholar" => Some(Self::Researcher),
            _ => None,
        }
    }

    pub fn zh_name(self) -> &'static str {
        match self {
            Self::Unskilled => "普通劳工",
            Self::Literate => "识字劳动者",
            Self::Skilled => "高级技工",
            Self::Researcher => "科研学者",
        }
    }
}

/// Strictly non-negative natural-person counts summing to the owner's conserved headcount.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct StratumVector {
    pub unskilled: i64,
    pub literate: i64,
    pub skilled: i64,
    pub researcher: i64,
}

impl StratumVector {
    #[inline]
    pub fn total(&self) -> i64 {
        self.unskilled
            .saturating_add(self.literate)
            .saturating_add(self.skilled)
            .saturating_add(self.researcher)
    }

    #[inline]
    pub fn get(&self, s: CivilStratum) -> i64 {
        match s {
            CivilStratum::Unskilled => self.unskilled,
            CivilStratum::Literate => self.literate,
            CivilStratum::Skilled => self.skilled,
            CivilStratum::Researcher => self.researcher,
        }
    }

    #[inline]
    pub fn get_mut(&mut self, s: CivilStratum) -> &mut i64 {
        match s {
            CivilStratum::Unskilled => &mut self.unskilled,
            CivilStratum::Literate => &mut self.literate,
            CivilStratum::Skilled => &mut self.skilled,
            CivilStratum::Researcher => &mut self.researcher,
        }
    }

    #[inline]
    pub fn add_assign(&mut self, other: StratumVector) {
        self.unskilled = self.unskilled.saturating_add(other.unskilled);
        self.literate = self.literate.saturating_add(other.literate);
        self.skilled = self.skilled.saturating_add(other.skilled);
        self.researcher = self.researcher.saturating_add(other.researcher);
    }

    pub fn literate_plus_bp(&self) -> u16 {
        let tot = self.total();
        if tot <= 0 {
            return 0;
        }
        let lit = self.literate + self.skilled + self.researcher;
        ((i128::from(lit) * 10_000) / i128::from(tot)).clamp(0, 10_000) as u16
    }

    pub fn skilled_plus_bp(&self) -> u16 {
        let tot = self.total();
        if tot <= 0 {
            return 0;
        }
        let sk = self.skilled + self.researcher;
        ((i128::from(sk) * 10_000) / i128::from(tot)).clamp(0, 10_000) as u16
    }

    pub fn unskilled_bp(&self) -> u16 {
        let tot = self.total();
        if tot <= 0 {
            return 0;
        }
        ((i128::from(self.unskilled) * 10_000) / i128::from(tot)).clamp(0, 10_000) as u16
    }
}

/// Sidecar ledger conserving skill composition across civilian planets, training cohorts,
/// naval/ground reserves, and embarked ship cohorts (`sum == total conserved persons`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct StrataLedger {
    pub planet_civilians: BTreeMap<PlanetId, StratumVector>,
    pub planet_military_pools: BTreeMap<PlanetId, StratumVector>,
    pub ship_embarked: BTreeMap<String, StratumVector>,
    pub last_month_promotions: BTreeMap<PlanetId, [i64; 3]>,
}

// ============================= 2. Living 4-Layer Ideology Ecosystem =============================

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SocialLayer {
    OntologyFaith,
    CultureEpistemology,
    PoliticalIdeology,
    InstitutionalDecree,
}

impl SocialLayer {
    pub const ALL: [Self; 4] = [
        Self::OntologyFaith,
        Self::CultureEpistemology,
        Self::PoliticalIdeology,
        Self::InstitutionalDecree,
    ];

    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "ontology_faith" | "l1" | "faith" => Some(Self::OntologyFaith),
            "culture_epistemology" | "l2" | "culture" => Some(Self::CultureEpistemology),
            "political_ideology" | "l3" | "ideology" => Some(Self::PoliticalIdeology),
            "institutional_decree" | "l4" | "decree" => Some(Self::InstitutionalDecree),
            _ => None,
        }
    }

    pub fn key(self) -> &'static str {
        match self {
            Self::OntologyFaith => "ontology_faith",
            Self::CultureEpistemology => "culture_epistemology",
            Self::PoliticalIdeology => "political_ideology",
            Self::InstitutionalDecree => "institutional_decree",
        }
    }

    pub fn zh_name(self) -> &'static str {
        match self {
            Self::OntologyFaith => "信仰与世界观基座 (L1)",
            Self::CultureEpistemology => "文化与求知传统 (L2)",
            Self::PoliticalIdeology => "政治意识形态 (L3)",
            Self::InstitutionalDecree => "治理政令执行层 (L4)",
        }
    }
}

/// Immutable, canonical-hash-deduplicated social practice version (supports clause-based grafting).
/// New versions NEVER inherit old pilot reports!
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PracticeVersion {
    pub version_id: String,
    pub base_practice_id: String,
    pub layer: SocialLayer,
    pub label_zh: String,
    /// Canonical sorted list of clause amendments (e.g. `employer_night_shift_stipend`).
    #[serde(default)]
    pub amendments: Vec<String>,
    #[serde(default)]
    pub exclusive_group: String,
    pub created_month: u32,
}

impl PracticeVersion {
    pub fn canonical_id(base_practice_id: &str, amendments: &[String]) -> String {
        let mut sorted: Vec<String> = amendments
            .iter()
            .map(|s| s.trim().to_ascii_lowercase())
            .filter(|s| !s.is_empty())
            .collect();
        sorted.sort();
        sorted.dedup();
        if sorted.is_empty() {
            base_practice_id.to_string()
        } else {
            let joined = format!("{}::{}", base_practice_id, sorted.join("+"));
            let h = fnv1a64(joined.as_bytes());
            format!("{base_practice_id}@v{:08x}", (h & 0xffff_ffff) as u32)
        }
    }
}

/// Per-planet sparse adoption record with exact signed `i128` division remainders preventing deep-layer freeze.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct AdoptionEntry {
    /// Current adoption share `0..=10_000 bp`.
    pub x_bp: u16,
    /// Current resistance share `0..=10_000 bp`.
    pub r_bp: u16,
    /// Last realized material/institutional fulfillment `0..=10_000 bp`.
    pub f_bp: u16,
    /// Signed fractional numerator remainder for `x_bp` (`|rem_x| < B^4 * tau`).
    pub rem_x: i128,
    /// Signed fractional numerator remainder for `r_bp` (`|rem_r| < B * tau_r`).
    pub rem_r: i128,
    /// Emergent grassroots spark `0..=1_000 bp`.
    pub spark_bp: u16,
    /// Consecutive zero-activity dormant months (pruned only after `>= dormant_prune_months`).
    pub dormant_months: u8,
    /// Primary resisting stratum/group identifier for zero-mental-math UI explanations.
    pub primary_resistor: String,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum PolicyScope {
    EmpireWide,
    CapitalCore,
    PeripheryFiefs,
    Planet { planet_id: PlanetId },
}

impl PolicyScope {
    pub fn parse(kind: &str, planet_id: Option<PlanetId>) -> Option<Self> {
        match kind.trim().to_ascii_lowercase().as_str() {
            "empire_wide" | "empire" | "all" => Some(Self::EmpireWide),
            "capital_core" | "capital" => Some(Self::CapitalCore),
            "periphery_fiefs" | "periphery" => Some(Self::PeripheryFiefs),
            "planet" => planet_id.map(|planet_id| Self::Planet { planet_id }),
            _ => None,
        }
    }

    pub fn applies_to_planet(&self, planet_id: &str, capital_planet_id: &str, is_fief: bool) -> bool {
        match self {
            Self::EmpireWide => true,
            Self::CapitalCore => planet_id == capital_planet_id,
            Self::PeripheryFiefs => planet_id != capital_planet_id && is_fief,
            Self::Planet { planet_id: target } => planet_id == target,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SteerPosture {
    Catalyze,
    Neutral,
    Suppress,
    EnactDecree,
    Suspend,
}

impl SteerPosture {
    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "catalyze" => Some(Self::Catalyze),
            "neutral" => Some(Self::Neutral),
            "suppress" => Some(Self::Suppress),
            "enact_decree" | "enact" => Some(Self::EnactDecree),
            "suspend" => Some(Self::Suspend),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Catalyze => "catalyze",
            Self::Neutral => "neutral",
            Self::Suppress => "suppress",
            Self::EnactDecree => "enact_decree",
            Self::Suspend => "suspend",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SteerOrder {
    pub version_id: String,
    pub posture: SteerPosture,
    pub scope: PolicyScope,
    pub monthly_budget_cap: Milli,
    pub enacted_month: u32,
}

/// Quarterly strategic directive arbitrating monthly sovereign & local AI actions.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct StrategicDirective {
    pub revision: u32,
    pub focus: String,
    pub pending_focus: String,
    pub pending_wins: u8,
    pub steer_practice_id: String,
    pub target_media_share_bp: u16,
    pub prefer_capital_compact: bool,
    pub last_eval_month: u32,
    pub last_charter_amend_month: u32,
    pub last_compact_offer_month: u32,
}

// ============================= 3. Social Academy (Survey / Pilot / Diagnostic Card) =============================

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum SurveyTarget {
    DomesticPlanet { planet_id: PlanetId },
    ForeignTradePartner { polity_id: PolityId },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SurveyRecord {
    pub survey_id: String,
    pub target: SurveyTarget,
    pub focus_strata: Vec<CivilStratum>,
    pub budget: Milli,
    pub started_day: u64,
    pub completes_day: u64,
    pub completed: bool,
    pub discovered_sparks: Vec<String>,
    pub summary_zh: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum PilotDesignMode {
    WithinPlanetCohortSplit,
    CrossPlanetMatched { control_planet_id: Option<PlanetId> },
    SinglePlanetDescriptive,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PilotEvidenceGrade {
    WithinPlanetSplit,
    CrossPlanetDiD,
    DescriptiveOnly,
    Confounded,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiagnosticActionBtn {
    pub label_zh: String,
    pub command_type: String,
    pub args_hint_json: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct DiagnosticCard {
    pub headline_zh: String,
    pub green_zh: String,
    pub red_zh: String,
    pub amber_zh: String,
    pub white_zh: String,
    pub evidence_grade: String,
    pub actions: Vec<DiagnosticActionBtn>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ActivePilot {
    pub pilot_id: String,
    pub version_id: String,
    pub bundle_hash: String,
    pub treatment_planet_id: PlanetId,
    pub control_planet_id: Option<PlanetId>,
    pub mode: PilotDesignMode,
    pub escrowed_budget: Milli,
    pub spent_budget: Milli,
    pub started_day: u64,
    pub completes_day: u64,
    pub months_total: u8,
    pub baseline_skilled: i64,
    pub baseline_control_skilled: i64,
    pub baseline_adoption_bp: u16,
    pub baseline_control_adoption_bp: u16,
    pub baseline_unrest_bp: i64,
    pub confounded_reason: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PilotReport {
    pub pilot_id: String,
    pub version_id: String,
    pub treatment_planet_id: PlanetId,
    pub completed_month: u32,
    pub evidence_grade: PilotEvidenceGrade,
    pub did_skilled_delta: i64,
    pub did_adoption_delta_bp: i32,
    pub observed_resist_bp: u16,
    pub card: DiagnosticCard,
}

// ============================= 4. Composable Royal Council Chamber & Ceremonial Wings =============================

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ExecutiveSource {
    Crown,
    Cabinet,
    Assembly,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MinisterSource {
    Court,
    Hereditary,
    Merit,
    Majority,
    Machine,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ChamberFranchise {
    NobleHouses,
    EstatesTripartite,
    LiterateCitizens,
    IndustrialGuilds,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SpeakerRole {
    Crown,
    Procedural,
    Chancellor,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AuthorityActor {
    Crown,
    Cabinet,
    Assembly,
    None,
}

/// Bitmask constants for `DomainMask(u32)` governance domains.
pub mod domain_bits {
    pub const LOCAL_CIVIC: u32 = 1 << 0;
    pub const TAX_BUDGET: u32 = 1 << 1;
    pub const WAR_PEACE: u32 = 1 << 2;
    pub const MINISTER_APPOINT: u32 = 1 << 3;
    pub const CHARTER_AMEND: u32 = 1 << 4;
    pub const FEUDAL_FIEFS: u32 = 1 << 5;
    pub const SHIPYARD_REGULATION: u32 = 1 << 6;
    pub const ALL_DOMAINS: u32 = LOCAL_CIVIC
        | TAX_BUDGET
        | WAR_PEACE
        | MINISTER_APPOINT
        | CHARTER_AMEND
        | FEUDAL_FIEFS
        | SHIPYARD_REGULATION;
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MinisterSeat {
    pub seat_id: String,
    pub title_zh: String,
    pub domain_mask: u32,
    pub source: MinisterSource,
    /// True only when the minister holds real autonomous execution discretion (otherwise no +1 channel!).
    pub has_discretion: bool,
    /// Unique holder identifier (`house:<id>`, `gov:<id>`, `notable:<id>`, `crown`, `machine_node`).
    pub holder_id: Option<String>,
    pub holder_name_zh: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChamberSpec {
    pub chamber_id: String,
    pub name_zh: String,
    pub franchise: ChamberFranchise,
    pub domain_mask: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AuthorityRule {
    pub domain_bit: u32,
    pub propose: AuthorityActor,
    pub approve: AuthorityActor,
    pub execute: AuthorityActor,
    pub veto: AuthorityActor,
    pub veto_timeout_months: u8,
}

/// Static constitutional charter — zero hardcoded regime enums; all regimes emerge from composition!
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct CouncilCharter {
    pub revision: u32,
    pub executive_source: ExecutiveSource,
    pub speaker_role: SpeakerRole,
    pub minister_seats: Vec<MinisterSeat>,
    pub chambers: Vec<ChamberSpec>,
    pub authority_rules: Vec<AuthorityRule>,
    pub open_procurement_mandate: bool,
}

impl Default for CouncilCharter {
    fn default() -> Self {
        Self::feudal_autocracy_default()
    }
}

impl CouncilCharter {
    pub fn feudal_autocracy_default() -> Self {
        Self {
            revision: 1,
            executive_source: ExecutiveSource::Crown,
            speaker_role: SpeakerRole::Crown,
            minister_seats: Vec::new(),
            chambers: Vec::new(),
            authority_rules: vec![
                AuthorityRule {
                    domain_bit: domain_bits::LOCAL_CIVIC,
                    propose: AuthorityActor::Crown,
                    approve: AuthorityActor::Crown,
                    execute: AuthorityActor::Crown,
                    veto: AuthorityActor::None,
                    veto_timeout_months: 0,
                },
                AuthorityRule {
                    domain_bit: domain_bits::TAX_BUDGET,
                    propose: AuthorityActor::Crown,
                    approve: AuthorityActor::Crown,
                    execute: AuthorityActor::Crown,
                    veto: AuthorityActor::None,
                    veto_timeout_months: 0,
                },
                AuthorityRule {
                    domain_bit: domain_bits::WAR_PEACE,
                    propose: AuthorityActor::Crown,
                    approve: AuthorityActor::Crown,
                    execute: AuthorityActor::Crown,
                    veto: AuthorityActor::None,
                    veto_timeout_months: 0,
                },
                AuthorityRule {
                    domain_bit: domain_bits::FEUDAL_FIEFS,
                    propose: AuthorityActor::Crown,
                    approve: AuthorityActor::Crown,
                    execute: AuthorityActor::Crown,
                    veto: AuthorityActor::None,
                    veto_timeout_months: 0,
                },
                AuthorityRule {
                    domain_bit: domain_bits::CHARTER_AMEND,
                    propose: AuthorityActor::Crown,
                    approve: AuthorityActor::Crown,
                    execute: AuthorityActor::Crown,
                    veto: AuthorityActor::None,
                    veto_timeout_months: 0,
                },
            ],
            open_procurement_mandate: false,
        }
    }

    pub fn parliamentary_republic_default() -> Self {
        Self {
            revision: 1,
            executive_source: ExecutiveSource::Assembly,
            speaker_role: SpeakerRole::Chancellor,
            minister_seats: vec![
                MinisterSeat {
                    seat_id: "chancellor_finance".into(),
                    title_zh: "财政与内政首辅".into(),
                    domain_mask: domain_bits::LOCAL_CIVIC | domain_bits::TAX_BUDGET,
                    source: MinisterSource::Majority,
                    has_discretion: true,
                    holder_id: Some("assembly_majority".into()),
                    holder_name_zh: Some("议会多数党团".into()),
                },
                MinisterSeat {
                    seat_id: "minister_academy".into(),
                    title_zh: "文教与社会尚书".into(),
                    domain_mask: domain_bits::LOCAL_CIVIC,
                    source: MinisterSource::Majority,
                    has_discretion: true,
                    holder_id: Some("assembly_civic_chair".into()),
                    holder_name_zh: Some("文教委员会主席".into()),
                },
            ],
            chambers: vec![
                ChamberSpec {
                    chamber_id: "civic_assembly".into(),
                    name_zh: "星际公民议会".into(),
                    franchise: ChamberFranchise::LiterateCitizens,
                    domain_mask: domain_bits::ALL_DOMAINS,
                },
                ChamberSpec {
                    chamber_id: "industrial_council".into(),
                    name_zh: "产业法团议院".into(),
                    franchise: ChamberFranchise::IndustrialGuilds,
                    domain_mask: domain_bits::TAX_BUDGET
                        | domain_bits::SHIPYARD_REGULATION
                        | domain_bits::LOCAL_CIVIC,
                },
            ],
            authority_rules: vec![
                AuthorityRule {
                    domain_bit: domain_bits::LOCAL_CIVIC,
                    propose: AuthorityActor::Assembly,
                    approve: AuthorityActor::Assembly,
                    execute: AuthorityActor::Cabinet,
                    veto: AuthorityActor::None,
                    veto_timeout_months: 2,
                },
                AuthorityRule {
                    domain_bit: domain_bits::TAX_BUDGET,
                    propose: AuthorityActor::Cabinet,
                    approve: AuthorityActor::Assembly,
                    execute: AuthorityActor::Cabinet,
                    veto: AuthorityActor::None,
                    veto_timeout_months: 2,
                },
                AuthorityRule {
                    domain_bit: domain_bits::WAR_PEACE,
                    propose: AuthorityActor::Cabinet,
                    approve: AuthorityActor::Assembly,
                    execute: AuthorityActor::Cabinet,
                    veto: AuthorityActor::None,
                    veto_timeout_months: 2,
                },
                AuthorityRule {
                    domain_bit: domain_bits::FEUDAL_FIEFS,
                    propose: AuthorityActor::Assembly,
                    approve: AuthorityActor::Assembly,
                    execute: AuthorityActor::Cabinet,
                    veto: AuthorityActor::None,
                    veto_timeout_months: 2,
                },
                AuthorityRule {
                    domain_bit: domain_bits::SHIPYARD_REGULATION,
                    propose: AuthorityActor::Cabinet,
                    approve: AuthorityActor::Assembly,
                    execute: AuthorityActor::Cabinet,
                    veto: AuthorityActor::None,
                    veto_timeout_months: 2,
                },
                AuthorityRule {
                    domain_bit: domain_bits::CHARTER_AMEND,
                    propose: AuthorityActor::Assembly,
                    approve: AuthorityActor::Assembly,
                    execute: AuthorityActor::Cabinet,
                    veto: AuthorityActor::None,
                    veto_timeout_months: 2,
                },
            ],
            open_procurement_mandate: true,
        }
    }

    pub fn from_legacy_regime(kind: RegimeKind) -> Self {
        match kind {
            RegimeKind::FeudalEmpire => Self::feudal_autocracy_default(),
            RegimeKind::ParliamentaryRepublic => Self::parliamentary_republic_default(),
        }
    }

    /// Structural compile-time validator rejecting impossible or deadlocked charters.
    pub fn validate(&self) -> Result<(), String> {
        let has_chambers = !self.chambers.is_empty();
        let has_cabinet = !self.minister_seats.is_empty();
        if self.executive_source == ExecutiveSource::Assembly && !has_chambers {
            return Err("请先开启议会，再交由议会执政".into());
        }
        if self.executive_source == ExecutiveSource::Cabinet && !has_cabinet {
            return Err("请先增设大臣，再交由内阁执政".into());
        }
        for seat in &self.minister_seats {
            if seat.source == MinisterSource::Majority && !has_chambers {
                return Err(format!(
                    "{} 由多数派推举，请先开启议会",
                    seat.title_zh
                ));
            }
        }
        for rule in &self.authority_rules {
            let actors = [rule.propose, rule.approve, rule.execute, rule.veto];
            for actor in actors {
                if actor == AuthorityActor::Assembly && !has_chambers {
                    return Err("分域权责需要议会，请先开院".into());
                }
                if actor == AuthorityActor::Cabinet && !has_cabinet {
                    return Err("分域权责需要内阁，请先增设大臣".into());
                }
            }
        }
        Ok(())
    }

    /// Check whether a governance domain currently requires Assembly approval.
    pub fn domain_requires_assembly_approval(&self, domain_bit: u32) -> bool {
        if self.chambers.is_empty() {
            return false;
        }
        self.authority_rules
            .iter()
            .any(|r| r.domain_bit == domain_bit && r.approve == AuthorityActor::Assembly)
    }

    /// Derived display name (zero hardcoded regime enums — purely inferred from composition!).
    pub fn emergent_title_zh(&self, is_living_deity: bool, has_machine_coprocessor: bool) -> String {
        if self.chambers.is_empty() && self.minister_seats.is_empty() {
            if is_living_deity {
                return "神权活神独裁帝国".into();
            }
            if has_machine_coprocessor {
                return "中枢算法独裁帝国".into();
            }
            return "皇权亲政独裁制".into();
        }
        if self.chambers.is_empty() {
            let all_noble = self
                .minister_seats
                .iter()
                .all(|s| s.source == MinisterSource::Hereditary);
            if all_noble {
                return "大贵族御前内阁制".into();
            }
            return "皇权责任内阁制".into();
        }
        if self.executive_source == ExecutiveSource::Assembly {
            return "议会共和宪政体".into();
        }
        let has_citizens = self
            .chambers
            .iter()
            .any(|c| c.franchise == ChamberFranchise::LiterateCitizens);
        let has_nobles = self
            .chambers
            .iter()
            .any(|c| matches!(c.franchise, ChamberFranchise::NobleHouses | ChamberFranchise::EstatesTripartite));
        if has_citizens && has_nobles {
            "君主立宪两院制".into()
        } else if has_nobles {
            "贵族等级三级会议制".into()
        } else {
            "君主立宪公民议会制".into()
        }
    }

    /// Backward-compatible derived `RegimeKind` for legacy callers.
    pub fn derived_regime_kind(&self) -> RegimeKind {
        if self.executive_source == ExecutiveSource::Assembly
            && self.domain_requires_assembly_approval(domain_bits::WAR_PEACE)
            && self.domain_requires_assembly_approval(domain_bits::TAX_BUDGET)
        {
            RegimeKind::ParliamentaryRepublic
        } else {
            RegimeKind::FeudalEmpire
        }
    }
}

/// Deterministic lagged/sycophancy telemetry report per planet (never leaks secret `UndergroundPact`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct PlanetTelemetryReport {
    pub observed_day: u64,
    pub lag_months: u8,
    pub source: String,
    pub reported_unrest_bp: i64,
    pub reported_skim_milli: i64,
    pub reported_foreign_meme_bp: u16,
    pub sycophancy_masked: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StandingShortageCase {
    pub planet_id: PlanetId,
    pub resource_id: String,
    pub shortage_bp: u16,
    pub consecutive_months: u16,
    pub auto_handled: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ContingencyRule {
    pub rule_index: u8,
    pub commodity_id: String,
    pub threshold_shortage_bp: u16,
    pub max_monthly_spend: Milli,
    pub enabled: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExecutionChannelTask {
    pub task_id: String,
    pub owner_channel: String, // "crown" or minister seat_id
    pub kind: String,
    pub target_id: String,
    pub completes_day: u64,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct CouncilRuntime {
    pub crown_channels_total: u8,
    pub minister_channels_total: u8,
    pub silicon_coprocessor_online: bool,
    pub active_tasks: Vec<ExecutionChannelTask>,
    pub telemetry_by_planet: BTreeMap<PlanetId, PlanetTelemetryReport>,
    pub standing_cases: Vec<StandingShortageCase>,
    pub contingency_rules: Vec<ContingencyRule>,
    pub committee_enacted_this_month: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NotableArchetype {
    EcclesiasticalHead,
    GrandPhilosopher,
    LaureateOfLetters,
    ChiefSavant,
    MasterArtisan,
}

impl NotableArchetype {
    pub const LAUREATES: [Self; 4] = [
        Self::GrandPhilosopher,
        Self::LaureateOfLetters,
        Self::ChiefSavant,
        Self::MasterArtisan,
    ];

    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "ecclesiastical_head" | "prelate" | "sanctum" => Some(Self::EcclesiasticalHead),
            "grand_philosopher" | "philosopher" => Some(Self::GrandPhilosopher),
            "laureate_of_letters" | "writer" | "letters" => Some(Self::LaureateOfLetters),
            "chief_savant" | "scientist" | "savant" => Some(Self::ChiefSavant),
            "master_artisan" | "artist" | "artisan" => Some(Self::MasterArtisan),
            _ => None,
        }
    }

    pub fn zh_title(self) -> &'static str {
        match self {
            Self::EcclesiasticalHead => "至高大祭司",
            Self::GrandPhilosopher => "首席大哲学家",
            Self::LaureateOfLetters => "桂冠大文学家",
            Self::ChiefSavant => "皇家大科学家",
            Self::MasterArtisan => "绝世大艺术家",
        }
    }
}

/// Lightweight bounded notable character (`<= 12` active per polity; references existing pop/house, zero pop cloning!).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NotableCharacter {
    pub id: CharId,
    pub name_zh: String,
    pub archetype: NotableArchetype,
    pub origin_planet_id: PlanetId,
    pub aligned_practice_id: String,
    pub skill_bp: u16,
    pub age_months: u16,
    pub emigrated_to: Option<PolityId>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum CeremonialSeatState {
    #[default]
    Vacant,
    Appointed {
        char_id: CharId,
        name_zh: String,
        skill_bp: u16,
        aligned_practice_id: String,
    },
    /// *The Great Dictator* self-crowning mode: Sovereign personally hoards this title!
    SelfHeldCrown,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct CeremonialWings {
    pub sanctum_unlocked: bool,
    pub laureate_hall_unlocked: bool,
    pub ecclesiastical_seat: CeremonialSeatState,
    pub living_deity_proclaimed: bool,
    pub laureate_seats: BTreeMap<NotableArchetype, CeremonialSeatState>,
    pub notable_pool: Vec<NotableCharacter>,
    pub archived_notables_count: u32,
    pub last_self_crown_mode: String,
    pub cumulative_brain_drain_persons: i64,
    #[serde(default)]
    pub last_cult_zeal_bp: u16,
    #[serde(default)]
    pub last_satire_spark_bp: u16,
}

impl CeremonialWings {
    pub fn self_held_title_count(&self) -> u32 {
        let mut count = 0u32;
        if matches!(self.ecclesiastical_seat, CeremonialSeatState::SelfHeldCrown) {
            count += 1;
        }
        if self.living_deity_proclaimed {
            count += 1;
        }
        for seat in self.laureate_seats.values() {
            if matches!(seat, CeremonialSeatState::SelfHeldCrown) {
                count += 1;
            }
        }
        count
    }

    /// Dynamic Sovereign grand title printed across Diplomacy & Corp procurement headers!
    pub fn sovereign_grand_title_zh(&self, base_title: &str) -> String {
        let mut parts: Vec<&str> = vec![base_title];
        if self.living_deity_proclaimed {
            parts.push("人民的活体真神");
        } else if matches!(self.ecclesiastical_seat, CeremonialSeatState::SelfHeldCrown) {
            parts.push("至高大祭司");
        }
        for arch in NotableArchetype::LAUREATES {
            if matches!(self.laureate_seats.get(&arch), Some(CeremonialSeatState::SelfHeldCrown)) {
                parts.push(arch.zh_title());
            }
        }
        parts.join(" · ")
    }
}

// ============================= 5. Unified Residual Equity Registry & Capital Compact =============================

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct FirmEquityKey {
    pub firm_id: String,
    pub generation: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum CompactBeneficiary {
    NobleHouse { house_id: HouseId },
    /// Governors bind to the provincial office seat so retiring governors cannot arbitrage sweeteners!
    ProvincialSeat { planet_id: PlanetId },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CompactInviteSpec {
    pub beneficiary_kind: String, // "noble_house" | "provincial_seat"
    pub target_id: String,
    pub residual_bp: u16,
    pub priority_cap_bp: u16,
    #[serde(default)]
    pub sweetener_cr: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CompactClaim {
    pub compact_id: String,
    pub beneficiary: CompactBeneficiary,
    pub residual_bp: u16,
    pub priority_cap_bp: u16,
    pub expiry_month: u32,
    pub forfeited: bool,
    pub purchase_price: Milli,
    pub monthly_sweetener: Milli,
    pub sweetener_months_left: u8,
    pub sweetener_granted_once: bool,
    pub last_dividend_paid: Milli,
    pub last_compliance_decision: String,
}

/// Single authoritative residual-equity ownership ledger per `(FirmId, Generation)`.
/// Hard Invariant: `local_patrimony_bp + sum(active compact residual_bp) + household_residual_bp == 10_000`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ResidualEquityBook {
    pub planet_id: PlanetId,
    pub local_patrimony_house: Option<HouseId>,
    pub local_patrimony_bp: u16,
    pub compact_claims: Vec<CompactClaim>,
    pub household_residual_bp: u16,
    pub last_dividend_month: Option<u32>,
}

impl Default for ResidualEquityBook {
    fn default() -> Self {
        Self {
            planet_id: String::new(),
            local_patrimony_house: None,
            local_patrimony_bp: 0,
            compact_claims: Vec::new(),
            household_residual_bp: 10_000,
            last_dividend_month: None,
        }
    }
}

impl ResidualEquityBook {
    pub fn active_compact_bp(&self) -> u32 {
        self.compact_claims
            .iter()
            .filter(|c| !c.forfeited)
            .map(|c| u32::from(c.residual_bp))
            .sum()
    }

    pub fn active_priority_cap_bp(&self) -> u32 {
        self.compact_claims
            .iter()
            .filter(|c| !c.forfeited)
            .map(|c| u32::from(c.priority_cap_bp))
            .sum()
    }

    pub fn verify_invariant(&self) -> Result<(), String> {
        let sum = u32::from(self.local_patrimony_bp)
            + self.active_compact_bp()
            + u32::from(self.household_residual_bp);
        if sum != 10_000 {
            return Err(format!(
                "ResidualEquityBook invariant violated on {}: local={} + compact={} + hh={} = {} != 10000",
                self.planet_id,
                self.local_patrimony_bp,
                self.active_compact_bp(),
                self.household_residual_bp,
                sum
            ));
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CapitalCompactRecord {
    pub compact_id: String,
    pub polity_id: PolityId,
    pub monopoly_sectors: Vec<FirmSector>,
    pub preferred_pool_cap_bp: u16,
    pub governor_rebate_bp: u16,
    pub periphery_labor_attachment: bool,
    pub customs_ideology_quarantine: bool,
    pub created_month: u32,
    pub expiry_month: u32,
    pub active: bool,
    pub signatory_planets: BTreeSet<PlanetId>,
    pub signatory_houses: BTreeSet<HouseId>,
}

// ============================= 6. Ascension Signals & Causal Wild Crisis Intents =============================

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AscensionCrisisStage {
    #[default]
    Dormant,
    Rumor,
    OutbreakIntentQueued,
    OutbreakActive,
    Contained,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct AscensionRouteState {
    pub route_id: String,
    pub label_zh: String,
    pub covered_layers: u8,
    pub tag_coverage_bp: u32,
    pub material_coverage_bp: u16,
    pub sustained_months: u16,
    pub eligible: bool,
    pub proclaimed: bool,
    pub proclaimed_month: Option<u32>,
    pub blowback_pressure_bp: u16,
    pub crisis_stage: AscensionCrisisStage,
    pub last_crisis_month: Option<u32>,
    pub blockers_zh: Vec<String>,
}

/// Strictly emitted into the unified Crisis Director (`wild_director.lua` + `crisis_budget.rs`) —
/// NEVER spawns fleets or bases directly!
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CrisisIntent {
    pub intent_id: String,
    pub route_id: String,
    pub wild_faction_id: String,
    pub source_polity_id: PolityId,
    pub target_system_id: SystemId,
    pub pressure_bp: u16,
    pub created_month: u32,
    pub consumed: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PhaseTransitionHook {
    pub polity_id: PolityId,
    pub route_id: String,
    pub triggered_month: u32,
    pub summary_zh: String,
}

// ============================= 7. Allowlisted Public SeatObservation (Compile-Time vtruth Firewall) =============================

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct PlanetPublicObs {
    pub planet_id: PlanetId,
    pub is_capital: bool,
    pub is_fief: bool,
    pub fief_house_id: Option<HouseId>,
    pub in_compact: bool,
    pub strata: StratumVector,
    pub media_afford_bp: u16,
    pub machinery_intensity_bp: u16,
    pub armaments_cover_bp: u16,
    pub food_surplus_bp: u16,
    pub skilled_shortage_persons: i64,
    pub reported_unrest_bp: i64,
    pub telemetry_lag_months: u8,
    pub top_practices: BTreeMap<String, u16>,
}

/// Public limits from the active room and the currently supplied crown.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CouncilChannelRules {
    pub crown: u8,
    pub max_crony: u8,
    pub max_total: u8,
    pub silicon_online: bool,
}

/// Strictly allowlisted public snapshot passed to `preview_society()` and `strategy_ai.lua`.
/// Physically excludes `WorldV2`, `Governor.greed_bp`, `death_month`, undetected `UndergroundPact`,
/// `cosmic_truth`, and `rng_secret`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct SeatObservation {
    pub polity_id: PolityId,
    pub day: u64,
    pub month: u32,
    pub treasury: Milli,
    pub at_war: bool,
    pub operational_planets: u32,
    pub avg_hops_milli: i64,
    pub border_threat_bp: u16,
    pub planets: BTreeMap<PlanetId, PlanetPublicObs>,
    pub known_versions: BTreeMap<String, PracticeVersion>,
    pub completed_surveys: Vec<SurveyRecord>,
    pub council_charter: CouncilCharter,
    pub channel_rules: CouncilChannelRules,
    pub living_deity: bool,
    pub contract_adoption_bp: i64,
    pub noble_public_retention: BTreeMap<HouseId, Milli>,
    pub foreign_trade_partners: BTreeSet<PolityId>,
    /// Publicly unlocked organizational methods (`method_id -> quality_bp`). Zero hidden truth!
    pub unlocked_methods: BTreeMap<String, u16>,
    /// Publicly accumulated exposure per canonical blueprint version & link (`version_id -> link_id -> exp`).
    pub version_link_exposures: BTreeMap<String, BTreeMap<String, i64>>,
    /// Publicly saved institutional blueprints for previewing pilots/enactments.
    pub institution_blueprints: BTreeMap<String, super::institutions::InstitutionVersion>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct SocietyPreview {
    pub ok: bool,
    pub card: DiagnosticCard,
    pub compact_acceptance_band_zh: Option<String>,
    pub charter_valid: Option<bool>,
    pub emergent_regime_zh: Option<String>,
    pub projected_crown_channels: Option<u8>,
    pub projected_minister_channels: Option<u8>,
    pub projected_total_channels: Option<u8>,
    pub projected_chambers_count: Option<usize>,
    pub opposition_bp: Option<u16>,
    pub triggers_crisis: Option<bool>,
    pub estimated_cost: Milli,
    pub warnings_zh: Vec<String>,
    pub institution_preview: Option<super::institutions::InstitutionCompilePreview>,
}

// ============================= 8. Top-Level Per-Polity & World Society Containers =============================

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct PolitySocietyState {
    pub polity_id: PolityId,
    pub dynasty_preference: String,
    pub practice_versions: BTreeMap<String, PracticeVersion>,
    /// Per-planet sparse adoption table (`planet_id -> version_id -> AdoptionEntry`).
    pub planet_adoptions: BTreeMap<PlanetId, BTreeMap<String, AdoptionEntry>>,
    /// Per-planet LightConsumer switchable `cultural_media` output share (`0..=8000 bp`).
    pub planet_media_share_bp: BTreeMap<PlanetId, u16>,
    /// Active Lord steering orders & L4 institutional decrees.
    pub steer_orders: BTreeMap<String, SteerOrder>,
    pub surveys: Vec<SurveyRecord>,
    pub active_pilots: Vec<ActivePilot>,
    pub pilot_reports: Vec<PilotReport>,
    pub charter: CouncilCharter,
    pub runtime: CouncilRuntime,
    pub wings: CeremonialWings,
    pub active_compact: Option<CapitalCompactRecord>,
    pub directive: StrategicDirective,
    pub ascension_routes: BTreeMap<String, AscensionRouteState>,
    // --- Phase 1 Institutional Engineering & 5-Discipline Social Science ---
    pub cultural_vision_bp: BTreeMap<String, u16>,
    pub research_plan: super::studies::SocialResearchPlan,
    pub active_studies: Vec<super::studies::ActiveCompetingStudy>,
    pub completed_studies: Vec<super::studies::CompletedCompetingStudy>,
    pub institution_blueprints: BTreeMap<String, super::institutions::InstitutionVersion>,
    pub institution_runtimes: BTreeMap<String, super::institutions::InstitutionRuntimeRecord>,
    pub enacted_by_domain: BTreeMap<super::institutions::InstitutionDomain, String>,
    pub version_link_exposures: BTreeMap<String, BTreeMap<String, i64>>,
    pub research_talent_telemetry: super::institutions::ResearchTalentTelemetry,
    pub resource_consortium_telemetry: super::institutions::ResourceConsortiumTelemetry,
    pub corporate_governance_telemetry: super::institutions::DomainInstitutionalTelemetry,
    pub military_organization_telemetry: super::institutions::DomainInstitutionalTelemetry,
    pub fiscal_administration_telemetry: super::institutions::DomainInstitutionalTelemetry,
    pub seen_idempotency_keys: BTreeSet<String>,
}

/// Explicit per-domain sole-executor migration flags (`06_final_design.md` §3.7 — closes B6).
/// When a domain's flag is `true`, the new Institutional Engineering blueprint executes that domain
/// exclusively and legacy 30-practice direct effects for that domain are disabled (ZERO double-stacking!).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct SocietyDomainMigrationFlags {
    pub research_and_talent_v2: bool,
    pub resource_consortium_v2: bool,
    pub corporate_governance_v2: bool,
    pub military_organization_v2: bool,
    pub fiscal_administration_v2: bool,
    pub ascension_label_free_v2: bool,
}

/// Root society state persisted on `WorldV2` (`#[serde(default)]` for zero-friction legacy load).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct SocietyBook {
    pub initialized: bool,
    pub migration_flags: SocietyDomainMigrationFlags,
    pub strata: StrataLedger,
    pub polities: BTreeMap<PolityId, PolitySocietyState>,
    /// STRICTLY PRIVATE Layer-2 per-polity hidden civilizational behavioral truth.
    /// NEVER projected to `SeatView`, `SeatObservation`, `preview_society`, or AI decision inputs!
    pub hidden_truth: BTreeMap<PolityId, super::behavior::HiddenSocietyTruth>,
    /// Publicly observable empirical study records & conditional behavior models per polity.
    pub epistemic_books: BTreeMap<PolityId, super::behavior::SocialEpistemicBook>,
    /// Conserved mutually-exclusive occupation × skill × age-ring × archetype demographic ledgers.
    pub planet_cohorts: BTreeMap<PlanetId, super::cohort::PlanetCohortLedger>,
    /// Single authoritative residual equity registry across all `(FirmId, Generation)`.
    #[serde(with = "crate::v2::types::map_as_vec")]
    pub equity_books: BTreeMap<FirmEquityKey, ResidualEquityBook>,
    /// Idempotency ledger for atomic `DeliveryReceipt -> EquityPurchaseAuthorization -> CompactClaim` batches.
    pub settled_consortium_batches: BTreeSet<String>,
    /// Daily expiry-bucket index (`day -> vec of "survey:<polity>:<id>" or "pilot:<polity>:<id>"`).
    pub daily_expiry_buckets: BTreeMap<u64, Vec<String>>,
    /// Unified crisis intents emitted by Ascension blowback for `wild_director` + `crisis_budget`.
    pub pending_crisis_intents: Vec<CrisisIntent>,
    pub phase_transition_hooks: Vec<PhaseTransitionHook>,
    /// Conserved machinery physical stock per `(planet_id, sector_key)` in Milli units.
    pub machinery_capital_k: BTreeMap<String, Milli>,
    /// Conserved per-polity physical `armaments` stock ledger audit check.
    pub armaments_audit_consumed_milli: BTreeMap<PolityId, i64>,
    pub next_seq: u64,
}

impl SocietyBook {
    pub fn alloc_id(&mut self, prefix: &str) -> String {
        self.next_seq = self.next_seq.saturating_add(1);
        format!("{prefix}_{}", self.next_seq)
    }

    pub fn schedule_expiry(&mut self, day: u64, key: String) {
        let bucket = self.daily_expiry_buckets.entry(day).or_default();
        if !bucket.contains(&key) {
            bucket.push(key);
        }
    }

    pub fn remove_expiry(&mut self, day: u64, key: &str) {
        if let Some(bucket) = self.daily_expiry_buckets.get_mut(&day) {
            bucket.retain(|k| k != key);
            if bucket.is_empty() {
                self.daily_expiry_buckets.remove(&day);
            }
        }
    }
}

/// Helper mapping a `CompactBeneficiary` to its authoritative SFC ledger account.
pub fn resolve_beneficiary_account(
    world: &crate::v2::types::WorldV2,
    beneficiary: &CompactBeneficiary,
) -> Option<AccountId> {
    match beneficiary {
        CompactBeneficiary::NobleHouse { house_id } => {
            world.governance.houses.get(house_id)?;
            Some(AccountId::NobleHouse(house_id.clone()))
        }
        CompactBeneficiary::ProvincialSeat { planet_id } => {
            let rec = world.governance.planets.get(planet_id)?;
            if let crate::v2::types::PlanetGovernance::AppointedGov { gov_id, .. } = &rec.governance {
                world.governance.governors.get(gov_id)?;
                Some(AccountId::GovernorEstate(gov_id.clone()))
            } else {
                None
            }
        }
    }
}

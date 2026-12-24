//! An invitation to tender for one ship. Money is in thousandths, time in days.
use sc_core::v2::types::AccountId;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Need {
    pub buyer: AccountId,
    pub mission: String,
    pub budget: i64,
    pub deadline: u32,
    // Minimum engineering requirements. A plan must meet every axis.
    pub min: BTreeMap<String, i64>,
    pub day_cost: i64,
    pub failure_loss: i64,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Yard {
    pub name: String,
    pub cash: i64,
    pub history: i64,
    pub next_research: i64,
    pub buffer: i64,
    pub forecast: u32,
    pub delivered: u32,
    pub late: u32,
    pub capabilities: BTreeMap<String, i64>,
    pub tasks: Vec<Task>,
    pub materials: i64,
    pub labor: i64,
    pub queue: u32,
    pub build: u32,
    pub trial: u32,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Task {
    pub axis: String,
    pub gain: i64,
    pub days: u32,
    pub cost: i64,
    // Evidence from previous attempts on similar modules.
    pub passed: u32,
    pub attempts: u32,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Offer {
    pub yard: String,
    pub target: BTreeMap<String, i64>,
    pub eta: u32,
    pub price: i64,
    pub success_bp: u32,
    pub schedule_bp: u32,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Plan {
    pub offer: Offer,
    pub tasks: Vec<Task>,
    pub direct: i64,
    pub research: i64,
    pub recovery: i64,
    pub future: i64,
    pub margin: i64,
    pub build_days: u32,
    pub trial: u32,
    pub queue: u32,
}
fn sum(values: &[i64]) -> Option<i64> {
    values
        .iter()
        .try_fold(0i64, |s, &v| if v < 0 { None } else { s.checked_add(v) })
}
fn share(v: i64, count: u32) -> Option<i64> {
    if v < 0 || count == 0 {
        return None;
    }
    let n = i64::from(count);
    Some(v / n + i64::from(v % n != 0))
}
fn meets(need: &Need, target: &BTreeMap<String, i64>) -> bool {
    !need.min.is_empty()
        && need
            .min
            .iter()
            .all(|(k, &v)| v > 0 && target.get(k).is_some_and(|&t| t >= v))
}
impl Yard {
    // No access to the buyer's spending ceiling, urgency or rival bids.
    pub fn design(&self, min: &BTreeMap<String, i64>) -> Option<Plan> {
        if self.name.is_empty() || self.late > self.delivered || self.trial == 0 || self.build == 0
        {
            return None;
        }
        let mut target = self.capabilities.clone();
        let mut tasks = Vec::new();
        let mut chance = 10000u64;
        let mut research = 0i64;
        let mut eta = self
            .queue
            .checked_add(self.trial)?
            .checked_add(self.build)?;
        for (axis, &goal) in min {
            let now = target.get(axis).copied().unwrap_or(0);
            if now >= goal {
                continue;
            }
            let t = self
                .tasks
                .iter()
                .filter(|t| {
                    &t.axis == axis
                        && t.days > 0
                        && t.cost >= 0
                        && t.passed <= t.attempts
                        && t.gain > 0
                        && now.checked_add(t.gain).is_some_and(|v| v >= goal)
                })
                .min_by_key(|t| (t.cost, t.days, t.gain))?;
            target.insert(axis.clone(), now.checked_add(t.gain)?);
            eta = eta.checked_add(t.days)?;
            research = research.checked_add(t.cost)?;
            chance = chance * (u64::from(t.passed) + 1) / (u64::from(t.attempts) + 2);
            tasks.push(t.clone());
        }
        let direct = sum(&[self.materials, self.labor])?;
        let recovery = share(self.history, self.forecast)?;
        let future = share(self.next_research, self.forecast)?;
        let margin = share(self.buffer, self.forecast)?;
        let price = sum(&[direct, research, recovery, future, margin])?;
        // Seller self-funds development. At build start even the lowest advance is 20%.
        if self.cash < research
            || i128::from(self.cash - research) + i128::from(price / 5) < i128::from(direct)
        {
            return None;
        }
        let schedule_bp = (10000 * (u64::from(self.delivered - self.late) + 1)
            / (u64::from(self.delivered) + 2)) as u32;
        Some(Plan {
            offer: Offer {
                yard: self.name.clone(),
                target,
                price,
                eta,
                success_bp: chance as u32,
                schedule_bp,
            },
            tasks,
            direct,
            research,
            recovery,
            future,
            margin,
            build_days: self.build,
            trial: self.trial,
            queue: self.queue,
        })
    }
    pub fn record_sale(&mut self, p: &Plan) {
        self.history = self.history.saturating_sub(p.recovery).max(0);
        self.next_research = self.next_research.saturating_sub(p.future).max(0);
        self.buffer = self.buffer.saturating_sub(p.margin).max(0);
        self.forecast = self.forecast.saturating_sub(1).max(1);
        self.delivered = self.delivered.saturating_add(1);
        self.capabilities = p.offer.target.clone();
    }
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Round {
    need: Need,
    bids: BTreeMap<String, Offer>,
    closed: bool,
}
impl Round {
    pub fn new(need: Need) -> Self {
        Self {
            need,
            bids: BTreeMap::new(),
            closed: false,
        }
    }
    pub fn submit(&mut self, p: &Plan) -> Result<(), &'static str> {
        let o = &p.offer;
        let n = &self.need;
        if self.closed {
            return Err("closed");
        }
        if self.bids.contains_key(&o.yard) {
            return Err("duplicate");
        }
        if !meets(n, &o.target)
            || o.eta > n.deadline
            || o.eta == 0
            || o.price <= 0
            || o.price > n.budget
            || o.schedule_bp > 10000
            || o.success_bp > 10000
            || n.day_cost < 0
            || n.failure_loss < 0
        {
            return Err("ineligible");
        }
        self.bids.insert(o.yard.clone(), o.clone());
        Ok(())
    }
    pub fn close(&mut self) -> Result<Option<Offer>, &'static str> {
        if self.closed {
            return Err("closed");
        }
        self.closed = true;
        let n = &self.need;
        // Expected economic burden. All terms in the same money unit. Stable tie break.
        Ok(self
            .bids
            .values()
            .min_by_key(|o| {
                let timely = i128::from(o.success_bp) * i128::from(o.schedule_bp);
                let loss = (100_000_000 - timely) * i128::from(n.failure_loss);
                (
                    (i128::from(o.price) + i128::from(n.day_cost) * i128::from(o.eta))
                        * 100_000_000
                        + loss,
                    o.eta,
                    o.yard.clone(),
                )
            })
            .cloned())
    }
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Outcome {
    Delivered,
    Delayed,
    Failed,
    Default,
}
pub fn trial(p: &Plan, seed: u64, extra_days: u32, deadline: u32) -> Outcome {
    let mut rng = sc_core::v2::types::DetRng::from_parts(&seed.to_string(), &p.offer.yard, 1);
    for t in &p.tasks {
        if rng.next_u64() % (u64::from(t.attempts) + 2) > u64::from(t.passed) {
            return Outcome::Failed;
        }
    }
    let day = u64::from(p.offer.eta) + u64::from(extra_days);
    if day > u64::from(deadline) + 30 {
        Outcome::Default
    } else if day > u64::from(deadline) {
        Outcome::Delayed
    } else {
        Outcome::Delivered
    }
}

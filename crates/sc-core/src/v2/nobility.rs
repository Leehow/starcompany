//! Read-only lord's register. A row reports recurring receipts, excluding
//! security sale proceeds, one-off grants and land revaluation.
use super::{dynasty, patrimony, types::*};
use crate::milli::Milli;
use serde::{Deserialize, Serialize};
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct Row {
    pub id: String,
    pub name: String,
    pub planet: Option<String>,
    pub generation: u16,
    pub rank: String,
    pub cash: Milli,
    pub net_worth: Milli,
    pub monthly_income: Milli,
    pub urban: Milli,
    pub farm: Milli,
    pub tribute: Milli,
    pub dividend: Milli,
    pub royalty: Milli,
    pub business: Milli,
    pub firm_count: usize,
    pub land_value: Milli,
    pub shares: i64,
    pub history: Vec<Milli>,
    pub detail: String,
    pub parcel_income: Milli,
    #[serde(default)]
    pub influence_bp: i32,
}
fn fmt_milli_plain(m: Milli) -> String {
    let raw = m.raw();
    let sign = if raw < 0 { "-" } else { "" };
    let abs = raw.unsigned_abs();
    let whole = abs / 1_000;
    let frac = abs % 1_000;
    if frac == 0 {
        format!("{sign}{whole}")
    } else if frac % 100 == 0 {
        format!("{sign}{whole}.{}", frac / 100)
    } else if frac % 10 == 0 {
        format!("{sign}{whole}.{:02}", frac / 10)
    } else {
        format!("{sign}{whole}.{frac:03}")
    }
}

pub fn roll(w: &WorldV2) -> Vec<Row> {
    let book = &w.ledger.exchange;
    let mut rows = vec![];
    for (id, name) in book.families.iter().chain(
        w.governance
            .houses
            .values()
            .filter(|h| h.polity_id == w.player_polity_id)
            .map(|h| (&h.id, &h.name)),
    ) {
        let house = w.governance.houses.get(id);
        let fief=house.filter(|h|matches!(w.governance.planets.get(&h.planet_id).map(|r|&r.governance),Some(PlanetGovernance::FeudalFief{house_id,..}) if house_id==id));
        let planet = fief
            .and_then(|h| w.galaxy.planets.get(&h.planet_id))
            .map(|p| p.name.clone());
        let rent = fief
            .and_then(|h| w.ledger.land.get(&h.planet_id))
            .filter(|r| r.month == Some(w.clock.month_index()))
            .cloned()
            .unwrap_or_default();
        let tribute = fief
            .and_then(|h| w.ledger.tribute.get(&h.planet_id))
            .copied()
            .unwrap_or_default();
        let (firm_count, business, _) = patrimony::stats(w, id);
        let shares = book.owners.get(id).copied().unwrap_or(0);
        let dividend = book.dividends.get(id).copied().unwrap_or_default();
        let royalty = book.royalties.get(id).copied().unwrap_or_default();
        let parcel_income = dynasty::parcel_income(w, id);
        let monthly_income =
            fief.map_or(Milli::ZERO, |h|h.last_monthly_retention) + dividend + royalty + business + parcel_income;
        let mut detail = if fief.is_some() {
            format!("地方治理 · 属地企业 {} 家 · 按实收税租缴纳贡赋", firm_count)
        } else {
            "未获属地经营权 · 可进行被动投资".to_owned()
        };
        if parcel_income != Milli::ZERO {
            detail.push_str(&format!(" · 地块收益调整 {}", fmt_milli_plain(parcel_income)))
        }
        rows.push(Row {
            id: id.clone(),
            name: name.clone(),
            planet,
            generation: house.map_or(1, |h| h.generation.saturating_add(1)),
            rank: dynasty::rank(w, id),
            cash: w.ledger.balance(&AccountId::NobleHouse(id.clone())),
            net_worth: dynasty::wealth(w, id),
            monthly_income,
            urban: rent.urban,
            farm: rent.farm,
            tribute,
            dividend,
            royalty,
            business,
            firm_count,
            land_value: rent.value,
            shares,
            history: book.history.get(id).cloned().unwrap_or_default(),
            detail,
            parcel_income,
            influence_bp: dynasty::influence_bp(w, id),
        });
    }
    rows.sort_by(|a, b| b.net_worth.cmp(&a.net_worth).then(a.id.cmp(&b.id)));
    rows
}
pub fn record(w: &mut WorldV2) {
    for r in roll(w) {
        let v = w.ledger.exchange.history.entry(r.id).or_default();
        v.push(r.monthly_income);
        if v.len() > 12 {
            v.remove(0);
        }
    }
}

//! Paid treasury arms stay at the market named on the invoice. A draw is
//! an inventory movement, never a second purchase from the local market.
use super::*;
use crate::administrative::{AdminId, Occupation};

pub(in crate::formal_bootstrap) type Armories = BTreeMap<String, BTreeMap<String, BTreeMap<String, Bin>>>;

#[derive(Default, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(in crate::formal_bootstrap) struct Bin {
    pub(in crate::formal_bootstrap) on_hand: i64,
    // Cumulative issue slips per formation, bounded by the army register.
    issues: BTreeMap<String, Slip>,
}

#[derive(Default, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Slip {
    muster: i64,
    supply: i64,
    dispatched: i64,
}

pub(in crate::formal_bootstrap) enum Draw { Muster, Supply, Dispatch }

impl InitialWorld {
    pub(in crate::formal_bootstrap) fn reconcile_armories(
        &self, book: &mut Finance, paid: BTreeMap<String, BTreeMap<String, BTreeMap<String, i64>>>,
    ) -> io::Result<()> {
        let bad = || invalid("军械库的采购、领用与库存不符");
        let mut saved = book.treasury_armories.take();
        if let Some(rows) = &saved {
            if rows.len() != paid.len() {
                let missing = paid.keys().find(|owner| !rows.contains_key(*owner));
                let extra = rows.keys().find(|owner| !paid.contains_key(*owner));
                return Err(invalid(format!(
                    "军械库的采购、领用与库存不符，库存政府数 {}，采购政府数 {}，首个缺项 {missing:?}，首个多项 {extra:?}",
                    rows.len(), paid.len()
                )));
            }
            if rows.values().any(|goods| goods.is_empty() || goods.values().any(BTreeMap::is_empty)) {
                return Err(bad());
            }
        }
        let mut rebuilt = Armories::new();
        for (owner, goods) in paid {
            if !self.ledger.treasuries().any(|who| who == owner) || goods.is_empty() { return Err(bad()); }
            let stock = book.government_stores_milli.entry(owner.clone()).or_default();
            for (good, locations) in goods {
                if !matches!(good.as_str(), "small_arms" | "ammunition") || locations.is_empty() {
                    return Err(bad());
                }
                let net = stock.entry(good.clone()).or_default();
                for (center, total) in locations {
                    if !(1..=MAX_AMOUNT).contains(&total) || !center.starts_with("market:center:")
                        || !self.macro_economy.local.contains_key(&center) { return Err(bad()); }
                    let bin = if let Some(rows) = &mut saved {
                        rows.get_mut(&owner).and_then(|r| r.get_mut(&good))
                            .and_then(|r| r.remove(&center)).ok_or_else(bad)?
                    } else {
                        Bin { on_hand: total, ..Default::default() }
                    };
                    if !(0..=total).contains(&bin.on_hand) { return Err(bad()); }
                    let mut left = total - bin.on_hand;
                    for (army, slip) in &bin.issues {
                        if !self.armies().contains_key(army) || good != "small_arms" && slip.muster != 0
                            || slip.muster == 0 && slip.supply == 0 && slip.dispatched == 0 { return Err(bad()); }
                        for qty in [slip.muster, slip.supply, slip.dispatched] {
                            if !(0..=left).contains(&qty) { return Err(bad()); }
                            left -= qty;
                        }
                    }
                    if left != 0 || *net > MAX_AMOUNT - bin.on_hand { return Err(bad()); }
                    *net += bin.on_hand;
                    rebuilt.entry(owner.clone()).or_default().entry(good.clone()).or_default().insert(center, bin);
                }
            }
        }
        if saved.is_some_and(|rows| rows.values().flat_map(|g| g.values()).any(|r| !r.is_empty())) {
            return Err(bad());
        }
        book.treasury_armories = Some(rebuilt);
        Ok(())
    }

    pub(in crate::formal_bootstrap) fn treasury_armory_site(&self, owner: &str, center: &str) -> Option<AdminId> {
        let station = center.strip_prefix("market:center:")?;
        let district = self.administrative_opening.station_district(self.transport.network(), station)?;
        let area = self.administration().get(district)?;
        if area.occupation != Occupation::Unoccupied || area.controlling_government_org_id.as_deref() != Some(owner)
            || self.supply_controller(district) != Some(owner) || !self.diplomatic_actor(owner) { return None; }
        let row = self.org_registry.reporting_row(owner)?;
        if row.status() != crate::org_core::Status::Active || self.org_registry.office_control(row.id()) == 0 {
            return None;
        }
        if !area.occupied_sites.is_empty() {
            let point = self.place_coordinates(station).or_else(|| self.transport.network().node_coordinates(station))?;
            let cell = self.world_military_cell_at(point, 5)?;
            if area.occupied_sites.iter().any(|(site, _)| *site == cell) { return None; }
        }
        Some(district)
    }

    // Fiscal balances lacking an original location are assets, but no
    // receiving district may treat them as a physically available reserve.
    pub fn unlocated_treasury_arms_milli(&self, owner: &str, good: &str) -> i64 {
        if !matches!(good, "small_arms" | "ammunition") { return 0; }
        let located = self.finance.treasury_armories.as_ref().and_then(|r| r.get(owner))
            .and_then(|r| r.get(good)).into_iter().flatten().filter_map(|(center, bin)| {
                let station = center.strip_prefix("market:center:")?;
                self.administrative_opening.station_district(self.transport.network(), station)?;
                Some(bin.on_hand)
            }).sum::<i64>();
        self.government_stock_milli(owner, good).saturating_sub(located)
    }

    pub(in crate::formal_bootstrap) fn treasury_arms<'a>(&'a self, owner: &'a str, good: &str)
        -> impl Iterator<Item = (&'a str, AdminId, i64)> + 'a
    {
        self.finance.treasury_armories.as_ref().and_then(|r| r.get(owner)).and_then(|r| r.get(good))
            .into_iter().flatten().filter(|(_, b)| b.on_hand > 0).filter_map(move |(center, bin)| {
                Some((center.as_str(), self.treasury_armory_site(owner, center)?, bin.on_hand))
            })
    }

    // A successful muster, handover or paid freight booking commits the draw.
    pub(in crate::formal_bootstrap) fn draw_treasury_arms(
        &mut self, owner: &str, good: &str, center: &str, army: &str, n: i64, kind: Draw,
    ) {
        let bin = self.finance.treasury_armories.as_mut().unwrap().get_mut(owner).unwrap()
            .get_mut(good).unwrap().get_mut(center).unwrap();
        let net = self.finance.government_stores_milli.get_mut(owner).unwrap().get_mut(good).unwrap();
        assert!(n > 0 && n <= bin.on_hand && n <= *net);
        let slip = bin.issues.entry(army.into()).or_default();
        match kind {
            Draw::Muster => slip.muster += n,
            Draw::Supply => slip.supply += n,
            Draw::Dispatch => slip.dispatched += n,
        }
        bin.on_hand -= n;
        *net -= n;
    }
}

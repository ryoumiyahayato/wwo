//! Observations of the current cash quotation only. No inventory snapshot,
//! payment, booking, extra route search or persistence.
use super::*;

/// One row per (good, stock address). Retrying a smaller tranche or a
/// different sailing records a maximum, never a second physical supply.
#[derive(Default, serde::Serialize)]
pub(super) struct SourceLine {
    attempted_milli: Option<i64>,
    quoted_milli: Option<i64>,
    first_route: Option<(String, String)>,
    limits: BTreeMap<&'static str, BTreeSet<&'static str>>,
    first_bunker_block: Option<PortBlock>,
}

#[derive(serde::Serialize)]
struct PortBlock {
    shore: String,
    reason: &'static str,
    attempted_kg: i64,
}

impl SourceLine {
    pub(super) fn attempt(&mut self, quantity: i64) {
        if quantity > 0 {
            self.attempted_milli = Some(self.attempted_milli.unwrap_or(0).max(quantity));
        }
    }

    pub(super) fn quoted(&mut self, quantity: i64) {
        self.attempt(quantity);
        if quantity > 0 {
            self.quoted_milli = Some(self.quoted_milli.unwrap_or(0).max(quantity));
        }
    }

    pub(super) fn route(&mut self, route: &BulkRoute) {
        self.first_route.get_or_insert_with(|| (route.route.from.clone(), route.route.to.clone()));
    }

    pub(super) fn blocked(&mut self, reason: &'static str) {
        let stage = match reason {
            "no_source_terminal" | "source_terminal_mismatch" | "no_transport_route"
                | "trade_restricted" => "routing",
            "no_load_capacity" | "no_transport_slot" | "deadline" | "no_steam_service" => "carriage",
            "no_bunker_market" | "no_bunker_quote" | "coal_shortfall" => "bunker",
            "seller_receipts" | "budget" | "landed_over_budget" => "settlement",
            "national_stock_limit" => "stock",
            "local_price" | "source_price" | "landed_price" | "no_carrier_fare" => "pricing",
            _ => "unknown",
        };
        self.limits.entry(stage).or_default().insert(reason);
    }

    // Called only from the failed real fuel quotation. Absence of a
    // warehouse, invalid price and aggregate errors are not proof of
    // inadequate local coal. A dedicated oil quay has a separate book.
    pub(super) fn bunker_failure(&mut self, world: &InitialWorld, shore: &str, kg: i64) -> &'static str {
        let economy = &world.macro_economy;
        let reason = match economy.pooled_bunker_market(&world.transport, shore) {
            None => "no_bunker_market",
            Some((_, center)) if shore == crate::formal_macro::aden::SHORE
                && center == crate::formal_macro::aden::CENTER => {
                if economy.aden_rate(kg,true).is_ok() && economy.local[&center].aden.as_ref()
                    .is_some_and(|yard| yard.stock() < kg as f64 / 1000.) { "coal_shortfall" }
                else { "no_bunker_quote" }
            }
            Some((_, center)) if shore != crate::formal_macro::susu::SHORE
                && (1..=1_000_000_000).contains(&kg)
                && economy.local.get(&center).and_then(|node| node.goods.get("coal"))
                    .is_some_and(|stock| stock.price_centimes > 0
                        && stock.ask_ticks_at(stock.price_centimes) > 0 && stock.inventory.is_finite()
                        && stock.inventory >= 0. && (stock.inventory * 1000.).floor() < kg as f64)
                => "coal_shortfall",
            _ => "no_bunker_quote",
        };
        self.blocked(reason);
        self.first_bunker_block.get_or_insert_with(|| PortBlock {
            shore: shore.to_owned(), reason, attempted_kg: kg,
        });
        reason
    }

    fn merge(&mut self, other: Self) {
        self.attempted_milli = self.attempted_milli.max(other.attempted_milli);
        self.quoted_milli = self.quoted_milli.max(other.quoted_milli);
        if self.first_route.is_none() { self.first_route = other.first_route; }
        if self.first_bunker_block.is_none() { self.first_bunker_block = other.first_bunker_block; }
        for (stage, reasons) in other.limits {
            self.limits.entry(stage).or_default().extend(reasons);
        }
    }
}

#[derive(Default, serde::Serialize)]
#[serde(transparent)]
pub(super) struct Sources(BTreeMap<String, SourceLine>);

impl Sources {
    pub(super) fn coal_only(&self) -> impl Iterator<Item=(&str,&str,i64)> {
        self.0.iter().filter_map(|(id,line)| {
            let block = line.first_bunker_block.as_ref()?;
            (line.quoted_milli.is_none() && block.reason == "coal_shortfall"
                && line.limits.len() == 1 && line.limits.get("bunker")?.len() == 1)
                .then_some((id.as_str(),block.shore.as_str(),block.attempted_kg))
        })
    }

    pub(super) fn at(&mut self, stock: &str) -> &mut SourceLine {
        if !self.0.contains_key(stock) { self.0.insert(stock.to_owned(), SourceLine::default()); }
        self.0.get_mut(stock).expect("inserted equipment inquiry")
    }

    pub(super) fn merge(&mut self, other: Self) {
        for (stock, line) in other.0 { self.0.entry(stock).or_default().merge(line); }
    }

    // Player-visible fallback: no warehouse identifiers, unchosen bids,
    // foreign balances, route availability, port stocks or bidder counts.
    pub(super) fn public_limits(&self, limits: &mut BTreeSet<&'static str>) {
        for line in self.0.values() {
            for reasons in line.limits.values() {
                limits.extend(reasons.iter().copied());
            }
        }
    }
}

impl KitInquiry {
    // Preserve totals from the original request. A smaller tranche may
    // explain another blockage, but it did not add another shelf of stock.
    pub(super) fn merge_sources(&mut self, other: Self) {
        if self.brief { return; }
        for (good, row) in other.items {
            if let Some(first) = self.items.get_mut(&good) {
                if let (Some(dest), Some(src)) = (&mut first.sources, row.sources) {
                    dest.merge(src);
                }
            } else {
                self.items.insert(good, row);
            }
        }
    }
}

impl Kit {
    // A selected line discloses the quantity offered to this buyer, never
    // the largest quantity tested by the sourcing algorithm. The public
    // sheet must actually refer to this exact counter and this commodity.
    pub(super) fn public_sources(&self, world: &InitialWorld)
        -> BTreeMap<String, BTreeMap<String, i64>> {
        let mut selected = BTreeMap::<String, BTreeMap<String, i64>>::new();
        let Some(observer) = world.player_quote_center() else { return selected };
        for (lot, _, _) in &self.cargo {
            let Some(equipment) = &lot.equipment else { continue };
            let source = &equipment.source_stock;
            let Some(node) = world.macro_economy.local.get(source) else { continue };
            let Some(sheet) = world.player_market_quote(&node.unit, &lot.good) else { continue };
            if !world.market_quote_snapshot(&observer, source, &lot.good)
                .is_some_and(|source_sheet| std::ptr::eq(source_sheet, sheet)) { continue; }
            *selected.entry(source.clone()).or_default().entry(lot.good.clone()).or_default()
                += lot.quantity_milli;
        }
        selected
    }
}

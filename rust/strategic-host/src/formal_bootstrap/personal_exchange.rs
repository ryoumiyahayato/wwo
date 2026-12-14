//! Player-side view. The observer is always the character's actual catchment.
//! The geography index supplies IDs only, never prices, stock or order data.
use super::{
    finance::private_credit::{BankStatus, EnterpriseLoan},
    market_quotes::MarketQuoteSnapshot,
    InitialWorld,
};

pub struct Exchange<'a> {
    world: &'a InitialWorld,
    observer: String,
}

pub struct Source<'a> {
    pub center: &'a str,
    pub place: Option<&'a str>,
    pub local: bool,
    pub delay_minutes: i64,
}

impl InitialWorld {
    pub fn personal_exchange(&self) -> Option<Exchange<'_>> {
        if !self.can_read_translated_records() {
            return None;
        }
        let view = Exchange {
            world: self,
            observer: self.player_quote_center()?,
        };
        view.source(None)?;
        Some(view)
    }
}

impl<'a> Exchange<'a> {
    pub fn source(&self, id: Option<&str>) -> Option<Source<'a>> {
        let w = self.world;
        let (center, node) = w
            .administrative_market_book()?
            .nodes
            .get_key_value(id.unwrap_or(&self.observer))?;
        if !w.can_read_polity_record(&node.unit) {
            return None;
        }
        Some(Source {
            center,
            // Same endpoint used by market_quote_delay_minutes for an unnamed catchment.
            place: center
                .strip_prefix("market:center:")
                .or_else(|| w.transport().area_node(&node.unit)),
            local: center == &self.observer,
            delay_minutes: w.market_quote_delay_minutes(&self.observer, center)?,
        })
    }

    pub fn sources(&self) -> Vec<Source<'a>> {
        let mut rows: Vec<_> = self
            .world
            .administrative_market_book()
            .into_iter()
            .flat_map(|book| book.nodes.keys())
            .filter_map(|id| self.source(Some(id)))
            .collect();
        rows.sort_by_key(|s| s.delay_minutes);
        rows
    }

    /// A missing or undelivered publication stays missing, including at the local desk.
    pub fn quote(&self, center: &str, good: &str) -> Option<&'a MarketQuoteSnapshot> {
        let source = self.source(Some(center))?;
        self.world
            .market_quote_snapshot(&self.observer, source.center, good)
    }

    pub fn goods(&self) -> impl Iterator<Item = &'a str> + 'a {
        let economy = &self.world.macro_economy;
        economy
            .trade_catalogue()
            .into_iter()
            .filter(|id| economy.purchasable(id))
    }

    pub fn loan(&self) -> Option<&'a EnterpriseLoan> {
        self.world
            .private_credit()
            .loans()
            .find(|l| l.personal.is_some() && !l.closed && l.order.borrower == self.world.player)
    }

    /// A lender is selectable only at the player's physical exchange. Approval
    /// (including related-party checks and reserves) still belongs to the bank.
    pub fn lenders(&self) -> Vec<&'a str> {
        let w = self.world;
        w.private_credit()
            .banks()
            .filter_map(|bank| {
                let id = &bank.organization;
                let org = w.organization(id)?;
                (bank.status == BankStatus::Operating
                    && !w.player_directs(id)
                    && !w.crisis_bank_restricted(id)
                    && Some(org.unit.as_str()) == w.market_unit_for_person(&w.player)
                    && w.stock_center(&org.unit, &org.place) == self.observer)
                    .then_some(id.as_str())
            })
            .collect()
    }

    // Derive IDs on review from durable receipts, not frame count, wall time
    // or transient UI state. Same-minute orders after load must not collide.
    pub fn request_id(&self) -> String {
        let w = self.world;
        let used = w.settled_purchase_requests.get(&w.player);
        let loans = &w.private_credit().loans;
        let mut n = used.map_or(0, |ids| ids.len()) + loans.len();
        loop {
            let id = format!("exchange_{}_{n}", w.clock.snapshot().total_minutes);
            if !used.is_some_and(|ids| ids.contains(&id)) && !loans.contains_key(&format!("personal_{id}")) {
                return id;
            }
            n += 1;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::formal_bootstrap::{
        finance::private_credit::BankPolicy, organization_registration::OrganizationKind, WorldBootstrap,
    };
    use std::{collections::BTreeMap, io, path::Path};
    use wwo_character_core::{Education, Family, Prologue, Temperament, Youth};

    fn opening(country: &str, education: Education) -> io::Result<InitialWorld> {
        let bootstrap = match std::env::var_os("WWO_FORMAL_MAP_DATA") {
            Some(path) => WorldBootstrap::load_from(Path::new(&path))?,
            None => WorldBootstrap::load()?,
        };
        bootstrap.create_with_prologue(
            country,
            Prologue {
                age: 20,
                family: Family::Ordinary,
                education,
                youth: Youth::Labor,
                temperament: Temperament::Practice,
            },
        )
    }

    #[test]
    fn no_written_access_no_exchange() -> io::Result<()> {
        let w = opening("german_empire", Education::HomeWork)?;
        assert!(!w.can_read_translated_records());
        assert!(w.personal_exchange().is_none());
        Ok(())
    }

    #[test]
    fn dispatch_arrives_at_cutoff_and_live_stock_never_leaks() -> io::Result<()> {
        let mut w = opening("british_isles_1900", Education::ReadingLessons)?;
        let view = w.personal_exchange().unwrap();
        let london = view.source(None).unwrap().center.to_owned();
        let ny = w.market_center_at("place:new_york").unwrap();
        let row = view.source(Some(&ny)).unwrap();
        let delay = row.delay_minutes;
        assert_eq!(row.place, Some("place:new_york"));
        assert!(!row.local && delay > 0 && delay < 1440);
        assert!(view.quote("not_a_market", "coal").is_none());
        assert!(view.quote(&ny, "coal").is_none());
        let published = *view.quote(&london, "coal").unwrap();
        let inventory = if published.out_of_stock() { 1.0 } else { 0.0 };
        w.macro_economy
            .set_test_local_inventory(&london, "coal", inventory);
        w.refresh_administrative_markets();
        assert_eq!(
            w.personal_exchange().unwrap().quote(&london, "coal"),
            Some(&published)
        );
        w.advance_migrated_domains(delay - 1, &BTreeMap::new())?;
        assert!(w.personal_exchange().unwrap().quote(&ny, "coal").is_none());
        w.advance_migrated_domains(1, &BTreeMap::new())?;
        assert_eq!(
            w.personal_exchange()
                .unwrap()
                .quote(&ny, "coal")
                .unwrap()
                .observed_minute,
            0
        );
        println!("NY -> {london}: delivery at {delay} minutes only; local publication unchanged");
        Ok(())
    }

    #[test]
    fn debit_pledge_limit_release_and_conservation() -> io::Result<()> {
        let mut w = opening("german_empire", Education::ReadingLessons)?;
        let view = w.personal_exchange().unwrap();
        let center = view.source(None).unwrap().center.to_owned();
        let bank = w
            .organizations()
            .find(|org| {
                matches!(
                    org.kind,
                    OrganizationKind::Conglomerate | OrganizationKind::Enterprise
                ) && Some(org.unit.as_str()) == w.market_unit_for_person(&w.player)
                    && w.stock_center(&org.unit, &org.place) == center
                    && !w.player_directs(&org.id)
                    && !w.private_credit().banks.contains_key(&org.id)
            })
            .expect("local registered institution")
            .id
            .clone();
        w.register_commercial_bank(&bank, BankPolicy::default())?;
        for i in 0..3 {
            let donor = w
                .named_people()
                .find(|&id| {
                    id != w.player
                        && w.ledger()
                            .default_account(id)
                            .is_some_and(|b| b.available >= 2_000)
                })
                .unwrap()
                .to_owned();
            w.subscribe_bank_capital(&format!("exchange_sub_{i}"), &bank, &donor, 2_000)?;
        }
        let view = w.personal_exchange().unwrap();
        assert!(view.lenders().contains(&bank.as_str()));
        let (good, qty) = crate::formal_livelihood::STAPLES
            .into_iter()
            .find_map(|good| {
                let q = view.quote(&center, good)?;
                let qty = 1_050_000 / q.unit_centimes;
                (qty > 0 && qty <= q.stock_milli()).then_some((good, qty))
            })
            .expect("stocked staple");
        let opening_cash = w.balance().unwrap().cash;
        let before = w.ledger().cash_conservation();
        assert_eq!(before.0 - before.1, 0);
        let buy_id = view.request_id();
        let paid = w.buy_personal_spot(&buy_id, good, qty)?;
        assert!(paid > 0);
        assert_eq!(w.balance().unwrap().cash, opening_cash - paid);
        assert_eq!(w.ledger().cash_conservation(), before);
        let id = w.personal_exchange().unwrap().request_id();
        assert_ne!(buy_id, id);
        // 1,200 is permitted by bank capital but not by this ~1,050 pledge.
        let ledger = w.ledger().snapshot();
        let rejected = w
            .request_personal_loan(&id, &bank, 1_200, Some((good, qty)))
            .unwrap_err();
        assert!(rejected.to_string().contains("collateral limit"), "{rejected}");
        assert_eq!(w.ledger().snapshot(), ledger);
        assert_eq!(w.pledged_milli(good), 0);
        let loan = w.request_personal_loan(&id, &bank, 500, Some((good, qty)))?;
        assert_eq!(w.personal_exchange().unwrap().loan().unwrap().order.id, loan);
        assert_eq!((w.holding_milli(good), w.pledged_milli(good)), (0, qty));
        assert_eq!(w.balance().unwrap().cash, opening_cash - paid + 500);
        assert_eq!(w.ledger().cash_conservation(), before);
        assert!(w.sell_personal_spot("locked", good, qty).is_err());
        assert_eq!(w.repay_personal_loan(&loan)?, 500);
        assert!(w.personal_exchange().unwrap().loan().is_none());
        assert_eq!((w.holding_milli(good), w.pledged_milli(good)), (qty, 0));
        assert_eq!(w.ledger().cash_conservation(), before);
        println!("paid={paid}; {good} pledged={qty} milli; rejected=1200; borrowed/repaid=500; cash_delta=0");
        Ok(())
    }
}

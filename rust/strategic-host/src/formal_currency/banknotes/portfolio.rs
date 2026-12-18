use super::super::private_credit::BankStatus;
use super::*;

struct Investor {
    owner: String,
    bank: Option<String>,
    free: i64,
    stressed: bool,
}

impl InitialWorld {
    pub(super) fn allocate_notes(&mut self) -> io::Result<()> {
        let units = self.currency_units();
        let mut investors = BTreeMap::<String, Vec<Investor>>::new();
        for bank in self.private_credit().banks() {
            let Some(org) = self.organization(&bank.organization) else {
                continue;
            };
            let owner = bank.owner();
            let free = self.ledger.default_account(&owner).unwrap().available;
            investors
                .entry(org.unit.clone())
                .or_default()
                .push(Investor {
                    owner,
                    bank: Some(bank.organization.clone()),
                    free,
                    stressed: bank.status != BankStatus::Operating
                        || !bank.withdrawal_requests.is_empty(),
                });
        }
        // One new personal order per market per close. Existing holders
        // always review liquidity, even when they have no free cash left.
        let mut bids = BTreeMap::<String, Investor>::new();
        let book = self.finance.currency.as_ref().unwrap();
        for p in self.named_people().filter(|p| *p != self.player) {
            let Some(a) = self.ledger.default_account(p) else {
                continue;
            };
            let held = book
                .holders
                .get(p)
                .is_some_and(|w| !w.notes.is_empty() || w.specie.gold > 0);
            if !held && a.available < 300 {
                continue;
            }
            let Some(unit) = self.market_unit_for_person(p) else {
                continue;
            };
            let row = Investor {
                owner: p.into(),
                bank: None,
                free: a.available,
                stressed: a.available < 100,
            };
            if held {
                investors.entry(unit.into()).or_default().push(row);
            } else if bids.get(unit).is_none_or(|b| row.free > b.free) {
                bids.insert(unit.into(), row);
            }
        }
        for (unit, bid) in bids {
            investors.entry(unit).or_default().push(bid);
        }
        for (id, unit) in units {
            let q = self.banknote_quote(&id).unwrap();
            if q.suspension.is_some() {
                continue;
            }
            let bank = &self.finance.currency.as_ref().unwrap().issuers[&id];
            let standing = self.fiscal_standing(&id).unwrap();
            // Development assumptions: convenience yield of transferable
            // paper less the round-trip spread and local cost of funds.
            let margin = 2_000 - (10_200 - q.price_bp) - bank.discount_bp();
            let sound = standing.credit_bp >= 8_000
                && !standing.under_pressure
                && margin > 0
                && q.rating != Rating::C;
            let basket = bank.prices.last().copied().unwrap_or(1).max(1);
            let first = bank.prices.first().copied().unwrap_or(basket).max(1);
            let growth = fraction(basket - first, BP, first).clamp(-2000, 2000);
            let stock = self.macro_economy.markets()[&unit].currency_specie;
            let (_, opening) = Issuer::opening_terms(stock, self.sources.population_income[&unit]);
            // The existing exchange keeps a dealing inventory in every
            // convertible currency. More expensive baskets need more face.
            // Quote at least one lot, and one lot per ten active commodity
            // lines, in addition to the price-sensitive opening inventory.
            // Two is the smallest lot with a positive discounted bid.
            let active = self.macro_economy.markets()[&unit]
                .commodities
                .values()
                .filter(|g| g.consumed > 0.0 || g.imports > 0.0 || g.exports > 0.0)
                .count() as i64;
            let liquidity = 2 * ((active + 9) / 10).max(1);
            let buffer = (opening / 10).max(2);
            let target = if !sovereign::permits_subscription(&id) {
                // Run down legacy dealing inventory according to the bid
                // discount. Never issue replacement claims in this regime.
                opening - fraction(opening, (BP - q.price_bp).clamp(0, 1_000), BP)
            } else if sound {
                opening + liquidity + fraction(opening / 10, 8_000 + margin + growth, BP)
            } else {
                opening.saturating_sub(buffer).max(0)
            };
            let limit = (opening / 20).max(2);
            if let Some(rows) = investors.remove(&unit) {
                for row in rows {
                    let target = if !sound || row.stressed {
                        0
                    } else {
                        let divisor = if row.bank.is_some() { 100 } else { 150 };
                        fraction(row.free / divisor, BP - (10_200 - q.price_bp), BP).min(limit).min(100)
                    };
                    self.adjust_notes(&id, &row.owner, row.bank.as_deref(), target, limit)?;
                }
            }
            self.adjust_notes(&id, DEALER, None, target, limit)?;
        }
        Ok(())
    }

    fn adjust_notes(
        &mut self,
        id: &str,
        owner: &str,
        bank: Option<&str>,
        target: i64,
        limit: i64,
    ) -> io::Result<()> {
        let book = self.finance.currency.as_ref().unwrap();
        if book.issuers[id].suspension.is_some() {
            return Ok(());
        }
        let wallet = if owner == DEALER {
            &book.dealer
        } else {
            book.holders.get(owner).unwrap_or(&EMPTY)
        };
        let change = (target - wallet.face(id)).clamp(-limit, limit);
        if change >= 2 {
            // Eligibility must precede the purchase of backing gold. Existing
            // notes remain redeemable under the normal suspension rules.
            if !sovereign::permits_subscription(id) {
                return Ok(());
            }
            let cost = settlement::ask(change, 10_200);
            let buy = (cost - wallet.specie.gold).max(0);
            if buy > 0 {
                if owner == DEALER || book.dealer.specie.gold < buy {
                    return Ok(());
                }
                self.trade_specie(owner, bank, Metal::Gold, buy)?;
            }
            self.convert_notes(owner, id, Metal::Gold, change)?;
        } else if change <= -2 {
            let q = self.banknote_quote(id).unwrap();
            let n = (-change).min(fraction(q.reserves.gold, BP, q.price_bp));
            if fraction(n, q.price_bp, BP) > 0 {
                self.convert_notes(owner, id, Metal::Gold, -n)?;
            }
        }
        if owner != DEALER && target < 2 {
            let book = self.finance.currency.as_ref().unwrap();
            let sell = book
                .holders
                .get(owner)
                .map_or(0, |w| w.specie.gold)
                .min(book.cash);
            if sell > 0 {
                self.trade_specie(owner, bank, Metal::Gold, -sell)?;
            }
        }
        Ok(())
    }
}
static EMPTY: Wallet = Wallet {
    specie: Specie { gold: 0, silver: 0 },
    notes: BTreeMap::new(),
};

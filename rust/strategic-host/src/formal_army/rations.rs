//! The last daily distribution is a receipt, not a second stockpile. Each lot
//! is bought and immediately issued once; it is never a tactical consumable.
use super::*;
use crate::{
    formal_clock::MINUTES_PER_DAY, formal_household::demand::precise_expense,
    formal_ledger::MAX_AMOUNT, formal_livelihood::STAPLES, formal_macro::PRICE_SCALE,
};

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct RationIssue {
    pub payer: String,
    pub personnel: u64,
    pub required_milli: i64,
    #[serde(default, skip_serializing_if="zero")]
    pub depot_food_milli:i64,
    pub linked: bool,
    pub lots: Vec<RationLot>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct RationLot {
    pub center: String,
    pub market: String,
    pub good: String,
    pub quantity_milli: i64,
    pub price_ticks: i64,
    pub paid: i64,
}

fn zero(n:&i64)->bool{*n==0}
impl RationIssue {
    pub fn issued_milli(&self) -> i64 {
        self.depot_food_milli + self.lots.iter().map(|l| l.quantity_milli).sum::<i64>()
    }

    pub fn shortfall_milli(&self) -> i64 {
        self.required_milli - self.issued_milli()
    }

    pub fn spending(&self) -> i64 {
        self.lots.iter().map(|l| l.paid).sum()
    }

    // Authenticate quantities as well as money: a rounded invoice alone does
    // not uniquely identify a quantity. Prices and headcounts are historical.
    pub(super) fn reference(&self, id: &str, lot: &RationLot) -> String {
        format!(
            "{}:{}:{}:{}:{}",
            id, self.personnel, self.required_milli, lot.quantity_milli, lot.price_ticks
        )
    }

    pub(super) fn valid(&self, world: &InitialWorld, id: &str, o: &ArmyOrdnance) -> bool {
        let Some(day) = o.last_day else { return false };
        self.valid_for_day(world, id, day, o.last_spending)
    }

    pub(super) fn valid_for_day(&self, world: &InitialWorld, id: &str, day: i64, paid_limit: i64) -> bool {
        if self.lots.len()>60 || !(0..=self.required_milli).contains(&self.depot_food_milli) || self.personnel == 0
            || !(1..=MAX_AMOUNT).contains(&self.required_milli)
            || i128::from(self.personnel) * i128::from(world.staple_weight_target())
                != i128::from(self.required_milli)
            || !self.linked && !self.lots.is_empty()
        {
            return false;
        }
        // A valid subset of receipts is not a valid full daily issue. Restrict
        // the cross-check to this payer's recent history, not all transactions.
        let prefix = format!("ration:{id}:{day}:");
        let posted = world
            .ledger
            .personal_receipts(&self.payer)
            .take_while(|row| row.minute / MINUTES_PER_DAY >= day)
            .filter(|row| !row.incoming && row.id.starts_with(&prefix))
            .count();
        if posted != self.lots.len() || world.ledger.default_account(&self.payer).is_none() {
            return false;
        }
        let mut seen = BTreeSet::new();
        let mut quantity = 0i128;
        let mut spending = 0i128;
        for lot in &self.lots {
            let key = lot.key(id, day);
            let Some(payment) = world.ledger.payment(&key) else {
                return false;
            };
            if !STAPLES.contains(&lot.good.as_str())
                || !seen.insert((&lot.center, &lot.good))
                || !(1..=MAX_AMOUNT).contains(&lot.quantity_milli)
                || lot.price_ticks < PRICE_SCALE
                || lot.paid <= 0
                || precise_expense(lot.quantity_milli as u64, lot.price_ticks as u64)
                    != lot.paid as u64
                || payment.minute / MINUTES_PER_DAY != day
                || !world.ledger.has_payment(
                    &key,
                    &format!("account:treasury:{}", self.payer),
                    &lot.seller(),
                    lot.paid,
                    "purchase",
                    &self.reference(id, lot),
                )
            {
                return false;
            }
            quantity += i128::from(lot.quantity_milli);
            spending += i128::from(lot.paid);
        }
        quantity + i128::from(self.depot_food_milli) <= i128::from(self.required_milli) && spending <= i128::from(paid_limit)
    }
}

impl RationLot {
    pub(super) fn key(&self, id: &str, day: i64) -> String {
        format!("ration:{id}:{day}:{}:{}", self.center, self.good)
    }

    fn seller(&self) -> String {
        format!("account:market_receipts:{}", self.market)
    }
}

impl InitialWorld {
    fn staple_offers(&self,id:&str,sources:&[(String,String,bool)])
        -> Vec<(i64,usize,&'static str,i64,i64)> {
        let mut offers = Vec::new();
        for (rank,(unit,center,_)) in sources.iter().enumerate() {
            for good in STAPLES {
                let Some(stock) = self.macro_economy.local_good(center,good) else {continue};
                if !stock.inventory.is_finite() || stock.inventory < 0.001 {continue;}
                let Some(price) = self.army_supply_price(id,unit,center,good) else {continue};
                let available = (stock.inventory * 1000.).floor().min(MAX_AMOUNT as f64) as i64;
                offers.push((stock.ask_ticks_at(price),rank,good,available,price));
            }
        }
        offers.sort_unstable();
        offers
    }

    pub(super) fn planned_land_rations(&mut self,id:&str) -> io::Result<(u64,i64,i64,i64)> {
        let army = &self.armies.units[id];
        let personnel = army.strength.checked_add(army.condition.wounded)
            .ok_or_else(||invalid("army ration headcount overflow"))?;
        let full = i64::try_from(i128::from(personnel)*i128::from(self.staple_weight_target()))
            .ok().filter(|n|(1..=MAX_AMOUNT).contains(n)).ok_or_else(||invalid("口粮需求超限。"))?;
        let key = "preserved_food";
        let target = if self.org_registry.allocation.stopped(id,key) {0}
            else {self.org_registry.allocation.target(id,key).limit(full)};
        let landed = self.take_army_allocation(id,key,target);
        let delayed = self.in_transit_army_milli(id,key).min(target-landed);
        if delayed > 0 { self.resume_depot_freight(id, key, target - landed)?; }
        let (local,dispatched) = self.supply_from_military_depot(id,key,target-landed-delayed)?;
        Ok((personnel,landed+local,target-delayed-dispatched,target))
    }

    pub(super) fn price_land_rations(&self,id:&str,sources:&[(String,String,bool)],mut short:i64) -> (i64,i64) {
        let mut cost = 0i64;
        let mut marginal=0;
        for (ticks,_,_,available,_) in self.staple_offers(id,sources) {
            if short<=0 { break; }
            let n = short.min(available);
            marginal=ticks;
            cost = cost.saturating_add(precise_expense(n as u64,ticks as u64).min(MAX_AMOUNT as u64) as i64);
            short -= n;
        }
        let unmet=precise_expense(short.max(0) as u64,marginal as u64).min(MAX_AMOUNT as u64) as i64;
        (cost.min(MAX_AMOUNT),cost.saturating_add(unmet).min(MAX_AMOUNT))
    }

    /// Same reachable stock centres as the existing land supply chain. The
    /// scenario's staple weight per person is in milli-tonnes (kilograms).
    /// Wounded still draw food; captured and released personnel do not.
    pub(super) fn issue_land_rations(
        &mut self,
        id: &str,
        sources: &[(String, String, bool)],
        payer: &str,
    ) -> io::Result<RationIssue> {
        let plan = self.planned_land_rations(id)?;
        self.settle_land_rations(id,sources,payer,plan,None)
    }

    pub(super) fn settle_land_rations(&mut self,id:&str,sources:&[(String,String,bool)],payer:&str,
        (personnel,received,limit,target):(u64,i64,i64,i64),grant:Option<i64>) -> io::Result<RationIssue> {
        let owner = self.armies.units[id].government.clone();
        let issue = self.purchase_staple_balance(id,sources,payer,owner,personnel,received,limit,grant)?;
        if target>0 { self.org_registry.allocation.observe(id,"preserved_food",self.clock.current_day(),
            target,issue.issued_milli(),"千分单位"); }
        Ok(issue)
    }

    pub(super) fn purchase_staple_issue(&mut self, id: &str, sources: &[(String, String, bool)],
        payer: &str, owner: String, personnel: u64) -> io::Result<RationIssue> {
        self.purchase_staple_balance(id,sources,payer,owner,personnel,0,MAX_AMOUNT,None)
    }
    fn purchase_staple_balance(&mut self,id:&str,sources:&[(String,String,bool)],payer:&str,
        owner:String,personnel:u64,depot_food_milli:i64,limit:i64,grant:Option<i64>)->io::Result<RationIssue>{
        let required_milli =
            i64::try_from(i128::from(personnel) * i128::from(self.staple_weight_target()))
                .ok()
                .filter(|n| (1..=MAX_AMOUNT).contains(n))
                .ok_or_else(|| invalid("invalid army ration requirement"))?;
        let mut issue = RationIssue {
            payer: owner,
            personnel,
            required_milli, depot_food_milli,
            linked: !sources.is_empty(),
            lots: Vec::new(),
        };
        if !self.ledger.default_account(&issue.payer).is_some_and(|a| a.account_id == payer) {
            return Ok(issue);
        }
        let minute = self.clock.snapshot().total_minutes;
        let day = self.clock.current_day();
        let mut remaining = required_milli.min(limit)-depot_food_milli;
        // A poor treasury can buy a partial issue. Compare only reachable,
        // stocked staples at their actual local prices, with route order as tie-breaker.
        for (ticks, rank, good, available, price) in self.staple_offers(id,sources) {
            if remaining == 0 {
                break;
            }
            let (unit, center, _) = &sources[rank];
            let bill = (remaining.min(available) as u128 * ticks as u128)
                .div_ceil(1000 * PRICE_SCALE as u128).min(MAX_AMOUNT as u128) as i64;
            let cash = match grant {
                Some(cap) => (cap-issue.spending()).max(0),
                None => self.field_purchase_cash(&issue.payer, unit, bill,
                    &format!("rations:{id}:{day}:{rank}:{good}"))?,
            };
            if cash < bill && self.active_opponent(&issue.payer).is_some() {
                self.armies.war.countries.entry(issue.payer.clone()).or_default().fiscal_pressure = true;
            }
            if cash <= 0 {
                break;
            }
            let affordable =
                i128::from(cash) * 1000 * i128::from(PRICE_SCALE) / i128::from(ticks);
            let quantity = remaining
                .min(available)
                .min(affordable.min(i128::from(MAX_AMOUNT)) as i64);
            if quantity == 0 {
                continue;
            }
            let quote = self
                .macro_economy
                .retail_quote(unit, center, good, quantity, price)?;
            let market = &self.macro_economy.markets()[unit].id;
            let lot = RationLot {
                center: center.clone(),
                market: market.clone(),
                good: good.into(),
                quantity_milli: quantity,
                price_ticks: ticks,
                paid: quote.amount_centimes,
            };
            let key = lot.key(id, day);
            if self.ledger.payment(&key).is_some() {
                return Err(invalid("duplicate army ration receipt"));
            }
            self.ledger.ensure_market_seller(&lot.market)?;
            let ledger = &mut self.ledger;
            let reference = issue.reference(id, &lot);
            // The seller verifies stock and quote before posting; failed
            // payment cannot reduce inventory or appear in the issue.
            self.macro_economy
                .sell_existing_stock(unit, &lot.market, quote, price, |amount| {
                    ledger.transfer(
                        &key,
                        payer,
                        &lot.seller(),
                        amount,
                        minute,
                        "purchase",
                        &reference,
                    )
                })?;
            issue.lots.push(lot);
            remaining -= quantity;
        }
        Ok(issue)
    }
}

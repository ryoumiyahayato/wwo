//! Opening balance sheet only. See docs/1900-opening-money-and-bakehouses.md.
use super::*;

const fn centimes(dollars: i64) -> i64 { dollars * 100_000 / 193 }
const WORLD_MONEY: i64 = centimes(11_620_000_000);
const METAL_IN_VAULTS: i64 = centimes(8_659_900_000) / 5;
const CIRCULATION: i64 = WORLD_MONEY - METAL_IN_VAULTS;
const _: () = assert!(WORLD_MONEY < MAX_AMOUNT);

/// Cumulative integer apportionment: no rounding centime disappears; zero weights get nothing.
fn portions(weights: &[i128], sum: i64) -> Vec<i64> {
    let total = weights.iter().sum::<i128>();
    let mut seen = 0;
    let mut prior = 0;
    weights.iter().map(|&v| {
        seen += v;
        let through = if total == 0 { 0 } else { (i128::from(sum) * seen / total) as i64 };
        let n = through - prior;
        prior = through;
        n
    }).collect()
}

pub(super) fn metal_ceilings(inputs: &MarketInputs, population: &BTreeMap<String,u64>) -> BTreeMap<String,i64> {
    let weights = inputs.countries.iter().map(|(u, c)| i128::from(population[u]) * i128::from(c.income.max(1))).collect::<Vec<_>>();
    inputs.countries.keys().cloned().zip(portions(&weights, METAL_IN_VAULTS)).collect()
}

impl Market {
    pub(super) fn apply_metal_ceiling(&mut self) {
        let imports = self.opening_metal_ceiling / 7;
        let domestic = self.opening_metal_ceiling - imports;
        self.gold_reserve_units = domestic as f64;
        self.convertible = Redeemable(domestic);
        self.import_specie = Redeemable(imports);
        self.historical_money = true;
    }
}

impl MacroEconomy {
    /// Correct currency units, before splitting the same finite issuance envelope.
    pub(crate) fn opening_cash_by_unit(&self, ledger: &Ledger) -> io::Result<BTreeMap<String, i64>> {
        let original = ledger.base_money();
        if !(0..=CIRCULATION).contains(&original) { return Err(invalid("invalid opening circulation")); }
        let weights: Vec<_> = self.markets.values().map(|m| i128::from(m.opening_metal_ceiling)).collect();
        Ok(self.markets.keys().cloned().zip(portions(&weights, CIRCULATION - original)).collect())
    }

    pub(crate) fn refresh_opening_wallets(&mut self, ledger: &Ledger) -> io::Result<()> {
        for (center,node) in &mut self.local {
            let wallets = ledger.household_wallets(center,0)?;
            let accounts = node.class_accounts.as_mut().ok_or_else(||invalid("missing opening class accounts"))?;
            for (account,wallet) in accounts.iter_mut().zip(wallets) { account.cash=wallet.cash as f64; }
            node.household_cash=accounts.iter().map(|a|a.cash).sum();
        }
        Ok(())
    }

    pub(crate) fn opening_turnover(&self) -> BTreeMap<String,i64> {
        self.local.iter().map(|(c,n)| {
            let v = self.inputs.commodities.iter().filter(|g| g.category != "local_service")
                .map(|g| g.daily_demand(n.residents_served as u64,self.inputs.countries[&n.unit].income)
                    * n.goods[&g.commodity_id].unit_price()).sum::<f64>();
            (c.clone(), v.max(0.).min(MAX_AMOUNT as f64) as i64)
        }).collect()
    }

    pub(crate) fn open_currency_stock(&mut self, ledger: &mut Ledger, turnover: &BTreeMap<String,i64>,
        claims: &BTreeMap<String,BTreeMap<String,i64>>, people: &BTreeMap<String,LocalInputs>) -> io::Result<()> {
        let original = ledger.base_money();
        if !(0..=CIRCULATION).contains(&original) || self.markets.values().any(|m| m.historical_money || m.currency_specie != 0)
            || self.markets.values().map(|m| i128::from(m.opening_metal_ceiling)).sum::<i128>() != i128::from(METAL_IN_VAULTS) {
            return Err(invalid("invalid opening monetary stock"));
        }
        let national = self.opening_cash_by_unit(ledger)?;
        for (unit,market) in &mut self.markets {
            let new = national[unit];
            market.apply_metal_ceiling();
            if new == 0 { continue; }
            let payer = Ledger::market_account_id(&market.id);
            ledger.ensure_market_seller(&market.id)?;
            ledger.issue_currency(&format!("opening-circulation:{unit}"), &payer, new, 0)?;
            let centers: Vec<_> = self.local.iter().filter(|(_,n)| n.unit == *unit).map(|(k,_)| k.clone()).collect();
            let daily = centers.iter().map(|k| i128::from(turnover[k])).sum::<i128>();
            // The national merchant till clears inventories, not just one week of yesterday's
            // depressed retail flows. Keep at least one month of a notional annual turn of
            // its own circulating cash; the cap leaves funds for fiscal/operating claims.
            let wholesale = (daily * 28).max(i128::from(new / 12)).min(i128::from(new / 4)) as i64;
            let mut available = new - wholesale;
            if let Some(claims) = claims.get(unit) {
                let weights: Vec<_> = claims.values().copied().map(i128::from).collect();
                let cap = weights.iter().sum::<i128>().min(i128::from(available/2)) as i64;
                for (account,n) in claims.keys().zip(portions(&weights,cap)) {
                    if n == 0 {continue;}
                    ledger.transfer(&format!("opening-circulation-capital:{unit}:{account}"),&payer,account,n,0,"opening_cash",unit)?;
                    available-=n;
                }
            }
            let weights: Vec<_> = centers.iter().map(|k|
                (i128::from(turnover[k])*7-i128::from(self.local[k].producer_cash.max(0.) as i64)).max(0)).collect();
            let cap = weights.iter().sum::<i128>().min(i128::from(available/4)) as i64;
            for (center,n) in centers.iter().zip(portions(&weights,cap)) {
                if n == 0 {continue;}
                ledger.transfer(&format!("producer-receipts:opening-working:{center}"),&payer,crate::formal_ledger::SOURCE,n,0,"producer_receipts",center)?;
                self.local.get_mut(center).unwrap().producer_cash += n as f64;
                available-=n;
            }
            // This is the outstanding stock of wallets, not recurring daily income. Use
            // resident class counts and the existing income ordering, never create ghost buyers.
            let mut accounts = Vec::new();
            let mut counts = Vec::new();
            for center in &centers {
                if let Some(p) = people.get(center) {
                    for (c,&fraction) in p.classes.iter().enumerate() {
                        let residents = fraction * self.local[center].residents_served;
                        if residents < 0.5 {continue;}
                        accounts.push((center,c));
                        counts.push(i128::from(residents.round() as u64) * i128::from(local::OPENING_CASH_DAYS[c]));
                    }
                }
            }
            for ((center,c),n) in accounts.into_iter().zip(portions(&counts,available)) {
                if n == 0 {continue;}
                let account = ledger.opening_class_account(center,c)?;
                ledger.transfer(&format!("opening-circulation-wallet:{center}:{c}"),&payer,&account,n,0,"opening_cash",center)?;
            }
        }
        if ledger.cash_conservation() != (i128::from(CIRCULATION),i128::from(CIRCULATION)) {
            return Err(invalid("opening monetary stock is unbalanced"));
        }
        Ok(())
    }
}

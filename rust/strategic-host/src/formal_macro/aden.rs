//! Bombay finances one separate consignment yard. No right to draw coal
//! from Bombay at Aden, nor to sell this coal over Bombay's counter.
use super::*;

pub(crate) const UNIT: &str = "cshapes_gw_750";
pub(crate) const CENTER: &str = "market:center:place:bombay";
pub(crate) const SHORE: &str = "hub:cshapes_gw_750:aden";

pub(crate) fn bound(row: &Shipment) -> bool {
    row.carriage.as_ref().is_some_and(|c| c.centers.as_ref().is_some_and(|p| p[1] == SHORE)
        && c.stock_markets.as_ref().is_some_and(|s| s[1] == CENTER))
}

// Active shipment references survive journal retirement. Read each older
// leg of this bill once, net of its own refund. The live fare is already
// capitalized by record_arrival_cost; nothing is paid again at unloading.
pub(super) fn prior_freight(ledger: &Ledger, row: &Shipment, market: &str) -> io::Result<f64> {
    if !bound(row) { return Ok(0.); }
    let invalid_bill = || invalid("invalid prior Aden freight or refund");
    let active = row.carriage.as_ref().ok_or_else(invalid_bill)?.reservation;
    let account = ledger.registered_account_owner(TRANSPORT_ACCOUNT)
        .and_then(|key| ledger.default_account(key))
        .filter(|a| a.account_id == TRANSPORT_ACCOUNT).ok_or_else(invalid_bill)?;
    let payer = Ledger::market_account_id(market);
    let mut total = 0_i128;
    for line in ledger.account_receipts(&account).filter(|p| p.incoming
        && p.reference == row.id && p.kind == "freight") {
        let id = line.id.strip_prefix("carriage:").and_then(|s| s.parse::<u64>().ok())
            .ok_or_else(invalid_bill)?;
        if id == active { continue; }
        let paid = ledger.posted_amount(line.id, &payer, TRANSPORT_ACCOUNT, "freight", &row.id)
            .ok_or_else(invalid_bill)?;
        let key = format!("held-refund:{id}");
        let refund = if ledger.payment(&key).is_some() {
            ledger.posted_amount(&key, TRANSPORT_ACCOUNT, &payer, "cargo_refund", &row.id)
                .filter(|n| (1..=paid).contains(n)).ok_or_else(invalid_bill)?
        } else { 0 };
        total += i128::from(paid - refund);
    }
    Ok(total as f64)
}

pub(super) fn endpoints(good: &str, origin: &str, receiver: &str,
    ports: &[String; 2], stores: Option<&[String; 2]>) -> bool {
    good == "coal" && receiver == UNIT && matches!(origin, "british_isles_1900" | UNIT)
        && ports[1] == SHORE && ports[0] != SHORE
        && stores.is_some_and(|s| s[1] == CENTER && s[0] != CENTER
            && s[0].strip_prefix("market:center:") == Some(ports[0].as_str()))
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Yard {
    tonnes: f64,
    landed: f64,
    storage_loss: f64,
    burned_kg: u64,
    cost: f64,
    invoiced: f64,
    expensed: f64,
}

impl Yard {
    pub(crate) fn stock(&self) -> f64 { self.tonnes }
    pub(super) fn valid(&self) -> bool {
        let close = |a: f64, b: f64| (a - b).abs() <= 1e-8 * b.max(1.);
        [self.tonnes, self.landed, self.storage_loss, self.cost, self.invoiced, self.expensed]
            .iter().all(|n| n.is_finite() && *n >= 0. && *n <= MAX_AMOUNT as f64)
            && (self.landed == 0.) == (self.tonnes == 0. && self.storage_loss == 0. && self.burned_kg == 0)
            && close(self.tonnes + self.storage_loss + self.burned_kg as f64 / 1000., self.landed)
            && close(self.cost + self.expensed, self.invoiced)
            && (self.tonnes > 0.) == (self.cost > 0.)
            && (self.landed > 0.) == (self.invoiced > 0.)
    }

    pub(super) fn land(&mut self, tonnes: f64) {
        self.tonnes += tonnes;
        self.landed += tonnes;
    }
    pub(super) fn capitalize(&mut self, value: f64) {
        self.cost += value;
        self.invoiced += value;
    }
    fn take(&mut self, tonnes: f64) {
        let rest = self.tonnes - tonnes;
        let cost = self.cost * (rest / self.tonnes);
        self.expensed += self.cost - cost;
        self.cost = cost;
        self.tonnes = rest;
    }
    pub(super) fn lose(&mut self, rate: f64) -> f64 {
        let loss = self.tonnes * rate;
        if loss > 0. {
            self.take(loss);
            self.storage_loss += loss;
        }
        loss
    }
}

impl MacroEconomy {
    // An indicative bid can size a separate import, never a departure.
    pub(crate) fn aden_rate(&self, kg: i64, indicative: bool) -> io::Result<i64> {
        let blocked = || io::Error::from(io::ErrorKind::WouldBlock);
        let node = self.local.get(CENTER).filter(|n| self.inputs.industry_aden_coal
            && n.unit == UNIT && (1..=1_000_000_000).contains(&kg)).ok_or_else(blocked)?;
        let yard = node.aden.as_ref().ok_or_else(blocked)?;
        let tonnes = kg as f64 / 1000.;
        if !indicative && tonnes > yard.tonnes { return Err(blocked()); }
        let coal = node.goods.get("coal").ok_or_else(blocked)?;
        let ticks = coal.ask_ticks_at(coal.price_centimes);
        if ticks <= 0 { return Err(blocked()); }
        let ask = crate::formal_household::demand::precise_expense(kg as u64, ticks as u64);
        let floor = if yard.tonnes > 0. { (yard.cost * (tonnes / yard.tonnes)).ceil() as u64 } else { 0 };
        i64::try_from(ask.max(floor)).ok().filter(|c| (1..=MAX_AMOUNT-node.receipts_due).contains(c))
            .ok_or_else(blocked)
    }

    pub(crate) fn buy_aden_bunker(&mut self, kg: i64, pay: impl FnOnce(&[i64]) -> io::Result<()>) -> io::Result<()> {
        let cost = self.aden_rate(kg, false)?;
        let node = self.local.get_mut(CENTER).unwrap();
        let yard = node.aden.as_mut().unwrap();
        let burned = yard.burned_kg.checked_add(kg as u64).ok_or_else(|| invalid("Aden bunker overflow"))?;
        pay(&[cost])?;
        let tonnes = kg as f64 / 1000.;
        #[cfg(test)]
        l1_split_ledger::mutation(Some(CENTER), "coal", l1_split_ledger::Kind::SpotOut, tonnes, yard.tonnes);
        yard.take(tonnes);
        yard.burned_kg = burned;
        #[cfg(test)]
        soak::spot("coal", tonnes, node.goods["coal"].ask_ticks(), cost);
        Self::update_producer_receipts(&mut self.producer_receipts, node, cost);
        self.stock_revision += 1;
        Ok(())
    }
}

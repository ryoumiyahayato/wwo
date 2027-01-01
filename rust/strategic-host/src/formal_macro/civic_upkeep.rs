//! Posted public maintenance purchases: remove stock only after treasury payment.
use super::*;

pub(crate) const HOUSING_GOODS: [&str; 5] = ["timber", "lumber", "cement", "glass", "steel"];
pub(crate) const HEALTH_GOODS: [&str; 4] = ["soap", "cotton_cloth", "cement", "steel"];
pub(crate) const SERVICE_GOODS: [&str; 9] = [
    "preserved_food", "clothing", "coal", "steel", "lumber", "cement", "railway_equipment",
    "small_arms", "ammunition",
];

#[derive(Clone, Copy, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct CivicLine {
    pub(crate) requested: i64,
    pub(crate) offered: i64,
    pub(crate) delivered: i64,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CivicUpkeep {
    pub(crate) day: i64,
    housing: [CivicLine; HOUSING_GOODS.len()],
    services: [CivicLine; SERVICE_GOODS.len()],
    #[serde(default, skip_serializing_if = "Option::is_none")]
    health: Option<[CivicLine; 4]>,
    pub(crate) paid_centimes: i64,
}

fn fulfillment(lines: &[CivicLine]) -> Option<u16> {
    let (count, shares) = lines.iter().filter(|l| l.requested > 0)
        .fold((0_u32, 0_u32), |(n, sum), l| {
            (n + 1, sum + (i128::from(l.delivered) * 10000 / i128::from(l.requested)) as u32)
        });
    shares.checked_div(count).map(|p| p as u16)
}

impl CivicUpkeep {
    pub(crate) fn delivered_lots(&self) -> impl Iterator<Item = (&'static str, &'static str, i64)> + '_ {
        HOUSING_GOODS.into_iter().zip(&self.housing).map(|(good, line)| ("housing", good, line.delivered))
            .chain(SERVICE_GOODS.into_iter().zip(&self.services).map(|(good, line)| ("services", good, line.delivered)))
            .chain(self.health.iter().flat_map(|lines| HEALTH_GOODS.into_iter().zip(lines)
                .map(|(good, line)| ("health", good, line.delivered))))
            .filter(|&(_, _, quantity)| quantity > 0)
    }

    pub(crate) fn valid(&self, day: i64) -> bool {
        (0..=day).contains(&self.day) && (0..=MAX_AMOUNT).contains(&self.paid_centimes)
            && self.housing.iter().chain(&self.services).chain(self.health.iter().flatten()).all(|l| {
                (0..=MAX_AMOUNT).contains(&l.requested) && (0..=l.requested).contains(&l.offered)
                    && (0..=l.offered).contains(&l.delivered)
            })
            && (self.paid_centimes > 0) == self.housing.iter().chain(&self.services).chain(self.health.iter().flatten()).any(|l| l.delivered > 0)
    }

    /// Latest settled review, not a production or labor modifier. No demand is distinct from zero coverage.
    pub fn coverage(&self) -> [Option<u16>; 2] {
        [fulfillment(&self.housing), fulfillment(&self.services)]
    }

    /// Today's slice of actual four-week deliveries. No fractional last lot is
    /// counted twice; each complementary input limits the service that can run.
    pub(crate) fn health_service(&self, day: i64) -> (u64, u64, bool) {
        let span = crate::formal_bootstrap::ai::REVIEW_DAYS;
        let elapsed = day - self.day - 1; // the civic review follows the day's population close
        let Some(lines) = self.health.filter(|_| (0..span).contains(&elapsed)) else { return (0,0,false); };
        let slice = |n: i64| ((i128::from(n) * i128::from(elapsed + 1) / i128::from(span)) -
            (i128::from(n) * i128::from(elapsed) / i128::from(span))) as u64;
        (slice(lines[2].delivered.min(lines[3].delivered)),
         slice(lines[0].delivered.min(lines[1].delivered)),
         lines[2..].iter().any(|l| l.delivered < l.requested))
    }

    /// Missing stock and delivered cash shortfall are disjoint. No payable is created.
    pub fn unfilled_milli(&self, good: &str, housing: bool) -> Option<(i64, i64)> {
        let (goods, lines): (&[&str], &[CivicLine]) = if housing {
            (&HOUSING_GOODS, &self.housing)
        } else { (&SERVICE_GOODS, &self.services) };
        let line = &lines[goods.iter().position(|&g| g == good)?];
        Some((line.requested - line.offered, line.offered - line.delivered))
    }
}

impl MacroEconomy {
    pub(crate) fn validate_civic_receipts(
        &self, local: &BTreeMap<String, LocalMarket>, ledger: &Ledger, minute: i64,
    ) -> io::Result<()> {
        let since = minute - crate::formal_bootstrap::ai::REVIEW_DAYS * MINUTES_PER_DAY;
        let mut unmatched = ledger.civic_payment_ids_since(since);
        let mut carried = BTreeMap::<(&str, i64), i128>::new();
        for (center, node) in local {
            for (owner, review) in &node.civic_upkeep {
                let posted = review.day * MINUTES_PER_DAY;
                let payer = format!("account:treasury:{owner}");
                let seller = Ledger::market_account_id(&self.markets[&node.unit].id);
                let mut paid = 0_i128;
                let mut missing = 0_i128;
                for (kind, good, quantity) in review.delivered_lots() {
                    let batch = format!("civic-upkeep:{owner}:{}:{center}:{kind}", review.day);
                    let id = format!("{batch}:{good}");
                    if ledger.before_window(posted) && !ledger.has_payment_batch(&batch)
                        && ledger.payment_minute(&id).is_none()
                    {
                        // Older slots retired the entire atomic batch after seven days.
                        missing += 1;
                        continue;
                    }
                    let reference = format!("{center}|{good}|{quantity}");
                    let amount = ledger.posted_amount(&id, &payer, &seller, "goods", &reference)
                        .ok_or_else(|| invalid("civic delivery has no matching payment"))?;
                    if amount <= 0 || !ledger.has_payment_batch(&batch)
                        || ledger.payment_minute(&id) != Some(posted)
                    {
                        return Err(invalid("invalid civic payment batch or posting date"));
                    }
                    unmatched.remove(id.as_str());
                    paid += i128::from(amount);
                }
                let remainder = i128::from(review.paid_centimes) - paid;
                if missing == 0 && remainder != 0 || remainder < missing {
                    return Err(invalid("civic review differs from its paid deliveries"));
                }
                if missing > 0 && posted > since {
                    // A legacy fiscal summary bounds total spend but cannot recover individual prices.
                    let sum = carried.entry((owner, posted)).or_default();
                    *sum += remainder;
                    if *sum > i128::from(ledger.carried_treasury_expense(owner, posted)) {
                        return Err(invalid("civic reviews exceed carried treasury expenditure"));
                    }
                }
            }
        }
        if !unmatched.is_empty() { return Err(invalid("unmatched civic payment in appropriation window")); }
        Ok(())
    }

    pub(crate) fn settle_civic_upkeep(
        &mut self, ledger: &mut Ledger, center: &str, owner: &str, minute: i64, budgets: [i64; 2],
        housing: [i64; HOUSING_GOODS.len()], services: [i64; SERVICE_GOODS.len()],
    ) -> io::Result<[i64; 2]> {
        self.settle_civic_health_and_upkeep(ledger, center, owner, minute, budgets, housing, services, [0;4])
    }

    pub(crate) fn settle_civic_health_and_upkeep(
        &mut self, ledger: &mut Ledger, center: &str, owner: &str, minute: i64, budgets: [i64; 2],
        housing: [i64; HOUSING_GOODS.len()], services: [i64; SERVICE_GOODS.len()], health: [i64; 4],
    ) -> io::Result<[i64; 2]> {
        let day = minute / MINUTES_PER_DAY;
        let local = self.local.get(center).ok_or_else(|| invalid("unregistered civic market"))?;
        if minute < 0 || budgets.iter().any(|n| *n < 0) || housing.iter().chain(&services).chain(&health).any(|&n| !(0..=MAX_AMOUNT).contains(&n)) {
            return Err(invalid("invalid civic appropriation"));
        }
        if local.civic_upkeep.get(owner).is_some_and(|entry| entry.day >= day) { return Ok([0; 2]); }
        let payer = ledger.treasury_account(owner)?;
        let balance = ledger.default_account(owner).filter(|a| a.account_id == payer).map_or(0, |a| a.available);
        let housing_cap = budgets[0].min(balance);
        let unit = local.unit.clone();
        let market = self.markets[&unit].id.clone();
        let begin = format!("civic-upkeep:{owner}:{day}:{center}");
        if ["housing", "services", "health"].iter().any(|key| ledger.has_payment_batch(&format!("{begin}:{key}"))) {
            return Err(invalid("civic settlement record missing for a posted payment"));
        }
        let health_assessed = health.iter().any(|&n| n > 0);
        let (medical, m_paid) = if health_assessed {
            let (lines, paid) = self.buy_civic_lots(
                ledger, &unit, center, &market, &payer, &format!("{begin}:health"), minute,
                housing_cap / 3, HEALTH_GOODS, health,
            )?;
            (Some(lines), paid)
        } else { (None, 0) };
        let (housing, h_paid) = self.buy_civic_lots(
            ledger, &unit, center, &market, &payer, &format!("{begin}:housing"), minute,
            housing_cap - m_paid, HOUSING_GOODS, housing,
        )?;
        let (services, s_paid) = self.buy_civic_lots(
            ledger, &unit, center, &market, &payer, &format!("{begin}:services"), minute,
            budgets[1].min(balance - m_paid - h_paid), SERVICE_GOODS, services,
        )?;
        let row = CivicUpkeep { day, housing, services, health: medical, paid_centimes: m_paid + h_paid + s_paid };
        debug_assert!(row.valid(day));
        self.local.get_mut(center).unwrap().civic_upkeep.insert(owner.into(), row);
        Ok([m_paid + h_paid, s_paid])
    }

    fn buy_civic_lots<const N: usize>(
        &mut self, ledger: &mut Ledger, unit: &str, center: &str, market: &str,
        payer: &str, id: &str, minute: i64, budget: i64, goods: [&str; N], wanted: [i64; N],
    ) -> io::Result<([CivicLine; N], i64)> {
        let local = &self.local[center];
        let seller = Ledger::market_account_id(market);
        let seller_balance = ledger.default_account(market).filter(|a| a.account_id == seller)
            .map_or(0, |a| a.cash);
        let limit = budget.min(MAX_AMOUNT - local.receipts_due).min(MAX_AMOUNT - seller_balance);
        let mut room = limit;
        let mut results = [CivicLine::default(); N];
        let mut lots = Vec::new();
        let available = goods.map(|good| {
            let local_stock = local.goods[good].inventory;
            let national_stock = self.markets[unit].commodities[good].inventory;
            ((local_stock.min(national_stock) * 1000.).floor() as i64).max(0)
        });
        let ready = |i: usize| wanted[i].min(available[i]).min(1_000_000_000);
        let fully_funded = goods.iter().enumerate().filter(|(i, _)| ready(*i) > 0)
            .try_fold(0_i128, |total, (i, &good)| {
                self.construction_input_quote(unit, center, good, ready(i)).ok()
                    .map(|cost| total + i128::from(cost))
            }).is_some_and(|total| total <= i128::from(limit));
        for (i, (&good, need)) in goods.iter().zip(wanted).enumerate() {
            let offered = need.min(available[i]);
            let mut low = 0;
            let mut high = offered.min(1_000_000_000); // formal spot invoice lot limit
            // Give every stocked material a chance before a high-volume line spends the cycle.
            let available_lines = (i..goods.len()).filter(|&j| ready(j) > 0).count().max(1) as i64;
            let share = if fully_funded { room } else { room / available_lines };
            while low < high {
                let qty = low + (high - low + 1) / 2;
                if self.construction_input_quote(unit, center, good, qty).is_ok_and(|v| v > 0 && v <= share) {
                    low = qty;
                } else {
                    high = qty - 1;
                }
            }
            if low > 0 {
                let price = self.construction_input_quote(unit, center, good, low)?;
                room -= price;
                lots.push((good, low));
            }
            results[i] = CivicLine { requested: need, offered, delivered: low };
        }
        if lots.is_empty() { return Ok((results, 0)); }
        let ids = lots.iter().map(|(g, _)| format!("{id}:{g}")).collect::<Vec<_>>();
        let refs = lots.iter().map(|(g, q)| format!("{center}|{g}|{q}")).collect::<Vec<_>>();
        self.purchase_construction_inputs(unit, center, &lots, |amounts| {
            if amounts.iter().copied().sum::<i64>() != limit - room {
                return Err(invalid("civic invoice changed before posting"));
            }
            let legs: Vec<_> = amounts.iter().enumerate().map(|(i, &amount)| PaymentLeg {
                id: &ids[i], from: payer, to: &seller, amount, kind: "goods", reference: &refs[i],
            }).collect();
            ledger.with_market_seller(market, |l| l.batch_payment(id, &legs, minute, &BTreeMap::new()))
        })?;
        Ok((results, limit - room))
    }
}

impl MacroEconomy {
    /// Latest assessed upkeep, absent if the treasury has not reviewed this market yet.
    pub fn civic_upkeep_at(&self, center: &str, government: &str) -> Option<&CivicUpkeep> {
        self.local.get(center)?.civic_upkeep.get(government)
    }
}

/// One installed district network per utility. No orders, payment history or daily series
/// are retained here; the canonical ledger owns the actual transfers.
#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub(crate) struct TownWorks {
    pub(crate) stage: [u8; 4],
    pub(crate) blocks: [u8; 4],
    // Open multi-stage orders stay with the original treasury. Historical
    // saves before project tracking have no sponsor or cumulative cost.
    pub(crate) sponsor: [Option<String>;4],
    pub(crate) construction_paid: [i64;4],
    pub(crate) last_review: Option<i64>,
    pub(crate) service_day: Option<i64>,
    pub(crate) served: [u32; 4],
    // Election of a coal-gas retort or an isolated steam-electric lighting plant
    // is made when construction starts. Either must actually purchase its fuel.
    pub(crate) electric_lamps: bool,
    // Detailed receipt only. Never use it to grant or extend a paid term.
    #[serde(skip)]
    pub(crate) lamp_receipt: Option<Box<paris_lighting::LampReceipt>>,
}

impl TownWorks {
    pub(crate) const STAGES: [u8; 4] = [3, 4, 4, 2];
    pub(crate) fn valid(&self, day: i64) -> bool {
        self.last_review.is_some_and(|d| (1..=day).contains(&d))
            && self.service_day.is_none_or(|d| Some(d) == self.last_review)
            && (!self.electric_lamps || self.stage[3] > 0)
            && self.stage.iter().any(|&stage| stage > 0)
            && (0..4).all(|i| self.stage[i] <= Self::STAGES[i]
                && self.construction_paid[i]>=0
                && self.sponsor[i].as_ref().is_none_or(|s|!s.is_empty() && self.stage[i]>0 && self.construction_paid[i]>0)
                && self.blocks[i] <= 16 && (self.blocks[i] == 0) == (self.stage[i] == 0)
                && self.served[i] <= u32::from(self.blocks[i]) * 500
                && (self.served[i] == 0 || self.service_day.is_some() && self.stage[i] == Self::STAGES[i]))
    }

    /// Daily provision [litres drawn, sewer residents, available tram places, lit lamps].
    /// A missing renewal expires even if the district is no longer reviewed.
    pub(crate) fn deliveries(&self, day: i64) -> [u64; 4] {
        if !self.service_day.is_some_and(|d| (0..28).contains(&(day-d))) { return [0; 4]; }
        let [water, sewer, tram, light] = self.served.map(u64::from);
        [water * 14, sewer, tram, light]
    }
}

use crate::{
    diagnostics::Diagnostic,
    formal_bootstrap::{Consumption, InitialWorld},
    formal_ledger::{Balance, MAX_AMOUNT},
    formal_population::needs::{recorded_food_energy, FoodEnergyEstimate, QuantityRange},
    formal_stock::ConsumptionAllocation,
};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

// The catalogue uses tonnes. A milli-unit of these staples is one kilogram.
// Staple weight is a provisional need measure used by the opening simulation.
pub(crate) const STAPLES: [&str; 7] = [
    "bread",
    "potatoes",
    "rice",
    "maize",
    "pulses",
    "rye",
    "preserved_food",
];

// Military rations keep the original seven goods. Personal meals debit
// raw grain and flour at the same recorded mass, without milling or baking.
pub(crate) const MEAL_GOODS: [&str; 9] = [
    "bread", "potatoes", "rice", "maize", "pulses", "rye", "preserved_food", "wheat", "flour",
];

/// Compare the same (ask ticks, quoted price, good, kg) keys as an eager
/// sort. A freight premium can only raise the first two fields. Resolve a
/// deferred quote only when its lower bound reaches the head of the queue.
type StapleOffer = (i64, i64, &'static str, i64);

pub(crate) struct MealOffers<'a> {
    unit: &'a str,
    center: &'a str,
    quantity: i64,
    offers: Vec<(StapleOffer, bool)>,
}

impl<'a> MealOffers<'a> {
    pub(crate) fn new(world: &InitialWorld, unit: &'a str, center: &'a str,
        goods: &[&'static str], quantity: i64) -> Self {
        let mut offers = Vec::with_capacity(goods.len());
        for &good in goods {
            let Some(row) = world.macro_economy().local_good(center, good) else { continue };
            if quantity as f64 / 1000. > row.inventory { continue; }
            let stock = (row.inventory * 1000.).floor() as i64;
            let (price, deferred) = if let Some(base) = world.bulk_retail_floor(center, good) {
                (base, true)
            } else {
                let Ok(quote) = world.retail_quote_at(unit, center, good, quantity) else { continue };
                (quote.unit_centimes, false)
            };
            offers.push(((row.ask_ticks_at(price), price, good, stock), deferred));
        }
        offers.sort_unstable_by(|a, b| b.cmp(a));
        Self { unit, center, quantity, offers }
    }

    fn price(&self, world: &InitialWorld, good: &'static str, stock: i64) -> Option<StapleOffer> {
        let price = world.retail_quote_at(self.unit, self.center, good, self.quantity).ok()?.unit_centimes;
        let row = world.macro_economy().local_good(self.center, good)?;
        Some((row.ask_ticks_at(price), price, good, stock))
    }

    pub(crate) fn next(&mut self, world: &InitialWorld) -> Option<StapleOffer> {
        while let Some((key, deferred)) = self.offers.pop() {
            if !deferred { return Some(key); }
            let Some(actual) = self.price(world, key.2, key.3) else { continue };
            if self.offers.last().is_none_or(|(other, _)| actual <= *other) { return Some(actual); }
            let at = self.offers.partition_point(|(other, _)| *other > actual);
            self.offers.insert(at, (actual, false));
        }
        None
    }

    // One fixed quantity makes invoice rounding monotone in ask ticks.
    // The labour reading ignores free rations. Household budgets include them.
    pub(crate) fn cheapest_bill(mut self, world: &InitialWorld, positive_only: bool) -> Option<i64> {
        while let Some((_, price, good, _)) = self.next(world) {
            let quote = world.macro_economy().retail_quote(self.unit, self.center, good, self.quantity, price).ok()?;
            if !positive_only || quote.amount_centimes > 0 { return Some(quote.amount_centimes); }
        }
        None
    }

    // The old list was priced before *any* stock changed. For a split
    // purchase retain that exact snapshot for the rest of this basket.
    fn finish_pricing(&mut self, world: &InitialWorld) {
        if !self.offers.iter().any(|(_, pending)| *pending) { return; }
        self.offers = self.offers.iter().filter_map(|&(key, deferred)| {
            let actual = if deferred { self.price(world, key.2, key.3)? } else { key };
            Some((actual, false))
        }).collect();
        self.offers.sort_unstable_by(|a, b| b.cmp(a));
    }
}

pub(crate) fn counts_as_food(good: &str) -> bool {
    MEAL_GOODS.contains(&good)
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum FoodShortfall {
    PlayerChoice,
    NoCashAccount,
    NoReachableMarket,
    InsufficientCash,
    InsufficientStock,
    TransactionUnavailable,
}

impl FoodShortfall {
    fn needs_relief(self) -> bool {
        matches!(self, Self::InsufficientCash | Self::InsufficientStock | Self::NoCashAccount)
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::PlayerChoice => "缺少已购买的主食",
            Self::NoCashAccount => "缺少个人账户",
            Self::NoReachableMarket => "所在地无可达市场",
            Self::InsufficientCash => "可用现金不足",
            Self::InsufficientStock => "市场主食库存不足",
            Self::TransactionUnavailable => "交易或库存消耗未完成",
        }
    }
}

#[derive(Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct DailyLivelihood {
    pub day: u32,
    pub food_required_milli: i64,
    pub food_received_milli: i64,
    pub automatic_food_expense: i64,
    pub food_shortfall: Option<FoodShortfall>,
    pub consecutive_shortfall_days: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub automatic_food_offers: Option<Vec<FoodOfferAttempt>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub basic_upkeep: Option<crate::formal_character::upkeep::DailyBasicUpkeep>,
}

impl DailyLivelihood {
    fn nutrition(&self) -> u16 {
        (i128::from(self.food_received_milli) * 1000 / i128::from(self.food_required_milli)) as u16
    }
}

#[derive(Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct FoodOfferAttempt {
    pub seller_or_market: String,
    pub commodity: String,
    pub price_centimes: i64,
    pub price_basis_kg: i64,
    pub desired_kg: i64,
    pub offered_kg: i64,
    pub affordable_kg_at_quote: i64,
    pub purchased_kg: i64,
    pub paid_centimes: i64,
}

impl FoodOfferAttempt {
    fn valid(&self) -> bool {
        !self.seller_or_market.is_empty()
            && counts_as_food(&self.commodity)
            && self.price_centimes > 0
            && matches!(self.price_basis_kg, 1 | 1000)
            && self.desired_kg > 0
            && self.offered_kg > 0
            && self.affordable_kg_at_quote >= 0
            && (0..=self.desired_kg.min(self.offered_kg).min(self.affordable_kg_at_quote))
                .contains(&self.purchased_kg)
            && (0..=MAX_AMOUNT).contains(&self.paid_centimes)
            && (self.purchased_kg == 0) == (self.paid_centimes == 0)
    }
}

#[derive(Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct FoodPortion {
    pub commodity: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub public_issue: Option<PublicIssue>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub donor: Option<String>,
    pub allocations: Vec<ConsumptionAllocation>,
}

#[derive(Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct PublicIssue {
    pub center: String,
    pub recipient: String,
    pub day: u32,
    pub quantity_milli: i64,
}

#[derive(Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct FoodIntake {
    pub day: u32,
    pub portions: Vec<FoodPortion>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub full_stock_deductions: bool,
}

#[derive(Serialize)]
pub struct RecordedIntakeEnergy {
    pub converted_kg: i64,
    pub unconverted_kg: i64,
    pub energy: Option<FoodEnergyEstimate>,
}

impl FoodIntake {
    /// Estimate energy only for consumed portions with a documented conversion.
    /// Purchased lots and public issues are separate sources of consumed mass.
    pub fn recorded_energy(&self) -> RecordedIntakeEnergy {
        let mut result = RecordedIntakeEnergy { converted_kg: 0, unconverted_kg: 0, energy: None };
        for portion in &self.portions {
            let mass_kg = portion.public_issue.as_ref().map_or_else(||
                portion.allocations.iter().map(|lot| lot.quantity_milli).sum(), |issue| issue.quantity_milli);
            match recorded_food_energy(&portion.commodity, mass_kg as f64) {
                Some(estimate) => {
                    result.converted_kg += mass_kg;
                    let total = result.energy.get_or_insert(FoodEnergyEstimate {
                        kcal: QuantityRange { lower: 0.0, upper: 0.0 },
                        source: estimate.source,
                    });
                    total.kcal.lower += estimate.kcal.lower;
                    total.kcal.upper += estimate.kcal.upper;
                }
                None => result.unconverted_kg += mass_kg,
            }
        }
        result
    }
}

pub struct PersonLivelihood<'a> {
    pub budget: Option<Balance<'a>>,
    pub food_held_milli: i64,
    pub food_received_today_milli: i64,
    pub last_day: Option<&'a DailyLivelihood>,
    pub last_food_intake: Option<&'a FoodIntake>,
}

#[derive(Default, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Livelihood {
    people: BTreeMap<String, PersonNeeds>,
}

impl Livelihood {
    pub(crate) fn live_records(&self) -> impl Iterator<Item = &str> {
        self.people.values().flat_map(|p| p.today.iter().chain(p.last_intake.iter().flat_map(|i| &i.portions)))
            .flat_map(|p| &p.allocations).map(|a| a.purchase_record_id.as_str())
    }
}

#[derive(Default, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct PersonNeeds {
    today: Vec<FoodPortion>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    today_full_stock_deductions: bool,
    last_day: Option<DailyLivelihood>,
    last_intake: Option<FoodIntake>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    retail_shortfalls: BTreeMap<String, i64>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    retail_accrual: BTreeMap<String, RetailAccrual>,
    #[serde(default, skip_serializing_if = "fuel_carry_is_zero")]
    player_fuel_carry_grams: u16,
}

#[derive(Default, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct RetailAccrual { day: i64, remainder_bp: u16 }

fn fuel_carry_is_zero(grams: &u16) -> bool { *grams == 0 }

impl Livelihood {
    /// Preserve sub-milli demand across changing daily rates and native resumes.
    /// The caller converts the legacy market quote once to 1/10,000 milli-units.
    pub(crate) fn accrue_retail_need(&mut self, person: &str, good: &str, day: i64, daily_bp: u64) -> std::io::Result<i64> {
        if day <= 0 { return Ok(0); }
        let previous = self.people.get(person).and_then(|p| p.retail_accrual.get(good));
        if let Some(previous) = previous {
            if previous.day == day { return Ok(0); }
            if previous.day > day { return Err(crate::formal_save::invalid("家庭需求日期倒退。")); }
        } else if daily_bp == 0 { return Ok(0); }
        let total = u128::from(daily_bp) + previous.map_or(0, |p| u128::from(p.remainder_bp));
        let whole = total / 10000;
        if whole > MAX_AMOUNT as u128 { return Err(crate::formal_save::invalid("累计家庭需求超出范围。")); }
        self.people.entry(person.into()).or_default().retail_accrual.insert(good.into(), RetailAccrual {
            day, remainder_bp: (total % 10000) as u16,
        });
        Ok(whole as i64)
    }

    pub(crate) fn retail_shortfall(&self, person: &str, good: &str) -> i64 {
        self.people.get(person).and_then(|needs| needs.retail_shortfalls.get(good)).copied().unwrap_or(0)
    }

    pub(crate) fn set_retail_shortfall(&mut self, person: &str, good: &str, amount: i64) {
        if amount > 0 {
            self.people.entry(person.into()).or_default().retail_shortfalls.insert(good.into(), amount);
        } else if let Some(needs) = self.people.get_mut(person) {
            needs.retail_shortfalls.remove(good);
        }
    }

    pub(crate) fn can_record_today(&self, person: &str, quantity: i64) -> bool {
        self.people.get(person).is_none_or(|needs| {
            food_quantity(&needs.today).and_then(|total| total.checked_add(quantity)).is_some()
        })
    }

    pub(crate) fn record_food(&mut self, person: &str, good: &str, consumption: &Consumption) {
        let needs = self.people.entry(person.to_owned()).or_default();
        if needs.today.is_empty() {
            needs.today_full_stock_deductions = true;
        }
        record_food(&mut needs.today, good, consumption);
    }
}

impl InitialWorld {
    pub fn pending_public_meal(&self, person: &str) -> Option<&str> {
        let center = self.stock_center(self.market_unit_for_person(person)?, self.current_place(person)?);
        self.macro_economy().local.get(&center)?.public_meals.as_ref()?.pending.get(person).map(String::as_str)
    }

    pub(crate) fn public_meal_requests(&self, day: u32) -> BTreeMap<String, Vec<String>> {
        let mut requests = BTreeMap::<String, Vec<String>>::new();
        for person in self.named_people() {
            let Some(life) = self.person_livelihood(person) else { continue };
            let Some(last) = life.last_day.filter(|l| l.day == day && l.food_shortfall.is_some_and(FoodShortfall::needs_relief))
                else { continue };
            if last.food_required_milli - last.food_received_milli <= life.food_held_milli { continue; }
            let (Some(unit), Some(place)) = (self.market_unit_for_person(person), self.current_place(person)) else { continue };
            requests.entry(self.stock_center(unit, place)).or_default().push(person.to_owned());
        }
        requests
    }

    // These links cannot be checked by livelihood_diagnostics until the
    // native market books, including the matching warehouses, are restored.
    pub(crate) fn validate_public_meals(&self, day: u32) -> std::io::Result<()> {
        use crate::formal_save::invalid;
        let mut pending = BTreeSet::new();
        let mut issued = BTreeMap::new();
        let markets = &self.macro_economy().local;
        for (center, node) in markets {
            let Some(book) = node.public_meals.as_ref() else { continue };
            if day == 0 || book.day != day || !(0.0..1.0).contains(&book.fraction)
                || !book.reviewed && !book.pending.is_empty()
                || !book.cursor.is_empty() && self.person(&book.cursor).is_none() {
                return Err(invalid("公粮轮领日期、余数或轮次不符"));
            }
            let mut held = BTreeMap::<&str, usize>::new();
            for (person, good) in &book.pending {
                if !counts_as_food(good) || !crate::formal_macro::staple_good(good) || !pending.insert(person)
                    || !self.person_livelihood(person).and_then(|life| life.last_day)
                        .is_some_and(|l| l.day == day && l.food_received_milli < l.food_required_milli
                            && l.food_shortfall.is_some_and(FoodShortfall::needs_relief)) {
                    return Err(invalid("公粮待领人、品种或缺口不符"));
                }
                *held.entry(good).or_default() += 1;
            }
            for (good, kg) in held {
                if !node.covers_public_meals(good, kg, book.emergency) {
                    return Err(invalid("公粮待领份额超过可动用实物"));
                }
            }
            for (person, good) in &book.issued {
                if issued.insert(person, (center, good)).is_some() { return Err(invalid("重复公粮领用")); }
            }
        }
        for (person, needs) in &self.livelihood.people {
            let Some(intake) = &needs.last_intake else { continue };
            for portion in &intake.portions {
                let Some(issue) = &portion.public_issue else { continue };
                if !markets.contains_key(&issue.center) || issue.day == day
                    && issued.remove(person) != Some((&issue.center, &portion.commodity)) {
                    return Err(invalid("公粮消费与出库凭证不符"));
                }
            }
        }
        if !issued.is_empty() { return Err(invalid("公粮出库缺少消费凭证")); }
        Ok(())
    }

    pub(crate) fn settle_retail_need(&mut self, person: &str, good: &str, accrued: i64) -> std::io::Result<i64> {
        let due = self.livelihood.retail_shortfall(person, good).checked_add(accrued)
            .filter(|amount| (0..=MAX_AMOUNT).contains(amount))
            .ok_or_else(|| crate::formal_save::invalid("累计家庭需求超出范围。"))?;
        let mut remaining = due;
        if let Some(holding) = self.holdings.get_mut(person).and_then(|stock| stock.get_mut(good)) {
            let used = holding.available().min(due);
            if used > 0 {
                holding.consume(used)?;
                remaining -= used;
            }
        }
        self.livelihood.set_retail_shortfall(person, good, remaining);
        Ok(remaining)
    }

    pub fn person_livelihood(&self, person: &str) -> Option<PersonLivelihood<'_>> {
        self.person(person)?;
        let needs = self.livelihood.people.get(person);
        Some(PersonLivelihood {
            budget: self.ledger().default_account(person),
            food_held_milli: MEAL_GOODS.iter().fold(0i64, |sum, good| {
                sum.saturating_add(self.person_holding_milli(person, good))
            }),
            food_received_today_milli: needs
                .and_then(|needs| food_quantity(&needs.today))
                .unwrap_or(0).min(self.staple_weight_target()),
            last_day: needs.and_then(|needs| needs.last_day.as_ref()),
            last_food_intake: needs.and_then(|needs| needs.last_intake.as_ref()),
        })
    }

    pub(crate) fn livelihood_diagnostics(&self, current_day: u32, target: i64) -> Vec<Diagnostic> {
        let mut errors = Vec::new();
        let error = |person: &str, field: &str, cause: &str| Diagnostic::error(
            "SAVE_LIVELIHOOD_INVALID", "formal_livelihood", "save.restore.integrity", "人物生活结算或食物消费凭据无法恢复", cause)
            .with_record(person).with_field(field);
        for (person, needs) in &self.livelihood.people {
            let died = self.population.death_minute(person);
            if self.person(person).is_none() {
                errors.push(error(person, "people", "生活记录的人物未登记").with_dependency(person));
            }
            // Earlier counters accrued flour and wheat separately. Keep their
            // balances readable without opening a second demand for them.
            for (good, accrual) in &needs.retail_accrual {
                if STAPLES.contains(&good.as_str()) || !self.macro_economy().purchasable(good) {
                    errors.push(error(person, "retail_accrual.commodity", "商品不在非食物零售目录中").with_dependency(good));
                }
                if !(1..=i64::from(current_day)).contains(&accrual.day) || accrual.remainder_bp >= 10000 {
                    errors.push(error(person, "retail_accrual", "零售累计日期或余数超出范围").with_dependency(good));
                }
            }
            for (good, amount) in &needs.retail_shortfalls {
                if STAPLES.contains(&good.as_str()) || !self.macro_economy().purchasable(good) {
                    errors.push(error(person, "retail_shortfalls.commodity", "商品不在非食物零售目录中").with_dependency(good));
                }
                if !(1..=MAX_AMOUNT).contains(amount) {
                    errors.push(error(person, "retail_shortfalls.amount", "零售缺口数量超出范围").with_dependency(good).with_actual(amount.to_string()));
                }
            }
            for (field, portions) in std::iter::once(("today", needs.today.as_slice()))
                .chain(needs.last_intake.as_ref().map(|intake| ("last_intake.portions", intake.portions.as_slice()))) {
                if food_quantity(portions).is_none() {
                    errors.push(error(person, field, "食物分配总量无法安全累计"));
                }
                for (index, portion) in portions.iter().enumerate() {
                    let field = format!("{field}[{index}]");
                    if !counts_as_food(&portion.commodity) {
                        errors.push(error(person, &format!("{field}.commodity"), "消费品不在主食目录中").with_dependency(&portion.commodity));
                    }
                    if let Some(issue) = &portion.public_issue {
                        if !field.starts_with("last_intake.") || !portion.allocations.is_empty() || portion.donor.is_some()
                            || issue.recipient != *person || issue.quantity_milli != 1 || issue.center.is_empty()
                            || !food_quantity(portions).is_some_and(|total| total <= target)
                            || died.is_some_and(|end| i64::from(issue.day) * crate::formal_clock::MINUTES_PER_DAY > end)
                            || issue.day < 2 || !needs.last_intake.as_ref().is_some_and(|i| i.day == issue.day)
                            || !crate::formal_macro::staple_good(&portion.commodity) {
                            errors.push(error(person, &field, "公粮领取人与日期、品种或实领数量不符"));
                        }
                    } else if portion.allocations.is_empty() {
                        errors.push(error(person, &format!("{field}.allocations"), "食物消费缺少采购分配凭据"));
                    }
                    if let Some(donor) = &portion.donor {
                        if donor == person || self.person(donor).is_none() {
                            errors.push(error(person, &format!("{field}.donor"), "食物提供者未登记或与消费者相同").with_dependency(donor));
                        }
                    }
                    for (lot, allocation) in portion.allocations.iter().enumerate() {
                        let field = format!("{field}.allocations[{lot}]");
                        if allocation.quantity_milli <= 0 {
                            errors.push(error(person, &format!("{field}.quantity_milli"), "消费分配数量必须为正")
                                .with_actual(allocation.quantity_milli.to_string()));
                        }
                        let consumer = portion.donor.as_deref().unwrap_or(person);
                        if !self.ledger().has_purchase(consumer, &allocation.purchase_record_id)
                            && !self.inherited_purchase(consumer, &allocation.purchase_record_id) {
                            errors.push(error(person, &format!("{field}.purchase_record_id"), "食物消费找不到所有者的采购凭据")
                                .with_dependency(&allocation.purchase_record_id));
                        }
                        if died.is_some_and(|end| !self.ledger().payment_minute(&format!("purchase:{}", allocation.purchase_record_id))
                            .is_some_and(|minute| minute <= end)) {
                            errors.push(error(person, &format!("{field}.purchase_record_id"), "采购付款缺失或晚于人物死亡时间")
                                .with_dependency(&allocation.purchase_record_id));
                        }
                    }
                }
            }
            // A death between midnights preserves the final, partly settled day's receipts.
            if !needs.today.is_empty() && died.is_none() && self.population.unit_for_person(person).is_none() {
                errors.push(error(person, "today", "当日消费人物没有存活人口或死亡登记").with_dependency(person));
            }
            if needs.player_fuel_carry_grams >= 1000 {
                errors.push(error(person, "player_fuel_carry_grams", "生活燃料余量超出范围"));
            }
            if let Some(last) = &needs.last_day {
                for (field, valid, cause) in [
                    ("last_day.day", (1..=current_day).contains(&last.day), "生活结算日期超出存档时间"),
                    ("last_day.food_required_milli", last.food_required_milli == target, "食物需求与正式配置不一致"),
                    ("last_day.food_received_milli", (0..=target).contains(&last.food_received_milli), "食物收到量超出需求范围"),
                    ("last_day.automatic_food_expense", (0..=MAX_AMOUNT).contains(&last.automatic_food_expense), "自动购粮支出超出范围"),
                    ("last_day.basic_upkeep", last.basic_upkeep.as_ref().is_none_or(|upkeep| upkeep.valid()), "生活燃料购置或消耗记录无效"),
                    ("last_day.food_shortfall", (last.food_received_milli < target) == last.food_shortfall.is_some(), "食物缺口标记与收到量不一致"),
                    ("last_day.consecutive_shortfall_days", (last.consecutive_shortfall_days > 0) == last.food_shortfall.is_some()
                        && last.consecutive_shortfall_days <= last.day, "连续缺粮日数与日期或缺口标记不一致"),
                    ("last_day.food_received_milli", needs.last_intake.as_ref().filter(|intake| intake.day == last.day)
                        .map_or(Some(0), |intake| food_quantity(&intake.portions).map(|actual| actual.min(target)))
                        == Some(last.food_received_milli), "食物收到量与消费凭据不一致"),
                ] {
                    if !valid { errors.push(error(person, field, cause)); }
                }
                if let Some(offers) = &last.automatic_food_offers {
                    for (index, offer) in offers.iter().enumerate() {
                        if !offer.valid() {
                            errors.push(error(person, &format!("last_day.automatic_food_offers[{index}]"), "购粮报价的商品、数量、价格或支出无效")
                                .with_dependency(&offer.seller_or_market));
                        }
                    }
                    if offers.iter().try_fold(0i64, |paid, offer| paid.checked_add(offer.paid_centimes)) != Some(last.automatic_food_expense) {
                        errors.push(error(person, "last_day.automatic_food_expense", "购粮报价累计支出与结算支出不一致"));
                    }
                }
            }
            if let Some(intake) = &needs.last_intake {
                if !needs.last_day.as_ref().is_some_and(|last| (1..=last.day).contains(&intake.day)) {
                    errors.push(error(person, "last_intake.day", "消费日期缺少相容的生活结算日").with_actual(intake.day.to_string()));
                }
                if intake.portions.is_empty() { errors.push(error(person, "last_intake.portions", "已登记消费缺少食物分配")); }
            }
        }
        errors
    }

    pub(crate) fn settle_named_livelihood(
        &mut self,
        day: u32,
        minute: i64,
        target: i64,
    ) -> (BTreeMap<String, u16>, BTreeSet<String>) {
        let people = self.named_people().map(str::to_owned).collect::<Vec<_>>();
        let mut nutrition = BTreeMap::new();
        let mut paid = BTreeSet::new();
        for person in people {
            let mut needs = self.livelihood.people.remove(&person).unwrap_or_default();
            if let Some(last_day) = needs.last_day.as_ref().filter(|record| record.day == day) {
                nutrition.insert(person.clone(), last_day.nutrition());
                self.livelihood.people.insert(person, needs);
                continue;
            }
            let mut portions = std::mem::take(&mut needs.today);
            let full_stock_deductions = std::mem::take(&mut needs.today_full_stock_deductions) || portions.is_empty();
            let mut remaining = (target - food_quantity(&portions).unwrap()).max(0);
            let holdings_result =
                self.eat_held_staples(&person, minute, &mut remaining, &mut portions)
                    .and_then(|_| self.eat_shared_staples(&person, day, minute, &mut remaining, &mut portions));
            if remaining > 0 && holdings_result.is_ok() {
                if let Some((center, commodity)) = self.collect_public_meal(&person, day) {
                    portions.push(FoodPortion {
                        commodity, donor: None, allocations: Vec::new(),
                        public_issue: Some(PublicIssue { center, recipient: person.clone(), day, quantity_milli: 1 }),
                    });
                    remaining -= 1;
                }
            }
            let mut offers = Vec::new();
            let failure = if remaining == 0 {
                None
            } else if holdings_result.is_err() {
                Some(FoodShortfall::TransactionUnavailable)
            } else {
                self.obtain_staples(&person, minute, &mut remaining, &mut offers, &mut portions)
            };
            let basic_upkeep = if person == self.player {
                self.settle_player_fuel(&person, minute, &mut needs.player_fuel_carry_grams)
            } else {
                None
            };
            let expense = offers.iter().map(|offer| offer.paid_centimes).sum();
            let consecutive_shortfall_days = failure.map_or(0, |_| {
                needs.last_day.as_ref().map_or(1, |last| {
                    if last.day.checked_add(1) == Some(day) {
                        last.consecutive_shortfall_days + 1
                    } else {
                        1
                    }
                })
            });
            let outcome = DailyLivelihood {
                day,
                food_required_milli: target,
                food_received_milli: target - remaining,
                automatic_food_expense: expense,
                food_shortfall: failure,
                consecutive_shortfall_days,
                automatic_food_offers: Some(offers),
                basic_upkeep,
            };
            nutrition.insert(person.clone(), outcome.nutrition());
            if expense > 0 { paid.insert(person.clone()); }
            if !portions.is_empty() {
                for portion in &portions {
                    if !matches!(portion.commodity.as_str(), "wheat" | "flour") { continue; }
                    if let Some(due) = needs.retail_shortfalls.get_mut(&portion.commodity) {
                        let eaten = portion.public_issue.as_ref().map_or_else(
                            || portion.allocations.iter().map(|a| a.quantity_milli).sum::<i64>(),
                            |issue| issue.quantity_milli);
                        *due = (*due - eaten).max(0);
                        if *due == 0 { needs.retail_shortfalls.remove(&portion.commodity); }
                    }
                }
                needs.last_intake = Some(FoodIntake { day, portions, full_stock_deductions });
            }
            needs.last_day = Some(outcome);
            self.livelihood.people.insert(person, needs);
        }
        (nutrition, paid)
    }

    fn eat_held_staples(
        &mut self,
        person: &str,
        minute: i64,
        remaining: &mut i64,
        portions: &mut Vec<FoodPortion>,
    ) -> std::io::Result<()> {
        for good in MEAL_GOODS {
            let quantity = (*remaining).min(self.person_holding_milli(person, good));
            if quantity > 0 {
                self.eat_staple(person, minute, good, quantity, remaining, portions)?;
            }
        }
        Ok(())
    }

    fn eat_shared_staples(
        &mut self,
        person: &str,
        day: u32,
        minute: i64,
        remaining: &mut i64,
        portions: &mut Vec<FoodPortion>,
    ) -> std::io::Result<()> {
        if *remaining == 0 { return Ok(()); }
        let donors = self.households.food_donors(person, |other| self.current_place(other))
            .into_iter().map(str::to_owned).collect::<Vec<_>>();
        let target = *remaining + food_quantity(portions).unwrap();
        for donor in donors {
            let needs = self.livelihood.people.get(&donor);
            let fed = needs.and_then(|needs| needs.last_day.as_ref().filter(|last| last.day == day))
                .map_or_else(|| needs.and_then(|needs| food_quantity(&needs.today)).unwrap_or(0), |last| last.food_received_milli);
            let stock = self.person_livelihood(&donor).map_or(0, |livelihood| livelihood.food_held_milli);
            let mut excess = stock.saturating_sub(target.saturating_sub(fed));
            for good in MEAL_GOODS {
                let quantity = (*remaining).min(excess).min(self.person_holding_milli(&donor, good));
                if quantity <= 0 { continue; }
                let shared = self.consume_livelihood_stock(&donor, good, quantity, minute)?;
                record_food(portions, good, &shared);
                portions.last_mut().expect("recorded positive intake").donor = Some(donor.clone());
                *remaining -= quantity;
                excess -= quantity;
            }
            if *remaining == 0 { break; }
        }
        Ok(())
    }

    fn obtain_staples(
        &mut self,
        person: &str,
        minute: i64,
        remaining: &mut i64,
        attempts: &mut Vec<FoodOfferAttempt>,
        portions: &mut Vec<FoodPortion>,
    ) -> Option<FoodShortfall> {
        let Some(account) = self.ledger().default_account(person) else {
            return Some(FoodShortfall::NoCashAccount);
        };
        let mut available = account.available;
        let mut cash_short = false;
        // The protagonist's automatic purchase uses the local market's
        // inventory, tariff-aware quote and seller account, never a remote
        // catalogue or an unsolicited standing order.
        let purchase = if person == self.player {
            Ok(None)
        } else {
            self.buy_local_firm_meal(person, *remaining, minute, |offer| {
                let affordable = available / offer.price;
                cash_short = affordable < *remaining;
                attempts.push(FoodOfferAttempt {
                    seller_or_market: offer.site.to_owned(), commodity: "bread".to_owned(),
                    price_centimes: offer.price, price_basis_kg: 1, desired_kg: *remaining,
                    offered_kg: offer.quantity, affordable_kg_at_quote: affordable,
                    purchased_kg: 0, paid_centimes: 0,
                });
            })
        };

        let firm_unavailable = match purchase {
            Ok(Some(amount)) => {
                let quantity = *remaining;
                let attempt = attempts.last_mut().expect("firm meal has a matching offer");
                attempt.purchased_kg = quantity;
                attempt.paid_centimes = amount;
                return self
                    .eat_staple(person, minute, "bread", quantity, remaining, portions)
                    .err()
                    .map(|_| FoodShortfall::TransactionUnavailable);
            }
            Ok(None) => false,
            Err(_) => true,
        };
        let Some((unit, center, market_id)) = self.current_place(person).and_then(|place| {
            let unit = self.population_unit_at(place)?;
            let market = self.macro_economy().markets().get(unit)?;
            Some((unit.to_owned(), self.stock_center(unit, place), market.id.clone()))
        }) else {
            return Some(if firm_unavailable {
                FoodShortfall::TransactionUnavailable
            } else if cash_short {
                FoodShortfall::InsufficientCash
            } else {
                FoodShortfall::NoReachableMarket
            });
        };
        let mut offers = MealOffers::new(self, &unit, &center, &MEAL_GOODS, 1);
        let mut purchase_failed = firm_unavailable;
        while let Some((price_ticks, price, good, stock)) = offers.next(self) {
            let needed_stock = (*remaining).min(stock);
            let affordable = (i128::from(available) * 1000 * i128::from(crate::formal_macro::PRICE_SCALE)
                / i128::from(price_ticks))
                .min(i128::from(MAX_AMOUNT)) as i64;
            let quantity = needed_stock.min(affordable);
            cash_short |= quantity < needed_stock;
            attempts.push(FoodOfferAttempt {
                seller_or_market: market_id.clone(), commodity: good.to_owned(),
                price_centimes: price, price_basis_kg: 1000, desired_kg: *remaining,
                offered_kg: stock, affordable_kg_at_quote: affordable,
                purchased_kg: 0, paid_centimes: 0,
            });
            if quantity == 0 {
                continue;
            }
            if quantity < *remaining { offers.finish_pricing(self); }
            match self.buy_livelihood_stock(person, &market_id, good, quantity, price, minute, false, Some((&unit, &center))) {
                Ok(amount) => {
                    available -= amount;
                    let attempt = attempts.last_mut().expect("purchase has a matching offer");
                    attempt.purchased_kg = quantity;
                    attempt.paid_centimes = amount;
                    if self
                        .eat_staple(person, minute, good, quantity, remaining, portions)
                        .is_err()
                    {
                        return Some(FoodShortfall::TransactionUnavailable);
                    }
                    if *remaining == 0 {
                        return None;
                    }
                }
                Err(_) => purchase_failed = true,
            }
        }
        Some(if purchase_failed {
            FoodShortfall::TransactionUnavailable
        } else if cash_short {
            FoodShortfall::InsufficientCash
        } else {
            FoodShortfall::InsufficientStock
        })
    }

    fn eat_staple(
        &mut self,
        person: &str,
        minute: i64,
        good: &str,
        quantity: i64,
        remaining: &mut i64,
        portions: &mut Vec<FoodPortion>,
    ) -> std::io::Result<()> {
        let meal = self.consume_livelihood_stock(person, good, quantity, minute)?;
        record_food(portions, good, &meal);
        *remaining -= quantity;
        Ok(())
    }
}

fn food_quantity(portions: &[FoodPortion]) -> Option<i64> {
    portions
        .iter()
        .try_fold(0i64, |quantity, portion| {
            let total = quantity.checked_add(portion.public_issue.as_ref().map_or(0, |r| r.quantity_milli))?;
            portion.allocations.iter().try_fold(total, |sum, allocation| sum.checked_add(allocation.quantity_milli))
        })
}

fn record_food(portions: &mut Vec<FoodPortion>, good: &str, consumption: &Consumption) {
    portions.push(FoodPortion {
        commodity: good.to_owned(),
        public_issue: None,
        donor: None,
        allocations: consumption.allocations.clone(),
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn variable_retail_demand_keeps_fractional_need_and_resumes_without_duplicates() {
        let mut book = Livelihood::default();
        assert_eq!(book.accrue_retail_need("person:test", "flour", 0, 6000).unwrap(),0);
        assert!(book.people.is_empty());
        // 0.6 + 0.1 + 0.6 = 1.3 milli-units. Multiplying the current rate
        // by the day number used to lose the first whole unit entirely.
        assert_eq!(book.accrue_retail_need("person:test", "flour", 1, 6000).unwrap(), 0);
        assert_eq!(book.accrue_retail_need("person:test", "flour", 2, 1000).unwrap(), 0);
        let halfway = serde_json::to_value(&book).unwrap();
        assert_eq!(halfway["people"]["person:test"]["retail_accrual"]["flour"]["remainder_bp"], 7000);
        let mut book: Livelihood = serde_json::from_value(halfway).unwrap();
        // Repeating a settled day must not apply a new quote or consume the carry.
        assert_eq!(book.accrue_retail_need("person:test", "flour", 2, 9000).unwrap(), 0);
        assert_eq!(book.accrue_retail_need("person:test", "flour", 3, 6000).unwrap(), 1);
        assert_eq!(book.people["person:test"].retail_accrual["flour"].remainder_bp, 3000);
        book.set_retail_shortfall("person:test","flour",5);
        let saved = serde_json::to_value(&book).unwrap();
        let mut resumed: Livelihood = serde_json::from_value(saved.clone()).unwrap();
        assert_eq!(resumed.accrue_retail_need("person:test","flour",3,6000).unwrap(),0);
        assert_eq!(resumed.accrue_retail_need("person:test","flour",4,7000).unwrap(),1);
        assert!(resumed.accrue_retail_need("person:test","flour",2,1000).is_err());
        assert_eq!(resumed.retail_shortfall("person:test","flour"),5);
        let mut legacy = saved;
        legacy["people"]["person:test"].as_object_mut().unwrap().remove("retail_accrual");
        let mut legacy: Livelihood = serde_json::from_value(legacy).unwrap();
        assert_eq!(legacy.retail_shortfall("person:test","flour"),5);
        assert_eq!(legacy.accrue_retail_need("person:test","flour",4,7000).unwrap(),0);
    }
    use crate::{formal_bootstrap::WorldBootstrap, formal_clock::MINUTES_PER_DAY};

    const PLAYER: &str = "person:formal_generated_country_fra_0001";
    const WORKER: &str = "person:formal_generated_country_fra_0002";
    const LONDON_NPC: &str = "person:formal_generated_british_isles_1900_0001";

    #[test]
    fn named_meals_use_paid_food_and_shortages_reach_health() {
        let bootstrap = WorldBootstrap::load().unwrap();
        let mut world = bootstrap.create("country_fra").unwrap();
        let market = &world.macro_economy().markets()["country_fra"];
        let price = world.quote_stock("potatoes", 1).unwrap().unit_centimes;
        let local_market = market.id.clone();
        world
            .buy_local_stock(&local_market, "potatoes", 1, price, "player-meal")
            .unwrap();
        let cash_after_manual_purchase = world.balance().unwrap().cash;
        let opening = world.ledger().default_account(LONDON_NPC).unwrap();
        let npc_cash_before = opening.cash;
        let mut held = world.ledger().counter_holds().filter(|(_,payer,_)|*payer==opening.account_id);
        let (reference,_,maximum) = held.next().expect("London opening counter order");
        assert!(held.next().is_none());
        let hold = reference.to_owned();
        let expected_record = format!("personal_life:{}",hold.strip_prefix("counter:").unwrap());
        drop(held);

        {
            let mut relief = bootstrap.restore_native(serde_json::from_value(world.snapshot()).unwrap()).unwrap();
            let center = relief.requisition_test_meals(WORKER);
            relief.advance_migrated_domains(MINUTES_PER_DAY, &BTreeMap::new()).unwrap();
            let good = relief.pending_public_meal(WORKER).expect("resident's share after the household draw").to_owned();
            assert!(relief.pending_public_meal(PLAYER).is_none());
            assert_eq!(relief.person_livelihood(WORKER).unwrap().last_day.unwrap().food_received_milli, 0);
            let saved = relief.snapshot();
            let mut uncovered = saved.clone();
            uncovered["local_markets"][&center]["relief_food"][&good] = 0.into();
            assert!(bootstrap.restore_native(serde_json::from_value(uncovered).unwrap()).is_err());
            let mut relief = bootstrap.restore_native(serde_json::from_value(saved).unwrap()).unwrap();
            assert_eq!(relief.pending_public_meal(WORKER), Some(good.as_str()));
            relief.advance_migrated_domains(MINUTES_PER_DAY, &BTreeMap::new()).unwrap();
            let meal = relief.person_livelihood(WORKER).unwrap();
            let day = meal.last_day.unwrap();
            assert_eq!((day.food_received_milli, day.automatic_food_expense, day.food_shortfall), (1, 0, None));
            assert!(day.automatic_food_offers.as_ref().unwrap().is_empty());
            let [portion] = meal.last_food_intake.unwrap().portions.as_slice() else { panic!("one public portion") };
            assert_eq!(portion.commodity, good);
            assert!(portion.allocations.is_empty() && portion.donor.is_none());
            assert_eq!(portion.public_issue, Some(PublicIssue { center: center.clone(), recipient: WORKER.into(), day: 2, quantity_milli: 1 }));
            assert!(relief.pending_public_meal(WORKER).is_none());
            let mut resaved = relief.snapshot();
            let restored = bootstrap.restore_native(serde_json::from_value(resaved.clone()).unwrap()).unwrap();
            assert_eq!(restored.person_livelihood(WORKER).unwrap().last_food_intake, meal.last_food_intake);
            resaved["local_markets"][&center]["public_meals"]["issued"].as_object_mut().unwrap().remove(WORKER);
            assert!(bootstrap.restore_native(serde_json::from_value(resaved).unwrap()).is_err());
        }

        world
            .advance_migrated_domains(MINUTES_PER_DAY, &BTreeMap::new())
            .unwrap();

        let player = world.person_livelihood(PLAYER).unwrap();
        assert_eq!(player.budget.unwrap().cash, cash_after_manual_purchase);
        assert_eq!(player.food_held_milli, 0);
        let player_day = player.last_day.unwrap();
        assert_eq!(player_day.food_received_milli, 1);
        assert_eq!(player_day.automatic_food_expense, 0);
        assert_eq!(player_day.food_shortfall, None);
        assert_eq!(
            player.last_food_intake.unwrap().portions[0].commodity,
            "potatoes"
        );

        let npc = world.person_livelihood(LONDON_NPC).unwrap();
        assert_eq!(npc.last_day.unwrap().food_received_milli, 1);
        // The staffed counter hands over the paid kilogram before subsistence.
        assert_eq!(npc.last_day.unwrap().automatic_food_expense,0);
        assert!(npc.last_day.unwrap().automatic_food_offers.as_ref().unwrap().is_empty());
        let intake = npc.last_food_intake.unwrap();
        assert_eq!(intake.portions.len(),1);
        let portion = &intake.portions[0];
        assert_eq!(portion.commodity,"wheat");
        assert!(portion.public_issue.is_none() && portion.donor.is_none());
        assert_eq!(portion.allocations.len(),1);
        assert_eq!(world.person_holding_milli(LONDON_NPC,"wheat"),0);
        let allocation = &intake.portions[0].allocations[0];
        assert_eq!(allocation.quantity_milli, 1);
        assert_eq!(allocation.purchase_record_id,expected_record);
        assert!(world
            .ledger()
            .has_purchase(LONDON_NPC, &allocation.purchase_record_id));
        // The day's personal banknote subscription buys backing gold separately.
        let ledger = world.ledger();
        let payer = ledger.default_account(LONDON_NPC).unwrap().account_id;
        let seller = &world.macro_economy().markets()["british_isles_1900"].id;
        let record = &allocation.purchase_record_id;
        let paid = ledger.posted_amount(&format!("purchase:{record}"), payer,
            ledger.default_account(seller).unwrap().account_id, "purchase", record).unwrap();
        let fee = ledger.posted_amount(&format!("service:{hold}"),payer,
            ledger.default_account("firm:opening_london_merchant").unwrap().account_id,"service_fee",&hold).unwrap();
        assert!(paid>0 && fee>0 && paid+fee<=maximum);
        assert!(!ledger.counter_holds().any(|(key,_,_)|key==hold));
        let dealer = "market:specie_exchange";
        let mut trades = ledger.personal_receipts(LONDON_NPC).filter(|r| r.minute == MINUTES_PER_DAY
            && !r.incoming && r.kind == "asset_trade" && r.reference == dealer && r.id.starts_with("specie:"));
        let gold = trades.next().expect("London note subscription paid the specie exchange");
        assert!(trades.next().is_none());
        assert!(gold.amount > 0);
        assert_eq!(ledger.posted_amount(gold.id, payer, ledger.default_account(dealer).unwrap().account_id,
            "asset_trade", dealer), Some(gold.amount));
        assert_eq!(npc.budget.unwrap().cash, npc_cash_before - paid - fee - gold.amount);

        let poor_npc = world.person_livelihood(WORKER).unwrap();
        assert_eq!(
            poor_npc.last_day.unwrap().food_shortfall,
            Some(FoodShortfall::InsufficientCash)
        );
        assert_eq!(poor_npc.last_day.unwrap().consecutive_shortfall_days, 1);
        let attempts = poor_npc.last_day.unwrap().automatic_food_offers.as_ref().unwrap();
        assert!(attempts.iter().any(|offer| offer.offered_kg > 0 && offer.affordable_kg_at_quote == 0));
        assert!(attempts.iter().all(|offer| offer.purchased_kg == 0));
        assert!(poor_npc.last_food_intake.is_none());
        let snapshot = world.snapshot();
        let health: serde_json::Value =
            serde_json::from_str(snapshot["character"].as_str().unwrap()).unwrap();
        assert_eq!(health["people"][WORKER]["health"]["current"], 990);
        assert_eq!(health["people"][LONDON_NPC]["health"]["current"], 1000);

        let mut restored = bootstrap
            .restore_native(serde_json::from_value(snapshot).unwrap())
            .unwrap();
        let restored_npc = restored.person_livelihood(LONDON_NPC).unwrap();
        assert_eq!(restored_npc.last_day, npc.last_day);
        assert_eq!(restored_npc.last_food_intake, npc.last_food_intake);

        restored
            .advance_migrated_domains(2 * MINUTES_PER_DAY, &BTreeMap::new())
            .unwrap();
        let worker = restored.person_livelihood(WORKER).unwrap();
        let worker_day = worker.last_day.unwrap();
        assert_eq!(worker_day.food_shortfall, None);
        assert_eq!(worker_day.consecutive_shortfall_days, 0);
        assert!(worker_day.automatic_food_expense > 0);
        let attempts = worker_day.automatic_food_offers.as_ref().unwrap();
        assert_eq!(attempts.iter().map(|offer| offer.purchased_kg).sum::<i64>(), 1);
        assert_eq!(attempts.iter().map(|offer| offer.paid_centimes).sum::<i64>(), worker_day.automatic_food_expense);
        // Firm quotes name the Paris retail site, while the receipt credits
        // the firm. Statistical sellers already quote their market ID.
        let seller = match attempts.iter().find(|o|o.purchased_kg==1).unwrap().seller_or_market.as_str() {
            "site:opening_paris_bakery:paris" => "firm:opening_paris_bakery",
            "site:opening_paris_workshop:paris" => "firm:opening_paris_workshop",
            market => market,
        };
        let intake = worker.last_food_intake.unwrap();
        assert_eq!(intake.day,worker_day.day);
        assert_eq!(intake.portions.len(),1);
        assert_eq!(intake.portions[0].allocations.len(),1);
        assert_eq!(intake.portions[0].allocations[0].quantity_milli,1);
        let record = &intake.portions[0].allocations[0].purchase_record_id;
        assert!(restored.ledger().has_purchase(WORKER,record));
        assert_eq!(restored.ledger().posted_amount(&format!("purchase:{record}"),
            restored.ledger().default_account(WORKER).unwrap().account_id,
            restored.ledger().default_account(seller).unwrap().account_id, "purchase",record),
            Some(worker_day.automatic_food_expense));
        let wage = restored
            .ledger()
            .personal_receipts(WORKER)
            .find(|receipt| receipt.incoming && receipt.kind == "wage")
            .unwrap();
        assert_eq!(wage.minute, 3 * MINUTES_PER_DAY);
        assert_eq!(
            worker.budget.unwrap().cash,
            wage.amount - worker_day.automatic_food_expense
        );
    }

    #[test]
    fn records_all_manual_stock_deductions_and_loads_earlier_unsettled_meals() {
        let bootstrap = WorldBootstrap::load().unwrap();
        let mut world = bootstrap.create("country_fra").unwrap();
        let market = &world.macro_economy().markets()["country_fra"];
        let price = world.quote_stock("potatoes", 3).unwrap().unit_centimes;
        let market_id = market.id.clone();
        assert!(!counts_as_food("vegetable_oil"));
        assert!(!counts_as_food("sugar"));
        for good in ["wheat", "flour"] {
            assert!(!STAPLES.contains(&good));
            let quote = world.quote_stock(good, 1).unwrap();
            let cash = world.balance().unwrap().cash;
            world.buy_local_stock(&market_id, good, 1, quote.unit_centimes, good).unwrap();
            assert_eq!(world.balance().unwrap().cash, cash - quote.amount_centimes);
            world.consume_purchased_stock(good, 1).unwrap();
            assert_eq!(world.person_holding_milli(PLAYER, good), 0);
            world.livelihood.set_retail_shortfall(PLAYER, good, 2);
        }
        world.buy_local_stock(&market_id, "potatoes", 3, price, "pantry").unwrap();
        world.consume_purchased_stock("potatoes", 1).unwrap();
        let mut old = world.snapshot();
        old["livelihood"]["people"][PLAYER].as_object_mut().unwrap().remove("today_full_stock_deductions");
        let mut restored = bootstrap.restore_native(serde_json::from_value(old).unwrap()).unwrap();

        for (active, all_stock_deductions) in [(&mut world, true), (&mut restored, false)] {
            active.consume_purchased_stock("potatoes", 2).unwrap();
            active.advance_migrated_domains(MINUTES_PER_DAY, &BTreeMap::new()).unwrap();
            let livelihood = active.person_livelihood(PLAYER).unwrap();
            assert_eq!(livelihood.last_day.unwrap().food_received_milli, 1);
            let intake = livelihood.last_food_intake.unwrap();
            assert_eq!(food_quantity(&intake.portions), Some(5));
            assert_eq!(intake.full_stock_deductions, all_stock_deductions);
            assert_eq!(intake.recorded_energy().unconverted_kg, 5);
            for good in ["wheat","flour"] {
                assert_eq!(active.livelihood.retail_shortfall(PLAYER,good),1);
                assert_eq!(intake.portions.iter().filter(|p|p.commodity==good).count(),1);
            }
            let snapshot = active.snapshot();
            assert_eq!(bootstrap.restore_native(serde_json::from_value(snapshot.clone()).unwrap()).unwrap().snapshot(), snapshot);
        }
    }
}

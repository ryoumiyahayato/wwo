//! Named-character subsistence settled through existing local retail.
use crate::{formal_bootstrap::InitialWorld, formal_ledger::MAX_AMOUNT, formal_livelihood::FoodShortfall};
use serde::{Deserialize, Serialize};

// The manual-household base rate uses 0.24 kg of coal per person per day.
// Retail inventory is denominated in whole kilograms: carry only the fraction,
// never a debt for days when the household could not buy fuel.
const FUEL_GRAMS_PER_DAY: u16 = 240;
const FUEL: &str = "coal";

#[derive(Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct DailyBasicUpkeep {
    pub fuel_used: bool,
    pub expense_centimes: i64,
}

impl DailyBasicUpkeep {
    pub(crate) fn valid(&self) -> bool {
        (0..=MAX_AMOUNT).contains(&self.expense_centimes)
    }
}

pub(crate) fn food_shortfall_notice(previous: Option<FoodShortfall>, current: Option<FoodShortfall>) -> Option<String> {
    current.filter(|reason| Some(*reason) != previous)
        .map(|reason| format!("今日未能吃足：{}", reason.label()))
}

impl InitialWorld {
    pub(crate) fn settle_player_fuel(
        &mut self, person: &str, minute: i64, carry_grams: &mut u16,
    ) -> Option<DailyBasicUpkeep> {
        let place = self.current_place(person)?;
        let unit = self.population_unit_at(place)?.to_owned();
        let center = self.stock_center(&unit, place);
        let market = self.macro_economy().markets().get(&unit)?.id.clone();
        let accrued = *carry_grams + FUEL_GRAMS_PER_DAY;
        *carry_grams = accrued % 1000;
        if accrued < 1000 { return None; }
        let mut expense_centimes = 0;
        if self.person_holding_milli(person, FUEL) < 1 {
            let quoted = self.retail_quote_at(&unit, &center, FUEL, 1).ok().and_then(|quote|
                self.ledger().default_account(person)
                    .filter(|account| account.available >= quote.amount_centimes)
                    .map(|_| quote.unit_centimes));
            if let Some(price) = quoted {
                expense_centimes = self.buy_livelihood_stock(person, &market, FUEL, 1, price,
                    minute, false, Some((&unit, &center))).unwrap_or(0);
            }
        }
        // Coal is an energy input, not food. Settle only this explicitly
        // budgeted domestic fuel without broadening manual consumption rules.
        let fuel_used = self.holdings.get_mut(person).and_then(|stock| stock.get_mut(FUEL))
            .is_some_and(|holding| holding.consume(1).is_ok());
        Some(DailyBasicUpkeep { fuel_used, expense_centimes })
    }
}

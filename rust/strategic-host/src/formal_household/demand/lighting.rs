//! A single ordinary lamp order. The kitchen has already checked out and
//! reserved meal bids and factory inputs are outside the remaining shelf.
use super::{allocate_stock, mul_div, precise_expense, Account, Good, Purchases};

#[derive(Clone, Debug, Default, serde::Serialize)]
pub(crate) struct LampReceipt {
    #[serde(skip_serializing_if = "zero_price")]
    pub kerosene_ticks_per_tonne: u64,
    #[serde(skip_serializing_if = "zero_price")]
    pub vegetable_ticks_per_tonne: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub vegetable_minus_kerosene_ticks_per_tonne: Option<i64>,
    pub surplus_kg: u64,
    pub outstanding_industrial_kg: u64,
    pub kitchen_kg: [u64; 5],
    pub order_kg: [u64; 5],
    pub substituted_kg: [u64; 5],
    pub vegetable_centimes: [u64; 5],
    pub pending_kerosene_kg: [u64; 5],
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reserve_requested_kg: Option<[u64; 5]>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reserve_bought_kg: Option<[u64; 5]>,
}

fn zero_price(price: &u64) -> bool { *price == 0 }

impl LampReceipt {
    /// Aggregate quantities and bills. Prices describe a single market.
    pub(crate) fn include(&mut self, market: &Self) {
        self.surplus_kg += market.surplus_kg;
        self.outstanding_industrial_kg += market.outstanding_industrial_kg;
        for c in 0..5 {
            self.kitchen_kg[c] += market.kitchen_kg[c];
            self.order_kg[c] += market.order_kg[c];
            self.substituted_kg[c] += market.substituted_kg[c];
            self.vegetable_centimes[c] += market.vegetable_centimes[c];
            self.pending_kerosene_kg[c] += market.pending_kerosene_kg[c];
            if let Some(kg) = market.reserve_requested_kg {
                self.reserve_requested_kg.get_or_insert([0; 5])[c] += kg[c];
            }
            if let Some(kg) = market.reserve_bought_kg {
                self.reserve_bought_kg.get_or_insert([0; 5])[c] += kg[c];
            }
        }
    }
}

pub(crate) struct LampBid {
    pub kerosene: usize,
    pub vegetable: usize,
    /// Whole kg left to burn today after drawing this class's paid reserve.
    /// Substitution by weight does not imply equal light output.
    pub burn_limit: [u64; 5],
    pub daily_limit: Option<[u64; 5]>,
    pub receipt: LampReceipt,
    // Checkout scratch only. No hold or additional debit is posted.
    pub pending_wallet_centimes: Option<[u64; 5]>,
}

impl LampBid {
    // V42. Only repeat the unfilled part of the original quantity quote.
    // The pending-order pass has already deducted its bids from both limits.
    // No deferred failure is an outstanding order or a second invoice.
    pub(super) fn restock(&mut self, stock: &mut [u64], accounts: &mut [Account; 5],
        result: &mut Purchases, cash: [u64; 5], discretionary: [u64; 5], basic: [u64; 5]) {
        let Some(wanted) = self.receipt.reserve_requested_kg else { return };
        if let Some(pending) = self.pending_wallet_centimes.as_mut() {
            for c in 0..5 {
                // The last lamp bid is affordable only after the earlier
                // claims on this purse. Capture the full unfilled book once,
                // before purchases for future days change the cash balance.
                if self.receipt.pending_kerosene_kg[c] > 0 {
                    pending[c] = accounts[c].cash - cash[c];
                }
            }
        }
        let k = self.kerosene;
        let p = self.receipt.kerosene_ticks_per_tonne;
        let bids = std::array::from_fn(|c| {
            let bought = result.by_class[k][c];
            if p == 0 || bought + self.receipt.substituted_kg[c] < self.receipt.order_kg[c] { return 0; }
            let free = cash[c].saturating_sub(basic[c].saturating_mul(super::SAVINGS_DAYS))
                .min(discretionary[c]).min(accounts[c].cash);
            if free == 0 { return 0; }
            let paid = precise_expense(bought, p);
            let budget = precise_expense(self.receipt.order_kg[c] + wanted[c], p)
                .saturating_sub(self.receipt.vegetable_centimes[c]).min(paid.saturating_add(free));
            wanted[c].min(mul_div(budget, 1000 * crate::formal_macro::PRICE_SCALE as u64, p)
                .saturating_sub(bought))
        });
        let lots = allocate_stock(stock[k].saturating_sub(result.unfilled_funded[k]), bids);
        self.receipt.reserve_bought_kg = Some(lots);
        for (c, kg) in lots.into_iter().enumerate() {
            let bought = result.by_class[k][c];
            let charge = precise_expense(bought + kg, p) - precise_expense(bought, p);
            accounts[c].cash -= charge;
            accounts[c].spending += charge;
            stock[k] -= kg;
            result.by_class[k][c] += kg;
            result.bought[k] += kg;
            result.demand[k] += kg;
        }
    }

    /// A bid for later delivery starts a fresh bill. Today's dearer
    /// substitute may have used up part of the original lamp allowance.
    pub(super) fn pending(&mut self, c: usize, paid_kg: u64, funded: u64) -> u64 {
        let r = &mut self.receipt;
        let p = r.kerosene_ticks_per_tonne;
        let available = precise_expense(r.order_kg[c], p)
            .saturating_sub(precise_expense(paid_kg, p))
            .saturating_sub(r.vegetable_centimes[c]);
        let pending = if r.substituted_kg[c] == 0 { funded } else {
            funded.min(mul_div(available, 1000 * crate::formal_macro::PRICE_SCALE as u64, p))
        };
        r.pending_kerosene_kg[c] = pending;
        pending
    }

    /// Call once after both survival passes. Any outstanding food order
    /// takes precedence, even when its buyer cannot currently pay.
    pub(super) fn quote(&mut self, goods: &[Good], stock: &[u64], missing: &[[u64; 5]]) {
        let v = self.vegetable;
        self.receipt.kerosene_ticks_per_tonne = goods[self.kerosene].price;
        self.receipt.vegetable_ticks_per_tonne = goods[v].price;
        self.receipt.vegetable_minus_kerosene_ticks_per_tonne =
            Some(goods[v].price as i64 - goods[self.kerosene].price as i64);
        if goods[v].price > 0 && missing[v] == [0; 5] {
            self.receipt.surplus_kg = stock[v].saturating_sub(self.receipt.outstanding_industrial_kg);
        }
    }

    /// Use the original ordinary pass and refill. Reduced kerosene orders
    /// flow through the existing missing-order and free-cash calculation.
    pub(super) fn fill(
        &mut self, mut wanted: [u64; 5], orders: &mut [u64; 5],
        stock: &mut [u64], accounts: &mut [Account; 5], result: &mut Purchases,
        remaining: &mut [u64; 5], discretionary: &mut [u64; 5],
    ) {
        let k = self.kerosene;
        let v = self.vegetable;
        let receipt = &mut self.receipt;
        let kp = receipt.kerosene_ticks_per_tonne;
        let vp = receipt.vegetable_ticks_per_tonne;
        let scale = 1000 * crate::formal_macro::PRICE_SCALE as u64;
        // A shortage may switch fuels, but cannot increase the original
        // order's full-price spending ceiling or claim another class's cash.
        let mut room: [u64; 5] = std::array::from_fn(|c| {
            receipt.order_kg[c] = orders[c] + receipt.substituted_kg[c];
            let offered = result.by_class[k][c] + receipt.substituted_kg[c] + wanted[c];
            precise_expense(offered, kp)
                .saturating_sub(precise_expense(result.by_class[k][c], kp))
                .saturating_sub(receipt.vegetable_centimes[c])
                .min(remaining[c]).min(discretionary[c]).min(accounts[c].cash)
        });
        for i in if vp < kp { [v, k] } else { [k, v] } {
            if stock[i] == 0 || i == v && receipt.surplus_kg == 0 { continue; }
            let price = if i == k { kp } else { vp };
            let bought = if i == k { result.by_class[k] } else {
                std::array::from_fn(|c| receipt.kitchen_kg[c] + receipt.substituted_kg[c])
            };
            let bids = std::array::from_fn(|c| {
                let paid = precise_expense(bought[c], price);
                let can_buy = mul_div(paid.saturating_add(room[c]), scale, price)
                    .saturating_sub(bought[c]);
                let q = wanted[c].min(can_buy);
                if i == k { q } else {
                    q.min(self.burn_limit[c].saturating_sub(result.by_class[k][c])
                        .saturating_sub(receipt.substituted_kg[c]))
                }
            });
            let available = if i == v {
                stock[i].saturating_sub(receipt.outstanding_industrial_kg)
            } else { stock[i] };
            for (c, q) in allocate_stock(available, bids).into_iter().enumerate() {
                if q == 0 { continue; }
                // The kitchen and lamp get separate physical lines on
                // the same vegetable invoice, including both refill passes.
                let cost = precise_expense(bought[c] + q, price) - precise_expense(bought[c], price);
                room[c] -= cost;
                remaining[c] -= cost;
                discretionary[c] -= cost;
                accounts[c].cash -= cost;
                accounts[c].spending += cost;
                stock[i] -= q;
                wanted[c] -= q;
                if i == k {
                    result.bought[k] += q;
                    result.by_class[k][c] += q;
                } else {
                    receipt.substituted_kg[c] += q;
                    receipt.vegetable_centimes[c] += cost;
                    orders[c] -= q;
                    result.demand[k] -= q;
                }
            }
        }
    }
}

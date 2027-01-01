//! Same-price headroom for one extra original lot. No advance against
//! unsigned demand, no second shift and no additional daily coal order.
use super::*;

const FIRM: &str = "firm:paris_clichy_1890";
const LOT: u64 = 60;
const BLOCK: u64 = crate::formal_macro::paris_lighting::arcs::KWH;

// Keep every class's award on a curtailed run. A municipal block that
// already fitted a shorter run must still fit that run after the refill.
pub(super) fn fit(line: &MeterContract, day: i64, lots: i64, original: i64, prices: [i64; 2]) -> [u64; 5] {
    let base = line.units();
    let public = prices.map(|p| p > 0);
    let mut room = lots as u64 * LOT;
    let mut lamps = 0;
    for _ in public.into_iter().filter(|&on| on) {
        lamps += BLOCK;
        if lots == line.batches {
            room = room.min((base + lamps).div_ceil(LOT) * LOT - lamps);
        }
    }
    let upper = room.min(lots as u64 * LOT - lamps)
        .min(line.affordable_kwh.iter().sum()).min(dispatch::lighting::home_limit(day, true));
    let spare = std::array::from_fn(|i| line.affordable_kwh[i].saturating_sub(line.signed_kwh[i]));
    for homes in (base + 1..=upper).rev() {
        if dispatch::entry_fits(day, homes, public[0], public[1], lots, original) {
            if let Some(order) = tail::extend(line.signed_kwh, spare, homes - base, LOT) { return order; }
        }
    }
    line.signed_kwh
}

#[derive(Clone, Serialize)]
pub(crate) struct WatchOffer {
    scheduled: i64,
    original: i64,
    prepaid_kg: i64,
    shelf_kg: i64,
    home_limit_kwh: u64,
    next_lot: &'static str,
    landed_limit: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    public_prices: Option<[i64; 2]>,
}

impl WatchOffer {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn quote(line: &MeterContract, day: i64, scheduled: i64, original: i64,
        home_limit_kwh: u64, prepaid_kg: i64, shelf_kg: i64, coal: f64, wage: f64, public: bool,
        public_prices: Option<[i64; 2]>) -> Self {
        if let Some(prices) = public_prices {
            let mut offer = Self { scheduled, original, prepaid_kg, shelf_kg, home_limit_kwh,
                next_lot: "未报价", landed_limit: None, public_prices };
            offer.reprice(line, day, prices, coal);
            return offer;
        }
        let n = line.batches + 1;
        let units = n as u64 * 60;
        let lots = n as f64;
        let gross = line.wholesale_centimes_per_mwh * units as f64 / 1000.;
        let margin = gross - wage - lots * coal;
        let mut landed_limit = None;
        let next_lot = if public {
            "公灯联单另计"
        } else if n > original {
            "原机已到上限"
        } else if n > scheduled {
            "排班额度不足"
        } else if !dispatch::entry_fits(day, units, false, false, n, original) {
            "住宅时窗或线路不足"
        } else if line.batches < 1 || line.units() + 60 != units {
            "无完整住宅前批"
        } else if line.affordable_kwh.iter().sum::<u64>() < units {
            "同价有款量不足整批"
        } else if margin <= 0. || gross.round() < (lots * coal).round() + wage.round() {
            "同价未覆盖整班成本"
        } else if prepaid_kg.saturating_add(shelf_kg) < n * 50 {
            // Preserve half the replacement margin. Even if the whole
            // watch reprices, the integer invoice must cover payroll too.
            let ceiling = (lots * coal + margin * 0.5)
                .min(gross.round() - wage.round() + 0.5) / (lots * 0.05);
            if ceiling > coal / 0.05 { landed_limit = Some(ceiling); }
            "报价时可用煤不足"
        } else {
            "同价整批条件具备，未获签"
        };
        Self { scheduled, original, prepaid_kg, shelf_kg, home_limit_kwh, next_lot, landed_limit,
            public_prices: None }
    }

    fn reprice(&mut self, line: &MeterContract, day: i64, prices: [i64; 2], coal: f64) {
        let n = line.batches + 1;
        if n > self.original { self.next_lot = "原机已到上限"; return; }
        if n > self.scheduled { self.next_lot = "排班额度不足"; return; }
        let lamps = prices.iter().filter(|&&p| p > 0).count() as u64 * BLOCK;
        let prior = line.batches as u64 * LOT;
        if line.units() + lamps != prior {
            self.next_lot = "现班仍有未配容量";
            return;
        }
        let homes = fit(line, day, n, self.original, prices).iter().sum::<u64>();
        let extra = homes - line.units();
        if extra * 40 < LOT {
            self.next_lot = if line.affordable_kwh.iter().sum::<u64>().saturating_sub(line.units()) < 2 {
                "同价有款尾量不足"
            } else { "时窗、线路或分层余量不足" };
            return;
        }
        // The original crew is paid once. Neither municipal maintenance
        // nor cash brought forward on the household meters earns a margin.
        let rate = line.wholesale_centimes_per_mwh;
        let invoice = |q: u64| {
            let lots = if lamps == 0 { q as f64 / 1000. * 1000. / LOT as f64 }
                else { q as f64 / LOT as f64 };
            rate * LOT as f64 / 1000. * lots + prices.iter().sum::<i64>() as f64
        };
        let gross = invoice(homes);
        let old = invoice(line.units());
        let lots = n as f64;
        let wage = line.payroll_centimes;
        let full = gross - wage - lots * coal;
        let marginal = extra as f64 * rate / 1000. - coal;
        let headroom = (full / lots).min(marginal);
        let rounded = (gross.round() - wage.round()).min(
            gross.round() - old.round() + (line.batches as f64 * coal).round());
        if headroom <= 0. || (lots * coal).round() > rounded {
            self.next_lot = "同价未覆盖追加煤或整班成本";
            return;
        }
        if self.prepaid_kg.saturating_add(self.shelf_kg) >= n * 50 {
            self.next_lot = "同价追加条件具备，未获签";
            return;
        }
        // Half the smaller margin, strictly below the next rounded bill.
        let ceiling = ((coal + headroom * 0.5) / 0.05)
            .min(((rounded + 0.5) / (lots * 0.05)).next_down());
        if ceiling > coal / 0.05 { self.landed_limit = Some(ceiling); }
        self.next_lot = "报价时可用煤不足";
    }

    pub(crate) fn notes(&self, base: f64, line: &MeterContract) -> [String; 2] {
        [format!("已接户照明基量 {:.3} 千瓦时 · 报价愿购 {} · 有款 {} · 时窗上限 {}",
            base * 1000., line.wanted_kwh.iter().sum::<u64>(), line.affordable_kwh.iter().sum::<u64>(),
            self.home_limit_kwh),
         format!("原机排班上限 {} 批 · 报价时厂存煤 {} 千克 · 市场现煤 {} 千克 · 追加整批评估　{}",
            self.scheduled.min(self.original), self.prepaid_kg, self.shelf_kg, self.next_lot)]
    }
}

impl LocalMarket {
    pub(crate) fn clichy_coal_offer(&self, day: i64, ledger: &Ledger) -> Option<(f64, f64)> {
        let meter = self.power.as_ref().filter(|p| p.day == day && p.settled)?;
        let circuits = meter.circuits.as_ref()?;
        let line = circuits.contract.as_ref()?;
        let plan = line.reserve.as_ref()?;
        let price = plan.landed_limit?;
        let actual = circuits.generator_dispatch.get(FIRM)?;
        let sold = line.units();
        if meter.purchased_milli_mwh != sold || line.status != "delivered"
            || line.direct_batches != Some(line.batches)
            || actual.actual_payroll_centimes? != line.payroll_centimes
            || actual.priced_batches != line.batches
            || ledger.default_account(FIRM)?.account_id != actual.account { return None; }
        if let Some(prices) = plan.public_prices {
            for (price, order) in prices.into_iter().zip([circuits.avenue.as_deref(), circuits.square.as_deref()]) {
                if price > 0 && !order.is_some_and(|s| s.closed && s.day == day && s.status == "delivered"
                    && s.paid_centimes == price && s.delivered_kwh == BLOCK) { return None; }
            }
            if circuits.residential_purchase_milli_mwh_by_class != line.signed_kwh
                || sold + circuits.municipal_kwh() as u64 != line.batches as u64 * LOT
                || actual.wholesale_invoice_centimes != actual.quoted_sale_centimes.round() as i64
                || actual.new_receivable_centimes != 0 { return None; }
        } else if circuits.municipal_kwh() != 0 { return None; }
        let wanted = (line.batches + 1) * 50;
        let before = wanted - plan.prepaid_kg - plan.shelf_kg;
        let left = (plan.prepaid_kg - line.batches * 50).max(0);
        let stock = &self.goods["coal"];
        if stock.input_price() >= price { return None; }
        let shelf = (stock.inventory.max(0.) * 1000.).floor() as i64;
        let gap = before.min(wanted - left - shelf).min(50);
        let cover = ((wanted - left) as f64 * price / 1000.).ceil() + line.payroll_centimes.ceil();
        (gap > 0 && self.producer_cash >= cover
            && ledger.operating_cash(&actual.account, FIRM) >= cover as i64)
            .then_some((gap as f64 / 1000., price))
    }
}

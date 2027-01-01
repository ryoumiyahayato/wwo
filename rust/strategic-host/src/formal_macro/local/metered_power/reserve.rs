//! Same-price headroom for one extra original lot. No advance against
//! unsigned demand, no second shift and no additional daily coal order.
use super::*;

const FIRM: &str = "firm:paris_clichy_1890";

#[derive(Clone, Serialize)]
pub(crate) struct WatchOffer {
    scheduled: i64,
    original: i64,
    prepaid_kg: i64,
    shelf_kg: i64,
    home_limit_kwh: u64,
    next_lot: &'static str,
    landed_limit: Option<f64>,
}

impl WatchOffer {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn quote(line: &MeterContract, day: i64, scheduled: i64, original: i64,
        home_limit_kwh: u64, prepaid_kg: i64, shelf_kg: i64, coal: f64, wage: f64, public: bool) -> Self {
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
        Self { scheduled, original, prepaid_kg, shelf_kg, home_limit_kwh, next_lot, landed_limit }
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
            || actual.priced_batches != line.batches || circuits.municipal_kwh() != 0
            || ledger.default_account(FIRM)?.account_id != actual.account { return None; }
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

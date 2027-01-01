//! Last Baku dispatch calculation. Never reconstruct a historical invoice
//! using prices after the daily clearing. No read path changes settlement.
use super::IndustrialPlant;
use serde::Serialize;
use std::collections::BTreeMap;

#[derive(Serialize)]
pub(crate) struct StillCost {
    #[serde(skip)]
    pub field_quote: Option<super::branobel::feed::FeedQuote>,
    pub minute: i64,
    pub prior_close_hour: i64,
    pub account: String,
    pub operator: String,
    pub method: String,
    pub original: bool,
    pub commission_batches: Option<i64>,
    pub mandate: bool,
    pub quote: Bill,
    pub executed: Option<Bill>,
    pub advanced: bool,
    pub credit_stock_used: BTreeMap<String, i64>,
}

#[derive(Serialize)]
pub(crate) struct Bill {
    batches: i64,
    posts: i64,
    hours: i64,
    inputs: BTreeMap<String, Input>,
    outputs: BTreeMap<String, Product>,
    wholesale_centimes: f64,
    replacement_centimes: f64,
    spot_centimes: f64,
    payroll_centimes: f64,
    net_if_offset_centimes: i64,
}

#[derive(Serialize)]
struct Input {
    milli: i64,
    opening_and_credit_milli: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    own_receipt_milli: Option<i64>,
    direct_milli: i64,
    unit_centimes: f64,
}

#[derive(Serialize)]
struct Product {
    milli: i64,
    unit_centimes: f64,
}

impl Bill {
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn at_dispatch(plant: &IndustrialPlant, batches: i64, crew: i64,
        input: impl Fn(&str) -> f64, price: impl Fn(&str) -> f64,
        direct: Option<&BTreeMap<String, i64>>, sale: f64, replacement: f64, spot: f64,
        payroll: f64, net: i64) -> Self {
        let posts = plant.assigned_posts(batches, crew);
        let inputs = plant.inputs.iter().map(|(id, &qty)| {
            let milli = qty * batches;
            (id.clone(), Input {
                milli, unit_centimes: input(id),
                opening_and_credit_milli: plant.remaining_material_milli(id).min(milli),
                own_receipt_milli: None,
                direct_milli: direct.and_then(|m| m.get(id)).copied().unwrap_or_default(),
            })
        }).collect();
        let outputs = plant.outputs.iter().map(|(id, &qty)| {
            (id.clone(), Product { milli: plant.output_lots(id, qty).total(batches), unit_centimes: price(id) })
        }).collect();
        Self { batches, posts, hours: posts * plant.shift_hours(), inputs, outputs,
            wholesale_centimes: sale, replacement_centimes: replacement, spot_centimes: spot,
            payroll_centimes: payroll, net_if_offset_centimes: net }
    }
}

impl StillCost {
    pub(crate) fn notes(&self, day: i64) -> Vec<String> {
        let q = &self.quote;
        let method = match self.method.as_str() {
            "oil_refinery.cracking" => "热裂化",
            _ if self.original && q.batches > 1 => "首批原装蒸馏，后批目录扩建",
            _ if self.original => "原装蒸馏",
            _ => "目录分馏",
        };
        let commission = self.commission_batches.map_or_else(|| "开局未按委托限批".to_owned(),
            |n| format!("委托上限 {n} 批，未作签收"));
        let base = if self.prior_close_hour == 0 { "开仓后".to_owned() }
            else { format!("第 {} 日清算后", self.prior_close_hour / 24) };
        let mut notes = vec![format!("第 {day} 日结算 · {method} · {commission}"),
            format!("{base}，取第 {day} 日开班审核时的价格"),
            format!("清算前估价 {} 批 · 售值 {:.3} 分 · 重置料 {:.3} 分 · 工资 {:.3} 分 · 重置余差 {:.3} 分",
                q.batches, q.wholesale_centimes, q.replacement_centimes, q.payroll_centimes,
                q.wholesale_centimes - q.replacement_centimes - q.payroll_centimes),
            format!("扣除厂存后估计另购 {:.3} 分 · 按抵扣结算取整余 {} 分，未计作收款",
                q.spot_centimes, q.net_if_offset_centimes)];
        let b = self.executed.as_ref().unwrap_or(q);
        if self.executed.is_some() {
            let terms = if self.advanced { "厂方垫付，批发款另核应收" } else { "市场抵扣结算" };
            notes.push(format!("实开 {} 批 · {} 岗 {} 工时 · 工资计提 {:.3} 分 · 抵扣前产值 {} 分 · {terms}",
                b.batches, b.posts, b.hours, b.payroll_centimes, b.wholesale_centimes.round() as i64));
            let spot = if self.advanced { b.spot_centimes.ceil() } else { b.spot_centimes.round() };
            notes.push(format!("另购料计价 {spot:.0} 分 · 按本班料价重置需 {:.3} 分 · 期初料未追认采购款",
                b.replacement_centimes));
        } else {
            notes.push(format!("停机 · 下列为试算量，需 {} 岗 {} 工时，未发生本班取料及销售", b.posts, b.hours));
        }
        if self.original && !b.inputs.contains_key("coal") {
            notes.push("本班核价采用前班留炉残油，免取煤。".into());
        }
        for (id, row) in &b.inputs {
            let (name, unit) = match id.as_str() {
                "crude_petroleum" => ("原油", "吨"), "coal" => ("煤", "吨"),
                "machinery" => ("机械", "组"), _ => continue,
            };
            let stock = row.opening_and_credit_milli + row.own_receipt_milli.unwrap_or_default();
            let outside = row.milli - stock;
            notes.push(format!("{name} {:.3} {unit} · 厂存 {:.3} · 另购 {:.3} · 班前重置价 {:.3} 分/{unit}",
                row.milli as f64 / 1000., stock as f64 / 1000., outside as f64 / 1000., row.unit_centimes));
            if self.executed.is_some() {
                let credit = self.credit_stock_used.get(id).copied().unwrap_or_default();
                notes.push(format!("{name}厂存中期初料 {:.3}、融资预料 {:.3} · 另购中直送 {:.3} {unit}",
                    (row.opening_and_credit_milli - credit) as f64 / 1000., credit as f64 / 1000., row.direct_milli as f64 / 1000.));
                if let Some(kg) = row.own_receipt_milli {
                    notes.push(format!("本班另领自采到厂原油 {kg} 千克。"));
                }
            }
        }
        for (id, row) in &b.outputs {
            if row.milli == 0 { continue; }
            let name = match id.as_str() {
                "kerosene" => "煤油", "industrial_chemicals" => "工业化工品", _ => id.as_str(),
            };
            let basis = if self.mandate { "班前结算报价" } else { "班前柜价" };
            notes.push(format!("{name} {} 千克 · {basis} {:.3} 分/吨", row.milli, row.unit_centimes));
        }
        notes
    }

    pub(crate) fn separate_receipts(&mut self, prior: i64, received: i64) {
        for bill in std::iter::once(&mut self.quote).chain(self.executed.iter_mut()) {
            if let Some(row) = bill.inputs.get_mut("crude_petroleum") {
                let own = (row.opening_and_credit_milli - prior).clamp(0, received);
                row.opening_and_credit_milli -= own;
                row.own_receipt_milli = Some(own);
            }
        }
    }
}

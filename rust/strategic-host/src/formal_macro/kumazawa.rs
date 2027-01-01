//! Nippon Oil's 1899 cable well. A closing inquiry has no title to the
//! public catchment stock or to the next day's shared mineral allowance.
use super::{LocalInputs, MacroEconomy, StopReason, StoppedPlantAttribution};
use crate::{formal_enterprise::IndustrialPlant, formal_ledger::Ledger};

pub(crate) const FIRM: &str = "firm:nippon_oil_kashiwazaki";
const OIL: &str = "crude_petroleum";

pub(crate) struct Inquiry {
    pub(crate) day: i64,
    pub(crate) notes: Vec<String>,
}

impl MacroEconomy {
    pub(crate) fn kumazawa_request(&self, plant: &IndustrialPlant, day: i64, origin: &str,
        center: &str, stop: Option<&StoppedPlantAttribution>, due: f64, input: &LocalInputs,
        bp: u16, watches: i64, adults: i64, hours: f64, authorized: bool, completed: i64,
        ledger: &Ledger) -> Inquiry {
        let mut notes = vec![format!("第{day}日 熊泽绳钻井一口，柏崎制油所附属询单。未扣矿、未付款、未交油。")];
        let mut assess = || -> Result<(), &'static str> {
            let field = plant.district_id;
            let deposit = self.minerals.get(9546, OIL).filter(|d| d.discovered()
                && d.anchor() == [139.13, 37.76]).ok_or("新津原矿未定位。")?;
            let i = self.commodity_index(OIL).ok_or("无原油科目。")?;
            if !input.resources.is_mineral(i) || deposit.shaft_closed(day)
                || deposit.seam_allowance() == 0 || !self.local.get(origin).is_some_and(|n| n.unit == plant.polity) {
                return Err("当班无可用新津矿位。");
            }
            if completed > 0 { return Err("柏崎本班已经投料。"); }
            let a = stop.filter(|s| s.reason == StopReason::MissingMaterials)
                .and_then(|s| s.assessment.as_ref()).filter(|a| a.center == center
                    && a.commissioned_batches.is_some_and(|n| n > 0)
                    && a.replacement_margin > 0. && a.rounded_surplus >= 0
                    && a.available_cash.is_some_and(|cash| cash >= a.required_cash))
                .ok_or("没有因缺料停工的有款炼油委托。")?;
            if !authorized || watches < 1 || bp == 0 { return Err("当班未获用料与用工授权。"); }
            if !due.is_finite() || due < 0. { return Err("原油在途量不明。"); }
            let missing = a.missing_materials.iter().find(|m| m.good == OIL)
                .ok_or("本班不缺原油。")?;
            let shelf = (self.local[center].goods[OIL].inventory.max(0.) * 1000.).floor() as i64;
            let kg = missing.required_milli.min(10_000).saturating_sub(missing.reserve_milli)
                .saturating_sub(shelf.max(missing.local_milli)).saturating_sub((due * 1000.).ceil() as i64);
            if kg <= 0 { return Err("原油现货及已排来货覆盖本班。"); }
            notes.push(format!("柏崎首批扣预料、柜存及在途后缺原油{kg}千克。"));
            if a.missing_materials.iter().any(|m| m.good != OIL) {
                return Err("制油仍缺其他原料。");
            }
            // The reported initial flow (over 21 kL) is not a daily capacity.
            // Round each occupation separately, including partial charges.
            let rig = crate::tech_pm::catalog().method("oil_well").map_err(|_| "无井班定额。")?;
            if rig.outputs_milli.get(OIL) != Some(&20_000) || rig.source_kg.get("deposit") != Some(&20_000)
                || rig.hours_per_worker != 8 || !rig.inputs_milli.is_empty() {
                return Err("现井与目录定额不符。");
            }
            let rates = self.pm_wages(origin, "oil_well", bp);
            let (mut posts, mut ticks) = (0_i64, 0_i64);
            for row in &rig.labor {
                let crew = (i64::from(row.workers) * kg + 19_999) / 20_000;
                let rate = rates(&row.occupation_id, row.skill_id.as_deref()).ok_or("井班薪率不明。")?;
                posts += crew;
                ticks += crew * i64::from(rate) * 8;
            }
            if posts == 0 || adults < posts * watches { return Err("井班成年轮岗人数不足。"); }
            let tonnes = kg as f64 / 1000.;
            let lift = input.resources.named_lift_cost(field, i, tonnes);
            let mut outlay = 0.;
            for (good, qty) in ["coal", "machinery"].into_iter().zip(lift) {
                let stock = self.local[origin].goods[good];
                if stock.inventory * 1000. < qty as f64 { return Err("矿井提升耗材不足。"); }
                outlay += stock.input_price() * qty as f64 / 1000.;
            }
            let nominal = (posts * 8) as f64;
            let mut copy = input.resources.clone();
            let (draw, work, _) = copy.extract_equipped(i, tonnes, nominal / tonnes, Some(field),
                hours.max(0.), lift.map(|q| q as f64 / 1000.));
            let mined = |r: &super::resources::ResourceDay| r.mine_lots().into_iter()
                .find(|&(id, index, _)| id == field && index == i).map_or(0, |(_, _, kg)| kg);
            if (draw - tonnes).abs() > 1e-9 || work <= 0. || work > hours
                || mined(&copy).checked_sub(mined(&input.resources)) != Some(kg as u64) {
                return Err("共用矿额或属地余工时不足。");
            }
            let factor = (work / nominal).max(1.);
            let required = rig.labor.iter().map(|row| {
                let n = (i64::from(row.workers) * kg + 19_999) / 20_000;
                (n as f64 * factor).ceil() as i64
            }).sum::<i64>() * watches;
            if required > adults { return Err("矿深增工后井班人数不足。"); }
            let wages = (ticks as f64 * factor / 1000.).ceil() as i64;
            let cost = wages + outlay.ceil() as i64;
            notes.push(format!("井口试算{kg}千克，轮岗{required}人，{work:.2}工时，薪{wages}生丁，提升煤{}千克、机械{}毫标准机组。未含背桶及船资。", lift[0], lift[1]));
            if ledger.operating_cash(&plant.account(), FIRM).saturating_sub(a.required_cash.ceil() as i64) < cost {
                return Err("保留炼厂开班款后不足支付井口工料。");
            }
            let node = &self.local[origin];
            if !node.short_legs.started() || input.resources.collection_leg(field, OIL).is_none()
                || input.resources.short_leg_station().is_none() {
                return Err("新津未接入有偿集运站。");
            }
            if node.short_legs.remaining_dock < tonnes { return Err("集运站当班余装卸量不足。"); }
            // A district haulage station cannot issue title to a cargo at
            // the 能代川 landing. Keep the well order separate.
            notes.push("属地集运可询。缺熊泽背桶至能代川的交接票及柏崎接运依据。".into());
            Ok(())
        };
        if let Err(reason) = assess() { notes.push(reason.into()); }
        Inquiry { day, notes }
    }
}

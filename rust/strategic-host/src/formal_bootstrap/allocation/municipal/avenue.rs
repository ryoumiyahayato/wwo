//! Read only the original payer's municipal carbon book. These lamps never
//! enter a TownWorks block count or a residential meter receipt.
use super::{InitialWorld, invalid, io};
use crate::formal_macro::{LocalMarket, paris_lighting::{arcs::ClichyAvenueService, carbon::{CarbonBook, Grant}, CENTER}};
use crate::formal_bootstrap::council::meeting_date;
use std::collections::BTreeMap;

impl InitialWorld {
    pub(in crate::formal_bootstrap) fn validate_avenue_book(&self,
        local: &BTreeMap<String, LocalMarket>) -> io::Result<()> {
        let book = local.get(CENTER).and_then(|m| m.avenue_carbons.as_deref());
        if local.iter().any(|(id, m)| m.avenue_carbons.is_some()
            && (!self.economic_opening.industry_clichy_arcs() || id != CENTER || m.unit != "country_fra"))
            || !CarbonBook::attached(&self.ledger, book) {
            return Err(invalid("misplaced or missing Nanterre carbon lot"));
        }
        if let Some(book) = book {
            if book.halles.is_some() != self.economic_opening.industry_halles()
                || book.scope.is_some() != self.economic_opening.industry_halles_grant() {
                return Err(invalid("inconsistent municipal Halles lighting register"));
            }
            // Check the original payer, even if another authority now
            // controls the site. Only a fresh grant can resume that lot.
            let owner = self.org_registry.get(&super::super::OrgId::new(&book.owner)?)?;
            let market = self.macro_economy.markets().get("country_fra")
                .ok_or_else(|| invalid("missing Paris carbon market"))?;
            let day = self.macro_economy.last_settlement_hour() / 24;
            if let Some(square) = &book.square {
                if !self.economic_opening.industry_batignolles()
                    || square.lot.last().is_some_and(|p| p.day == day
                        && p.job == crate::formal_macro::paris_lighting::carbon::Job::Light)
                        && !local[CENTER].has_clichy_shift() {
                    return Err(invalid("unmatched Batignolles carbon lot"));
                }
            }
            if !self.civic_payer(owner) || !book.valid(&self.ledger, &market.id, day) {
                return Err(invalid("invalid Avenue de Clichy lot or payment"));
            }
        }
        Ok(())
    }

    pub(crate) fn clichy_avenue_service(&self) -> Option<ClichyAvenueService> {
        if !self.economic_opening.industry_clichy_arcs() { return None; }
        self.ensure_no_incomplete_day().ok()?;
        let node = self.macro_economy.local.get(CENTER)?;
        let book = node.avenue_carbons.as_deref()?;
        let dispatch = node.power.as_ref().and_then(|p| p.circuits.as_ref())
            .and_then(|c| c.avenue.as_deref());
        Some(ClichyAvenueService::from_book(book, self.clock.current_day(), dispatch))
    }

    pub(super) fn append_avenue_history(&self, owner: &str, text: &mut String) {
        if !self.economic_opening.industry_clichy_arcs()
            || !super::super::OrgId::new(owner).is_ok_and(|id| self.council_access(&id) >= 75) { return; }
        let Some(row) = self.clichy_avenue_service().filter(|s| s.owner == owner) else {
            if self.economic_opening.industry_halles_load()
                && self.macro_economy.local.get(CENTER).is_some_and(|n| n.avenue_carbons.is_none())
                && crate::administrative::AdminId::from_pixel(crate::formal_macro::paris_lighting::carbon::PARIS)
                    .is_some_and(|d| self.fiscal_district_owner(d) == Some(owner)) {
                self.append_halles_outcome(text);
            }
            return;
        };
        let stage = match row.stage {
            "empty" => "未领料",
            "pressed" => "已压棒",
            "first_firing" => "已初焙",
            "second_firing" => "已复焙",
            "spent" => "已到夹持余端",
            _ => "已送到",
        };
        if let Some(scope) = row.scope {
            text.push_str(&format!("。巴黎市政照明，{} 起 28 日授权 {} 生丁，额度余额 {} 生丁",
                meeting_date(row.opened), row.appropriation, row.available_centimes));
            match scope {
                Grant::Both => text.push_str("。中央市场和两路弧灯共用一笔额度"),
                Grant::Local { coal, wage } => text.push_str(&format!(
                    "。仅批中央市场。核额时每班煤报价 {coal} 生丁、工资估计 {wage} 生丁，按开班日实付")),
                Grant::Interrupted { day } => text.push_str(&format!(
                    "。{} 起楠泰尔审批中断，仅保留中央市场原授权", meeting_date(day))),
            }
            if self.clock.current_day().saturating_sub(row.opened) >= 28 {
                text.push_str("。本期已满");
            }
            text.push_str(&format!("。克利希大道弧灯，3 路各 8 盏。楠泰尔灯炭{stage}"));
        } else {
            text.push_str(&format!(
                "。巴黎克利希大道弧灯，3 路各 8 盏。{} 起 28 日授权 {} 生丁，额度余额 {} 生丁。楠泰尔灯炭{stage}",
                meeting_date(row.opened), row.appropriation, row.available_centimes));
        }
        if row.revoked { text.push_str("，授权已停，原批归属保留"); }
        if let Some(day) = row.mix_day {
            text.push_str(&format!(
                "。{} 起本批领煤 {} 千克、焦炭 {} 千克，实付 {} 生丁。制运 {} 工时，实付 {} 生丁",
                meeting_date(day), row.coal_kg, row.coke_kg, row.materials_centimes,
                row.works_hours, row.works_wage_centimes));
        }
        if let Some(day) = row.delivery_day {
            text.push_str(&format!(
                "。{} 交棒 24 对，本批已点 {} 次。每对正负棒估余 {:.1} 和 {:.1} 毫米，含夹持端",
                meeting_date(day), row.lit_nights, row.remaining_mm[0], row.remaining_mm[1]));
        }
        if let (Some(day), Some(invoice), Some(wage)) =
            (row.last_lit_day, row.last_invoice_centimes, row.last_maintenance_centimes) {
            text.push_str(&format!(
                "。本批最近一次点灯 {}，电费实付 {invoice} 生丁，维护 3 工时实付 {wage} 生丁",
                meeting_date(day)));
        }
        if row.delivered_today_kwh > 0 {
            text.push_str(&format!(
                "。本日 {} 盏点灯 {} 分钟，电站实交 {} 千瓦时，灯弧 {}、调节损耗 {} 千瓦时",
                row.lamps_today, row.minutes_today, row.delivered_today_kwh,
                row.arc_today_kwh, row.regulator_today_kwh));
        } else {
            text.push_str("。本日无供灯实付");
            match row.dispatch {
                Some("insufficient_funds") => text.push_str("，款额不足"),
                Some("above_retail_ceiling") => text.push_str("，报价超过住宅同量零售上限"),
                Some("no_spare_capacity") => text.push_str("，住宅优先后无可签整组"),
                Some("not_delivered" | "not_dispatched") => text.push_str("，未交整组电量"),
                _ => (),
            }
        }
        if self.economic_opening.industry_batignolles() {
            self.append_square_history(owner, text);
        }
        if self.economic_opening.industry_halles() {
            self.append_halles_history(owner, text);
        }
    }

    fn append_halles_outcome(&self, text: &mut String) {
        let reading = self.local_power_settlement(CENTER).filter(|p| p.day == self.clock.current_day())
            .and_then(|p| p.circuits.as_deref()).and_then(|c| c.halles.as_deref());
        text.push_str("。巴黎中央市场本班");
        text.push_str(reading.map_or("无运行明细", |r| r.outcome.note()));
    }

    fn append_halles_history(&self, owner: &str, text: &mut String) {
        use crate::formal_macro::paris_lighting::carbon::halles::{
            LAMPS, CELLAR_KWH, GROSS_KWH, COAL_KG, HOURS, CREW, STATION_FLOOR_KWH, UNASSIGNED_KWH,
        };
        let Some(city) = self.macro_economy.local.get(CENTER).and_then(|n| n.avenue_carbons.as_deref())
            .filter(|b| b.owner == owner) else { return };
        let Some(h) = city.halles.as_deref() else { return };
        let shared = if city.scope.is_none() { "与两路弧灯共用上述额度。" } else { "" };
        text.push_str(&format!("。巴黎中央市场肉亭地下市营电站，朗布托街与沃维利耶街口。{shared}低压自用按 {LAMPS} 盏白炽灯计，开局灯龄未知。累计运行 {} 小时，模型上限 700 小时",
            h.rows.len() as i64 * HOURS));
        let split = self.economic_opening.industry_halles_load();
        if split { self.append_halles_outcome(text); }
        let Some(p) = h.rows.last() else {
            text.push_str("，尚无实付班次");
            return;
        };
        text.push_str(&format!("。最近一班 {} 结算，使用 {} 授权。日班 {HOURS} 小时，{CREW} 岗共 {} 人、{} 工时，实付工资 {} 生丁。煤 {COAL_KG} 千克，实付 {} 生丁。发电 {GROSS_KWH} 千瓦时，市场地下照明 {CELLAR_KWH} 千瓦时",
            meeting_date(p.day), meeting_date(p.grant), p.turns * CREW, HOURS * CREW,
            p.wage, p.coal));
        if split {
            text.push_str(&format!("，厂内约 70 盏常明灯按下限计 {STATION_FLOOR_KWH} 千瓦时，未归类 {UNASSIGNED_KWH} 千瓦时，无外售"));
        } else {
            text.push_str(&format!("，厂用等差额 {} 千瓦时，无外售", GROSS_KWH - CELLAR_KWH));
        }
        if h.exhausted() {
            text.push_str("。剩余灯时不足整班，待换灯");
        } else if !split && p.day != self.clock.current_day() {
            text.push_str("。本日未结班");
        }
    }

    fn append_square_history(&self, owner: &str, text: &mut String) {
        use crate::formal_macro::paris_lighting::{batignolles, carbon::Job};
        let Some(node) = self.macro_economy.local.get(CENTER) else { return };
        let Some(city) = node.avenue_carbons.as_deref().filter(|b| b.owner == owner) else { return };
        text.push_str("。巴蒂尼奥勒广场");
        if city.scope.is_none() { text.push_str("与大街共用上述额度"); }
        text.push_str("。10 盏弧灯，模型按 5 对接线，22–24 时须全程入夜");
        let Some(square) = city.square.as_deref() else {
            text.push_str("。广场尚未领料");
            return;
        };
        let Some(first) = square.lot.first() else { return };
        let works = square.lot.iter().take(4);
        let materials: i64 = works.clone().flat_map(|p| &p.goods).copied().sum();
        let wages: i64 = works.clone().map(|p| p.wage).sum();
        let hours: u32 = works.map(|p| p.job.hours()).sum();
        let stage = match square.lot.len() {
            1 => "压棒", 2 => "初焙", 3 => "复焙", _ => "交货",
        };
        text.push_str(&format!("。{} 起定址制棒，已完成{stage}。材料实付 {materials} 生丁，制运 {hours} 工时实付 {wages} 生丁",
            meeting_date(first.day)));
        let Some(carry) = square.lot.get(3) else { return };
        let uses = square.lot.len() - 4;
        text.push_str(&format!("。{} 到货 24 对，轮换点灯 {uses} 次", meeting_date(carry.day)));
        if let Some(pairs) = batignolles::remaining_pairs(uses) {
            let mut counts = BTreeMap::new();
            for lengths in pairs { *counts.entry(lengths).or_insert(0_u32) += 1; }
            for ([positive, negative], count) in counts {
                text.push_str(&format!("，{count} 对正负棒估余 {:.1}/{:.1} 毫米",
                    positive as f64 / 60., negative as f64 / 60.));
            }
            text.push_str("，含夹持端");
        }
        if let Some(p) = square.lot.last().filter(|p| p.job == Job::Light) {
            text.push_str(&format!("。最近点灯 {}，交付 11 千瓦时，灯弧 9、调节损耗 2。电费 {} 生丁，维护 3 工时实付 {} 生丁",
                meeting_date(p.day), p.power, p.wage));
            if p.day == self.clock.current_day() { return; }
        }
        text.push_str("。本日广场未结电费");
    }

    pub(in crate::formal_bootstrap::allocation) fn revoke_avenue_grant(&mut self, owner: &str) {
        if !self.economic_opening.industry_clichy_arcs() { return; }
        if let Some(book) = self.macro_economy.local.get_mut(CENTER)
            .and_then(|node| node.avenue_carbons.as_mut()).filter(|book| book.owner == owner) {
            book.revoked = true;
        }
    }
}

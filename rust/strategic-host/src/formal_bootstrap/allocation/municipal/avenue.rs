//! Read only the original payer's municipal carbon book. These lamps never
//! enter a TownWorks block count or a residential meter receipt.
use super::{InitialWorld, invalid, io};
use crate::formal_macro::{LocalMarket, paris_lighting::{arcs::ClichyAvenueService, carbon::CarbonBook, CENTER}};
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
            // Check the original payer, even if another authority now
            // controls the site. Only a fresh grant can resume that lot.
            let owner = self.org_registry.get(&super::super::OrgId::new(&book.owner)?)?;
            let market = self.macro_economy.markets().get("country_fra")
                .ok_or_else(|| invalid("missing Paris carbon market"))?;
            let day = self.macro_economy.last_settlement_hour() / 24;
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
        let Some(row) = self.clichy_avenue_service().filter(|s| s.owner == owner) else { return };
        let stage = match row.stage {
            "empty" => "未领料",
            "pressed" => "已压棒",
            "first_firing" => "已初焙",
            "second_firing" => "已复焙",
            "spent" => "已到夹持余端",
            _ => "已送到",
        };
        text.push_str(&format!(
            "。巴黎克利希大道弧灯，3 路各 8 盏。{} 起 28 日授权 {} 生丁，额度余额 {} 生丁。楠泰尔灯炭{stage}",
            meeting_date(row.opened), row.appropriation, row.available_centimes));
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
    }

    pub(in crate::formal_bootstrap::allocation) fn revoke_avenue_grant(&mut self, owner: &str) {
        if !self.economic_opening.industry_clichy_arcs() { return; }
        if let Some(book) = self.macro_economy.local.get_mut(CENTER)
            .and_then(|node| node.avenue_carbons.as_mut()).filter(|book| book.owner == owner) {
            book.revoked = true;
        }
    }
}

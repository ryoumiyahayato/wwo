//! Black Town. Factory counts and dates from the two Nobel entries at
//! https://oboron-prom.ru/page,47,predpriyatiya-301-350.html .
//! The group total in the 1893 exhibition catalogue is not a second site.
use crate::formal_enterprise::EnterpriseOpening;
use crate::formal_macro::{balakhany::CENTER, MacroEconomy, SettlementMode};

pub(crate) const FIRM: &str = "firm:branobel";
pub(crate) const POOL: &str = "administrative_region:ristat_province_67";
const ACCOUNT: &str = "account:branobel";
const MIXED: &str = "industrial_chemicals";

struct Works {
    name: &'static str,
    founded: u16,
    employees_1893: u16,
    poods_1893: u32,
}

// Opening metadata only. There is one employer, wallet and catchment.
pub(crate) struct BlackTown {
    sites: [Works;2],
}

impl EnterpriseOpening {
    pub(crate) fn bind_black_town(&mut self) -> std::io::Result<()> {
        let host = self.industry.get(FIRM).ok_or_else(||crate::formal_save::invalid("missing Black Town owner"))?;
        if !host.branobel_original || host.site() != "site:branobel" || host.account() != ACCOUNT
            || host.labor_pool != POOL || self.black_town.is_some() {
            return Err(crate::formal_save::invalid("Black Town works outside original holding"));
        }
        self.black_town = Some(BlackTown { sites: [
            Works { name:"硫酸厂", founded:1882, employees_1893:35, poods_1893:139_000 },
            Works { name:"烧碱厂", founded:1885, employees_1893:26, poods_1893:34_000 },
        ] });
        Ok(())
    }
}

impl BlackTown {
    /// Dated public information and this firm's own invoices are distinct.
    /// Receipt of an ordinary mixed cargo at a market confers no private
    /// title, even if the named firm originally paid for that consignment.
    pub(crate) fn notes(&self, economy:&MacroEconomy, day:i64, cash:i64,
        free:Option<(i64,i64,i64)>, bulletin:Option<(i64,i64)>) -> Vec<String> {
        let mut notes = Vec::new();
        for works in &self.sites {
            let record = if works.founded == 1882 { "，另据 Lidgett 为 1883 年" } else { "" };
            notes.push(format!("黑城{} · {} 年设厂{record} · 1893 年 {} 人，年产 {} 普特",
                works.name,works.founded,works.employees_1893,works.poods_1893));
        }
        let supply = match free {
            Some((d,adults,hours)) if d == day =>
                format!("工业排班后同区尚余 {adults} 名已核成年劳力，巴库市场余 {hours} 工时"),
            _ => "缺本日工业排班余量记录".to_owned(),
        };
        notes.push(format!("炼厂与两分厂共用经营款 {cash} 生丁。{supply}。历史人数不计为当前在岗。"));
        if let Some((minute,kg)) = bulletin {
            notes.push(format!("巴库第 {minute} 分钟公报 · 混类工业化学品 {kg} 千克，未分厂别和品种。"));
        }
        let mut receipts = 0;
        let mut net = 0.;
        for cargo in economy.last_arrivals() {
            if cargo.commodity != MIXED || cargo.arrival_hour <= (day-1)*24 || cargo.arrival_hour > day*24
                || !cargo.carriage.as_ref().is_some_and(|c|!c.held && !c.returning)
                || economy.receiving_market(cargo) != CENTER { continue; }
            if matches!(cargo.settlement(),SettlementMode::InternalReference(order)
                if order.buyer.firm == FIRM && order.buyer.account == ACCOUNT) {
                receipts += 1;
                net += cargo.received_units();
            }
        }
        if receipts > 0 {
            notes.push(format!("本企业本日结算的混类货 {receipts} 票，净到巴库市场 {:.3} 吨，未签作分厂专料。",net));
        }
        notes.push("硫酸、烧碱均缺分品种的原料与收料票，专用料缺额未定。未核实领用方前不出库，原分馏照常核料。".into());
        notes
    }
}

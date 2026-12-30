//! A read of the actual contracting party's books. Never retain a second
//! running balance or run an extra settlement when the player opens the page.
use super::*;
use super::super::freight::FreightState;
use crate::{formal_clock::MINUTES_PER_DAY, formal_ledger::PersonalReceipt};

#[derive(Debug, Default, Eq, PartialEq)]
pub struct JournalFlow {
    pub count: usize,
    pub received: i128,
    pub paid: i128,
}

#[derive(Debug, Default, Eq, PartialEq)]
pub struct OrganizationStatement {
    pub from_day: i64,
    pub to_day: i64,
    pub balance: Option<(i64, i64, i64)>,
    pub total: JournalFlow,
    pub groups: BTreeMap<&'static str, JournalFlow>,
    pub fund_detail: Vec<String>,
    pub holds: BTreeMap<String, (usize, i128)>,
    pub cargo: Vec<String>,
    pub custody: Vec<String>,
    pub bills: usize,
}

impl JournalFlow {
    fn include(&mut self, line: &PersonalReceipt<'_>) {
        self.count += 1;
        if line.incoming { self.received += i128::from(line.amount); }
        else { self.paid += i128::from(line.amount); }
    }
}

fn purpose(raw: &str, line: &PersonalReceipt<'_>) -> &'static str {
    if line.id.starts_with("organization_fund:council_") { return "议事协议"; }
    if line.incoming && line.kind=="service_fee" {
        if line.id.starts_with("member-dues:") && line.reference==raw {return "居民会员会费";}
        if line.reference.strip_prefix("organization_dues:")==Some(raw) {return "个人会费";}
    }
    if !line.incoming && line.kind=="purchase" && line.reference.starts_with("organization_goods:") {
        if line.reference.contains(":relief:") {return "实物救济采购";}
        if line.reference.ends_with(":office") {return "办公采购";}
        if line.reference.ends_with(":activity") {return "组织活动采购";}
    }
    match line.kind {
        "opening_cash" => "开账",
        "service_fee" if line.reference == raw && line.incoming => "团体筹款",
        "purchase" if line.reference.starts_with("freight-lot:") => "货批采购",
        "goods" | "purchase" | "freight_sale" => "商品交易",
        "wage" => "工资",
        "transport_fare" | "transport_refund" | "freight" => "运输及退费",
        "equity_issue" | "estate_equity_return" | "dividend" => "股本与分红",
        "import_duty" | "market_levy" => "税款",
        "research" => "科研",
        "crisis_relief" => "救济",
        "bond_interest" => "债息",
        "loan_repayment" | "private_loan_interest" => "贷款本息",
        _ if line.id.starts_with("private_credit:") => "信贷",
        "service_fee" => "服务费",
        _ => "其他往来",
    }
}

fn hold_label(key: &str) -> String {
    if let Some(day) = key.strip_prefix("machine-order:").and_then(|k| k.split('|').next())
        .and_then(|d| d.parse::<i64>().ok()) {
        return format!("设备限价待成交  ·  {}", meeting_date(day));
    }
    (if key.starts_with("organization_fund:") && key.contains(":reserve:") { "会库预留" }
        else if key.starts_with("private_credit:reserve:") { "信贷准备" }
        else if key.starts_with("counter:") { "柜台预留" }
        else if key.starts_with("import-hold:") { "进口预留" }
        else if key.starts_with("covered-draft:") { "汇票保证" }
        else if key.starts_with("character-action-capital:") { "委托资金" }
        else { "其他预留" }).to_owned()
}

impl InitialWorld {
    pub fn council_statement(&self, id: &OrgId) -> io::Result<OrganizationStatement> {
        let org = self.org_registry.live(id)?;
        if !self.convened(org) || self.council_access(id) < 75 {
            return Err(invalid("无权查阅此组织的收支明细。"));
        }
        let raw = id.as_str();
        let today = self.clock.current_day();
        let mut out = OrganizationStatement {
            from_day: (today - 27).max(0), to_day: today, ..Default::default()
        };
        if let Ok(account) = org.account_balance(&self.ledger) {
            out.balance = Some((account.cash, account.reserved, account.available));
            let first = out.from_day * MINUTES_PER_DAY;
            let now = self.clock.snapshot().total_minutes;
            let is_fund=self.organization_fund(raw).is_some_and(|a|a.account_id==account.account_id);
            let mut personal=0i128;
            for line in self.ledger.account_receipts(&account) {
                if line.minute < first || line.minute > now { continue; }
                if is_fund && line.incoming && line.id.starts_with("organization_fund:council_")
                    && line.reference.strip_prefix("organization_dues:")==Some(raw)
                    && self.ledger.payment_party(line.id,true)==Some(self.player.as_str()) {
                    personal+=i128::from(line.amount);
                }
                out.groups.entry(purpose(raw, &line)).or_default().include(&line);
                out.total.include(&line);
            }
            if is_fund {
                if personal>0 {
                    out.fund_detail.push(format!("议事协议收入中，本人另缴 {}",
                        self.organization_currency(raw).ledger_amount(personal)));
                }
                out.fund_detail.extend(self.printed_issue_lines(raw,today));
                let mut issued=BTreeMap::<(&str,&str),i128>::new();
                use super::super::organization_registration::OrganizationGoodsUse;
                for (_,r) in self.organization_procurements(raw) {
                    if r.minute<first || r.minute>now || r.printed {continue;}
                    let usage=match &r.usage {
                        OrganizationGoodsUse::Office=>"办公",
                        OrganizationGoodsUse::Activity=>"组织活动",
                        OrganizationGoodsUse::Relief{..}=>"实物救济",
                        OrganizationGoodsUse::Mobilization=>continue,
                    };
                    *issued.entry((usage,&r.quote.commodity)).or_default()+=i128::from(r.quote.quantity_milli);
                }
                for ((usage,good),qty) in issued {
                    let name=self.macro_economy.commodity_info(good).map_or(good,|v|v.0);
                    out.fund_detail.push(format!("{usage}  凭单直接领用 {name} {}",self.allocation_quantity(good,qty)));
                }
            }
            let mut rest = i128::from(account.reserved);
            if rest > 0 {
                for (key, value) in self.ledger.account_holds(&account) {
                    let item = out.holds.entry(hold_label(key)).or_default();
                    item.0 += 1;
                    item.1 += i128::from(value);
                    rest -= i128::from(value);
                }
                if rest > 0 { out.holds.insert("其他冻结".into(), (0, rest)); }
                if rest < 0 { return Err(invalid("冻结明细超出账面冻结额。")); }
            }
        }

        // A single lot can name the consignee, buyer and equipment project.
        // Record it just once, even when all three keys belong to this office.
        let firm = self.organization(raw).and_then(|o| o.firm.as_deref());
        let mut loads = BTreeMap::<(&str, &str, &str), (usize, i128)>::new();
        let mut orders = std::collections::BTreeSet::new();
        for lot in self.allocation_lots() {
            if let Some(hold) = lot.equipment_order().filter(|_| firm == Some(lot.owner())) {
                if orders.insert(hold) {
                    for (i, &(day, auto)) in self.org_registry.allocation.kit_history(hold).iter().enumerate() {
                        let action = if i % 2 == 0 { "封存" } else { "复用" };
                        let source = if auto { "定期复议" } else { "人工决定" };
                        out.custody.push(format!("{} · {action} · {source} · {hold}", meeting_date(day)));
                    }
                }
            }
            let equipment = self.equipment_operator(lot) == Some(raw);
            let supply = lot.consignee_army.as_deref() == Some(raw);
            let owner = self.estate_owner(lot.owner());
            if !equipment && !supply && owner != raw && firm != Some(owner) { continue; }
            if self.unpaid_cargo_bill(lot.id) && (owner == raw || firm == Some(owner)) {
                out.bills += 1;
            }
            if !equipment && !lot.is_open_merchandise() { continue; }
            let stage = match &lot.state {
                FreightState::Purchased => "待发运",
                FreightState::InTransit { .. } => "运输中",
                FreightState::Interrupted { .. } => "运输中断",
                FreightState::Delivered { .. } if equipment && lot.pending_equipment_order()
                    .is_some_and(|h| self.org_registry.allocation.kit_stored(h)) => "原地封存",
                FreightState::Delivered { .. } if equipment => "待安装",
                FreightState::Delivered { .. } => "已到货",
                FreightState::Sold { .. } => continue,
            };
            let use_for = if equipment { "设备" } else if supply { "军需" } else { "货物" };
            let group = loads.entry((use_for, stage, &lot.good)).or_default();
            group.0 += 1;
            group.1 += i128::from(lot.quantity_milli);
        }
        for good in ["small_arms", "ammunition"] {
            let inbound = self.arms_inbound(raw, good);
            if inbound > 0 {
                loads.insert(("军购", "合约待交付", good), (1, i128::from(inbound)));
            }
        }
        for ((use_for, stage, good), (count, n)) in loads {
            let (name, _, _) = self.macro_economy.commodity_info(good).unwrap_or((good, "", "单位"));
            let name = crate::display_names::entity_ref("commodities", good, false).unwrap_or(name);
            let qty = self.allocation_quantity(good, n);
            out.cargo.push(format!("{use_for}  ·  {stage}  ·  {name}  {qty}  ·  {count} 批"));
        }
        Ok(out)
    }
}

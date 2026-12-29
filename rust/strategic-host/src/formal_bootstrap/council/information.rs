use super::*;

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum Directory {
    #[default] Here, Mine, Public, Commerce, Civic, Military, Proceedings,
}

impl Directory {
    pub const ALL: [Self; 7] = [
        Self::Here, Self::Mine, Self::Public, Self::Commerce, Self::Civic, Self::Military, Self::Proceedings,
    ];
    pub fn label(self) -> &'static str {
        match self {
            Self::Here => "当地", Self::Mine => "我的", Self::Public => "政务", Self::Commerce => "工商",
            Self::Civic => "社团", Self::Military => "军队", Self::Proceedings => "议程",
        }
    }
}

impl Kind {
    pub fn label(self) -> &'static str {
        match self {
            Self::CentralGovernment => "中央政府", Self::ProvincialGovernment => "地方政府",
            Self::Department => "行政机构", Self::Enterprise => "企业", Self::Guild => "行业与互助",
            Self::Party => "政治团体", Self::MilitaryUnit => "军队", Self::Bank => "银行",
            Self::TaxOffice => "税务机构", Self::Exchange => "交易所",
        }
    }
}

impl Distribution {
    pub fn label(self) -> &'static str {
        match self {
            Self::Dividends => "股息分配", Self::ProfitSharing => "盈余分享",
            Self::Budget { law: Some(_) } => "法定预算", Self::Budget { law: None } => "预算拨付",
        }
    }
}

impl InitialWorld {
    pub fn council_role(&self, id: &OrgId) -> &'static str {
        if self.org_registry.office_held_by(id, &self.player) {
            return if self.org_registry.office_is_acting(id) { "代理负责人" } else { "负责人" };
        }
        if let Some(role) = self.player_organization_role(id.as_str()) { return role.label(); }
        if self.domiciled_elector(id, &self.player) { return "本地选民"; }
        if self.council_member(id, &self.player) { return "成员"; }
        if self.has_capital_mandate(id) { return "出资方代表"; }
        if self.org_registry.live(id).is_ok_and(|o| o.parent().is_some_and(|p|
            self.org_registry.office_held_by(p, &self.player))) { return "上级负责人"; }
        "访客"
    }

    pub fn council_access(&self, id: &OrgId) -> u8 {
        let Ok(row) = self.org_registry.live(id) else { return 0 };
        if self.council_member(id, &self.player) { return 100; }
        // Hidden formations disclose their recruiting station and identity
        // only to members and to the current chain of command. The treasury
        // can still inspect its own payroll without seeing operational data.
        let openness = row.charter().openness.get();
        if row.kind() == Kind::MilitaryUnit && openness < 50 {
            return if self.player_commands_army(id.as_str())
                || row.commanded_by().is_some_and(|p| self.executive_mandate(p)) { 100 } else { 0 };
        }
        if row.parent().is_some_and(|p|
            self.executive_mandate(p)
                && (row.can_direct(SuperiorRight::Intervention) || row.can_direct(SuperiorRight::Finance)
                    || row.can_direct(SuperiorRight::Charter) || row.can_direct(SuperiorRight::Personnel))) {
            return 100;
        }
        openness
    }

    pub fn council_directory(&self, filter: Directory) -> Vec<OrgId> {
        let mut list = Vec::new();
        let local = self.player_current_place();
        let jurisdiction = local.and_then(|p| self.administrative_opening.places.get(p))
            .and_then(|k| self.administration().get(*k)).and_then(|s| s.controlling_government_org_id.as_deref());
        let fiscal = local.and_then(|p| self.administrative_opening.places.get(p))
            .and_then(|k| self.fiscal_district_owner(*k));
        for r in self.org_registry.iter() {
            let id = r.id();
            let raw = id.as_str();
            let take = match filter {
                Directory::Mine => self.council_member(id, &self.player) || self.has_capital_mandate(id),
                Directory::Here => self.organization(raw).is_some_and(|o| self.organization_is_local(o))
                    || jurisdiction == Some(raw) || fiscal == Some(raw)
                    || (r.kind() == Kind::MilitaryUnit && self.army_at_player_station(raw)),
                Directory::Public => r.kind().is_government() || matches!(r.kind(), Kind::Department | Kind::TaxOffice),
                Directory::Commerce => matches!(r.kind(), Kind::Bank | Kind::Enterprise | Kind::Exchange),
                Directory::Civic => matches!(r.kind(), Kind::Guild | Kind::Party),
                Directory::Military => r.kind() == Kind::MilitaryUnit,
                Directory::Proceedings => self.organization_motions(id).iter().any(|m|
                    !m.stage.finished() && self.may_read_ballots(id, m.basis)),
            };
            if !take || !self.convened(r) { continue; }
            if r.charter().openness.get() < 50 && self.council_access(id) == 0
                && !self.has_capital_mandate(id) { continue; }
            list.push(id.clone());
        }
        if filter == Directory::Here || filter == Directory::Mine {
            list.sort_by_key(|id| {
                let raw = id.as_str();
                let member = self.council_member(id, &self.player);
                (!member, !self.can_join_local_association(raw),
                    !self.organization(raw).is_some_and(|o| Some(o.place.as_str()) == local))
            });
        } else if filter == Directory::Commerce {
            list.sort_by_key(|id| self.org_registry.get(id).is_ok_and(|r| r.kind() != Kind::Bank));
        }
        list
    }

    /// A recorded holding or an existing mandate identifies the counterparty.
    /// It does not authorize viewing its accounts or intervening in its affairs.
    pub(in crate::formal_bootstrap) fn knows_organization_name(&self, org: &Org) -> bool {
        org.charter().openness.get() >= 50 || self.council_access(org.id()) > 0
            || self.org_registry.office_held_by(org.id(), &self.player)
            || self.knows_holding(org) || self.has_capital_mandate(org.id())
    }

    pub fn council_name(&self, id: &OrgId) -> String {
        if self.org_registry.get(id).is_ok_and(|org| !self.knows_organization_name(org)) {
            return "未公开组织".into();
        }
        let raw = id.as_str();
        if let Some(army) = self.armies().get(raw) {
            let place = self.sources.places().get(&army.recruiting_place)
                .map_or(army.recruiting_place.as_str(), |p| p.name.as_str());
            return format!("{place}驻军 · {}", raw.rsplit(':').next().unwrap_or(raw));
        }
        if let Some((subject, _)) = self.fiscal_subject(raw) { return subject.name.clone(); }
        match raw {
            "organization:bank_of_england" => "英格兰银行".into(),
            "organization:banque_de_france" => "法兰西银行".into(),
            "organization:deutsche_bank" => "德意志银行".into(),
            "organization:hongkong_shanghai_bank" => "香港上海汇丰银行".into(),
            _ => self.organization_display_name(raw, false),
        }
    }

    /// Search only an already visible directory. Hidden membership, private
    /// accounts and undisclosed counterparties cannot leak through hit counts.
    pub fn find_organizations(&self, filter: Directory, query: &str) -> Vec<OrgId> {
        use crate::display_names::{entity_or, entity_ref};
        let mut list = self.council_directory(filter);
        let text = query.to_lowercase();
        let words: Vec<_> = text.split_whitespace().collect();
        if words.is_empty() { return list; }
        list.retain(|id| {
            let raw = id.as_str();
            let mut terms = format!("{} {} {}", self.council_name(id), self.organization_display_name(raw, true), raw);
            if let Some(o) = self.organization(raw) {
                let place = o.place.as_str();
                let region = self.sources.places().get(place).map_or("", |p| p.name.as_str());
                terms.push_str(&format!(" {} {} {} {} {}", o.name, o.unit, place, region,
                    entity_or("places", place, region, false)));
                for en in [true, false] {
                    for (kind, key) in [("political_units", o.unit.as_str()), ("admin1", place), ("admin2", place)] {
                        if let Some(name) = entity_ref(kind, key, en) {
                            terms.push(' ');
                            terms.push_str(name);
                        }
                    }
                }
            }
            if let Some(row) = self.org_registry.reporting_row(raw) {
                terms.push(' ');
                terms.push_str(row.kind().label());
            }
            let index = terms.to_lowercase();
            words.iter().all(|&name| index.contains(name))
        });
        list
    }

    pub fn faction_name(&self, id: &OrgId, slot: usize) -> &'static str {
        let Ok(org) = self.org_registry.get(id) else { return "原派系" };
        match (org.kind(), slot) {
            (Kind::CentralGovernment | Kind::ProvincialGovernment, 0) => "辖区居民",
            (Kind::CentralGovernment | Kind::ProvincialGovernment, 1) => "行政集团",
            (Kind::Enterprise | Kind::Bank, 0) if org.charter().power == Power::Capital => "出资人派",
            (Kind::Enterprise | Kind::Bank, 0) => "经营派",
            (Kind::Enterprise | Kind::Bank, 1) => "职工派",
            (Kind::MilitaryUnit, 0) => "指挥层",
            (Kind::MilitaryUnit, 1) => "官兵派",
            (Kind::Party, 0) => "组织派",
            (Kind::Party, 1) => "地方派",
            (Kind::Guild, 0) => "理事派",
            (Kind::Guild, 1) => "会员派",
            (_, 0) => "管理派", (_, 1) => "基层派", (_, 2) => "第三派", _ => "第四派",
        }
    }

    pub fn voter_name(&self, id: &OrgId, basis: Power, principal: &Principal) -> String {
        if basis == Power::Capital && matches!(principal, Principal::Faction(_)) {
            "未具名股东合议".into()
        } else { self.principal_name(id, principal) }
    }

    pub fn principal_name(&self, id: &OrgId, principal: &Principal) -> String {
        match principal {
            Principal::Faction(i) => self.faction_name(id, *i).into(),
            Principal::Organization(org) => self.council_name(org),
            Principal::Person(p) => self.runtime_people.get(p).map(|r| r.name.clone())
                .or_else(|| self.character.person_profile(p, wwo_character_core::SocialFacts::default()).ok().map(|r| r.name))
                .unwrap_or_else(|| p.clone()),
        }
    }

    pub fn measure_name(&self, id: &OrgId, measure: &Measure) -> String {
        match measure {
            Measure::OpenFund => "开立会费账户".into(),
            Measure::Invest { issuer, units } => format!("认购 {} · {units} 份 · {}", self.holding_party(issuer),
                self.organization_currency(id.as_str()).ledger_amount(i128::from(*units))),
            Measure::Issue { subscriber, units, authorization } => format!("向 {} 增发 {units} 份 · {} · 对应第 {authorization} 号",
                self.holding_party(subscriber), self.organization_currency(id.as_str()).ledger_amount(i128::from(*units))),
            Measure::Subscriptions(0) => "暂停从居民会员收取会费".into(),
            Measure::Subscriptions(bp) => format!("四周会费上限调整为会员结余的 {}.{:02}%", bp / 100, bp % 100),
            Measure::Programme(axis) => format!("纲领调整  ·  {}增加至多 2.5 个百分点", axis.council_label()),
            Measure::Position(axis, bp) => format!("{}主张调整为 {}.{:02}%", axis.label(), bp / 100, bp % 100),
            Measure::Levy { axis, before, after } => format!("{}  {:.2}% → {:.2}%", axis.label(),
                f64::from(*before) / 100., f64::from(*after) / 100.),
            Measure::Disclosure(v) => format!("信息公开度调至 {v}%"),
            Measure::Franchise(v) => format!("常规议事改依{}权", v.label()),
            Measure::Succession(v) => format!("负责人改行{}制", v.label()),
            Measure::Distribution(v) => format!("内部分配改为{}", v.label()),
            Measure::Appoint(p) => format!("任命{}履职", self.principal_name(id, p)),
            Measure::Revoke(number) => format!("撤销第 {number} 号决定"),
            Measure::Affiliation { other, action } => {
                let Some(row) = self.org_registry.reporting_row(other) else { return "隶属事项 · 原组织已撤销".into() };
                let label = if action.is_intervention() && self.council_access(row.id()) < 75 {
                    "上级干预"
                } else { action.label() };
                format!("{label} · {}", self.council_name(row.id()))
            }
            Measure::Allocate(change) => {
                let name = self.allocation_view(id.as_str()).ok()
                    .and_then(|view| view.items.into_iter().find(|p| p.id == change.item()))
                    .map_or_else(|| change.item().to_owned(), |p| p.name);
                let action = match change {
                    AllocationChange::Target(_, goal) => goal.map_or("恢复自动投入".into(), |t| t.label().to_owned()),
                    AllocationChange::Priority(_, rank) => rank.label().to_owned(),
                    AllocationChange::Share(_, share) => share.map_or("按剩余缺口".into(), |n| format!("章程权重 {n}")),
                    AllocationChange::Start(_) => "启动".into(),
                    AllocationChange::Stop(_) => "终止".into(),
                    AllocationChange::Resume(_) => "恢复受理".into(),
                };
                format!("{name} · {action}")
            }
        }
    }

    pub fn faction_results(&self, id: &OrgId, slot: usize) -> (u32, u32, i8) {
        self.org_registry.councils.sessions.get(id).filter(|_| slot < 4)
            .map_or((0,0,0), |c| (c.successes[slot], c.setbacks[slot], c.reputation[slot]))
    }

    pub fn council_assets(&self, id: &OrgId) -> Vec<String> {
        let Ok(row) = self.org_registry.live(id) else { return vec![] };
        let raw = id.as_str();
        let access = self.council_access(id);
        if access < 50 { return vec!["账目只向有权阅览的成员开放".into()]; }
        let mut lines = Vec::new();
        if !self.organization_operating(raw) {
            lines.push("经营权已暂停。保留资产和股本登记，原管理人不再代表企业发令或投票。".into());
        }
        if let Ok(account) = row.account_balance(&self.ledger) {
            let currency = self.organization_currency(raw);
            lines.push(format!("账面 {}    冻结 {}    可用 {}", currency.amount(account.cash),
                currency.amount(account.reserved), currency.amount(account.available)));
        } else {
            lines.push("未设独立结算账户".into());
        }
        if access < 75 { return lines; }
        lines.extend(self.subscription_detail(id));
        if let Some(owners) = self.mixed_capital(raw) {
            let total = owners.values().sum::<u64>();
            for (key, n) in owners {
                let name = if key.is_empty() { "开局集体出资".to_owned() } else { self.council_shareholder_name(id, &key) };
                lines.push(format!("股权  {name}   {:.2}%", 100.0 * n as f64 / total as f64));
            }
        } else if let Some(eq) = self.enterprise_equity(raw) {
            for (key, share) in &eq.shares {
                lines.push(format!("股权  {}   {:.2}%", self.council_shareholder_name(id, key), f64::from(*share) / 100.));
            }
        }
        if let Some(org) = self.organization(raw) {
            if org.site.is_some() {
                lines.push(format!("登记地点  {}", self.place_name(&org.place)));
            }
            if let Some(firm) = org.firm.as_deref() {
                if row.kind() == Kind::Enterprise && row.status() == Status::Active {
                    let currency = self.organization_currency(raw);
                    let retained = self.ledger.realized_profit(firm);
                    let statement = match row.charter().distribution {
                        Distribution::Dividends => "按股权分配",
                        Distribution::ProfitSharing if org.is_merchant() => "按实付工资分配",
                        Distribution::ProfitSharing => "归工人群体",
                        Distribution::Budget { .. } => "留作预算",
                    };
                    lines.push(format!("累计经营留存  {}    {}", currency.ledger_amount(retained), statement));
                    if let Some(r) = self.ledger.personal_receipts(firm).find(|r| r.kind == "dividend" && !r.incoming) {
                        let when = r.minute;
                        let total: i128 = self.ledger.personal_receipts(firm)
                            .take_while(|r| r.minute >= when)
                            .filter(|r| r.minute == when && !r.incoming && r.kind == "dividend")
                            .map(|r| i128::from(r.amount)).sum();
                        lines.push(format!("最近分配  {}    {}", super::meeting_date(when / crate::formal_clock::MINUTES_PER_DAY),
                            currency.ledger_amount(total)));
                    }
                }
                if let Some((grain, bread)) = self.enterprises.site_goods(&self.enterprise_opening, firm) {
                    lines.push(format!("实物库存  谷物 {grain}   面包 {bread}"));
                }
                let arrears: i128 = self.wages.arrears(self.clock.current_day())
                    .filter(|(_, employer, _, _)| *employer == firm).map(|(_, _, _, v)| i128::from(v)).sum();
                if arrears > 0 { lines.push(format!("未结工资  {}", self.organization_currency(raw).ledger_amount(arrears))); }
            }
            if let Some(civic) = self.civic_organization(raw) {
                lines.push(format!("开局估计成员 {}   在册志愿者 {}", civic.initial_members_estimate, self.volunteer_count(raw)));
            }
        }
        if let Some(army) = self.armies().get(raw) {
            lines.push(format!("实际兵力 {}   士气 {}%   待行军 {}", army.strength, army.morale,
                if army.destination.is_some() { "有" } else { "无" }));
        }
        lines
    }
}

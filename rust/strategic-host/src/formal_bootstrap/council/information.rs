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
    /// Personal political standing is separate from the job title. Do
    /// not disclose the affiliations of other named people on their cards.
    pub fn my_faction_standing(&self, id: &OrgId) -> Option<String> {
        let actor = self.player.as_str();
        let p = self.participation(id, actor);
        if let Some(slot) = p.joined {
            let rank = if self.faction_chair(id, slot) == Some(actor) { "领导" }
                else if self.represents_faction(id, slot, actor) { "代表" } else { "成员" };
            return Some(format!("{} · {rank}", self.faction_name(id, slot)));
        }
        if let Ok(row) = self.org_registry.live(id) {
            if let Some(slot) = (0..row.factions().len()).find(|&i| self.faction_chair(id,i) == Some(actor)) {
                return Some(format!("{} · 领导", self.faction_name(id,slot)));
            }
        }
        p.support.map(|i| format!("支持{}", self.faction_name(id, i)))
    }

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

    // An announced force can operate in public without opening its books.
    // A concealed one must not disclose its recruiting place via a search.
    fn council_public_listing(&self, row: &Org) -> bool {
        row.charter().openness.get() >= 50 && (row.kind() != Kind::MilitaryUnit
            || self.armies().get(row.id().as_str()).is_none_or(|a| self.military_counter_public(a)))
    }

    pub fn council_access(&self, id: &OrgId) -> u8 {
        let Ok(row) = self.org_registry.live(id) else { return 0 };
        if self.council_member(id, &self.player) { return 100; }
        // Hidden formations disclose their recruiting station and identity
        // only to members and to the current chain of command. The treasury
        // can still inspect its own payroll without seeing operational data.
        let openness = row.charter().openness.get();
        if row.kind() == Kind::MilitaryUnit && !self.council_public_listing(row) {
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

    /// The work, district and character panels also include old identities
    /// with no council row. A closed row never falls back to that catalogue.
    pub fn organization_directory_access(&self, raw: &str) -> u8 {
        use crate::formal_bootstrap::organization_registration::OrganizationKind;
        if let Ok(id) = OrgId::new(raw) {
            if let Ok(row) = self.org_registry.get(&id) {
                return if row.status() == Status::Closed { 0 } else { self.council_access(&id) };
            }
        }
        let Some(org) = self.organization(raw) else {
            return if self.political_organization(raw).is_some() { 100 } else { 0 };
        };
        if matches!(org.kind, OrganizationKind::SecretSociety | OrganizationKind::Underground)
            && !self.character_is_member(raw, &self.player) { return 0; }
        100
    }

    pub fn council_directory(&self, filter: Directory) -> Vec<OrgId> {
        let mut list = Vec::new();
        let local = self.player_current_place();
        let employers = (filter == Directory::Here).then(|| self.local_factory_employers());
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
                    || employers.as_ref().is_some_and(|ids| ids.contains(raw))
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
            if !self.council_public_listing(r) && self.council_access(id) == 0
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
        self.council_public_listing(org) || self.council_access(org.id()) > 0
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
                // Site records are searchable only to the same readership
                // as the factory address on the holdings page.
                if let Some(plant) = o.firm.as_deref().and_then(|firm| self.funded_site_base(firm)) {
                    if self.council_access(id) >= 75 {
                        terms.push(' ');
                        terms.push_str(&plant.site_name);
                    }
                }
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
            Principal::Person(p) => {
                let name = self.runtime_people.get(p).map(|r| r.name.clone())
                    .or_else(|| self.character.person_profile(p, wwo_character_core::SocialFacts::default()).ok().map(|r| r.name));
                if let Some(name) = name.filter(|n| !n.is_empty() && n != "姓名未记录") {
                    return name;
                }
                // An existing resident need not have a personal name. Use the
                // registration, never a generated surname or current location.
                let label = if p == &self.player { "本人".to_owned() }
                    else if let Some(origin) = self.person(p) {
                        format!("{}登记居民", self.place_name(&origin.place_id))
                    } else { "姓名未记录".to_owned() };
                match self.person_age_years(p) {
                    Ok(age) if self.population.unit_for_person(p).is_some() => format!("{label} · {age} 岁"),
                    _ => label,
                }
            }
        }
    }

    fn equipment_motion_title(&self, id: &OrgId, action: &str, hold: &str) -> String {
        if self.council_access(id) < 75 { return action.into(); }
        // Keep the signed identifier intact. Only decode the display fields.
        let mut parts = hold.strip_prefix("pm-order:").unwrap_or_default().split('|');
        let (Some(minute), Some(firm), Some(target), Some(lines)) = (
            parts.next().and_then(|s| s.parse::<i64>().ok()).filter(|t| *t >= 0 && *t <= self.clock.snapshot().total_minutes),
            parts.next(), parts.next(), parts.next().and_then(|s| s.parse::<u32>().ok())
        ) else { return action.into() };
        let plant = self.funded_site_base(firm).map_or("原厂址", |p| p.site_name.as_str());
        let method = crate::tech_pm::catalog().method(target).map_or("设备改装", |m| m.name_zh.as_str());
        let day = super::meeting_date(minute / crate::formal_clock::MINUTES_PER_DAY);
        format!("{action} · {plant} · {day} {:02}:{:02} 下单 · {method} {lines} 条线", minute / 60 % 24, minute % 60)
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
            Measure::PooledAid{limit,extra} => format!("综合保障一席 · 原厂在岗参保，破产解约后三日补口粮。先用会费至 {limit} 分，异业工人自愿冻结至 {extra} 分，仅补剩余缺口。旧债、养老与原保单不转移，未用余额退回"),
            Measure::LayoffAid{limit} => format!("失业保障一席 · 预留上限 {limit} 分 · 在岗参保，原厂破产解约后三日逐日补口粮差额"),
            Measure::Pension{limit} => format!("补充养老一席 · 个人实薪 1%（最低一分）· 会费等额配补上限 {limit} 分 · 每期亲签"),
            Measure::InjuryAid{limit} => format!("工伤互助一席 · 每次上限 {limit} 分 · 本人报班前签保，限本地原岗一次实伤，未用解冻"),
            Measure::Consult(c) => c.description(),
            Measure::StrikeAid{limit,..} => format!("授权一次停工救济 · 上限 {limit} 分 · 仅用近七日未支用个人会费，逐人限实际损失与口粮缺口"),
            Measure::Bargain(b) => format!("授权工会代表向 {} 谈判 · {}",b.operator,b.label()),
            Measure::Conference(c) => format!("授权{}与{}联席 · 上限{} · 双方另案追认",
                self.principal_name(id,&Principal::Person(c.agent.clone())),self.organization_display_name(&c.partner,false),
                self.measure_name(id,&c.terms.text())),
            Measure::Recall{person,slot,until,receipt} => format!("撤换{} · {}代表 · 原件 #{} · 任期至{} · 保留协议与债务",
                self.principal_name(id,&Principal::Person(person.clone())),self.faction_name(id,*slot),receipt,meeting_date(*until)),
            Measure::Mandate{person,slot,topic,..} => format!("委任{} · {} · 代提或代议一次 · {}",
                self.principal_name(id,&Principal::Person(person.clone())),self.faction_name(id,*slot),
                self.measure_name(id,&topic.text())),
            Measure::HomePetition{child,parent,..}=>format!("反殖民运动 · 请{}开放{}按本级预算提请市政工程的权利 · 须另议授权",
                self.org_label(parent),self.org_label(child)),
            Measure::PeacePetition{government,opponent,..} =>
                format!("和平主义 · 就征兵争议公开请愿 · 请{}停止对{}作战 · 仅表达意见",
                    self.org_label(government),self.org_label(opponent)),
            Measure::Programme(axis) => format!("纲领调整  ·  {}增加至多 2.5 个百分点", axis.council_label()),
            Measure::Position(axis, bp) => format!("{}主张调整为 {}.{:02}%", axis.label(), bp / 100, bp % 100),
            Measure::Levy { axis, before, after } => format!("{}  {:.2}% → {:.2}%", axis.label(),
                f64::from(*before) / 100., f64::from(*after) / 100.),
            Measure::ConsumerStore(g,q)=>format!("开办一期消费社 · {g} · 2至6人各购 {q} 公斤，协调人受托签单 · 涨价每人至多一分，分摊尾差按账户顺序 · 不动会费，过半可提前返还批购结余"),
            Measure::ScreenLimit{owner,premiere,host}=>format!("《末班车前》· {owner} 首映片号 {premiere} 及该场开幕实录 · {host} 自落实次日起28日内新单仅准一名本会会员观看，不售散票。原票照旧，其他场所、另摄作品不受限"),
            Measure::ScreenPetition{government,rule}=>format!("向 {government} 申诉限映案 #{rule} · 申请提前恢复本会新单售票，须当地议会另议"),
            Measure::ScreenRestore{rule,petition}=>format!("依接映会所申诉 #{petition} 提前解除限映案 #{rule} · 落实次日起新单恢复售票"),
            Measure::Bilingual(on)=>if *on {"准许本级办学地以新购教学刊余本开双文对照课，须双文导师及自愿学员，不改变正课或拨款"}else{"停止以后新购教学刊的双文课，既已订妥的本期保留"}.to_owned(),
            Measure::LocalReception(on)=>if *on {"会员提议 · 本会新购教学与阅览刊的席位留给本地，不承接异地联播。原刊、已签单照旧"}else{"会员提议 · 恢复新订阅览室接收异地联播，不增加会费"}.to_owned(),
            Measure::PublicRadio(on)=>if *on {"通过公共广播章程 · 隔日保留地方晚间时段，编辑独立选稿，公开各台拨付班账；不改变此前已签令，不追加拨款"} else {"废止公共广播章程 · 此后恢复按需调度，已公开账不撤回"}.to_owned(),
            Measure::BudgetSeats(pr)=>format!("仅改选下届预算代表 · {} · 一区一席，同票留缺，按同票比较两制 · 不改旧案与居民、机构权重",if *pr{"总票最大余数分席"}else{"分区胜出"}),
            Measure::HomeAct{child,..}=>format!("授权{}议会按本级拨款提请市政新建案 · 不承诺上级拨款",self.organization_display_name(child,false)),
            Measure::LocalWorks{district,service,act}=>format!("地区 {} · 优先开建{} · 依自治法案 #{} · 上限为该地当期市政余额",district.index(),
                ["供水","排水","电车","照明"].get(usize::from(*service)).copied().unwrap_or("未知设施"),act),
            Measure::Secrecy(true) => "会员改选负责人改用秘密票 · 仅公布票重规则与总票 · 不得交换选票".into(),
            Measure::Secrecy(false) => "会员改选负责人恢复记名 · 不变更既有提名".into(),
            Measure::Disclosure(v) => format!("信息公开度调至 {v}%"),
            Measure::Franchise(v) => format!("常规议事改依{}权", v.label()),
            Measure::Succession(v) => format!("负责人改行{}制", v.label()),
            Measure::Distribution(v) => format!("内部分配改为{}", v.label()),
            Measure::Appoint(p) => format!("任命{}履职", self.principal_name(id, p)),
            Measure::FillDesignation { nominee, .. } =>
                format!("补指定{}接任空缺职务", self.principal_name(id, nominee)),
            Measure::Revoke(number) => format!("撤销第 {number} 号决定"),
            Measure::Affiliation { other, action } => {
                let Some(row) = self.org_registry.reporting_row(other) else { return "隶属事项 · 原组织已撤销".into() };
                let label = if action.is_intervention() && self.council_access(row.id()) < 75 {
                    "上级干预"
                } else { action.label() };
                format!("{label} · {}", self.council_name(row.id()))
            }
            Measure::Allocate(change) => {
                let action: String = match change {
                    AllocationChange::Target(_, goal) => goal.map_or("恢复自动投入".into(), |t| t.label().to_owned()),
                    AllocationChange::Priority(_, rank) => rank.label().to_owned(),
                    AllocationChange::Share(_, share) => share.map_or("按剩余缺口".into(), |n| format!("章程权重 {n}")),
                    AllocationChange::Start(_) => "启动".into(),
                    AllocationChange::Stop(_) => "终止".into(),
                    AllocationChange::Resume(_) => "恢复受理".into(),
                    AllocationChange::Kit(_, hold, revision, _) =>
                        return self.equipment_motion_title(id, if revision % 2 == 0 { "整套原地封存" } else { "复用原套件" }, hold),
                    AllocationChange::KitExecution { hold, resume, .. } =>
                        return self.equipment_motion_title(id, if *resume { "恢复原单" } else { "终止待件执行" }, hold),
                };
                let name = self.allocation_summary(id.as_str()).ok()
                    .and_then(|view| view.items.into_iter().find(|p| p.id == change.item()))
                    .map_or_else(|| change.item().to_owned(), |p| p.name);
                format!("{name} · {action}")
            }
        }
    }

    pub fn faction_results(&self, id: &OrgId, slot: usize) -> (u32, u32, i8) {
        self.org_registry.councils.sessions.get(id).filter(|_| slot < 4)
            .map_or((0,0,0), |c| (c.successes[slot], c.setbacks[slot], c.reputation[slot]))
    }

    pub fn council_assets(&self, id: &OrgId) -> Vec<String> {
        use crate::formal_bootstrap::finance::private_credit::EnterpriseStatus;
        let Ok(row) = self.org_registry.live(id) else { return vec![] };
        let raw = id.as_str();
        let access = self.council_access(id);
        if access < 50 { return vec!["账目只向有权阅览的成员开放".into()]; }
        let mut lines = Vec::new();
        let site = self.private_credit().sites.get(raw);
        let operating = self.organization_operating(raw);
        let former = site.is_some_and(|s| matches!(s.status, EnterpriseStatus::Acquired | EnterpriseStatus::Closed));
        if !operating && access >= 75 {
            let status = match site.map(|s| s.status) {
                Some(EnterpriseStatus::Acquired) => "厂址已转让。原账户与接办方分列。",
                Some(EnterpriseStatus::Closed) => "企业已停业清算。",
                Some(EnterpriseStatus::Administration) => "司法接管中，原经营权暂停。",
                Some(EnterpriseStatus::Liquidating) => "清算中，原经营权暂停。",
                _ => "经营权已暂停。",
            };
            lines.push(status.into());
            if site.is_some_and(|s| s.original_equity_extinguished) {
                lines.push("原股本已注销。".into());
            }
        }
        if let Ok(account) = row.account_balance(&self.ledger) {
            let currency = self.organization_currency(raw);
            let label = if former && access >= 75 { "原企业账户" } else { "账面" };
            lines.push(currency.account_line(label, account.cash, account.reserved, account.available));
        } else {
            lines.push("未设独立结算账户".into());
        }
        if access < 75 { return lines; }
        lines.extend(self.subscription_detail(id));
        if let Some(bank) = self.private_credit().banks.get(raw) {
            let currency = self.organization_currency(raw);
            if let Some(account) = self.ledger.org_account(id).filter(|a| a.account_id == bank.account &&
                row.account_balance(&self.ledger).is_ok_and(|b| b.account_id != a.account_id)) {
                lines.push(currency.account_line("另列银行账户", account.cash, account.reserved, account.available));
            }
            let rescue = self.private_credit().flows.values()
                .filter(|f| f.to == bank.account && f.kind == "bank_rescue")
                .map(|f| f.amount).sum::<i64>();
            lines.push(format!("银行认购股本 {}    救助出资 {}（无票权）    清退实付 {}",
                currency.amount(bank.capital_paid - rescue), currency.amount(rescue), currency.amount(bank.equity_returned)));
            if bank.equity_returned > 0 {
                lines.push("清退按实缴股本和已登记的救助出资分配。".into());
            }
            let votes = self.constituency(id, Power::Capital);
            if votes.is_empty() {
                lines.push("当前无有效资本票权".into());
            } else {
                let total: u128 = votes.iter().map(|(_, n)| u128::from(*n)).sum();
                for (holder, n) in votes {
                    lines.push(format!("资本事项票权  {}  {n}/{total}", self.voter_name(id, Power::Capital, &holder)));
                }
            }
        }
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
                // An opening factory records a district, not a street address.
                // The operating site's name is a separate asset record.
                if let Some(plant) = org.firm.as_deref().and_then(|firm| self.funded_site_base(firm))
                    .filter(|plant| plant.district == org.place) {
                    let district = ["admin1", "admin2"].into_iter()
                        .find_map(|kind| crate::display_names::entity_ref(kind, &org.place, false))
                        .filter(|s| !crate::display_names::is_placeholder(s));
                    let authority = self.administration().get(plant.district_id)
                        .and_then(|s| s.controlling_government_org_id.as_deref())
                        .and_then(|raw| OrgId::new(raw).ok()).map(|gov| self.council_name(&gov));
                    let mut registration = district.map_or_else(|| "仅登记政区".to_owned(), |d| format!("登记政区  {d}"));
                    if let Some(gov) = authority { registration.push_str(&format!("  ·  现辖 {gov}")); }
                    lines.push(format!("{registration}  ·  未载具体地址"));
                } else {
                    let place = self.place_name(&org.place);
                    lines.push(if crate::display_names::is_placeholder(place) { "登记地点未载明".into() }
                        else { format!("登记地点  {place}") });
                }
            }
            if let Some(firm) = org.firm.as_deref() {
                if row.kind() == Kind::Enterprise && operating {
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
                    let label = if former { "原企业库存记录" } else { "实物库存" };
                    lines.push(format!("{label}  谷物 {grain}   面包 {bread}"));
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

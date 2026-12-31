use super::{NewsWindow, WorldTelegraph, chinese, unique, Attribution, Importance::*, InitialWorld, Section, Section::*};
use crate::administrative::AdminId;
use crate::formal_bootstrap::{
    dynamic_crises::{CrisisKind, Scope},
    events::{Condition, Definition, Effect, EventOption},
    organization_diplomacy::{DiplomaticAction, DiplomaticOrder, TreatyKind},
};
use crate::land_battle::LandBattleOutcome;

// Scenario descriptions also contain branch instructions. Print the reported event
// and the agreed decision, leaving simulation mechanics in the source definition.
fn history_title(def: &Definition) -> &str {
    let title = match crate::display_names::entity_ref("events", &def.id, false).unwrap_or(&def.title) {
        "七月危机：国际调停分支" => "七月危机议请国际调停",
        s if s.contains("路线：") || s.contains("分支：") => {
            s.split_once('：').map_or(s, |(_, news)| news)
        }
        s => s,
    };
    chinese(title, "地方要事")
}

fn history_lead(def: &Definition) -> String {
    let lead = def
        .background
        .trim_start_matches("反事实分支：")
        .trim_start_matches("分支设定：")
        .split(['。', '；'])
        .next()
        .unwrap_or_default();
    let lead = chinese(lead, "本埠接报，此事已提上日程");
    format!("{lead}。")
}

fn history_decision(option: &EventOption) -> &str {
    let label = option
        .label
        .split('（')
        .next()
        .unwrap_or_default()
        .trim_start_matches("选择")
        .trim_end_matches("路线");
    let label = match label {
        "招抚拳民并进入朝廷危机议程" => "招抚拳民，交朝廷议处",
        "沿宣战后的历史危机路线推进" => "照宣战诏书办理",
        s => s,
    };
    chinese(label, "依所议办法办理")
}

impl InitialWorld {
    pub(in crate::formal_bootstrap) fn report_history(
        &mut self,
        def: &Definition,
        choice: Option<&EventOption>,
    ) {
        let place = def
            .region
            .split_once('·')
            .map_or(def.region.as_str(), |(_, p)| p)
            .split(['／', '与', '和'])
            .next()
            .unwrap_or(&def.region);
        let mut a = Attribution {
            source: def.id.clone(),
            place_label: Some(chinese(place, "本埠").into()),
            ..Default::default()
        };
        if let Some((id, _)) = crate::display_names::opening_place_names()
            .iter()
            .find(|(id, name)| id.starts_with("place:") && name.as_str() == place)
        {
            a.locations.push(id.clone());
        }
        // Follow prerequisites for participants in a follow-up with no repeated party clauses.
        let mut pending = vec![def];
        let mut seen = std::collections::BTreeSet::new();
        while let Some(prior) = pending.pop() {
            if !seen.insert(&prior.id) {
                continue;
            }
            for c in &prior.conditions {
                match c {
                    Condition::OrganizationActive { id } => unique(&mut a.orgs, id.clone()),
                    Condition::PersonAlive { id, .. } => unique(&mut a.actors, id.clone()),
                    Condition::Controller { admin, government } => {
                        unique(&mut a.districts, *admin);
                        if let Some(g) = government {
                            unique(&mut a.orgs, g.clone());
                        }
                    }
                    Condition::Chosen { event, .. } => {
                        if let Some(parent) = self.historical_event_definition(event) {
                            pending.push(parent);
                        }
                    }
                }
            }
        }
        if a.locations.is_empty() && a.orgs.is_empty() && a.districts.is_empty() {
            a.polity = def.options.iter().find_map(|o| match &o.effect {
                Effect::MarketReserve { unit, .. } => Some(unit.clone()),
                _ => None,
            });
        }
        if let Some(o) = choice {
            match &o.effect {
                Effect::Procurement { organization, .. } => {
                    unique(&mut a.orgs, organization.clone())
                }
                Effect::MarketReserve { unit, .. } => a.polity = Some(unit.clone()),
                _ => (),
            }
        }
        let label = history_title(def);
        let section = if [
            "和约", "条约", "同盟", "议会", "协定", "政府", "政变", "登基",
        ]
        .iter()
        .any(|w| label.contains(w))
        {
            Diplomacy
        } else if ["战役", "宣战", "围困", "开战"]
            .iter()
            .any(|w| label.contains(w))
        {
            Military
        } else if ["发明", "科学", "诺贝尔", "试飞"]
            .iter()
            .any(|w| label.contains(w))
        {
            Science
        } else if ["商号", "银行", "铁路", "债"]
            .iter()
            .any(|w| label.contains(w))
        {
            Economy
        } else {
            Society
        };
        let (title, body) = if let Some(option) = choice {
            (
                format!("{label}续电"),
                format!("前电所报一事，现已议定：{}。", history_decision(option)),
            )
        } else {
            (label.to_owned(), history_lead(def))
        };
        self.publish(
            section,
            if matches!(section, Diplomacy | Military) {
                Headline
            } else {
                Brief
            },
            a,
            title,
            body,
        );
    }

    pub(in crate::formal_bootstrap) fn report_crisis(&mut self, i: usize) {
        use CrisisKind::*;
        let r = &self.dynamic_crisis_log()[i];
        let s = &r.signal;
        let closed = r.resolved_day.is_some();
        let mut a = Attribution {
            source: r.reference(),
            ..Default::default()
        };
        if let Some(center) = s
            .center
            .as_deref()
            .and_then(|id| id.strip_prefix("market:center:"))
        {
            a.locations.push(center.to_owned());
        }
        if let Some(leaders) = &s.leader {
            for id in leaders.split('|') {
                unique(&mut a.orgs, id.to_owned());
            }
        }
        match &s.scope {
            Scope::Bank(id) | Scope::Government(id) => unique(&mut a.orgs, id.clone()),
            Scope::District(d) => a.districts.push(*d),
            Scope::Commodity { unit, .. } => a.polity = Some(unit.clone()),
            Scope::Technology(_) => (),
        }
        unique(&mut a.orgs, s.government.clone());
        let gov = self.org_label(&s.government);
        let (section, title, summary) = match (&s.kind, &s.scope, closed) {
            (TechFirstBreakthrough, Scope::Technology(id), done) => {
                let original = self
                    .technologies()
                    .get(id)
                    .map_or("", |t| t.name.as_str());
                let tech = crate::display_names::entity_or("technologies", id, original, false);
                let mut names = a
                    .orgs
                    .iter()
                    .take(3)
                    .map(|id| self.org_label(id))
                    .collect::<Vec<_>>()
                    .join("、");
                if a.orgs.len() > 3 {
                    names.push_str(&format!("等{}方", a.orgs.len()));
                }
                if done {
                    (
                        Science,
                        format!("「{tech}」首报期满"),
                        format!("前报{names}研成「{tech}」，首报优待今已期满。"),
                    )
                } else {
                    (
                        Science,
                        format!("「{tech}」首告研成"),
                        format!("{names}报称「{tech}」研究告成。各地所报以此日为最早。"),
                    )
                }
            }
            (BankingPanic, Scope::Bank(bank), done) => {
                let name = self.org_label(bank);
                if done {
                    (
                        Economy,
                        format!("{name}挤兑渐息"),
                        format!("前报储户争兑之事，连日指标已回稳，{gov}辖内本次挤兑告息。"),
                    )
                } else {
                    (
                        Economy,
                        format!("{name}发生挤兑"),
                        format!("{name}存户争相提款，已列入本地金融急报。"),
                    )
                }
            }
            (IndustrialMonopoly, Scope::Commodity { good, .. }, done) => {
                let original = self
                    .macro_economy
                    .commodity_info(good)
                    .map_or("", |g| g.0);
                let good = crate::display_names::entity_or("commodities", good, original, false);
                let leader = self.org_label(s.leader.as_deref().unwrap_or(""));
                if done {
                    (
                        Economy,
                        format!("{good}独占之势渐解"),
                        format!("前报{leader}所涉{good}行情，近日报价与市占情形已趋缓。"),
                    )
                } else {
                    (
                        Economy,
                        format!("{leader}占据{good}大宗供应"),
                        format!(
                            "据商情汇报，该号所占供给已达百分之{}，市价同告高涨。",
                            s.indicators.concentration_bp / 100
                        ),
                    )
                }
            }
            (Famine, Scope::District(d), false) => {
                use crate::l0_seasons::Shock;
                if let Some(shock) = self.harvest_warning(*d, r.opened_day, &s.indicators) {
                    let cause = match shock {
                        Shock::Drought => "旱灾致",
                        Shock::Flood => "涝灾致",
                        Shock::Frost => "霜冻致",
                        Shock::WeakMonsoon => "雨季失时致",
                        Shock::None => "本地",
                    };
                    let alert = if s.indicators.acute_food_shortage() { "粮荒告急" } else { "粮荒预警" };
                    (
                        Society,
                        format!("{cause}歉收，{alert}"),
                        format!(
                            "{gov}辖内作物严重减产，存粮可支撑 {:.1} 日，居民营养满足率 {:.0}%。",
                            s.indicators.stock_days,
                            f64::from(s.indicators.nutrition_bp) / 100.,
                        ),
                    )
                } else {
                    (
                        Society,
                        "粮荒告急".into(),
                        format!("{gov}辖内粮市连日报缺，居民口粮难继。"),
                    )
                }
            }
            (Famine, _, true) => (
                Society,
                "粮荒渐解".into(),
                format!("{gov}辖内前报缺粮之区，口粮供给已连续好转。"),
            ),
            (GeneralStrike, _, false) => (
                Society,
                "工人相继停工".into(),
                format!("{gov}辖下工潮扩大，本地各厂用工与生产同受影响。"),
            ),
            (GeneralStrike, _, true) => (
                Society,
                "大罢工渐息".into(),
                format!("{gov}辖下前报停工之区，劳资情势连日缓和。"),
            ),
            (RevolutionaryUpheaval, _, false) => (
                Diplomacy,
                "改制风潮骤起".into(),
                format!("{gov}治下政情趋紧，要求改制之声日盛。"),
            ),
            (RevolutionaryUpheaval, _, true) => (
                Diplomacy,
                "改制风潮趋缓".into(),
                format!("{gov}前报政局风波，连日已见缓和。"),
            ),
            _ => return,
        };
        let importance = if closed { Brief } else { Headline };
        if s.kind == Famine {
            self.transmit(section, importance, a, title, summary, self.clock.snapshot().total_minutes);
        } else {
            self.publish(section, importance, a, title, summary);
        }
    }

    pub(in crate::formal_bootstrap) fn diplomatic_copy(
        &self,
        o: &DiplomaticOrder,
    ) -> Option<(Section, String, String)> {
        use DiplomaticAction::*;
        let (a, b) = (self.org_label(&o.issuer), self.org_label(&o.counterparty));
        Some(match &o.decision {
            OpenCrisis { .. } => (
                Diplomacy, format!("{a}与{b}邦交进入危机"),
                "双方邦交生变，战事尚未开始。".into(),
            ),
            ResolveCrisis => (
                Diplomacy, format!("{a}与{b}邦交危机缓解"),
                "两国危机已解除。".into(),
            ),
            DefendAlly { principal, .. } => (
                Diplomacy, format!("{a}依同盟承诺对{b}参战"),
                format!("盟国{}遭宣战后，{a}照约参战。", self.org_label(principal)),
            ),
            DeclareWar => (
                Diplomacy,
                format!("{a}向{b}宣战"),
                format!("两国邦交生变，{a}已正式宣战，交战令已经颁行。"),
            ),
            Conclude {
                treaty: TreatyKind::Alliance,
                ..
            } => (
                Diplomacy,
                format!("{a}与{b}订盟"),
                "两国议定同盟，盟约即日生效。".into(),
            ),
            Armistice { .. } => (
                Diplomacy,
                format!("{a}与{b}停战"),
                "两国议定暂息兵戈，停战令已下。".into(),
            ),
            MakePeace { cede } => (
                Diplomacy,
                format!("{a}与{b}议和"),
                if cede.is_empty() {
                    "和约既定，两国息战，疆界照旧。".into()
                } else {
                    format!("和约既定，两国息战。约内移交政区共{}处。", cede.len())
                },
            ),
            MakePeaceWithReparations { terms, cede } => (
                Diplomacy,
                format!("{a}与{b}订立赔款和约"),
                format!(
                    "双方息战。约定赔款分{}期，每期{}分，另列移交政区{}处。",
                    terms.periods,
                    terms.installment,
                    cede.len()
                ),
            ),
            ConcludePeace { cede, payment, commerce } => (
                Diplomacy, format!("{a}与{b}签订和约"),
                format!("双方息战；交割政区{}处{}{}。", cede.len(),
                    match payment {
                        Some(crate::formal_bootstrap::organization_diplomacy::PeacePayment::LumpSum { .. }) => "，赔款已一次清偿",
                        Some(crate::formal_bootstrap::organization_diplomacy::PeacePayment::Installments { .. }) => "，赔款按约分期",
                        None => "",
                    },
                    if commerce.is_some() { "，双边贸易重开" } else { "" }),
            ),
            _ => return None,
        })
    }

    pub(in crate::formal_bootstrap) fn report_diplomacy(&mut self) {
        self.report_multilateral_event();
        let o = &self
            .diplomatic_events()
            .last()
            .expect("committed diplomatic order")
            .order;
        let Some((section, title, body)) = self.diplomatic_copy(o) else {
            return;
        };
        let a = Attribution {
            source: o.id.clone(),
            orgs: vec![o.issuer.clone(), o.counterparty.clone()],
            ..Default::default()
        };
        self.transmit(section, Headline, a, title, body, self.clock.snapshot().total_minutes);
    }

    pub(in crate::formal_bootstrap) fn report_armistice_expirations(&mut self) {
        let start = self.armistice_expiration_window_start();
        let first = self.telegraph.armistice_cursor.unwrap_or(0).saturating_sub(start);
        let len = self.armistice_expiration_events().len();
        for i in first..len {
            let event = self.armistice_expiration_events()[i].clone();
            if self.telegraph.reported_armistice_expirations.contains(&event.event_id) { continue; }
            let [a, b] = &event.parties;
            let (left, right) = (self.org_label(a), self.org_label(b));
            self.transmit(
                Diplomacy,
                Headline,
                Attribution {
                    source: event.event_id,
                    orgs: event.parties.into(),
                    ..Default::default()
                },
                format!("{left}与{right}休战期满复战"),
                format!("两国休战期限于{}届满，交战状态自该日起恢复。", super::format_date(event.day)),
                event.day * super::MINUTES_PER_DAY,
            );
        }
        let end = start + len;
        self.telegraph.armistice_cursor = (end != 0).then_some(end);
        self.telegraph.reported_armistice_expirations.clear();
    }

    pub(in crate::formal_bootstrap) fn restore_armistice_expiration_dispatches(&mut self, compact: bool) -> std::io::Result<()> {
        let valid: std::collections::BTreeSet<_> = self.armistice_expiration_events().iter()
            .map(|e| e.event_id.clone()).collect();
        let total = self.armistice_expiration_window_start() + self.armistice_expiration_events().len();
        if self.telegraph.armistice_cursor.is_some_and(|count| count > total)
            || compact && self.telegraph.armistice_cursor.unwrap_or(0) < self.armistice_expiration_window_start()
        {
            return Err(super::invalid("telegraph references an unknown armistice expiration"));
        }
        // Legacy saves may only preserve a mixed publication archive. Compact
        // these consumed IDs into the chronological cursor on this restore.
        for row in &self.telegraph.rows {
            if valid.contains(&row.source_id) {
                self.telegraph.reported_armistice_expirations.insert(row.source_id.clone());
            }
        }
        // All old dispatch IDs have now been validated; collect expiration evidence
        // before dropping display rows. The newest ID and all cursors survive.
        let drop = self.telegraph.rows.len().saturating_sub(WorldTelegraph::CAPACITY);
        self.telegraph.rows.drain(..drop);
        self.telegraph.window = NewsWindow::Last60;
        self.report_armistice_expirations();
        self.deliver_telegraph(self.clock.snapshot().total_minutes);
        Ok(())
    }

    pub(in crate::formal_bootstrap) fn report_arms_detention(&mut self, id:u64, at:&str, buyer:&str, seller:&str, minute:i64) {
        self.transmit(Military, Brief, Attribution { source:format!("world_major:arms_detention:{id}"),
            locations:vec![at.into()],orgs:vec![buyer.into(),seller.into()],..Default::default()
        },"军需货轮受扣".into(),"到站军需货物已扣留，原订军库未获交付。".into(),minute);
    }

    pub(in crate::formal_bootstrap) fn report_rail_grant(&mut self,host:&str,foreign:&str,edge:&str,label:&str,note:&str,minute:i64){
        self.transmit(Economy,Brief,Attribution{
            source:format!("world_major:rail_grant:{edge}:{label}:{minute}"),
            orgs:vec![host.into(),foreign.into()],..Default::default()
        },format!("{}铁路{label}",self.org_label(host)),note.into(),minute);
    }

    pub(in crate::formal_bootstrap) fn report_sovereign_default(&mut self, government: &str, reference: &str, minute: i64) {
        let name = self.org_label(government);
        self.transmit(
            Economy, Headline,
            Attribution { source: format!("sovereign_default:{reference}"), orgs: vec![government.to_owned()], ..Default::default() },
            format!("{name}未能按期偿债"),
            "经当期款项结算，尚有到期本息未能付清。".to_owned(),
            minute,
        );
    }

    pub(in crate::formal_bootstrap) fn report_municipal_health(&mut self, center: &str, district: Option<AdminId>, minute: i64) {
        let locations = center.strip_prefix("market:center:").filter(|place| self.place_label(place).is_some())
            .into_iter().map(str::to_owned).collect();
        self.transmit(Society, Headline, Attribution {
            source: format!("municipal_health:{center}:{minute}"), locations,
            districts: district.into_iter().collect(), ..Default::default()
        }, "本埠疫病告警".into(), "市内病患增多，护理与清洁用具告紧。".into(), minute);
    }

    pub(in crate::formal_bootstrap) fn report_currency_suspension(
        &mut self, government: &str, reason: crate::formal_bootstrap::finance::banknotes::Suspension,
    ) {
        use crate::formal_bootstrap::finance::banknotes::Suspension;
        let sentence = match reason {
            Suspension::War => "战事阻遏本埠款项周转。",
            Suspension::Deflation => "市价连日急跌，钱庄收紧出纳。",
            Suspension::Default => "到期款项未能付清，钱庄出纳转紧。",
            Suspension::RateShock => "市面借息骤涨，短款难筹。",
            Suspension::Run => "备兑不足，金款出纳暂行收紧。",
        };
        let name = self.org_label(government);
        self.transmit(
            Economy, Headline,
            Attribution {
                source: format!("currency_suspension:{government}:{}", self.clock.current_day()),
                orgs: vec![government.to_owned()],
                ..Default::default()
            },
            format!("{name}暂停纸券兑金"),
            format!("{sentence}纸券兑付暂缓。市面仍可转让票据，票面债权未予注销。"),
            self.clock.snapshot().total_minutes,
        );
    }

    /// Called only for an actually completed charter transition, never a
    /// proposed reform or a growing faction bar.
    pub(in crate::formal_bootstrap) fn report_technical_exchange(&mut self, host: &str, guest: &str, what: &str, minute:i64) {
        self.transmit(Science, Brief, Attribution {
            source: format!("industrial_exchange:{host}:{guest}:{what}:{minute}"),
            orgs: vec![host.to_owned(),guest.to_owned()], ..Default::default()
        }, format!("{}与{}：{what}",self.org_label(host),self.org_label(guest)), what.to_owned(), minute);
    }

    pub(in crate::formal_bootstrap) fn report_budget_ruling(&mut self, government: &str, bill: &str,
        ruling: crate::org_core::parliament::Ruling)
    {
        if ruling.outcome != std::cmp::Ordering::Greater {
            self.telegraph.last_refused_bill.insert(government.to_owned(), self.clock.current_day());
        }
        let chamber = if ruling.assembly { "议院" } else { "廷议" };
        let name = self.org_label(government);
        let outcome = ruling.label();
        let minute = self.clock.snapshot().total_minutes;
        self.transmit(Economy, Headline, Attribution {
            source: format!("world_major:budget:{government}:{bill}:{outcome}:{minute}"),
            orgs: vec![government.to_owned()], ..Default::default()
        }, format!("{name}{chamber}{outcome}{bill}"),
            if ruling.outcome == std::cmp::Ordering::Greater { "议案得准，交有司办理。" }
            else { "新案未行，仍循旧章。" }.to_owned(), minute);
    }

    pub(in crate::formal_bootstrap) fn report_peace_petition(&mut self,raw:&str,government:&str,opponent:&str) {
        let minute=self.clock.snapshot().total_minutes;
        self.transmit(Society,Brief,Attribution{
            source:format!("world_major:petition:{raw}:{minute}"),
            orgs:vec![raw.to_owned(),government.to_owned()],..Default::default()
        },format!("{}通过反战请愿",self.org_label(raw)),
            format!("因本地征兵争议，会员表决请{}停止对{}作战。请愿不构成停战令。",
                self.org_label(government),self.org_label(opponent)),minute);
    }

    pub(in crate::formal_bootstrap) fn report_charter_reform(&mut self, organization: &str, reference: &str) {
        if self.political_organization(organization).is_none() && self.organization(organization).is_none() {
            return;
        }
        let name = self.org_label(organization);
        self.transmit(
            Society, Headline,
            Attribution { source: reference.to_owned(), orgs: vec![organization.to_owned()], ..Default::default() },
            format!("{name}改定章程"),
            "章程所定的新议事或治理办法已经生效。".to_owned(),
            self.clock.snapshot().total_minutes,
        );
    }

    pub(in crate::formal_bootstrap) fn report_mineral_discovery(
        &mut self, district: AdminId, good: &str, deep: bool, minute: i64,
    ) {
        // Public notice names only the district and the operation. The source
        // does not expose a point, exact reserves or the private report.
        let kind = if deep { "深层矿藏" } else { "矿床" };
        let name = self.macro_economy.commodity_info(good).map_or("", |row| row.0);
        let name = chinese(name, "矿产");
        self.transmit(
            Science, Headline,
            Attribution {
                source: format!("mineral_discovery:{}:{good}:{}", district.index(), if deep { "deep" } else { "initial" }),
                districts: vec![district],
                ..Default::default()
            },
            format!("本区探明{kind}"),
            format!("本区实地勘查已证实{name}矿藏，储量与矿址不刊。"),
            minute,
        );
    }

    pub(in crate::formal_bootstrap) fn report_territory(&mut self, i: usize) {
        let e = &self.territorial_events()[i];
        if e.rejected {
            return;
        }
        // A successful split in a district governed by its metropolitan or
        // subject government is public even where no player issued a declaration.
        // Do not describe a negotiated transfer as fighting or report casualties.
        if let crate::formal_bootstrap::organization_registration::TerritorialChange::Secede { from, founded, .. }
            = &e.order.change
        {
            let districts: Vec<_> = e.changes.iter().filter_map(|delta| {
                let subject = self.district_government_scaffold(delta.admin_id)?;
                let (child, parent) = self.fiscal_subject(&subject.organization)?;
                ((from == &parent.organization || from == &child.organization)
                    && delta.previous_controller.as_ref() == Some(from) && delta.controller == founded.id)
                    .then_some(delta.admin_id)
            }).collect();
            if !districts.is_empty() {
                let name = self.org_label(&founded.id);
                self.transmit(Society, Headline, Attribution {
                    source: format!("world_major:secession:{}", e.order.id),
                    orgs: vec![from.clone(), founded.id.clone()], districts, ..Default::default()
                }, "属地另立政权".into(),
                format!("辖内实控已改由{name}掌理，新政权已立。"), e.minute);
                return;
            }
        }
        let Some(first) = e.changes.first() else {
            return;
        };
        let Some(old) = &first.previous_controller else {
            return;
        };
        let mut a = Attribution {
            source: e.order.id.clone(),
            ..Default::default()
        };
        for c in &e.changes {
            if let Some(id) = &c.previous_controller {
                unique(&mut a.orgs, id.clone());
            }
            unique(&mut a.orgs, c.controller.clone());
            a.districts.push(c.admin_id);
        }
        let new = self.org_label(&first.controller);
        let old = self.org_label(old);
        self.publish(
            Diplomacy,
            Headline,
            a,
            "政区管辖易手".into(),
            format!(
                "接地方电，原由{old}管辖之地已交{new}接掌，此次共及{}处。",
                e.changes.len()
            ),
        );
    }

    pub(in crate::formal_bootstrap) fn report_battle(
        &mut self,
        id: u64,
        district: Option<AdminId>,
        city: Option<String>,
        attacker: &str,
        defender: &str,
        won: bool,
        captured: bool,
        outcome: LandBattleOutcome,
    ) {
        if outcome == LandBattleOutcome::Disengaged {
            return;
        }
        let (a, b) = (self.org_label(attacker), self.org_label(defender));
        let (winner, loser) = if won { (&a, &b) } else { (&b, &a) };
        let (title, body) = if outcome == LandBattleOutcome::Draw {
            (
                "两军交战未分胜负".into(),
                format!("{a}、{b}两军战罢，各未得胜。"),
            )
        } else if captured {
            let objective = city
                .as_deref()
                .and_then(|p| self.place_label(p))
                .unwrap_or_else(|| "守区".into());
            (
                format!("{winner}军攻克{objective}"),
                format!("{winner}军夺得{objective}。原由{loser}驻守之政区，实控已移交。"),
            )
        } else {
            (
                format!("{winner}军获胜"),
                format!("当地交锋已毕，{winner}军胜{loser}军，战果由驻地报到。"),
            )
        };
        let mut orgs = vec![attacker.into(), defender.into()];
        for team in [
            crate::land_battle::LandTeam::Friendly,
            crate::land_battle::LandTeam::Opposing,
        ] {
            if let Some(id) = self.battle_army_id(team) {
                unique(&mut orgs, id.to_owned());
            }
        }
        self.publish(
            Military,
            Headline,
            Attribution {
                source: format!("battle:{id}"),
                districts: district.into_iter().collect(),
                locations: city.into_iter().collect(),
                place_label: district.is_none().then(|| "前线野战区".into()),
                orgs,
                ..Default::default()
            },
            title,
            body,
        );
    }

    pub(in crate::formal_bootstrap) fn report_construction(
        &mut self,
        p: &crate::formal_bootstrap::ConstructionStart,
    ) {
        let org = self.org_label(&p.organization);
        let place = format!("place:{}", p.parcel.city_id);
        let action = if p.kind == crate::formal_bootstrap::ConstructionKind::Expansion {
            "扩厂告竣"
        } else {
            "新厂落成"
        };
        let district = self.parcel_district(&p.parcel);
        self.publish(
            Economy,
            Brief,
            Attribution {
                source: p.id.clone(),
                orgs: vec![p.organization.clone()],
                locations: vec![place],
                districts: district.into_iter().collect(),
                ..Default::default()
            },
            format!("{org}{action}"),
            format!(
                "该号报称厂房工程完竣，此次工程占地{}平方米。",
                p.footprint_m2
            ),
        );
    }

    pub(in crate::formal_bootstrap) fn report_firm(
        &mut self,
        source: String,
        org: &str,
        other: Option<&str>,
        action: &str,
        body: String,
    ) {
        if self
            .telegraph
            .rows
            .iter()
            .rev()
            .take_while(|r| r.day == self.clock.current_day())
            .any(|r| {
                r.section == Economy
                    && r.source_id == source
                    && r.organizations.first().is_some_and(|id| id == org)
                    && r.title.ends_with(action)
            })
        {
            return;
        }
        let name = self.org_label(org);
        let mut a = Attribution {
            source,
            orgs: vec![org.into()],
            ..Default::default()
        };
        if let Some(plant) = self
            .organization(org)
            .and_then(|o| o.firm.as_ref())
            .and_then(|f| self.enterprise_opening.industry.get(f))
        {
            a.districts.push(plant.district_id);
            a.polity = Some(plant.polity.clone());
            a.locations.push(plant.district.clone());
            // Keep the actual works as the filing site when this installation lacks district names.
            if self
                .administrative_opening
                .market_regions
                .get(&plant.district_id)
                .is_none_or(|d| !super::is_copy(&d.name))
            {
                let label = crate::display_names::field_ref("enterprises", &plant.firm(), "site_name_zh")
                    .unwrap_or(&plant.site_name);
                a.place_label = Some(chinese(label, "本地厂区").to_owned());
            }
        }
        if let Some(id) = other {
            a.orgs.push(id.into());
        }
        self.publish(
            Economy,
            if action == "扩充厂务" {
                Brief
            } else {
                Headline
            },
            a,
            format!("{name}{action}"),
            body,
        );
    }

    pub(in crate::formal_bootstrap) fn report_career_change(&mut self, person:&str, serial:u64,
        code:&str, title:&str, detail:&str){
        let minute=self.clock.snapshot().total_minutes;
        self.transmit(Society, Brief, Attribution {
            source:format!("world_major:career:{person}:{code}:{serial}"), actors:vec![person.to_owned()],
            ..Default::default()
        }, title.to_owned(), detail.to_owned(), minute);
    }

    pub(in crate::formal_bootstrap) fn report_campaign(
        &mut self,
        id: u64,
        actor: &str,
        org: &str,
        place: &str,
        won: bool,
    ) {
        let p = self
            .person_profile(actor)
            .ok()
            .map(|v| crate::display_names::entity_or("people", actor, &v.name, false))
            .unwrap_or_else(|| crate::display_names::entity("people", actor, false));
        let o = self.org_label(org);
        let (title, body) = if won {
            (
                format!("{p}当选{o}主事"),
                format!("{o}选举揭晓，推举{p}接掌会务。"),
            )
        } else {
            (
                format!("{p}出面竞逐{o}主事"),
                format!("{o}改选在即，{p}已正式出面竞逐主事之职。"),
            )
        };
        self.publish(
            Society,
            if won { Headline } else { Brief },
            Attribution {
                source: format!("character-action:{id}"),
                actors: vec![actor.into()],
                orgs: vec![org.into()],
                locations: vec![place.into()],
                ..Default::default()
            },
            title,
            body,
        );
    }

    pub(in crate::formal_bootstrap) fn report_press(
        &mut self,
        id: u64,
        org: &str,
        place: &str,
        district: AdminId,
        suspended: bool,
    ) {
        self.publish(
            Society,
            Brief,
            Attribution {
                source: format!("underground-press:{id}"),
                orgs: vec![org.into()],
                locations: vec![place.into()],
                districts: vec![district],
                ..Default::default()
            },
            if suspended {
                "地下报章停刊"
            } else {
                "地下报章流入市面"
            }
            .into(),
            if suspended {
                "该刊活动引人注目，此期因暴露风险而停印。"
            } else {
                "本埠有未署名报章流传。访悉该刊已付印行，撰述者姓名尚无确讯。"
            }
            .into(),
        );
    }
}


impl InitialWorld {
    /// A change of public status after a real declaration, not a prediction
    /// based on the population's language, religion or unrest alone.
    pub(in crate::formal_bootstrap) fn report_colonial_rising(&mut self, district: AdminId, org: &str) {
        let Some((child, parent)) = self.imperial_district(district) else { return };
        let title = format!("{}驻军公开起事", chinese(&child.name, "属地"));
        let parent = parent.organization.clone();
        let source = format!("world_major:rising:{org}:{}", self.clock.snapshot().total_minutes);
        self.transmit(Society, Headline, Attribution { source,
            districts: vec![district], orgs: vec![parent, org.into()], ..Default::default() },
            title, "当地驻军已公开举旗；政区是否易主，尚无定报。".into(),
            self.clock.snapshot().total_minutes);
    }

    /// Called by the live commit path only. A defensive pact is not participation,
    /// and simultaneous bilateral agreements alone are not a physical meeting.
    fn report_multilateral_event(&mut self) {
        use DiplomaticAction::*;
        use std::collections::BTreeSet;
        let Some((current, prior)) = self.diplomatic_events().split_last() else { return };
        let order = &current.order;
        let minute = current.minute;
        if let DefendAlly { declaration, principal } = &order.decision {
            let responders: BTreeSet<_> = prior.iter().rev().take_while(|e| e.minute == minute)
                .filter(|e| e.order.counterparty == order.counterparty && matches!(&e.order.decision,
                    DefendAlly { declaration: d, principal: p } if d == declaration && p == principal))
                .map(|e| e.order.issuer.as_str()).collect();
            if responders.len() == 1 && !responders.contains(order.issuer.as_str()) {
                let other = *responders.first().unwrap();
                let orgs = vec![order.issuer.clone(), other.into(), principal.clone(), order.counterparty.clone()];
                let body = format!("{}、{}已分别履行援盟之约，对{}参战，支援{}。",
                    self.org_label(&order.issuer), self.org_label(other), self.org_label(&order.counterparty), self.org_label(principal));
                self.transmit(Diplomacy, Headline, Attribution { orgs,
                    source: format!("world_major:intervention:{declaration}"), ..Default::default() },
                    "多国出面援盟".into(),body,minute);
            }
            return;
        }
        let mutual = |action: &DiplomaticAction| matches!(action, Conclude {
            treaty: TreatyKind::TradeAgreement | TreatyKind::NonAggression | TreatyKind::Alliance, .. }
            | ConcludePeace { .. } | MakePeace { .. } | MakePeaceWithReparations { .. });
        if !mutual(&order.decision) { return; }
        let delegate = |government: &str| {
            let person = self.negotiating_officer(government)?.person;
            Some((person.to_owned(), self.current_place(person)?.to_owned()))
        };
        let (Some((a, place)), Some((b, venue))) = (delegate(&order.issuer), delegate(&order.counterparty)) else { return };
        if a == b || place != venue { return; }
        // Same timestamp: an earlier signatory cannot have travelled into the
        // hall later in the day to be misrepresented as present at ratification.
        let mut parties = BTreeSet::from([order.issuer.clone(), order.counterparty.clone()]);
        let mut officers = BTreeSet::from([a,b]);
        for e in prior.iter().rev().take_while(|e| e.minute == minute) {
            if !mutual(&e.order.decision) { continue; }
            let Some((at_table, candidate)) = [(e.order.issuer.as_str(),e.order.counterparty.as_str()),
                    (e.order.counterparty.as_str(),e.order.issuer.as_str())].into_iter()
                .find(|(host, other)| parties.contains(*host) && !parties.contains(*other)) else { continue };
            let Some((rep, site)) = delegate(candidate) else { continue };
            if site != place || !officers.insert(rep) { continue; }
            let host = at_table.to_owned();
            parties.insert(candidate.to_owned());
            let body = format!("{}等三方议约人员同在一埠；相继议定条款，已分别签署。",self.org_label(&host));
            self.transmit(Diplomacy, Headline, Attribution {
                source: format!("world_major:conference:{place}:{minute}"), orgs: parties.into_iter().collect(),
                actors: officers.into_iter().collect(), locations: vec![place], ..Default::default() },
                "数国代表会商订约".into(), body, minute);
            return;
        }
    }

    /// The source fleet retains the latest major write-off per real corridor.
    /// A day's several losses on one corridor are intentionally coalesced; the
    /// bulletin describes the last recorded incident, not their sum.
    pub(in crate::formal_bootstrap) fn file_world_event_close(&mut self, minute: i64) {
        let after = self.telegraph.major_events_through.unwrap_or(minute.saturating_sub(super::MINUTES_PER_DAY));
        if after >= minute { return; }
        let losses: Vec<_> = self.transport.major_sea_losses(after,minute)
            .map(|(edge, at, slots)| (edge.id.clone(),edge.from.clone(),edge.to.clone(),at,slots)).collect();
        for (edge, from, to, at, slots) in losses {
            self.transmit(Economy, Headline, Attribution {
                source: format!("world_major:marine_loss:{edge}:{at}"),
                locations: vec![from,to], ..Default::default()
            }, "商船遇险，航线折损".into(),
            format!("海路商货已报损核销，此次损失运力共{slots}个舱位单位。"),minute);
        }
        self.close_local_press(minute);
        self.telegraph.major_events_through = Some(minute);
    }

    pub(in crate::formal_bootstrap) fn report_closed_shaft(&mut self, district: AdminId, good: &str, at: i64, minute: i64) {
        self.transmit(Economy, Headline, Attribution {
            source: format!("world_major:mine:{}:{good}:{at}",district.index()),
            districts: vec![district], ..Default::default()
        }, "深井提升设备损坏，矿场停工".into(),
        "深层采掘中提升设备失灵，井下作业已暂停，矿场正候复工。".into(), minute);
    }
}

impl InitialWorld {
    /// A locally present NPC coordinator may personally finance a society paper.
    /// Use the ordinary timed founding order and its normal failure/fee/authority rules.
    pub(in crate::formal_bootstrap) fn review_association_press(&mut self, id: &str, day: i64) -> std::io::Result<()> {
        use crate::formal_bootstrap::{character_actions::CharacterAction, organization_registration::CivicLegality};
        let Some(civic) = self.civic_organization(id) else { return Ok(()) };
        let Some(d) = civic.district_id else { return Ok(()) };
        let Some(editor) = self.civic_leader(id) else { return Ok(()) };
        if editor == self.player || self.player_directs(id) || self.character_action_busy(editor)
            || self.publications().any(|p| p.organization == id || (!p.closed && p.editor == editor)) {
            return Ok(());
        }
        let Some(gov) = self.administrative_state.get(d).and_then(|a| a.controlling_government_org_id.as_deref()) else { return Ok(()) };
        let refused = self.telegraph.last_refused_bill.get(gov).is_some_and(|&at| at <= day && day - at < 28);
        let local_crisis = self.active_dynamic_crises().any(|r| matches!(r.signal.scope, Scope::District(at) if at == d)
            && matches!(r.signal.kind, CrisisKind::GeneralStrike | CrisisKind::Famine));
        if !refused && !local_crisis {return Ok(());}
        let Some(ideology) = self.association_issue(id) else { return Ok(()) };
        let underground = civic.legality != CivicLegality::Legal;
        let Some(place) = self.current_place(editor) else {return Ok(())};
        let Some(unit) = self.market_unit_at(place) else {return Ok(())};
        let center = self.stock_center(unit, place);
        // No application fee charged for an enterprise unable to buy its first edition.
        let kg = 25;
        let Ok(paper) = self.retail_quote_at(unit, &center, "paper", kg) else { return Ok(()) };
        let order = CharacterAction::FoundPress { organization: id.to_owned(), district: d, ideology, underground, paper_milli: kg };
        let Ok(quote) = self.quote_character_action(editor, &order) else { return Ok(()) };
        if self.ledger.default_account(editor).is_none_or(|a| a.available < quote.fee.saturating_add(paper.amount_centimes)) {
            return Ok(());
        }
        let editor = editor.to_owned();
        self.start_character_action(&editor, order)?;
        Ok(())
    }

    /// Only the catchments with paid issues or residual public debate require review.
    /// No daily census scan when there is no newspaper to deliver.
    fn close_local_press(&mut self, minute: i64) {
        use crate::{formal_macro::MarketScope, org_core::public_opinion::HEADLINES};
        use std::collections::{BTreeMap, BTreeSet};
        let day = minute / super::MINUTES_PER_DAY;
        let slot = day.rem_euclid(28) as usize;
        let due: BTreeSet<_> = self.telegraph.press.iter()
            .filter(|(d, p)| d.index() % 28 == slot && p.last_day != Some(day))
            .map(|(d, _)| *d).collect();
        if due.is_empty() { return; }
        let mut reach = BTreeMap::<AdminId,(u64,u64)>::new();
        let Some(book) = self.administrative_market_book() else { return; };
        // Apportion literacy once across the selected districts, not once per press or bill.
        for (pool, center) in &book.pool_markets {
            if book.fixed_residence_district(pool).is_some_and(|d| !due.contains(&d)) { continue; }
            let Some(n) = self.population.resident_pool(pool) else { continue; };
            let [illiterate,literate] = self.population.observed_literacy(pool);
            let total = (u128::from(illiterate) + u128::from(literate)).max(1);
            for (d, count) in book.district_resident_portions(pool, center, n, self.population.named_in_pool(pool)) {
                if due.contains(&d) {
                    let row = reach.entry(d).or_default();
                    row.0 = row.0.saturating_add(count);
                    row.1 = row.1.saturating_add((u128::from(count)*u128::from(literate)/total) as u64);
                }
            }
        }
        let locked_out = self.dynamic_crises.industry_effects(day);
        for d in due {
            let Some((government, center)) = self.administrative_state.get(d)
                .and_then(|a| a.controlling_government_org_id.clone().zip(self.administrative_market_book()?.districts.get(&d).map(|s| s.0.clone())))
                else { self.telegraph.press.remove(&d); continue; };
            let press = &self.telegraph.press[&d];
            let printed = press.has_press();
            let last_day = press.last_day.unwrap_or(day.saturating_sub(28));
            let defeated = self.telegraph.last_refused_bill.get(&government).is_some_and(|&v| v > last_day && v <= day);
            let deaths = self.war_exhaustion(&government).map_or(0, |w| w.deaths);
            let losses = press.government.as_deref() == Some(government.as_str()) && press.recent_lost.is_some_and(|v| deaths > v);
            let strike = locked_out.strikes(d);
            let mut dearer = false;
            let mut cheaper = false;
            let mut taxed = false;
            if printed {
                // Compare the same staple on two actual trading dates in this settlement.
                // No prices inferred from unavailable or unsold goods.
                for good in ["wheat", "rice", "rye", "maize", "potatoes"] {
                    let tape = self.macro_economy.daily_trades(MarketScope::Local(&center), good);
                    let mut closes = tape.into_iter().filter(|(at, _)| *at > last_day && *at <= day)
                        .filter_map(|(_, b)| b.map(|r| r.close));
                    if let Some((first, last)) = closes.next().zip(closes.next_back()) {
                        dearer |= last > first;
                        cheaper |= last < first;
                    }
                }
                taxed = self.macro_economy.local.get(&center).and_then(|n| self.macro_economy.markets().get(&n.unit))
                    .is_some_and(|m| self.ledger.settled_market_levy(&m.id, minute - super::MINUTES_PER_DAY + 1, minute + 1) > 0);
            }
            let (people, readers) = reach.get(&d).copied().unwrap_or_default();
            let p = self.telegraph.press.get_mut(&d).unwrap();
            p.last_day = Some(day);
            p.government = Some(government.clone());
            p.recent_lost = Some(deaths);
            let leading = p.close(people, readers, [dearer || taxed || defeated, losses, strike || dearer, cheaper || defeated]);
            if !p.live() { self.telegraph.press.remove(&d); }
            if let Some(i) = leading {
                let subject = match i {
                    0 if defeated => "议案未行", 0 if taxed => "商税收缴", 0 => "粮价上涨",
                    1 => "军中伤亡", 2 if strike => "工场停工", 2 => "粮价上涨",
                    _ if cheaper => "粮价回落", _ => "议案未行",
                };
                self.transmit(Society, Brief, Attribution {
                    source: format!("world_major:press:{}:{day}", d.index()),
                    orgs: vec![government], districts: vec![d], ..Default::default()
                }, format!("地方报议：{subject}"), format!("本地报刊就{subject}发论，读报各界以{}之议最盛。", HEADLINES[i]), minute);
            }
        }
    }
}

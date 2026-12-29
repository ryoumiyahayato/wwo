use super::pages::{instant, treaty_name};
use super::*;
use wwo_map_lab::display_names as names;
use wwo_map_lab::formal_bootstrap::{
    events::{Effect, EventOption, Outcome},
    organization_registration::TerritorialChange,
};

// Some catalogue labels include the ledger amount in addition to the
// structured reservation. Replace only that option's explicit amount.
pub(super) fn reserve_copy(text: &str, effect: &Effect, booked: Option<i64>) -> Option<String> {
    let Effect::MarketReserve { unit, centimes, .. } = effect else { return None; };
    let token = format!("{centimes} 分");
    if !text.contains(&token) { return None; }
    let amount = wwo_map_lab::display_currency::currency(unit)
        .ledger_amount(i128::from(booked.unwrap_or(*centimes)));
    Some(text.replacen(&token, &amount, 1))
}

fn option_label(o: &EventOption, booked: Option<i64>) -> String {
    if matches!(o.effect, Effect::MarketReserve { .. }) {
        if let Some((purpose, _)) = o.label.split_once("（预留 ") {
            // The following line already contains the amount and duration.
            return purpose.to_owned();
        }
    }
    reserve_copy(&o.label, &o.effect, booked).unwrap_or_else(|| o.label.clone())
}

fn effect_label(w: &InitialWorld, e: &Effect, english: bool, booked: Option<i64>) -> String {
    match e {
        Effect::Record => "记入历史日志".into(),
        Effect::Procurement {
            organization,
            good,
            quantity_milli,
        } => {
            let buyer = names::entity_or("civic_organizations", organization,
                w.organization(organization).map_or("", |o| o.name.as_str()), english);
            let (name, _, unit) = w.macro_economy().commodity_info(good).unwrap_or(("", "", ""));
            let goods = names::entity_or("commodities", good, name, english);
            let quantity = super::commerce::quantity(*quantity_milli, unit);
            let mut label = format!("{buyer}采购并使用{goods} {quantity}");
            if let Some(paid) = booked {
                let amount = super::organization_amount(w, organization, paid);
                label.push_str(&format!("，实付 {amount}"));
            }
            label
        }
        Effect::MarketReserve {
            unit,
            centimes,
            days,
        } => format!(
            "{}市场预留 {}，为期 {} 天",
            names::entity_or("political_units", unit,
                w.sources().polities().get(unit).map_or("", |p| p.name_zh.as_str()), english),
            wwo_map_lab::display_currency::currency(unit).ledger_amount(i128::from(booked.unwrap_or(*centimes))),
            days
        ),
        Effect::Territory { change, .. } => match change {
            TerritorialChange::Transfer { regions, to, .. } => format!(
                "将 {} 个政区移交{}",
                regions.len(),
                names::entity_or("civic_organizations", to,
                    w.political_organization(to).map_or("", |o| o.identity.name.as_str()), english)
            ),
            TerritorialChange::Initialize { regions, .. } => {
                format!("登记 {} 个政区的实控政府", regions.len())
            }
            TerritorialChange::Secede {
                regions, founded, ..
            } => format!("{} 个政区独立，成立{}", regions.len(),
                names::entity_or("civic_organizations", &founded.id, &founded.name, english)),
            TerritorialChange::Merge { from, into } => format!(
                "{}并入{}",
                names::entity_or("civic_organizations", from,
                    w.political_organization(from).map_or("", |o| o.identity.name.as_str()), english),
                names::entity_or("civic_organizations", into,
                    w.political_organization(into).map_or("", |o| o.identity.name.as_str()), english)
            ),
        },
    }
}

fn lapsed_reason(reason: &str) -> &str {
    match reason {
        "historical event conditions have changed" => "事件条件已变。",
        "territorial decision already recorded" => "领土决议已有记录。",
        "event purchaser is inactive" => "采购方已停止活动。",
        "event purchaser has no spending account" => "采购方没有可用的付款账户。",
        "market has no receipts" => "市场没有可供预留的收款账户。",
        "reservation exceeds available funds" => "可用资金不足，未能预留款项。",
        "unknown event market" => "找不到对应市场。",
        other => names::safe_label(other, false, "到期时未能执行原定方案。"),
    }
}

impl Display<'_> {
    pub(super) fn events(&self, list: &mut List, w: &InitialWorld) {
        if w.historical_event_log().is_empty() {
            list.note("暂无历史事件。");
        }
        for (i, r) in w.historical_event_log().iter().enumerate().rev() {
            list.event_starts.push(list.entries.len());
            let Some(d) = w.historical_event_definition(&r.event) else {
                list.note(format!("{} · 事件名称暂无记录", instant(r.opened)));
                continue;
            };
            list.heading(names::entity_or("events", &r.event, &d.title, self.skin.english()));
            list.note(format!("{} · {}", instant(r.opened), d.region));
            match &r.outcome {
                None if w.player_event(&r.event) => list.button("待决 · 阅读并选择", Control::Reopen(i)),
                None => { list.note("当地尚未作出决定。"); list.text(&d.background); }
                Some(Outcome::Chosen { option, at, centimes }) => {
                    if let Some(o) = d.options.iter().find(|o| &o.id == option) {
                        list.text(format!("{} 决定 · {}", instant(*at), option_label(o, Some(*centimes))));
                        list.note(effect_label(w, &o.effect, self.skin.english(), Some(*centimes)));
                    } else {
                        list.note(format!("{} 已决定 · 方案名称暂无记录", instant(*at)));
                    }
                }
                Some(Outcome::Lapsed { at, reason }) => {
                    list.note(format!("{} 到期，未作决定。", instant(*at)));
                    if let Some(reason) = reason { list.note(lapsed_reason(reason)); }
                }
            }
        }
    }

    pub(super) fn event_dialog(
        &self,
        w: &InitialWorld,
        i: usize,
        m: &mut Mesh,
        t: &mut Mesh,
        hits: &mut Vec<Hit>,
    ) {
        let r = &w.historical_event_log()[i];
        let Some(d) = w.historical_event_definition(&r.event) else {
            return;
        };
        let [sw, sh] = self.size.map(|s| s as f32);
        let width = 660_f32.min(sw - 32.);
        let inner = width - 40.;
        let title = names::entity_or("events", &r.event, &d.title, self.skin.english());
        let mut blocks = vec![(title.as_str(), 1usize), (&d.background[..], 0)];
        let options: Vec<_> = d
            .options
            .iter()
            .map(|o| format!("{}  ·  {}", option_label(o, None), effect_label(w, &o.effect, self.skin.english(), None)))
            .collect();
        blocks.extend(options.iter().map(|s| (s.as_str(), 0)));
        let available = (sh - 52.).max(100.);
        let mut scale = 1.;
        let layout = |scale: f32| {
            blocks
                .iter()
                .map(|(s, f)| self.skin.wrapped_lines(s, *f, inner - 16., scale))
                .collect::<Vec<_>>()
        };
        let mut lines = layout(scale);
        let height = |lines: &Vec<Vec<String>>, scale: f32| {
            82. + lines
                .iter()
                .map(|v| v.len() as f32 * 25. * scale + 8.)
                .sum::<f32>()
        };
        while height(&lines, scale) > available && scale > 0.52 {
            scale -= 0.04;
            lines = layout(scale);
        }
        let h = height(&lines, scale);
        let kind = crate::ui::floating::Kind::Event;
        let area @ [x,y,_,_] = self.hud.floating.bounds(kind,self.size,[(sw-width)*0.5,(sh-h)*0.5,width,h]);
        hits.clear();
        hits.push(Hit { area, action: Action::Floating(kind) });
        skin1900::panel(m, [x, y, width, h]);
        skin1900::rule(m, x + 24., y + 41., width - 48.);
        self.skin.text(
            t,
            &format!("待决历史事件   ·   {}", instant(r.opened)),
            0,
            [x + 20., y + 12.],
            inner - 72.,
            palette().gold,
        );
        self.desk_button(
            m,
            t,
            hits,
            [x + width - 78., y + 10., 58., 25.],
            "稍后",
            act(Control::Later(i)),
            false,
        );
        let mut yy = y + 48.;
        for (j, rows) in lines.iter().enumerate() {
            let font = blocks[j].1;
            let block_h = rows.len() as f32 * 25. * scale + 6.;
            if j >= 2 {
                let a = [x + 17., yy, width - 34., block_h];
                self.button_face(m,a,false,true);
                hits.push(Hit {
                    area: a,
                    action: act(Control::Choose(i, j - 2)),
                });
            }
            for (k, line) in rows.iter().enumerate() {
                self.skin.paragraph(
                    t,
                    line,
                    font,
                    [
                        x + 26.,
                        yy + 2. + k as f32 * 25. * scale,
                        inner,
                        30. * scale,
                    ],
                    palette().ivory,
                    scale,
                );
            }
            yy += block_h + 2.;
        }
        if !self.hud.desk.message.is_empty() {
            self.skin.paragraph(
                t,
                &self.hud.desk.message,
                0,
                [x + 20., yy, inner, 25.],
                palette().muted,
                0.8,
            );
        }
    }

    pub(super) fn proposal_terms(&self,list:&mut List,w:&InitialWorld,map:&World,order:&DiplomaticOrder,a:&ProposalAssessment) {
        let target = names::entity_or("civic_organizations", &order.counterparty,
            w.political_organization(&order.counterparty).map_or("", |o| o.identity.name.as_str()), self.skin.english());
        let terms = match &order.decision {
            DiplomaticAction::Conclude { treaty, .. } => treaty_name(*treaty).to_string(),
            DiplomaticAction::Armistice { .. } => "停战".into(),
            DiplomaticAction::MakePeace { cede } => cede
                .first()
                .and_then(|&id| map.fixed_admin_index(id))
                .map_or("和平".into(), |i| {
                    format!("和平 · 割让{}", self.skin.division_name(&map.admin[i]))
                }),
            _ => return,
        };
        list.heading(format!("向{target}提案"));
        list.text(terms);
        for chip in &a.chips { list.note(format!("{}   {:.1}", chip.label, a.value(chip))); }
        list.text(format!("对方估值 {:.1}   /   接受门槛 {:.1}", a.total(), a.threshold));
        list.button("提交提案",Control::Submit);
        list.back(Control::Dismiss);
    }
}

impl Desk {
    /// Resolve both seats once at the real proposal entry, using the current officeholders.
    pub(crate) fn begin_meeting(
        &mut self,
        w: &InitialWorld,
        map: &World,
        skin: &super::super::Skin,
        order: DiplomaticOrder,
        mut assessment: ProposalAssessment,
        reduced: bool,
    ) -> std::io::Result<()> {
        use wwo_map_lab::{
            formal_bootstrap::organization_registration::OrganizationRole,
            negotiation_balance::meeting::{Meeting, Participant},
        };
        let likeness = |id: &str, profile: &wwo_character_core::PersonView| {
            if profile.id != id { return None; }
            super::super::mirror_avatar::Likeness::read(profile, w.population().sex_for_person(id)?,
                super::super::mirror_avatar::costume(w, id))
        };
        let seat = |party: &str, player: bool| {
            let member = if player {
                w.organization_members(party)
                    .into_iter()
                    .find(|m| m.person == w.player().id && m.role == OrganizationRole::Officeholder)
            } else {
                w.negotiating_officer(party)
            };
            let government = w.political_organization(party);
            let role = member.as_ref().map_or("代表", |m| m.title);
            let (name, portrait) = if player {
                let profile = w.character_for_player();
                let portrait = likeness(&w.player().id, &profile);
                (profile.name, portrait)
            } else if let Some(m) = member {
                let profile = w.person_profile(m.person).ok();
                let name = names::entity_or("people", m.person,
                    profile.as_ref().map_or("", |p| p.name.as_str()), skin.english());
                (name, profile.as_ref().and_then(|p| likeness(m.person, p)))
            } else {
                ("代表未具名".into(), None)
            };
            (Participant {
                name,
                office: role.into(),
                polity: names::entity_or("civic_organizations", party,
                    government.map_or("", |g| g.identity.name.as_str()), skin.english()),
            }, portrait)
        };
        let subject = match &order.decision {
            DiplomaticAction::Conclude { treaty, .. } => treaty_name(*treaty).to_string(),
            DiplomaticAction::Armistice { .. } => "停战协议".into(),
            DiplomaticAction::MakePeace { cede } => cede
                .first()
                .and_then(|id| map.fixed_admin_index(*id))
                .map_or_else(
                    || "和平协议".into(),
                    |i| format!("割地议和 · {}", skin.division_name(&map.admin[i])),
                ),
            _ => return Err(std::io::Error::other("该决定不属于双边谈判")),
        };
        let mut chips: [wwo_map_lab::negotiation_balance::Chip; 4] = assessment
            .chips
            .iter()
            .map(|c| wwo_map_lab::negotiation_balance::Chip {
                weight: assessment.value(c),
                ..c.clone()
            })
            .collect::<Vec<_>>()
            .try_into()
            .map_err(|_| std::io::Error::other("交涉条件不完整"))?;
        if let DiplomaticAction::MakePeace { cede } = &order.decision {
            if !cede.is_empty() {
                let names = cede.iter().map(|id| map.fixed_admin_index(*id)
                    .map_or_else(|| "未载明政区".to_owned(), |i| skin.division_name(&map.admin[i]).to_string()))
                    .collect::<Vec<_>>().join("、");
                chips[wwo_map_lab::negotiation_balance::ChipKind::Material.index()].label = format!("割让{names}");
            }
        }
        let (left, left_portrait) = seat(&order.issuer, true);
        let (right, right_portrait) = seat(&order.counterparty, false);
        assessment.meeting = Some(Box::new(Meeting::new(
            chips,
            assessment.threshold,
            [left, right],
            subject,
            reduced,
        )));
        self.meeting_portraits = [left_portrait, right_portrait];
        self.proposal = Some((order, assessment));
        self.message.clear();
        Ok(())
    }
}

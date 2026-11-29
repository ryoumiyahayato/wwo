use super::*;
use wwo_map_lab::formal_bootstrap::{
    organization_diplomacy::Conflict,
    tech::{Category, Modifier},
};

const CATEGORIES: [(Category, &str); 4] = [
    (Category::Industry, "工业"),
    (Category::AgriculturePopulation, "农业与人口"),
    (Category::Transport, "交通"),
    (Category::Military, "军事"),
];
const BONUSES: [(Modifier, &str); 10] = [
    (Modifier::ProductionEfficiency, "生产效率"),
    (Modifier::IndustrialCapacity, "工业产能"),
    (Modifier::TransportCapacity, "运力"),
    (Modifier::CropYield, "作物产量"),
    (Modifier::CensusEfficiency, "普查效率"),
    (Modifier::PopulationHealth, "人口健康"),
    (Modifier::MilitaryCommunications, "军事通信"),
    (Modifier::MilitaryObservation, "军事观察"),
    (Modifier::MilitaryMedicalSupport, "战地医疗"),
    (Modifier::MilitaryProtection, "防护"),
];

pub(super) fn instant(minute: i64) -> String {
    let mut clock = wwo_map_lab::formal_clock::GameClock::default();
    if clock.advance_minutes(minute).is_err() {
        return minute.to_string();
    }
    let d = clock.current_date();
    format!(
        "{}-{:02}-{:02} {:02}:{:02}",
        d.year, d.month, d.day, d.hour, d.minute
    )
}

pub(super) fn treaty_name(t: TreatyKind) -> &'static str {
    match t {
        TreatyKind::Alliance => "同盟",
        TreatyKind::TradeAgreement => "贸易协定",
        TreatyKind::NonAggression => "互不侵犯",
        TreatyKind::Embargo => "禁运",
        TreatyKind::Blockade => "封锁",
    }
}

impl Display<'_> {
    pub(super) fn district(&self, list: &mut List, map: &World, world: &InitialWorld, i: usize) {
        let Some(region) = map.admin.get(i) else {
            return;
        };
        list.heading(self.skin.division_name(region));
        if let Some(c) = region.coverage {
            list.note(c.label().0);
        }
        let Some(id) = region.admin_id else {
            list.note("此区域没有正式二级政区编号");
            return;
        };
        let Some(state) = world.administration().get(id) else {
            list.note("尚无正式政区记录");
            return;
        };
        let gov = state.controlling_government_org_id.as_deref();
        list.text(format!(
            "实控政府   {}",
            gov.and_then(|g| world.political_organization(g))
                .map_or("未登记", |g| &g.identity.name)
        ));
        let fighting = gov
            .and_then(|g| world.active_opponent(g))
            .and_then(|g| world.political_organization(g));
        list.text(format!(
            "交战状态   {}",
            if state.contested {
                "本区争夺中".into()
            } else {
                fighting.map_or("暂无交战记录".into(), |g| {
                    format!("与{}交战", g.identity.name)
                })
            }
        ));
        if !crate::ui::can_read_object(map, Some(world), crate::ui::Object::Administration(i)) {
            list.note("当前人物无法阅读该地书面记录");
            return;
        }
        list.text(
            world
                .population()
                .population_total(&region.id)
                .map_or("政区人口   暂无独立统计".into(), |p| {
                    format!("政区人口   {p}")
                }),
        );
        if let Some(p) = world.administrative_market_population(id) {
            list.text(format!("市场服务人口   {}", p.residents));
        }
        list.heading("中心市场与报价");
        if let Some(s) = &state.market_scope {
            list.text(s.center_place.as_deref().map_or_else(
                || s.domestic_market_id.clone(),
                |p| world.place_name(p).into(),
            ));
        } else {
            list.note("尚无中心市场归属");
        }
        let mut count = 0;
        for good in [
            "grain", "coal", "steel", "cotton", "bread", "iron_ore", "timber",
        ] {
            if let Some(q) = world.administrative_market_quote(id, good) {
                let name = world
                    .macro_economy()
                    .commodity_info(good)
                    .map_or(good, |v| v.0);
                list.text(format!("{name}   {} 生丁/{}", q.unit_centimes, q.unit));
                list.note(format!("有效至 {}", instant(q.valid_until_minute)));
                count += 1;
                if count == 3 {
                    break;
                }
            }
        }
        if count == 0 {
            list.note("当前没有有效的主要商品报价");
        }
        if self.mode == Mode::Military {
            list.link(if self.hud.military_grid {"关闭军事格网"} else {"显示军事格网"}, Command::MilitaryGrid);
            if let Some(report) = self.saved_battle_feedback {list.note(report);}
            if !self.feedback.is_empty() {list.note(self.feedback);}
        }
        list.heading("城市地块");
        let mut n = 0;
        for (kind, p) in world
            .construction_records()
            .filter(|r| r.phase().holds_parcel())
            .map(|r| ("工业", &r.project.parcel))
            .chain(
                world
                    .military_reserve_uses()
                    .filter(|(_, r)| r.released.is_none())
                    .map(|(_, r)| ("军事", &r.parcel)),
            )
        {
            if world.parcel_district(p) != Some(id) {
                continue;
            }
            n += 1;
            let place = format!("place:{}", p.city_id.trim_start_matches("place:"));
            let name = world.place_name(&place);
            list.text(format!(
                "{name} · {kind} ({}, {}) · {}",
                p.parcel_id[0],
                p.parcel_id[1],
                if world.city_parcel_is_damaged(p) {
                    "受损"
                } else {
                    "使用中"
                }
            ));
        }
        if n == 0 {
            list.note("本区无已登记占用的工业或军事地块");
        }
        let mut damaged = BTreeSet::new();
        for event in world
            .land_battle_history()
            .iter()
            .chain(world.land_battle_record())
            .flat_map(|b| b.parcel_events())
        {
            let p = &event.parcel;
            if world.parcel_district(p) == Some(id) && world.city_parcel_is_damaged(p) {
                damaged.insert((&p.city_id, p.parcel_id));
            }
        }
        if !damaged.is_empty() {
            list.heading("未修复战损");
        }
        for (city, parcel) in damaged {
            list.text(format!("{city} · ({}, {})", parcel[0], parcel[1]));
        }
    }

    pub(super) fn economy(&self, list: &mut List, w: &InitialWorld) {
        let gov = owner(w);
        list.heading(&w.sources().polities()[w.opening_source()].name_zh);
        if let Some(a) = w.ledger().default_account(&gov) {
            list.text(format!("国库可用余额   {} 生丁", a.available));
        }
        if let Some(r) = w.tax_rates(&gov) {
            list.text(format!(
                "国内税率   {:.2}%   ·   进口税率   {:.2}%",
                f64::from(r.domestic_bp) / 100.,
                f64::from(r.import_bp) / 100.
            ));
        }
        let unit = if w.governs() {
            w.domestic_market()
        } else {
            w.player_current_place().and_then(|p| w.market_unit_at(p))
        };
        let Some(m) = unit.and_then(|id| w.macro_economy().markets().get(id)) else {
            list.note("没有正式国内市场账户");
            return;
        };
        list.text(format!("贸易差额   {:+} 生丁", m.trade_balance_centimes));
        list.text(format!("关税收入   {} 生丁", m.tariff_revenue_centimes));
        list.heading("国内市场报价");
        for (id, c) in &m.commodities {
            if let Some((name, _, unit)) = w.macro_economy().commodity_info(id) {
                list.text(format!("{name}   {} 生丁/{unit}", c.price_centimes));
            }
        }
    }

    pub(super) fn research(&self, list: &mut List, w: &InitialWorld) {
        let gov = owner(w);
        if let Some(p) = w.research_progress(&gov) {
            list.heading(format!("在研   {}", w.technologies()[p.technology].name));
            list.0.push(Entry::Progress(
                format!("{} / {} 天", p.elapsed_days, p.required_days),
                p.elapsed_days as f32 / f32::from(p.required_days),
            ));
            list.button("取消研究并放弃未完成进度", Control::CancelResearch);
        } else {
            list.note("当前研究槽空闲");
        }
        let bonuses: Vec<_> = BONUSES
            .iter()
            .filter_map(|&(modifier, label)| {
                let bp = w.technology_modifier_basis_points(&gov, modifier)?;
                (bp > 0).then(|| format!("{label} +{:.2}%", bp as f64 / 100.))
            })
            .collect();
        list.text(format!(
            "累计加成   {}",
            if bonuses.is_empty() {
                "暂无".into()
            } else {
                bonuses.join("  ·  ")
            }
        ));
        for (i, (_, name)) in CATEGORIES.iter().enumerate() {
            list.button(
                format!(
                    "{} {name}",
                    if self.hud.desk.category == i {
                        "−"
                    } else {
                        "+"
                    }
                ),
                Control::Category(i),
            );
        }
        let i = self.hud.desk.category;
        {
            for (index, (id, row)) in w
                .technologies()
                .iter()
                .enumerate()
                .filter(|(_, (_, r))| r.category == CATEGORIES[i].0)
            {
                let unlocked = w.technology_unlocked(&gov, id) == Some(true);
                let active = w
                    .research_progress(&gov)
                    .is_some_and(|p| p.technology == id);
                if !active && w.research_available(&gov, id) {
                    list.button(
                        format!(
                            "{} · {} 天 · {}",
                            row.name,
                            row.research_days,
                            if w.research_progress(&gov).is_some() {
                                "切换研究"
                            } else {
                                "开始研究"
                            }
                        ),
                        Control::Research(index),
                    );
                } else {
                    list.text(format!(
                        "{}   {}",
                        row.name,
                        if unlocked {
                            "已解锁"
                        } else if active {
                            "在研"
                        } else {
                            "尚未解锁"
                        }
                    ));
                }
                let prereqs: Vec<_> = row
                    .prerequisites
                    .iter()
                    .filter_map(|id| w.technologies().get(id))
                    .map(|r| r.name.as_str())
                    .collect();
                list.note(format!(
                    "{} 年 · 前置 {}",
                    row.available_from,
                    if prereqs.is_empty() {
                        "无".into()
                    } else {
                        prereqs.join("、")
                    }
                ));
            }
        }
    }

    pub(super) fn diplomacy(&self, list: &mut List, map: &World, w: &InitialWorld) {
        let desk = &self.hud.desk;
        let issuer = owner(w);
        let Some(i) = desk.partner else {
            list.heading("选择交涉政府");
            for (i, p) in map.polities.iter().enumerate() {
                let target = format!("organization:gov_{}", p.id);
                let Some(pair) = w.bilateral_relation(&issuer, &target) else {
                    continue;
                };
                list.button(
                    format!(
                        "{}    {:+}{}",
                        self.skin.country_name(p),
                        pair.score,
                        if pair.conflict == Conflict::War {
                            "  ·  交战"
                        } else {
                            ""
                        }
                    ),
                    Control::Partner(i),
                );
            }
            return;
        };
        let p = &map.polities[i];
        let target = format!("organization:gov_{}", p.id);
        list.button("选择其他政府", Control::Partners);
        let Some(pair) = w.bilateral_relation(&issuer, &target) else {
            list.note("当前没有有效双边关系");
            return;
        };
        list.heading(self.skin.country_name(p));
        list.text(format!(
            "双边关系   {:+}   ·   {}",
            pair.score,
            match pair.conflict {
                Conflict::Peace => "和平",
                Conflict::War => "交战",
                Conflict::Armistice { .. } => "停战",
            }
        ));
        if let Some(id) = &pair.suzerain {
            if let Some(g) = w.political_organization(id) {
                list.text(format!("宗主   {}", g.identity.name));
            }
        }
        for t in &pair.treaties {
            let origin = t
                .issuer
                .as_ref()
                .and_then(|s| w.political_organization(s))
                .map(|g| format!(" · {}发起", g.identity.name))
                .unwrap_or_default();
            list.text(format!(
                "{}{} · {}",
                treaty_name(t.kind),
                origin,
                t.until_day.map_or("长期".into(), |d| format!(
                    "至 {}",
                    instant(i64::from(d) * 1440)
                ))
            ));
        }
        if pair.treaties.is_empty() {
            list.note("暂无生效条约");
        }
        if desk.select_cession {
            list.heading("选择本国实控的割让政区");
            for r in &map.admin {
                if let Some(id) = r.admin_id.filter(|&id| {
                    w.administration()
                        .get(id)
                        .and_then(|r| r.controlling_government_org_id.as_deref())
                        == Some(&issuer)
                }) {
                    list.button(self.skin.division_name(r), Control::Cede(id));
                }
            }
            return;
        }
        list.heading("外交行动");
        if pair.conflict == Conflict::Peace {
            if !pair
                .treaties
                .iter()
                .any(|t| matches!(t.kind, TreatyKind::Alliance | TreatyKind::NonAggression))
            {
                list.button("宣战", Control::War);
            }
            for (label, term, treaty) in [
                ("提议贸易协定", Terms::Trade, TreatyKind::TradeAgreement),
                (
                    "提议互不侵犯",
                    Terms::NonAggression,
                    TreatyKind::NonAggression,
                ),
                ("提议同盟", Terms::Alliance, TreatyKind::Alliance),
            ] {
                if !pair.treaties.iter().any(|t| t.kind == treaty) {
                    list.button(label, Control::Propose(term));
                }
            }
        } else {
            if pair.conflict == Conflict::War {
                list.button("提议停战", Control::Propose(Terms::Armistice));
            }
            list.button("提议和平", Control::Propose(Terms::Peace(None)));
            list.button("提议割地议和", Control::CessionList);
        }
        list.button(
            if w.trade_restrictions(&issuer, &target)
                .is_some_and(|r| r.blockade)
            {
                "解除我方封锁"
            } else {
                "实施封锁"
            },
            Control::Blockade,
        );
    }

    pub(super) fn people(&self, list: &mut List, w: &InitialWorld) {
        let s = self.session.unwrap();
        let Some(c) = &s.character else {
            list.heading("政府档案");
            list.text("该国尚无可登记的开局居民。");
            let gov = &w.sources().polities()[w.opening_source()];
            if let Some(capital) = &gov.capital {
                list.text(format!("首都   {}", capital.name));
            }
            for org in w.organizations().filter(|o| o.kind == wwo_map_lab::formal_bootstrap::organization_registration::OrganizationKind::Government
                && w.sources().place_polity(&o.place).is_some_and(|p|p.id==w.opening_source())) {
                list.heading(&org.name);
                for member in w.organization_members(&org.id) {
                    if let Ok(profile) = w.person_profile(member.person) {list.text(format!("{}   {}", member.title, profile.name));}
                }
            }
            list.note(if w.domestic_market().is_some() {
                "已有正式国内市场"
            } else {
                "尚无正式国内市场账户"
            });
            return;
        };
        let tab = self.hud.desk.people_tab;
        for (label, section) in [
            ("人物履历", PeopleTab::Profile),
            ("组织与任职", PeopleTab::Organizations),
            ("赴任与出勤", PeopleTab::Attendance),
            ("个人财政", PeopleTab::Finance),
            ("持有财产", PeopleTab::Property),
        ] {
            if tab != section {
                list.button(label, Control::People(section));
            }
        }
        match tab {
            PeopleTab::Profile => {
                list.heading(format!(
                    "{}   ·   {} 岁",
                    c.profile.name, c.profile.age_years
                ));
                if let Some(place) = &c.location {
                    list.text(place);
                }
                list.text(&c.profile.health_status);
                for position in c.profile.social.positions.iter().flatten() {
                    list.text(position);
                }
                if c.profile
                    .social
                    .positions
                    .as_ref()
                    .is_none_or(Vec::is_empty)
                {
                    list.note("没有登记的任职或头衔");
                }
                for past in &c.profile.history {
                    list.note(past);
                }
                if let Some(a) = &s.activities {
                    use wwo_map_lab::formal_bootstrap::PersonalActivity::*;
                    for (kind, label, enabled) in [
                        (Lesson, "去识字课堂", a.lesson),
                        (Rest, "休息", a.rest),
                        (ReadNotice, "阅读告示", a.read_notice),
                    ] {
                        if enabled {
                            list.link(label, Command::PersonalActivity(kind));
                        }
                    }
                    if let Some(oral) = &a.oral_work {
                        if a.oral_work_action(oral.revision).is_some() {
                            list.link(&oral.employer, Command::OralWorkAction(oral.revision));
                        }
                        if matches!(
                            oral.state,
                            super::super::OralWorkState::Offer {
                                confirming: true,
                                ..
                            }
                        ) {
                            list.link("确认接受工作", Command::WorkConfirm(true));
                            list.link("取消", Command::WorkConfirm(false));
                        }
                    }
                    if let Some(referral) = &c.oral_referral {
                        list.link(&referral.label, Command::OralReferral);
                    }
                }
            }
            PeopleTab::Organizations => {
                let Some(v) = &s.relations else {
                    list.button("打开组织名册", Control::People(PeopleTab::Organizations));
                    return;
                };
                if !v.work_feedback.is_empty() {
                    list.note(&v.work_feedback);
                }
                if let Some(confirmation) = &v.confirmation {
                    list.heading(&confirmation.title);
                    list.text(&confirmation.body);
                    list.link("确认", Command::WorkConfirm(true));
                    list.link("取消", Command::WorkConfirm(false));
                    return;
                }
                if v.selected.is_empty() {
                    for (id, label, enabled) in [
                        ("relations", "我的组织", true),
                        ("local", "当地组织", v.has_local),
                        ("work", "工作与经营", v.has_work),
                    ] {
                        if enabled && id != v.drawer {
                            list.link(label, Command::RelationDrawer(id));
                        }
                    }
                    if v.drawer != "work" {
                        for (i, row) in v.rows.iter().enumerate() {
                            list.link(
                                format!("{}   {}", row.label, row.role),
                                Command::Relation(Some(i)),
                            );
                        }
                        if v.rows.is_empty() {
                            list.note("没有可查阅的组织记录");
                        }
                    }
                } else {
                    list.link("返回组织名册", Command::Relation(None));
                    if let Some(row) = v.rows.iter().find(|row| row.id == v.selected) {
                        list.heading(&row.label);
                        for line in [&row.kind, &row.role, &row.place, &row.basis] {
                            if !line.is_empty() {list.text(line);}
                        }
                    }
                }
                for (i, row) in v.work.iter().enumerate() {
                    list.heading(&row.label);
                    for line in &row.details {
                        list.note(line);
                    }
                    for (j, action) in row.actions.iter().enumerate() {
                        if action.enabled {
                            list.link(&action.label, Command::WorkAction(i, j, v.work_revision));
                        } else {
                            list.note(&action.label);
                        }
                    }
                }
            }
            PeopleTab::Attendance => {
                if let Some((job, booked, _)) = w.employment() {
                    list.text(format!(
                        "工作地   {} · {}",
                        w.place_name(&job.place),
                        if booked {
                            "已登记出勤"
                        } else {
                            "待出勤"
                        }
                    ));
                } else {
                    list.note("当前没有劳动合同");
                }
                list.link("岗位、合同与出勤登记", Command::RelationDrawer("work"));
                if let Some(v) = &s.transport {
                    for line in &v.passenger_lines {
                        list.note(line);
                    }
                    if !v.passenger_notice.is_empty() {
                        list.note(&v.passenger_notice);
                    }
                    if v.can_plan_work_trip && !v.travel_confirm {
                        list.link("查询赴任路线", Command::Transport("work_trip", 0));
                    }
                    if v.travel_confirm && v.report_for_work {
                        list.link(
                            "购票赴任并登记每日出勤",
                            Command::Transport("report_for_work", 0),
                        );
                    }
                    if v.can_commute {
                        list.link("设置或停止每日通勤", Command::Transport("commute", 0));
                    }
                }
                list.link(
                    "查找其他旅行目的地",
                    Command::Page(super::super::Page::Travel),
                );
            }
            PeopleTab::Finance => {
                list.heading(&s.finance.summary);
                for r in &s.finance.rows {
                    list.text(format!("{}   {}", r.description, r.amount));
                }
                if s.finance.page > 0 {
                    list.link("较新收支", Command::FinancePage(s.finance.page - 1));
                }
                if s.finance.more {
                    list.link("较早收支", Command::FinancePage(s.finance.page + 1));
                }
            }
            PeopleTab::Property => {
                for (i, row) in s.property.iter().enumerate() {
                    list.text(row.summary());
                    if row.consume_quantity.is_some() {
                        list.link("消费此项商品", Command::Consume(i));
                    }
                }
                if s.property.is_empty() {
                    list.note("暂无持有商品");
                }
                if !s.property_feedback.is_empty() {
                    list.note(&s.property_feedback);
                }
                list.link("进入商品市场", Command::Market("open", 0));
            }
        }
    }
}

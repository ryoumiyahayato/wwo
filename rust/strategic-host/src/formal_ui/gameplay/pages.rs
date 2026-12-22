use super::*;
use wwo_map_lab::display_names as names;
use wwo_map_lab::formal_bootstrap::{
    organization_diplomacy::Conflict,
    tech::{Category, MethodStatus},
};

const CATEGORIES: [(Category, &str); 4] = [
    (Category::Industry, "工业"),
    (Category::AgriculturePopulation, "农业与人口"),
    (Category::Transport, "交通"),
    (Category::Military, "军事"),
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
        TreatyKind::Blockade => "历史封锁约定",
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
            list.note("此区域未登记二级政区编号");
            return;
        };
        let Some(state) = world.administration().get(id) else {
            list.note("暂无政区记录");
            return;
        };
        let gov = state.controlling_government_org_id.as_deref();
        list.text(format!(
            "实控政府   {}",
            gov.map(|id| names::entity_or("civic_organizations", id,
                world.political_organization(id).map_or("", |g| g.identity.name.as_str()), self.skin.english()))
                .unwrap_or_else(|| "未登记".into())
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
                    format!("与{}交战", names::entity_or("civic_organizations", &g.identity.id, &g.identity.name, self.skin.english()))
                })
            }
        ));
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
        list.heading("本区组织（查看头目与共振）");
        let mut org_ids = Vec::new();
        if let Some(g) = gov {
            org_ids.push(g.to_owned());
        }
        for org in world.organizations() {
            if world.character_location_at(&org.place).admin_id == Some(id)
                && !org_ids.iter().any(|existing| existing == &org.id)
            {
                org_ids.push(org.id.clone());
            }
            if org_ids.len() >= 5 {
                break;
            }
        }
        let mut stored_orgs = self.hud.desk.region_orgs.borrow_mut();
        *stored_orgs = org_ids.clone();
        if org_ids.is_empty() {
            list.note("本区暂无已登记组织");
        } else {
            for (idx, org_id) in org_ids.iter().enumerate() {
                let label = world.organization_display_name(org_id, self.skin.english());
                let active = self.hud.desk.selected_region_org.as_deref() == Some(org_id.as_str());
                let prefix = if active { "当前头目 · " } else { "接触头目 · " };
                list.button(format!("{prefix}{label}"), Control::ContactOrg(idx));
            }
        }
        if let Some(selected_org) = self.hud.desk.selected_region_org.as_deref() {
            if let Some(fulcrum) = world.evaluate_organization_fulcrum(selected_org) {
                let engine = world.character_engine();
                list.heading(format!(
                    "{} · {}（{}）",
                    world.organization_display_name(selected_org, self.skin.english()),
                    fulcrum.leader_name,
                    fulcrum.leader_title
                ));
                let visible_labels = fulcrum
                    .visible_tags
                    .iter()
                    .map(|tag| wwo_map_lab::formal_character::traits::trait_label_zh(tag))
                    .collect::<Vec<_>>()
                    .join(" · ");
                list.note(format!("公开特质：{visible_labels}"));
                if fulcrum.exact_revealed && !fulcrum.hidden_tags_revealed.is_empty() {
                    let hidden_labels = fulcrum
                        .hidden_tags_revealed
                        .iter()
                        .map(|tag| wwo_map_lab::formal_character::traits::trait_label_zh(tag))
                        .collect::<Vec<_>>()
                        .join(" · ");
                    list.text(format!("透视隐藏：{hidden_labels}"));
                } else if fulcrum.hidden_count > 0 {
                    list.note(format!("另有 {} 项隐藏特质（需「透视底牌」或 3 项共振）", fulcrum.hidden_count));
                }
                let shared = if fulcrum.resonance.shared_tags.is_empty() {
                    "无".to_owned()
                } else {
                    fulcrum
                        .resonance
                        .shared_tags
                        .iter()
                        .map(|tag| wwo_map_lab::formal_character::traits::trait_label_zh(tag))
                        .collect::<Vec<_>>()
                        .join("、")
                };
                list.text(format!(
                    "共同标签：{shared} · 当前门槛 {}% · 动员 +{}%",
                    fulcrum.effective_threshold_pct, fulcrum.resonance.mobilization_bonus_pct
                ));
                if !fulcrum.brokered_with.is_empty() {
                    let partners = fulcrum
                        .brokered_with
                        .iter()
                        .map(|o| world.organization_display_name(o, self.skin.english()))
                        .collect::<Vec<_>>()
                        .join("、");
                    list.note(format!("已撮合合作：{partners}"));
                }
                // 4-dim preference bars (exact numbers when revealed, rough tier otherwise)
                let dims = [
                    ("物质", fulcrum.preference.material),
                    ("权力", fulcrum.preference.power),
                    ("理念", fulcrum.preference.ideology),
                    ("把柄", fulcrum.preference.leverage),
                ];
                for (label, value) in dims {
                    let frac = wwo_map_lab::formal_character::rough_bar_fraction(value, fulcrum.exact_revealed);
                    let caption = if fulcrum.exact_revealed {
                        format!("偏好 · {label} {value}")
                    } else {
                        format!("偏好 · {label} {}", wwo_map_lab::formal_character::rough_tier_zh(value))
                    };
                    list.entries.push(Entry::Progress(caption, frac));
                }
                list.note(format!(
                    "当前动员 {:.1}% · 摩擦 {:.1}%",
                    f32::from(fulcrum.mobilization_bp) / 100.,
                    f32::from(fulcrum.friction_bp) / 100.
                ));
                list.button("找支点 · 评估底牌", Control::RegionRefreshFulcrum);
                let amp_label = if engine.golden_finger == Some(wwo_map_lab::formal_character::GoldenFinger::AmplifyMobilization) {
                    if fulcrum.cooldown_remaining_days > 0 {
                        format!("当放大器 · 放大动员（强推冷却 {} 天）", fulcrum.cooldown_remaining_days)
                    } else {
                        "当放大器 · 放大动员（强推就绪）".into()
                    }
                } else {
                    "当放大器 · 放大动员".into()
                };
                let red_label = if engine.golden_finger == Some(wwo_map_lab::formal_character::GoldenFinger::DampenCrisis) {
                    if fulcrum.cooldown_remaining_days > 0 {
                        format!("当缩小器 · 压制震荡（强压冷却 {} 天）", fulcrum.cooldown_remaining_days)
                    } else {
                        "当缩小器 · 压制震荡（强压就绪）".into()
                    }
                } else {
                    "当缩小器 · 压制震荡".into()
                };
                list.button(amp_label, Control::RegionLeverAmplify);
                list.button(red_label, Control::RegionLeverReduce);
                list.button(
                    format!("物质撬动 · 实账 {}{}", world.local_currency().amount(40),
                        if fulcrum.cash_bribed { "（已投）" } else { "" }),
                    Control::RegionLeverCash,
                );
                if engine.starter_referral_uses > 0 {
                    list.button(format!("递交介绍信（余 {} 次）", engine.starter_referral_uses), Control::RegionLeverReferral);
                }
                if engine.starter == Some(wwo_map_lab::formal_character::StarterItem::Leverage) && !engine.starter_leverage_used {
                    list.button("亮出把柄 · 高风险强撬", Control::RegionLeverLeverage);
                }
                if engine.golden_finger == Some(wwo_map_lab::formal_character::GoldenFinger::CrossOrgBroker) {
                    let label = if fulcrum.is_bridge_source {
                        "跨组织撮合 · 取消起点".into()
                    } else if engine.bridge_source_org.is_some() {
                        "跨组织撮合 · 与起点达成合作".into()
                    } else if fulcrum.cooldown_remaining_days > 0 {
                        format!("跨组织撮合（冷却 {} 天）", fulcrum.cooldown_remaining_days)
                    } else {
                        "跨组织撮合 · 设为起点".into()
                    };
                    list.button(label, Control::RegionLeverBroker);
                }
                let c = &engine.counters;
                list.note(format!(
                    "成长计数：研判 {} · 放大 {} · 压制 {} · 负伤 {} · 违约 {}",
                    c.fulcrum_inspections, c.amplify_uses, c.reduce_uses, c.wounds, c.defaults
                ));
                for notice in engine.notices.iter().rev().take(2) {
                    list.note(format!("第 {} 日 · {}", notice.day, world.character_notice_text(notice)));
                }
            }
        }
        list.heading("中心市场与报价");
        if let Some(s) = &state.market_scope {
            list.text(s.center_place.as_deref().map_or_else(
                || names::name(&s.domestic_market_id, self.skin.english()),
                |p| world.place_name(p).into(),
            ));
        } else {
            list.note("尚无中心市场归属");
        }
        let mut count = 0;
        for good in [
            "wheat", "coal", "steel", "raw_cotton", "bread", "iron_ore", "timber",
        ] {
            let report = world.administrative_market_report(id, good)
                .map(|(source, q)| (source, q.unit_centimes, q.observed_minute, "采集于"))
                .or_else(|| world.district_reference_price(id, good)
                    .map(|(source, price, minute)| (source, price, minute, "当地发布于")));
            if let Some((source, price, minute, published)) = report {
                let unit = world.macro_economy().commodity_info(good).map_or("", |v| v.2);
                let name = names::entity_or("commodities", good,
                    world.macro_economy().commodity_info(good).map_or("", |v| v.0), self.skin.english());
                list.text(format!("{name}   {}/{unit}", world.district_currency(id).amount(price)));
                let publication = source.strip_prefix("market:center:")
                    .filter(|_| state.market_id.as_deref() != Some(source))
                    .map(|p| format!("{}参考价 · ", world.place_display_name(p, self.skin.english())))
                    .unwrap_or_default();
                list.note(format!("{publication}{published} {}", instant(minute)));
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
            list.text(format!("{} · ({}, {})", names::place(city, self.skin.english()), parcel[0], parcel[1]));
        }
    }

    pub(super) fn economy(&self, list: &mut List, w: &InitialWorld) {
        let gov = owner(w);
        list.heading(names::entity_or("political_units", w.opening_source(),
            &w.sources().polities()[w.opening_source()].name_zh, self.skin.english()));
        if let Some(a) = w.ledger().default_account(&gov) {
            list.text(format!("国库可用余额   {}", w.organization_currency(&gov).amount(a.available)));
        }
        if let Some(r) = w.tax_rates(&gov) {
            list.text(format!(
                "国内税率   {:.2}%   ·   进口税率   {:.2}%",
                f64::from(r.domestic_bp) / 100.,
                f64::from(r.import_bp) / 100.
            ));
        }
        let unit = if w.appointed_government().is_some() {
            w.domestic_market()
        } else {
            w.player_current_place().and_then(|p| w.market_unit_at(p))
        };
        let Some((market_unit, m)) = unit.and_then(|id| w.macro_economy().markets().get_key_value(id)) else {
            list.note("没有国内市场账户");
            return;
        };
        let money = wwo_map_lab::display_currency::currency(market_unit);
        list.text(format!("贸易差额   {}", money.signed(m.trade_balance_centimes)));
        list.text(format!("关税收入   {}", money.amount(m.tariff_revenue_centimes)));
        list.heading("国内市场报价");
        for id in m.commodities.keys() {
            let Some(q) = w.player_market_quote(market_unit, id) else { continue; };
            if let Some((name, _, unit)) = w.macro_economy().commodity_info(id) {
                list.text(format!("{}   {}/{unit}", names::entity_or("commodities", id, name, self.skin.english()), money.amount(q.unit_centimes)));
            }
        }
    }

    pub(super) fn research(&self, list: &mut List, w: &InitialWorld) {
        let desk = &self.hud.desk;
        let mut orders = desk.research_orders.borrow_mut();
        orders.clear();
        for (i, (_, name)) in CATEGORIES.iter().enumerate() {
            list.entries.push(Entry::Category((*name).into(), i));
        }
        let (category, field) = CATEGORIES[desk.category];
        let records = w.player_technology(category);
        if records.is_empty() {
            list.note("当前没有你能管理的研发机构或企业。");
        }
        for record in records {
            list.heading(w.organization_display_name(record.owner, self.skin.english()));
            if let Some((p, tech)) = record.active {
                let name = names::entity_or("technologies", p.technology, &tech.name, self.skin.english());
                list.text(format!("在研 · {name}"));
                list.entries.push(Entry::Progress(
                    format!("{} / {} 天", p.elapsed_days, p.required_days),
                    p.elapsed_days as f32 / f32::from(p.required_days),
                ));
            }
            if let Some(order) = record.order {
                let label = if order.days == 0 {
                    "取消研究并放弃未完成进度".to_string()
                } else {
                    format!("委托{field}研究 · {} 天 · {}", order.days, w.organization_currency(record.owner).amount(i64::from(order.days)))
                };
                list.button(label, Control::Research(orders.len()));
                orders.push(order);
            }
            if record.known.is_empty() && record.methods.is_empty() {
                list.note("本领域暂无已掌握的科技或工艺。");
            }
            for (id, tech) in record.known {
                let name = names::entity_or("technologies", id, &tech.name, self.skin.english());
                list.text(format!("已掌握 · {name}"));
            }
            for (method, status) in record.methods {
                let label = match status {
                    MethodStatus::Installed => "已安装",
                    MethodStatus::Converting => "改造中",
                    MethodStatus::Mastered => "已掌握",
                    MethodStatus::Researching => "在研",
                };
                let name = if self.skin.english() { &method.id } else { &method.name_zh };
                list.text(format!("工艺 · {label} · {name}"));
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
        list.back(if desk.select_cession {Control::Partner(i)} else {Control::Partners});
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
                list.text(format!("宗主   {}", names::entity_or("civic_organizations", &g.identity.id, &g.identity.name, self.skin.english())));
            }
        }
        for t in &pair.treaties {
            let origin = t
                .issuer
                .as_ref()
                .and_then(|s| w.political_organization(s))
                .map(|g| format!(" · {}发起", names::entity_or("civic_organizations", &g.identity.id, &g.identity.name, self.skin.english())))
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
        if w.appointed_government()!=Some(issuer.as_str()) { list.note("外交决定须由本国任职人物办理"); return; }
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
                .is_some_and(|r| r.embargo)
            {
                "解除贸易禁运"
            } else {
                "实施贸易禁运"
            },
            Control::Embargo,
        );
    }

}

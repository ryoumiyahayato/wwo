use super::*;
mod susu;
use wwo_map_lab::display_names as names;
use wwo_map_lab::formal_bootstrap::{
    organization_diplomacy::Conflict,
    tech::{Category, MethodStatus},
};

const CATEGORIES: [(Category, &str); 4] = [
    (Category::Industry, "工业"),
    (Category::AgriculturePopulation, "农业、人口与社会"),
    (Category::Transport, "交通"),
    (Category::Military, "军事"),
];

pub(crate) fn instant(minute: i64) -> String {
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
        let en = self.skin.english();
        let say = |zh, eng| self.skin.choose(zh, eng);
        // Ledger rows split the label from the value. Longer source names
        // still need the drawer's normal line wrapping and pagination.
        let span = drawer_rect(self.size)[2] - 44. - 14.;
        let stat = |label: &str, value: String| {
            if self.skin.width(&value, 0) > span {
                Entry::Text(format!("{label} · {value}"), palette().ivory)
            } else {
                Entry::LedgerRow(label.to_owned(), value, false)
            }
        };
        let missing = say("资料未覆盖", "No data");
        list.heading(self.skin.division_name(region));
        if let Some(c) = region.coverage {
            let (zh, eng) = c.label();
            list.note(say(zh, eng));
        }
        let Some(id) = region.admin_id else {
            list.note(say("此区域未登记二级政区编号", "No level 2 district ID registered"));
            return;
        };
        let Some(state) = world.administration().get(id) else {
            list.note(say("暂无政区记录", "No district record"));
            return;
        };
        if world.resource_player_district()==Some(id){
            for line in world.road_site_report(id){list.note(line);}
        }
        let gov = state.controlling_government_org_id.as_deref();
        list.entries.push(stat(
            say("实控政府", "Government in control"),
            gov.map(|id| names::entity_or("civic_organizations", id,
                world.political_organization(id).map_or("", |g| g.identity.name.as_str()), en))
                .unwrap_or_else(|| say("未登记", "Unregistered").into())
        ));
        let fighting = gov
            .and_then(|g| world.active_opponent(g))
            .and_then(|g| world.political_organization(g));
        list.entries.push(stat(
            say("交战状态", "Conflict status"),
            if state.contested {
                say("本区争夺中", "District contested").into()
            } else {
                fighting.map_or_else(|| say("暂无交战记录", "No conflict recorded").into(), |g| {
                    let other = names::entity_or("civic_organizations", &g.identity.id, &g.identity.name, en);
                    if en { format!("At war with {other}") } else { format!("与{other}交战") }
                })
            }
        ));
        list.heading(say("政区物理与人口", "District geography and population"));
        let pop = world.district_population_readout(id);
        let coverage = match pop.coverage {
            wwo_map_lab::formal_bootstrap::DistrictPopulationCoverage::DirectCensus => say("直属普查", "direct census"),
            wwo_map_lab::formal_bootstrap::DistrictPopulationCoverage::LandWeightedShare => say("土地权重分摊", "land-weighted share"),
            wwo_map_lab::formal_bootstrap::DistrictPopulationCoverage::Unmapped => missing,
        };
        let population = say("本区常住人口", "Residents");
        if let Some(residents) = pop.residents {
            let value = if en { format!("{residents} ({coverage})") } else { format!("{residents}（{coverage}）") };
            list.entries.push(stat(population, value));
            if residents > 0 {
                let share = pop.urban_residents as f64 * 100.0 / residents as f64;
                list.entries.push(stat(say("城镇人口占比", "Urban share"), format!("{share:.1}%")));
            }
        } else {
            list.entries.push(stat(population, missing.into()));
        }
        let literacy = pop.literacy_bp.map_or_else(|| missing.into(), |bp| format!("{:.1}%", f64::from(bp) / 100.0));
        list.entries.push(stat(say("识字率", "Literacy"), literacy));
        list.entries.push(stat(say("主导文化", "Leading culture"), pop.dominant_culture.unwrap_or_else(|| missing.into())));
        // The readout contains census or catalogue labels, not faith IDs.
        // Translate whole labels only and leave other source names intact.
        let faith = match pop.dominant_faith.as_deref() {
            None => missing,
            Some(label) if !en => label,
            Some("天主教") => "Catholicism",
            Some("天主教（罗马公教）") => "Roman Catholicism",
            Some("东正教（含旧礼仪派）") => "Eastern Orthodoxy (incl. Old Believers)",
            Some("新教主流（路德／圣公会／改革宗）") => "Mainline Protestantism (Lutheran, Anglican, Reformed)",
            Some("新教福音复兴与禁酒派") => "Protestant revival and temperance movements",
            Some("伊斯兰教逊尼派") => "Sunni Islam",
            Some("伊斯兰教什叶派") => "Shia Islam",
            Some("苏菲兄弟会与内陆教团") => "Sufi brotherhoods and inland orders",
            Some("犹太教") => "Judaism",
            Some("印度教") => "Hinduism",
            Some("上座部佛教") => "Theravada Buddhism",
            Some("汉传儒释道与宗祠民间信仰") => "Chinese Confucian, Buddhist, Taoist and ancestral folk beliefs",
            Some("日本神道（国家神道体系）") => "Japanese Shinto (State Shinto system)",
            Some("锡克教") => "Sikhism",
            Some("本土万物有灵与世俗反教权") => "Local animism and secular anticlericalism",
            Some(label) => label,
        };
        list.entries.push(stat(say("信仰", "Leading faith"), faith.into()));
        let ethos_title = say("群体精神", "Social ethos");
        match world.district_ethos_profile(id) {
            Some(ethos) => {
                use wwo_map_lab::formal_population::ethos::SocialTraitAxis as Axis;
                let mut balanced = true;
                for (axis, label) in [
                    (Axis::CivicOrganization, say("公共组织", "Civic organisation")),
                    (Axis::MarketConsumption, say("市场消费", "Market consumption")),
                    (Axis::CivicMobilization, say("公民动员", "Civic mobilisation")),
                    (Axis::PrecautionarySaving, say("预防储蓄", "Precautionary saving")),
                    (Axis::Mobility, say("人口流动", "Population mobility")),
                ] {
                    let delta = i32::from(ethos.axis(axis).get()) - 5_000;
                    if delta.abs() > 100 {
                        if balanced { list.heading(ethos_title); }
                        balanced = false;
                        list.entries.push(stat(label, format!("{:+.1}%", f64::from(delta) / 100.0)));
                    }
                }
                if balanced {
                    list.entries.push(stat(ethos_title, say("均衡", "Balanced").into()));
                }
            }
            None => list.entries.push(stat(ethos_title, missing.into())),
        }
        let scope = world.resource_viewer_for_player();
        let mut mineral_ops = Vec::new();
        for site in world.mineral_site_live_states(&scope).into_iter().filter(|s| s.admin_id == id) {
            use wwo_map_lab::resource_layers::contract::{MineralHaltReason, MineralSiteStatus, MineralSurveyKind};
            let good_name = names::entity_or("commodities", &site.commodity_id, &site.name, en);
            let status_label = match site.status {
                MineralSiteStatus::Active => say("开采中", "Active"),
                MineralSiteStatus::Undeveloped => say("待开发", "Undeveloped"),
                MineralSiteStatus::Depleted => say("已枯竭", "Depleted"),
                MineralSiteStatus::Halted { reason: MineralHaltReason::Contested } => say("交战停工", "Halted by conflict"),
                MineralSiteStatus::Halted { reason: MineralHaltReason::Strike } => say("罢工停工", "Halted by strike"),
                MineralSiteStatus::Halted { reason: MineralHaltReason::Unfunded } => say("资金不足停工", "Halted for lack of funds"),
            };
            let depth_label = match site.working_depth {
                0 => say("浅层", "Shallow"),
                1 => say("中浅层", "Medium-shallow"),
                _ => say("深层", "Deep"),
            };
            let unit = if matches!(site.commodity_id.as_str(), "gold" | "silver") {
                say("克", "g")
            } else {
                say("吨", "t")
            };
            list.entries.push(stat(
                &format!("{} · {good_name}", say("矿藏", "Deposit")),
                format!("{status_label} · {depth_label} · {}.{:03} {unit}",
                    site.reserve_milli / 1000, site.reserve_milli % 1000),
            ));
            if site.discovered && !site.deep_surveyed {
                let idx = mineral_ops.len();
                mineral_ops.push((id, site.commodity_id.clone(), MineralSurveyKind::Deep, false));
                list.button(format!("深层勘探 · {good_name}"), Control::DistrictMineralSurvey(idx));
            } else if site.discovered && site.reserve_milli > 0 {
                let expandable = world
                    .minerals()
                    .get(id.index() as u16, &site.commodity_id)
                    .is_some_and(|m| m.working_capacity_milli() < m.capacity_milli())
                    || matches!(site.status, MineralSiteStatus::Halted { reason: MineralHaltReason::Unfunded });
                if expandable {
                    let idx = mineral_ops.len();
                    mineral_ops.push((id, site.commodity_id.clone(), MineralSurveyKind::Deep, true));
                    list.button(format!("投资扩建矿井 · {good_name}"), Control::DistrictMineralInvest(idx));
                }
            }
        }
        *self.hud.desk.region_mineral_ops.borrow_mut() = mineral_ops;
        for slot in world.district_renewable_slots(id).into_iter().take(3) {
            use wwo_map_lab::formal_bootstrap::resource_query::HarvestPhase;
            let good_name = names::entity_or("commodities", &slot.commodity, &slot.commodity, en);
            let phase = match slot.season {
                Some(HarvestPhase::Sowing) => say("播种期", "Sowing"),
                Some(HarvestPhase::Growing) => say("生长期", "Growing"),
                Some(HarvestPhase::Harvest) => say("收获期", "Harvest"),
                Some(HarvestPhase::Dormant) => say("休眠期", "Dormant"),
                None => say("常年", "Year-round"),
            };
            list.entries.push(stat(say("农林物候", "Farm & forest cycle"), format!("{good_name} · {phase}")));
        }
        let local_entries: Vec<_> = world
            .resource_layer_entries(&scope)
            .into_iter()
            .filter(|entry| {
                use wwo_map_lab::resource_layers::contract::ResourceLayerKind as Kind;
                matches!(entry.kind, Kind::UnclearedBattlefield | Kind::PrivateHoards | Kind::LostTreasureAndWreck)
                    && world.resource_entry_district(entry) == Some(id)
            })
            .collect();
        if !local_entries.is_empty() {
            let titles: Vec<&str> = local_entries.iter().take(3).map(|e| e.hover.title.as_str()).collect();
            list.note(if en {
                format!("Authorised relics ({}) · {}", local_entries.len(), titles.join(", "))
            } else {
                format!("授权遗存（{}）：{}", local_entries.len(), titles.join("、"))
            });
        }
        list.heading(say("本区组织（查看头目与共振）", "Local groups · leaders and resonance"));
        let mut org_ids = Vec::new();
        if let Some(g) = gov.filter(|g| world.organization_directory_access(g) > 0) {
            org_ids.push(g.to_owned());
        }
        for org in world.organizations() {
            if world.character_location_at(&org.place).admin_id == Some(id)
                && !org_ids.iter().any(|existing| existing == &org.id)
                && world.organization_directory_access(&org.id) > 0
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
                let prefix = if active { "当前组织 · " } else { "查看组织 · " };
                list.button(format!("{prefix}{label}"), Control::ContactOrg(idx));
            }
        }
        if let Some(selected_org) = self.hud.desk.selected_region_org.as_deref()
            .filter(|id| org_ids.iter().any(|org| org.as_str() == *id)) {
            list.button("组织议事与资源", Control::VisitOrganization);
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
                        .map(|o| if world.organization_directory_access(o) > 0 {
                            world.organization_display_name(o, self.skin.english())
                        } else { say("未公开组织", "Undisclosed organisation").to_owned() })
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
        list.heading("所属中心市场（经济与物流）");
        if let Some(p) = world.administrative_market_population(id) {
            list.text(format!("市场辐射服务人口（非本区户籍）   {}", p.residents));
        }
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
        list.button("打开商簿与物流", Control::Open(Drawer::Commerce));
        if self.mode == Mode::Military {
            list.link(if self.hud.military_grid {"关闭军事格网"} else {"显示军事格网"}, Command::MilitaryGrid);
            if let Some(report) = self.saved_battle_feedback {list.note(report);}
            if !self.feedback.is_empty() {list.note(self.feedback);}
        }
        list.heading("城市地块");
        let mut n = 0;
        for (kind, p, place) in world.readable_district_parcels(id) {
            n += 1;
            let name = place.map_or("地点待核", |id| world.place_display_name(id, en));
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
            list.note("本区暂无可查阅的工业或军事地块登记");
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
        let en = self.skin.english();
        list.entries.push(Entry::LedgerTitle(names::entity_or("political_units", w.opening_source(),
            &w.sources().polities()[w.opening_source()].name_zh, en)));
        let summary = |label: &str, value| Entry::LedgerRow(label.to_owned(), value, false);
        if let Some(a) = w.ledger().default_account(&gov) {
            list.entries.push(summary(self.skin.choose("国库可用余额", "Available treasury balance"),
                w.organization_currency(&gov).localized(a.available, en)));
        }
        if let Some(r) = w.tax_rates(&gov) {
            list.entries.push(summary(self.skin.choose("国内税率", "Domestic tax rate"),
                format!("{:.2}%", f64::from(r.domestic_bp) / 100.)));
            list.entries.push(summary(self.skin.choose("进口税率", "Import duty rate"),
                format!("{:.2}%", f64::from(r.import_bp) / 100.)));
        }
        let unit = if w.appointed_government().is_some() {
            w.domestic_market()
        } else {
            w.player_current_place().and_then(|p| w.market_unit_at(p))
        };
        let Some((market_unit, m)) = unit.and_then(|id| w.macro_economy().markets().get_key_value(id)) else {
            list.note(self.skin.choose("没有国内市场账户", "No domestic market account"));
            return;
        };
        let money = wwo_map_lab::display_currency::currency(market_unit);
        let sign = if m.trade_balance_centimes >= 0 { "+" } else { "" };
        list.entries.push(summary(self.skin.choose("贸易差额", "Trade balance"),
            format!("{sign}{}", money.localized(m.trade_balance_centimes, en))));
        list.entries.push(summary(self.skin.choose("关税收入", "Tariff revenue"),
            money.localized(m.tariff_revenue_centimes, en)));
        susu::show(list, w, en);
        list.entries.push(Entry::LedgerTitle(self.skin.choose("国内市场报价", "Domestic market quotes").into()));
        for id in m.commodities.keys() {
            let Some(q) = w.player_market_quote(market_unit, id) else { continue; };
            if let Some((name, _, unit)) = w.macro_economy().commodity_info(id) {
                let unit = crate::market_ui::market_unit(unit, en);
                list.entries.push(Entry::LedgerRow(names::entity_or("commodities", id, name, en),
                    format!("{}/{unit}", money.localized(q.unit_centimes, en)), true));
            }
        }
    }

    pub(super) fn research(&self, list: &mut List, w: &InitialWorld) {
        let desk = &self.hud.desk;
        let mut orders = desk.research_orders.borrow_mut();
        orders.clear();
        let (category, field) = CATEGORIES[desk.category];
        let records = w.player_technology(category);
        if let Some((ticket,arrived))=w.patent_visit_status() {
            list.note(if arrived {"访厂已到站。须另行签署工艺购买指令。"} else {"访厂在途，到站后再核对挂牌与本厂验收。"});
            list.button("撤回访厂委任（不取消旅票）",Control::DropPatentVisit(ticket));
        }
        if records.is_empty() {
            list.heading("本人暂无可管理的研发机构或企业");
            list.note("签发研究委托需要政府签字权或组织经营授权。企业名录和工厂岗位可在组织议事查看。");
        }
        for (i, (_, name)) in CATEGORIES.iter().enumerate() {
            list.entries.push(Entry::Category((*name).into(), i));
        }
        for record in records {
            list.heading(w.organization_display_name(record.owner, self.skin.english()));
            if let Some((cash, budget)) = w.player_research_funds(record.owner) {
                let money = w.organization_currency(record.owner);
                list.text(format!("付款账户现金 {}", money.amount(cash)));
                list.note(format!("本次可用研究经费 {}", money.amount(budget)));
            }
            if let Some([known,signed,adopted,used])=record.adoption_totals {
                list.text(format!("掌握 {known} · 已签待实施 {signed} · 采用 {adopted}（实绩 {used}）"));
            }
            if let Some(active) = record.active_category.filter(|kind| *kind != category) {
                if let Some((i, (_, label))) = CATEGORIES.iter().enumerate().find(|(_, (kind, _))| *kind == active) {
                    list.button(format!("查看在研项目 · {label}"), Control::Category(i));
                }
            }
            if let Some((listed,offer))=record.patent {
                let fee=w.organization_currency(record.owner).amount(i64::from(offer.days));
                let action=if listed {"撤下本厂工艺许可"} else {"挂牌出售本厂工艺许可"};
                list.button(format!("{action} · 每份 {fee}"),Control::Research(orders.len()));
                if record.automatic_listing {list.note("本厂自主挂牌。");}
                if listed && !record.live_listing {list.note("当前挂牌已暂停，不能成交。可撤牌后由现任签字人重新挂牌。");}
                list.note("撤牌后不再自动挂牌，已付许可继续有效。");
                orders.push(offer);
            }
            if let Some(note)=record.proposal_note {list.note(note);}
            if !record.partnerships.is_empty() {
                list.note("提议最多保留28日，不预留教员或资金。签约后仅共享本题，撤销不退。双方自主签约连续56日无有效班即结项，手签保留。");
            }
            for (label,order) in record.partnerships {
                list.button(label,Control::Research(orders.len()));
                orders.push(order);
            }
            if let Some(note)=record.workshop_wait {list.note(note);}
            if !record.trucks.is_empty() {
                list.note("卡车每辆耗当班机械1组。货运限同产地同货物，装载不低于报价量，每班最多2吨。空返计工时和燃油，军车载重含往返油。厂车可用煤油，首次用汽油另付供油件0.004组和安装1小时。");
                list.note("履带底盘交割后另签装甲整合单。坦克按机型加油，检修、战损重装另付工料。");
            }
            for (label,action) in record.trucks {
                if let Some(order)=action {
                    list.button(label,Control::Research(orders.len()));
                    orders.push(order);
                } else {list.note(&label);}
            }
            for (label,action) in record.welding {
                if let Some(order)=action {
                    list.button(label,Control::Research(orders.len()));
                    orders.push(order);
                } else {list.note(&label);}
            }
            for (label,action) in record.tracks {
                if let Some(order)=action {
                    list.button(label,Control::Research(orders.len()));
                    orders.push(order);
                } else {list.note(&label);}
            }
            if !record.intermodal.is_empty() {
                list.note("联运票据 · 现货抵港后铁路中断，海运方和站方均须掌握联运，货主同意才接运。续程上限为原程退款，保质期从原购入日算。");
            }
            for (label,action) in record.intermodal {
                if let Some(order)=action {
                    list.button(label,Control::Research(orders.len()));
                    orders.push(order);
                } else {list.note(&label);}
            }
            for (label,action) in record.refining.into_iter().chain(record.freezing) {
                if let Some(order)=action {
                    list.button(label,Control::Research(orders.len()));
                    orders.push(order);
                } else {list.note(&label);}
            }
            if !record.grid.is_empty() {
                list.note("区域电网 · 本区留足用量，再送余电。每天最多送6000度，线损为1%加每公里0.1个百分点。区间中断时停送。");
            }
            for (label,action) in record.grid {
                if let Some(order)=action {
                    list.button(label,Control::Research(orders.len()));
                    orders.push(order);
                } else {list.note(&label);}
            }
            if !record.spares.is_empty() {
                list.note("同区机械备件 · 每箱20件起容许短1件，未满20件须足数。每箱封装1工时，检量2工时。抽验省去中间两箱，短交只按实收付货款。");
            }
            for (label,action) in record.spares {
                if let Some(order)=action {
                    list.button(label,Control::Research(orders.len()));
                    orders.push(order);
                } else {list.note(&label);}
            }
            if !record.flight.is_empty(){
                list.note("飞行场 · 站外500×40米，HYDE 网格非耕牧余地估算。区均坡度≤3°用于初筛，不能代表地块实测。CRU 月湿期估计或洪灾停飞。");
                list.note("一期修场并考机修2级，二期造机并两日试飞，三期考教员与机修4级并建军校，四期连续值勤30日、带飞3次。28日签令须续签。");
                list.note("台试2公斤、试飞8公斤、教员考核和带飞各12公斤。通用动力油按游戏煤油货品折算，不代表历史航空煤油。另选汽油须有炼厂实货，定型后不可换油。");
                list.note("周刊航邮 · 第五期修落地带与机修调度考核，第六期造机，第七期周班。每架至多2袋，社团每袋另付起点一小时工价，政府付工料。上午往返，跨日结算后收阅，缺刊或湿期顺延。");
                list.note("目视限90公里，第八期实勘备案后限180公里。第九期建塔与增造第二架，双机需两组机务、塔台实电和3至4袋。模拟时速90公里，往返耗油按每5公里1公斤加4公斤。");
            }
            for (label,action) in record.flight {
                if let Some(order)=action {
                    list.button(label,Control::Research(orders.len()));
                    orders.push(order);
                }else{list.note(&label);}
            }
            if !record.alloy.is_empty() {
                list.note("含铜检修件 · 同区同市场的两厂须当日开工，缺钢或积损时方可交割。钢厂另须掌握工艺、检样、实收钢款和余电。");
            }
            for (label,action) in record.alloy {
                if let Some(order)=action {
                    list.button(label,Control::Research(orders.len()));
                    orders.push(order);
                } else {list.note(&label);}
            }
            for (label,action) in record.news {
                if let Some(order)=action {
                    list.button(label,Control::Research(orders.len()));
                    orders.push(order);
                } else {list.note(&label);}
            }
            if let Some((seller,order))=record.pending_license {
                let fee=w.organization_currency(record.owner).amount(i64::from(order.days));
                let name=w.organization_display_name(seller,self.skin.english());
                list.button(format!("撤回待购许可 · {name} · 企业款 {fee}"),Control::Research(orders.len()));
                list.note("须留在卖方所在地至日结。本厂无有效验收、实产付薪、下班可用导师和结余均符合时才成交，否则自动失效。");
                orders.push(order);
            }
            if let Some(n)=record.licensed_shifts {
                list.text(format!("已购工艺许可 · 签约后完整验收 {n}/3 班"));
            }
            if !record.drawings.is_empty() {
                list.note("公开挂牌 · 到访后可签署企业购买指令。日界成交或委托至下一次日结，许可将四班减至签约后三个完整验收班。");
            }
            for offer in record.drawings {
                let fee=w.organization_currency(record.owner).amount(i64::from(offer.order.days));
                let seller=w.organization_display_name(offer.seller,self.skin.english());
                let place=w.place_display_name(offer.place,self.skin.english());
                let label=format!("{} · {seller} · {place} · 企业款 {fee}",offer.name);
                if offer.here {
                    list.button(format!("签署购买 · {label}"),Control::Research(orders.len()));
                    orders.push(offer.order);
                } else {
                    if let Some((price,start,end))=desk.patent_fare.as_ref().and_then(|q|q.details(&offer.order)) {
                        let fare=w.local_currency().amount(price);
                        list.text(label);
                        list.button(format!("确认个人购票 {fare} · {} 出发 · {} 到站",instant(start),instant(end)),
                            Control::PatentFare(orders.len(),true));
                        list.note("只扣个人票款。到站后仍需双方资格和企业余额，挂牌或验收进度可能变化。");
                        orders.push(offer.order);
                    } else if w.patent_visit_status().is_none() && !w.passenger_in_transit() {
                        list.button(format!("查询访厂旅票 · {label}"),Control::PatentFare(orders.len(),false));
                        orders.push(offer.order);
                    } else {list.text(label);}
                }
            }
            if record.factory_teaching {
                list.note("自主研究空闲时，缺持证技工的厂可每四周用经营结余资助本厂一个实习班。暂停后不再新订，已付班次照常。");
            }
            if let Some(toggle) = record.autonomy {
                let label = if record.paused { "恢复自主研究" } else { "暂停自主研究" };
                list.button(label.to_owned(), Control::Research(orders.len()));
                orders.push(toggle);
            }
            if let Some((p, tech)) = record.active.as_ref() {
                let name = names::entity_or("technologies", p.technology, &tech.name, self.skin.english());
                let (direction,basis)=&record.guidance[p.technology];
                list.text(format!("在研 · {direction} · {name}"));
                if let Some(partner)=record.partner {
                    list.text(format!("共研方 · {partner} · 有效研究班日 {}/{}",p.elapsed_days,p.required_days));
                    list.note("须有同池可用教员和合作厂带薪生产。双方只共享本题，单方取消同时结束两项且不退款。");
                } else if let Some((count,licensed,legacy)) = record.workshop {
                    list.text(format!("已用 {} 天 · 计划 {} 天 · 工场验收中",p.elapsed_days,p.required_days));
                    if legacy {
                        list.note("旧项目按原工场验收记录办理。");
                    } else {
                        let assisted = licensed.map_or_else(||"无许可".to_owned(),
                            |n|format!("许可生效后开工 {n}/3 班"));
                        list.text(format!("本厂有效验收 {count}/4 班 · {assisted}"));
                        list.note("须有技师和实产凭据。累计四班或许可后三班，最早于开工后首个日结验收。");
                    }
                } else {
                    list.entries.push(Entry::Progress(
                        format!("{} / {} 天", p.elapsed_days, p.required_days),
                        (p.elapsed_days as f32 / f32::from(p.required_days)).min(1.0),
                    ));
                }
                if let Some(note)=basis {list.note(note.as_str());}
                if record.pause_after { list.note("已安排本项目完成后暂停自主研究。"); }
                if let Some(after) = record.after {
                    let label = if record.pause_after { "撤回完成后暂停指令" } else { "完成后暂停自主研究" };
                    list.button(label.to_owned(),Control::Research(orders.len()));
                    orders.push(after);
                }
            }
            if let Some(order) = record.order {
                if order.shop_reservation(w) {list.note("付费仅优先预约同池技师。无排队时可等自然验收，班数相同。");}
                let label = if order.days == 0 {
                    "取消研究、放弃进度并暂停自主研究".to_string()
                } else {
                    if record.paused { list.note("签署新委托会恢复自主研究。"); }
                    if let Some(note)=order.sample_note(){list.note(&note);}
                    format!("委托{field}研究 · {} 天 · 合计上限 {}", order.days, w.organization_currency(record.owner).amount(order.maximum_fee()))
                };
                list.button(label, Control::Research(orders.len()));
                orders.push(order);
            }
            if let Some(school) = record.school {
                list.heading("学校 · 本机构资助");
                if school.seats > 0 {
                    list.text(format!("在册已付 {} 席 · 教员 {} 人", school.seats, school.instructors));
                    list.text(format!("本期授课 {} 小时 · 工业实习 {} 人时",
                        school.lesson_hours, school.practice_hours));
                } else {
                    list.note("暂无可核实的在册付费班次。");
                }
                let [primary, practical] = school.research_conditions;
                let condition = |ok| if ok { "满足" } else { "未满足" };
                list.note(format!("研究教学条件 · 初等{} · 职业{}", condition(primary), condition(practical)));
                list.note("仅核教学条件，立项还需前置技术与经费。");
            }
            let mut named = record.named;
            for (id, tech, count, last,(source,unit)) in record.observations {
                let name = names::entity_or("technologies", id, &tech.name, self.skin.english());
                let label = if record.known.iter().any(|(held, _)| *held == id) {
                    "掌握凭据"
                } else if count == 1 { "已发现" } else { "学习中" };
                let proof=format!("{source} {count} {unit}");
                let (direction,basis)=&record.guidance[id];
                list.text(format!("{label} · {direction} · {name} · {proof} · 最近第 {last} 日"));
                if label!="掌握凭据" && record.active.as_ref().is_none_or(|(p,_)|p.technology!=id){
                    if let Some(note)=basis {list.note(note.as_str());}
                }
                if let Some(order) = named.remove(id) {
                    if order.shop_reservation(w) {list.note("付费仅优先预约同池技师。无排队时可等自然验收，班数相同。");}
                    let action = if order.replacing() {
                        list.note("改签将放弃当前进度，原款不退，完成后继续自主研究。");
                        "改签"
                    } else {
                        if record.paused { list.note("签署新委托会恢复自主研究。"); }
                        "委托"
                    };
                    if let Some(note)=order.sample_note(){list.note(&note);}
                    let fee = w.organization_currency(record.owner).amount(order.maximum_fee());
                    list.button(format!("{action}{name} · 计划 {} 天 · 合计上限 {fee}",order.days),Control::Research(orders.len()));
                    orders.push(order);
                }
            }
            if record.known.is_empty() && record.methods.is_empty() {
                list.note("本领域暂无已掌握的科技或工艺。");
            }
            for (id, tech) in record.known {
                let name = names::entity_or("technologies", id, &tech.name, self.skin.english());
                let (direction,basis)=&record.guidance[id];
                list.text(format!("已掌握 · {direction} · {name}"));
                if let Some(note)=basis {list.note(note.as_str());}
                if let Some(rows)=record.adoption.get(id) {
                    for row in rows {list.note(row.as_str());}
                }
            }
            for (method, status) in record.methods {
                let label = match status {
                    MethodStatus::Installed => "已安装 · 上次日结无已核实生产",
                    MethodStatus::Produced { day, batches } => {
                        let name = if self.skin.english() { &method.id } else { &method.name_zh };
                        list.text(format!("工艺 · 已运行 · {name} · 第 {day} 日结算 {batches} 批"));
                        continue;
                    }
                    MethodStatus::Converting => "改造中",
                    MethodStatus::Mastered => "已掌握 · 尚未安装",
                    MethodStatus::Researching => "在研",
                };
                let name = if self.skin.english() { &method.id } else { &method.name_zh };
                list.text(format!("工艺 · {label} · {name}"));
            }
        }
    }

    pub(super) fn diplomacy(&self, list: &mut List, map: &World, w: &InitialWorld) {
        let desk = &self.hud.desk;
        let issuer = diplomatic_issuer(w);
        let relation = |score: i16| if score == 0 { "0".to_owned() } else { format!("{score:+}") };
        let Some(i) = desk.partner else {
            list.entries.push(Entry::DiplomaticRow(
                self.skin.choose("选择交涉政府", "Choose government").into(),
                self.skin.choose("关系", "Relation").into(), None));
            for (i, p) in map.polities.iter().enumerate() {
                let target = format!("organization:gov_{}", p.id);
                let Some(pair) = w.bilateral_relation(&issuer, &target) else {
                    continue;
                };
                let war = if pair.conflict == Conflict::War {
                    self.skin.choose("  ·  交战", "  ·  At war")
                } else { "" };
                list.entries.push(Entry::DiplomaticRow(
                    format!("{}{war}", self.skin.country_name(p)), relation(pair.score),
                    Some(act(Control::Partner(i)))));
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
            "双边关系   {}   ·   当前状态   {}",
            relation(pair.score),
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
            list.note(self.skin.choose("双方暂无另行生效的持续条约", "No separate ongoing treaties"));
        }
        if !w.player_commands_government(&issuer) {
            list.note(self.skin.choose("外交决定须由有实控的政府首长或代理人签署",
                "Diplomatic orders require a serving head of government or authorized deputy with effective control."));
            return;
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

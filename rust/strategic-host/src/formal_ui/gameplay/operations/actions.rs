use super::*;
use wwo_map_lab::formal_bootstrap::{character_actions::{ActionOutcome, TRAITS}, regime::{ChallengeKind, ChallengeOutcome}};

pub(super) fn draw(list: &mut List, state: &State, map: &World, w: &InitialWorld) {
    tabs(list, state, Panel::Actions, &["行动与特质", "组织与舆论", "经商办厂", "秘密斗争"]);
    match state.tabs[Panel::Actions.index()] {
        0 => overview(list, state, w),
        1 => organizations(list, state, map, w),
        2 => business(list, state, w),
        3 => intrigue(list, state, map, w),
        _ => overview(list, state, w),
    }
}

fn overview(list: &mut List, state: &State, w: &InitialWorld) {
    list.person(person_name(w, actor(w)), super::super::palette().gold);
    let engine = w.character_engine();
    if !engine.player_tags.is_empty() {
        let tags = engine
            .player_tags
            .iter()
            .map(|id| wwo_map_lab::formal_character::traits::trait_label_zh(id))
            .collect::<Vec<_>>()
            .join(" · ");
        list.text(format!("特质标签：{tags}"));
    }
    if let Some(gf) = engine.golden_finger {
        list.text(format!("金手指：{} · {}", gf.label_zh(), gf.summary_zh()));
    }
    if let Some(starter) = engine.starter {
        let bonus = starter.opening_cash_bonus();
        let summary = if bonus > 0 {
            let amount = wwo_map_lab::display_currency::currency(w.opening_source()).amount(bonus);
            format!("开局入账 {amount}，{}", starter.summary_zh())
        } else {
            starter.summary_zh().to_owned()
        };
        list.text(format!("起手物：{} · {summary}", starter.label_zh()));
        if starter == wwo_map_lab::formal_character::StarterItem::Equity {
            if let Some(org_id) = engine.starter_equity_org.as_deref() {
                list.note(format!(
                    "分红绑定：{}（{:.1}% · 每 7 日实账）",
                    org_name(w, org_id),
                    f32::from(engine.starter_equity_share_bps) / 100.
                ));
            }
        }
    }
    let cd = engine.cooldown_remaining(w.clock().current_day().max(0) as u32);
    if cd > 0 {
        list.note(format!("金手指冷却剩余：{cd} 天"));
    }
    let pref = engine.player_preferences();
    let coeff = engine.player_action_coeffs();
    list.note(format!(
        "自身偏好 [物质 {} 权力 {} 理念 {} 把柄 {}]",
        pref.material, pref.power, pref.ideology, pref.leverage
    ));
    list.note(format!(
        "行动系数 [效率 {} 隐蔽 {} 动员 {} 稳定 {}]",
        coeff.efficiency, coeff.stealth_risk, coeff.mobilization, coeff.stability
    ));
    let c = &engine.counters;
    if !c.is_zero() {
        list.note(format!(
            "计数：负伤 {} · 连盈 {} / 连亏 {} · 违约 {} · 高暴露 {} · 杠杆 {}",
            c.wounds, c.consecutive_profit_days, c.consecutive_loss_days, c.defaults, c.high_exposure_ticks, c.lever_uses
        ));
    }
    for notice in engine.notices.iter().rev().take(3) {
        list.note(format!("第 {} 日 · {}", notice.day, w.character_notice_text(notice)));
    }
    let Some(resources) = w.character_resources(actor(w)) else { list.note("人物资源尚未登记"); return; };
    let traits = resources.traits.iter().map(|t| trait_label(*t)).collect::<Vec<_>>().join(" · ");
    list.text(if traits.is_empty() { "破局特质：尚未习得".into() } else { format!("破局特质：{traits}") });
    list.text(format!("声望 {}  人脉 {}  隐蔽度 {:.0}%", resources.reputation, resources.contacts, resources.concealment() as f32 / 100.));
    let now = w.clock().snapshot().total_minutes;
    let pending: Vec<_> = w.character_action_records().filter(|r| r.actor == actor(w) && r.outcome == ActionOutcome::Pending).collect();
    if pending.is_empty() { list.note("当前没有进行中的主动行动"); }
    for r in pending {
        let done = ((now - r.start_minute).max(0) * 10_000 / (r.end_minute - r.start_minute).max(1)).min(10_000) as u16;
        progress(list, format!("{} · {:.0}%", action_label(&r.order), done as f32 / 100.), done);
        list.note(format!("预计完成：{}", super::super::pages::instant(r.end_minute)));
        offer(list, state, "取消此行动", "已付服务费用不退还；尚未使用的预留资本按现有规则释放。", Request::CancelCharacter(r.id), true);
    }
    list.heading("培养特质");
    for t in TRAITS.into_iter().filter(|t| !resources.traits.contains(t)) {
        character_offer(list, state, w, format!("培养 · {}", trait_label(t)), CharacterAction::Train { trait_id: t });
    }
}

fn organizations(list: &mut List, state: &State, map: &World, w: &InitialWorld) {
    let selected = state.selected[Panel::Actions.index()].as_deref()
        .filter(|id| w.organization_directory_access(id) > 0);
    if state.picker == Picker::Organizations || selected.and_then(|id| w.organization(id)).is_none() {
        list.heading("选择所在地的组织");
        let mut count = 0;
        for o in w.organizations().filter(|o| w.civic_organization(&o.id).is_some() && w.organization_is_local(o)) {
            if w.organization_directory_access(&o.id) == 0 {
                let order = CharacterAction::Join { organization: o.id.clone(), covert: true };
                if w.quote_character_action(actor(w), &order).is_ok() {
                    character_offer(list, state, w, "秘密渗透 · 未公开组织", order);
                    count += 1;
                }
                continue;
            }
            offer(list, state, org_name(w, &o.id), "", Request::Select(Panel::Actions, o.id.clone()), false);
            count += 1;
        }
        if count == 0 { list.note("所在地没有可接触的已登记组织；可先前往其他地区。"); }
        return;
    }
    let id = selected.unwrap();
    list.heading(org_name(w, id));
    button(list, "切换组织", Control::Picker(Picker::Organizations));
    list.button("组织议事与资源", super::super::Control::VisitOrganization);
    if let Some(fulcrum) = w.evaluate_organization_fulcrum(id) {
        let engine = w.character_engine();
        list.heading(format!("活跃头目 · {}（{}）", fulcrum.leader_name, fulcrum.leader_title));
        let ltags = fulcrum
            .visible_tags
            .iter()
            .map(|tag| wwo_map_lab::formal_character::traits::trait_label_zh(tag))
            .collect::<Vec<_>>()
            .join(" · ");
        list.note(format!("公开特质：{ltags}"));
        if fulcrum.exact_revealed && !fulcrum.hidden_tags_revealed.is_empty() {
            let htags = fulcrum
                .hidden_tags_revealed
                .iter()
                .map(|tag| wwo_map_lab::formal_character::traits::trait_label_zh(tag))
                .collect::<Vec<_>>()
                .join(" · ");
            list.text(format!("透视隐藏：{htags}"));
        } else if fulcrum.hidden_count > 0 {
            list.note(format!("另有 {} 项隐藏特质", fulcrum.hidden_count));
        }
        let shared = if fulcrum.resonance.shared_tags.is_empty() {
            "无".to_owned()
        } else {
            fulcrum.resonance.shared_tags.iter()
                .map(|tag| wwo_map_lab::formal_character::traits::trait_label_zh(tag))
                .collect::<Vec<_>>()
                .join("、")
        };
        list.text(format!(
            "共同标签：{shared} · 当前门槛 {}% · 动员 +{}%",
            fulcrum.effective_threshold_pct, fulcrum.resonance.mobilization_bonus_pct
        ));
        for (label, value) in [
            ("物质", fulcrum.preference.material),
            ("权力", fulcrum.preference.power),
            ("理念", fulcrum.preference.ideology),
            ("把柄", fulcrum.preference.leverage),
        ] {
            let frac = wwo_map_lab::formal_character::rough_bar_fraction(value, fulcrum.exact_revealed);
            let caption = if fulcrum.exact_revealed {
                format!("偏好 · {label} {value}")
            } else {
                format!("偏好 · {label} {}", wwo_map_lab::formal_character::rough_tier_zh(value))
            };
            progress(list, caption, (frac * 10_000.) as u16);
        }
        list.note(format!(
            "组织张力：动员 {:.1}% · 摩擦 {:.1}%",
            f32::from(fulcrum.mobilization_bp) / 100.,
            f32::from(fulcrum.friction_bp) / 100.
        ));
        offer(list, state, "找支点 · 评估底牌", "研判头目诉求与共振门槛。", Request::LeverInspect(id.into()), false);
        offer(list, state, "当放大器 · 放大动员", "按行动系数与共振放大组织动员推进。", Request::LeverAmplify(id.into()), false);
        offer(list, state, "当缩小器 · 压制震荡", "按稳定与隐蔽系数压低组织摩擦风险。", Request::LeverReduce(id.into()), false);
        let payment = w.local_currency().amount(40);
        offer(list, state, format!("物质撬动 · 实账 {payment}"), format!("走双轨账本向关联账户实付 {payment}。"), Request::LeverCash(id.into()), false);
        if engine.starter_referral_uses > 0 {
            offer(list, state, format!("递交介绍信（余 {} 次）", engine.starter_referral_uses), "降低该组织当前门槛 20%。", Request::LeverReferral(id.into()), false);
        }
        if engine.starter == Some(wwo_map_lab::formal_character::StarterItem::Leverage) && !engine.starter_leverage_used {
            offer(list, state, "亮出把柄 · 高风险强撬", "压低把柄轴门槛 25%，伴随暴露与摩擦上升。", Request::LeverLeverage(id.into()), false);
        }
        if engine.golden_finger == Some(wwo_map_lab::formal_character::GoldenFinger::CrossOrgBroker) {
            let lbl = if fulcrum.is_bridge_source {
                "跨组织撮合 · 取消起点"
            } else if engine.bridge_source_org.is_some() {
                "跨组织撮合 · 与起点达成合作"
            } else {
                "跨组织撮合 · 设为起点"
            };
            offer(list, state, lbl, "以自身共享标签作为桥梁促成合作。", Request::LeverBroker(id.into()), false);
        }
    }
    let Some(civic) = w.civic_organization(id) else { return };
    list.text(format!("组织控制力 {:.1}%", w.organization_control_bps(id, actor(w)) as f32 / 100.));
    if w.can_join_local_association(id) {
        offer(list, state, "登记加入本会", "登记普通会员身份。此项登记不增加组织影响力。",
            Request::Enroll(id.into()), true);
    }
    if civic.legality == wwo_map_lab::formal_bootstrap::organization_registration::CivicLegality::Legal {
        character_offer(list, state, w, "公开入会活动 · 争取影响力", CharacterAction::Join { organization: id.into(), covert: false });
    }
    character_offer(list, state, w, "秘密渗透", CharacterAction::Join { organization: id.into(), covert: true });
    character_offer(list, state, w, "组织动员", CharacterAction::Organize { organization: id.into() });
    character_offer(list, state, w, "竞选领导 · 争取派系提名", CharacterAction::Campaign { organization: id.into() });
    button(list, format!("宣传主张：{} · 点击切换", IDEOLOGY_LABELS[state.ideology]), Control::Ideology((state.ideology + 1) % 5));
    character_offer(list, state, w, "游说派系提出纲领议案", CharacterAction::Lobby { organization: id.into(), ideology: ideology(state.ideology) });
    if let Some(district) = local_district(w) {
        list.note(format!("办报地区：{}", district_name(map, district)));
        if civic.legality == wwo_map_lab::formal_bootstrap::organization_registration::CivicLegality::Legal {
            character_offer(list, state, w, "公开办报", CharacterAction::FoundPress { organization: id.into(), district, ideology: ideology(state.ideology), underground: false, paper_milli: 100 });
        }
        character_offer(list, state, w, "秘密办报", CharacterAction::FoundPress { organization: id.into(), district, ideology: ideology(state.ideology), underground: true, paper_milli: 100 });
    } else { list.disabled("秘密办报", "人物须位于已登记政区"); }
    for paper in w.publications().filter(|p| p.editor == actor(w) && !p.closed) {
        list.text(format!("在办报刊：已出 {} 期 · 下期 {}", paper.issue_count(), super::super::pages::instant(paper.next_issue_minute)));
        list.note(format!("每期用纸 {:.3} 单位，须从市场实购", paper.paper_milli as f64 / 1000.));
    }
}

pub(super) fn workshop_status(list: &mut List, w: &InitialWorld, en: bool) -> bool {
    let Some(r) = w.character_action_records().filter(|r| r.actor == actor(w)
        && matches!(r.order, CharacterAction::FoundWorkshop { .. })).last() else { return false; };
    let CharacterAction::FoundWorkshop { recipe, .. } = &r.order else { return false; };
    let title = names::entity("recipes", recipe, en);
    let time = super::super::pages::instant(r.completed_minute.unwrap_or(r.end_minute));
    let capital = w.local_currency().amount(r.quote.capital);
    let fee = w.local_currency().amount(r.quote.fee);
    match r.outcome {
        ActionOutcome::Pending => {
            list.heading(if en { format!("{title} · Pending until {time}") } else { format!("{title} · 预计 {time} 办结") });
            list.note(if en { format!("Fee paid {fee} · Capital reserved {capital}") }
                else { format!("已付费用 {fee}，预留资本 {capital}。") });
            return true;
        }
        ActionOutcome::Succeeded => list.note(if en { format!("{title} opened {time} · Capital paid {capital}") }
            else { format!("{time} 已开设{title}，实缴资本 {capital}。") }),
        ActionOutcome::Failed | ActionOutcome::Cancelled => {
            let why = if r.outcome == ActionOutcome::Cancelled { "行动已取消".into() }
                else if r.reason.contains("left action site") { "已离开办理地点".into() }
                else { reason(&io::Error::other(r.reason.clone())) };
            list.note(if en { format!("{time} · {title} did not open. Released {capital}. Fee paid {fee}.") }
                else { format!("{time} {title}未开设，{why}。已释放资本 {capital}，已付费用 {fee}。") });
        }
    }
    false
}

fn business(list: &mut List, state: &State, w: &InitialWorld) {
    use wwo_map_lab::formal_population::workforce::{production_recipe, production_recipes};
    if let Some(cash) = w.balance() { list.text(format!("本人可用现金 {}", w.local_currency().amount(cash.available))); }
    if workshop_status(list, w, false) {
        button(list, "查看进度与取消条件", Control::Tab(Panel::Actions, 0));
        button(list, "查看企业与银行信贷", Control::Tab(Panel::Finance, 0));
        return;
    }
    let selected = state.selected[Panel::Actions.index()].as_deref();
    if state.picker == Picker::Recipes || selected.and_then(production_recipe).is_none() {
        list.heading("选择作坊行业");
        for recipe in production_recipes().iter().filter(|r| !r.inputs.is_empty() || matches!(r.recipe_id.as_str(), "farm_livestock" | "farm_maize")) {
            offer(list, state, names::entity("recipes", &recipe.recipe_id, false), "", Request::Select(Panel::Actions, recipe.recipe_id.clone()), false);
        }
        return;
    }
    let id = selected.unwrap();
    let recipe = production_recipe(id).unwrap();
    let title = names::entity("recipes", id, false);
    list.heading(&title);
    button(list, "切换作坊行业", Control::Picker(Picker::Recipes));
    list.text(format!("投入资本 {}", w.local_currency().amount(state.amount)));
    if state.amount > 100 { button(list, format!("资本 {}", w.local_currency().signed(-100)), Control::Amount(-100)); }
    else { list.note("已是最低资本。"); }
    if state.amount < 1_000_000_000 { button(list, format!("资本 {}", w.local_currency().signed(100)), Control::Amount(100)); }
    character_offer(list, state, w, "开设作坊", CharacterAction::FoundWorkshop { name: format!("{title}作坊"), recipe: id.into(), capital: state.amount });
    list.note("开办成功后按作坊工艺消耗原料生产。");
    list.text(format!("原料：{}", recipe.inputs.iter().map(|r| names::entity("commodities", &r.commodity_id, false)).collect::<Vec<_>>().join("、")));
    list.text(format!("产品：{}", recipe.outputs.iter().map(|r| names::entity("commodities", &r.commodity_id, false)).collect::<Vec<_>>().join("、")));
    button(list, "查看企业与银行信贷", Control::Tab(Panel::Finance, 0));
}

fn intrigue(list: &mut List, state: &State, map: &World, w: &InitialWorld) {
    list.heading("秘密斗争与集体行动");
    button(list, "加入或渗透组织 · 秘密办报", Control::Tab(Panel::Actions, 1));
    let targets=w.leverage_targets(actor(w));
    if targets.is_empty() {list.note("所在地暂无线索可供搜集");}
    for government in targets {
        character_offer(list,state,w,format!("搜集把柄 · {}",org_name(w,&government)),CharacterAction::GatherLeverage{government});
    }
    let targets=w.subversion_targets(actor(w));
    if targets.is_empty() {list.note("当前没有符合身份、驻地和士气条件的策反目标");}
    for target in targets {
        let location=w.armies().get(&target.army).map(|a|district_name(map,a.district)).unwrap_or_else(||"驻军".into());
        character_offer(list,state,w,format!("策反官兵 · {location}"),CharacterAction::SubvertTroops{
            army:target.army,government:target.government,funds:target.funds});
    }
    if let Some(district) = local_district(w) {
        if let Some(incumbent) = w.administration().get(district).and_then(|r| r.controlling_government_org_id.as_ref()) {
            let id = format!("player_strike_{}_{}", w.clock().snapshot().total_minutes, w.regime_challenges().count());
            let order = PoliticalChallenge { id, kind: ChallengeKind::Strike, leader: actor(w).into(), incumbent: incumbent.clone(), regions: [district].into(), rival: None };
            offer(list, state, format!("串联罢工 · {}", district_name(map, district)), "须为当地有劳动合同且未排班的工人。本人发起。同行同会的非玩家雇员可按自身欠薪拒工条件响应，其他会员仍须亲自支持。", Request::Challenge(order), true);
        }
    } else { list.disabled("串联罢工", "人物须先到达有登记政府的政区"); }
    for challenge in w.regime_challenges().filter(|r| r.order.kind == ChallengeKind::Strike
        && (r.order.leader == actor(w) || local_district(w).is_some_and(|d| r.order.regions.contains(&d)))) {
        list.heading(format!("罢工倡议 · {}", person_name(w, &challenge.order.leader)));
        if let Some(result) = &challenge.settlement {
            list.note(match result.outcome { ChallengeOutcome::Strike => "已成功停工", _ => "未获足够支持" });
        } else {
            list.text(format!("已登记支持者 {} 人", challenge.supporters.len()));
            if !challenge.supporters.contains(actor(w)) {
                offer(list, state, "以本人身份支持", "", Request::Endorse(challenge.order.id.clone()), false);
            }
            if challenge.order.leader == actor(w) {
                offer(list, state, "提交罢工行动", "按当前真实支持者与劳动合同结算；支持不足会失败。", Request::ResolveChallenge(challenge.order.id.clone()), true);
            }
        }
    }
    list.heading("谈判筹码");
    let mut count=0;
    for dossier in w.character_leverage(actor(w)) {
        count+=1;
        if let wwo_map_lab::formal_bootstrap::character_actions::LeverageSource::ArmyDesertion { person, .. } = &dossier.source {
            let status = if w.personal_leverage_available(actor(w), person, dossier.id) { "不可用于政府外交" } else { "已失效" };
            list.text(format!("{} · {}", person_name(w, person), dossier.source.label()));
            list.note(format!("{status} · 最迟有效至 {}", super::super::pages::instant(dossier.expires_minute)));
            continue;
        }
        list.text(format!("{} · {}",org_name(w,&dossier.government),dossier.source.label()));
        let usable=w.character_leverage_available(actor(w),dossier.id);
        list.note(format!("{} · 最迟有效至 {}",if dossier.used.is_some() {"已使用"} else if usable {"可用"} else {"已失效"},super::super::pages::instant(dossier.expires_minute)));
        if usable {button(list,"选作外交谈判筹码",Control::Leverage(Some(dossier.id)));}
    }
    if count==0 {list.note("尚未持有情报筹码；搜集成功后登记来源与有效期。");}
    button(list,"取消情报筹码选择",Control::Leverage(None));
    list.button("打开外交谈判天平", super::super::Control::Open(super::super::Drawer::Diplomacy));
}

fn character_offer(list: &mut List, state: &State, w: &InitialWorld, label: impl Into<String>, order: CharacterAction) {
    let label = label.into();
    match w.quote_character_action(actor(w), &order) {
        Ok(quote) => {
            let title = format!("{label} · {} / {} 天", w.local_currency().amount(quote.fee + quote.capital), (quote.duration_minutes + 1439) / 1440);
            if matches!(order, CharacterAction::FoundWorkshop { .. }) {
                list.note(format!("立即付费 {}，另预留 {}。成功率 {:.1}%，失败或取消释放预留资本。",
                    w.local_currency().amount(quote.fee), w.local_currency().amount(quote.capital), quote.success_bps as f32 / 100.));
            }
            let secret=matches!(order,CharacterAction::GatherLeverage{..}|CharacterAction::SubvertTroops{..}
                |CharacterAction::Join{covert:true,..});
            let detail=if secret {format!("联络费 {}立即扣除；预留资金 {}，仅成功时支付。成功率 {:.1}%，报名时暴露度增加 {:.1} 个百分点。失败或取消释放预留资金。",w.local_currency().amount(quote.fee),w.local_currency().amount(quote.capital),quote.success_bps as f32/100.,quote.exposure as f32/100.)}else{String::new()};
            offer(list, state, title, detail, Request::Character(order), secret);
        }
        Err(error) => list.disabled(label, reason(&error)),
    }
}

fn trait_label(value: CharacterTrait) -> &'static str {
    match value { CharacterTrait::Orator => "演说家", CharacterTrait::UndergroundCourier => "地下交通员",
        CharacterTrait::MilitaryContacts => "军中人脉", CharacterTrait::FinancialBroker => "金融掮客",
        CharacterTrait::ClandestineEditor => "秘密报人", CharacterTrait::LaborOrganizer => "工运组织者" }
}
fn action_label(value: &CharacterAction) -> &'static str {
    match value { CharacterAction::Join { covert: true, .. } => "秘密渗透", CharacterAction::Join { .. } => "公开入会",
        CharacterAction::Organize { .. } => "组织动员", CharacterAction::Campaign { .. } => "竞选领导",
        CharacterAction::Lobby { .. } => "政治游说", CharacterAction::FoundPress { .. } => "创办报刊",
        CharacterAction::FoundWorkshop { .. } => "经商办厂", CharacterAction::Invest { .. } => "股权投资",
        CharacterAction::Train { .. } => "培养特质",CharacterAction::GatherLeverage{..}=>"搜集把柄",CharacterAction::SubvertTroops{..}=>"策反官兵" }
}

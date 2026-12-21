use super::*;
use wwo_map_lab::formal_bootstrap::{character_actions::{ActionOutcome, TRAITS}, regime::{ChallengeKind, ChallengeOutcome}};

pub(super) fn draw(list: &mut List, state: &State, map: &World, w: &InitialWorld, can_read: bool) {
    tabs(list, state, Panel::Actions, &["行动与特质", "组织与舆论", "经商办厂", "秘密斗争"]);
    match state.tabs[Panel::Actions.index()] {
        0 => overview(list, state, w),
        1 => organizations(list, state, map, w, can_read),
        _ if !can_read => list.note("此分栏须能阅读当地书面语，可在人物页学习。"),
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
        list.text(format!("起手物：{} · {}", starter.label_zh(), starter.summary_zh()));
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
        list.note(format!("第 {} 日 · {}", notice.day, notice.message));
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

fn organizations(list: &mut List, state: &State, map: &World, w: &InitialWorld, can_read: bool) {
    let selected = state.selected[Panel::Actions.index()].as_deref();
    if state.picker == Picker::Organizations || selected.and_then(|id| w.organization(id)).is_none() {
        list.heading("选择所在地的组织");
        let mut count = 0;
        for o in w.organizations().filter(|o| w.civic_organization(&o.id).is_some() && w.organization_is_local(o)) {
            offer(list, state, org_name(w, &o.id), "", Request::Select(Panel::Actions, o.id.clone()), false);
            count += 1;
        }
        if count == 0 { list.note("所在地没有可接触的已登记组织；可先前往其他地区。"); }
        return;
    }
    let id = selected.unwrap();
    list.heading(org_name(w, id));
    button(list, "切换组织", Control::Picker(Picker::Organizations));
    if let Some(fulcrum) = w.evaluate_organization_fulcrum(id) {
        list.heading(format!("活跃头目 · {}（{}）", fulcrum.leader_name, fulcrum.leader_title));
        let ltags = fulcrum
            .leader_tags
            .iter()
            .map(|tag| wwo_map_lab::formal_character::traits::trait_label_zh(tag))
            .collect::<Vec<_>>()
            .join(" · ");
        list.note(format!("头目标签：{ltags}"));
        if let Some(p) = fulcrum.preference {
            list.text(format!(
                "4 维偏好 [物质 {} · 权力 {} · 理念 {} · 把柄 {}]",
                p.material, p.power, p.ideology, p.leverage
            ));
        } else {
            list.text(format!("主导倾向：{}（透视底牌或 3 项共振解锁精确值）", fulcrum.dominant_channel));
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
            "标签共振：{} · 门槛 -{}% · 动员 +{}%",
            shared, fulcrum.resonance.threshold_discount_pct, fulcrum.resonance.mobilization_bonus_pct
        ));
        list.note(format!(
            "组织张力：动员 {:.1}% · 摩擦 {:.1}%",
            f32::from(fulcrum.mobilization_bp) / 100.,
            f32::from(fulcrum.friction_bp) / 100.
        ));
        offer(list, state, "杠杆 · 放大动员", "按行动系数与共振放大组织动员推进。", Request::LeverAmplify(id.into()), false);
        offer(list, state, "杠杆 · 压制震荡", "按稳定与隐蔽系数压低组织摩擦风险。", Request::LeverReduce(id.into()), false);
    }
    if !can_read {
        list.note("组织文书行动须能阅读当地书面语，可在人物页学习。");
        return;
    }
    if w.civic_organization(id).is_none() {
        return;
    }
    list.text(format!("组织控制力 {:.1}%", w.organization_control_bps(id, actor(w)) as f32 / 100.));
    character_offer(list, state, w, "公开加入", CharacterAction::Join { organization: id.into(), covert: false });
    character_offer(list, state, w, "秘密渗透", CharacterAction::Join { organization: id.into(), covert: true });
    character_offer(list, state, w, "组织动员", CharacterAction::Organize { organization: id.into() });
    character_offer(list, state, w, "竞选组织领导", CharacterAction::Campaign { organization: id.into() });
    button(list, format!("宣传主张：{} · 点击切换", IDEOLOGY_LABELS[state.ideology]), Control::Ideology((state.ideology + 1) % 5));
    character_offer(list, state, w, "游说修订主张", CharacterAction::Lobby { organization: id.into(), ideology: ideology(state.ideology) });
    if let Some(district) = local_district(w) {
        list.note(format!("办报地区：{}", district_name(map, district)));
        character_offer(list, state, w, "秘密办报", CharacterAction::FoundPress { organization: id.into(), district, ideology: ideology(state.ideology), underground: true, paper_milli: 100 });
    } else { list.disabled("秘密办报", "人物须位于已登记政区"); }
    for paper in w.publications().filter(|p| p.editor == actor(w) && !p.closed) {
        list.text(format!("在办报刊：已出 {} 期 · 下期 {}", paper.issue_count(), super::super::pages::instant(paper.next_issue_minute)));
        list.note(format!("每期用纸 {:.3} 单位，须从市场实购", paper.paper_milli as f64 / 1000.));
    }
}

fn business(list: &mut List, state: &State, w: &InitialWorld) {
    use wwo_map_lab::formal_population::workforce::{production_recipe, production_recipes};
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
    list.text(format!("投入资本 {} 生丁", state.amount));
    list.tabs(vec![("资本 −100".into(), super::super::Control::Operations(Control::Amount(-100)), false),
        ("资本 +100".into(), super::super::Control::Operations(Control::Amount(100)), false)]);
    character_offer(list, state, w, "开设作坊", CharacterAction::FoundWorkshop { name: format!("{title}作坊"), recipe: id.into(), capital: state.amount });
    list.note("资本来自人物现金；费用另计。完成后按现有作坊工艺消耗原料生产。");
    list.text(format!("原料：{}", recipe.inputs.iter().map(|r| names::entity("commodities", &r.commodity_id, false)).collect::<Vec<_>>().join("、")));
    list.text(format!("产品：{}", recipe.outputs.iter().map(|r| names::entity("commodities", &r.commodity_id, false)).collect::<Vec<_>>().join("、")));
    list.button("查看企业与银行信贷", super::super::Control::Open(super::super::Drawer::Finance));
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
            offer(list, state, format!("串联罢工 · {}", district_name(map, district)), "须为当地有劳动合同且未排班的工人。仅登记本人倡议；其他人物的支持不会自动产生。", Request::Challenge(order), true);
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
            let title = format!("{label} · {} 生丁 / {} 天", quote.fee + quote.capital, (quote.duration_minutes + 1439) / 1440);
            let secret=matches!(order,CharacterAction::GatherLeverage{..}|CharacterAction::SubvertTroops{..});
            let detail=if secret {format!("联络费 {} 生丁立即扣除；预留资金 {} 生丁，仅成功时支付。成功率 {:.1}%，报名时暴露度增加 {:.1} 个百分点。失败或取消释放预留资金。",quote.fee,quote.capital,quote.success_bps as f32/100.,quote.exposure as f32/100.)}else{String::new()};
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

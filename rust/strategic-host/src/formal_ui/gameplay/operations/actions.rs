use super::*;
use wwo_map_lab::formal_bootstrap::{character_actions::{ActionOutcome, TRAITS}, regime::{ChallengeKind, ChallengeOutcome}};

pub(super) fn draw(list: &mut List, state: &State, map: &World, w: &InitialWorld, can_read: bool) {
    tabs(list, state, Panel::Actions, &["行动与特质", "组织与舆论", "经商办厂", "秘密斗争"]);
    match state.tabs[Panel::Actions.index()] {
        0 => overview(list, state, w),
        _ if !can_read => list.note("此分栏须能阅读当地书面语，可在人物页学习。"),
        1 => organizations(list, state, map, w),
        2 => business(list, state, w),
        3 => intrigue(list, state, map, w),
        _ => overview(list, state, w),
    }
}

fn overview(list: &mut List, state: &State, w: &InitialWorld) {
    list.person(person_name(w, actor(w)), super::super::BRASS);
    let core_profile = w.character();
    let owned_core = w.character_trait_ids(actor(w));
    let golden_traits: Vec<_> = core_profile.trait_details.iter().filter(|t| t.is_golden_finger).collect();
    if !golden_traits.is_empty() {
        list.heading("破局天赋");
        for t in golden_traits {
            list.text(format!("★ {} — {}", t.label_zh, t.description_zh));
        }
    }
    let regular_traits: Vec<_> = core_profile.trait_details.iter().filter(|t| !t.is_golden_finger).collect();
    if !regular_traits.is_empty() {
        let joined = regular_traits.iter().map(|t| t.label_zh.as_str()).collect::<Vec<_>>().join(" · ");
        list.text(format!("人物特质（{}）：{joined}", regular_traits.len()));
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

    list.heading(format!("特质图谱与研习（共 {} 项）", wwo_character_core::all_traits().len()));
    let cats = wwo_character_core::TraitCategory::ALL;
    let selected_cat_idx = state.trait_category.min(cats.len().saturating_sub(1));
    for chunk in [0..6, 6..cats.len()] {
        list.tabs(chunk.map(|i| {
            let cat = cats[i];
            (cat.label_zh().to_string(), super::super::Control::Operations(Control::TraitCategory(i)), selected_cat_idx == i)
        }).collect());
    }
    let active_cat = cats[selected_cat_idx];
    for def in wwo_character_core::traits_in_category(active_cat) {
        let owned = owned_core.iter().any(|id| id == &def.id);
        let polarity = def.polarity.label_zh();
        let acq = def.acquisition.label_zh();
        if owned {
            list.text(format!("[已拥有] {} · {} · {} — {}", def.label_zh, polarity, acq, def.description_zh));
        } else if def.acquisition == wwo_character_core::TraitAcquisition::Trainable {
            character_offer(list, state, w, format!("研习 · {}（{polarity}）", def.label_zh),
                CharacterAction::TrainCatalogTrait { trait_id: def.id.clone() });
            list.note(&def.description_zh);
        } else {
            list.disabled(format!("{} · {polarity} · {acq}", def.label_zh), &def.description_zh);
        }
    }
}

fn organizations(list: &mut List, state: &State, map: &World, w: &InitialWorld) {
    let selected = state.selected[Panel::Actions.index()].as_deref();
    if state.picker == Picker::Organizations || selected.and_then(|id| w.civic_organization(id)).is_none() {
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
        list.heading("选择作坊生产工艺");
        for recipe in production_recipes().iter().filter(|r| !r.inputs.is_empty() || r.recipe_id == "farm_livestock") {
            offer(list, state, names::entity("recipes", &recipe.recipe_id, false), "", Request::Select(Panel::Actions, recipe.recipe_id.clone()), false);
        }
        return;
    }
    let id = selected.unwrap();
    let recipe = production_recipe(id).unwrap();
    let title = names::entity("recipes", id, false);
    list.heading(&title);
    button(list, "切换生产工艺", Control::Picker(Picker::Recipes));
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
        CharacterAction::Train { .. } => "培养特质", CharacterAction::TrainCatalogTrait { .. } => "研习特质",
        CharacterAction::GatherLeverage{..}=>"搜集把柄",CharacterAction::SubvertTroops{..}=>"策反官兵" }
}

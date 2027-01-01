use super::*;

impl Sheet {
    fn execution_note(&mut self, measure: &Measure) {
        if matches!(measure,Measure::Conference(_)) {
            self.note("只授权本次议事。两会代表分别签署后，取双方认可的较低公开度上限，按各自章程另案追认。原有权属不变。");
        }
        if matches!(measure,Measure::Mandate{..}) {
            self.note("须会员决议通过且受托派系投赞成票。表决次日起生效，表决后第30日失效。代提和代议共用一次授权。");
        }
        if let Measure::Allocate(AllocationChange::KitExecution { resume, .. }) = measure {
            self.note(if *resume {
                "恢复原单须另案落实。届时重核运力报价和空余名额，恢复后重新占用名额。"
            } else {
                "终止决议落实后才释放名额。货物留在实际停运地点，货权与债务保留，已付款不退。"
            });
        }
    }

    pub(super) fn motions(&mut self, w: &InitialWorld, id: &OrgId) {
        let motions = w.organization_motions(id);
        let limited = w.council_access(id) < 75;
        if limited {
            self.note("此处仅列入你有出资方授权的资本议案。");
            self.button("核对出资方及表决份额", Choice::Detail(Page::Weights(Power::Capital)));
        }
        if w.council_member(id, &w.player().id) {
            self.section("发起议事");
            self.options([("章程与人事".into(), detail(Page::CharterList), false),
                ("资源与项目".into(), tab(Tab::Assets), false),
                ("隶属事项".into(), tab(Tab::Hierarchy), false)]);
        }
        for (caption,closed) in [("当前议程",false),("最近结案",true)] {
            self.section(caption);
            let mut any = false;
            for m in motions.iter().rev().filter(|m| m.stage.finished() == closed
                && (!limited || m.basis == Power::Capital)) {
                any = true;
                self.button(format!("第 {} 号    {}    ·    {}", m.number, m.stage.label(),
                    w.measure_name(id, &m.measure)), Choice::Detail(Page::Motion(m.number)));
                let date = if m.stage.open() { format!("{} 表决", date(m.decide)) }
                    else if let Some(day) = m.closed { format!("{} 结案", date(day)) }
                    else if limited && m.project.is_some() && matches!(&m.measure, Measure::Allocate(AllocationChange::KitExecution { .. })) {
                        "决议落实中".into()
                    } else if let Some(serial) = m.project { format!("项目 {serial} 履约中") }
                    else if w.clock().current_day() < m.implementation_day() {
                        format!("条款公布中，{} 生效", date(m.implementation_day()))
                    } else { format!("等待启动条件，最迟 {} 当日启动", date(m.deadline)) };
                self.note(format!("{}提出    ·    依{}权    ·    {date}", w.faction_name(id,m.sponsor), m.basis.label()));
            }
            if !any { self.note(if closed { "尚无结案记录。" } else { "当前无待处理议案，日常业务照常进行。" }); }
        }
    }

    pub(super) fn issue(&mut self, w: &InitialWorld, id: &OrgId, row: &Org, measure: Measure) {
        self.section("拟办事项");
        self.text(w.measure_name(id,&measure));
        self.execution_note(&measure);
        let actor = &w.player().id;
        let basis = match w.measure_basis(id,&measure) {
            Ok(basis) => basis,
            Err(e) => { self.note(e.to_string()); return; }
        };
        self.button(format!("核对{}权主体", basis.label()), Choice::Detail(Page::Weights(basis)));
        if !matches!(&measure, Measure::Allocate(AllocationChange::KitExecution { .. })) && w.may_order(id,&measure) {
            self.section("行政权限");
            self.confirm("以现任职权下令", Decision::Issue(measure.clone()));
        }
        if !w.council_member(id, actor) {
            if !w.may_order(id,&measure) { self.note("本人无权在此下令或代表派系提案。"); }
            return;
        }
        self.section("派系提案");
        if let Measure::Revoke(n) = &measure {
            if let Some(m) = w.organization_motions(id).iter().find(|m| m.number == *n) {
                self.note(format!("原案最早 {} 落实。撤销仅约束届时未结事项，已付款和已发运部分按原合同处理。", date(m.implementation_day())));
            }
        }
        let mut any = false;
        let mut reason = String::new();
        for slot in 0..row.factions().len() {
            let day = match w.proposal_schedule(id, slot, &measure) {
                Err(e) => { reason = e.to_string(); continue; }
                Ok(day) => day,
            };
            let name = w.faction_name(id,slot);
            if w.represents_faction(id,slot,actor) {
                self.confirm(format!("代表{name}提出    ·    {} 表决", date(day)), Decision::Sponsor(slot,measure.clone()));
            } else {
                self.talk_button(&format!("争取{name}代提    ·    {} 表决", date(day)),slot,Request::Sponsorship(measure.clone()));
            }
            any = true;
        }
        if !any { self.note(reason); }
        else {
            self.note("派系接受后进入正式议程。竞争方案同日表决，通过后自动落实。");
        }
    }

    pub(super) fn motion(&mut self, w: &InitialWorld, id: &OrgId, n: u64) {
        let Some(m) = w.organization_motions(id).iter().find(|m| m.number == n) else {
            self.note("该案已归入历史。"); return;
        };
        self.section(format!("第 {n} 号    ·    {}", m.stage.label()));
        self.text(w.measure_name(id,&m.measure));
        self.execution_note(&m.measure);
        self.fact("提案派系", format!("{}   ·   按{}权表决", w.faction_name(id,m.sponsor), m.basis.label()));
        self.fact("日程", format!("起草 {}   审议 {}   决定 {}", date(m.opened), date(m.review_day()), date(m.decide)));
        self.note(m.note.clone());
        if m.secret_ballot() {self.note("秘密票 · 按本会派系票重、原出席门槛及否决权计票。仅公示合计，不可交易支持票。");}
        if matches!(m.measure,Measure::Conference(_)) && !m.stage.finished() {
            self.fact("联席授权期限",format!("{} 生效，{} 失效",date(m.implementation_day()),date(m.deadline)));
            if let Some(label)=w.conference_signature(id,n) {self.confirm(label,Decision::Conference(n));}
        }
        if matches!(m.measure,Measure::Mandate{..}) && !m.stage.finished() {
            self.fact("单项授权期限",format!("{} 生效，{} 失效",date(m.implementation_day()),date(m.deadline)));
            for (action,label) in w.mandate_actions(id,n) {
                self.confirm(label,Decision::Mandate(n,action));
            }
        }
        if m.stage.open() {
            let majority = if w.requires_supermajority(id, &m.measure) {
                "支持须达全部票权的三分之二"
            } else { "至少半数出席，支持须超过反对" };
            self.text(format!("{majority}。弃权计入出席，中立不计。有权者主动否决即不通过。"));
            if let Measure::Revoke(prior) = &m.measure {
                self.note("撤销案通过即生效。其间原案照常执行，已支付和在途的合同仍须结算。");
                self.button("查看原决定", Choice::Detail(Page::Motion(*prior)));
            }
            if w.collective_designation_vote(id, m.basis, &m.measure) {
                if let Some((voter, _)) = w.measure_voters(id, m.basis, &m.measure).first() {
                    self.fact("补指定表决权", format!("{}一票。代理人无个人指定权。", w.principal_name(id, voter)));
                } else { self.note("指挥权暂时无法行使，代理人无个人指定权。"); }
            } else {
                self.button("查看表决主体及份额", Choice::Detail(Page::Weights(m.basis)));
            }
            for stance in w.current_instructions(id, n) {
                self.fact(w.voter_name(id, m.basis, &stance.principal), stance.ballot.label());
            }
            if m.stage == Stage::Review {
                let voices = w.motion_voices(id, m);
                if voices.is_empty() { self.note("本人没有本案表决授权。"); }
                for (person, weight) in voices {
                    self.section(format!("{}  ·  权重 {weight}", w.principal_name(id, &person)));
                    let recorded = w.own_instruction(id, n, &person);
                    if let Some(vote) = w.own_ballot_preview(id, n, &person) {
                        if recorded.is_none() {
                            let hint = if matches!(&person, Principal::Person(_)) {
                                "本人未表态视为中立，不计出席。".to_owned()
                            } else {
                                format!("未代为表态时由该主体决定。当前预计{}。", vote.label())
                            };
                            self.note(hint);
                        } else if recorded.is_some_and(|(_, pledged)| pledged) {
                            self.note("该主体已按协议承诺支持，不能重复许诺或改票。");
                        }
                    }
                    let options = Ballot::ALL.into_iter().map(|v| {
                        let selected = recorded.is_some_and(|(vote, _)| vote == v);
                        let allowed = w.may_cast_ballot(id, n, &person, v);
                        let choice = if allowed && !selected {
                            detail(Page::Confirm(Decision::Vote(n,person.clone(),v)))
                        } else { None };
                        (v.label().to_owned(), choice, selected)
                    });
                    self.options(options);
                }
                if w.council_member(id,&w.player().id) {
                    let current = w.participation(id,&w.player().id).support;
                    let preferred = current.unwrap_or(m.sponsor);
                    let request = Request::Endorsement(n);
                    let count = w.organization_registry().get(id).map_or(0, |r| r.factions().len());
                    // A representative might already control every voice of
                    // their own faction. Other authorized parties can still negotiate.
                    let first = std::iter::once(preferred).chain((0..count).filter(|&s| s != preferred))
                        .find_map(|slot| w.council_partners(id,slot,&request).into_iter().next()
                            .map(|partner| (slot, partner)));
                    if let Some((slot, partner)) = first {
                        let mut proposal = Negotiation { counterpart: partner, faction: slot, request,
                            return_vote: None, days: 0, dues: 0 };
                        if current == Some(slot) && w.accepts_faction_terms(id, &proposal) { proposal.days = 28; }
                        self.button("协商支持票",Choice::Detail(Page::Talk(proposal)));
                    }
                }
            }
        } else {
            self.section("决定时的有效票权");
            let t = m.tally;
            self.text(format!("支持 {}    反对 {}    弃权 {}    中立 {}    否决 {}",
                t.support,t.oppose,t.abstain,t.neutral,t.veto));
            if w.council_access(id) >= 75 {
                for (slot, vote) in m.faction_votes.iter().enumerate() {
                    if let Some(v) = vote {
                        self.fact(w.voter_name(id, m.basis, &Principal::Faction(slot)), v.label());
                    }
                }
            }
            if let Some(day) = m.closed {
                self.fact("结案", date(day));
            }
            if m.stage.binding() {
                if let Some(serial) = m.project {
                    if w.council_access(id) >= 75 || !matches!(&m.measure, Measure::Allocate(AllocationChange::KitExecution { .. })) {
                        self.fact("执行流水", format!("第 {serial} 号"));
                    }
                    if let Measure::Allocate(c) = &m.measure {
                        if w.council_access(id) >= 75 {
                            self.button("核对执行项目", Choice::Detail(Page::Item(c.item().into())));
                        }
                    }
                } else {
                    self.fact("执行期", format!("最早 {} 启动    期限 {}",date(m.implementation_day()),date(m.deadline)));
                }
                if w.council_member(id,&w.player().id) && !matches!(m.measure,Measure::Revoke(_)) {
                    let repeal = Measure::Revoke(n);
                    if w.may_order(id, &repeal) || w.proposal_schedule(id, 0, &repeal).is_ok() {
                        self.button("另案申请撤销", Choice::Detail(Page::Issue(repeal)));
                    } else if let Err(e) = w.proposal_schedule(id, 0, &repeal) {
                        self.note(e.to_string());
                    }
                }
            }
        }
    }

    pub(super) fn talk_button(&mut self, label: &str, slot: usize, request: Request) {
        self.button(label, Choice::Detail(Page::Talk(Negotiation {
            counterpart: Principal::Faction(slot), faction: slot, request, return_vote: None, days: 28, dues: 0,
        })));
    }

    fn request_text(w: &InitialWorld, id: &OrgId, offer: &Negotiation) -> String {
        let faction = w.faction_name(id,offer.faction);
        match &offer.request {
            Request::Representation => format!("代表{faction}九十日"),
            Request::Sponsorship(m) => format!("由{faction}代提   ·   {}",w.measure_name(id,m)),
            Request::Endorsement(n) => format!("支持第 {n} 号议案"),
        }
    }

    pub(super) fn offer(&mut self, w: &InitialWorld, id: &OrgId, row: &Org, offer: Negotiation) {
        self.section(Self::request_text(w,id,&offer));
        if matches!(offer.request, Request::Endorsement(_)) {
            self.options((0..row.factions().len()).map(|i| {
                let mut next = offer.clone();
                next.faction = i;
                let partner = w.council_partners(id,i,&offer.request).into_iter().next();
                let choice = partner.map(|p| {
                    next.counterpart = p;
                    next.return_vote = None;
                    if !w.accepts_faction_terms(id, &next) { next.days = 0; }
                    if !w.accepts_council_dues(id, &next) { next.dues = 0; }
                    Choice::Terms(next)
                });
                (w.faction_name(id,i).into(),choice,i == offer.faction)
            }));
        }
        let partners = w.council_partners(id,offer.faction,&offer.request);
        for group in partners.chunks(3) {
            self.options(group.iter().map(|p| {
                let mut next = offer.clone(); next.counterpart = p.clone();
                if *p != offer.counterpart { next.return_vote = None; }
                if !w.accepts_faction_terms(id, &next) { next.days = 0; }
                if !w.accepts_council_dues(id, &next) { next.dues = 0; }
                let level = match p { Principal::Person(_) => "人物", Principal::Faction(_) => "派系",
                    Principal::Organization(_) => "组织" };
                (format!("{level} · {}",w.principal_name(id,p)),Some(Choice::Terms(next)),*p == offer.counterpart)
            }));
        }
        let quote = w.assess_council_offer(id,&offer);
        if w.accepts_faction_terms(id, &offer) {
            if let Ok(assessment) = &quote {
                self.fact("支持承诺", if offer.days == 0 { "本次不追加支持期限".into() }
                    else { format!("追加 {} 日    ·    {} 到期",offer.days, date(assessment.expires)) });
                if let Some(limit) = assessment.support_limit.filter(|_| offer.days > 0) {
                    self.note(format!("现资格至 {}，新增支持仅计价 {} 日。承诺不续籍，离籍停计，复籍仍受原约约束。",
                        date(limit), assessment.credited_days));
                }
            } else { self.note("追加支持期限"); }
            self.options([0,14,28,56,90].map(|days| {
                let next = Negotiation { days, ..offer.clone() };
                (format!("{days} 日"),Some(Choice::Terms(next)),days == offer.days)
            }));
        } else { self.note("对方与该派无代表或入派关系，不能用支持期限交换。"); }
        if matches!(offer.request, Request::Endorsement(_)) {
            let choices = w.reciprocal_choices(id, &offer);
            if !choices.is_empty() || offer.return_vote.is_some() {
                self.section("以另一案的支持票交换");
                for (n, p) in choices {
                    let Some(m) = w.organization_motions(id).iter().find(|m| m.number == n) else { continue };
                    let label = format!("{}支持第 {n} 案   ·   {}",w.voter_name(id, m.basis, &p),w.measure_name(id,&m.measure));
                    let chosen = offer.return_vote.as_ref().is_some_and(|(i, v)| *i == n && *v == p);
                    let mut next = offer.clone();
                    next.return_vote = (!chosen).then_some((n, p));
                    self.options([(label, Some(Choice::Terms(next)), chosen)]);
                }
                if offer.return_vote.is_some() {
                    self.button("移除回报票，继续协商", Choice::Terms(Negotiation {return_vote: None, ..offer.clone()}));
                }
                self.button("拒绝本次交换并返回", Choice::DeclineExchange);
                self.note("未签不缴费，不登记新票。原有指示和协议有效，未指示的派系自行表决。");
            }
        }
        if w.accepts_council_dues(id, &offer) {
            self.fact("本人缴入会费账户",w.organization_currency(id.as_str()).amount(offer.dues));
            self.options([0,5,15,30,60].map(|dues| {
                let next = Negotiation { dues, ..offer.clone() };
                (w.organization_currency(id.as_str()).amount(dues),Some(Choice::Terms(next)),dues == offer.dues)
            }));
        }
        match quote {
            Err(e) => {
                self.text(e.to_string());
                if w.participation(id,&w.player().id).support != Some(offer.faction) {
                    self.button("查看本人支持立场", Choice::Section(Tab::Factions));
                }
            }
            Ok(q) => {
                self.rows.push(Line::Scale(q.scale,q.offered,q.asked,q.accepted));
                if q.accepted { self.confirm("按当前条件达成协议", Decision::Agree(offer)); }
                else {
                    let replies = w.counteroffers(id, &offer);
                    if replies.is_empty() { self.note("对方暂不接受。可重新组合条件。"); }
                    for reply in replies {
                        let term = if offer.days != reply.days { format!("支持 {} 日", reply.days) }
                            else { format!("会费 {}", w.organization_currency(id.as_str()).amount(reply.dues)) };
                        self.button(format!("查看对方还价    ·    {term}"), Choice::Terms(reply));
                    }
                }
                self.note(q.reasons.join("    ·    "));
            }
        }
    }

    pub(super) fn confirmation(&mut self, w: &InitialWorld, id: &OrgId, action: Decision) {
        let personal = action.personal_work_title().is_some();
        self.section(if personal { "核对本人工作安排" } else { "核对授权和事项" });
        self.fact("办理人物", w.principal_name(id, &Principal::Person(w.player().id.clone())));
        if !personal { self.fact("办理组织", w.council_name(id)); }
        if matches!(&action, Decision::ApplyDock(..) | Decision::CancelDock(_)) {
            self.fact("卸货雇主", w.council_name(id));
        }
        match &action {
            Decision::Leave => self.text("退出本会并解除相应派系授权。"),
            Decision::Partnership(amount) => self.text(format!("个人向企业实缴 {}，按当前合伙条件登记。",
                w.organization_currency(id.as_str()).amount(*amount))),
            Decision::ApplyDock(day, wage) => {
                self.text(format!("报名 {} 23:00 至午夜的卸货班。每人 1 小时，时薪 {}，工资于 {} 到期。",
                    date(*day - 1), w.organization_currency(id.as_str()).amount(*wage), date(*day + 1)));
                self.note("报名不收款。23 时前可撤回。录用后须留在当地，按实际卸货工时计薪。");
            }
            Decision::CancelDock(day) => {
                self.text(format!("撤回 {} 23:00 的卸货班报名。", date(*day - 1)));
            }
            Decision::ApplyFactory(site, operator, start) => {
                let Some((_, _, name, _, _, None)) = w.local_factory_shifts().into_iter()
                    .find(|r| r.0 == *site && r.1 == *operator && r.3 == *start) else {
                    self.note("招工条件已变，请返回重选。");
                    return;
                };
                self.fact("工厂", name);
                if let Ok(key) = OrgId::new(operator) { self.fact("雇主", w.council_name(&key)); }
                self.text(format!("{} {} 时至午夜。报名占用当日工作安排，开班前可撤回。须留在本区，落选或停工无工资。",
                    date(*start/1440), *start%1440/60));
                self.note(w.factory_pay_reference(site, operator));
            }
            Decision::CancelFactory(site, start) => {
                let Some((_, name, operator, _)) = w.my_factory_booking()
                    .filter(|(s, _, _, t)| *s == site.as_str() && t == start) else {
                    self.note("报名记录已变，请返回重选。");
                    return;
                };
                if name != site.as_str() { self.fact("工厂", name); }
                if let Ok(key) = OrgId::new(operator) { self.fact("雇主", w.council_name(&key)); }
                self.text(format!("撤回 {} {} 时的工厂报名，本班不再计薪。", date(*start/1440), *start%1440/60));
            }
            Decision::LeaveFactory(operator) => {
                if !w.my_factory_employer().is_some_and(|(current, _)| current == operator.as_str()) {
                    self.note("在职记录已变，请返回重选。");
                    return;
                }
                if let Ok(key) = OrgId::new(operator) { self.fact("离开雇主", w.council_name(&key)); }
                self.text("立即终止工厂职工资格。若无其他成员身份，原派系支持、成员资格及相关授权一并失效。已挣工资与未清债权保留。");
            }
            Decision::ReturnMandate(slot, mandate) => {
                if w.returnable_faction_mandate(id, *slot) != Some(*mandate) {
                    self.note("代表授权已变，请返回派系页核对。");
                    return;
                }
                self.fact("交还代表权", w.faction_name(id, *slot));
                self.fact("原授权到期", date(mandate.0));
                self.text("立即停止代表本派提案、投票，撤下本人凭此授权作出的未锁定投票指示。");
                self.note("会籍、派籍、派龄和实绩保留。已签支持承诺和交换票仍有效，已付费用不退。");
            }
            Decision::Chair(i) => self.text(format!("按当前成员支持和任内实绩申请领导{}。",w.faction_name(id,*i))),
            Decision::Office(cmd) => {
                self.fact("职务命令",cmd.label());
                if let Some(p) = cmd.target() { self.fact("任职主体",w.principal_name(id,p)); }
                self.note("职务所附权力随任职转移，已有章程和产权另按原登记。");
            }
            Decision::Constitution(cmd) => self.text(cmd.label()),
            Decision::Credential(bloc, grant) => {
                self.fact("议会资格", if *grant { "签发" } else { "撤回" });
                self.fact("在册分会", w.council_name(bloc));
                self.note("资格决定不增发选票，不改变现行税收和法令。");
            }
            Decision::Issue(m) => {
                self.fact("行政命令",w.measure_name(id,m));
                self.note("立即依现任权限办理。已结清的支付和交付予以保留。");
            }
            Decision::LaborEntry(q) => {
                if w.labor_entry(id.as_str()).as_ref()!=Some(q) {self.note("入会条件已变更。");return;}
                self.fact("本人一次入会费", w.organization_currency(id.as_str()).amount(q.2));
                self.text(format!("雇主 {} · 班末 {} 分钟 · 第 {} 日有效",q.0,q.1,q.3));
                self.note("本地厂班按实薪和生活缺口登记。非管理合同岗须近七日有本岗实薪。本人付款，未签谈判、罢工或投保。");
            }
            Decision::GuestAuthor(key)=>{
                let Some((_,label))=w.guest_author_choice(id.as_str()).filter(|(k,_)|k==key) else {self.note("接待或纸价已变化");return;};
                self.text(label);
                self.note("稿纸付款后不退。今晚须本会已掌握文化交流，并有能读原作的导师、学员和额外一小时，方能加练。");
            }
            Decision::Liaison(key)=>{
                let Some((_,label))=w.liaison_choices(id.as_str()).into_iter().find(|(k,_)|k==key) else{self.note("军令或纸价已变。");return;};
                self.text(label);
                self.note("本会即付即领。军费、补给、电力和电台均由军方另核。改令、失联或未排上值班不退会款。");
            }
            Decision::PoolCover(q) => {
                if w.pooled_application(id).as_ref()!=Some(q){self.note("条款已变化。");return;}
                self.text(q.label());
                self.note("本人在岗参保，原厂破产解约后三日按口粮缺口、实薪补差。工会原额用尽才动用异业工人保证金。旧债、养老和原保单不转移。未用余额解冻。");
            }
            Decision::IncomeCover(q) => {
                if w.income_application(id).as_ref()!=Some(q){self.note("本厂在册、工资或会费发生变化。");return;}
                self.text(format!("决议 #{} · 厂址 {} · 雇主 {} · 班薪 {} 分 · 预留 {} 分",q.0,q.1,q.2,q.4,q.5));
                self.note(format!("{} 授权届满，须留足三日。原厂破产解约后按实名库存、口粮和现金补差，日限一班实薪。离职、复工或自然到期不赔。",date(q.6)));
            }
            Decision::Consumer(n,a,label) => {
                if !w.consumer_choices(id).contains(&(*n,*a,label.clone())){self.note("份额、现价或授权已变。");return;}
                self.text(label.clone());
                self.note("受托签购前可退股。整单按人等分，尾差按账户顺序。只留同店当日实得折让，未用本金立即解冻。过半可提前返还，否则到期清算。");
            }
            Decision::Pension(n,a,label) => {
                if !w.pension_choices(id).iter().any(|(k,b,t)|k==n && b==a && t==label){self.note("本人资格或可用余额已变更。");return;}
                self.text(label.clone());
                self.note("个人实薪 1%（最低一分），工会等额配补，均留本人账户。四周一期，不自动续。满四周可退出本期自缴部分。65 岁起月初按缴存顺序每月解冻一期。死亡余额纳入遗产。");
            }
            Decision::InjuryCover(q) => {
                if w.injury_application(id).as_ref()!=Some(q){self.note("授权、会费余额或岗位已变更。");return;}
                self.text(format!("决议 #{} · 雇主 {} · 岗位 {} · 工会预留 {} 分",q.0,q.2,q.1,q.3));
                self.note(format!("{} 前，限本人签后原岗实际受伤且生还一次。离岗、退会或到期释放未用款。不另收个人款。",date(q.4)));
            }
            Decision::Settlement(_,_,label) => {
                self.text(label.clone());
                self.note("仅本国有权签署者可确认。申请与认购各审一次预算，未成交不划款，实付后按原国债程序还本付息。");
            }
            Decision::DisclosureAppeal(n) => {
                let Some((_,label))=w.disclosure_appeals(id).into_iter().find(|q|q.0==*n) else {self.note("权限或原决定已变化。");return;};
                self.text(label);
                self.note("本人签名，仅代表本人。按现行授权即时复核。成立后终止原案，停止每日重试。已落实事项不受影响。");
            }
            Decision::WageTerms(n) => {
                let Some((_,label))=w.wage_signatures(id).into_iter().find(|q|q.0==*n) else {self.note("谈判条件已变更。");return;};
                self.text(label);
                self.note("签约次日起三日内、授权到期前的首个合格新班。按原工资全额实付后仍有的生活差额或议决的同岗降薪差额给付，限签约时本厂在册会员。未用款解冻。");
            }
            Decision::Conference(n) => {
                let Some(label)=w.conference_signature(id,*n) else {self.note("代表或授权已变更");return;};
                self.text(label);
                self.note("限本次联席。双方均需另案追认，不转移票数、财产或隶属关系。");
            }
            Decision::Mandate(n,action) => {
                let Some((_,label))=w.mandate_actions(id,*n).into_iter().find(|(a,_)|a==action) else {
                    self.note("授权或议案已变更，请返回议程。");
                    return;
                };
                self.fact("单项委任",format!("第 {n} 号"));
                self.text(label);
                self.note("本次用印后委任结束。代议仅供派系参考，不增票、不修改已签指示。");
            }
            Decision::Sponsor(i,m) => {
                self.fact("提案派系", w.faction_name(id,*i));
                self.text(w.measure_name(id,m));
                self.execution_note(m);
                self.note("交付起草，按表决当日有效资格决定。");
            }
            Decision::Agree(terms) => {
                self.fact("协商对象", w.principal_name(id,&terms.counterpart));
                self.text(Self::request_text(w,id,terms));
                if let Request::Sponsorship(m) = &terms.request { self.execution_note(m); }
                if let Some((n, p)) = &terms.return_vote {
                    self.fact("我方承诺", format!("{}支持第 {n} 案", w.principal_name(id, p)));
                    if let Some(m) = w.organization_motions(id).iter().find(|m| m.number == *n) {
                        self.text(w.measure_name(id, &m.measure));
                    }
                    self.note("双方立即登记，不可单方改票。各案仍按表决日有效权利计票。");
                }
                if terms.days > 0 { self.fact("追加支持",format!("{} 日", terms.days)); }
                if terms.dues > 0 {
                    self.fact("向组织缴付",w.organization_currency(id.as_str()).amount(terms.dues));
                }
                if let Ok(q) = w.assess_council_offer(id,terms) {
                    if let Some(limit) = q.support_limit.filter(|_| terms.days > 0) {
                        self.note(format!("现资格至 {}，计价 {} 日。承诺至 {}，复籍仍须履约。",
                            date(limit), q.credited_days, date(q.expires)));
                    }
                    let action = if terms.dues > 0 { "登记承诺并即时入账" } else { "登记承诺，无现金支付" };
                    self.note(format!("对方估价 {:.1}，要求 {:.1}。成交后{action}。",q.offered,q.asked));
                }
            }
            Decision::Vote(n,p,v) => {
                self.fact("表决主体",w.principal_name(id,p));
                if let Some(m) = w.organization_motions(id).iter().find(|m| m.number == *n) {
                    self.execution_note(&m.measure);
                }
                self.text(format!("对第 {n} 号议案登记{}。",v.label()));
            }
        }
        self.button("确认办理",Choice::Commit(action));
    }
}

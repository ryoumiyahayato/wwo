use super::*;

mod deliberation;
mod economy;

fn detail(p: Page) -> Option<Choice> { Some(Choice::Detail(p)) }
fn tab(t: Tab) -> Option<Choice> { Some(Choice::Section(t)) }
fn issue(m: Measure) -> Option<Choice> { detail(Page::Issue(m)) }

impl Sheet {
    pub(super) fn application(&mut self, w: &InitialWorld, form: AssociationForm, fee: i64) {
        self.title = "本地组织发起书".into();
        self.identity = format!("本人签名  ·  {}", date(w.clock().current_day()));
        let currency = w.local_currency();
        self.options(AssociationForm::ALL.map(|f|
            (f.label().into(), Some(Choice::Draft(f, fee)), f == form)));
        self.fact("本人可用现金", currency.amount(w.balance().map_or(0, |b| b.available)));
        self.options(AssociationForm::FEES.map(|n|
            (currency.amount(n), Some(Choice::Draft(form, n)), fee == n)));
        match w.association_application(form, fee) {
            Ok(app) => {
                self.fact("组织名称", app.name());
                self.fact(app.jurisdiction(), if app.public_registration() { "公开活动" } else { "限内部活动及刊发公报" });
                let [duty, tax, labour, spending] = app.program().map(|v| format!("{:.2}%", f64::from(v)/100.0));
                self.fact("创会政纲", format!("关税 {duty}   国内税 {tax}"));
                self.fact("政策目标", format!("劳工保护 {labour}   公共支出 {spending}"));
                self.note("本人发起并首任协调人。会费归本会基金。政纲由派系提案修订，政府税率另行表决。");
                self.button(format!("签署并缴纳入会费  ·  {}", currency.amount(app.fee())), Choice::Sign(app));
            }
            Err(err) => self.note(err.to_string()),
        }
    }

    pub(super) fn populate(&mut self, w: &InitialWorld, id: &OrgId, row: &Org, page: Page) {
        let access = w.council_access(id);
        let minimum = match &page {
            Page::Main(Tab::Summary | Tab::Charter) | Page::FactoryWork => 1,
            Page::Main(Tab::Factions | Tab::Hierarchy | Tab::Assets) => 50,
            Page::Main(Tab::Motions) | Page::Motion(_) | Page::Weights(_) | Page::Item(_) | Page::Projects(_) => 75,
            Page::Confirm(Decision::Partnership(_) | Decision::ApplyDock(..) | Decision::CancelDock(_)
                | Decision::ApplyFactory(..) | Decision::CancelFactory(..) | Decision::LeaveFactory(_)) => 1,
            _ => 75,
        };
        let capital = access < 75 && w.has_capital_mandate(id);
        let entitled = capital && match &page {
            Page::Main(Tab::Motions) | Page::Weights(Power::Capital) => true,
            Page::Motion(n) | Page::Confirm(Decision::Vote(n, _, _)) => w.organization_motions(id)
                .iter().any(|m| m.number == *n && m.basis == Power::Capital),
            _ => false,
        };
        if access < minimum && !entitled {
            self.section("阅览权限");
            self.text(format!("本组织公开度为 {}%，此页需要 {minimum}% 或相应的内部身份。",
                row.charter().openness.get()));
            if capital {
                self.note("现有出资方授权可查阅资本议案。经营账目和其他内部事务仍按章程开放。");
                self.button("查阅出资方议程", Choice::Section(Tab::Motions));
            }
            if access > 0 { self.button("查看公开登记", Choice::Section(Tab::Summary)); }
            return;
        }
        match page {
            Page::Main(Tab::Summary) => self.summary(w, id, row),
            Page::Main(Tab::Charter) => self.charter(w, id, row),
            Page::Main(Tab::Factions) => self.factions(w, id, row),
            Page::Main(Tab::Assets) => self.assets(w, id, access >= 75),
            Page::Projects(filter) => self.projects(w, id, filter),
            Page::Main(Tab::Motions) => self.motions(w, id),
            Page::Main(Tab::Hierarchy) => self.hierarchy(w, id, row),
            Page::Weights(p) => self.weights(w, id, p),
            Page::Item(key) => self.item(w, id, key),
            Page::Journal => self.journal(w, id),
            Page::FactoryWork => self.factory_work(w),
            Page::Motion(n) => self.motion(w, id, n),
            Page::Issue(m) => self.issue(w, id, row, m),
            Page::Talk(offer) => self.offer(w, id, row, offer),
            Page::Agreements => {
                self.section("本人在本组织达成的协议");
                for (heading, terms, link) in w.my_council_agreements(id) {
                    self.section(heading);
                    for line in terms.split("    ·    ") { self.text(line); }
                    if let Some(n) = link {
                        self.button(format!("查阅第 {n} 号议案"), Choice::Detail(Page::Motion(n)));
                    }
                }
                self.note("保留履行中的协议和近期记录。代表资格以当前授权为准。");
            }
            Page::Confirm(action) => self.confirmation(w, id, action),
            Page::CharterList => self.amend(w, id),
            Page::OfficeList => self.offices(w, id),
            Page::Constitution => self.constitution(w, id),
        }
    }

    fn factory_work(&mut self, w: &InitialWorld) {
        let now = w.clock().snapshot().total_minutes;
        if let Some((operator, until)) = w.my_factory_employer() {
            if let Ok(id) = OrgId::new(operator) {
                self.button(format!("在职 · {} · 查看雇主", w.council_name(&id)), Choice::Visit(id));
            }
            self.note(format!("在职至 {} 零时，续班按实做延长。", date(until/1440)));
            if w.my_factory_booking().is_none() {
                self.confirm("离职并保留未结工资", Decision::LeaveFactory(operator.into()));
            }
        }
        if let Some((site, plant, operator, start)) = w.my_factory_booking() {
            let name = OrgId::new(operator).ok().map(|id| w.council_name(&id)).unwrap_or_default();
            self.section(format!("{plant} · {name} · {} 时至午夜", start%1440/60));
            if start > now { self.confirm("撤回工厂报名", Decision::CancelFactory(site.into(),start)); }
            else { self.note("已开班，午夜按实际生产结算。"); }
        }
        let history = w.factory_pay_history();
        if history.is_empty() {
            self.note("本人暂无工厂出勤和工资记录。");
        } else {
            self.section("本人出勤与工资");
            self.note("列出近七日和更早未清的欠薪。分摊余量留待同一市场、同一雇主的同类工资再分，不计入欠薪。");
            for line in history { self.text(line); }
        }
        if w.my_factory_booking().is_some() { return; }
        self.section("本区工厂普通班");
        self.note("报名占用当日工作安排，须留在本区，开班前可撤回。落选、停工无工资。实做后在职三日，可支持派系。工资随原班结算，未付部分保留。");
        let shifts = w.local_factory_shifts();
        if shifts.is_empty() { self.note(w.empty_factory_notice()); }
        for (site, operator, name, start, posts, reason) in shifts {
            let org = OrgId::new(&operator).ok().map(|id| w.council_name(&id)).unwrap_or_default();
            if posts > 0 { self.text(format!("{name} · 雇主 {org} · 最多 {posts} 席")); }
            else { self.text(format!("{name} · 雇主 {org}")); }
            if let Some(reason) = reason { self.note(reason); }
            else {
                self.note(w.factory_pay_reference(&site, &operator));
                self.confirm(format!("报名 · {} 时起 · {} 小时", start%1440/60, 24-start%1440/60),
                    Decision::ApplyFactory(site, operator, start));
            }
        }
    }

    fn summary(&mut self, w: &InitialWorld, id: &OrgId, row: &Org) {
        let raw = id.as_str();
        let actor = &w.player().id;
        let book = w.organization_registry();
        let role = w.council_role(id);
        self.section("本人身份");
        self.fact(w.principal_name(id, &Principal::Person(actor.clone())), role);
        for line in w.local_reading_lines(id.as_str()) { self.text(line); }
        if let Some((key,label))=w.guest_author_choice(raw){self.confirm(label,Decision::GuestAuthor(key));}
        for (key,label) in w.liaison_choices(raw){self.confirm(label,Decision::Liaison(key));}
        if let Some(q)=w.pooled_application(id){self.confirm(q.label(),Decision::PoolCover(q));}
        if let Some(q)=w.income_application(id){
            self.confirm(format!("本人申请失业保障 · 预留 {} 分",q.5),Decision::IncomeCover(q));
        }
        if let Some(line)=w.pension_statement(){self.text(line);}
        for (n,a,label) in w.consumer_choices(id){
            self.confirm(label.clone(),Decision::Consumer(n,a,label));
        }
        for (n,a,label) in w.pension_choices(id){
            self.confirm(label.clone(),Decision::Pension(n,a,label));
        }
        if let Some(q)=w.injury_application(id){
            self.confirm(format!("本人申请工伤互助 · 预留 {} 分",q.3),Decision::InjuryCover(q));
        }
        for (ticket,action,label) in w.settlement_choices(id.as_str()){
            self.confirm(label.clone(),Decision::Settlement(ticket,action,label));
        }
        for (n,label) in w.disclosure_appeals(id){self.confirm(label,Decision::DisclosureAppeal(n));}
        for (n,label) in w.wage_signatures(id){self.confirm(label,Decision::WageTerms(n));}
        for line in w.member_audit_lines(id) { self.text(line); }
        if w.domiciled_elector(id, actor) {
            self.note("按成年居民的登记住所确认选民身份。可支持派系，取得代表席后可由派系提名参选。迁出辖区后失去本地资格。");
        }
        if let Some(q)=w.labor_entry(raw) {
            self.confirm(format!("签署入会  ·  {}",w.organization_currency(raw).amount(q.2)), Decision::LaborEntry(q));
        } else if w.can_join_local_association(raw) {
            self.button("登记加入本会", Choice::Enroll);
            self.note("普通会员可阅卷、支持派系并提出协商请求。");
        } else if let Some(amount) = w.organization_partnership_offer(raw) {
            self.confirm(format!("申请合伙出资  ·  {}", w.organization_currency(raw).amount(amount)),
                Decision::Partnership(amount));
        } else if w.council_member(id, actor) {
            let affiliation = w.my_faction_standing(id).unwrap_or_else(|| "尚未加入派系".into());
            self.fact("派系关系", affiliation);
            self.options([("参与派系".into(), tab(Tab::Factions), false),
                ("查看议程".into(), tab(Tab::Motions), false)]);
        } else {
            self.note("当前为公开阅览。任职、入会和出资条件由组织分别确定。");
        }
        if let Some(firm) = w.organization(raw).and_then(|o| o.firm.as_deref()) {
            if w.player_retrofit_operator(firm).is_some() {
                self.fact("工厂权限", "可办理设备改装，签购前须复核条件");
            } else if w.player_factory_operator(firm).is_some() {
                self.fact("工厂权限", "可查生产账，当前不开放设备改装");
            } else if w.council_access(id) >= 75 && w.industrial_plants().any(|(p, _)| p.firm() == firm) {
                self.note("本人无可用的工厂签字权。上工与持股均不自动取得经营权，设备改装须由现经营方授权。");
            }
        }
        self.button("本人所在区的工厂班次与工资", Choice::Detail(Page::FactoryWork));
        if let Some(offer) = w.dock_work_offer(raw) {
            self.section("到站卸货班");
            self.fact("上工", format!("{} 23:00 至午夜", date(offer.day - 1)));
            self.fact("可招工时", format!("共 {} 小时，每人 1 小时", offer.hours));
            self.fact("时薪", w.organization_currency(raw).amount(offer.wage));
            self.fact("工资到期", date(offer.day + 1));
            if !offer.status.is_empty() { self.text(offer.status); }
            if offer.can_cancel {
                self.confirm("撤回卸货报名", Decision::CancelDock(offer.day));
            } else if let Some(reason) = offer.reason {
                self.note(reason);
            } else {
                self.confirm("报名卸货班", Decision::ApplyDock(offer.day, offer.wage));
            }
        }
        if let Some(shop) = w.local_dock_work().filter(|shop| shop != raw)
            .and_then(|shop| OrgId::new(shop.as_str()).ok()).filter(|shop| w.council_access(shop) > 0) {
            self.button(format!("当地卸货班  ·  {}", w.council_name(&shop)), Choice::Visit(shop));
        }
        let c = row.charter();
        self.section("组织登记");
        let signature = book.office_holder(id).map_or_else(|| "空缺".into(), |p| w.principal_name(id, &p));
        let government = w.government_mandate(raw);
        let title = if book.office_is_acting(id) { "现任代理" }
            else if government.is_some() { "签署席位" } else { "负责人" };
        if let Some(face) = book.office_person(id).filter(|_| w.council_access(id) >= 50)
            .and_then(|p| crate::formal_ui::mirror_avatar::Likeness::recorded(w, p)) {
            self.rows.push(Line::Officeholder(face, title.into(), signature));
        } else { self.fact(title, signature); }
        if let Some(mandate) = government.filter(|_| w.council_access(id) >= 50) {
            let name = |p: &str| w.principal_name(id, &Principal::Person(p.to_owned()));
            if let Some(head) = mandate.head_of_state { self.fact("国家元首", name(head)); }
            for chief in &mandate.cabinet_chiefs { self.fact("内阁首席", name(chief)); }
            let power = mandate.signatory.map_or_else(|| "无有效个人签署权".into(), name);
            self.fact(if mandate.acting { "代理签署" } else { "实际签署" }, power);
        }
        self.fact("常规议事", format!("按{}权  ·  {}制  ·  {}", c.power.label(),
            c.succession.label(), c.distribution.label()));
        self.fact("行政隶属", row.parent().map_or_else(|| "无直属上级".into(), |p|
            if w.council_access(p) > 0 { w.council_name(p) } else { "上级未公开".into() }));
        if w.council_access(id) >= 50 {
            self.bar("实际掌控", u32::from(book.office_control(id)), 100);
            let primary = row.ruling_faction();
            self.fact("主导派系", format!("{}  ·  {} 个派系", w.faction_name(id, primary), row.factions().len()));
        }
        if w.council_access(id) < 75 && w.has_capital_mandate(id) {
            self.button("查阅出资方议程", Choice::Section(Tab::Motions));
        }
        if w.council_access(id) >= 75 {
            self.section("当前事务");
            let motions = w.organization_motions(id);
            let open = motions.iter().filter(|m| m.stage.open()).count();
            let binding = motions.iter().filter(|m| m.stage.binding()).count();
            self.fact("议事记录", format!("起草与审议 {open}   待落实 {binding}"));
            if let Ok(view) = w.allocation_view(raw) {
                self.fact("执行名额", format!("{} / {}   ·   可用 {}", view.active, view.capacity,
                    w.organization_currency(raw).amount(view.available)));
            }
            self.options([("查阅章程".into(), tab(Tab::Charter), false),
                ("资产与项目".into(), tab(Tab::Assets), false), ("上下级关系".into(), tab(Tab::Hierarchy), false)]);
        }
        if w.can_leave_association(raw) {
            self.confirm("退出本会", Decision::Leave);
        }
    }

    fn charter(&mut self, w: &InitialWorld, id: &OrgId, row: &Org) {
        let c = row.charter();
        let book = w.organization_registry();
        self.section("现行章程");
        self.fact("权力依据", format!("通常依{}权议决，特定事项另行确定", c.power.label()));
        self.fact("任职规则", format!("{}制", c.succession.label()));
        self.fact("分配制度", c.distribution.label());
        self.bar("公开程度", u32::from(c.openness.get()), 100);
        if let (Some(assembly), Some(legal), Some(current)) =
            (w.elected_revenue(id), w.statutory_rates(id.as_str()), w.tax_rates(id.as_str())) {
            self.section("征税定例");
            self.fact("税率变更", if assembly { "派系提案和财政审议" } else { "签署人发令和财政审议" });
            for axis in Levy::ALL {
                let (law, actual) = (axis.rate(legal), axis.rate(current));
                let mut rate = format!("{:.2}%", f64::from(law) / 100.);
                if law != actual { rate += &format!("    ·    暂按 {:.2}% 征收", f64::from(actual) / 100.); }
                self.fact(axis.label(), rate);
            }
            if w.council_member(id, &w.player().id) && w.council_access(id) >= 75 {
                for m in w.council_agenda(id).into_iter().filter(|m| matches!(m, Measure::Levy { .. })) {
                    self.button(w.measure_name(id, &m), Choice::Detail(Page::Issue(m)));
                }
            }
        }
        if w.council_access(id) < 50 { return; }
        if let Some(chapter) = w.civic_chapter(id.as_str()) {
            self.section("登记政纲");
            self.fact("签名会员", format!("{} 人", chapter.members.len()));
            self.fact("议会资格", if w.chapter_has_mandate(id.as_str()) { "已获授权" } else { "未获授权" });
            for axis in PolicyAxis::ALL {
                let n = chapter.platform.program[axis as usize];
                self.bar(axis.label(), u32::from(n), 10_000);
            }
            if let Some((anchor, report)) = w.chapter_registration(id.as_str())
                .and_then(|r| Some((r.anchor, w.last_policy_session(r.anchor)?))) {
                if let Some(n) = report.support.get(id.as_str()) {
                    if let Some(day) = w.chapter_hearing_day(anchor) { self.fact("辖区听证", date(day)); }
                    self.fact("当地在册民意", format!("支持本会 {n} 人  ·  共 {} 人", report.population));
                    self.fact("全场代表", format!("代表 {} 人  ·  实投 {} 票", report.represented, report.voting));
                    if report.voting > 0 {
                        for axis in PolicyAxis::ALL {
                            self.fact(format!("建议{}", axis.label()), format!("{:.2}%",
                                f64::from(report.policy[axis as usize]) / 100.));
                        }
                    }
                }
            }
            if let Some((axis,note))=w.member_survey_note(id.as_str()) {
                self.fact(format!("{}会前抽样",PolicyAxis::ALL[axis].label()),note);
            }
            self.note("本会逐项表决对外主张。税收和公共支出仍按政府法定程序决定。");
        }
        if row.kind().is_government() {
            let credentials = w.civic_credentials(id.as_str());
            if !credentials.is_empty() {
                self.section("分会议会资格");
                self.note("法定签署人办理。只影响后续听证，登记或撤回不改变已生效的决定。");
                for (raw, current) in credentials {
                    let Ok(bloc) = OrgId::new(raw) else { continue };
                    self.confirm(format!("{}  ·  {}", if current { "撤回" } else { "签发" },
                        w.council_name(&bloc)), Decision::Credential(bloc, !current));
                }
            }
        }
        if let Some(axes) = w.organization_policy_bps(id.as_str()) {
            self.section("政治纲领");
            if let Some(issue) = w.association_issue(id.as_str()) {
                self.fact("当前倡议", format!("{}    ·    新创会报沿用该方向", issue.council_label()));
            }
            let local = w.local_opinion(id.as_str());
            for (i, (axis, n)) in wwo_map_lab::formal_bootstrap::ideology::IDEOLOGIES.into_iter().zip(axes).enumerate() {
                let label = if let Some(people) = local {
                    format!("{}  地区 {:.1}%", axis.council_label(), f64::from(people[i]) / 100.)
                } else { axis.council_label().to_owned() };
                self.bar(&label, u32::from(n), 10_000);
            }
        }
        if let Some(post) = book.office(id) {
            self.section("签署与任职");
            self.fact("现任", post.incumbent.as_ref().map_or_else(|| "空缺".into(), |p| w.principal_name(id, p)));
            for (caption, person) in [("代理", &post.acting), ("指定继任", &post.designated), ("前任", &post.predecessor)] {
                if let Some(p) = person { self.fact(caption, w.principal_name(id, p)); }
            }
            self.fact("现状起始", format!("{}   ·   实际掌控 {}%", date(post.since_day), book.office_control(id)));
        }
        if w.council_access(id) < 75 { return; }
        self.section("权利主体");
        self.options([Power::Capital, Power::Members, Power::Command].map(|basis| {
            let holders = w.constituency(id, basis).len();
            (format!("{}权  ·  {holders}", basis.label()), detail(Page::Weights(basis)), false)
        }));
        let options = w.office_options(id);
        if !options.is_empty() {
            self.button(format!("办理任职与代理  ·  {} 项", options.len()), Choice::Detail(Page::OfficeList));
        }
        if row.kind().is_government() {
            self.button("政府宪制与修宪程序", Choice::Detail(Page::Constitution));
        }
        if w.council_member(id, &w.player().id) || matches!(w.council_role(id), "上级负责人") {
            self.button("选择拟议条款或人事议案", Choice::Detail(Page::CharterList));
        }
    }

    fn amend(&mut self, w: &InitialWorld, id: &OrgId) {
        self.section("一次仅议一个事项");
        let agenda = w.council_agenda(id).into_iter()
            .filter(|m| !matches!(m, Measure::Levy { .. })).collect::<Vec<_>>();
        if agenda.is_empty() { self.note("当前没有可提出的条款或人事变更。"); }
        for measure in agenda {
            let basis = w.measure_basis(id, &measure).map_or("", |p| p.label());
            self.button(format!("{basis}  ·  {}", w.measure_name(id, &measure)), Choice::Detail(Page::Issue(measure)));
        }
    }

    fn offices(&mut self, w: &InitialWorld, id: &OrgId) {
        self.section("依当前人事权限办理");
        let commands = w.office_options(id);
        if commands.is_empty() { self.note("没有可直接办理的人事命令。"); }
        for cmd in commands {
            let text = cmd.target().map_or_else(|| cmd.label().into(),
                |p| format!("{}  ·  {}", cmd.label(), w.principal_name(id,p)));
            self.confirm(text, Decision::Office(cmd));
        }
    }

    fn constitution(&mut self, w: &InitialWorld, id: &OrgId) {
        self.section("宪政记录");
        for line in w.constitution_summary(id) { self.text(line); }
        let options = w.constitution_options(id);
        if options.is_empty() { self.note("尚无本人有权办理的宪政事项。"); }
        for cmd in options { self.confirm(cmd.label(), Decision::Constitution(cmd)); }
    }

    fn weights(&mut self, w: &InitialWorld, id: &OrgId, basis: Power) {
        self.section(format!("{}权登记", basis.label()));
        self.text(match basis {
            Power::Members => "各派按有效支持份额参与，掌控程度另计。",
            Power::Capital => "按现行持股或有效产权登记。匿名认购由出资人集体行使。",
            Power::Command => "指挥权随有效任职转移。代理履职期间只保留一个签署主体。",
        });
        let all = w.constituency(id, basis);
        let total: u64 = all.iter().map(|(_, n)| *n).sum();
        if total == 0 { self.note("目前没有这一权源的有效记录。"); }
        let voices = w.player_voices(id, basis);
        for (person, weight) in all {
            let mark = if voices.iter().any(|(p, _)| *p == person) { "  ·  本人可行使" } else { "" };
            let bp = (u128::from(weight) * 10_000 / u128::from(total.max(1))) as u32;
            self.bar(format!("{}{mark}", w.voter_name(id, basis, &person)), bp, 10_000);
        }
    }

    fn factions(&mut self, w: &InitialWorld, id: &OrgId, row: &Org) {
        let actor = &w.player().id;
        let p = w.participation(id, actor);
        let day = w.clock().current_day();
        let insider = w.council_member(id, actor);
        let weights = w.support_weights(id);
        let total = weights.iter().sum();
        if !w.my_council_agreements(id).is_empty() {
            self.button("查阅本人协议和支付记录", Choice::Detail(Page::Agreements));
        }
        if !insider {
            self.note("只读。取得组织成员资格后方可登记支持。");
            if w.can_join_local_association(id.as_str()) { self.button("登记加入本会", Choice::Enroll); }
        } else if p.pledged_until > day {
            if let Some(slot) = p.support {
                self.fact("支持承诺", format!("{} · {} 到期，尚余 {} 日，期内不能改派或撤回",
                    w.faction_name(id,slot), date(p.pledged_until), p.pledged_until - day));
            }
        }
        for (slot, f) in row.factions().iter().enumerate() {
            let chair = w.faction_chair(id,slot);
            let joined = p.joined == Some(slot);
            let backs = p.support == Some(slot);
            let represents = w.represents_faction(id,slot,actor);
            let status = if chair == Some(actor.as_str()) { "本人领导" }
                else if represents { "本人代表" } else if joined { "已入派" }
                else if backs { "本人支持" } else if row.ruling_faction() == slot { "主导派" } else { "参与派" };
            self.section(format!("{}     ·     {status}", w.faction_name(id,slot)));
            self.bar("支持份额", weights[slot], total);
            self.bar("实际掌控", u32::from(f.control.get()), 100);
            if w.council_access(id) >= 75 {
                let (done, failed, change) = w.faction_results(id, slot);
                self.fact("议案实绩", format!("落实 {done}    失败 {failed}    声望 {change:+}    不满 {}%", f.discontent.get()));
                for other in 0..row.factions().len() {
                    if other == slot { continue; }
                    let trust = w.faction_trust(id, slot, other);
                    let back = w.faction_trust(id, other, slot);
                    if (trust, back) != (0, 0) {
                        self.fact("派际信任", format!("对{} {trust:+}    对方对本派 {back:+}", w.faction_name(id, other)));
                    }
                }
                self.fact("特质", format!("热忱 {}    逐利 {}    感念 {}", f.traits.zeal.get(),
                    f.traits.greed.get(), f.traits.gratitude.get()));
                if let Some(chair) = chair {
                    self.fact("领袖", w.principal_name(id, &Principal::Person(chair.to_owned())));
                }
            }
            if !insider { continue; }
            if joined {
                let elapsed = day - p.joined_day.unwrap_or(day);
                self.fact("本人的派籍", format!("入派 {elapsed} 日    任内落实 {} 项", p.delivered));
                if represents {
                    let end = p.chair_until.max(p.representative_until);
                    if end > day { self.note(format!("授权到期日为 {}。",date(end))); }
                    if let Some(mandate) = w.returnable_faction_mandate(id, slot) {
                        self.confirm("交还代表权", Decision::ReturnMandate(slot, mandate));
                    }
                    if elapsed >= 30 && chair.is_none() {
                        self.confirm("争取派系领导权", Decision::Chair(slot));
                    }
                } else if elapsed >= 7 || w.organization_control_bps(id.as_str(), actor) >= 2000 {
                    self.talk_button("协商代表权", slot, Request::Representation);
                } else {
                    self.note(format!("还需 {} 日派龄，或组织影响力达 20%，即可协商代表权。", 7 - elapsed));
                }
                self.options([("提议事项".into(), detail(Page::CharterList), false),
                    ("退出派系".into(), Some(Choice::Affiliate(None)), false)]);
            } else if backs {
                let mut options = vec![("加入派系".into(), Some(Choice::Affiliate(Some(slot))), false)];
                if p.pledged_until <= day { options.push(("撤回支持".into(), Some(Choice::Support(None)), false)); }
                self.options(options);
            } else if p.joined.is_none() && p.pledged_until <= day {
                self.button(format!("支持{}", w.faction_name(id,slot)), Choice::Support(Some(slot)));
            }
        }
    }
}

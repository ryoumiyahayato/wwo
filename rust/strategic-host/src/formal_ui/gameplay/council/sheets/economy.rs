use super::*;
use wwo_map_lab::formal_bootstrap::allocation::AllocationPhase;

impl Sheet {
    fn project_filters(&mut self, selected: Option<ProjectFilter>) {
        use ProjectFilter::*;
        self.options([(All, "全部项目"), (Active, "在办"), (Waiting, "等待"), (Manual, "手动锁定")]
            .map(|(filter, label)| {
                let on = selected == Some(filter);
                (label.into(), (!on).then(|| Choice::Detail(Page::Projects(filter))), on)
            }));
    }

    pub(super) fn projects(&mut self, w: &InitialWorld, id: &OrgId, filter: ProjectFilter) {
        let mut view = match w.allocation_view(id.as_str()) {
            Ok(v) => v,
            Err(e) => { self.note(e.to_string()); return; }
        };
        self.project_filters(Some(filter));
        view.items.retain(|item| match filter {
            ProjectFilter::All => true,
            ProjectFilter::Active => item.active,
            ProjectFilter::Waiting => item.phase == AllocationPhase::Waiting,
            ProjectFilter::Manual => item.manual,
        });
        self.section(format!("项目索引  ·  {} 项  ·  在办含等待", view.items.len()));
        for item in view.items {
            let lock = if item.manual { "锁定 " } else { "" };
            self.button(format!("{}  ·  {}  ·  {lock}{}%", item.name, item.phase.label(),
                item.target.percent()), Choice::Detail(Page::Item(item.id)));
        }
    }

    pub(super) fn assets(&mut self, w: &InitialWorld, id: &OrgId, can_read: bool) {
        self.section("账本与产权");
        let projects = can_read.then(|| w.allocation_view(id.as_str()));
        if let Some(result) = &projects {
            self.button("查阅收支、冻结款和货批", Choice::Detail(Page::Journal));
            if result.as_ref().is_ok_and(|v| !v.items.is_empty()) {
                self.project_filters(None);
            }
        }
        for line in w.council_assets(id) { self.text(line); }
        let holdings = w.council_holding_details(id);
        if !holdings.is_empty() {
            self.section("资产、用地与经营关系");
            for line in holdings { self.text(line); }
        }
        let Some(projects) = projects else { return };
        let view = match projects {
            Ok(v) => v,
            Err(e) => { self.note(e.to_string()); return; }
        };
        self.section(format!("执行中  {}  /  {}  席", view.active, view.capacity));
        self.note(view.factors);
        if view.active > view.capacity {
            self.note("现有项目继续履约。空出名额前暂停新立项。");
        }
        if view.items.is_empty() {
            self.note("本组织目前没有可单独分配的项目。");
            return;
        }
        for item in view.items {
            let share = item.share.map_or_else(|| "随章程".into(), |s| format!("权重 {s}"));
            let locked = if item.manual { "锁定 " } else { "" };
            self.button(format!("{}   ·   {}   ·   {}   ·   {locked}{}%   ·   {share}", item.name, item.phase.label(),
                item.priority.label(), item.target.percent()), Choice::Detail(Page::Item(item.id)));
            self.note(item.detail);
        }
    }

    pub(super) fn journal(&mut self, w: &InitialWorld, id: &OrgId) {
        let book = match w.council_statement(id) {
            Ok(book) => book,
            Err(e) => { self.note(e.to_string()); return; }
        };
        let currency = w.organization_currency(id.as_str());
        self.section(format!("收支凭证   {} 至 {}", date(book.from_day), date(book.to_day)));
        if let Some((cash, frozen, free)) = book.balance {
            self.text(currency.account_line("余额", cash, frozen, free));
            let amount = |value| currency.ledger_amount(value);
            self.fact(format!("共 {} 笔", book.total.count), format!("收 {}   支 {}",
                amount(book.total.received), amount(book.total.paid)));
            for (label, flow) in book.groups {
                let value = match (flow.received, flow.paid) {
                    (0, paid) => format!("支 {}", amount(paid)),
                    (received, 0) => format!("收 {}", amount(received)),
                    (received, paid) => format!("收 {}   支 {}", amount(received), amount(paid)),
                };
                self.text(format!("{label}  ·  {} 笔     {value}", flow.count));
            }
            self.note("只统计本账户近 28 日留存的收付凭证。冻结不计支出。");
            if !book.fund_detail.is_empty() {
                self.section("会库明细与领用");
                for detail in book.fund_detail { self.text(detail); }
            }
            self.section("现有冻结款");
            if book.holds.is_empty() { self.note("无冻结款。"); }
            for (label, (count, sum)) in book.holds {
                let times = if count == 0 { String::new() } else { format!("  ·  {count} 笔") };
                self.text(format!("{label}{times}     {}", amount(sum)));
            }
        } else {
            self.note("未设独立结算账户。");
        }
        self.section("当前货批与交付");
        if book.cargo.is_empty() { self.note("无待运、在运或到货未处理的货批。"); }
        for line in book.cargo { self.text(line); }
        if book.bills > 0 { self.text(format!("关联未结海运票据  {} 笔", book.bills)); }
        self.note("货批按剩余数量列示。军购合约、在途设备和未结票据均不计作可用库存。");
        if !book.custody.is_empty() {
            self.section("设备保管记录");
            for line in book.custody { self.text(line); }
        }
        self.button("返回资产与分配", Choice::Section(Tab::Assets));
    }

    pub(super) fn item(&mut self, w: &InitialWorld, id: &OrgId, key: String) {
        let Some(item) = w.allocation_view(id.as_str()).ok()
            .and_then(|v| v.items.into_iter().find(|i| i.id == key)) else {
            self.note("项目已结案或当前职能发生变化。");
            return;
        };
        self.section(format!("{}   ·   {}",item.name,item.phase.label()));
        self.text(item.detail);
        if item.serial > 0 { self.fact("最近项目", format!("第 {} 号", item.serial)); }
        let member = w.council_member(id, &w.player().id);
        let amend = |change: AllocationChange| {
            let measure = Measure::Allocate(change);
            if w.may_order(id,&measure) { return issue(measure); }
            if item.manual && matches!(measure, Measure::Allocate(AllocationChange::Target(..))) {
                return None;
            }
            member.then_some(Choice::Detail(Page::Issue(measure)))
        };
        if key == "equipment" || key.starts_with("equipment:") {
            if w.equipment_execution_pending(id.as_str(), &key) {
                self.section("禁运待件 · 原单执行");
                self.note("长期禁运待件须另案表决。暂停运输、提交议案和表决通过都不释放名额。");
                self.note("终止决议落实后才释放名额。货物留在实际停运地点，货权、原付款和债务保留，不退款。");
                self.note("恢复原单须另案表决，落实时重核运力报价并重新占用名额。");
                match w.equipment_execution_change(id.as_str(), &key) {
                    Ok(change @ AllocationChange::KitExecution { .. }) if member => {
                        let label = if matches!(&change, AllocationChange::KitExecution { resume: true, .. }) {
                            "提议恢复原单"
                        } else { "提议终止待件执行" };
                        self.button(label, Choice::Detail(Page::Issue(Measure::Allocate(change))));
                    }
                    Ok(_) => self.note("当前身份只能查阅。"),
                    Err(e) => self.note(e.to_string()),
                }
                return;
            }
            self.section("设备保管");
            self.note("只处理原订单整套到厂的设备。封存释放名额，保留货权、担保和实付。复用重新占用名额，安装另付费。");
            match w.equipment_custody_change(id.as_str(), &key) {
                Ok(change) => if let Some(choice) = amend(change) {
                    self.button(if item.active { "申请整套原地封存" } else { "申请复用原套件" }, choice);
                } else { self.note("当前身份只能查阅。"); },
                Err(e) => self.note(e.to_string()),
            }
            return;
        }
        // A signed or prepaid item has no new allocation terms. Show only
        // the remedies admitted by its own contract (if any).
        if let Err(reason) = w.allocation_terms(id, &AllocationChange::Priority(key.clone(),item.priority)) {
            self.section("合同约束");
            self.note(reason.to_string());
            let stop = AllocationChange::Stop(key);
            if w.allocation_terms(id, &stop).is_ok() {
                if let Some(choice) = amend(stop) {
                    self.button("申请终止", choice);
                } else {
                    self.note("当前身份只能查阅。");
                }
            }
            return;
        }
        let priority = [Priority::First, Priority::Normal, Priority::Secondary];
        self.section("同批次投入顺序");
        self.options(priority.map(|p| {
            let selected = p == item.priority;
            let c = (!selected).then(|| amend(AllocationChange::Priority(key.clone(),p))).flatten();
            (p.label().into(), c, selected)
        }));
        if key.starts_with("reship:") {
            self.section("原货批续运");
            self.note("已付货款与在途名额沿用原单。新报价高于本次核准上限时须重新审议。");
            if let Some((motion, deadline)) = w.equipment_fare_authority(id, &key, item.serial) {
                self.fact("追加款支付期限", format!("{} 当日结算结束前", date(deadline)));
                if let Some(n) = motion {
                    self.button(format!("查看第 {n} 号原决定"), Choice::Detail(Page::Motion(n)));
                    if member {
                        self.button("另案申请撤回追加款", Choice::Detail(Page::Issue(Measure::Revoke(n))));
                    }
                    return;
                }
            }
            let change = if item.active { AllocationChange::Stop(key) } else { AllocationChange::Start(key) };
            match w.allocation_terms(id,&change) {
                Ok(()) => if let Some(choice) = amend(change) {
                    self.button(if item.active { "申请撤回追加款" } else { "审议追加运费" }, choice);
                } else { self.note("当前身份只能查阅。"); },
                Err(e) => self.note(e.to_string()),
            }
            return;
        }
        self.section("投入目标");
        self.options([Satisfaction::Full,Satisfaction::High,Satisfaction::Medium,Satisfaction::Low].map(|t| {
            let c = amend(AllocationChange::Target(key.clone(),Some(t)));
            (t.label().into(), c, item.target == t)
        }));
        if item.manual {
            self.note("玩家限定仍有效，资金恢复不会解除限制。");
            if let Some(choice) = amend(AllocationChange::Target(key.clone(), None)) {
                self.button("解除个人限制，按章程目标投入", choice);
            }
        } else {
            self.note("实际投入受可用资金、库存和合同约束。短缺解除后自动恢复到目标。");
        }
        self.section("章程分配比例");
        self.options([None,Some(1),Some(2),Some(3),Some(4)].map(|share| {
            let selected = item.share == share;
            let label = share.map_or_else(|| "未指定".into(), |s| format!("权重 {s}"));
            let choice = (!selected).then(|| amend(AllocationChange::Share(key.clone(),share))).flatten();
            (label, choice, selected)
        }));
        self.note("同批同档均未指定时按剩余缺口分配。任一项指定权重时，其余未指定项按 1 份计算。达到目标即停止分配。");
        self.section("项目处理");
        if !item.stopped && !item.active && matches!(key.as_str(),
            "working_credit" | "investment_credit" | "office" | "activity" | "consumables" | "upkeep" | "production") {
            let pause = AllocationChange::Stop(key.clone());
            if w.allocation_terms(id, &pause).is_ok() {
                if let Some(choice) = amend(pause) { self.button("申请暂停新业务", choice); }
            }
        }
        let (change, title) = if item.stopped {
            self.note("恢复受理后，出现实际需求且有空余名额时才能开工。原项目和投入目标不变。");
            (AllocationChange::Resume(key), "申请恢复受理")
        } else if item.active { (AllocationChange::Stop(key), "申请终止") }
        else { (AllocationChange::Start(key), "申请启动") };
        match w.allocation_terms(id,&change) {
            Ok(()) => if let Some(choice) = amend(change) {
                self.button(title, choice);
            } else { self.note("当前身份只能查阅。"); },
            Err(e) => self.note(e.to_string()),
        }
        if item.active { self.note("已签合同、冻结款和在途货物按真实履约记录处理。"); }
    }

    pub(super) fn hierarchy(&mut self, w: &InitialWorld, id: &OrgId, row: &Org) {
        self.section("隶属与实际控制");
        let access = w.council_access(id);
        if access < 75 {
            self.fact("直属上级", row.parent().map_or_else(|| "无".into(), |p| w.council_name(p)));
            self.note("具体干预条件和义务仅供获准阅卷者查阅。");
            return;
        }
        for line in w.affiliation_summary(id.as_str()) { self.text(line); }
        if let Some(parent) = row.parent().filter(|p| w.council_access(p) > 0) {
            self.button(format!("查看直属上级  ·  {}", w.council_name(parent)), Choice::Visit(parent.clone()));
        }
        if w.council_member(id,&w.player().id) {
            let options = w.affiliation_options(id.as_str());
            self.section("隶属变更与干预");
            if options.is_empty() { self.note("未满足建立、解除、脱离或上级干预的条件。"); }
            for (other,action) in options {
                let m = Measure::Affiliation { other,action };
                self.button(w.measure_name(id,&m),Choice::Detail(Page::Issue(m)));
            }
        }
        let mut found = false;
        for child in w.organization_registry().iter().filter(|org| org.parent() == Some(id) &&
            w.convened(org) && w.council_access(org.id()) > 0) {
            if !found { self.section("直属下级"); found = true; }
            let mut label = w.council_name(child.id());
            if w.council_access(child.id()) >= 75 {
                if let Some(a) = child.affiliation() {
                    label.push_str(&format!("    ·    {}    ·    实控 {}%", a.terms.basis.label(), a.control.get()));
                }
            }
            self.button(label, Choice::Visit(child.id().clone()));
        }
    }
}

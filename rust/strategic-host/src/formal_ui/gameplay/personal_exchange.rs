//! Personal exchange drawer. Buttons retain the displayed IDs. No request can
//! specify an execution price, a remote market, or a different payer.
use super::{Control, Desk, Drawer, InitialWorld, List};
use std::{cell::RefCell, io};
use wwo_map_lab::formal_bootstrap::{
    finance::private_credit::COLLATERAL_LENDING_BP,
    personal_exchange::{Exchange, Source},
};

#[derive(Default, Clone, Copy, Debug, PartialEq, Eq)]
enum Page {
    #[default]
    Quotes,
    Cities,
    Position,
    Spot,
    Credit,
}

#[derive(Clone)]
enum Order {
    Buy,
    Sell,
    Borrow { bank: String, secured: bool },
    Repay(String, i64),
}

struct Ticket {
    actor: String,
    center: String,
    id: String,
    good: String,
    quantity: i64,
    principal: i64,
    observed: Option<i64>,
    order: Order,
    label: String,
}

#[derive(Clone)]
enum Choice {
    Visit(Page),
    Source(String),
    Good(String),
    Bank(String),
    Quantity(i64),
    Principal(i64),
    Review(Order, String),
    Confirm,
    Cancel,
}

pub(crate) struct State {
    page: Page,
    source: Option<String>,
    good: String,
    bank: Option<String>,
    quantity: i64,
    principal: i64,
    choices: RefCell<Vec<Choice>>,
    pending: Option<Ticket>,
}

impl Default for State {
    fn default() -> Self {
        Self {
            page: Page::Quotes,
            source: None,
            good: String::new(),
            bank: None,
            quantity: 1_000,
            principal: 500,
            choices: RefCell::default(),
            pending: None,
        }
    }
}

impl State {
    fn button(&self, list: &mut List, label: impl Into<String>, choice: Choice) {
        let mut choices = self.choices.borrow_mut();
        list.button(label, Control::Exchange(choices.len()));
        choices.push(choice);
    }

    fn review(&self, list: &mut List, label: String, order: Order) {
        self.button(list, label.clone(), Choice::Review(order, label));
    }
}

fn city(w: &InitialWorld, source: &Source<'_>) -> String {
    match source.place.map(|p| w.place_name(p)) {
        Some(name) if name != "未知地点" => name.into(),
        _ => format!("未命名市场 · {}", source.center),
    }
}

fn commodity(w: &InitialWorld, good: &str) -> String {
    w.macro_economy()
        .commodity_info(good)
        .map_or_else(|| good.to_owned(), |info| info.0.to_owned())
}

fn quantity(n: i64) -> String {
    format!("{}.{:03}", n / 1000, n % 1000)
        .trim_end_matches('0')
        .trim_end_matches('.')
        .to_string()
}

fn source_line(w: &InitialWorld, source: &Source<'_>) -> String {
    format!(
        "{}{} · 电报延迟 {} 小时",
        city(w, source),
        if source.local { "（本地）" } else { "" },
        source.delay_minutes / 60
    )
}

pub(super) fn draw(list: &mut List, state: &State, w: &InitialWorld) {
    state.choices.borrow_mut().clear();
    let Some(view) = w.personal_exchange() else {
        list.note("须能读懂电报且本人位于交易所服务区。");
        return;
    };
    if let Some(ticket) = &state.pending {
        if !ticket.valid(w) {
            list.note("身份、所在地或委托依据已改变，请重新核对。");
            state.button(list, "放弃委托", Choice::Cancel);
            return;
        }
        list.heading("核对个人指令");
        list.text(&ticket.label);
        if let Some(row) = view.source(Some(&ticket.center)) {
            list.note(source_line(w, &row));
        }
        if let Some(minute) = ticket.observed {
            if let Some(q) = view.quote(&ticket.center, &ticket.good) {
                list.note(format!(
                    "{} · 电报价 {} 生丁/单位",
                    super::pages::instant(minute),
                    q.unit_centimes
                ));
            }
            list.note("电报仅供参考，按本人所在地实际行情结算。");
        }
        state.button(list, "确认提交", Choice::Confirm);
        state.button(list, "撤回，暂不提交", Choice::Cancel);
        return;
    }
    let Some(source) = view.source(state.source.as_deref()) else {
        list.note("来源失效，未替换为其他市场的报价。");
        state.button(list, "重选交易所", Choice::Visit(Page::Cities));
        return;
    };
    if let Some(wallet) = w.balance() {
        list.text(format!("现金 {} · 可用 {} 生丁", wallet.cash, wallet.available));
    }
    if state.page == Page::Cities {
        list.heading("电报来源 · 按延迟排序");
        for row in view.sources() {
            state.button(list, source_line(w, &row), Choice::Source(row.center.into()));
        }
        return;
    }
    list.heading(source_line(w, &source));
    if state.page == Page::Quotes {
        state.button(list, "切换报价城市", Choice::Visit(Page::Cities));
        state.button(list, "个人持仓与银行借贷", Choice::Visit(Page::Position));
        if !source.local {
            state.button(
                list,
                "返回本人所在地交易所",
                Choice::Source(view.source(None).unwrap().center.into()),
            );
        }
        let mut published = false;
        for good in view.goods() {
            let Some(q) = view.quote(source.center, good) else {
                continue;
            };
            if !published {
                list.note(format!(
                    "采集于 {} · 仅供参考",
                    super::pages::instant(q.observed_minute)
                ));
                published = true;
            }
            let (name, _, unit) = w.macro_economy().commodity_info(good).unwrap();
            let free = w.holding_milli(good);
            let held = if free > 0 {
                format!(" · 可售 {}", quantity(free))
            } else {
                String::new()
            };
            state.button(
                list,
                format!("{name}   {} 生丁/{unit}{held}", q.unit_centimes),
                Choice::Good(good.into()),
            );
        }
        if !published {
            list.note("尚无送达的报价电报。");
        }
        return;
    }
    state.button(list, "返回报价单", Choice::Visit(Page::Quotes));
    if state.page == Page::Position {
        portfolio(list, state, w, &view, source.local);
        return;
    }
    if state.page == Page::Credit {
        credit(list, state, w, &view, &source);
        return;
    }
    let good = &state.good;
    let Some(q) = view.quote(source.center, good) else {
        list.note("该商品暂无已送达报价。");
        return;
    };
    let (name, _, unit) = w.macro_economy().commodity_info(good).unwrap();
    list.heading(format!("{name} · {} 生丁/{unit}", q.unit_centimes));
    list.note(format!(
        "采集于 {} · 电报库存 {:.3} {unit}",
        super::pages::instant(q.observed_minute),
        q.inventory
    ));
    if !source.local {
        list.note("异地电报只读，现货须到当地交易所办理。");
        return;
    }
    let free = w.holding_milli(good);
    list.text(format!(
        "可售 {} · 质押 {} {unit}",
        quantity(free),
        quantity(w.pledged_milli(good))
    ));
    let n = state.quantity;
    let label = format!("{} {unit} · {name}", quantity(n));
    list.text(format!("委托 {label}"));
    state.review(list, format!("本地买入 {label}"), Order::Buy);
    if n <= free {
        state.review(list, format!("本地卖出 {label}"), Order::Sell);
    } else {
        list.disabled("卖出", "可售数量不足");
    }
    if free >= n && view.loan().is_none() {
        state.button(list, "用此持仓申请质押借款", Choice::Visit(Page::Credit));
    }
    for (label, next) in [
        ("数量 −1", n - 1000),
        ("数量 +1", n.saturating_add(1000)),
        ("数量 ÷10", n / 10),
        ("数量 ×10", n.saturating_mul(10)),
        ("全部可售", free),
    ] {
        if next > 0 && next != n {
            state.button(list, label, Choice::Quantity(next));
        }
    }
}

fn portfolio(list: &mut List, state: &State, w: &InitialWorld, view: &Exchange<'_>, local: bool) {
    list.heading("个人银行杠杆");
    list.note(format!(
        "质押放款上限 {}% · 强平线：未设，逾期不自动强平。",
        COLLATERAL_LENDING_BP / 100
    ));
    if let Some(loan) = view.loan() {
        let interest = loan.accrued_interest - loan.paid_interest;
        list.text(format!(
            "{} · 年息 {:.2}%",
            w.organization_display_name(&loan.order.lender, false),
            f64::from(loan.order.annual_rate_bp) / 100.
        ));
        list.text(format!(
            "未偿本金 {} · 应付利息 {interest} 生丁",
            loan.remaining_principal
        ));
        if let Some(p) = loan.personal.as_ref().and_then(|s| s.pledge.as_ref()) {
            list.text(format!(
                "质押保证金：{} {} · 签约覆盖率 {:.2}%",
                commodity(w, &p.good),
                quantity(p.quantity_milli),
                loan.collateral_coverage_bp as f64 / 100.
            ));
        } else {
            list.note("信用借款 · 无质押保证金");
        }
        if local {
            state.review(
                list,
                format!("结清本息 {} 生丁", loan.remaining_principal + interest),
                Order::Repay(loan.order.id.clone(), loan.remaining_principal + interest),
            );
        }
    } else if local {
        state.button(list, "申请信用借款", Choice::Visit(Page::Credit));
        list.note("申请质押借款请点选下方持仓。");
    } else {
        list.note("请返回所在地交易所办理借贷。");
    }
    list.heading("持仓 · 可售 / 已质押");
    let mut empty = true;
    for good in view.goods() {
        let (free, pledged) = (w.holding_milli(good), w.pledged_milli(good));
        if free > 0 || pledged > 0 {
            empty = false;
            state.button(
                list,
                format!(
                    "{}   {} / {}",
                    commodity(w, good),
                    quantity(free),
                    quantity(pledged)
                ),
                Choice::Good(good.into()),
            );
        }
    }
    if empty {
        list.note("暂无现货持仓");
    }
}

fn credit(list: &mut List, state: &State, w: &InitialWorld, view: &Exchange<'_>, source: &Source<'_>) {
    if !source.local || view.loan().is_some() {
        list.note("请在本地办理，且先结清已有借款。");
        return;
    }
    let secured = !state.good.is_empty();
    let security = if secured {
        if view.quote(source.center, &state.good).is_none() || state.quantity > w.holding_milli(&state.good) {
            list.note("缺少本地报价或可质押持仓不足，请重新选择持仓数量。");
            return;
        }
        let label = format!("质押 {} {}", commodity(w, &state.good), quantity(state.quantity));
        list.text(format!(
            "{label} · 放款不超过核定价值的 {}%",
            COLLATERAL_LENDING_BP / 100
        ));
        label
    } else {
        if let Some(wallet) = w.balance() {
            list.note(format!(
                "信用额度上限 {} 生丁 · 以银行审核为准",
                wallet.available / 2
            ));
        }
        "信用".to_string()
    };
    let lenders = view.lenders();
    if lenders.is_empty() {
        list.note("本地暂无可办理的商业银行。");
        return;
    }
    list.text(format!("拟借本金 {} 生丁", state.principal));
    if let Some(id) = state.bank.as_deref().filter(|id| lenders.contains(id)) {
        state.review(
            list,
            format!(
                "{} · {security}借款 {} 生丁",
                w.organization_display_name(id, false),
                state.principal
            ),
            Order::Borrow {
                bank: id.into(),
                secured,
            },
        );
    }
    for delta in [-100, 100, 1000] {
        let next = state.principal.saturating_add(delta);
        if next > 0 {
            state.button(list, format!("本金 {delta:+}"), Choice::Principal(next));
        }
    }
    list.heading("选择本地银行");
    for id in lenders {
        state.button(
            list,
            w.organization_display_name(id, false),
            Choice::Bank(id.into()),
        );
    }
}

fn expired() -> io::Error {
    io::Error::other("委托或报价已失效，请重新选择。")
}

impl Ticket {
    fn prepare(w: &InitialWorld, s: &State, order: Order, label: String) -> io::Result<Self> {
        let view = w.personal_exchange().ok_or_else(expired)?;
        let source = view
            .source(s.source.as_deref())
            .filter(|row| row.local)
            .ok_or_else(expired)?;
        let observed = match order {
            Order::Buy | Order::Sell | Order::Borrow { secured: true, .. } => Some(
                view.quote(source.center, &s.good)
                    .ok_or_else(expired)?
                    .observed_minute,
            ),
            _ => None,
        };
        Ok(Self {
            actor: w.character().id.clone(),
            center: source.center.into(),
            id: view.request_id(),
            good: s.good.clone(),
            quantity: s.quantity,
            principal: s.principal,
            observed,
            order,
            label,
        })
    }

    fn valid(&self, w: &InitialWorld) -> bool {
        let Some(view) = w.personal_exchange() else {
            return false;
        };
        if self.actor != w.character().id || !view.source(Some(&self.center)).is_some_and(|s| s.local) {
            return false;
        }
        if let Some(minute) = self.observed {
            if view
                .quote(&self.center, &self.good)
                .is_none_or(|q| q.observed_minute != minute)
            {
                return false;
            }
        }
        match &self.order {
            Order::Repay(id, total) => view.loan().is_some_and(|l| {
                l.order.id == *id && l.remaining_principal + (l.accrued_interest - l.paid_interest) == *total
            }),
            Order::Borrow { bank, .. } => view.loan().is_none() && view.lenders().contains(&bank.as_str()),
            _ => true,
        }
    }

    fn submit(self, w: &mut InitialWorld) -> io::Result<String> {
        if !self.valid(w) {
            return Err(expired());
        }
        match self.order {
            Order::Buy => w
                .buy_personal_spot(&self.id, &self.good, self.quantity)
                .map(|amount| format!("买入成交 · 实付 {amount} 生丁")),
            Order::Sell => w
                .sell_personal_spot(&self.id, &self.good, self.quantity)
                .map(|amount| format!("卖出成交 · 实收 {amount} 生丁")),
            Order::Borrow { bank, secured } => {
                let pledge = secured.then_some((self.good.as_str(), self.quantity));
                w.request_personal_loan(&self.id, &bank, self.principal, pledge)
                    .map(|_| format!("贷款到账 {} 生丁", self.principal))
            }
            Order::Repay(id, _) => w
                .repay_personal_loan(&id)
                .map(|amount| format!("已结清本息 {amount} 生丁")),
        }
    }
}

/// Only a successful, explicitly confirmed instruction refreshes the native view.
pub(crate) fn apply(index: usize, desk: &mut Desk, w: &mut InitialWorld) -> io::Result<bool> {
    if desk.drawer != Drawer::Exchange {
        return Ok(false);
    }
    let s = &mut desk.exchange;
    let choice = s.choices.get_mut().get(index).cloned().ok_or_else(expired)?;
    s.choices.get_mut().clear();
    desk.offset = 0;
    desk.message.clear();
    match choice {
        Choice::Visit(page) => {
            if page == Page::Position {
                s.good.clear();
            }
            s.page = page;
        }
        Choice::Source(id) => {
            *s = State {
                source: Some(id),
                ..State::default()
            };
        }
        Choice::Good(id) => {
            s.good = id;
            s.page = Page::Spot;
            s.quantity = 1_000;
        }
        Choice::Bank(id) => s.bank = Some(id),
        Choice::Quantity(n) => s.quantity = n,
        Choice::Principal(n) => s.principal = n,
        Choice::Review(order, label) => s.pending = Some(Ticket::prepare(w, s, order, label)?),
        Choice::Cancel => s.pending = None,
        Choice::Confirm => {
            let ticket = s.pending.take().ok_or_else(expired)?;
            let loan = matches!(ticket.order, Order::Repay(..) | Order::Borrow { .. });
            desk.message = ticket.submit(w)?;
            if loan {
                s.page = Page::Position;
                s.good.clear();
                s.bank = None;
            }
            return Ok(true);
        }
    }
    Ok(false)
}

#[cfg(test)]
mod tests {
    use super::*;
    use wwo_character_core::{Education, Family, Prologue, Temperament, Youth};
    use wwo_map_lab::formal_bootstrap::WorldBootstrap;

    fn open() -> io::Result<(Desk, InitialWorld)> {
        let data = std::env::var_os("WWO_FORMAL_MAP_DATA")
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|| std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data"));
        let world = WorldBootstrap::load_from(&data)?.create_with_prologue(
            "german_empire",
            Prologue {
                age: 20,
                family: Family::Ordinary,
                education: Education::ReadingLessons,
                youth: Youth::Labor,
                temperament: Temperament::Practice,
            },
        )?;
        let mut desk = Desk::default();
        desk.open(Drawer::Exchange);
        Ok((desk, world))
    }

    fn click(desk: &mut Desk, w: &mut InitialWorld, find: impl Fn(&Choice) -> bool) -> io::Result<bool> {
        let mut list = List(Vec::new());
        draw(&mut list, &desk.exchange, w);
        let index = desk
            .exchange
            .choices
            .borrow()
            .iter()
            .position(find)
            .expect("enabled action");
        apply(index, desk, w)
    }

    #[test]
    fn spot_is_only_debited_once_after_confirmation_and_close_drops_draft() -> io::Result<()> {
        let (mut desk, mut w) = open()?;
        let cash = w.balance().unwrap().cash;
        let before = w.holding_milli("coal");
        assert!(!click(
            &mut desk,
            &mut w,
            |c| matches!(c, Choice::Good(id) if id == "coal")
        )?);
        let buy = |c: &Choice| matches!(c, Choice::Review(Order::Buy, _));
        assert!(!click(&mut desk, &mut w, buy)?);
        assert_eq!(w.balance().unwrap().cash, cash);
        assert!(click(&mut desk, &mut w, |c| matches!(c, Choice::Confirm))?);
        let paid = cash - w.balance().unwrap().cash;
        assert!(paid > 0);
        assert_eq!(w.holding_milli("coal"), before + 1_000);
        assert!(apply(0, &mut desk, &mut w).is_err());
        assert!(!click(&mut desk, &mut w, |c| matches!(
            c,
            Choice::Review(Order::Sell, _)
        ))?);
        draw(&mut List(vec![]), &desk.exchange, &w);
        assert!(desk.exchange.pending.is_some());
        desk.message = "prior sale".into();
        desk.offset = 3;
        desk.row_count.set(9);
        desk.open(Drawer::Closed);
        assert!(!apply(0, &mut desk, &mut w)?);
        desk.open(Drawer::Exchange);
        assert!(desk.exchange.pending.is_none() && desk.exchange.choices.borrow().is_empty());
        assert!(
            desk.exchange.good.is_empty() && desk.exchange.source.is_none() && desk.exchange.bank.is_none()
        );
        assert!(desk.message.is_empty());
        assert_eq!(
            (desk.exchange.page, desk.offset, desk.row_count.get()),
            (Page::Quotes, 0, 0)
        );
        assert_eq!(w.balance().unwrap().cash, cash - paid);
        assert_eq!(w.holding_milli("coal"), before + 1_000);
        println!("confirmed one coal purchase: {paid} centimes; closed sale did not execute");
        Ok(())
    }

    #[test]
    fn undelivered_or_remote_cannot_be_traded() -> io::Result<()> {
        let (mut desk, mut w) = open()?;
        let ny = w.market_center_at("place:new_york").unwrap();
        click(&mut desk, &mut w, |c| matches!(c, Choice::Visit(Page::Cities)))?;
        click(
            &mut desk,
            &mut w,
            |c| matches!(c, Choice::Source(id) if id == &ny),
        )?;
        let mut list = List(vec![]);
        draw(&mut list, &desk.exchange, &w);
        assert!(list.0.iter().any(
            |e| matches!(e, super::super::Entry::Text(s, _) if s.contains("电报延迟") && s.contains("小时"))
        ));
        assert!(!desk
            .exchange
            .choices
            .borrow()
            .iter()
            .any(|c| matches!(c, Choice::Good(_))));
        desk.exchange.good = "coal".into();
        assert!(Ticket::prepare(&w, &desk.exchange, Order::Buy, String::new()).is_err());
        Ok(())
    }
}

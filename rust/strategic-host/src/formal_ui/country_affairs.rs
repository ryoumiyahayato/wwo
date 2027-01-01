//! Both the map card and the player's government desk read the same published world.
use super::{back_button, gameplay::{briefings::circuit_name, pages::instant}, palette, Action,
    CountryAction, Display, Hit, Mesh, Polity};
use std::{cell::RefCell, collections::BTreeMap, sync::Arc};
use wwo_map_lab::{
    display_currency::{currency, Currency},
    formal_bootstrap::{telegraph::DispatchQuery, InitialWorld},
    formal_clock::MINUTES_PER_DAY,
};

type Rows = Vec<(&'static str, String)>;
const EMPTY: &str = "暂无记录";

#[derive(PartialEq)]
struct Key {
    polity: String,
    government: Option<String>,
    map_observer: Option<bool>,
    regime: Option<&'static str>,
    authorized: bool,
    day: i64,
    ledger: (usize, usize, usize, i64, i64),
    latest_news: Option<u64>,
    outages: Vec<Option<i64>>,
}

#[derive(Default)]
pub(crate) struct Cache(RefCell<Option<(Key, Arc<Rows>)>>);

impl Cache {
    pub(super) fn rows(&self, world: &InitialWorld, polity: &str, government: Option<&str>,
                       map_observer: Option<bool>) -> Arc<Rows> {
        let authorized = map_observer == Some(true) || government.is_some_and(|id| world.player_commands_government(id));
        let key = Key {
            polity: polity.to_owned(), government: government.map(str::to_owned), map_observer, authorized,
            regime: government.and_then(|id| world.regime_government(id))
                .map(|gov| gov.clauses().regime_name().label()),
            day: world.clock().current_day(), ledger: world.ledger().cash_book_position(),
            latest_news: world.player_telegraph(DispatchQuery::default()).next().map(|r| r.dispatch_id),
            outages: world.civil_wire_status().map(|(_, _, since)| since).collect(),
        };
        if let Some((_, rows)) = self.0.borrow().as_ref().filter(|(prev, _)| prev == &key) {
            return rows.clone();
        }
        let mut rows = Vec::new();
        if let Some(id) = government {
            if let Some(regime) = key.regime {
                rows.push(("现行政体", regime.to_owned()));
            }
            if authorized {
                payroll(&mut rows, world, id, currency(polity));
            } else {
                rows.push(("陆军月饷", "军饷账目未公开".into()));
            }
            let latest = world.player_telegraph(DispatchQuery::default())
                .filter(|r| r.source_id.starts_with("world_major:budget:")
                    && r.organizations.iter().any(|org| org == id))
                .max_by_key(|r| (r.source_id.rsplit(':').next().and_then(|s| s.parse::<i64>().ok()), r.dispatch_id));
            rows.push(("决议来电", latest.map_or_else(|| EMPTY.into(), |r| format!("{} · {}", r.date, r.title))));
            bonds(&mut rows, world, id);
        } else {
            rows.push(("政府", EMPTY.into()));
        }
        let mut circuits = false;
        for (line, _, since) in world.civil_wire_status().filter(|(_, ends, _)| ends.contains(&polity)) {
            let name = circuit_name(line);
            rows.push(("海底电报", match since {
                Some(at) => format!("{name}线自 {} 起停报", instant(at)),
                None => format!("{name}线畅通"),
            }));
            circuits = true;
        }
        if !circuits { rows.push(("海底电报", "本地暂无干线记录".into())); }
        let rows = Arc::new(rows);
        *self.0.borrow_mut() = Some((key, rows.clone()));
        rows
    }

    fn previous(&self, polity: &str, observer: bool) -> Option<Arc<Rows>> {
        self.0.borrow().as_ref().filter(|(k, _)| k.polity == polity && k.map_observer == Some(observer))
            .map(|(_, rows)| rows.clone())
    }
}

fn day_label(day: i64) -> String {
    let stamp = instant((day - 1) * MINUTES_PER_DAY);
    stamp.split_whitespace().next().unwrap_or(EMPTY).to_owned()
}

fn payroll(rows: &mut Rows, world: &InitialWorld, id: &str, money: Currency) {
    // Only the recent seven days have complete receipt coverage. An older
    // individual payment may have survived solely because it is disputed.
    let day = world.clock().current_day();
    let mut paid_at = None;
    let mut paid = 0i128;
    for receipt in world.ledger().personal_receipts(id)
        .take_while(|r| r.minute > (day - 7) * MINUTES_PER_DAY)
        .filter(|r| !r.incoming && r.kind == "wage" && r.id.starts_with("army-payroll:")) {
        if *paid_at.get_or_insert(receipt.minute) != receipt.minute { break; }
        paid += i128::from(receipt.amount);
    }
    rows.push(("月饷实付", paid_at.map_or_else(|| "近七日暂无回单".into(), |at|
        format!("{} · {}", day_label(at / MINUTES_PER_DAY), money.ledger_amount(paid)))));
    let mut posted = None;
    let mut earned = Some(0i128);
    let mut overdue = Some(0i128);
    let mut first = None;
    for army in world.armies().values() {
        // The former treasury remains liable after command changes.
        for (accrual, debt, since) in army.condition.payroll_balances(id) {
            posted = posted.max(army.condition.payroll_posting_day());
            earned = earned.and_then(|v| v.checked_add(accrual));
            overdue = overdue.and_then(|v| v.checked_add(debt));
            if let Some(start) = since { first = Some(first.map_or(start, |n: i64| n.min(start))); }
        }
    }
    let value = |amount: Option<i128>| amount.map_or_else(|| "金额超出可列范围".into(), |v| money.ledger_amount(v));
    if let Some(at) = posted {
        rows.push(("未到期军饷", format!("{} · 计至 {}", value(earned), day_label(at))));
    }
    let status = if let Some(since) = first {
        format!("{} · 最长 {} 天", value(overdue), day - since + 1)
    } else if posted.is_some() || paid_at.is_some() {
        "无逾期军饷".to_owned()
    } else { EMPTY.to_owned() };
    rows.push(("陆军欠饷", status));
}

fn bonds(rows: &mut Rows, world: &InitialWorld, id: &str) {
    let mut groups = BTreeMap::new();
    for bond in world.government_bonds(id) {
        if let Some(detail)=world.demand_bond_detail(&bond.id){rows.push(("追加购粮短券",detail));}
        *groups.entry((bond.period_days, bond.periods, bond.coupon_bp)).or_insert(0usize) += 1;
    }
    if groups.is_empty() {
        rows.push(("主权债", EMPTY.into()));
    } else {
        for ((days, terms, bp), count) in groups {
            rows.push(("主权债票息", format!("{}.{:02}% / 期 · 每期 {days} 天 · {terms} 期 · {count} 笔", bp / 100, bp % 100)));
        }
        rows.push(("发行利差", "合约未留存".into()));
    }
}

fn for_polity<'a>(world: &'a InitialWorld, polity: &str) -> Option<&'a str> {
    let mut id = world.government_scaffold_for_polity(polity)?.organization.as_str();
    while let Some(next) = world.political_successor(id) { id = next; }
    (world.regime_legal_polity(id)?.trim_start_matches("state:") == polity).then_some(id)
}

impl Display<'_> {
    pub(super) fn country_affairs(&self, m: &mut Mesh, t: &mut Mesh, hits: &mut Vec<Hit>, p: &Polity,
                                  [x, y, w, h]: [f32; 4], page: usize) {
        let observer = self.session.is_some_and(|s| s.observer);
        let cache = &self.hud.affairs;
        let rows = match self.written_world {
            Some(world) => cache.rows(world, &p.id, for_polity(world, &p.id), Some(observer)),
            None => cache.previous(&p.id, observer).unwrap_or_else(|| Arc::new(vec![("政务", EMPTY.into())])),
        };
        let theme = palette();
        self.skin.person_name(t, self.skin.country_name(p), 1, [x+18., y+37., w-36., 50.], theme.ivory, 1.);
        let mut lines = Vec::new();
        for (label, value) in rows.iter() {
            for (i, line) in self.skin.wrapped_lines_raw(value, 0, w-136., 1.).into_iter().enumerate() {
                lines.push((if i == 0 { *label } else { "" }, line));
            }
        }
        let limit = ((h - 140.) / 24.).floor().max(1.) as usize;
        let pages = lines.len().div_ceil(limit).max(1);
        let page = page.min(pages - 1);
        for (n, (label, value)) in lines.iter().skip(page * limit).take(limit).enumerate() {
            let top = y + 89. + n as f32 * 24.;
            self.skin.text_raw(t, label, 0, [x+18., top], 94., theme.gold);
            self.skin.text_raw(t, value, 0, [x+116., top], w-134., if value == EMPTY {theme.muted} else {theme.ivory});
        }
        let bottom = y+h-45.;
        if pages > 1 {
            let turn = |n| Action::Country(CountryAction::Affairs(n));
            self.row(m,t,hits,[x+18.,bottom,90.,29.],"上一页", (page > 0).then(|| turn(page-1)), false);
            self.row(m,t,hits,[x+115.,bottom,90.,29.],"下一页", (page+1 < pages).then(|| turn(page+1)), false);
            self.skin.text_raw(t, &format!("{} / {pages}",page+1), 0, [x+222.,bottom+4.], 100., theme.muted);
        }
        if self.written_world.is_none() && cache.previous(&p.id, observer).is_some() {
            self.skin.text_raw(t,"上次记录",0,[x+w-151.,bottom+4.],80.,theme.muted);
        }
        back_button(m,hits,[x+w-67.,bottom,49.,29.],Action::Country(CountryAction::Back));
    }
}

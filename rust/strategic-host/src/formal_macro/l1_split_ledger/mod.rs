//! Test-only D90 quantity ledger. Record committed quantities, not inferred
//! stock deltas. No recorder state belongs to the world or the native save.
use super::{MacroEconomy, Shipment};
use std::{cell::RefCell, collections::BTreeMap, io::{self, Write}};

#[derive(Clone, Copy, Debug)]
pub(crate) enum Kind {
    Recipe, Primary, Fallback, TransferIn, TransferOut, Dispatch, Arrival,
    Industry, Household, Loss, SpotOut, TradeIn, Roundoff, MachineClamp, UnexplainedClamp,
}

impl Kind {
    fn sign(self) -> f64 {
        match self {
            Self::TransferOut | Self::Dispatch | Self::Industry | Self::Household |
            Self::Loss | Self::SpotOut => -1.,
            _ => 1.,
        }
    }
}

#[derive(Default)]
struct Exact(Vec<f64>);

impl Exact {
    // Nonoverlapping expansion, using error-free TwoSum. It preserves
    // sub-unit errors even when the largest shelves hold millions of units.
    fn add(&mut self, mut x: f64) {
        assert!(x.is_finite());
        let mut n = 0;
        for i in 0..self.0.len() {
            let mut y = self.0[i];
            if x.abs() < y.abs() { std::mem::swap(&mut x, &mut y); }
            let hi = x + y;
            let lo = y - (hi - x);
            if lo != 0. { self.0[n] = lo; n += 1; }
            x = hi;
        }
        self.0.truncate(n);
        if x != 0. { self.0.push(x); }
    }

    fn value(&self) -> f64 { self.0.iter().rev().sum() }

    fn combine(&mut self, other: &Self, sign: f64) {
        for &x in &other.0 { self.add(sign * x); }
    }
}

const COLUMNS: [&str; 15] = [
    "recipe_output", "explicit_primary_output", "generic_no_input_output",
    "transfer_in", "transfer_out", "dispatch", "arrival",
    "industrial_use", "household_use", "warehouse_loss", "other_spot_out",
    "outside_stock_in", "storage_roundoff", "machine_clamp", "unexplained_clamp_memo",
];

type Key = (String, String);
#[derive(Default)]
struct Row([Exact; COLUMNS.len()]);
#[derive(Default)]
pub(super) struct Tape {
    center: Option<String>,
    rows: BTreeMap<Key, Row>,
    lines: Vec<Line>,
    transit: BTreeMap<(Key, &'static str), Exact>,
}

struct Line {
    center: String,
    line: String,
    good: String,
    provenance: &'static str,
    output: f64,
    worked: f64,
    // Every input uses its own catalogue unit. Never add heterogeneous units.
    materials: Vec<(String, f64)>,
}

thread_local! {
    static ACTIVE: RefCell<Option<Tape>> = const { RefCell::new(None) };
}

pub(crate) fn recording() -> bool { ACTIVE.with_borrow(Option::is_some) }

pub(super) fn start(center: Option<&str>) {
    ACTIVE.with_borrow_mut(|slot| {
        assert!(slot.is_none(), "nested split-ledger scope");
        *slot = Some(Tape { center: center.map(str::to_owned), ..Tape::default() });
    });
}

pub(super) fn finish() -> Tape { ACTIVE.with_borrow_mut(|slot| slot.take().unwrap()) }

// A caller already on a Rayon worker can participate in its own parallel
// iteration. Preserve its day's outer tape rather than replacing it.
pub(super) fn enter_worker(center: &str) -> Option<Tape> {
    ACTIVE.with_borrow_mut(|slot| slot.replace(Tape { center: Some(center.to_owned()), ..Tape::default() }))
}

pub(super) fn leave_worker(parent: Option<Tape>) -> Tape {
    ACTIVE.with_borrow_mut(|slot| std::mem::replace(slot, parent).unwrap())
}


impl Tape {
    pub(super) fn publish(self) {
        ACTIVE.with_borrow_mut(|slot| {
            let parent = slot.as_mut().expect("split-ledger target tape");
            for (key, row) in self.rows {
                let target = parent.rows.entry(key).or_default();
                for (a, b) in target.0.iter_mut().zip(row.0) { a.combine(&b, 1.); }
            }
            parent.lines.extend(self.lines);
            assert!(self.transit.is_empty());
        });
    }
}

pub(crate) fn post(center: Option<&str>, good: &str, kind: Kind, units: f64) {
    if units == 0. || matches!(good, "electricity_service" | "freight_service") { return; }
    ACTIVE.with_borrow_mut(|slot| {
        if let Some(tape) = slot.as_mut() {
            let center = center.or(tape.center.as_deref()).expect("posting needs a stock center");
            assert!(units.is_finite() && (units >= 0. || matches!(kind, Kind::Roundoff)),
                "{center}/{good}: {kind:?} {units}");
            tape.rows.entry((center.to_owned(), good.to_owned())).or_default().0[kind as usize].add(units);
        }
    });
}

pub(crate) fn mutation(center: Option<&str>, good: &str, kind: Kind, units: f64, before: f64) {
    post(center, good, kind, units);
    rounding(center, good, before, kind.sign() * units, 0.);
}

// A clamp is not an arithmetic correction unless it is bounded at the
// scale of the actual operands. Larger clamps remain visible and uncredited.
pub(super) fn clamp(good: &str, before: f64, withdrawal: f64, amount: f64) {
    let ulps = 2. * f64::EPSILON * before.abs().max(withdrawal.abs());
    let bucket = if amount <= ulps { Kind::MachineClamp } else { Kind::UnexplainedClamp };
    post(None, good, bucket, amount);
}

// Compute the arithmetic term from the modeled operation, never from the
// end-of-day balance. For current shelf operations the optional clamp is 0.
pub(crate) fn rounding(center: Option<&str>, good: &str, before: f64, signed: f64, clamp: f64) {
    if !recording() || signed == 0. { return; }
    let mut exact = Exact::default();
    exact.add(before + signed);
    exact.add(-before);
    exact.add(-signed);
    post(center, good, Kind::Roundoff, exact.value() + clamp);
}

pub(crate) fn factory_output(center: &str, firm: &str, good: &str, output: f64,
    worked: f64, materials: impl Iterator<Item = (String, f64)>) {
    line(Some(center), firm, good, output, worked, materials, false);
}

pub(crate) fn line(center: Option<&str>, id: &str, good: &str, output: f64,
    worked: f64, materials: impl Iterator<Item = (String, f64)>, generic: bool) -> Kind {
    // Caller supplies settled recipe inputs, not requested or quoted quantity.
    let materials: Vec<_> = materials.filter(|(_, amount)| *amount > 0.).collect();
    let (kind, provenance) = if generic || worked <= 0. {
        (Kind::Fallback, "generic")
    } else if materials.is_empty() {
        (Kind::Primary, "explicit_primary")
    } else {
        (Kind::Recipe, "recipe")
    };
    if output > 0. {
        post(center, good, kind, output);
        ACTIVE.with_borrow_mut(|slot| {
            if let Some(tape) = slot.as_mut() {
                let center = center.or(tape.center.as_deref()).expect("line needs a stock center");
                tape.lines.push(Line { center: center.to_owned(), line: id.to_owned(),
                    good: good.to_owned(), provenance, output, worked, materials });
            }
        });
    }
    kind
}

pub(super) fn transit(economy: &MacroEconomy, lot: &Shipment, field: &'static str, qty: f64) {
    ACTIVE.with_borrow_mut(|slot| {
        if let Some(tape) = slot.as_mut() {
            let key = (source(economy, lot).to_owned(), lot.commodity.clone());
            tape.transit.entry((key, field)).or_default().add(qty);
        }
    });
}

fn source<'a>(economy: &'a MacroEconomy, lot: &'a Shipment) -> &'a str {
    lot.carriage.as_ref().and_then(|c| c.stock_markets.as_ref().map(|a| a[0].as_str()))
        .unwrap_or(&economy.markets[&lot.origin].id)
}

type Balances = BTreeMap<Key, [f64; 7]>;
fn balances(economy: &MacroEconomy) -> Balances {
    economy.local.iter().flat_map(|(market, node)| {
        node.goods.iter().filter(|(good, _)| economy.commodity_info(good).unwrap().1 != "local_service")
            .map(move |(good, row)| ((market.clone(), good.clone()),
                {
                    let [a,b,c,d,e] = node.seasonal.pantry.get(good).copied().unwrap_or_default();
                    let terminal = node.susu.as_ref().map_or(0., |port| port.stock(good)
                        + if good == "kerosene" { port.pending() } else if good == "coal" { port.moving() } else { 0. });
                    let field = node.assam.as_ref().map_or(0., |book| book.stock(good));
                    let field = field + node.balakhany.as_ref().map_or(0., |book| book.stock(good));
                    let field = field + node.grozny_pipe.as_ref().map_or(0., |book| book.stock(good));
                    let field = field + node.campina_pipe.as_ref().map_or(0., |book| book.stock(good));
                    let field = field + node.yuzovka.as_ref().map_or(0., |lot| lot.stock(good));
                    let field = field + node.yuzovka_coke.as_ref().map_or(0., |yard| yard.stock(good));
                    let terminal = terminal + node.aden.as_ref().filter(|_| good == "coal").map_or(0., |y| y.stock());
                    [row.inventory + node.opening_oil_tonnes(good) + terminal + field, node.relief_food.get(good).copied().unwrap_or(0.),a,b,c,d,e]
                }))
    }).collect()
}

pub(super) fn assam_leg(loading: bool, tonnes: f64, before: f64) {
    private_oil_leg(super::assam::CENTER,loading,tonnes,before)
}

pub(super) fn private_oil_leg(center: &str, loading: bool, tonnes: f64, before: f64) {
    let good = "crude_petroleum";
    mutation(Some(center), good, if loading { Kind::Dispatch } else { Kind::Arrival }, tonnes, before);
    ACTIVE.with_borrow_mut(|slot| {
        if let Some(tape) = slot.as_mut() {
            let mut add = |field: &'static str| {
                tape.transit.entry(((center.into(),good.into()),field)).or_default().add(tonnes);
            };
            if loading { add("dispatch"); } else { add("closed_gross"); add("arrival"); }
        }
    });
}

fn in_transit(economy: &MacroEconomy) -> BTreeMap<Key, Exact> {
    let mut balances = BTreeMap::<Key, Exact>::new();
    for (center, node) in &economy.local {
        if let Some(pipe) = node.grozny_pipe.as_ref().or(node.campina_pipe.as_ref()).filter(|p| p.moving() > 0.) {
            balances.entry((center.clone(),"crude_petroleum".into())).or_default().add(pipe.moving());
        }
    }
    if let Some(pipe) = economy.local.get(super::balakhany::CENTER).and_then(|n| n.balakhany.as_ref()) {
        if pipe.moving() > 0. {
            balances.entry((super::balakhany::CENTER.into(),"crude_petroleum".into())).or_default().add(pipe.moving());
        }
    }
    if let Some(book) = economy.local.get(super::assam::CENTER).and_then(|n| n.assam.as_ref()) {
        if book.rolling() > 0. {
            balances.entry((super::assam::CENTER.into(),"crude_petroleum".into())).or_default().add(book.rolling());
        }
    }
    for lot in economy.shipment_rows() {
        balances.entry((source(economy, lot).to_owned(), lot.commodity.clone()))
            .or_default().add(lot.units);
    }
    balances
}

const SIGNS: [f64; COLUMNS.len()] = [1., 1., 1., 1., -1., -1., 1., -1., -1., -1., -1., 1., 1., 1., 0.];
impl Row {
    fn error<const N: usize>(&self, before: [f64; N], after: [f64; N], arithmetic: bool) -> f64 {
        let mut total = Exact::default();
        for q in before { total.add(q); }
        for (i, terms) in self.0.iter().enumerate() {
            if arithmetic || i < Kind::Roundoff as usize { total.combine(terms, SIGNS[i]); }
        }
        for q in after { total.add(-q); }
        total.value()
    }
}

pub(crate) fn reclassify_spot(center: &str, good: &str, units: f64) {
    ACTIVE.with_borrow_mut(|slot| {
        if let Some(tape) = slot.as_mut() {
            tape.rows.entry((center.to_owned(), good.to_owned())).or_default().0[Kind::SpotOut as usize].add(-units);
        }
    });
}

fn csv(s: &str) -> String { format!("\"{}\"", s.replace('"', "\"\"")) }

mod run;

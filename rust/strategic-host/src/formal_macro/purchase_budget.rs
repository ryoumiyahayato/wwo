//! A single closed day auction. The planner never credits a wallet; each
//! uncloneable allowance lives only on the stack of that auction. Unspent
//! amounts expire when it returns, never during an individual supplier bid.
//! A previously booked shipment's real holds are already in Ledger.reserved.
use super::*;
use crate::formal_ledger::split_budget;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Room {
    pub ordinary: i64,
    pub staple: i64,
    pub import: i64,
    pub reorder: i64,
}

pub(crate) struct DailyBuyer {
    day: i64,
    unit: String,
    center: String,
    good: String,
    foreign: bool,
    left: i64,
    // This is the destination's existing physical receiving/working-capital
    // limit, NOT a second receipt or a source of money. Domestic transfers
    // use it even though only the carriage and customs leave the cash book.
    capital: i64,
    room: Room,
}

impl DailyBuyer {
    // A single last offer against this voucher. Cartage needs ordinary
    // cash, never import specie or projected retail receipts.
    pub(crate) fn cover_susu_cart(&mut self, fee:i64)->bool {
        if fee<=0 || fee>=self.left || fee>=self.capital || fee>self.room.ordinary {return false;}
        self.room.ordinary-=fee;
        self.left-=fee;
        self.capital-=fee;
        true
    }
    // Read-only ceiling before competing restart requests are apportioned.
    // This buyer has not received a shipment in the ordinary auction.
    pub(crate) fn restart_limits(&self, opening: &OpeningRoom, domestic: bool,
        cash: i64, reorder: i64, import: i64, capital: f64) -> (i64, i64, f64) {
        let (common, foreign) = opening.0.get(&self.unit).copied().unwrap_or_default();
        let (local, receiving) = opening.1.get(&self.center).copied().unwrap_or_default();
        let fees = cash.min(self.room.ordinary + common) + reorder.min(self.room.reorder + local);
        let separate = if domestic { MAX_AMOUNT } else { import.min(self.room.import + foreign) };
        (fees, separate, capital.min((self.capital + receiving) as f64))
    }

    pub(crate) fn request(day: i64, unit: &str, center: &str, good: &str) -> Self {
        Self { day, unit: unit.into(), center: center.into(), good: good.into(),
            foreign: false, left: 0, capital: 0, room: Room::default() }
    }

    // Competing origins bid for the SAME warehouse order. Count the
    // receiving target once, never once per train, route or spot window.
    pub(crate) fn consider(&mut self, centimes: i64, foreign: bool) {
        self.left = self.left.max(centimes.min(MAX_AMOUNT));
        self.foreign |= foreign;
    }

    pub(super) fn check(&self, now: i64, unit: &str, center: &str, good: &str) -> io::Result<Room> {
        if now < 0 || now / MINUTES_PER_DAY != self.day || self.unit != unit
            || self.center != center || self.good != good {
            return Err(invalid("market voucher does not cover this day or buyer"));
        }
        Ok(self.room)
    }

    // Internal transfers need only freight and duties. A discretionary
    // import grant can cover goods, never freight, duties or domestic lots.
    pub(crate) fn limits(&self, domestic: bool, ordinary: i64, staple: i64,
        reorder: i64, import: i64) -> (i64, i64) {
        let fee_room = ordinary.min(self.room.ordinary) + staple.min(self.room.staple)
            + reorder.min(self.room.reorder);
        let ordinary = fee_room.min(self.left);
        let separate = if domestic { MAX_AMOUNT }
            else { import.min(self.room.import).min(self.left - ordinary) };
        (ordinary, separate)
    }

    // Necessary (not sufficient) for a quote. Import-only principal
    // cannot pay carriage. Live limits and debit still validate each lot.
    pub(crate) fn has_room(&self) -> bool {
        self.left > 0 && self.capital > 0
            && (self.room.ordinary > 0 || self.room.staple > 0 || self.room.reorder > 0)
    }

    pub(crate) fn receiving_cap(&self, live: f64) -> f64 {
        live.min(self.capital as f64)
    }

    pub(super) fn amount(&self) -> i64 { self.left }

    /// Calculate a candidate closing state. Commit only *after* the real
    /// ledger batch posts; no incoming payment or cancellation replenishes
    /// a different center or commodity in the same auction.
    pub(super) fn debit(&self, bill: i64, value: i64, debit: Room) -> io::Result<(Room, i64)> {
        if !(1..=self.left).contains(&bill) || !(1..=self.capital).contains(&value)
            || !(0..=self.room.ordinary).contains(&debit.ordinary)
            || !(0..=self.room.staple).contains(&debit.staple)
            || !(0..=self.room.reorder).contains(&debit.reorder)
            || !(0..=self.room.import).contains(&debit.import)
            || debit.ordinary + debit.staple + debit.reorder + debit.import != bill {
            return Err(invalid("daily market purchase exceeds approved source"));
        }
        Ok((Room { ordinary: self.room.ordinary - debit.ordinary, staple: self.room.staple - debit.staple,
            import: self.room.import - debit.import, reorder: self.room.reorder - debit.reorder }, self.capital - value))
    }

    pub(super) fn commit(&mut self, bill: i64, (closing, capital): (Room, i64)) {
        self.left -= bill;
        self.room = closing;
        self.capital = capital;
    }
}

type OpeningRoom = (BTreeMap<String, (i64, i64)>, BTreeMap<String, (i64, i64)>);

// The same integer largest-remainder splitter as weekly operations, with a
// daily stable tie rotation. Procurement keys are canonical center/product
// index pairs, not candidate order or a count of competing suppliers.
fn allocate(day: i64, requests: &mut BTreeMap<usize, DailyBuyer>,
    available: impl Fn(&str) -> (i64, i64, i64), local: impl Fn(&str) -> (i64, i64)) {
    type Requests = BTreeMap<String, BTreeMap<String, i64>>;
    let mut ordinary = Requests::new();
    let mut food = Requests::new();
    let mut import = Requests::new();
    let mut reorder = Requests::new();
    for (index, buyer) in requests.iter() {
        let key = index.to_string();
        let add = |book: &mut Requests, owner: &str| {
            book.entry(owner.into()).or_default().insert(key.clone(), buyer.left);
        };
        add(&mut ordinary, &buyer.unit);
        if local::staple(&buyer.good) { add(&mut food, &buyer.unit); }
        if buyer.foreign { add(&mut import, &buyer.unit); }
        add(&mut reorder, &buyer.center);
    }
    let mut distribute = |cash: i64, needs: &BTreeMap<String, i64>, set: fn(&mut Room, i64)| {
        if cash <= 0 { return; }
        for (k, amount) in split_budget(cash, needs, day) {
            set(&mut requests.get_mut(&k.parse::<usize>().unwrap()).unwrap().room, amount);
        }
    };
    for (unit, needs) in ordinary {
        let (common, protected, imports) = available(&unit);
        distribute(common, &needs, |r, n| r.ordinary = n);
        if let Some(needs) = food.get(&unit) { distribute(protected, needs, |r, n| r.staple = n); }
        if let Some(needs) = import.get(&unit) { distribute(imports, needs, |r, n| r.import = n); }
    }
    for (center, needs) in &reorder {
        distribute(local(center).0, needs, |r, n| r.reorder = n);
    }
    for (center, needs) in reorder {
        for (k, n) in split_budget(local(&center).1, &needs, day) {
            requests.get_mut(&k.parse::<usize>().unwrap()).unwrap().capital = n;
        }
    }
}

impl MacroEconomy {
    // One real minimum invoice per target. Retain its first voucher, adding
    // only the uncovered principal/charges from still unassigned opening room.
    // Debit each allocation before the next source, including the coal round.
    pub(crate) fn approve_restarts(day: i64, buyers: &mut [Option<DailyBuyer>],
        quotes: &BTreeMap<usize, (i64, i64, bool)>, opening: &mut OpeningRoom) {
        for (&target, &(_, bill, _)) in quotes {
            let buyer = buyers[target].as_mut().unwrap();
            buyer.left = buyer.left.max(bill);
        }
        for source in 0..4 {
            let mut asks = BTreeMap::<String, BTreeMap<String, i64>>::new();
            for (&target, &(value, bill, foreign)) in quotes {
                let buyer = buyers[target].as_ref().unwrap();
                let imported = if foreign { value.min(buyer.room.import) } else { 0 };
                let gap = (bill - buyer.room.ordinary - buyer.room.reorder - imported).max(0);
                let (key, amount) = match source {
                    0 => (&buyer.center, value - buyer.capital),
                    1 => (&buyer.unit, gap),
                    2 => (&buyer.center, gap),
                    _ if foreign => (&buyer.unit, gap.min(value - imported)),
                    _ => continue,
                };
                if amount > 0 { asks.entry(key.clone()).or_default().insert(target.to_string(), amount); }
            }
            for (key, needs) in asks {
                let pool = match source {
                    0 => &mut opening.1.get_mut(&key).unwrap().1,
                    1 => &mut opening.0.get_mut(&key).unwrap().0,
                    2 => &mut opening.1.get_mut(&key).unwrap().0,
                    _ => &mut opening.0.get_mut(&key).unwrap().1,
                };
                if *pool <= 0 { continue; }
                for (id, amount) in split_budget(*pool, &needs, day) {
                    let buyer = buyers[id.parse::<usize>().unwrap()].as_mut().unwrap();
                    *pool -= amount;
                    match source {
                        0 => buyer.capital += amount,
                        1 => buyer.room.ordinary += amount,
                        2 => buyer.room.reorder += amount,
                        _ => buyer.room.import += amount,
                    }
                }
            }
        }
    }

    // Freeze only unassigned opening room. Unspent vouchers stay with their
    // original buyers. Today's sales cannot enlarge either limit.
    pub(crate) fn unassigned_coal_room(&self, ledger: &Ledger, grants: &BTreeMap<usize, DailyBuyer>)
        -> (BTreeMap<String, (i64, i64)>, BTreeMap<String, (i64, i64)>) {
        let mut units: BTreeMap<_, _> = self.markets.keys().map(|u| (u.clone(),
            (self.trade_budget(u, ledger), self.discretionary_import_budget(u)))).collect();
        let mut stores: BTreeMap<_, _> = self.local.iter().map(|(c, node)| (c.clone(),
            (self.reorder_cash(c), (node.producer_cash.floor() as i64).clamp(0, MAX_AMOUNT)))).collect();
        for buyer in grants.values() {
            if let Some((cash, import)) = units.get_mut(&buyer.unit) {
                *cash = (*cash - buyer.room.ordinary).max(0);
                *import = (*import - buyer.room.import).max(0);
            }
            if let Some((cash, capital)) = stores.get_mut(&buyer.center) {
                *cash = (*cash - buyer.room.reorder).max(0);
                *capital = (*capital - buyer.capital).max(0);
            }
        }
        (units, stores)
    }

    pub(crate) fn approve_coal_buyers(day: i64, requests: &mut BTreeMap<usize, DailyBuyer>,
        room: &(BTreeMap<String, (i64, i64)>, BTreeMap<String, (i64, i64)>)) {
        allocate(day, requests, |unit| {
            let (cash, import) = room.0.get(unit).copied().unwrap_or_default();
            (cash, 0, import)
        }, |center| room.1.get(center).copied().unwrap_or_default());
    }

    pub(crate) fn approve_buyers(&self, day: i64, requests: &mut BTreeMap<usize, DailyBuyer>, ledger: &Ledger) {
        allocate(day, requests, |unit| (self.trade_budget(unit, ledger),
            self.any_staple_budget(unit, ledger), self.discretionary_import_budget(unit)),
            |center| (self.reorder_cash(center), self.local.get(center)
                .map_or(0, |node| (node.producer_cash.floor() as i64).clamp(0, MAX_AMOUNT))));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plan(order: [usize; 3]) -> BTreeMap<usize, DailyBuyer> {
        let mut buyers = BTreeMap::new();
        for i in order {
            let (center, good) = [("port", "wheat"), ("port", "coal"), ("inland", "coal")][i];
            let mut buyer = DailyBuyer::request(4, "common", center, good);
            buyer.consider(100, i != 2);
            buyer.consider(90, false); // competing offer, not a second business
            buyers.insert(i, buyer);
        }
        allocate(4, &mut buyers, |_| (90, 25, 0), |center| if center == "port" { (20, 100) } else { (0, 100) });
        buyers
    }

    #[test]
    fn p490_three_buyers_one_payer_are_isolated_in_both_orders() {
        for order in [[0,1,2], [2,1,0], [1,0,2]] {
            let mut book = plan(order);
            let original = book[&2].room;
            assert_eq!(original, Room { ordinary: 30, ..Room::default() });
            assert_eq!(book[&0].limits(false, 90, 25, 20, 0), (65, 0));
            assert_eq!(book[&1].limits(false, 90, 25, 20, 0), (40, 0));
            for i in order.into_iter().filter(|&i| i != 2) {
                let b = book.get_mut(&i).unwrap();
                let room = b.room;
                assert_eq!(b.receiving_cap(1_000.), 50.);
                assert!(b.debit(30, 51, Room { ordinary: 30, ..Room::default() }).is_err());
                assert!(b.debit(31, 1, Room { ordinary: 31, ..Room::default() }).is_err());
                assert_eq!(b.room, room);
                let bill = if i == 0 { 65 } else { 40 };
                b.commit(bill, b.debit(bill, 35, room).unwrap());
                assert_eq!(b.receiving_cap(1_000.), 15.);
                assert_eq!(book[&2].receiving_cap(1_000.), 100.);
                let b = &book[&i];
                assert_eq!(b.limits(false, MAX_AMOUNT, MAX_AMOUNT, MAX_AMOUNT, MAX_AMOUNT), (0, 0));
                assert_eq!(book[&2].room, original);
            }
            let b = &book[&2];
            assert!(b.check(4 * MINUTES_PER_DAY, "common", "inland", "coal").is_ok());
            for (day, unit, center, good) in [(5, "common", "inland", "coal"), (4, "other", "inland", "coal"),
                (4, "common", "port", "coal"), (4, "common", "inland", "wheat")] {
                assert!(b.check(day * MINUTES_PER_DAY, unit, center, good).is_err());
            }
        }
    }

    #[test]
    fn p490_real_cart_three_lines_cannot_reuse_a_later_sale_or_another_grant() {
        let now = 4 * MINUTES_PER_DAY;
        let market = "market:pool";
        let payer = Ledger::market_account_id(market);
        for order in [[0,1,2], [2,1,0], [1,0,2]] {
            let mut l = Ledger::initialize_people([("person:local", 200)]).unwrap();
            l.open_firm("firm:seller", "account:seller", 0).unwrap();
            l.ensure_transport_account().unwrap();
            l.buy_from_market("person:local", market, "opening", 90, 0).unwrap();
            let mut buyers = BTreeMap::new();
            for i in order {
                let mut b = DailyBuyer::request(4, "unit", "port", ["wheat", "coal", "rice"][i]);
                b.consider(100, true);
                buyers.insert(i, b);
            }
            allocate(4, &mut buyers, |_| (l.market_cash(market), 0, 0), |_| (0, 60));
            l.buy_from_market("person:local", market, "late", 50, now).unwrap();
            for (index, i) in order.into_iter().enumerate() {
                let b = buyers.get_mut(&i).unwrap();
                let room = b.check(now, "unit", "port", &b.good).unwrap();
                let (limit, _) = b.limits(false, l.market_cash(market), 0, 0, 0);
                assert_eq!(limit, 30);
                let shipment = format!("formal_shipment:{}", i + 1);
                let before = l.snapshot();
                assert!(l.checkout_cargo(&shipment, "port", &b.good, &payer, "account:seller",
                    i as u64 + 1, 21, 4, 6, limit, now).is_err());
                assert_eq!(l.snapshot(), before);
                let next = b.debit(30, 20, room).unwrap();
                l.checkout_cargo(&shipment, "port", &b.good, &payer, "account:seller",
                    i as u64 + 1, 20, 4, 6, limit, now).unwrap();
                b.commit(30, next);
                assert_eq!(b.receiving_cap(10_000.), 0.);
                assert_eq!(b.limits(false, l.market_cash(market), 0, 0, 0), (0,0));
                assert_eq!(l.market_cash(market), 140 - 30 * (index as i64 + 1));
                assert_eq!(l.held_import_duty(&shipment, &payer).unwrap(), 6);
            }
            assert_eq!(l.default_account(market).unwrap().reserved, 18);
            assert_eq!(l.default_account("firm:seller").unwrap().cash, 60);
            assert_eq!(l.market_cash(market), 50);
            assert_eq!(l.cash_conservation(), (200, 200));
            let saved = l.snapshot();
            let l = Ledger::restore(&saved, true).unwrap();
            assert_eq!(l.snapshot(), saved);
        }
    }

    #[test]
    fn p490_closed_grants_cannot_reopen_on_receipts() {
        let mut b = DailyBuyer::request(4, "u", "port", "wheat");
        b.consider(50, true);
        b.capital = 100;
        b.room.import = 30;
        assert!(!b.has_room());
        for room in [
            Room { ordinary: 1, ..Room::default() },
            Room { reorder: 1, ..Room::default() },
            Room { staple: 1, ..Room::default() },
        ] {
            b.room = room;
            assert!(b.has_room());
            let closing = b.debit(1, 1, room).unwrap();
            b.commit(1, closing);
            assert!(!b.has_room());
            assert_eq!(b.limits(false, 1000, 1000, 1000, 1000), (0, 0));
        }
        b.room.ordinary = 100;
        b.capital = 0;
        assert!(!b.has_room());
        b.capital = 1;
        b.left = 0;
        assert!(!b.has_room());
    }

    #[test]
    fn p490_import_grant_is_not_freight_or_domestic_money() {
        let mut single = BTreeMap::new();
        let mut b = DailyBuyer::request(4, "u", "home", "cotton");
        b.consider(100, true);
        single.insert(0, b);
        allocate(4, &mut single, |_| (15, 0, 30), |_| (0, 100));
        let b = &single[&0];
        assert_eq!(b.limits(false, 100, 100, 100, 100), (15, 30));
        assert_eq!(b.limits(true, 100, 100, 100, 100), (15, MAX_AMOUNT));
        assert!(b.debit(16, 1, Room { ordinary: 16, ..Room::default() }).is_err());
        let mut domestic = DailyBuyer::request(4, "u", "home", "coal");
        domestic.consider(100, false);
        single.insert(1, domestic);
        allocate(4, &mut single, |_| (20, 0, 30), |_| (0, 100));
        assert_eq!(single[&0].room.import, 30);
        assert_eq!(single[&1].room.import, 0);
    }
}

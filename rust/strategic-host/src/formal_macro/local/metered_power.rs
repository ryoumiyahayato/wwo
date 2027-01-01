//! Same-shift concession orders. Only the metered household pays the retail
//! invoice. A plant's net wholesale invoice still needs independent funding.
use super::*;
use crate::formal_enterprise::IndustrialPlant;
use crate::formal_macro::paris_lighting::arcs::ArcService;
use crate::formal_household::demand::{self, Account, Good, ServiceBudget, Tier};
mod avenue;
mod dispatch;
mod tail;
mod reserve;
pub(crate) use dispatch::ShiftMeter;

const POWER: &str = "electricity_service";
pub(super) const SITE: &str = "site:paris_clichy_1890";

#[derive(Clone, Default, Serialize)]
pub struct MeterReceipt {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) watch: Option<Box<dispatch::Watch>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub dispatch: Option<Box<ShiftMeter>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub prepayment: Option<demand::MeterPrepayment>,
    pub unsigned_kwh: u64,
    pub undelivered_kwh: u64,
    pub retail_paid_centimes: u64,
    pub retail_exact_centimes: f64,
    pub rounding_centimes: f64,
    // Contributions to the existing pooled accounts before taxes and
    // redistribution. These are not additional cash payments to the firm.
    pub distributor_centimes: f64,
    pub producer_pool_centimes: f64,
    pub gross_wage_centimes: f64,
    pub net_wage_claim_centimes: [f64; 5],
    pub factory_wage_paid_centimes: [i64; 5],
    pub named_wage_paid_centimes: [i64; 5],
    pub unpaid_whole_centimes: [i64; 5],
    pub opening_fraction_centimes: [f64; 5],
    pub mixed_retired_centimes: [f64; 5],
    pub fractional_balance_centimes: [f64; 5],
}

#[derive(Clone, Default, Serialize)]
pub struct MeterContract {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) reserve: Option<Box<reserve::WatchOffer>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub receipt: Option<Box<MeterReceipt>>,
    pub status: &'static str,
    pub quote_source: &'static str,
    pub commission_rate: f64,
    pub retail_ticks_per_mwh: u64,
    pub wholesale_centimes_per_mwh: f64,
    pub batches: i64,
    pub replacement_centimes: f64,
    pub payroll_centimes: f64,
    pub wanted_kwh: [u64; 5],
    pub affordable_kwh: [u64; 5],
    pub signed_kwh: [u64; 5],
    pub reserved_centimes: [u64; 5],
    pub released_centimes: [u64; 5],
    #[serde(skip)]
    pub(super) held: [i64; 5],
    #[serde(skip)]
    pub(super) carry: Option<[u32; 5]>,
    #[serde(skip)]
    pub(super) minute: i64,
    #[serde(skip)]
    pub(crate) direct_batches: Option<i64>,
    #[serde(skip)]
    pub(crate) refit_batches: Option<(i64, u64)>,
    #[serde(skip)]
    pub(crate) original_batches: Option<i64>,
}

impl MeterContract {
    pub(super) fn units(&self) -> u64 { self.signed_kwh.iter().sum() }

    // A refit keeps the residential service but not the original machine's
    // partial-batch dispatch. Only the signed portion enters the feeder.
    pub(super) fn replacement_entry(&self, day: i64, gross: i64) -> io::Result<(i64, u64)> {
        let sent = gross.min(self.units() as i64);
        if sent == 0 { return Ok((0, 0)); }
        let peak = dispatch::lighting::shift_peak(day, sent as u64, false, true, false)
            .ok_or_else(|| invalid("Clichy replacement exceeds residential window"))?;
        Ok((sent, peak))
    }
    fn hold(&self, center: &str, class: usize) -> String {
        format!("metered-power:{center}:{}:{class}", self.minute)
    }

    fn reserve(&mut self, ledger: &mut Ledger, center: &str) -> io::Result<()> {
        for c in 0..5 {
            let amount = demand::precise_expense(self.signed_kwh[c], self.retail_ticks_per_mwh);
            if amount == 0 { continue; }
            let account = ledger.opening_class_account(center, c)?;
            ledger.reserve(&self.hold(center, c), &account, amount as i64)?;
            self.held[c] = amount as i64;
            self.reserved_centimes[c] = amount;
        }
        Ok(())
    }

    pub(super) fn release(&mut self, ledger: &mut Ledger, center: &str) -> io::Result<()> {
        for c in 0..5 {
            if self.held[c] == 0 { continue; }
            ledger.release(&self.hold(center, c), self.held[c])?;
            self.held[c] = 0;
        }
        Ok(())
    }
}

impl MacroEconomy {
    pub(crate) fn clichy_dispatch(&self, plant: &IndustrialPlant, center: &str) -> bool {
        if !self.inputs.industry_clichy_dispatch || !plant.shared_crew() { return false; }
        let original = if self.inputs.industry_clichy_crew { plant.salin_first_batches() } else { plant.daily_capacity };
        (1..=10).contains(&original)
            && center == crate::formal_macro::paris_lighting::CENTER
            && plant.outputs.get(POWER) == Some(&60)
            && plant.inputs.get("coal") == Some(&50)
            && plant.workers_per_batch == 9 && plant.shift_hours() == 8
    }

    // Before the tariff auction, protect every physically possible lighting
    // load, even if it will be unfunded. Only the original bays serve arcs.
    pub(crate) fn nanterre_watch_batches(&self, plant: &IndustrialPlant, day: i64) -> i64 {
        use crate::formal_macro::paris_lighting::{arcs, batignolles, CENTER};
        let capacity = plant.shift_capacity();
        if !self.clichy_dispatch(plant, CENTER) || day <= 0 { return capacity; }
        let lot = plant.outputs[POWER] as u64;
        let original = plant.salin_first_batches();
        let domestic = capacity.min(dispatch::lighting::home_limit(day, true).div_ceil(lot) as i64);
        // At fixed lamp settings the least home load reaching a batch has
        // the lowest peak. Test both streets and each separately.
        for n in (domestic + 1..=capacity.min(original)).rev() {
            for (avenue, square) in [(true, true), (true, false), (false, true)] {
                let public = u64::from(avenue) * arcs::KWH + u64::from(square) * batignolles::KWH;
                let homes = ((n - 1) as u64 * lot).saturating_sub(public) + 1;
                if dispatch::entry_fits(day, homes, avenue, square, n, original) { return n; }
            }
        }
        domestic
    }

    // Only the retained installation used river water without a catalogue
    // construction input. An additional bay keeps its own full recipe.
    pub(crate) fn clichy_cement_offset(&self, plant: &IndustrialPlant, center: &str) -> i64 {
        if self.inputs.industry_clichy_crew && self.clichy_dispatch(plant, center) {
            plant.salin_first_batches()
        } else { 0 }
    }

    pub(crate) fn metered_contract(&self, plant: &IndustrialPlant, center: &str) -> Option<(u64, f64)> {
        if !self.inputs.metered_power || !plant.clichy_meter() { return None; }
        let power = self.local.get(center)?.power.as_ref().filter(|p| !p.released)?;
        let contract = power.circuits.as_ref()?.contract.as_ref()?;
        let units = self.avenue_terms(plant, center).map_or_else(|| contract.units(), |orders| orders.total());
        Some((units, contract.wholesale_centimes_per_mwh))
    }

    pub(crate) fn release_metered_power(&mut self, ledger: &mut Ledger) -> io::Result<()> {
        if self.inputs.metered_power {
            for (center, node) in &mut self.local {
                if let Some(circuits) = node.power.as_mut().and_then(|p| p.circuits.as_mut()) {
                    if let Some(service) = &mut circuits.avenue { service.release(ledger)?; }
                    if let Some(service) = &mut circuits.square { service.release(ledger)?; }
                    if let Some(line) = &mut circuits.contract { line.release(ledger, center)?; }
                }
            }
        }
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn prepare_metered_power(&mut self, plant: &IndustrialPlant, center: &str,
        pop: &LocalInputs, crew: i64, wage_bp: u16, capacity: i64, ledger: &mut Ledger,
        minute: i64, commit: bool) -> io::Result<()> {
        if !self.inputs.metered_power || !plant.clichy_meter() { return Ok(()); }
        let node = self.local.get(center).ok_or_else(|| invalid("missing concession market"))?;
        let meter = node.power.as_ref().filter(|m| !m.released)
            .ok_or_else(|| invalid("missing live concession meter"))?;
        let classes = node.class_accounts.ok_or_else(|| invalid("missing metered household budgets"))?;
        let wallets = ledger.household_wallets(center, minute)?;
        let accounts = std::array::from_fn(|c| Account {
            cash: wallets[c].available.saturating_sub(pop.reserved_household_cash[c].ceil() as i64).max(0) as u64,
            // The prior close paid this sum after checkout. The cash above
            // already contains it; only the income/savings split changes.
            income: wallets[c].income.saturating_add(if self.inputs.industry_clichy_settlement {
                classes[c].closing_income.unwrap_or(0)
            } else { 0 }).max(0) as u64,
            spending: 0,
        });
        let i = self.inputs.indexes[POWER];
        let goods = &self.inputs.commodities;
        let mut quotes: Vec<_> = goods.iter().map(|g| Good {
            tier: if g.category == "local_service" { Tier::Ordinary }
                else { demand::tier(&g.commodity_id).unwrap_or(Tier::Affluent) },
            staple: staple(&g.commodity_id),
            price: node.goods[&g.commodity_id].ask_ticks() as u64,
            reference_price: (g.base_price_centimes.max(1) * PRICE_SCALE) as u64,
        }).collect();
        let connected = meter.residential_shares().unwrap_or(pop.classes);
        let split_oil = self.inputs.industry_clichy_basket && node.import_lamp_market(&self.inputs)
            && node.lighting_oil.as_ref().is_some_and(|oil| oil.day == meter.day && oil.household_oil.is_some());
        let mut bid = |ticks: u64| {
            quotes[i].price = ticks;
            let mut budget = ServiceBudget::power(i, meter.residential_connection_limit, pop.people);
            if let Some(served) = meter.residential_people_by_class {
                budget.restrict_to(served, pop.classes);
            }
            let mut wanted = [0; 5];
            let mut residues = [0; 5];
            let offers = demand::preview_service(&quotes, accounts, &mut budget, |j,c,factor| {
                let id = &goods[j].commodity_id;
                let share = if j == i { connected[c] } else { pop.classes[c] };
                let need = pop.basket.get(id.as_str()).copied().unwrap_or_default() * share;
                let held = node.seasonal.holding(id, c);
                let mut carry = node.household_remainders.get(id).map_or(0, |r| r[c]);
                let scale = classes[c].living.scale(quotes[j].tier, factor);
                if split_oil && id == "kerosene" {
                    let missing = (classes[c].lamp_need(c, need, quotes[j].tier) - held).max(0.);
                    let (today, _) = split_lamp_need(need, scale, held, missing);
                    // A tariff quote advances only its own copy of the oil carry.
                    return carryover::order(&mut carry, today, demand::BP);
                }
                let q = carryover::order(&mut carry, (need - held).max(0.), scale);
                if j == i { wanted[c] = q; residues[c] = carry; }
                q
            });
            (wanted, offers.by_class[i], budget, residues)
        };
        let pay = self.shift_pay(plant, center, crew, wage_bp);
        let retained = self.clichy_cement_offset(plant, center);
        if retained > 0 && plant.shift_capacity() > retained && plant.inputs.get("cement") != Some(&1) {
            return Err(invalid("invalid Clichy additional generator inputs"));
        }
        let skip = |id: &str| if id == "cement" { retained } else { 0 };
        let material = plant.inputs.iter().filter(|(id, _)| skip(id) == 0).map(|(id, q)|
            node.goods[id].input_price() * *q as f64 / 1000.).sum::<f64>();
        let added = if retained == 0 { 0. } else {
            plant.inputs.get("cement").map_or(0., |q| node.goods["cement"].input_price() * *q as f64 / 1000.)
        };
        let lot = plant.outputs[POWER] as u64;
        let spot_cost = |n: i64| plant.inputs.iter().map(|(id, qty)| {
            let q = ((n - skip(id)).max(0).saturating_mul(*qty) - plant.remaining_material_milli(id)).max(0);
            q as f64 / 1000. * node.goods[id].input_price()
        }).sum::<f64>();
        // As in the funding pass, an absent input permits one conditional
        // procurement inquiry. Never quote a long run on an empty shelf.
        let on_shelf = plant.inputs.iter().fold(capacity, |limit, (id, qty)| {
            let stock = (node.goods[id].inventory.max(0.) * 1000.).floor() as i64;
            limit.min((plant.remaining_material_milli(id).saturating_add(stock) / qty).saturating_add(skip(id)))
        });
        let scheduled = capacity;
        let capacity = capacity.min(on_shelf.max(1));
        let direct = self.clichy_dispatch(plant, center);
        // A replacement generator does not extend the residential feeder
        // or acquire the original 440 V municipal service connections.
        let entry = self.inputs.industry_clichy_entry;
        let lighting = (direct || entry) && self.inputs.industry_clichy_lighting;
        let home_limit = dispatch::lighting::home_limit(meter.day, lighting);
        let mut best = MeterContract {
            minute, status: "no_profitable_bid", commission_rate: RETAIL_COMMISSION,
            quote_source: if lighting && !direct {
                "clichy_evening_replacement_method_shift_pay_and_retail_commission"
            } else if lighting {
                "clichy_evening_coal_shift_pay_and_retail_commission"
            } else if direct {
                "clichy_direct_coal_shift_pay_and_retail_commission"
            } else { "local_replacement_shift_pay_and_retail_commission" },
            ..Default::default()
        };
        // The lowest possible tick bounds demand. Search whole kWh, including
        // part of a final batch. For each quantity the lowest viable price is
        // the first tick above replacement and payroll, net of distribution.
        let (maximum, _, mut budget, _) = bid(1);
        let bound = maximum.iter().sum::<u64>().min(lot.saturating_mul(capacity.max(0) as u64))
            .min(home_limit);
        if home_limit == 0 { best.status = "no_home_lighting_window"; }
        if capacity <= 0 { best.status = "no_shift"; }
        if budget.connected <= 0. { best.status = "not_connected"; }
        for units in (1..=bound).rev() {
            let n = units.div_ceil(lot) as i64;
            let tail = units - (n - 1) as u64 * lot;
            if tail * 40 < lot { continue; }
            let payroll = pay.total(n);
            let replacement = material * n as f64 + added * (n - retained).max(0) as f64;
            let cost = replacement + payroll;
            let marginal = material + (if n > retained { added } else { 0. }) + payroll - pay.total(n - 1);
            let floor = (cost / units as f64).max(marginal / tail as f64);
            let spot = spot_cost(n);
            let scale = 1000. * PRICE_SCALE as f64 / (1. - RETAIL_COMMISSION);
            let rounded_floor = (spot.round() + payroll.round() - 0.5) / units as f64;
            let ticks = ((floor * scale).floor() as u64).saturating_add(1)
                .max((rounded_floor * scale).ceil() as u64);
            if ticks > (i64::from(i32::MAX) * PRICE_SCALE) as u64
                || best.batches > 0 && ticks >= best.retail_ticks_per_mwh { continue; }
            let wholesale = ticks as f64 / PRICE_SCALE as f64 * (1. - RETAIL_COMMISSION);
            let gross = wholesale * units as f64 / 1000.;
            if gross <= cost || gross.round() < spot.round() + payroll.round() { continue; }
            let (wanted, affordable, limits, carry) = bid(ticks);
            let accepted = affordable.iter().sum::<u64>() >= units;
            if !accepted && best.retail_ticks_per_mwh != 0 && ticks >= best.retail_ticks_per_mwh { continue; }
            if !accepted && best.batches > 0 { continue; }
            budget = limits;
            best.retail_ticks_per_mwh = ticks;
            best.wholesale_centimes_per_mwh = wholesale;
            best.wanted_kwh = wanted;
            best.carry = Some(carry);
            best.affordable_kwh = affordable;
            best.replacement_centimes = replacement;
            best.payroll_centimes = payroll;
            if accepted {
                best.status = "accepted";
                best.batches = n;
                best.signed_kwh = demand::allocate_stock(units, affordable);
            }
        }
        if retained > 0 && best.batches > retained {
            best.quote_source = "clichy_evening_coal_added_cement_crews_and_retail_commission";
        }
        // Neither municipal service has an independent connection to an
        // added bay. Never shrink a household award to fit an arc order.
        let capacity = if retained > 0 { capacity.min(retained) } else { capacity };
        let mut avenue = meter.circuits.as_ref().and_then(|c| c.avenue.clone());
        let mut square = meter.circuits.as_ref().and_then(|c| c.square.clone());
        let paired = self.inputs.industry_batignolles;
        let market = &self.markets[&node.unit].id;
        let mut room = if paired {
            let limit = avenue.iter().chain(&square).map(|s| s.ceiling_centimes).min().unwrap_or(0);
            node.avenue_carbons.as_deref().and_then(|city|
                crate::formal_macro::paris_lighting::carbon::square::PublicRoom::open(
                    city, ledger, market, meter.day, limit, MAX_AMOUNT - node.receipts_due))
        } else { None };
        let mut earlier = 0;
        let fit = paired && lighting && direct && self.inputs.industry_clichy_tail
            && (avenue.is_some() || square.is_some());
        let offered = demand::allocate_stock(home_limit, best.affordable_kwh);
        let full = if fit { best.protected_homes(offered, lot) } else { Some(offered) };
        // Only the domestic auction is binding here. Keep its exact class
        // allocation and one copy of the original municipal spending room.
        let pair = room.filter(|_| self.inputs.industry_clichy_pair && fit
            && avenue.as_deref().is_some_and(|s| !s.square && avenue::ready(node, s, meter.day))
            && square.as_deref().is_some_and(|s| s.square && avenue::ready(node, s, meter.day))
            && full.is_some_and(|q| q.iter().sum::<u64>() > best.units()))
            .map(|free| (best.clone(), avenue.clone(), square.clone(), free));
        for service in avenue.iter_mut().chain(&mut square) {
            service.joint = false;
            // Preserve the uncapped funded amount for the unsigned balance.
            // Only the part physically serviceable tonight can be contracted.
            let Some(eligible) = full else {
                service.status = "no_spare_capacity";
                service.quoted_centimes = 0;
                continue;
            };
            let homes = eligible.iter().sum::<u64>();
            if entry && !direct {
                service.status = "missing_original_connection";
            } else if self.inputs.industry_clichy_settlement && direct
                && !avenue::ready(node, service, meter.day) {
                service.status = "missing_lamp_ticket";
            } else if paired && room.is_none() {
                service.status = "insufficient_funds";
            } else if service.square && (!paired || !lighting)
                || direct && (lighting && service.day != meter.day
                || dispatch::lighting::shift_peak(service.day, homes, earlier > 0 || !service.square,
                    lighting, service.square).is_none()) {
                service.status = "outside_direct_shift";
            } else {
                best.add_avenue(service, eligible, ledger, market, capacity, lot, material,
                    |n| pay.total(n), &spot_cost, MAX_AMOUNT - node.receipts_due, commit, earlier, room);
                if matches!(service.status, "quoted" | "accepted") {
                    earlier = service.quoted_centimes;
                    room = room.and_then(|r| r.after(earlier, service.maintenance_centimes));
                }
            }
        }
        if paired && lighting && direct && earlier == 0 {
            if let (Some(a), Some(b), Some(free), Some(eligible)) =
                (avenue.as_deref_mut(), square.as_deref_mut(), room, full) {
                best.joint_tail(a, b, eligible, ledger, market, capacity, lot, material,
                    |n| pay.total(n), &spot_cost, free, commit);
            }
            if let Some(free) = room.filter(|_| fit) {
                best.fit_public_tail(node, meter.day, &mut avenue, &mut square, ledger, market,
                    capacity, lot, material, |n| pay.total(n), &spot_cost, free, commit, None);
            }
        } else if let Some((mut line, mut street, mut park, free)) = pair {
            // A single provisional block can leave space for a second one
            // by trimming only unsigned demand. Nothing has been held yet.
            // The funding pass may have left a single or paired quote.
            // Keep the actual authorization, not that pass's tentative price.
            for s in street.iter_mut().chain(&mut park) {
                if s.status == "quoted" {
                    s.status = "authorized";
                    s.joint = false;
                    s.quoted_centimes = 0;
                    s.retail_ceiling_centimes = 0;
                }
            }
            let mut quoted = avenue.iter().chain(&square)
                .filter(|s| matches!(s.status, "quoted" | "accepted"));
            let first = quoted.next().map(|s| (s.square, s.quoted_centimes, best.units()));
            if first.is_some() && quoted.next().is_none() {
                line.fit_public_tail(node, meter.day, &mut street, &mut park, ledger, market,
                    capacity.min(best.batches), lot, material, |n| pay.total(n), &spot_cost, free, commit, first);
                if street.as_deref().is_some_and(|s| matches!(s.status, "quoted" | "accepted"))
                    && park.as_deref().is_some_and(|s| matches!(s.status, "quoted" | "accepted")) {
                    best = line;
                    avenue = street;
                    square = park;
                }
            }
        }
        let restock = self.inputs.industry_clichy_restock && direct && best.batches > 0
            && best.batches <= retained;
        let public_prices = [avenue.as_deref(), square.as_deref()].map(|order| order
            .filter(|s| matches!(s.status, "accepted" | "quoted")).map_or(0, |s| s.quoted_centimes));
        if restock {
            // Both passes fill the already priced watch before asking for any
            // more coal. No public ticket or household award is displaced.
            let homes = reserve::fit(&best, meter.day, best.batches, retained, public_prices);
            best.signed_kwh = homes;
        }
        if entry && direct && best.batches > 0 {
            let accepted = |s: &ArcService| matches!(s.status, "quoted" | "accepted");
            if !dispatch::entry_fits(meter.day, best.units(), avenue.as_deref().is_some_and(accepted),
                square.as_deref().is_some_and(accepted), best.batches, retained) {
                return Err(invalid("Clichy contract exceeds the staffed feeder"));
            }
        }
        if commit && direct && self.inputs.industry_clichy_reserve {
            let public = avenue.iter().chain(&square).any(|s| matches!(s.status, "accepted" | "quoted"));
            let offer = reserve::WatchOffer::quote(&best, meter.day,
                scheduled, retained, home_limit, plant.remaining_material_milli("coal"),
                (node.goods["coal"].inventory.max(0.) * 1000.).floor() as i64,
                material, pay.first, public, restock.then_some(public_prices));
            best.reserve = Some(Box::new(offer));
        }
        let circuits = self.local.get_mut(center).unwrap().power.as_mut().unwrap().circuits.as_mut()
            .ok_or_else(|| invalid("missing concession circuits"))?;
        if circuits.contract.as_ref().is_some_and(|old| old.held != [0; 5]) {
            return Err(invalid("duplicate concession hold"));
        }
        circuits.connected_people = budget.connected;
        circuits.discretionary_centimes_by_class = budget.available;
        circuits.residential_budget_centimes_by_class = budget.limits;
        circuits.contract = Some(Box::new(best));
        circuits.avenue = avenue;
        circuits.square = square;
        if commit {
            let line = circuits.contract.as_mut().unwrap();
            if let Err(error) = line.reserve(ledger, center) {
                if let Err(release) = line.release(ledger, center) {
                    return Err(io::Error::new(error.kind(), format!("{error}; meter release failed: {release}")));
                }
                return Err(error);
            }
            if let Some(service) = &mut circuits.avenue { service.reserve(ledger)?; }
            if let Some(service) = &mut circuits.square { service.reserve(ledger)?; }
        }
        Ok(())
    }
}

impl LocalMarket {
    // Capture the opening balance even if a closed plant skipped bidding.
    pub(super) fn open_meter_receipt(&mut self) {
        let Some(power) = self.power.as_mut().filter(|p| !p.released && p.residential_connection_limit > 0)
            else { return };
        let Some(circuits) = power.circuits.as_mut() else { return };
        let line = circuits.contract.get_or_insert_with(|| Box::new(MeterContract {
            status: "not_dispatched", ..Default::default()
        }));
        line.receipt = Some(Box::new(MeterReceipt {
            prepayment: self.clichy_meter_prepayment.map(|opening_ticks| demand::MeterPrepayment {
                opening_ticks, closing_ticks: opening_ticks, ..Default::default()
            }),
            opening_fraction_centimes: self.background_wages.factory_fraction(SITE),
            ..Default::default()
        }));
    }

    pub(super) fn finish_meter_receipt(&mut self, minute: i64, before_retail: [f64; 5]) {
        let Some(power) = self.power.as_mut() else { return };
        let Some(circuits) = power.circuits.as_mut() else { return };
        let Some(line) = circuits.contract.as_mut() else { return };
        let signed = line.units();
        let Some(receipt) = line.receipt.as_mut() else { return };
        // Only a posted basket can replace the saved meter balance.
        if let Some(balance) = receipt.prepayment {
            self.clichy_meter_prepayment = Some(balance.closing_ticks);
        }
        receipt.unsigned_kwh = line.affordable_kwh.iter().sum::<u64>().saturating_sub(signed);
        receipt.undelivered_kwh = signed.saturating_sub(power.purchased_milli_mwh);
        receipt.retail_paid_centimes = power.paid_centimes_by_class.iter().sum();
        receipt.retail_exact_centimes = power.purchased_milli_mwh as f64 * line.retail_ticks_per_mwh as f64
            / (1000. * PRICE_SCALE as f64);
        receipt.rounding_centimes = receipt.retail_paid_centimes as f64 - receipt.retail_exact_centimes;
        receipt.distributor_centimes = receipt.retail_paid_centimes as f64 * RETAIL_COMMISSION;
        receipt.producer_pool_centimes = receipt.retail_paid_centimes as f64 - receipt.distributor_centimes;
        receipt.gross_wage_centimes = circuits.generator_dispatch.get("firm:paris_clichy_1890")
            .and_then(|d| d.actual_payroll_centimes).unwrap_or_default();
        (receipt.factory_wage_paid_centimes, receipt.named_wage_paid_centimes, receipt.unpaid_whole_centimes)
            = self.background_wages.factory_remittance(minute, SITE);
        receipt.fractional_balance_centimes = self.background_wages.factory_fraction(SITE);
        for (c, original) in before_retail.into_iter().enumerate() {
            receipt.mixed_retired_centimes[c] += (original - receipt.fractional_balance_centimes[c]).max(0.);
        }
    }
}

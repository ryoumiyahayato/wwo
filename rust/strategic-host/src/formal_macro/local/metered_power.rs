//! Same-shift concession orders. Only the metered household pays the retail
//! invoice. A plant's net wholesale invoice still needs independent funding.
use super::*;
use crate::formal_enterprise::IndustrialPlant;
use crate::formal_household::demand::{self, Account, Good, ServiceBudget, Tier};

const POWER: &str = "electricity_service";

#[derive(Clone, Default, Serialize)]
pub struct MeterContract {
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
}

impl MeterContract {
    pub(super) fn units(&self) -> u64 { self.signed_kwh.iter().sum() }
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
    pub(crate) fn metered_contract(&self, plant: &IndustrialPlant, center: &str) -> Option<(u64, f64)> {
        if !self.inputs.metered_power || !plant.clichy_meter() { return None; }
        let power = self.local.get(center)?.power.as_ref().filter(|p| !p.released)?;
        let contract = power.circuits.as_ref()?.contract.as_ref()?;
        Some((contract.units(), contract.wholesale_centimes_per_mwh))
    }

    pub(crate) fn release_metered_power(&mut self, ledger: &mut Ledger) -> io::Result<()> {
        if self.inputs.metered_power {
            for (center, node) in &mut self.local {
                if let Some(line) = node.power.as_mut().and_then(|p| p.circuits.as_mut())
                    .and_then(|c| c.contract.as_mut()) {
                    line.release(ledger, center)?;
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
            income: wallets[c].income.max(0) as u64,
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
        let mut bid = |ticks: u64| {
            quotes[i].price = ticks;
            let mut budget = ServiceBudget::power(i, meter.residential_connection_limit, pop.people);
            let mut wanted = [0; 5];
            let mut residues = [0; 5];
            let offers = demand::preview_service(&quotes, accounts, &mut budget, |j,c,factor| {
                let id = &goods[j].commodity_id;
                let need = pop.basket.get(id.as_str()).copied().unwrap_or_default() * pop.classes[c];
                let need = (need - node.seasonal.holding(id,c)).max(0.);
                let mut carry = node.household_remainders.get(id).map_or(0, |r| r[c]);
                let q = carryover::order(&mut carry, need, classes[c].living.scale(quotes[j].tier, factor));
                if j == i { wanted[c] = q; residues[c] = carry; }
                q
            });
            (wanted, offers.by_class[i], budget, residues)
        };
        let pay = self.shift_pay(plant, center, crew, wage_bp);
        let material = plant.inputs.iter().map(|(id, q)|
            node.goods[id].input_price() * *q as f64 / 1000.).sum::<f64>();
        let lot = plant.outputs[POWER] as u64;
        // As in the funding pass, an absent input permits one conditional
        // procurement inquiry. Never quote a long run on an empty shelf.
        let on_shelf = plant.inputs.iter().fold(capacity, |limit, (id, qty)| {
            let stock = (node.goods[id].inventory.max(0.) * 1000.).floor() as i64;
            limit.min(plant.remaining_material_milli(id).saturating_add(stock) / qty)
        });
        let capacity = capacity.min(on_shelf.max(1));
        let mut best = MeterContract {
            minute, status: "no_profitable_bid", commission_rate: RETAIL_COMMISSION,
            quote_source: "local_replacement_shift_pay_and_retail_commission",
            ..Default::default()
        };
        // The lowest possible tick bounds demand. Search whole kWh, including
        // part of a final batch. For each quantity the lowest viable price is
        // the first tick above replacement and payroll, net of distribution.
        let (maximum, _, mut budget, _) = bid(1);
        let bound = maximum.iter().sum::<u64>().min(lot.saturating_mul(capacity.max(0) as u64));
        if capacity <= 0 { best.status = "no_shift"; }
        if budget.connected <= 0. { best.status = "not_connected"; }
        for units in (1..=bound).rev() {
            let n = units.div_ceil(lot) as i64;
            let tail = units - (n - 1) as u64 * lot;
            if tail * 40 < lot { continue; }
            let payroll = pay.total(n);
            let cost = material * n as f64 + payroll;
            let marginal = material + payroll - pay.total(n - 1);
            let floor = (cost / units as f64).max(marginal / tail as f64);
            let spot = plant.inputs.iter().map(|(id, qty)| {
                let q = (n.saturating_mul(*qty) - plant.remaining_material_milli(id)).max(0);
                q as f64 / 1000. * node.goods[id].input_price()
            }).sum::<f64>();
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
            best.replacement_centimes = material * n as f64;
            best.payroll_centimes = payroll;
            if accepted {
                best.status = "accepted";
                best.batches = n;
                best.signed_kwh = demand::allocate_stock(units, affordable);
            }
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
        if commit {
            let line = circuits.contract.as_mut().unwrap();
            if let Err(error) = line.reserve(ledger, center) {
                if let Err(release) = line.release(ledger, center) {
                    return Err(io::Error::new(error.kind(), format!("{error}; meter release failed: {release}")));
                }
                return Err(error);
            }
        }
        Ok(())
    }
}

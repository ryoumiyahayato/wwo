use super::{invalid, GameClock, ProductionMethodCatalog};
use crate::{formal_clock::MINUTES_PER_DAY, formal_ledger::Ledger};
use serde::{Deserialize, Serialize};
use std::io;

/// Projected by the caller from the old line's settled production interval.
#[derive(Clone, Copy, Debug)]
pub struct OldMethodClose<'a> {
    pub site_key: &'a str,
    pub method_id: &'a str,
    pub through_minute: i64,
    pub open_batches: u32,
    pub reserved_input_milli: u64,
    pub undelivered_output_milli: u64,
    pub unpaid_centimes: u64,
}

/// Unreserved machinery already owned by the site. The contractor charges only for conversion.
pub struct RetrofitResources<'a> {
    pub ledger: &'a mut Ledger,
    pub payer: &'a str,
    pub contractor: &'a str,
    pub free_machinery_milli: &'a mut i64,
}

#[derive(Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Retrofit {
    pub target_id: String,
    pub paid_centimes: u32,
    pub machinery_milli: u32,
    pub remaining_days: u16,
    pub(crate) started_minute: i64,
    pub(crate) lines: u32,
    pub(crate) scale: u32,
    /// Remaining owned stock at commissioning; financed lots stay in the credit register.
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub(crate) carry_milli: std::collections::BTreeMap<String, i64>,
    equipment_cost: i64,
    payer: String,
    contractor: String,
}

impl Retrofit {
    pub(crate) fn receipt(&self, site: &str) -> String {
        format!("tech_pm:{site}:{}", self.started_minute)
    }
    pub(crate) fn payer_is(&self, account: &str) -> bool { self.payer == account }
    pub(crate) fn contractor_is(&self, seller: &str) -> bool {
        self.contractor == seller
    }
    pub(crate) fn uses_freight(&self) -> bool {
        self.equipment_cost == 0
    }
    fn reference(&self, current: &str) -> String {
        format!("{current}:{}", self.target_id)
    }

    fn verify(
        &self,
        site: &str,
        current: &str,
        minute: i64,
        completed: bool,
        catalog: &ProductionMethodCatalog,
        ledger: &Ledger,
    ) -> io::Result<()> {
        let target = catalog.method(&self.target_id)?;
        let receipt = self.receipt(site);
        if !(1..=1000).contains(&self.lines) || !matches!(self.scale, 1 | 100) {
            return Err(invalid("invalid retrofit scale"));
        }
        let (fee, equipment) = target.capital(self.lines, self.scale);
        if self.started_minute < 0
            || !completed && !self.carry_milli.is_empty()
            || self.started_minute > minute
            || target.recipe != catalog.method(current)?.recipe
            || !super::industrial::compatible_predecessor(current, &target.id)
            || target.id == current
            || self.paid_centimes != fee
            || self.machinery_milli != equipment
            || (self.remaining_days == 0) != completed
            || i64::from(self.remaining_days)
                != (i64::from(target.retrofit_days)
                    - (minute - self.started_minute) / MINUTES_PER_DAY)
                    .max(0)
            || self.equipment_cost < 0
            || self.equipment_cost > 0
                && !ledger.has_payment(
                    &format!("{receipt}:equipment"),
                    &self.payer,
                    &self.contractor,
                    self.equipment_cost,
                    "capital_equipment",
                    &receipt,
                )
            || ledger.payment_minute(&receipt) != Some(self.started_minute)
            || !ledger.has_payment(
                &receipt,
                &self.payer,
                &self.contractor,
                i64::from(self.paid_centimes),
                "capital_equipment",
                &self.reference(current),
            )
        {
            return Err(invalid("invalid retrofit progress or payment"));
        }
        Ok(())
    }
}

/// Deserialize the PM component, or the key and recipe projected from an old plant.
/// Only restore() can turn a snapshot into an operational state.
#[derive(Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct FacilitySnapshot {
    key: String,
    #[serde(default, alias = "recipe_id", skip_serializing_if = "Option::is_none")]
    recipe: Option<String>,
    #[serde(default)]
    current_id: String,
    #[serde(default)]
    as_of_minute: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    retrofit: Option<Retrofit>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    completed: Vec<Retrofit>,
}

#[derive(Debug, Serialize, PartialEq, Eq)]
#[serde(transparent)]
pub struct FacilityPmState(FacilitySnapshot);

impl FacilityPmState {
    pub fn from_legacy(
        catalog: &ProductionMethodCatalog,
        key: &str,
        recipe: &str,
    ) -> io::Result<Self> {
        if key.trim().is_empty() || catalog.method(recipe)?.recipe != recipe {
            return Err(invalid("invalid legacy facility or recipe"));
        }
        Ok(Self(FacilitySnapshot {
            key: key.to_owned(),
            recipe: None,
            current_id: recipe.to_owned(),
            as_of_minute: 0,
            retrofit: None,
            completed: Vec::new(),
        }))
    }

    pub fn restore(
        catalog: &ProductionMethodCatalog,
        snapshot: FacilitySnapshot,
        ledger: &Ledger,
        clock: GameClock,
    ) -> io::Result<Self> {
        Self::restore_chain(catalog, snapshot, ledger, clock, None)
    }

    /// Only the fixed V4 opening site can start with an installed non-default
    /// method. The caller binds the site to the opening roster and revision.
    pub(crate) fn salin_opening(catalog: &ProductionMethodCatalog) -> io::Result<Self> {
        let mut state = Self::from_legacy(catalog, "site:salin_solvay", "chemical_works")?;
        let method = catalog.method("chemical_works.solvay")?;
        if method.recipe != state.current_id() || method.available_from > 1900 {
            return Err(invalid("invalid Salin opening method"));
        }
        state.0.current_id.clone_from(&method.id);
        Ok(state)
    }

    pub(crate) fn restore_salin(catalog: &ProductionMethodCatalog, snapshot: FacilitySnapshot,
        ledger: &Ledger, clock: GameClock) -> io::Result<Self> {
        let opening = Self::salin_opening(catalog)?;
        if snapshot.key != opening.key() || snapshot.recipe.is_some() {
            return Err(invalid("invalid Salin snapshot"));
        }
        Self::restore_chain(catalog, snapshot, ledger, clock, Some(opening.current_id()))
    }

    fn restore_chain(catalog: &ProductionMethodCatalog, snapshot: FacilitySnapshot,
        ledger: &Ledger, clock: GameClock, opening: Option<&str>) -> io::Result<Self> {
        if let Some(recipe) = &snapshot.recipe {
            if !snapshot.current_id.is_empty()
                || snapshot.retrofit.is_some()
                || !snapshot.completed.is_empty()
                || snapshot.as_of_minute != 0
            {
                return Err(invalid("ambiguous legacy PM state"));
            }
            return Self::from_legacy(catalog, &snapshot.key, recipe);
        }
        let current = catalog.method(&snapshot.current_id)?;
        if current.id != current.recipe
            && !(opening == Some(current.id.as_str()) && snapshot.completed.is_empty())
            && (snapshot.as_of_minute < i64::from(current.retrofit_days) * MINUTES_PER_DAY
                || clock.current_date().year < i64::from(current.available_from))
        {
            return Err(invalid("method predates commissioning"));
        }
        if snapshot.key.trim().is_empty()
            || !(0..=clock.snapshot().total_minutes).contains(&snapshot.as_of_minute)
        {
            return Err(invalid("invalid facility or future PM state"));
        }
        let mut installed = opening.unwrap_or(current.recipe.as_str());
        let mut earliest = 0;
        for job in &snapshot.completed {
            if job.started_minute < earliest {
                return Err(invalid("overlapping PM contracts"));
            }
            job.verify(
                &snapshot.key,
                installed,
                snapshot.as_of_minute,
                true,
                catalog,
                ledger,
            )?;
            installed = &job.target_id;
            earliest = job.started_minute
                + i64::from(catalog.method(installed)?.retrofit_days) * MINUTES_PER_DAY;
        }
        if installed != current.id {
            return Err(invalid("missing PM commissioning record"));
        }
        if let Some(job) = &snapshot.retrofit {
            if job.started_minute < earliest {
                return Err(invalid("overlapping retrofit"));
            }
            job.verify(
                &snapshot.key,
                installed,
                snapshot.as_of_minute,
                false,
                catalog,
                ledger,
            )?;
        }
        Ok(Self(snapshot))
    }

    pub(crate) fn retain_commissioned_stock(&mut self, stock: &std::collections::BTreeMap<String, i64>) {
        let job = self.0.completed.last_mut().expect("newly commissioned method");
        job.carry_milli = stock.iter().filter(|(_, qty)| **qty > 0)
            .map(|(good, qty)| (good.clone(), *qty)).collect();
    }

    pub(crate) fn contracts(&self) -> impl Iterator<Item = &Retrofit> {
        self.0.completed.iter().chain(self.retrofit())
    }
    pub(crate) fn as_of_minute(&self) -> i64 {
        self.0.as_of_minute
    }

    pub fn current_id(&self) -> &str {
        &self.0.current_id
    }
    pub fn key(&self) -> &str {
        &self.0.key
    }

    /// Resolve a single immutable row for all three tables. No merging with prior inputs,
    /// staff or co-products. No row can be used for production during downtime.
    pub fn operating_method<'a>(
        &self,
        catalog: &'a ProductionMethodCatalog,
    ) -> io::Result<Option<&'a super::ProductionMethod>> {
        self.operating_id().map(|id| catalog.method(id)).transpose()
    }
    pub fn retrofit(&self) -> Option<&Retrofit> {
        self.0.retrofit.as_ref()
    }

    /// The old method stays on record but must not run while the line is shut.
    pub fn operating_id(&self) -> Option<&str> {
        self.retrofit().is_none().then_some(self.current_id())
    }

    pub fn begin_retrofit(
        &mut self,
        catalog: &ProductionMethodCatalog,
        target_id: &str,
        decision: &super::Decision<'_>,
        clock: GameClock,
        knows: impl Fn(&str) -> bool,
        close: OldMethodClose<'_>,
        resources: RetrofitResources<'_>,
    ) -> io::Result<()> {
        // This convenience entry point carries only machines. Site works also
        // need their own paid delivery lots at the receiving plant.
        if catalog.method(target_id)?.equipment_milli.len() != 1 {
            return Err(invalid("conversion requires delivered site materials"));
        }
        self.begin_funded(
            catalog, target_id, decision, clock, knows, close, resources, 1, 1, 0,
        )
    }

    pub(crate) fn begin_funded(
        &mut self,
        catalog: &ProductionMethodCatalog,
        target_id: &str,
        decision: &super::Decision<'_>,
        clock: GameClock,
        knows: impl Fn(&str) -> bool,
        close: OldMethodClose<'_>,
        resources: RetrofitResources<'_>,
        lines: u32,
        scale: u32,
        equipment_cost: i64,
    ) -> io::Result<()> {
        let now = clock.snapshot().total_minutes;
        let target = catalog.method(target_id)?;
        if self.retrofit().is_some()
            || !super::industrial::compatible_predecessor(self.current_id(), target_id)
            || target_id == self.current_id()
            || target.recipe != catalog.method(self.current_id())?.recipe
        {
            return Err(invalid("incompatible, duplicate or busy production line"));
        }
        if !target.unlocked(clock, knows) {
            return Err(invalid("technology not unlocked"));
        }
        if close.site_key != self.0.key
            || close.method_id != self.current_id()
            || close.through_minute != now
            || now < self.0.as_of_minute
            || close.open_batches != 0
            || close.reserved_input_milli != 0
            || close.undelivered_output_milli != 0
            || close.unpaid_centimes != 0
        {
            return Err(invalid(
                "old production method has not settled through this minute",
            ));
        }
        if !decision.authorizes(self.key(), self.current_id(), target_id, now) {
            return Err(invalid(
                "no current profitable recommendation for this facility and method",
            ));
        }
        if *resources.free_machinery_milli < i64::from(target.equipment_milli["machinery"]) {
            return Err(invalid("insufficient free machinery"));
        }
        let job = Retrofit {
            carry_milli: Default::default(),
            target_id: target_id.to_owned(),
            remaining_days: target.retrofit_days,
            started_minute: now,
            lines,
            scale,
            equipment_cost,
            paid_centimes: target.retrofit_centimes,
            machinery_milli: target.equipment_milli["machinery"],
            payer: resources.payer.to_owned(),
            contractor: resources.contractor.to_owned(),
        };
        let id = job.receipt(&self.0.key);
        // Ledger transfer itself is idempotent. A repeated request must not consume more equipment.
        if resources.ledger.payment(&id).is_some() || job.payer == job.contractor {
            return Err(invalid("repeated retrofit payment or self-transfer"));
        }
        let reference = job.reference(self.current_id());
        if equipment_cost > 0 {
            use crate::formal_ledger::PaymentLeg;
            let leg = |id, amount, reference| PaymentLeg {
                id,
                from: &job.payer,
                to: &job.contractor,
                amount,
                kind: "capital_equipment",
                reference,
            };
            resources.ledger.batch_payment(
                &format!("{id}:purchase"),
                &[
                    leg(&id, i64::from(job.paid_centimes), &reference),
                    leg(&format!("{id}:equipment"), equipment_cost, &id),
                ],
                now,
                &Default::default(),
            )?;
        } else {
            resources.ledger.transfer(
                &id,
                &job.payer,
                &job.contractor,
                i64::from(job.paid_centimes),
                now,
                "capital_equipment",
                &reference,
            )?;
        }
        *resources.free_machinery_milli -= i64::from(job.machinery_milli);
        self.0.as_of_minute = now;
        self.0.retrofit = Some(job);
        Ok(())
    }

    /// Whole elapsed days only. Replaying the same minute never accelerates work.
    pub fn advance(
        &mut self,
        catalog: &ProductionMethodCatalog,
        clock: GameClock,
        knows: impl Fn(&str) -> bool,
    ) -> io::Result<()> {
        let now = clock.snapshot().total_minutes;
        if now < self.0.as_of_minute {
            return Err(invalid("PM clock moved backwards"));
        }
        if let Some(job) = &mut self.0.retrofit {
            let target = catalog.method(&job.target_id)?;
            let remaining =
                i64::from(target.retrofit_days) - (now - job.started_minute) / MINUTES_PER_DAY;
            if remaining <= 0 {
                if !target.unlocked(clock, knows) {
                    return Err(invalid("commissioning technology unavailable"));
                }
                self.0.current_id = job.target_id.clone();
                job.remaining_days = 0;
                self.0.completed.push(self.0.retrofit.take().unwrap());
            } else {
                job.remaining_days = remaining as u16;
            }
        }
        self.0.as_of_minute = now;
        Ok(())
    }
}

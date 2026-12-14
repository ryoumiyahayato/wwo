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
    started_minute: i64,
    payer: String,
    contractor: String,
}

impl Retrofit {
    fn receipt(&self, site: &str) -> String {
        format!("tech_pm:{site}:{}", self.started_minute)
    }
    fn reference(&self, current: &str) -> String {
        format!("{current}:{}", self.target_id)
    }

    fn verify(
        &self,
        state: &FacilitySnapshot,
        catalog: &ProductionMethodCatalog,
        ledger: &Ledger,
    ) -> io::Result<()> {
        let target = catalog.method(&self.target_id)?;
        let minute = state.as_of_minute;
        let receipt = self.receipt(&state.key);
        if self.started_minute < 0
            || self.started_minute > minute
            || target.recipe != catalog.method(&state.current_id)?.recipe
            || target.id == state.current_id
            || self.paid_centimes != target.retrofit_centimes
            || self.machinery_milli != target.equipment_milli["machinery"]
            || self.remaining_days == 0
            || i64::from(self.remaining_days)
                != i64::from(target.retrofit_days)
                    - (minute - self.started_minute) / MINUTES_PER_DAY
            || ledger.payment_minute(&receipt) != Some(self.started_minute)
            || !ledger.has_payment(
                &receipt,
                &self.payer,
                &self.contractor,
                i64::from(self.paid_centimes),
                "capital_equipment",
                &self.reference(&state.current_id),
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
        }))
    }

    pub fn restore(
        catalog: &ProductionMethodCatalog,
        snapshot: FacilitySnapshot,
        ledger: &Ledger,
        clock: GameClock,
    ) -> io::Result<Self> {
        if let Some(recipe) = &snapshot.recipe {
            if !snapshot.current_id.is_empty()
                || snapshot.retrofit.is_some()
                || snapshot.as_of_minute != 0
            {
                return Err(invalid("ambiguous legacy PM state"));
            }
            return Self::from_legacy(catalog, &snapshot.key, recipe);
        }
        let current = catalog.method(&snapshot.current_id)?;
        if current.id != current.recipe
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
        if let Some(job) = &snapshot.retrofit {
            job.verify(&snapshot, catalog, ledger)?;
        }
        Ok(Self(snapshot))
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
        let now = clock.snapshot().total_minutes;
        let target = catalog.method(target_id)?;
        if self.retrofit().is_some()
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
            target_id: target_id.to_owned(),
            remaining_days: target.retrofit_days,
            started_minute: now,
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
        resources.ledger.transfer(
            &id,
            &job.payer,
            &job.contractor,
            i64::from(job.paid_centimes),
            now,
            "capital_equipment",
            &job.reference(self.current_id()),
        )?;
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
                self.0.retrofit = None;
            } else {
                job.remaining_days = remaining as u16;
            }
        }
        self.0.as_of_minute = now;
        Ok(())
    }
}

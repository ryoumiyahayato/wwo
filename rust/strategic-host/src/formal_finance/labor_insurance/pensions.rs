//! The pension calculation apportions people by district before pooling their
//! claims. A paid market wallet alone cannot identify a beneficiary district.
use super::{InitialWorld, MINUTES_PER_DAY, invalid, io, regional_review_slot, wallet};
use crate::{
    administrative::{AdminId, Occupation},
    calendar::date_at_day,
    formal_bootstrap::{
        organization_registration::{GovernmentStatus, PoliticalOrganizationKind},
        technology_v2::PensionPayment,
    },
    formal_ledger::Ledger,
    tech_v2::milestones::{ChronicleEntry, Observation, ObservedFact, Origin},
};
use std::collections::BTreeSet;

const EVENT: &str = "national_social_insurance";
const DISTRICTS: usize = 3;

#[derive(Default)]
pub(super) struct Pensioners {
    pub(super) classes: [u64; 5],
    districts: BTreeSet<AdminId>,
}

impl Pensioners {
    pub(super) fn apportion(&mut self, district: AdminId, share: u128, classes: [u64; 5], denom: u128) {
        let mut prefix = 0;
        for (sum, w) in self.classes.iter_mut().zip(classes) {
            let next = prefix + u128::from(w);
            let eligible = (share * next / denom - share * prefix / denom) as u64;
            *sum += eligible;
            if eligible > 0 { self.districts.insert(district); }
            prefix = next;
        }
    }

    fn settled_district(&self, pension: i64, injury: i64) -> Option<AdminId> {
        let people = self.classes.iter().copied().map(i128::from).sum::<i128>();
        if self.districts.len() != 1 || pension <= 0 || injury != 0 || i128::from(pension) != people * 100 {
            return None;
        }
        self.districts.first().copied()
    }
}

impl PensionPayment {
    fn month(&self) -> i64 {
        let (year, month, _) = date_at_day(self.day);
        year * 12 + i64::from(month)
    }

    fn batch(&self, government: &str) -> String {
        format!("mutual-benefit:{}:{}:{}:{government}", self.month(), self.center.len(), self.center)
    }

    fn posted(&self, ledger: &Ledger, government: &str, check_disputes: bool) -> bool {
        let Some(treasury) = ledger.default_account(government) else { return false };
        let batch = self.batch(government);
        let Some(ids) = ledger.payment_batch_ids(&batch) else { return false };
        if ids.is_empty() || check_disputes && ledger.disputed(&batch) { return false; }
        let mut legs = ids.iter();
        for (i, &n) in self.eligible.iter().enumerate().filter(|(_, n)| **n > 0) {
            let Ok(amount) = i64::try_from(i128::from(n) * 100) else { return false };
            let id = format!("{batch}:{i}");
            if legs.next().and_then(|v| v.as_str()) != Some(id.as_str())
                || ledger.payment_minute(&id) != Some(self.day * MINUTES_PER_DAY)
                || !ledger.has_payment(&id, treasury.account_id, &wallet(&self.center, i), amount, "social_benefit", government)
                || check_disputes && ledger.disputed(&id)
            {
                return false;
            }
        }
        legs.next().is_none()
    }
}

fn remember(rows: &mut Vec<PensionPayment>, payment: PensionPayment) {
    if rows.len() < DISTRICTS && rows.iter().all(|r| r.district != payment.district) {
        rows.push(payment);
    }
}

fn observation(government: &str, rows: &[PensionPayment], day: i64, point: [f64; 2]) -> Option<Observation> {
    let last = rows.last()?;
    if rows.len() != DISTRICTS || last.day != day
        || rows.iter().map(|r| r.district).collect::<BTreeSet<_>>().len() != DISTRICTS
        || !(-180.0..=180.0).contains(&point[0]) || !(-90.0..=90.0).contains(&point[1])
    {
        return None;
    }
    Some(Observation {
        origin: Origin {
            site_id: format!("district:{}", last.district.index()),
            longitude_e6: (point[0] * 1_000_000.).round() as i32,
            latitude_e6: (point[1] * 1_000_000.).round() as i32,
        },
        subject_id: government.to_owned(),
        fact: ObservedFact::NationalSocialInsurance {
            national_statutory_schemes_paying: 1,
            districts_with_settled_claims: DISTRICTS as u32,
        },
    })
}

impl InitialWorld {
    fn pension_first(&self) -> Option<&ChronicleEntry> {
        self.live_technology_v2().chronicle().entries().iter().find(|e| e.milestone_id == EVENT)
    }

    fn pension_authority(&self, g: &str, row: &PensionPayment) -> bool {
        let Some(polity) = self.regime_legal_polity(g) else { return false };
        let Some(act) = self.enterprises.insurance.acts.get(g) else { return false };
        self.political_organization(g).is_some_and(|org| org.identity.kind == PoliticalOrganizationKind::Government)
            && self.government_scaffold_for_polity(polity).is_some_and(|s| s.status == GovernmentStatus::Sovereign)
            && act.act.old_age_cover && act.minute <= row.day * MINUTES_PER_DAY
            && self.enterprises.insurance.funds.get(&row.center).and_then(|m| m.get(g))
                .and_then(|f| f.last_close).is_some_and(|month| month >= row.month())
            && self.administrative_market_book.as_ref().and_then(|b| b.districts.get(&row.district))
                .is_some_and(|(center, _)| *center == row.center)
            && self.district_resources.districts.contains_key(&row.district)
    }

    pub(super) fn note_statutory_pension(&mut self, center: &str, g: &str, elders: Pensioners, paid: i64, injury: i64) {
        let Some(district) = elders.settled_district(paid, injury) else { return };
        if self.pension_first().is_some() || !self.diplomatic_actor(g) { return; }
        let Some(state) = self.administrative_state.get(district) else { return };
        if state.contested || state.occupation != Occupation::Unoccupied
            || state.controlling_government_org_id.as_deref() != Some(g)
            || state.legal_polity_id.as_deref() != self.regime_legal_polity(g)
        {
            return;
        }
        let row = PensionPayment {
            district, center: center.to_owned(), day: self.clock.current_day(), eligible: elders.classes,
        };
        if self.pension_authority(g, &row) && row.posted(&self.ledger, g, true) {
            remember(self.technology_v2.pension_payments.entry(g.to_owned()).or_default(), row);
        }
    }

    pub(in crate::formal_bootstrap) fn pension_receipts(&self) -> impl Iterator<Item = String> + '_ {
        self.technology_v2.pension_payments.iter().flat_map(|(g, rows)| rows.iter().map(move |r| r.batch(g)))
    }

    fn pension_observation(&self, g: &str, rows: &[PensionPayment], day: i64) -> Option<Observation> {
        let slot = self.district_resources.districts.get(&rows.last()?.district)?;
        observation(g, rows, day, slot.point)
    }

    pub(in crate::formal_bootstrap) fn observe_statutory_pensions(&mut self, day: i64, facts: &mut Vec<Observation>) {
        if self.technology_v2.pension_payments.is_empty() || self.pension_first().is_some() { return; }
        self.technology_v2.pension_payments.retain(|g, rows| {
            rows.retain(|r| r.posted(&self.ledger, g, true));
            !rows.is_empty()
        });
        // Use the chronicle's simultaneous-first ordering before dropping losing claims.
        let first = self.technology_v2.pension_payments.iter()
            .filter_map(|(g, rows)| self.pension_observation(g, rows, day))
            .min_by(|a, b| (&a.origin.site_id, &a.subject_id).cmp(&(&b.origin.site_id, &b.subject_id)));
        if let Some(winner) = first {
            self.technology_v2.pension_payments.retain(|g, _| g == &winner.subject_id);
            facts.push(winner);
        }
    }

    pub(super) fn validate_statutory_pensions(&self) -> io::Result<()> {
        let book = &self.technology_v2.pension_payments;
        let first = self.pension_first();
        for (g, rows) in book {
            if rows.is_empty() || rows.len() > DISTRICTS || first.is_none() && rows.len() == DISTRICTS
                || rows.windows(2).any(|w| (w[0].day, &w[0].center) >= (w[1].day, &w[1].center))
                || rows.iter().map(|r| r.district).collect::<BTreeSet<_>>().len() != rows.len()
                || rows.iter().any(|r| !(1..=self.clock.current_day()).contains(&r.day)
                    || date_at_day(r.day).2 != u32::from(regional_review_slot(&r.center)) + 1
                    || !self.pension_authority(g, r) || !r.posted(&self.ledger, g, false))
            {
                return Err(invalid("社会保险给付地区、资格或付款记录无效。"));
            }
        }
        if let Some(e) = first {
            let fact = book.get(&e.subject_id).and_then(|rows|
                self.pension_observation(&e.subject_id, rows, i64::from(e.day)));
            if book.len() != 1 || !fact.is_some_and(|f| f.origin == e.origin && f.fact == e.evidence) {
                return Err(invalid("社会保险纪事与实际给付不符。"));
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        formal_ledger::{Exception, PaymentLeg, Retention},
        tech_v2::milestones::{MilestoneCatalog, MilestoneObserver},
    };

    fn row(id: u16, day: i64) -> PensionPayment {
        PensionPayment {
            district: AdminId::from_pixel(id).unwrap(),
            center: format!("market:{id}"),
            day, eligible: [1, 0, 0, 2, 0],
        }
    }

    #[test]
    fn statutory_pension_needs_one_positive_district_and_full_unmixed_payment() {
        let a = row(1, 1).district;
        let b = row(2, 1).district;
        let mut p = Pensioners::default();
        p.apportion(a, 3, [1, 0, 0, 2, 0], 3);
        p.apportion(b, 0, [1; 5], 5);
        assert_eq!(p.classes, [1, 0, 0, 2, 0]);
        assert_eq!(p.settled_district(300, 0), Some(a));
        assert_eq!(p.settled_district(0, 0), None);
        assert_eq!(p.settled_district(299, 0), None);
        assert_eq!(p.settled_district(300, 500), None);
        p.apportion(b, 1, [1; 5], 5);
        assert_eq!(p.settled_district(400, 0), None);
    }

    #[test]
    fn statutory_pension_receipts_survive_ledger_close_and_reject_disputes() -> io::Result<()> {
        let g = "organization:government";
        let mut payment = row(1, 1);
        let mut ledger = Ledger::initialize_people([])?;
        ledger.open_private_bank("organization:bank")?;
        let treasury = ledger.treasury_account(g)?;
        ledger.open_household_accounts(&payment.center, [0; 5])?;
        ledger.issue_currency("opening", &treasury, 300, 0)?;
        let key = super::super::hold(&payment.center, g);
        ledger.add_corridor_security(&key, &treasury, 300)?;
        assert!(!payment.posted(&ledger, g, true));
        let batch = payment.batch(g);
        let ids = [format!("{batch}:0"), format!("{batch}:3")];
        let wallets = [wallet(&payment.center, 0), wallet(&payment.center, 3)];
        let legs = [0usize, 1].map(|i| PaymentLeg {
            id: &ids[i], from: &treasury, to: &wallets[i], amount: [100, 200][i],
            kind: "social_benefit", reference: g,
        });
        ledger.batch_payment(&batch, &legs, MINUTES_PER_DAY, &[(key.as_str(), 300)].into())?;
        assert!(payment.posted(&ledger, g, true));
        assert!(!payment.posted(&ledger, "organization:other", true));
        let mut live = Retention::default();
        live.ids.insert(batch);
        ledger.close_history(10 * MINUTES_PER_DAY, live)?;
        let mut ledger = Ledger::restore(&ledger.snapshot(), true)?;
        assert!(payment.posted(&ledger, g, true));
        payment.eligible[3] = 1;
        assert!(!payment.posted(&ledger, g, true));
        payment.eligible[3] = 2;
        ledger.mark_exception(&ids[1], Exception::Dispute)?;
        assert!(!payment.posted(&ledger, g, true));
        Ok(())
    }

    #[test]
    fn statutory_pension_three_distinct_districts_once_after_restore() {
        let mut rows = Vec::new();
        remember(&mut rows, row(1, 2));
        remember(&mut rows, row(1, 3));
        remember(&mut rows, row(2, 4));
        let point = [12.0, 45.0];
        assert_eq!(rows.len(), 2);
        assert!(observation("gov", &rows, 4, point).is_none());
        let mut loaded = serde_json::from_value(serde_json::to_value(rows).unwrap()).unwrap();
        remember(&mut loaded, row(3, 5));
        assert!(observation("gov", &loaded, 6, point).is_none());
        let fact = observation("gov", &loaded, 5, point).unwrap();
        let catalog = MilestoneCatalog::historical().unwrap();
        let mut history = MilestoneObserver::default();
        let facts = [fact];
        assert_eq!(history.close_day(5, &facts, &catalog).unwrap().comets.len(), 1);
        let mut resumed: MilestoneObserver = serde_json::from_value(serde_json::to_value(&history).unwrap()).unwrap();
        assert!(resumed.close_day(6, &facts, &catalog).unwrap().comets.is_empty());
        assert_eq!(history.chronicle(), resumed.chronicle());
        assert_eq!(resumed.chronicle().entries()[0].origin.site_id, "district:3");
        loaded[2].district = loaded[1].district;
        assert!(observation("gov", &loaded, 5, point).is_none());
    }
}

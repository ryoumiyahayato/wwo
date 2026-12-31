//! One close only. A comparison may guide a paid local shift, never replace it.
use super::{practice::subjects, InitialWorld, MINUTES_PER_DAY};
use crate::{formal_work::FactoryBooking, tech_pm::ProductionMethod};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Default)]
pub(super) struct Contacts(BTreeMap<String, BTreeSet<&'static str>>);

fn transfer(old: &FactoryBooking, current: &FactoryBooking) -> bool {
    old.end > 0 && old.end <= current.start && current.end - old.end < 7 * MINUTES_PER_DAY
        && old.site != current.site && old.operator != current.operator
}

fn paid_method(w: &InitialWorld, who: &str, b: &FactoryBooking, cutoff: i64) -> Option<&'static ProductionMethod> {
    let market = w.macro_economy.local.get(b.center.as_ref()?)?;
    let pay = market.factory_worker_pay(who, &b.site, b.end)?;
    if market.factory_operator(&b.site, b.end) != Some(b.operator.as_str())
        || pay.hours == 0 || i64::from(pay.hours) * 60 != b.end - b.start
        || !(pay.private_paid > 0 || pay.ordinary_paid > 0
            && pay.last_paid_minute.is_some_and(|t| t >= b.end && t <= cutoff)) {
        return None;
    }
    let firm = w.organization(&b.operator)?.firm.as_deref()?;
    let line = w.enterprises.lines.get(firm)?;
    if line.plant.site() != b.site || line.plant.organization() != b.operator { return None; }
    line.method_on(b.end / MINUTES_PER_DAY)
}

impl Contacts {
    pub(super) fn supports(&self, org: &str, id: &str) -> bool {
        self.0.get(org).is_some_and(|topics| topics.contains(id))
    }

    pub(super) fn measured(&mut self, shop: &str) {
        self.0.entry(shop.into()).or_default().insert("metric_standards");
    }

    fn compare(&mut self, buyer: &str, source: &ProductionMethod, local: &ProductionMethod,
               known: impl Fn(&str) -> bool) {
        if source.recipe != local.recipe { return; }
        for &id in subjects(source) {
            if subjects(local).contains(&id) && known(id) {
                self.0.entry(buyer.into()).or_default().insert(id);
            }
        }
    }

    pub(super) fn delivered(&mut self, w: &InitialWorld, seller: &str, buyer: &str, hour: i64) {
        if seller == buyer || hour < 0 { return; }
        let line = |org: &str| w.enterprises.lines.get(w.organization(org)?.firm.as_deref()?);
        let day = hour / 24;
        let Some(source) = line(seller).and_then(|l| l.method_on(day + 1)) else { return };
        let Some(local) = line(buyer).and_then(|l| l.plant.method.as_deref()) else { return };
        self.compare(buyer, source, local, |id| w.technology_known_by(seller, id, day));
    }

    pub(super) fn employees(&mut self, w: &InitialWorld, minute: i64) {
        for (who, current) in &w.work.factory_staff {
            if current.end != minute || w.population.unit_for_person(who).is_none() { continue; }
            let Some(history) = w.work.factory_history.get(who) else { continue };
            for old in history.iter().rev().filter(|b| transfer(b, current)) {
                let Some(source) = paid_method(w, who, old, current.start) else { continue };
                let Some(local) = paid_method(w, who, current, minute) else { break };
                self.compare(&current.operator, source, local, |id|
                    w.technology_known_by(&old.operator, id, old.end / MINUTES_PER_DAY - 1));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tech_contact_match_requires_source_knowledge_and_local_process() -> std::io::Result<()> {
        let catalog = crate::tech_pm::catalog();
        let machine = catalog.method("machine_works")?;
        let rail = catalog.method("railway_works")?;
        let mut c = Contacts::default();
        c.compare("a", machine, rail, |_| true);
        assert!(!c.supports("a", "metric_standards"));
        c.compare("a", machine, machine, |id| id == "abrasive_wheels");
        assert!(c.supports("a", "abrasive_wheels"));
        assert!(!c.supports("a", "metric_standards"));
        c.measured("b");
        assert!(c.supports("b", "metric_standards"));
        assert!(!c.supports("b", "abrasive_wheels"));
        Ok(())
    }

    #[test]
    fn tech_contact_worker_order_and_window() {
        let booking = |key: &str, day| FactoryBooking {
            operator: key.into(), site: key.into(), center: Some("center".into()), rank: 1,
            start: day * MINUTES_PER_DAY - 480, end: day * MINUTES_PER_DAY,
        };
        let now = booking("b", 8i64);
        assert!(transfer(&booking("a", 2), &now));
        assert!(!transfer(&booking("a", 1), &now));
        assert!(!transfer(&booking("a", 8), &now));
        assert!(!transfer(&booking("b", 7), &now));
    }
}

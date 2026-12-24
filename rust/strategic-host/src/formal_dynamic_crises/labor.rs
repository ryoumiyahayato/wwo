//! Join an actual organizing body to workplaces in its own district. A payroll
//! from another pit is not evidence of the wage at this one.
use super::*;
use crate::formal_population::ethos::SocialTraitAxis;
use crate::org_core::{Kind, Status};
use crate::formal_bootstrap::{market_party::OrgId, organization_registration::{OrganizationKind, lifecycle::CivicState}};

#[derive(Default)]
struct Workplaces {
    sites: BTreeSet<String>,
    mines: BTreeSet<String>,
    has_pit: bool,
    unsafe_watch: bool,
}

pub(super) struct LaborReading {
    pub union_id: String,
    pub wage: Option<i64>,
    pub ration: Option<i64>,
    pub radical_bp: u16,
    pub unsafe_watch: bool,
}

impl LaborReading {
    pub(super) fn underpaid(&self) -> bool {
        self.wage.zip(self.ration).is_some_and(|(wage, ration)| wage < ration)
    }

    pub(super) fn radical(&self) -> bool {
        crate::formal_population::ethos::Bp::try_from(self.radical_bp)
            .is_ok_and(|v| SocialTraitAxis::Radicalization.above_upper_band(v))
    }
}

impl InitialWorld {
    pub(super) fn organized_workplaces(&self) -> BTreeMap<AdminId, LaborReading> {
        let Some(book) = self.administrative_market_book.as_ref() else { return BTreeMap::new() };
        let mut union_at = BTreeMap::<AdminId, &str>::new();
        for org in self.organizations().filter(|o| o.kind == OrganizationKind::LaborUnion) {
            // An enterprise petition has its own roster/quorum, not a district mandate.
            if self.labor_union(&org.id).is_some() || self.civic_state(&org.id) != Some(CivicState::Active) {
                continue;
            }
            let Some(district) = self.civic_organization(&org.id).and_then(|c| c.district_id)
                .or_else(|| self.administrative_opening.places.get(&org.place).copied()) else { continue };
            let Ok(id) = OrgId::new(&org.id) else { continue };
            if self.org_registry.get(&id).is_ok_and(|r| r.kind() == Kind::Guild && r.status() == Status::Active) {
                union_at.entry(district).and_modify(|old| *old = (*old).min(org.id.as_str()))
                    .or_insert(&org.id);
            }
        }
        if union_at.is_empty() { return BTreeMap::new(); }
        let mut works: BTreeMap<_, _> = union_at.keys().map(|&d| (d, Workplaces::default())).collect();
        for (p, _) in self.industrial_plants() {
            if let Some(w) = works.get_mut(&p.district_id) {
                w.sites.insert(p.site());
                w.unsafe_watch |= self.enterprises.insurance.sites.get(&p.firm())
                    .is_some_and(|r| r.day==self.clock.current_day() && r.long_watch && r.absent_next>0);
            }
        }
        let mut mine_origins = BTreeMap::<(&str, &str), Option<AdminId>>::new();
        for (id, good, pit) in self.minerals().iter() {
            let Some(d) = AdminId::from_pixel(id) else { continue };
            let Some(center) = book.resource_centers.get(&d) else { continue };
            if pit.working_capacity_milli() == 0 || !pit.discovered() { continue; }
            if let Some(w) = works.get_mut(&d) { w.has_pit = true; }
            mine_origins.entry((center, good)).and_modify(|only| {
                if *only != Some(d) { *only = None; }
            }).or_insert(Some(d));
        }
        for ((_, good), d) in mine_origins {
            if let Some(w) = d.and_then(|d| works.get_mut(&d)) { w.mines.insert(good.into()); }
        }
        let mut ration_by_center = BTreeMap::new();
        works.into_iter().filter_map(|(d, w)| {
            if !w.has_pit && w.sites.is_empty() { return None; }
            let center = &book.districts.get(&d)?.0;
            let node = self.macro_economy.local.get(center)?;
            let wage = node.paid_industrial_shift(self.clock.snapshot().total_minutes, &w.sites, &w.mines);
            let ration = *ration_by_center.entry(center).or_insert_with(|| {
                crate::formal_livelihood::STAPLES.iter().filter_map(|g|
                    self.retail_quote_at(&node.unit, center, g, self.staple_weight_target())
                        .ok().map(|q| q.amount_centimes).filter(|&cost| cost > 0)).min()
            });
            let axis = SocialTraitAxis::Radicalization;
            let radical_bp = self.district_ethos_profile(d).map_or(5000, |p| p.axis(axis).get());
            Some((d, LaborReading { union_id: union_at[&d].into(), wage, ration, radical_bp, unsafe_watch:w.unsafe_watch }))
        }).collect()
    }
}

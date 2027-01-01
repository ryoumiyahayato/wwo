//! Service trials belong to the government. A manufacturer's pattern authority
//! and the rearmament ledger remain the only sources of new equipment.
use super::*;

impl StrategicArmy {
    // Targets use the same milli-units as rearm_present_group. Armor's
    // machinery is never a field set. A gun also needs its steel equipment.
    pub(super) fn equipped_personnel(&self) -> (u64, u64) {
        let (rifles,guns)=self.issued_personnel();
        let anti=self.deployed_guns()+u64::from(self.condition.launcher.is_some());
        (rifles.saturating_sub(if self.condition.engineers.is_some(){6}else{0}).saturating_sub(6*anti),
            guns.saturating_sub(anti))
    }

    pub(super) fn issued_personnel(&self) -> (u64, u64) {
        let stores = &self.ordnance;
        if self.strength == 0 || stores.pattern_issue.empty() { return (0, 0); }
        let carried = |good: &str| stores.equipment_milli.get(good).copied().unwrap_or(0).max(0);
        let c = self.effective_composition();
        let rifles = stores.pattern_issue.rifles.saturating_sub(stores.pattern_issue.sections.total()).min(carried("small_arms")).max(0) as u64;
        let guns=self.complete_sets().saturating_sub(stores.pattern_issue.sections.reserved() as u64);
        (rifles.min(c.infantry.saturating_add(c.cavalry)),
            guns)
    }
}

impl InitialWorld {
    pub(in crate::formal_bootstrap) fn service_observers(&self,id:&str)->Option<[u64;3]> {
        let a=self.armies.units.get(id)?;
        let (post,open)=self.field_trial_site(id,a);
        if !post {return None;}
        let (rifles,guns)=a.equipped_personnel();
        let c=a.effective_composition();
        let armed=rifles.saturating_sub(c.cavalry).min(c.infantry);
        Some([armed,guns,if open {armed}else{0}])
    }

    pub(in crate::formal_bootstrap) fn service_research_subjects(&self, owner: &str)
        -> impl Iterator<Item = &'static str> {
        let mut rifle = false;
        let mut field = false;
        let mut works = false;
        let mut open = false;
        let mut sections = false;
        let mut crews = false;
        let mut line = false;
        let mut depth=false;
        let mut heavy=false;
        let mut launchers=false;
        for (id, unit) in self.armies.units.iter().filter(|(_, a)| a.government == owner) {
            let (r, f) = unit.equipped_personnel();
            rifle |= r > 0;
            field |= f > 0;
            let (post, dispersed) = self.field_trial_site(id, unit);
            works |= post;
            open |= dispersed;
            if dispersed {
                sections |= unit.effective_composition().infantry>=8 && r>=8
                    && unit.ordnance.field_stores_milli.get("ammunition").is_some_and(|&n| n>=2);
                let ammo=unit.ordnance.field_stores_milli.get("ammunition").copied().unwrap_or(0);
                launchers |= f>0 && r>=8 && unit.effective_composition().infantry>=8 && ammo>=2;
                heavy |= f>=4 && ammo>=2 && unit.prepared_teams(self.clock.current_day())>0;
                let teams = unit.support_capacity();
                crews |= teams > 0;
                depth |= unit.depth_reserve(self.clock.current_day())>0;
                line |= teams >= 2 && unit.prepared_teams(self.clock.current_day()) >= 2;
            }
            if rifle && field && works && open && crews && line && depth && sections && heavy && launchers { break; }
        }
        let communications = self.technology_known_by(owner, "field_telegraph", self.clock.current_day());
        let tactics = if communications { "open_order_tactics" } else { "field_telegraph" };
        rifle.then_some("service_rifles").into_iter().chain(field.then_some("quick_firing_field_guns"))
            .chain(super::sections::SPECIAL.into_iter().filter(move |&id|if id=="infantry_anti_tank_weapons" {launchers} else {sections}))
            .chain(heavy.then_some("heavy_howitzers"))
            .chain(sections.then_some(super::rearm::SEMI))
            .chain(sections.then_some(super::rearm::ASSAULT))
            .chain(works.then_some("field_fortification")).chain(open.then_some(tactics))
            .chain(self.bridge_muster_site(owner).then_some("bridging_engineers"))
            .chain(crews.then_some("heavy_machine_guns")).chain(crews.then_some("mortars"))
            .chain(crews.then_some("artillery_spotting"))
            .chain((crews && communications).then_some("infantry_artillery_coordination"))
            .chain((depth && communications).then_some("defence_in_depth"))
            .chain(line.then_some(if communications { "positional_defence" } else { "field_telegraph" }))
    }

    pub(in crate::formal_bootstrap) fn service_firepower_bp(&self, army: &StrategicArmy) -> u64 {
        let (rifles, guns) = army.equipped_personnel();
        let day = self.clock.current_day();
        let stores = &army.ordnance;
        if (rifles == 0 && guns == 0) || army.supply == ArmySupply::CutOff
            || stores.last_day != Some(day) || stores.ammunition_bp == 0 || stores.maintenance_bp == 0
            || !stores.field_stores_milli.get("ammunition").is_some_and(|&n| n > 0)
        {
            return 0;
        }
        let knows = |id| self.technology_known_by(&army.government, id, day);
        // Balance assumptions: +10% per fully trained rifle share and +20%
        // per rapid-fire gun share. Organization is the existing measure of
        // supplied training, diluted by new recruits. Readiness still applies.
        let rifle = if rifles > 0 && knows("service_rifles") { u128::from(rifles) * 1_000 } else { 0 };
        let field = if guns > 0 && knows("quick_firing_field_guns") { u128::from(guns) * 2_000 } else { 0 };
        let training = u128::from(army.condition.organization_bp);
        let supply = u128::from(stores.ammunition_bp.min(stores.maintenance_bp));
        ((rifle + field) * training * supply / (u128::from(army.strength) * 10_000 * 10_000)) as u64
    }
}

#[cfg(test)]
#[test]
fn tech_service_paid_trials_apply_to_issued_shares_in_field_round() -> io::Result<()> {
    use crate::formal_bootstrap::tactical_2d::field_round;
    use crate::formal_clock::MINUTES_PER_DAY;
    let b = crate::formal_bootstrap::WorldBootstrap::load()?;
    let mut w = b.create("empire_of_japan")?;
    let owner = "organization:gov_united_states_1900";
    let other = "organization:gov_empire_of_japan";
    let id = "army:trial_group";
    let target = "army:trial_target";
    for (government, place) in [(owner, "place:new_york"), (other, "place:tokyo")] {
        let (district, pool) = w.army_recruitment_site(place).expect("registered recruiting pool");
        assert_eq!(w.administration().get(district).unwrap().controlling_government_org_id.as_deref(),
            Some(government), "{place}");
        assert_eq!(w.army_volunteers(government, district, pool, 1000)?.0, 1000, "{place}");
    }
    w.recruit_army(id, owner, "place:new_york", 1000, 5)?;
    w.recruit_army(target, other, "place:tokyo", 1000, 25)?;
    w.set_army_composition(owner, id, ArmyComposition { infantry: 800, artillery: 200, ..Default::default() })?;
    w.fund_research_fixture(owner, 1_000_000);
    let treasury = w.ledger.default_account(owner).unwrap().account_id.to_owned();
    let cash = |w: &InitialWorld| w.ledger.default_account(owner).unwrap().cash;
    let initial = cash(&w);
    assert!(w.start_research(owner, "service_rifles").is_err());
    assert!(w.start_research(owner, "quick_firing_field_guns").is_err());
    assert_eq!(initial, cash(&w));

    // Controlled issue fixture. The projects below must pay from the actual
    // treasury and must never add to the quantities issued to this unit.
    let unit = w.armies.units.get_mut(id).unwrap();
    unit.ordnance.equipment_milli = unit.equipment_targets();
    unit.ordnance.pattern_issue.rifles = 800;
    unit.ordnance.pattern_issue.field_sets = 400;
    unit.ordnance.equipment_bp = unit.equipment_coverage();
    for (topic, days) in [("service_rifles", 90_i64), ("quick_firing_field_guns", 125)] {
        let before = cash(&w);
        let minute = w.clock.snapshot().total_minutes;
        w.start_research(owner, topic)?;
        assert_eq!(before - cash(&w), days);
        let market = &w.macro_economy.markets()["united_states_1900"].id;
        assert!(w.ledger.has_payment(&format!("research:{owner}:{topic}:{minute}:0"),
            &treasury, &format!("account:market_receipts:{market}"), days, "research", topic));
        w.clock.advance_minutes(days * MINUTES_PER_DAY)?;
        w.settle_research_day(w.clock);
        assert!(w.technology_known_by(owner, topic, w.clock.current_day()));
        assert!(!w.technology_known_by(other, topic, w.clock.current_day()));
        assert!(w.start_research(owner, topic).is_err());
        assert_eq!(before - cash(&w), days);
        assert_eq!(w.army_pattern_equipment(id), Some((800, 400)));
    }
    let saved = serde_json::to_value(&w.technology.research)?;
    w.restore_research(serde_json::from_value(saved)?)?;
    let unit = w.armies.units.get_mut(id).unwrap();
    unit.ordnance.ammunition_bp = 10_000;
    unit.ordnance.maintenance_bp = 10_000;
    unit.ordnance.last_day = Some(w.clock.current_day());
    unit.ordnance.field_stores_milli = [("ammunition".into(), 1), ("coal".into(), 1)].into();
    let cell = unit.cell;
    let losses = |w: &mut InitialWorld, rifles, guns| -> io::Result<u64> {
        let issue = &mut w.armies.units.get_mut(id).unwrap().ordnance.pattern_issue;
        issue.rifles = rifles;
        issue.field_sets = guns;
        Ok(1000 - field_round(w, cell, [id, target])?[1].surviving)
    };
    let baseline = losses(&mut w, 0, 0)?;
    let half = losses(&mut w, 400, 200)?;
    let full = losses(&mut w, 800, 400)?;
    assert!(baseline < half && half < full);
    let mut detached = w.armies()[id].clone();
    detached.government = other.into();
    assert_eq!(w.service_firepower_bp(&detached), 0);
    detached.government = owner.into();
    detached.composition = Some(ArmyComposition::infantry(1000));
    detached.ordnance.pattern_issue.rifles = 0;
    assert_eq!(w.service_firepower_bp(&detached), 0);
    let unit = w.armies.units.get_mut(id).unwrap();
    unit.ordnance.maintenance_bp = 0;
    assert_eq!(w.service_firepower_bp(&w.armies()[id]), 0);
    let unit = w.armies.units.get_mut(id).unwrap();
    unit.ordnance.maintenance_bp = 10_000;
    unit.condition.organization_bp = 0;
    assert_eq!(w.service_firepower_bp(&w.armies()[id]), 0);
    w.armies.units.get_mut(id).unwrap().ordnance.field_stores_milli.remove("ammunition");
    assert_eq!(losses(&mut w, 800, 400)?, 0);
    Ok(())
}

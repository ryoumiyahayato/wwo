//! Stationary field works are tied to one military unit and its actual site.
//! Two consecutive closes prove a full interval. The first only sets a marker.
use super::*;
use crate::land_battle::FieldDefense;

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Post {
    owner: String,
    cell: MilitaryCell,
    point: [f64; 2],
    day: i64,
    infantry: u64,
    prepared: u64,
}

impl StrategicArmy {
    pub(in crate::formal_bootstrap) fn leave_post(&mut self) {
        self.condition.anti_tank=None;
        self.condition.launcher=None;
        self.condition.post = None;
        self.condition.engineers = None;
    }

    // Field equipment uses the same milli-units as ordnance demand.
    // Reserve artillery first. An unarmed roster is not an armored target.
    pub(super) fn deployed_armor_bp(&self)->u64 {
        let c=self.effective_composition();
        if self.strength==0 || c.armor==0 {return 0;}
        let stock=|key:&str|self.ordnance.equipment_milli.get(key).copied().unwrap_or(0).max(0) as u64;
        let steel=stock("steel").saturating_sub(c.artillery.saturating_mul(30))/200;
        let machinery=stock("machinery").saturating_sub(c.artillery.saturating_mul(2))/10;
        (u128::from(c.armor.min(steel).min(machinery))*10_000/u128::from(self.strength)) as u64
    }

    pub(super) fn resize_post(&mut self) {
        let infantry = self.effective_composition().infantry;
        if self.condition.engineers.as_ref().is_some_and(|e|infantry<e.infantry) {
            self.condition.engineers=None;
        }
        if infantry == 0 { self.leave_post(); }
        if let Some(p) = &mut self.condition.post {
            p.infantry = p.infantry.min(infantry);
            p.prepared = p.prepared.min(p.infantry);
        }
    }

    // Simulated mixed crew: six issued infantry and one artillery specialist
    // with his patterned mechanism and steel. No conversion of armor stores.
    pub(super) fn support_capacity(&self) -> u64 {
        let (rifles, guns) = self.equipped_personnel();
        let roster = self.effective_composition();
        let armed = rifles.saturating_sub(roster.cavalry).min(roster.infantry);
        guns.min(armed / 6)
    }

    pub(super) fn prepared_teams(&self, day: i64) -> u64 {
        self.condition.post.as_ref().filter(|p| p.matches(self, day)
            || p.matches(self, day - 1)).map_or(0, |p| p.prepared / 6)
    }

    // One rear element per five deployed markers. Do not reuse specialists,
    // cavalry rifles or the six infantry assigned to each support team.
    pub(super) fn depth_reserve(&self,day:i64)->u64 {
        let c=self.effective_composition();
        let armed=self.equipped_personnel().0.saturating_sub(c.cavalry).min(c.infantry);
        let crews=self.support_capacity().saturating_mul(6);
        let prepared=self.prepared_teams(day).saturating_mul(6);
        let available=armed.min(prepared).saturating_sub(crews);
        let reserve=self.strength.div_ceil(5);
        if reserve<6 || available<reserve || crews<12
            || self.ordnance.field_stores_milli.get("ammunition").copied().unwrap_or(0)<2 {return 0;}
        reserve
    }
    pub(super) fn supplied_infantry(&self, day: i64) -> bool {
        let o = &self.ordnance;
        self.strength > 0 && self.effective_composition().infantry > 0
            && self.supply == ArmySupply::Connected && self.condition.shortage_days == 0
            && self.morale > 0 && self.condition.organization_bp >= 5_000
            && o.last_day == Some(day) && o.equipment_bp == 10_000
            && o.ammunition_bp == 10_000 && o.maintenance_bp == 10_000
            && o.field_stores_milli.get("ammunition").is_some_and(|&n| n > 0)
            && o.rations.as_ref().is_some_and(|r| r.personnel >= self.strength
                && r.required_milli > 0 && r.shortfall_milli() == 0)
    }
}

impl Post {
    fn matches(&self, a: &StrategicArmy, day: i64) -> bool {
        self.day == day && self.owner == a.government && self.point == a.point
            && self.cell == a.cell && a.destination.is_none()
    }
}

impl InitialWorld {
    pub(in crate::formal_bootstrap) fn holds_tactical_objective(&self, a: &StrategicArmy, objective: MilitaryCell) -> bool {
        self.world_military_cell_at(a.point, 1) == Some(objective)
    }

    fn garrison_site(&self, id: &str, a: &StrategicArmy) -> bool {
        if self.army_unavailable_for_land(id) || a.destination.is_some()
            || !self.home_commands_army(a) || self.military_refuses_orders(id) || self.army_directive(id).posture == ArmyPosture::Guerrilla
        { return false; }
        self.deployed_district(a).is_some_and(|district| {
            (self.army_directive(id).posture == ArmyPosture::Defend
                || self.place_coordinates(&a.recruiting_place) == Some(a.point))
                && self.administration().get(district).is_some_and(|d|
                    d.controlling_government_org_id.as_deref() == Some(a.government.as_str()))
        })
    }

    // Conservative issue allocation: cavalry may hold the first rifles.
    // Only actual infantry with the new pattern can train in extended order.
    fn skirmishers(&self, id: &str, a: &StrategicArmy, day: i64) -> u64 {
        if a.condition.organization_bp < 7_500 || !self.technology_known_by(&a.government, "service_rifles", day)
            || self.military_refuses_orders(id)
            || !a.ordnance.rations.as_ref().is_some_and(|r| r.linked)
            || self.military_organization(&a.organization).is_none_or(|o| o.efficiency_bp() < 7_500)
        { return 0; }
        let roster = a.effective_composition();
        a.equipped_personnel().0.saturating_sub(roster.cavalry).min(roster.infantry)
    }

    pub(super) fn field_trial_site(&self, id: &str, a: &StrategicArmy) -> (bool, bool) {
        // Government review precedes today's issue. Only the previous close
        // or today's actual issue can support a new proposal.
        let day = self.clock.current_day();
        if self.armies.engaged(id) || self.armies.pending.iter().any(|pending| pending == id)
            || !a.ordnance.last_day.is_some_and(|d| (day - 1..=day).contains(&d) && a.supplied_infantry(d))
            || !self.garrison_site(id, a)
        { return (false, false); }
        (true, self.skirmishers(id, a, day) > 0)
    }

    pub(super) fn close_field_post(&mut self, id: &str) {
        let day = self.clock.current_day();
        let a = &self.armies.units[id];
        if a.condition.post.as_ref().is_some_and(|p| p.matches(a, day)) { return; }
        let next = if a.supplied_infantry(day) && self.garrison_site(id, a)
            && self.technology_known_by(&a.government, "field_fortification", day) {
            let prev = a.condition.post.as_ref();
            if self.armies.engaged(id) || self.armies.pending.iter().any(|pending| pending == id) {
                // A fighting unit can retain existing shelters, never build new ones.
                prev.filter(|p| p.matches(a, day - 1) && p.prepared > 0).cloned()
                    .map(|mut p| { p.day = day; p })
            } else {
                let infantry = a.effective_composition().infantry;
                let prepared = prev.filter(|p| p.matches(a, day - 1)).map_or(0, |p| p.infantry.min(infantry));
                Some(Post { owner: a.government.clone(), cell: a.cell, point: a.point, day, infantry, prepared })
            }
        } else { None };
        self.armies.units.get_mut(id).unwrap().condition.post = next;
    }

    pub(super) fn valid_field_post(&self, id: &str, a: &StrategicArmy) -> bool {
        let Some(p) = &a.condition.post else { return true };
        p.matches(a, self.clock.current_day()) && p.day > 0 && p.infantry > 0
            && p.infantry <= a.effective_composition().infantry && p.prepared <= p.infantry
            && a.ordnance.last_day == Some(p.day) && !self.army_unavailable_for_land(id)
            && self.technology_known_by(&a.government, "field_fortification", p.day - i64::from(p.prepared > 0))
    }

    pub(in crate::formal_bootstrap) fn field_defense(&self, id: &str, a: &StrategicArmy) -> FieldDefense {
        let day = self.clock.current_day();
        let armor_target=a.deployed_armor_bp();
        // Retain the full weight for marching. Subtract shares after rounding
        // the remaining ordinary roster so no fractional gun survives twice.
        let artillery=a.effective_composition().artillery;
        let ordinary=artillery.saturating_sub(a.ordnance.pattern_issue.sections.reserved() as u64)
            .saturating_sub(a.deployed_guns()+u64::from(a.condition.launcher.is_some())
                +u64::from(a.condition.mounted_job.is_some()));
        let share=|n:u64|(u128::from(n)*10_000/u128::from(a.strength.max(1))) as u64;
        let detached=share(artillery)-share(ordinary);
        let armor=a.effective_composition().armor;
        let assigned=self.assigned_tank(id);
        let tank_crew=if assigned {share(armor)-share(armor.saturating_sub(6))} else {0};
        if !a.supplied_infantry(day) || self.army_unavailable_for_land(id)
            || !self.home_commands_army(a) { return FieldDefense {armor_target,detached,tank_crew,..Default::default()}; }

        let sheltered = a.condition.post.as_ref().filter(|p| p.matches(a, day) && p.prepared > 0
            && self.garrison_site(id, a)).map_or(0, |p| share(p.prepared));
        let dispersed = if self.technology_known_by(&a.government, "open_order_tactics", day)
            && self.technology_known_by(&a.government, "field_telegraph", day) {
            let armed=self.skirmishers(id,a,day);
            let early=self.scout_notice(id).min(armed);
            share(early)+(share(armed)-share(early))*u64::from(a.condition.organization_bp)/10_000
        } else { 0 };
        let mut defense = FieldDefense { armor_target, detached, tank_crew, sheltered, dispersed, ..Default::default() };
        if a.condition.launcher.is_some() && a.condition.organization_bp>=7500 {
            defense.rocket=self.launcher_ready(id);
            defense.strength=a.strength;
            defense.training=u64::from(a.condition.organization_bp);
            defense.rounds=a.ordnance.field_stores_milli.get("ammunition").copied().unwrap_or(0);
        }
        if assigned && armor>=6 {
            defense.tanks=self.tank_sorties(id);
            defense.model=self.tank_model(id);
            if defense.model==crate::land_battle::TankModel::Carrier {
                defense.carried=self.carried_now(id);
                defense.tanks=0;
            }
            if defense.model==crate::land_battle::TankModel::Medium {
                defense.medium_road=self.medium_approach(id);
            }
            defense.wet_approach=self.deployed_district(a).and_then(crate::resource_geography::district_natural_traits)
                .and_then(|r|r.water_availability_index).is_some_and(|v|v>=0.85);
            defense.strength=a.strength;
            defense.training=u64::from(a.condition.organization_bp);
            defense.rounds=a.ordnance.field_stores_milli.get("ammunition").copied().unwrap_or(0);
        }
        if a.deployed_guns()>0 && self.garrison_site(id,a) && a.condition.organization_bp>=7500
            && self.technology_known_by(&a.government,"anti_tank_guns",day) {
            defense.guns=a.deployed_guns();
            defense.strength=a.strength;
            defense.training=u64::from(a.condition.organization_bp);
            defense.rounds=a.ordnance.field_stores_milli.get("ammunition").copied().unwrap_or(0);
        }
        let sections=a.section_strength();
        if sections.iter().any(|&n|n>0) && !self.military_refuses_orders(id)
            && a.condition.organization_bp>=7_500 {
            defense.sections=sections;
            if a.destination.is_some() {defense.sections[2..].fill(0);}
            defense.strength=a.strength;
            defense.training=u64::from(a.condition.organization_bp);
            defense.rounds=a.ordnance.field_stores_milli.get("ammunition").copied().unwrap_or(0);
        }
        if sheltered>0 && a.condition.organization_bp>=7_500 && !self.military_refuses_orders(id)
            && self.technology_known_by(&a.government,"heavy_howitzers",day) {
            defense.heavy=a.deployed_heavy(day);
            if defense.heavy>0 {
                defense.strength=a.strength;
                defense.training=u64::from(a.condition.organization_bp);
                defense.rounds=a.ordnance.field_stores_milli.get("ammunition").copied().unwrap_or(0);
            }
        }
        let teams = a.support_capacity();
        if teams == 0 || a.destination.is_some() || self.skirmishers(id, a, day) < 6 {
            return defense;
        }
        let knows = |key| self.technology_known_by(&a.government, key, day);
        let garrison = self.garrison_site(id, a) && knows("heavy_machine_guns");
        // Live order acceptance, parent command, local link, and trained,
        // issued infantry were checked above, independently of the patents.
        defense.spotting = knows("artillery_spotting") && knows("field_telephone")
            && knows("triangulation_mapping") && knows("quick_firing_field_guns");
        defense.coordination = defense.spotting && knows("infantry_artillery_coordination")
            && dispersed > 0;
        if !garrison && !knows("mortars") && !defense.spotting { return defense; }
        defense.teams = teams;
        defense.strength = a.strength;
        defense.training = u64::from(a.condition.organization_bp);
        defense.machine_guns = garrison;
        defense.mortars = knows("mortars");
        defense.rapid = knows("quick_firing_field_guns");
        if garrison && sheltered > 0 && knows("positional_defence") && knows("field_telegraph") {
            defense.linked = teams.min(a.prepared_teams(day));
            if defense.linked>=2 && knows("defence_in_depth") {
                defense.reserve=a.depth_reserve(day);
            }
        }
        defense
    }
}

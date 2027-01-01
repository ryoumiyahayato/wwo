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
    #[serde(default,skip_serializing_if="Option::is_none")]
    opening:Option<(u64,String,[f64;2])>,
}

impl StrategicArmy {
    pub(super) fn breach_post(&mut self,places:u64){
        if let Some(p)=&mut self.condition.post{p.prepared=p.prepared.saturating_sub(places);}
    }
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
            || p.opening.is_none() && p.matches(self, day - 1)).map_or(0, |p| p.prepared / 6)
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
    pub(super) fn skirmishers(&self, id: &str, a: &StrategicArmy, day: i64) -> u64 {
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
        self.end_opening(id);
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
                Some(Post { owner: a.government.clone(), cell: a.cell, point: a.point, day, infantry, prepared, opening:None })
            }
        } else { None };
        self.armies.units.get_mut(id).unwrap().condition.post = next;
    }

    pub(super) fn hold_opening_posts(&mut self,issues:&opening::Issues){
        let day=self.clock.current_day();
        for (id,old) in &issues.posts {
            let a=&self.armies.units[id];
            if old.opening.is_some() || !old.matches(a,day-1) || old.prepared==0
                || a.supply!=ArmySupply::CutOff || a.condition.shortage_days!=1
                || !a.has_opening_issue(day) || !self.garrison_site(id,a){continue;}
            let Some((battle,foe))=self.armies.contact.values().find_map(|c|{
                let d=&c.defender.as_ref()?.id;
                let foe=if d==id{&c.attacker.id}else if &c.attacker.id==id{d}else{return None;};
                (issues.assault.get(foe)==Some(id)).then_some((c.battle_id,foe.clone()))
            }) else{continue;};
            let mut p=old.clone();
            p.day=day;
            p.opening=Some((battle,foe.clone(),self.armies.units[&foe].point));
            let a=self.armies.units.get_mut(id).unwrap();
            a.condition.post=Some(p);
            a.resize_post();
        }
    }

    pub(in crate::formal_bootstrap) fn end_opening(&mut self,id:&str){
        if let Some(a)=self.armies.units.get_mut(id) {
            if a.condition.post.as_ref().is_some_and(|p|p.opening.is_some()){a.condition.post=None;}
        }
    }

    fn opening_matches(&self,id:&str,a:&StrategicArmy,p:&Post)->bool{
        let Some((battle,foe,point))=&p.opening else{return false;};
        p.matches(a,self.clock.current_day()) && a.supply==ArmySupply::CutOff && a.condition.shortage_days==1
            && a.has_opening_issue(p.day) && self.armies.units.get(foe).is_some_and(|b|
                b.point==*point && ground_distance_metres(a.point,b.point)<=1500. && same_space(a.cell,b.cell))
            && self.armies.contact.values().any(|c|c.battle_id==*battle && c.defender.as_ref().is_some_and(|d|
                c.attacker.id==id && &d.id==foe || &c.attacker.id==foe && d.id==id))
            && (*battle==0 || self.land_battle_record().is_some_and(|s|s.id==*battle
                && s.battle.outcome.is_none() && s.battle.projectiles.len()==
                    (s.battle.report(LandTeam::Friendly).shots+s.battle.report(LandTeam::Opposing).shots) as usize))
    }

    pub(super) fn valid_field_post(&self, id: &str, a: &StrategicArmy) -> bool {
        let Some(p) = &a.condition.post else { return true };
        p.matches(a, self.clock.current_day()) && p.day > 0 && p.infantry > 0
            && p.opening.as_ref().is_none_or(|(battle,_,_)|*battle!=0 && self.opening_matches(id,a,p))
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
        let committed=u64::from(self.group_spent(id).1);
        let ordinary=artillery.saturating_sub(committed).saturating_sub(a.ordnance.pattern_issue.sections.reserved() as u64)
            .saturating_sub(a.deployed_guns()+u64::from(a.condition.launcher.is_some())
                +u64::from(a.condition.mounted_job.is_some()));
        let share=|n:u64|(u128::from(n)*10_000/u128::from(a.strength.max(1))) as u64;
        let detached=share(artillery)-share(ordinary);
        let armor=a.effective_composition().armor;
        let assigned=self.assigned_tank(id);
        let tank_crew=if assigned {share(armor)-share(armor.saturating_sub(6))} else {0};
        if !a.supplied_infantry(day) && a.condition.post.as_ref().is_some_and(|p|p.prepared>0
            && self.opening_matches(id,a,p) && self.garrison_site(id,a) && self.army_supplied_by_home(a)) {
            let sheltered=share(a.condition.post.as_ref().unwrap().prepared);
            return FieldDefense {armor_target,detached,tank_crew,sheltered,..Default::default()};
        }
        if !a.supplied_infantry(day) || self.army_unavailable_for_land(id)
            || !self.home_commands_army(a) { return FieldDefense {armor_target,detached,tank_crew,..Default::default()}; }

        let sheltered = a.condition.post.as_ref().filter(|p| p.matches(a, day) && p.prepared > 0
            && self.garrison_site(id, a)).map_or(0, |p| share(p.prepared));
        let dispersed = if self.technology_known_by(&a.government, "open_order_tactics", day)
            && self.technology_known_by(&a.government, "field_telegraph", day) {
            let armed=self.skirmishers(id,a,day);
            let early=self.scout_notice(id).max(self.air_notice(id)).max(self.liaison_coverage(id,a,day)).min(armed);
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
            if defense.model==crate::land_battle::TankModel::Universal {
                defense.model=self.universal_role(id);
            }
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
        let semi=a.rapid_strength(day);
        let assault=a.assault_strength(day);
        if (sections.iter().any(|&n|n>0) || semi>0 || assault>0) && !self.military_refuses_orders(id)
            && a.condition.organization_bp>=7_500 {
            defense.semi=semi;
            defense.assault=assault;
            defense.packet=a.has_assault_packet();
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
        let teams = a.support_capacity().saturating_sub(committed);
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

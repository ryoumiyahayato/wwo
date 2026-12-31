// A roster changes personnel assignments only. Daily procurement remains
// responsible for filling each deficit and issuing paid patterns.
use super::*;

#[derive(Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Order {
    owner:String, actor:String, day:i64, point:[f64;2],
    before:ArmyComposition, after:ArmyComposition,
}

impl InitialWorld {
    fn formation_available(&self,id:&str,manual:bool)->bool {
        let Some(a)=self.armies.units.get(id) else {return false};
        let owner=&a.government;
        a.strength>0 && a.destination.is_none() && self.home_commands_army(a)
            && self.political_successor(owner).is_none() && !self.armies.engaged(id)
            && !self.armies.pending.iter().any(|p|p==id) && !self.army_unavailable_for_land(id)
            && self.local_arsenal_district(id).is_some() && self.military_counter_public(a)
            && !self.military_refuses_orders(id) && self.army_directive(id).posture!=ArmyPosture::Guerrilla
            && (if manual {self.player_commands_government(owner) && self.player_commands_army(id)}
                else {!self.player_directs(owner) && !self.player_commands_army(id)
                    && !self.player_directs(a.organization.as_str()) && !self.armies.directives.contains_key(id)
                    && self.public_works_authorized(owner,None)})
    }

    fn formation_targets(&self,id:&str)->Vec<ArmyComposition> {
        let a=&self.armies.units[id];
        let limit=self.army_specialist_limit(id).unwrap_or(0);
        let n=a.strength;
        let mut choices=vec![ArmyComposition::infantry(n)];
        let guns=(n/5).min(limit);
        let armor=if self.armor_available(&a.government) {(n/10).min(limit)} else {0};
        for (artillery,armor) in [(guns,0),(0,armor),(guns.min(limit-armor),armor)] {
            let target=ArmyComposition {infantry:n-artillery-armor,cavalry:0,artillery,armor};
            if !choices.contains(&target) {choices.push(target);}
        }
        choices.retain(|c|*c!=a.effective_composition());
        choices
    }

    pub fn player_formations(&self,id:&str)->Vec<ArmyComposition> {
        if self.armies.formations.contains_key(id) || !self.formation_available(id,true) {return Vec::new();}
        self.formation_targets(id)
    }

    pub fn pending_formation(&self,id:&str)->Option<ArmyComposition> {
        let o=self.armies.formations.get(id)?;
        (self.player_commands_government(&o.owner) && self.player_commands_army(id)).then_some(o.after)
    }

    pub fn order_player_formation(&mut self,id:&str,target:ArmyComposition,cancel:bool)->io::Result<()> {
        self.ensure_no_incomplete_day()?;
        if cancel {
            if self.pending_formation(id)!=Some(target) {return Err(invalid("待执行编制令已变化"));}
            self.armies.formations.remove(id);
        } else {
            if !self.player_formations(id).contains(&target) {return Err(invalid("编制、授权或专业兵员已变化"));}
            let a=&self.armies.units[id];
            self.armies.formations.insert(id.into(),Order{owner:a.government.clone(),actor:self.player.clone(),
                day:self.clock.current_day()+1,point:a.point,before:a.effective_composition(),after:target});
        }
        Ok(())
    }

    fn formation_stock(&self,id:&str,target:ArmyComposition,sources:&[(String,String,bool)])->bool {
        let a=&self.armies.units[id];
        let owner=&a.government;
        let mut cost=0i64;
        let (guns,armor)=(u128::from(target.artillery),u128::from(target.armor));
        for (good,quantity) in [("machinery",guns*2+armor*10),("steel",guns*30+armor*200)] {
            let Ok(n)=i64::try_from(quantity) else {return false};
            let book=&self.org_registry.allocation;
            if book.stopped(owner,good) || book.stopped(id,good) || book.target(id,good).limit(n)<n {return false;}
            let missing=n-a.ordnance.equipment_milli.get(good).copied().unwrap_or(0);
            if missing<=0 {continue;}
            let Some(price)=sources.iter().filter_map(|(unit,center,_)|{
                let stock=self.macro_economy.local_good(center,good)?;
                if !stock.inventory.is_finite() || (stock.inventory*1000.).floor()<missing as f64 {return None;}
                self.retail_quote_at(unit,center,good,missing).ok().map(|q|q.amount_centimes)
            }).filter(|&n|n>0).min() else {return false};
            cost=cost.saturating_add(price);
        }
        self.ledger.default_account(owner).is_some_and(|cash|cost<=cash.available
            && i128::from(cost)*10<=i128::from(self.discretionary_cash(owner))-i128::from(self.wages.unpaid_for(cash.account_id)))
    }

    pub(super) fn settle_formations(&mut self,sites:&board::Sites) {
        let day=self.clock.current_day();
        let mut occupied=BTreeSet::new();
        let orders=std::mem::take(&mut self.armies.formations);
        let manual:BTreeSet<_>=orders.keys().cloned().collect();
        for (id,o) in orders {
            if o.day>day {self.armies.formations.insert(id,o);continue;}
            if o.day!=day || o.actor!=self.player || !self.formation_available(&id,true) {continue;}
            let a=&self.armies.units[&id];
            if a.government!=o.owner || a.point!=o.point || a.effective_composition()!=o.before
                || !self.formation_targets(&id).contains(&o.after) {continue;}
            if self.set_army_composition(&o.owner,&id,o.after).is_ok() {
                // A later change of government must not erase a deliberate infantry roster.
                self.armies.directives.entry(id).or_default();
            }
        }
        let candidates=self.armies.units.iter().filter(|(id,a)|!manual.contains(*id)
            && a.strength>=10 && a.effective_composition()==ArmyComposition::infantry(a.strength)
            && a.condition.organization_bp>=7500 && !self.armies.directives.contains_key(*id)
            && self.active_opponent(&a.government).is_some() && !self.military_pay_overdue(&a.government)
            && self.formation_available(id,false)).map(|(id,_)|id.clone()).collect::<Vec<_>>();
        for id in candidates {
            let a=&self.armies.units[&id];
            let owner=a.government.clone();
            let Some(d)=self.local_arsenal_district(&id) else {continue};
            if occupied.contains(&d) {continue;}
            let sources=self.local_army_supply_sources(&id,sites);
            // Prefer a mixed issue when the existing pool and local offer cover both arms.
            let Some(c)=self.formation_targets(&id).into_iter().rev().find(|&c|
                self.formation_stock(&id,c,&sources)) else {continue};
            if self.set_army_composition(&owner,&id,c).is_ok() {occupied.insert(d);}
        }
    }

    pub(super) fn validate_formations(&self)->io::Result<()> {
        for (id,o) in &self.armies.formations {
            let n=o.before.total();
            if id.is_empty() || o.actor.is_empty() || o.owner.is_empty() || n.is_none_or(|n|n==0)
                || o.after.total()!=n || o.before==o.after || o.point.iter().any(|x|!x.is_finite())
                || o.day!=self.clock.current_day()+1 {
                return Err(invalid("待执行编制令人数或日期不符"));
            }
        }
        Ok(())
    }
}

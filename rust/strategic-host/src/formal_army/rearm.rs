//! A pattern identifies a paid lot; it is not a new market commodity.
use super::*;
use crate::formal_ledger::MAX_AMOUNT;
use crate::formal_macro::PRICE_SCALE;

#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub(super) struct PatternIssue {
    #[serde(default)] pub(super) rifles: i64,
    #[serde(default)] pub(super) field_sets: i64,
}
impl PatternIssue {
    pub(super) fn empty(&self) -> bool { self.rifles == 0 && self.field_sets == 0 }
    pub(super) fn valid_for(&self, goods: &BTreeMap<String,i64>) -> bool {
        [("small_arms",self.rifles),("machinery",self.field_sets)].into_iter()
            .all(|(g,n)| (0..=goods.get(g).copied().unwrap_or(0)).contains(&n))
    }
    pub(super) fn released(&self, goods:&BTreeMap<String,i64>, returns:&[(String,i64)]) -> Self {
        let taken=|good:&str,tag:i64| {
            let sent=returns.iter().find(|(g,_)|g==good).map_or(0,|v|v.1);
            (tag-(goods.get(good).copied().unwrap_or(0)-sent)).max(0)
        };
        Self{rifles:taken("small_arms",self.rifles),field_sets:taken("machinery",self.field_sets)}
    }
    pub(super) fn for_good(self,good:&str)->i64 {
        match good {"small_arms"=>self.rifles,"machinery"=>self.field_sets,_=>0}
    }
    pub(super) fn retain(&mut self, goods: &BTreeMap<String,i64>) {
        self.rifles = self.rifles.min(goods.get("small_arms").copied().unwrap_or(0));
        self.field_sets = self.field_sets.min(goods.get("machinery").copied().unwrap_or(0));
    }
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub(super) struct Arsenal {
    #[serde(default)] old: i64,
    #[serde(default)] rifles: i64,
    #[serde(default)] field_sets: i64,
    #[serde(default)] rounds: i64,
    #[serde(default)] old_machinery: i64,
}
impl Arsenal {
    fn valid(&self) -> bool {
        [self.old,self.rifles,self.field_sets,self.rounds,self.old_machinery].iter()
            .all(|n| (0..=MAX_AMOUNT).contains(n))
            && self.old <= MAX_AMOUNT - self.rifles
            && self.field_sets <= MAX_AMOUNT - self.old_machinery
    }
    fn channel(&mut self, kind: Lot) -> &mut i64 {
        match kind { Lot::Older => &mut self.old, Lot::Rifle => &mut self.rifles,
            Lot::Field => &mut self.field_sets, Lot::Rounds => &mut self.rounds }
    }
    fn total(&self, kind: Lot) -> i64 {
        match kind { Lot::Older|Lot::Rifle => self.old+self.rifles,
            Lot::Field=>self.old_machinery+self.field_sets, Lot::Rounds=>self.rounds }
    }
}
#[derive(Clone, Copy)]
pub(in crate::formal_bootstrap) enum Lot { Older, Rifle, Field, Rounds }
impl Lot {
    fn good(self) -> &'static str {
        match self { Self::Older|Self::Rifle=>"small_arms", Self::Field=>"machinery", Self::Rounds=>"ammunition" }
    }
}
pub(in crate::formal_bootstrap) struct ArsenalOffer {
    owner:String, unit:String, district:AdminId, firm:String, center:String, kind:Lot, produced:i64, opening:f64,
}
#[derive(Clone, Copy)]
pub(super) struct Muster { modern:i64, old:i64, national:i64 }

impl InitialWorld {
    // Landed foreign stores keep their actual district rather than teleporting to the capital.
    pub(super) fn room_for_foreign_arms(&self, owner:&str, d:AdminId, good:&str, n:i64)->bool {
        let kind=match good { "small_arms"=>Lot::Older, "ammunition"=>Lot::Rounds, _=>return false };
        let stock=self.armies.local_arsenals.get(owner).and_then(|r|r.get(&d)).copied().unwrap_or_default();
        n>0 && n<=MAX_AMOUNT-stock.total(kind)
    }
    pub(super) fn unload_foreign_arms(&mut self,owner:&str,d:AdminId,good:&str,n:i64) {
        let kind=if good=="small_arms"{Lot::Older}else{Lot::Rounds};
        let stock=self.armies.local_arsenals.entry(owner.into()).or_default().entry(d).or_default();
        *stock.channel(kind)+=n;
    }
    pub(super) fn valid_local_arsenals(&self) -> bool {
        self.armies.local_arsenals.iter().all(|(owner, sites)| self.political_organization(owner).is_some()
            && sites.iter().all(|(d,s)| self.administration().get(*d).is_some() && s.valid()))
    }

    pub(super) fn check_pattern_return(&self,owner:&str,d:AdminId,p:PatternIssue)->io::Result<()> {
        let s=self.armies.local_arsenals.get(owner).and_then(|rows|rows.get(&d)).copied().unwrap_or_default();
        if p.rifles>MAX_AMOUNT-s.total(Lot::Rifle) || p.field_sets>MAX_AMOUNT-s.total(Lot::Field) {
            return Err(invalid("归还装备超出仓容量"))
        }
        Ok(())
    }
    pub(super) fn put_pattern_return(&mut self,owner:&str,d:AdminId,p:PatternIssue) {
        if p.empty(){return}
        let s=self.armies.local_arsenals.entry(owner.into()).or_default().entry(d).or_default();
        s.rifles+=p.rifles;
        s.field_sets+=p.field_sets;
    }

    /// Receipts have no effect on readiness until a real unit draws them.
    pub fn army_pattern_equipment(&self, id: &str) -> Option<(i64,i64)> {
        self.armies.units.get(id).map(|a|(a.ordnance.pattern_issue.rifles,a.ordnance.pattern_issue.field_sets))
    }

    /// Each item is a slice of a batch actually completed this day, not an
    /// inference from a national technology flag or a market's opening stock.
    pub(in crate::formal_bootstrap) fn arsenal_shift_offers(&self) -> Vec<ArsenalOffer> {
        let mut offers = Vec::new();
        for (plant,_) in self.industrial_plants() {
            let firm = plant.firm();
            let Some(&batches) = self.enterprises.industry_daily_batches.get(&firm) else {continue};
            let kind = match (plant.recipe.as_str(),plant.method.as_ref().map(|m| m.id.as_str())) {
                ("arms_factory", Some("arms_factory.gauges")) => if self.arsenal_pattern_eligible(&plant.organization(),false) {Lot::Rifle} else {Lot::Older},
                ("arms_factory", Some("arms_factory.field_sets")) if self.arsenal_pattern_eligible(&plant.organization(),true) => Lot::Field,
                ("arms_factory", None|Some("arms_factory")) => Lot::Older,
                ("ammunition_factory", _) => Lot::Rounds,
                _ => continue,
            };
            let Some(per_batch) = plant.outputs.get(kind.good()).copied() else {continue};
            let Some(q) = per_batch.checked_mul(batches).filter(|q| *q>0) else {continue};
            let Some(state) = self.administration().get(plant.district_id) else {continue};
            let Some(owner) = state.controlling_government_org_id.as_deref() else {continue};
            if state.contested || self.active_opponent(owner).is_none() {continue}
            let Ok(center) = self.credit_center(plant) else {continue};
            let station = center.strip_prefix("market:center:").or_else(||self.transport.network().area_node(&plant.polity));
            if !station.is_some_and(|s| self.administrative_opening.station_district(self.transport.network(),s)
                .or_else(||self.administrative_opening.district_for_place(s,self.place_coordinates(s)))==Some(plant.district_id))
            {continue}
            let Some(shelf)=self.macro_economy.local_good(&center,kind.good()) else {continue};
            offers.push(ArsenalOffer{owner:owner.into(),unit:plant.polity.clone(),district:plant.district_id,
                firm,center,kind,produced:q,opening:shelf.inventory});
        }
        offers
    }

    pub(in crate::formal_bootstrap) fn receive_arsenal_batches(&mut self, day:i64, minute:i64, offers:Vec<ArsenalOffer>) -> io::Result<()> {
        for ArsenalOffer{owner,unit,district,firm,center,kind,produced,opening} in offers {
            let g = kind.good();
            let reference = format!("arsenal:{day}:{firm}:{g}");
            if self.ledger.payment(&reference).is_some() {continue}
            let lots = self.armies.local_arsenals.get(&owner).and_then(|r|r.get(&district)).copied().unwrap_or_default();
            // At most a week's current local production held as working reserve.
            let goal = produced.saturating_mul(7).min(MAX_AMOUNT);
            let in_kind=match kind {Lot::Older=>lots.old,Lot::Rifle=>lots.rifles,Lot::Field=>lots.field_sets,Lot::Rounds=>lots.rounds};
            let need=(goal-in_kind).max(0).min(produced).min(MAX_AMOUNT-lots.total(kind));
            if need == 0 {continue}
            let Some(stock) = self.macro_economy.local_good(&center,g) else {continue};
            let Some(cash) = self.ledger.default_account(&owner).map(|r|r.available) else {continue};
            let Some(price)=self.army_supply_price(&firm,&unit,&center,g) else {continue};
            if price<=0 || cash<=0 {continue}
            let ticks = stock.ask_ticks_at(price);
            if ticks<=0 {continue}
            let affordable = (i128::from(cash)*1000*i128::from(PRICE_SCALE)/i128::from(ticks))
                .min(i128::from(MAX_AMOUNT)) as i64;
            // Only the part that cannot be opening stock or another producer's
            // new output is eligible. Otherwise retain the ordinary untyped stock.
            let other=(stock.produced-produced as f64/1000.).max(0.);
            let proven=((stock.inventory-opening-other)*1000.).floor() as i64;
            let aggregate=self.macro_economy.markets()[&unit].commodities.get(g)
                .map_or(0,|s|(s.inventory*1000.).floor() as i64);
            let q = need.min(affordable).min(proven).min(aggregate).min((stock.inventory*1000.).floor() as i64);
            if q<=0 {continue}
            let quote=self.macro_economy.retail_quote(&unit,&center,g,q,price)?;
            if quote.amount_centimes<=0 || quote.amount_centimes>cash {continue}
            let payer=self.ledger.treasury_account(&owner)?;
            let market=self.macro_economy.markets()[&unit].id.clone();
            self.ledger.ensure_market_seller(&market)?;
            let seller=format!("account:market_receipts:{market}");
            let ledger=&mut self.ledger;
            self.macro_economy.sell_existing_stock(&unit,&market,quote,price,|amount|
                ledger.transfer(&reference,&payer,&seller,amount,minute,"purchase",&firm))?;
            *self.armies.local_arsenals.entry(owner).or_default().entry(district).or_default().channel(kind)+=q;
        }
        Ok(())
    }

    // Only physically present stocks can be issued. Prepositioned field
    // stores remain at the receiving district; no distant depot teleports.
    pub(super) fn rearm_present_unit(&mut self,id:&str) {
        let a=&self.armies.units[id];
        let Some(d)=self.deployed_district(a) else {return};
        if a.destination.is_some() || self.administration().get(d).is_none_or(|r| r.contested
            || r.controlling_government_org_id.as_deref()!=Some(a.government.as_str())) {return}
        let owner=a.government.clone();
        let targets=a.equipment_targets();
        let c=a.effective_composition();
        let Some(s)=self.armies.local_arsenals.get_mut(&owner).and_then(|rows|rows.get_mut(&d)) else {return};
        let a=self.armies.units.get_mut(id).unwrap();
        // Exchange older pieces at this very warehouse. Tagged quantities
        // are subsets of carried physical stores, not second inventories.
        for (good,target,modern,old,tag) in [
            ("small_arms",targets.get("small_arms").copied().unwrap_or(0),&mut s.rifles,&mut s.old,&mut a.ordnance.pattern_issue.rifles),
            ("machinery",i64::try_from(c.artillery).unwrap_or(i64::MAX).saturating_mul(2),&mut s.field_sets,&mut s.old_machinery,&mut a.ordnance.pattern_issue.field_sets),
        ] {
            if target<=*tag || *modern==0 {continue}
            let have=a.ordnance.equipment_milli.entry(good.into()).or_default();
            let issue=(target-*tag).min(*modern);
            let replace=issue.saturating_sub((target-*have).max(0)).min((*have-*tag).max(0));
            let net=issue-replace;
            *modern-=issue; *old+=replace; *have+=net; *tag+=issue;
        }
        a.ordnance.equipment_bp=a.equipment_coverage();
    }

    pub(super) fn local_issue(&mut self,id:&str,g:&str,need:i64)->i64 {
        let a=&self.armies.units[id];
        let Some(d)=self.deployed_district(a) else {return 0};
        if need<=0 || a.destination.is_some() || self.administration().get(d).is_none_or(|r|r.contested
            || r.controlling_government_org_id.as_deref()!=Some(a.government.as_str())) {return 0}
        let Some(s)=self.armies.local_arsenals.get_mut(&a.government).and_then(|r|r.get_mut(&d)) else{return 0};
        let balance=match g {"ammunition"=>&mut s.rounds,"small_arms"=>&mut s.old,"machinery"=>&mut s.old_machinery,_=>return 0};
        let n=need.min(*balance); *balance-=n; n
    }

    pub(super) fn formation_stock_ready(&self,id:&str,members:u64)->bool {
        let a=&self.armies.units[id];
        if self.active_opponent(&a.government).is_none() {return true}
        let target=a.equipment_targets().get("small_arms").copied().unwrap_or(0);
        let have=a.ordnance.equipment_milli.get("small_arms").copied().unwrap_or(0);
        i128::from(target)+i128::from(members)<=i128::from(have)
    }

    pub(super) fn reinforce_issue(&self,id:&str,d:AdminId,members:u64)->io::Result<Option<Muster>> {
        let a=&self.armies.units[id];
        if self.active_opponent(&a.government).is_none() {return Ok(None)}
        let target=a.equipment_targets().get("small_arms").copied().unwrap_or(0);
        let have=a.ordnance.equipment_milli.get("small_arms").copied().unwrap_or(0);
        let need=(i128::from(target)+i128::from(members)-i128::from(have)).max(0);
        if i128::from(have)+need>i128::from(MAX_AMOUNT) {return Err(invalid("扩编超出军械库容量"))}
        self.muster_issue(&a.government,d,need as u64)
    }

    #[cfg(test)]
    pub(super) fn seed_test_muster_arms(&mut self, owner: &str, place: &str, members: u64) {
        let (district, _) = self.army_recruitment_site(place).expect("test recruiting site");
        match self.muster_issue(owner, district, members) {
            Ok(_) => return,
            Err(error) => assert_eq!(error.to_string(), "当地军械库库存不足，暂缓扩编"),
        }
        let store = self.armies.local_arsenals.get(owner)
            .and_then(|sites| sites.get(&district)).copied().unwrap_or_default();
        let members = i64::try_from(members).expect("test muster size");
        let after_rifles = members - store.rifles.min(members);
        let missing = after_rifles - store.old.min(after_rifles);
        assert!(missing > 0 && self.room_for_foreign_arms(owner, district, "small_arms", missing));
        self.unload_foreign_arms(owner, district, "small_arms", missing);
        assert!(self.muster_issue(owner, district, members as u64).unwrap().is_some());
    }

    pub(super) fn muster_issue(&self,owner:&str,district:AdminId,members:u64) -> io::Result<Option<Muster>> {
        if members==0 || self.active_opponent(owner).is_none() {return Ok(None)}
        if self.administration().get(district).is_none_or(|r|r.contested ||
            r.controlling_government_org_id.as_deref()!=Some(owner)) {return Err(invalid("军械库不在本方控制下"))}
        let n=i64::try_from(members).ok().filter(|n|*n<=MAX_AMOUNT).ok_or_else(||invalid("扩编人数超过库容"))?;
        let store=self.armies.local_arsenals.get(owner).and_then(|s|s.get(&district)).copied().unwrap_or_default();
        let modern=store.rifles.min(n);
        let old=store.old.min(n-modern);
        let national=n-modern-old;
        if national>0 && !(self.armies.depots.get(owner).and_then(|s|s.get("small_arms")).copied().unwrap_or(0)>=national
            && self.depot_service_station(owner).and_then(|s|self.administrative_opening.station_district(self.transport.network(),s))==Some(district))
        {return Err(invalid("当地军械库库存不足，暂缓扩编"))}
        Ok(Some(Muster{modern,old,national}))
    }
    pub(super) fn issue_muster_stock(&mut self,owner:&str,district:AdminId,id:&str,issue:Muster) {
        if issue.modern+issue.old>0 {
            let s=self.armies.local_arsenals.get_mut(owner).unwrap().get_mut(&district).unwrap();
            s.rifles-=issue.modern;
            s.old-=issue.old;
        }
        if issue.national>0 {
            *self.armies.depots.get_mut(owner).unwrap().get_mut("small_arms").unwrap()-=issue.national;
        }
        let army=self.armies.units.get_mut(id).unwrap();
        *army.ordnance.equipment_milli.entry("small_arms".into()).or_default()+=issue.modern+issue.old+issue.national;
        army.ordnance.pattern_issue.rifles+=issue.modern;
        army.ordnance.equipment_bp=army.equipment_coverage();
    }
}

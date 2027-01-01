//! A pattern identifies a paid lot; it is not a new market commodity.
use super::*;
use crate::formal_ledger::MAX_AMOUNT;
use crate::formal_macro::PRICE_SCALE;
#[path="rifles.rs"]
mod rifles;
pub(super) use rifles::{Rapid,SEMI,ASSAULT};

/// Fill empty places first. A returned piece must be both carried and
/// replaced. An incomplete delivery cannot issue the unfilled balance.
fn exchange_equipment(target: i64, modern: &mut i64, old: &mut i64, have: &mut i64, tag: &mut i64) {
    let issue = (target - *tag).max(0).min(*modern);
    let fill = issue.min((target - *have).max(0));
    let replace = (issue - fill).min((*have - *tag).max(0));
    *modern -= fill + replace;
    *old += replace;
    *have += fill;
    *tag += fill + replace;
}

#[cfg(test)]
#[test]
fn a_partial_rearmament_returns_only_equipment_actually_replaced() {
    for (initial, shipment, delivered, returned) in [
        (0,10,10,0), (0,100,100,0), (80,10,90,0), (80,50,100,30), (100,130,100,100),
    ] {
        let (mut depot, mut old, mut have, mut tag) = (shipment, 0, initial, 0);
        exchange_equipment(100, &mut depot, &mut old, &mut have, &mut tag);
        assert_eq!((have, old, tag), (delivered, returned, shipment.min(100)));
        assert_eq!(depot + old + have, shipment + initial);
        let first = (depot, old, have, tag);
        exchange_equipment(100, &mut depot, &mut old, &mut have, &mut tag);
        assert_eq!((depot, old, have, tag), first);
    }
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub(super) struct PatternIssue {
    #[serde(default, skip_serializing_if="super::sections::Sections::empty")]
    pub(super) sections:super::sections::Sections,
    #[serde(default)] pub(super) rifles: i64,
    #[serde(default)] pub(super) field_sets: i64,
}
impl PatternIssue {
    pub(super) fn empty(&self) -> bool { self.rifles == 0 && self.field_sets == 0 && self.sections.empty() }
    pub(super) fn valid_for(&self, goods: &BTreeMap<String,i64>) -> bool {
        self.sections.valid(self.rifles,self.field_sets) && [("small_arms",self.rifles),("machinery",self.field_sets)].into_iter()
            .all(|(g,n)| (0..=goods.get(g).copied().unwrap_or(0)).contains(&n))
    }
    pub(super) fn released(&self, goods:&BTreeMap<String,i64>, returns:&[(String,i64)]) -> Self {
        let taken=|good:&str,tag:i64| {
            let sent=returns.iter().find(|(g,_)|g==good).map_or(0,|v|v.1);
            (tag-(goods.get(good).copied().unwrap_or(0)-sent)).max(0)
        };
        Self{sections:Default::default(),rifles:taken("small_arms",self.rifles),field_sets:taken("machinery",self.field_sets)}
    }
    pub(super) fn for_good(self,good:&str)->i64 {
        match good {"small_arms"=>self.rifles,"machinery"=>self.field_sets,_=>0}
    }
    pub(super) fn retain(&mut self, goods: &BTreeMap<String,i64>) {
        self.rifles = self.rifles.min(goods.get("small_arms").copied().unwrap_or(0));

        self.field_sets = self.field_sets.min(goods.get("machinery").copied().unwrap_or(0));
        self.sections.retain(self.rifles,self.field_sets);
    }
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub(super) struct Arsenal {
    // Only the unissued slice from this closing purchase may be designated.
    #[serde(default,skip_serializing_if="Option::is_none")]
    fresh:Option<(i64,i64)>,
    #[serde(default,skip_serializing_if="Option::is_none")]
    fresh_field:Option<(i64,i64)>,
    #[serde(default)] old: i64,
    #[serde(default)] rifles: i64,
    #[serde(default)] field_sets: i64,
    #[serde(default)] rounds: i64,
    #[serde(default)] old_machinery: i64,
}
impl Arsenal {
    fn valid(&self) -> bool {
        self.fresh_field.is_none_or(|(day,n)|day>0 && n>0 && n<=self.field_sets) &&
        self.fresh.is_none_or(|(day,n)|day>0 && n>0 && n<=self.rifles) &&
        [self.old,self.rifles,self.field_sets,self.rounds,self.old_machinery].iter()
            .all(|n| (0..=MAX_AMOUNT).contains(n))
            && self.old <= MAX_AMOUNT - self.rifles
            && self.field_sets <= MAX_AMOUNT - self.old_machinery
    }
    fn take_fresh(&mut self,day:i64,n:i64)->i64 {
        let Some((_,available))=self.fresh.take().filter(|(d,_)|*d==day) else {return 0};
        let used=available.min(n);
        if available>used { self.fresh=Some((day,available-used)); }
        used
    }
    fn use_field(&mut self,day:i64,n:i64) {
        if let Some((_,q))=self.fresh_field.take().filter(|(d,_)|*d==day) {
            self.fresh_field=(q>n).then_some((day,q-n));
        }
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
#[cfg_attr(test,derive(Clone))]
pub(in crate::formal_bootstrap) struct ArsenalOffer {
    owner:String, unit:String, district:AdminId, firm:String, center:String, kind:Lot, produced:i64, opening:f64,
    eligible:i64,
}
pub(in crate::formal_bootstrap) type ShiftOffers=BTreeMap<String,Vec<ArsenalOffer>>;

#[derive(Default)]
pub(in crate::formal_bootstrap) struct ArsenalBid {
    // Net reserve gap, proven current-shift quantity, quoted cost.
    pub(in crate::formal_bootstrap) lines:BTreeMap<&'static str,(i64,i64,i64)>,
    invoices:Vec<(ArsenalOffer,String,i64,i64,i64)>,
}
impl ArsenalBid {
    pub(in crate::formal_bootstrap) fn unclaimed(&self,unit:&str,center:&str,good:&str,
        aggregate:f64,shelf:f64)->i64 {
        let mut national=(aggregate*1000.).floor() as i64;
        let mut local=(shelf*1000.).floor() as i64;
        for (o,_,n,_,_) in &self.invoices {
            if o.unit!=unit || o.kind.good()!=good {continue;}
            national-=*n;
            if o.center==center {local-=*n;}
        }
        national.min(local).max(0)
    }
}
pub(super) struct Muster {
    modern: i64, old: i64, national: i64,
    treasury: Vec<(String, i64)>,
}

impl InitialWorld {
    pub(in crate::formal_bootstrap) fn available_local_arsenal(&self,owner:&str,good:&str)->i64 {
        let kind=match good {"small_arms"=>Lot::Rifle,"ammunition"=>Lot::Rounds,"machinery"=>Lot::Field,_=>return 0};
        self.armies.local_arsenals.get(owner).into_iter().flatten()
            .filter(|(d,_)| self.supply_controller(**d)==Some(owner))
            .fold(0i64,|sum,(_,stock)|sum.saturating_add(stock.total(kind)))
    }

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
            && sites.iter().all(|(d,s)| self.administration().get(*d).is_some() && s.valid()
                && s.fresh_field.is_none_or(|(day,_)|day<=self.clock.current_day()
                    && self.technology_known_by(owner,"heavy_howitzers",day-1))
                && s.fresh.is_none_or(|(day,_)|day<=self.clock.current_day()
                    && (self.section_knowledge(owner,day).into_iter().any(|b|b)
                        || self.technology_known_by(owner,SEMI,day-1)))))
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
                firm,center,kind,produced:q,opening:shelf.inventory,eligible:q});
        }
        offers
    }

    // Only yesterday's actual output at the closing authority can be bid.
    // Subsequent arrivals cannot create a new eligible lot.
    pub(in crate::formal_bootstrap) fn closing_arsenal_offers(&self, offers:Vec<ArsenalOffer>) -> ShiftOffers {
        let mut result=ShiftOffers::new();
        for mut o in offers {
            let g=o.kind.good();
            if self.supply_controller(o.district)!=Some(o.owner.as_str())
                || self.org_registry.allocation.stopped(&o.owner,g) {continue;}
            let Some(stock)=self.macro_economy.local_good(&o.center,g) else {continue};
            let other=(stock.produced-o.produced as f64/1000.).max(0.);
            o.eligible=o.eligible.min(((stock.inventory-o.opening-other)*1000.).floor() as i64);
            if o.eligible>0 {result.entry(o.owner.clone()).or_default().push(o);}
        }
        result
    }

    pub(in crate::formal_bootstrap) fn quote_arsenal_batch(&self, issuer:&str, day:i64,
        offers:Vec<ArsenalOffer>) -> ArsenalBid {
        let mut bid=ArsenalBid::default();
        if offers.is_empty() || self.active_opponent(issuer).is_none() {return bid;}
        for order in offers {
            let ArsenalOffer{owner,unit,district,firm,center,kind,produced,opening,eligible}=&order;
            let (district,kind,produced,opening)=(*district,*kind,*produced,*opening);
            let g = kind.good();
            let reference = format!("arsenal:{day}:{firm}:{g}");
            if owner!=issuer || self.ledger.payment(&reference).is_some() || self.supply_controller(district)!=Some(owner.as_str())
                || self.org_registry.allocation.stopped(owner,g) {continue}
            let (gap,quoted,_)=bid.lines.entry(g).or_insert_with(||{
                let room=self.public_store_target(owner,"",g).saturating_sub(self.public_stores(owner,g))
                    .saturating_sub(self.arms_inbound(owner,g)).max(0);
                (room,0,0)
            });
            let lots = self.armies.local_arsenals.get(owner).and_then(|r|r.get(&district)).copied().unwrap_or_default();
            // At most a week's current local production held as working reserve.
            let goal = self.org_registry.allocation.target(owner,g).limit(produced.saturating_mul(7).min(MAX_AMOUNT));
            let in_kind=match kind {Lot::Older=>lots.old,Lot::Rifle=>lots.rifles,Lot::Field=>lots.field_sets,Lot::Rounds=>lots.rounds};
            let need=(goal-in_kind).max(0).min(produced).min(MAX_AMOUNT-lots.total(kind)).min(*gap-*quoted);
            if need == 0 {continue}
            let Some(stock) = self.macro_economy.local_good(center,g) else {continue};
            let Some(price)=self.army_supply_price(firm,unit,center,g) else {continue};
            if price<=0 {continue}
            let ticks = stock.ask_ticks_at(price);
            if ticks<=0 {continue}
            // Only the part that cannot be opening stock or another producer's
            // new output is eligible. Otherwise retain the ordinary untyped stock.
            let other=(stock.produced-produced as f64/1000.).max(0.);
            let proven=((stock.inventory-opening-other)*1000.).floor() as i64;
            let aggregate=self.macro_economy.markets()[unit].commodities.get(g).map_or(0.,|s|s.inventory);
            let available=bid.unclaimed(unit,center,g,aggregate,stock.inventory);
            let q = need.min(*eligible).min(proven).min(available);
            if q<=0 {continue}
            let Ok(quote)=self.macro_economy.retail_quote(unit,center,g,q,price) else {continue};
            let (_,quoted,cost)=bid.lines.get_mut(g).unwrap();
            *cost=cost.saturating_add(quote.amount_centimes);
            *quoted+=q;
            bid.invoices.push((order,reference,q,ticks,price));
        }
        bid
    }

    pub(in crate::formal_bootstrap) fn settle_arsenal_bid(&mut self, minute:i64, bid:ArsenalBid,
        grants:&mut BTreeMap<&'static str,i64>) -> io::Result<BTreeMap<&'static str,i64>> {
        let mut received=BTreeMap::new();
        for (order,reference,q,ticks,price) in bid.invoices {
            let ArsenalOffer{owner,unit,district,firm,center,kind,produced,..}=order;
            let g=kind.good();
            if self.ledger.payment(&reference).is_some() {continue;}
            let Some(cash)=grants.get_mut(g) else {continue};
            let available=(*cash).min(MAX_AMOUNT-self.macro_economy.local[&center].receipts_due).max(0);
            let affordable=(i128::from(available)*1000*i128::from(PRICE_SCALE)/i128::from(ticks))
                .min(i128::from(MAX_AMOUNT)) as i64;
            let Some(stock)=self.macro_economy.local_good(&center,g) else {continue};
            // The quoted quantities already exclude all other producers.
            // A paid withdrawal earlier in this batch reduces the shelf,
            // not the proven output of a second factory on that shelf.
            let left=(stock.inventory*1000.).floor() as i64;
            let lots=self.armies.local_arsenals.get(&owner).and_then(|r|r.get(&district)).copied().unwrap_or_default();
            let goal=self.org_registry.allocation.target(&owner,g).limit(produced.saturating_mul(7).min(MAX_AMOUNT));
            let in_kind=match kind {Lot::Older=>lots.old,Lot::Rifle=>lots.rifles,Lot::Field=>lots.field_sets,Lot::Rounds=>lots.rounds};
            let aggregate=(self.macro_economy.markets()[&unit].commodities[g].inventory*1000.).floor() as i64;
            let q=q.min(affordable).min(left).min(aggregate).min(goal-in_kind).min(MAX_AMOUNT-lots.total(kind));
            if q<=0 {continue}
            let Ok(quote)=self.macro_economy.retail_quote(&unit,&center,g,q,price) else {continue};
            if quote.amount_centimes<=0 || quote.amount_centimes>*cash {continue}
            let payer=self.ledger.treasury_account(&owner)?;
            let market=self.macro_economy.markets()[&unit].id.clone();
            self.ledger.ensure_market_seller(&market)?;
            let seller=format!("account:market_receipts:{market}");
            let ledger=&mut self.ledger;
            let (paid,())=self.macro_economy.sell_existing_stock(&unit,&market,quote,price,|amount|
                ledger.transfer(&reference,&payer,&seller,amount,minute,"purchase",&firm))?;
            *cash-=paid;
            *received.entry(g).or_default()+=q;
            let day=minute/crate::formal_clock::MINUTES_PER_DAY;
            let field=matches!(kind,Lot::Field) && day>0 && self.technology_known_by(&owner,"heavy_howitzers",day-1);
            let eligible=matches!(kind,Lot::Rifle) && (self.section_knowledge(&owner,day).into_iter().any(|v|v)
                || day>0 && self.technology_known_by(&owner,SEMI,day-1));
            if matches!(kind,Lot::Field) {
                self.tag_armory_melt(&owner,district,&firm,day,lots.field_sets,q,paid);
            }
            let store=self.armies.local_arsenals.entry(owner).or_default().entry(district).or_default();
            *store.channel(kind)+=q;
            if field {
                let previous=store.fresh_field.filter(|(d,_)|*d==day).map_or(0,|(_,n)|n);
                store.fresh_field=Some((day,previous+q));
            }
            if eligible {
                let previous=store.fresh.filter(|(d,_)|*d==day).map_or(0,|(_,n)|n);
                store.fresh=Some((day,previous+q));
            }
        }
        Ok(received)
    }

    // Only physically present stocks can be issued. Prepositioned field
    // stores remain at the receiving district; no distant depot teleports.
    pub(super) fn rearm_present_unit(&mut self,id:&str) {
        self.rearm_present_group(&[id.to_owned()]);
    }

    pub(super) fn rearm_present_group(&mut self,ids:&[String]) {
        use crate::formal_bootstrap::allocation::Claim;
        let mut bids=BTreeMap::<_,Vec<(&str,Claim<'_>)>>::new();
        for id in ids {
            let a=&self.armies.units[id];
            if a.strength==0 || !self.armies.local_arsenals.contains_key(&a.government) {continue;}
            let Some(d)=self.local_arsenal_district(id) else {continue};
            let Some(s)=self.armies.local_arsenals.get(&a.government).and_then(|r|r.get(&d)) else {continue};
            if s.rifles==0 && s.field_sets==0 {continue;}
            let rifles=a.equipment_targets().get("small_arms").copied().unwrap_or(0);
            let sets=i64::try_from(a.effective_composition().artillery).unwrap_or(i64::MAX).saturating_mul(2);
            for (good,n,stock) in [("small_arms",rifles,s.rifles),("machinery",sets,s.field_sets)] {
                if stock==0 {continue;}
                let goal=self.org_registry.allocation.target(id,good).limit(n);
                let gap=goal-a.ordnance.pattern_issue.for_good(good)
                    -self.in_transit_army_milli(id,good)-self.unissued_army_freight_milli(id,good);
                if gap>0 {
                    bids.entry((a.government.clone(),d,good,stock)).or_default().push((id,Claim::new(good,gap)));
                }
            }
        }
        let mut issued_melts=Vec::new();
        for ((owner,d,good,stock),rows) in bids {
            let grants=self.org_registry.allocation.split_shared(stock,&rows);
            let day=self.clock.current_day();
            let knows=self.section_knowledge(&owner,day);
            let heavy=day>0 && self.technology_known_by(&owner,"heavy_howitzers",day-1);
            let s=self.armies.local_arsenals.get_mut(&owner).unwrap().get_mut(&d).unwrap();
            for ((id,request),n) in rows.into_iter().zip(grants) {
                if n<=0 {continue;}
                let a=self.armies.units.get_mut(id).unwrap();
                let (modern,old,tag)=if good=="small_arms" {
                    (&mut s.rifles,&mut s.old,&mut a.ordnance.pattern_issue.rifles)
                } else {
                    (&mut s.field_sets,&mut s.old_machinery,&mut a.ordnance.pattern_issue.field_sets)
                };
                let have=a.ordnance.equipment_milli.entry(good.into()).or_default();
                let mut issued=n;
                exchange_equipment(*tag+request.gap,&mut issued,old,have,tag);
                *modern-=n-issued;
                if good=="small_arms" {
                    let fresh=s.take_fresh(day,n-issued);
                    Self::designate_sections(a,day,knows,fresh);
                } else {
                    s.use_field(day,n-issued);
                    if n>issued {issued_melts.push((owner.clone(),d,id.to_owned(),n-issued));}
                    if heavy {a.assign_heavy(day,n-issued);}
                }
                a.ordnance.equipment_bp=a.equipment_coverage();
            }
        }
        for (owner,d,id,n) in issued_melts {self.draw_armory_melt(&owner,d,&id,n);}
        // Filled rosters may exchange ordinary pattern rifles one-for-one
        // only on an enacted full issue order, after all outstanding gaps.
        // The surrendered rifles stay in the arsenal as ordinary stock.
        let day=self.clock.current_day();
        for id in ids {
            let rifles=self.org_registry.allocation.signed_rearmament(id,"small_arms");
            let guns=self.org_registry.allocation.signed_rearmament(id,"machinery");
            if !rifles && !guns
                || self.armies.engaged(id) || self.armies.pending.contains(id) {continue;}
            let a=&self.armies.units[id];
            if a.strength==0 || !self.home_commands_army(a) || self.military_refuses_orders(id) {continue;}
            let Some(d)=self.local_arsenal_district(id) else {continue};
            let knows=self.section_knowledge(&a.government,day);
            let Some(s)=self.armies.local_arsenals.get_mut(&a.government).and_then(|r|r.get_mut(&d)) else {continue};
            if let Some((_,q))=s.fresh_field.filter(|(d,_)|guns && *d==day) {
                let used=self.armies.units.get_mut(id).unwrap().assign_heavy(day,q);
                // Equal count of surrendered ordinary mechanisms stays at the arsenal.
                s.use_field(day,used);
            }
            let Some((_,n))=s.fresh.filter(|(d,_)|rifles && *d==day) else {continue};
            let used=Self::designate_sections(self.armies.units.get_mut(id).unwrap(),day,knows,n);
            s.take_fresh(day,used);
        }
        self.issue_rapid(ids,day);
    }

    pub(super) fn local_arsenal_district(&self,id:&str)->Option<AdminId> {
        let a=&self.armies.units[id];
        let d=self.deployed_district(a)?;
        if !self.army_supplied_by_home(a) || self.supply_controller(d) != Some(a.government.as_str())
            || a.destination.is_some() || self.administration().get(d).is_none_or(|r| r.contested
            || r.controlling_government_org_id.as_deref()!=Some(a.government.as_str())) {return None}
        Some(d)
    }

    pub(super) fn local_issue_stock(&mut self,owner:&str,d:AdminId,g:&str)->Option<&mut i64> {
        let s=self.armies.local_arsenals.get_mut(owner)?.get_mut(&d)?;
        match g {"ammunition"=>Some(&mut s.rounds),"small_arms"=>Some(&mut s.old),
            "machinery"=>Some(&mut s.old_machinery),_=>None}
    }

    pub(super) fn formation_stock_ready(&self,id:&str,members:u64)->bool {
        let a=&self.armies.units[id];
        if self.active_opponent(&a.government).is_none() {return true}
        let target=a.equipment_targets().get("small_arms").copied().unwrap_or(0);
        let have=a.ordnance.equipment_milli.get("small_arms").copied().unwrap_or(0);
        i128::from(target)+i128::from(members)<=i128::from(have)
    }

    pub(super) fn treasury_issue_authorized(&self, id: &str, good: &str) -> bool {
        let a = &self.armies.units[id];
        matches!(good, "small_arms" | "ammunition") && a.strength > 0 && a.destination.is_none()
            && self.home_commands_army(a) && self.army_supplied_by_home(a) && self.military_counter_public(a)
            && !self.military_refuses_orders(id) && !self.army_unavailable_for_land(id)
            && !self.org_registry.allocation.stopped(id, good)
    }

    // Only plan here. Recruitment, the budget vote or a transport booking
    // can still fail before the unit is entitled to take the goods.
    pub(super) fn treasury_draw_plan(&self, owner: &str, district: AdminId, good: &str, mut need: i64)
        -> Vec<(String, i64)>
    {
        let mut draws = Vec::new();
        for (center, site, available) in self.treasury_arms(owner, good) {
            if need <= 0 { break; }
            if site != district { continue; }
            let n = need.min(available);
            draws.push((center.into(), n));
            need -= n;
        }
        draws
    }

    pub(super) fn reinforce_issue(&self,id:&str,d:AdminId,members:u64)->io::Result<Option<Muster>> {
        let a=&self.armies.units[id];
        if self.active_opponent(&a.government).is_none() {return Ok(None)}
        let target=a.equipment_targets().get("small_arms").copied().unwrap_or(0);
        let have=a.ordnance.equipment_milli.get("small_arms").copied().unwrap_or(0);
        let need=(i128::from(target)+i128::from(members)-i128::from(have)).max(0);
        if i128::from(have)+need>i128::from(MAX_AMOUNT) {return Err(invalid("扩编超出军械库容量"))}
        let issue = self.muster_issue(&a.government,d,need as u64)?;
        if issue.as_ref().is_some_and(|i| !i.treasury.is_empty()) && !self.treasury_issue_authorized(id, "small_arms") {
            return Err(invalid("部队无权领取财政军械库的枪支"));
        }
        Ok(issue)
    }

    pub(super) fn muster_issue(&self,owner:&str,district:AdminId,members:u64) -> io::Result<Option<Muster>> {
        if members==0 || self.active_opponent(owner).is_none() {return Ok(None)}
        if self.supply_controller(district) != Some(owner)
            || self.administration().get(district).is_none_or(|r|r.contested ||
            r.controlling_government_org_id.as_deref()!=Some(owner)) {return Err(invalid("军械库不在本方控制下"))}
        let n=i64::try_from(members).ok().filter(|n|*n<=MAX_AMOUNT).ok_or_else(||invalid("扩编人数超过库容"))?;
        let store=self.armies.local_arsenals.get(owner).and_then(|s|s.get(&district)).copied().unwrap_or_default();
        let modern=store.rifles.min(n);
        let old=store.old.min(n-modern);
        let treasury = self.treasury_draw_plan(owner, district, "small_arms", n-modern-old);
        let national=n-modern-old-treasury.iter().map(|(_,n)| *n).sum::<i64>();
        if national>0 && !(self.armies.depots.get(owner).and_then(|s|s.get("small_arms")).copied().unwrap_or(0)>=national
            && self.depot_service_station(owner).and_then(|s|self.administrative_opening.station_district(self.transport.network(),s))==Some(district))
        {return Err(invalid("当地军械库库存不足，暂缓扩编"))}
        Ok(Some(Muster{modern,old,national,treasury}))
    }
    pub(super) fn issue_muster_stock(&mut self,owner:&str,district:AdminId,id:&str,issue:Muster) {
        let day=self.clock.current_day();
        let knows=self.section_knowledge(owner,day);
        let mut fresh=0;
        if issue.modern+issue.old>0 {
            let s=self.armies.local_arsenals.get_mut(owner).unwrap().get_mut(&district).unwrap();
            s.rifles-=issue.modern;
            fresh=s.take_fresh(day,issue.modern);
            s.old-=issue.old;
        }
        if issue.national>0 {
            *self.armies.depots.get_mut(owner).unwrap().get_mut("small_arms").unwrap()-=issue.national;
        }
        let mut total = issue.modern + issue.old + issue.national;
        for (center, n) in issue.treasury {
            self.draw_treasury_arms(owner, "small_arms", &center, id, n,
                crate::formal_bootstrap::finance::armories::Draw::Muster);
            total += n;
        }
        let army=self.armies.units.get_mut(id).unwrap();
        *army.ordnance.equipment_milli.entry("small_arms".into()).or_default()+=total;
        army.ordnance.pattern_issue.rifles+=issue.modern;
        Self::designate_sections(army,day,knows,fresh);
        army.ordnance.equipment_bp=army.equipment_coverage();
    }
}

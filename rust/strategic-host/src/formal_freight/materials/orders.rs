use super::*;

fn sellers(l:&mut Ledger,markets:&[String],id:&str,legs:&[PaymentLeg<'_>],minute:i64)->io::Result<()>{
    if let Some((m,tail))=markets.split_first(){l.with_market_seller(m,|ledger|sellers(ledger,tail,id,legs,minute))}
    else{l.batch_payment(id,legs,minute,&BTreeMap::new())}
}
impl InitialWorld{
    // Observe the closed shift before electricity is cleared. No kWh is
    // reserved by this observation. Every later cell run draws power anew.
    pub(in crate::formal_bootstrap) fn note_material_sites(&mut self,day:i64){
        let mut ready=Vec::new();
        if Feed::Electrode.issues(date_at_day(day).0){
            for (firm,&n) in &self.enterprises.industry_daily_batches{
                if n<=0{continue;}
                let Some(p)=self.enterprises.lines.get(firm).map(|l|&l.plant) else{continue};
                if p.recipe!="machine_works" || self.maintenance_principal(p)!=Some((p.organization(),p.firm()))
                    || !self.technology_known_by(&p.organization(),"electric_generators",day-1){continue;}
                let Ok(center)=self.credit_center(p) else{continue};
                if self.macro_economy.public_kwh(&center)<309 || !self.local_utility_shift(&center,day){continue;}
                let Some(to)=center.strip_prefix("market:center:").and_then(|s|self.transport.network().routing_node(s)) else{continue};
                let Some(shift)=[p.production_payment_reference(day*DAY),format!("private-wage:{}:{}",p.site(),day*DAY)]
                    .into_iter().find(|r|!self.ledger.disputed(r) && tariff_shift_present(&self.ledger,p,day as u32,r)) else{continue};
                ready.push(Site{owner:p.organization(),firm:p.firm(),account:p.account(),unit:p.polity.clone(),
                    center,to:to.into(),shift,day});
            }
        }
        self.freight.materials.ready=ready;
    }
    pub(super) fn material_terminal(&self,center:&str,station:&str,unit:&str)->Option<AdminId>{
        let net=self.transport.network();
        if net.routing_node(center.strip_prefix("market:center:")?)?!=station || self.market_unit_at(station)?!=unit
            || self.macro_economy.local.get(center)?.unit!=unit{return None;}
        let d=self.administrative_opening.station_district(net,station)?;
        (!self.administration().get(d)?.contested && self.fiscal_district_owner(d).is_some()).then_some(d)
    }
    fn special_bid(&mut self,s:Site,local:&mut BTreeMap<String,LocalInputs>)->Option<(Offer,Vec<(Plan,AdminId)>)>{
        let year=date_at_day(s.day).0;
        let who=&s.owner;
        let org=self.organization(who)?;
        if self.org_registry.allocation.stopped(who,KEY) || self.org_registry.allocation.stopped(who,"production")
            || self.wages.unpaid_for(&s.account)>0 || self.enterprises.stopped.contains(&s.firm){return None;}
        let wages=org.terms.map_or(0,|t|t.hours.saturating_mul(t.wage_per_hour).saturating_mul(t.positions as i64).saturating_mul(28));
        let a=self.ledger.default_account(&s.firm)?;
        if a.account_id!=s.account || a.denomination!=CURRENCY{return None;}
        let free=a.available.saturating_sub(self.ledger.dividend_guard(&s.account,&s.firm)).saturating_sub(wages);
        let net=self.transport.network();
        let dest=self.material_terminal(&s.center,&s.to,&s.unit)?;
        let receiving=local.get_mut(&s.center)?;
        if self.macro_economy.distillate_station(&s.center,receiving)?!=s.to{return None;}
        let rate=self.macro_economy.local.get(&s.center)?.paid_sector_work(s.day*DAY)[1].0.filter(|r|(1..=1_000_000).contains(r))?;
        let mut plans=Vec::new();
        let mut lines=Vec::new();
        let mut value=0;
        let mut sale=BTreeMap::<String,i64>::new();
        let policy=self.trade_policy();
        let _=net;
        for feed in FEEDS{
            let book=&self.freight.materials;
            if !book.missing(&s.firm,&s.center,feed){continue;}
            let serial=book.serial(feed,year)?;
            let origin=feed.origin();
            let input=local.get_mut(origin)?;
            let from=self.macro_economy.distillate_station(origin,input)?;
            let d=self.material_terminal(origin,&from,feed.unit())?;
            let m=&self.macro_economy;
            if d==dest || !m.special_cargo_room(origin,d,s.day,LOAD,feed.kg(),input){return None;}
            let r=m.local.get(origin)?.paid_sector_work(s.day*DAY)[1].0.filter(|n|(1..=1_000_000).contains(n))?;
            let price=feed.price(r);
            let id=&m.markets().get(feed.unit())?.id;
            let total=sale.entry(id.clone()).or_default();
            *total+=price;
            let worker=self.ledger.opening_class_account(origin,0).ok()?;
            if self.ledger.room_for_receipt(&worker)?<r*LOAD || m.local[origin].receipts_due>MAX_AMOUNT-price
                || self.ledger.room_for_receipt(&Ledger::market_account_id(id)).unwrap_or(MAX_AMOUNT)<*total{return None;}
            let land=ModeSet::only(TransportMode::Domestic).with(TransportMode::Rail);
            let modes=if feed==Feed::Cryolite{land.with(TransportMode::Shipping).with(TransportMode::PortTransfer)}else{land};
            let allowed=policy.modes_for_good(&from,&s.to,None,feed.id())?.intersection(modes);
            let ready=s.day*DAY+LOAD*60;
            let grams=feed.kg() as u64*1000;
            let p=self.transport.quote_weighed(&from,&s.to,Some(&from),allowed,1,ready,Traffic::PlayerFreight,Some(grams)).ok()?;
            let p=m.quote_pooled_sea(&self.transport,p,Traffic::PlayerFreight,ready+TERM*DAY).ok()?;
            if p.route().carrier_account_id.is_some() || !p.canal_dues_allowed(&self.ledger,true)
                || p.route().legs.iter().any(|l|l.prototype_only || !allowed.contains(l.mode))
                || !p.route().legs.iter().any(|l|l.mode==TransportMode::Rail)
                || feed==Feed::Cryolite && !p.pooled_steam() || p.arrival_minute()>ready+TERM*DAY{return None;}
            let fare=p.fare_centimes();
            let dues=self.import_duties_at(feed.unit(),&s.unit,Some((&from,&s.to)),Some(feed.id()),price);
            if !(1..=MAX_AMOUNT/100).contains(&fare) || Ledger::import_quote_total(&dues).ok()?>price{return None;}
            let q=Quote{feed,serial,from,rate:r,fare,dues};
            value+=q.invoice(rate);
            lines.push(q);
            plans.push((p,d));
        }
        if lines.is_empty() || value>free || self.org_registry.allocation.split(who,free,&[Claim::new(KEY,value)])[0]<value
            || !self.macro_economy.special_cargo_room(&s.center,dest,s.day,(LOAD+ASSAY)*lines.len() as i64,
                lines.iter().map(|q|q.feed.kg()).sum(),local.get_mut(&s.center)?){return None;}
        Some((Offer{site:s,rate,lines},plans))
    }

    fn order_materials(&mut self,b:Offer,plans:Vec<(Plan,AdminId)>,local:&mut BTreeMap<String,LocalInputs>,permit:Option<Permit>)->io::Result<()>{
        let s=&b.site;
        let mut tickets=Vec::new();
        let mut rows=Vec::new();
        let mut markets=Vec::new();
        let mut frozen=Vec::new();
        let mut duties=Vec::new();
        let handling=b.rate*(LOAD+ASSAY);
        let post=(||->io::Result<()>{
            for (q,(plan,d)) in b.lines.iter().zip(plans){
                let t=self.transport.reserve_freight(plan)?;
                tickets.push((t,d));
                self.ledger.lock_import_duty(&customs(t),&s.account,q.duty())?;
                duties.push(t);
                self.ledger.reserve(&hold(t),&s.account,handling)?;
                frozen.push(t);
                let m=&self.macro_economy.markets()[q.feed.unit()].id;
                if !markets.contains(m){markets.push(m.clone());}
                let worker=self.ledger.opening_class_account(q.feed.origin(),0)?;
                rows.extend(s.receipts(q,t,b.rate,Ledger::market_account_id(m),worker));
            }
            let legs=rows.iter().map(|(id,to,n,k,r)|PaymentLeg{id,from:&s.account,to,amount:*n,kind:k,reference:r}).collect::<Vec<_>>();
            sellers(&mut self.ledger,&markets,&bundle(s),&legs,s.day*DAY)
        })();
        if post.is_err(){
            for t in frozen{self.ledger.release(&hold(t),handling)?;}
            for t in duties{self.ledger.cancel_import_duty(&customs(t),&s.account)?;}
            for (t,_) in tickets{self.transport.finish(t);}
            return Ok(());
        }
        self.org_registry.allocation.observe_routes(&s.owner,KEY,s.day,b.gross());
        self.org_registry.allocation.paid_route(&s.owner,KEY,s.day,rows.iter().map(|r|r.2).sum());
        let book=&mut self.freight.materials;
        book.bids.remove(&s.owner);book.permits.remove(&s.owner);
        for (q,(t,d)) in b.lines.into_iter().zip(tickets){
            let c=q.feed.origin();
            self.macro_economy.close_special_cargo(c,d,s.day,LOAD,q.feed.kg(),local.get_mut(c).unwrap(),q.feed.price(q.rate));
            book.shipments.insert(t,Shipment{site:s.clone(),line:q,rate:b.rate,permit:permit.clone(),arrival:None,inspection:None});
        }
        Ok(())
    }
}

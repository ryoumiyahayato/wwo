use super::*;

impl Bid{
    pub(super) fn clear(&self,t:u64,l:&Ledger)->bool{
        let b=self.batch(t);
        !l.disputed(&self.shift) && !l.disputed(&format!("transport:fare:{t}"))
            && ["crude_petroleum","coal","machinery","still","assay","load","sale"].iter()
                .all(|k|!l.disputed(&format!("{b}:{k}")))
    }
}

impl Fuel{
    pub(in crate::formal_bootstrap) fn proofs(&self)->impl Iterator<Item=u64>+'_{
        self.bids.values().chain(self.studies.values()).chain(self.lots.values().map(|l|&l.bid)).map(|q|q.run)
    }
    pub(in crate::formal_bootstrap) fn retain(&self,engines:&BTreeMap<String,Engine>,live:&mut crate::formal_ledger::Retention){
        self.equipment.retain(engines,live);
        for q in self.bids.values().chain(self.studies.values()){live.ids.insert(q.shift.clone());}
        for (&t,l) in &self.lots{
            let q=&l.bid;
            live.ids.insert(q.shift.clone());
            live.ids.extend(q.bills(t,"","","").into_iter().map(|r|r.0));
            live.ids.insert(format!("transport:refund:{t}"));
            live.ids.insert(format!("oil-unload:{t}:wage"));
            live.ids.extend(l.draws.iter().map(|r|r.2.clone()));
        }
    }
}
impl InitialWorld{
    pub(in crate::formal_bootstrap) fn settle_fuel_arrivals(&mut self)->io::Result<()>{
        let now=self.clock.snapshot().total_minutes;
        let moving=self.freight.trains.fuel.moving().collect::<Vec<_>>();
        for t in moving{
            let b=&self.freight.trains;
            let q=&b.fuel.lots[&t].bid;
            let (at,refund)=if let Some(z)=self.transport.completed(t){
                if z!=q.to{return Err(invalid("油罐车到站与原票不同"))}
                (z.to_owned(),0)
            }else if let Some(z)=self.transport.held(t){
                let at=z.to_owned();
                let unused=self.transport.unused_fare(t).ok_or_else(||invalid("油罐车未行运费缺失"))?;
                if at==q.to || !(0..=q.fare).contains(&unused){return Err(invalid("油罐车停运地点或运费有误"))}
                let firm=b.engines[&q.customer].firm.clone();
                let handling=q.handling;
                self.refund_passage(&firm,unused,t)?;
                self.ledger.release(&format!("oil-unload:{t}"),handling)?;
                (at,unused)
            }else{continue};
            self.transport.finish(t);
            self.freight.trains.fuel.lots.get_mut(&t).unwrap().arrived=Some((at,now,refund));
        }
        Ok(())
    }
    pub(super) fn unload_distillate(&mut self,day:i64,local:&mut BTreeMap<String,LocalInputs>)->io::Result<()>{
        let pending=self.freight.trains.fuel.lots.iter().filter_map(|(&t,l)|{
            let (z,at,refund)=l.arrived.as_ref()?;
            (*at<=day*DAY && z==&l.bid.to && *refund==0 && l.unloaded.is_none()).then_some(t)
        }).collect::<Vec<_>>();
        for t in pending{
            let b=&self.freight.trains;
            let q=&b.fuel.lots[&t].bid;
            let e=&b.engines[&q.customer];
            let net=self.transport.network();
            let Some(d)=self.administrative_opening.station_district(net,&q.to) else{continue};
            let Some(input)=local.get_mut(&e.center) else{continue};
            if net.routing_node(&e.home)!=Some(q.to.as_str()) || self.market_unit_at(&e.home)!=Some(US)
                || self.administration().get(d).is_none_or(|r|r.contested)
                || !q.clear(t,&self.ledger) || b.fuel.stored(&q.customer)>STORE-OUTPUT
                || !self.macro_economy.distillate_room(&e.center,day,d,LOAD,input){continue}
            let worker=self.ledger.opening_class_account(&e.center,0)?;
            if self.ledger.room_for_receipt(&worker).unwrap_or(0)<q.handling{continue}
            let hold=format!("oil-unload:{t}");
            let wage=format!("{hold}:wage");
            self.ledger.batch_payment(&hold,&[PaymentLeg{id:&wage,from:&e.account,to:&worker,kind:"wage",
                amount:q.handling,reference:&q.to}],day*DAY,&BTreeMap::from([(hold.as_str(),q.handling)]))?;
            self.macro_economy.close_distillate_work(&e.center,day,d,LOAD,input);
            self.org_registry.allocation.paid_route(&q.customer,&q.key,day,q.handling);
            let paid=q.handling;
            self.freight.trains.fuel.lots.get_mut(&t).unwrap().unloaded=Some((day,paid));
        }
        Ok(())
    }
}

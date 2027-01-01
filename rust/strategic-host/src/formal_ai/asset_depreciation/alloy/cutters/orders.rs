use super::*;
impl Pack {
    fn spent(&self,after:i64)->i64{
        let mut v=if self.day>after {self.cost().unwrap_or(MAX_AMOUNT)} else{0};
        for w in self.load.iter().chain(self.unload.iter()).filter(|w|w.day>after){
            v=v.saturating_add(w.fee).saturating_add(w.hours.saturating_mul(w.rate));
        }
        for r in self.runs.iter().filter(|r|r.day>after){v=v.saturating_add(r.fare);}
        if let Some(j)=self.job.as_ref().filter(|j|j.day>after){
            v=v.saturating_add(j.power).saturating_add(j.rate.saturating_mul(self.hours()));
        }
        v
    }
}
impl InitialWorld {
    fn cut_cash(&self,f:&str)->i64{
        self.ledger.default_account(f).map_or(0,|b|(b.available-self.ledger.dividend_guard(b.account_id,f)).max(0))
    }
    pub(super) fn cut_customer(&self,l:&Pack)->bool{
        let Some(p)=self.funded_site_base(&l.buyer) else{return false};
        self.maintenance_principal(p)==Some((p.organization(),p.firm()))
            && !self.org_registry.allocation.stopped(&p.organization(),"upkeep")
            && self.credit_center(p).ok().as_ref()==Some(&l.center)
            && self.jurisdiction_controller(p.district_id)==Some(l.gov.as_str())
            && self.supply_controller(p.district_id)==Some(l.gov.as_str())
            && self.administration().get(p.district_id).is_some_and(|a|!a.contested)
    }
    pub(super) fn cut_room(&self,l:&Pack,day:i64)->i64{
        let Some(b)=self.funded_site_base(&l.buyer) else{return 0};
        if !self.cut_customer(l){return 0;}
        let cash=self.cut_cash(&l.buyer);
        if let Some(o)=self.technology_v2.alloy.cutters.signed.get(&l.buyer){
            if o.owner!=b.organization() || o.peer!=l.maker || o.hard!=l.hard || !(1..=TERM).contains(&(day-o.day)){return 0;}
            // The new pack's quote already includes its preparation invoice.
            let spent=if l.day==day{0}else{l.spent(o.day)};
            return cash.min(o.cap.saturating_sub(spent)).max(0);
        }
        if self.player_directs(&b.organization()){0}else{cash/10}
    }

    pub(super) fn cut_pair(&self,m:&IndustrialPlant,b:&IndustrialPlant,day:i64)->bool{
        let Some(g)=self.jurisdiction_controller(b.district_id) else{return false};
        m.recipe=="machine_works" && matches!(b.recipe.as_str(),"arms_factory"|"railway_works")
            && m.polity==b.polity && self.jurisdiction_controller(m.district_id)==Some(g)
            && self.supply_controller(m.district_id)==Some(g)
            && self.administration().get(m.district_id).is_some_and(|a|!a.contested)
            && self.maintenance_principal(m)==Some((m.organization(),m.firm()))
            && self.maintenance_principal(b)==Some((b.organization(),b.firm()))
            && !self.org_registry.allocation.stopped(&m.organization(),"production")
            && !self.org_registry.allocation.stopped(&b.organization(),"upkeep")
            && self.enterprises.lines.get(&m.firm()).and_then(|x|x.state.operating_id()).is_some_and(|id|METHODS.contains(&id))
            && ["machine_tools","abrasive_wheels"].iter().all(|t|self.technology_known_by(&m.organization(),t,day-1))
            && self.technology_v2.alloy.delivered.get(&b.firm()).is_some_and(|v|
                i64::from(v.day)<day && !self.cut_before(v) && self.clear_part(v))
    }

    pub(in super::super) fn cutter_choices(&self,owner:&str,rows:&mut Vec<(String,String)>){
        let Some(f)=self.organization(owner).and_then(|p|p.firm.as_deref()) else{return};
        let Some(p)=self.funded_site_base(f) else{return};
        if p.organization()!=owner || !self.player_directs(owner){return;}
        let day=self.clock.current_day();
        if self.clock.current_date().year<1927{return;}
        let c=&self.technology_v2.alloy.cutters;
        let money=self.organization_currency(owner);
        for l in c.stock.values().chain(c.closed.values().filter(|l|l.job.as_ref().is_some_and(|j|day-j.day<=TERM)))
            .filter(|l|l.buyer==f || l.maker==f){
            let kind=if l.hard{"硬质"}else{"普通"};
            let state=if let Some(j)=&l.job{format!("第{}日返修含铜件，实耗{}工时，恢复{}基点",j.day,l.hours(),j.before.min(REPAIR_BP))}
                else if let Some(w)=&l.unload{format!("第{}日到厂，等候磨损返修",w.day+w.days)}
                else if let Some(r)=l.runs.last(){format!("运单{} · {}",r.ticket,r.landed.as_ref().map_or("在运",|a|&a.0))}
                else if l.load.is_some(){"已发短驳".into()}else{"已制待发".into()};
            rows.push((String::new(),format!("第{}日 · {kind}刀片3.5公斤 · {state} · 累计付款{}（含可退运费）",l.day,money.amount(l.spent(0)))));
        }
        if let Some(o)=c.signed.get(f){
            rows.push((format!("cut:off:{}",o.day),format!("撤回刀片委托 · 第{}日到期，已付货保留",o.day+TERM)));
            return;
        }
        if let Some(l)=c.stock.get(f){
            let cap=self.cut_cash(f)/10;
            if cap>0 && self.cut_customer(l){
                rows.push((format!("cut:{}:{day}:{cap}:{}",u8::from(l.hard),l.maker),
                    format!("续办现存刀片运送及返修 · {}工时与10毫单位电 · 28日新增支出限{}",l.hours(),money.amount(cap))));
            }
            return;
        }
        let selling=p.recipe=="machine_works";
        for line in self.enterprises.lines.values(){
            let (m,b)=if selling{(p,&line.plant)}else{(&line.plant,p)};
            if c.stock.contains_key(&b.firm()) || !self.cut_pair(m,b,day+1){continue;}
            for hard in [false,true]{
                if hard && !self.technology_known_by(&m.organization(),TECH,day){continue;}
                let (peer,cap,terms)=if selling{(b,MAX_AMOUNT,"买方承担成本，另收一工时加工费".into())}
                    else{let n=self.cut_cash(f)/10;(m,n,format!("含工料运费总限{}",money.amount(n)))};
                if cap<=0{continue;}
                let detail=if hard{"硬质组制刀3工时用电12，返修5工时"}else{"普通组制刀2工时用电6，返修8工时含换刀3次"};
                rows.push((format!("cut:{}:{day}:{cap}:{}",u8::from(hard),peer.firm()),
                    format!("{} · 刀片3.5公斤一组 · {detail}另用电10（毫单位） · 28日 · {terms}",peer.name)));
            }
        }
    }

    pub(in super::super) fn sign_cutters(&mut self,owner:&str,key:&str)->io::Result<()>{
        let f=self.organization(owner).unwrap().firm.clone().unwrap();
        let book=&mut self.technology_v2.alloy.cutters;
        if key.starts_with("off:"){book.signed.remove(&f);return Ok(());}
        let mut v=key.splitn(4,':');
        let hard=v.next()==Some("1");
        let day=v.next().unwrap().parse().unwrap();
        let cap=v.next().unwrap().parse().unwrap();
        let peer=v.next().unwrap().into();
        book.signed.insert(f,Order{owner:owner.into(),peer,day,cap,hard});
        Ok(())
    }
}

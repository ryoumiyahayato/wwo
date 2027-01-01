use super::*;

impl InitialWorld{
    fn exchange_offer(&self,a:&Field,b:&Field,day:i64)->Option<Manifest>{
        let km=self.international_route(a,b,day)?;
        let sites=[a.site.clone(),b.site.clone()];
        let rates=[self.post_rate(&sites[0],day)?,self.post_rate(&sites[1],day)?];
        let common=sites.iter().all(|s|self.technology_known_by(&s.owner,AGREEMENT,day));
        let flight=day+if common{1}else{2};
        let bag=|i:usize|{
            let from=sites[i].center.strip_prefix("market:center:")?;
            let to=sites[1-i].center.strip_prefix("market:center:")?;
            self.foreign_copy(from,to,day,if common{(rates[0]+rates[1]+1)/2}else{rates[i]},None)
        };
        let mut bags=[bag(0)?,bag(1)?];
        let control=self.controlled_offer(a,b,day,flight,&mut bags[0]);
        let m=Manifest{sites,rates,common,opened:day,km,bags,signed:[None,None],control};
        (m.active(flight) && m.sites.iter().all(|s|s.flyable(flight))).then_some(m)
    }
    fn post_limit(&self,s:&Location,signer:Option<&str>)->Option<i64>{
        let g=&s.owner;
        if self.player_directs(g)!=signer.is_some() || signer.is_some_and(|p|p!=self.player)
            || !self.public_works_authorized(g,signer) || !self.diplomatic_mandate(g)
            || self.military_pay_overdue(g){return None;}
        let account=self.ledger.default_account(g)?;
        if account.account_id!=format!("account:treasury:{g}"){return None;}
        let cash=self.discretionary_cash(g).saturating_sub(i64::try_from(self.wages.unpaid_for(account.account_id)).ok()?)
            .min(account.available);
        if signer.is_some(){Some(cash)}else if self.fiscal_standing(g)?.under_pressure{None}else{Some(cash/TERM)}
    }
    pub(super) fn exchange_quote(&self,m:&Manifest,day:i64,live:bool)->Option<Exchange>{
        let a=&self.technology_v2.air;
        let [s,r]=&m.sites;
        let (f,g)=(a.fields.get(&s.works)?,a.fields.get(&r.works)?);
        if f.site!=*s || g.site!=*r || !m.active(day) || self.international_route(f,g,day-1)?!=m.km{return None;}
        let origins=[s.center.strip_prefix("market:center:")?,r.center.strip_prefix("market:center:")?];
        for i in 0..2{
            let b=&m.bags[i];
            let mut current=self.foreign_copy(origins[i],origins[1-i],day,b.fee,None)?;
            if i==0 && m.control.is_some() && !live{
                let (Job::Run(1,_),run)=self.civil_candidate(f,day)? else{return None};
                self.after_domestic_run(&mut current,&run.bags)?;
            }
            if current!=*b{return None;}
        }
        let row=self.macro_economy.local.get(&s.center)?;
        let mut costs=Vec::new();
        let duty=if m.control.is_some(){Some(self.tower_invoice(m,day,live)?)}else{None};
        for (good,n) in m.departure_lots(self){
            if self.org_registry.allocation.stopped(&s.owner,good) || good=="machinery"{return None;}
            let cost=if good=="electricity_service" && !live{
                self.macro_economy.factory_service_budget_quote(&s.center,&[(good,n)])?
            }else{self.macro_economy.construction_input_quote(&row.unit,&s.center,good,n).ok()?};
            if !(1..=MAX_AMOUNT/16).contains(&cost){return None;}
            costs.push(cost);
        }
        let oil=if s.petrol{
            let qty=m.task().fuel();
            let (seller,n)=self.petrol_quote(&s.center,qty)?;
            if !(1..=MAX_AMOUNT/16).contains(&n){return None;}
            let reference=self.petrol_reference(&seller,qty)?;
            Some((seller,reference,n))
        }else{None};
        let wages=[self.post_rate(s,day)?,self.post_rate(r,day)?];
        Some(Exchange{terms:m.clone(),day,wages,costs,oil,movements:m.movements(day),duty})
    }
    pub(super) fn approved_post(&self,q:&Exchange)->bool{
        q.terms.sites.iter().enumerate().all(|(i,s)|{
            q.terms.signed[i].as_ref().is_some_and(|p|self.post_limit(s,p.signer.as_deref())
                .is_some_and(|cash|q.charge(i)<=p.cap.min(cash)))
        })
    }
    fn postal_signature(&self,m:&Manifest,i:usize,day:i64,signer:Option<String>)->Option<Signature>{
        let cash=self.post_limit(&m.sites[i],signer.as_deref())?;
        let q=self.exchange_quote(m,day+if m.common{1}else{2},false)?;
        let cost=q.charge(i);
        if cost>cash{return None;}
        Some(Signature{day,signer,cap:cash.min(cost.saturating_mul(2)).min(MAX_AMOUNT)})
    }
    pub(super) fn review_air_exchange(&mut self,day:i64){
        let a=&self.technology_v2.air;
        if a.fields.len()<2{return;}
        let mut busy=BTreeSet::new();
        let mut offers=Vec::new();
        for m in &a.foreign.offers{
            if !m.active(day+1){continue;}
            let mut m=m.clone();
            for i in 0..2{
                if m.signed[i].is_none(){m.signed[i]=self.postal_signature(&m,i,day,None);}
            }
            busy.extend(m.sites.iter().map(|s|s.works.clone()));
            offers.push(m);
        }
        for a in a.fields.values().filter(|f|f.has_job(Job::Build(1,18))){
            if busy.contains(&a.site.works){continue;}
            for b in self.technology_v2.air.fields.values(){
                if busy.contains(&b.site.works){continue;}
                let Some(mut m)=self.exchange_offer(a,b,day) else{continue};
                for i in 0..2{m.signed[i]=self.postal_signature(&m,i,day,None);}
                if m.signed.iter().enumerate().any(|(i,p)|p.is_none() && !self.player_directs(&m.sites[i].owner)){continue;}
                busy.extend(m.sites.iter().map(|s|s.works.clone()));
                offers.push(m);
                break;
            }
        }
        self.technology_v2.air.foreign.offers=offers;
    }
    fn exchange_choice(&self,m:&Manifest,owner:&str)->Option<(String,String,Option<Signature>)>{
        let i=m.position(owner)?;
        let name=if m.common{"共同费率·次日直交"}else{"临签·核对一日再转"};
        let label=format!("{} ⇄ {} · {name} · {}公里 · 每向1袋，邮资{}和{}分",
            m.sites[0].center,m.sites[1].center,m.km,m.bags[0].fee,m.bags[1].fee)+&m.control_label();
        if let Some(o)=&m.signed[i]{
            return Some((format!("revoke:{}",m.key()),format!("撤回 {label} · 本局上限{}分",o.cap),None));
        }
        let day=self.clock.current_day();
        let Some(o)=self.postal_signature(m,i,day,Some(self.player.clone())) else{
            return Some((String::new(),format!("{label} · 待核工料、订阅和权限"),None));
        };
        Some((format!("accept:{}:{}",m.key(),o.cap),format!("签单 {label} · 本局工料上限{}分，仅一班",o.cap),Some(o)))
    }
    pub(in super::super) fn exchange_menu(&self,owner:&str)->Vec<(String,String)>{
        let b=&self.technology_v2.air.foreign;
        let mut rows=b.offers.iter().filter_map(|m|self.exchange_choice(m,owner)).map(|(k,l,_)|(k,l)).collect::<Vec<_>>();
        if let Some(q)=b.paid.iter().rev().find(|q|q.terms.position(owner).is_some()){
            let m=&q.terms;
            let [start,land,back]=q.movements.map(|t|format!("{:02}:{:02}",t%DAY/60,t%60));
            rows.push((String::new(),format!("第{}日 {start}起飞 {land}交邮 {back}返场 · {} ⇄ {} · 交2袋 · 本局支{}分 · 邮资{}和{}分",
                q.day-1,m.sites[0].center,m.sites[1].center,q.charge(m.position(owner).unwrap()),m.bags[0].fee,m.bags[1].fee)));
        }
        rows
    }
    pub(in super::super) fn sign_exchange(&mut self,owner:&str,key:&str)->io::Result<()>{
        if self.player_directs(owner) && !key.is_empty(){
            for (k,m) in self.technology_v2.air.foreign.offers.iter().enumerate(){
                let Some((cmd,_,p))=self.exchange_choice(m,owner) else{continue};
                if cmd!=key{continue;}
                let i=m.position(owner).unwrap();
                let b=&mut self.technology_v2.air.foreign;
                if p.is_none(){b.offers.remove(k);}else{b.offers[k].signed[i]=p;}
                return Ok(());
            }
        }
        Err(invalid("跨境邮班签令已变"))
    }
}

//! The master is traced from the second fitted part. Two distinct, paid
//! installations at the same railway works establish the profile. A change
//! of gear, customer or machine shop invalidates the setup, never its bills.
use super::*;
pub(super) const COPY:&str="copying_machine_tools";
const PLATE:(&str,i64)=("steel",1);

#[derive(Clone,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Trace{
    pub model:String, pub setup:i64, pub plate:i64, pub singles:i64,
    pub second:Option<(i64,i64,i64)>,
}
#[derive(Clone,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
struct Pair{a:Piece,b:Piece,model:String,day:i64,plate:i64}

#[derive(Default,Serialize,Deserialize)]
#[serde(default,deny_unknown_fields)]
pub(super) struct Copies{
    pending:BTreeMap<String,Piece>,
    studies:BTreeMap<String,Vec<Pair>>,
    ready:BTreeMap<String,Pair>,
    masters:BTreeMap<String,Piece>,
    originals:BTreeMap<String,Pair>,
    // Installed bearings retain the model they were cut for. An obsolete
    // part cannot be charged against a later generation of the same line.
    retired:BTreeMap<String,Piece>,
}
impl Copies{
    pub fn remember(&mut self,p:&Piece){
        // Changing the shop/customer pair takes the previous jig off the bed.
        let removed=self.masters.iter().filter(|(m,old)|(*m==&p.order.maker)!=(old.order.buyer==p.order.buyer))
            .map(|(m,_)|m.clone()).collect::<Vec<_>>();
        for k in removed{
            let old=self.masters.remove(&k).unwrap();
            self.retired.insert(old.id(),old);
        }
        if self.ready.get(&p.order.buyer).is_some_and(|q|q.b.order.maker!=p.order.maker){
            self.ready.remove(&p.order.buyer);
        }
        if p.plate()>0{
            self.originals.insert(p.id(),self.ready[&p.order.buyer].clone());
            if let Some(prior)=self.masters.insert(p.order.maker.clone(),p.clone()){
                self.retired.insert(prior.id(),prior);
            }
        }
    }
    pub fn empty(&self)->bool{self.pending.is_empty() && self.studies.is_empty() && self.ready.is_empty()
        && self.masters.is_empty() && self.retired.is_empty() && self.originals.is_empty()}
    pub fn known(&self,owner:&str,id:&str,day:i64)->bool{
        id==COPY && self.studies.get(owner).is_some_and(|v|v.len()==STUDIES && v[STUDIES-1].day<=day)
    }
    pub fn records(&self)->impl Iterator<Item=&Piece>{
        self.pending.values().chain(self.masters.values()).chain(self.retired.values())
            .chain(self.studies.values().flatten().chain(self.ready.values()).chain(self.originals.values()).flat_map(|p|[&p.a,&p.b]))
    }
}
impl Piece{
    pub(super) fn count(&self)->i64{if self.trace.is_some(){2}else{1}}
    pub(super) fn left(&self)->i64{self.count()-i64::from(self.fitted.is_some())
        -i64::from(self.trace.as_ref().is_some_and(|t|t.second.is_some()))}
    pub(super) fn plate(&self)->i64{self.trace.as_ref().map_or(0,|t|t.plate)}
    pub(super) fn hours(&self)->i64{if self.trace.is_some(){4+i64::from(self.plate()>0)}else{HOURS}}
    pub(super) fn inputs(&self)->Vec<(&'static str,i64)>{
        let mut lots=vec![(POWER.0,POWER.1*self.count())];
        if self.plate()>0{lots.push(PLATE);}
        lots
    }
    fn clear(&self,ledger:&Ledger)->bool{
        clear_order(ledger,&self.order) && !ledger.disputed(&self.output) && !ledger.disputed(&self.id())
            && self.bills("","","").iter().all(|(k,_,n,_,_)|
                !ledger.disputed(k) && ledger.payment(k).is_some_and(|r|r.amount==*n))
            && self.fitted.is_some_and(|(d,_,_)|!ledger.disputed(&format!("upkeep:{}:{d}:steel",self.order.buyer)))
    }
}
impl Pair{
    fn same(&self,o:&Order,model:&str)->bool{
        self.model==model && self.b.order.buyer==o.buyer && self.b.order.maker==o.maker
            && self.b.order.center==o.center
    }
    fn clear(&self,l:&Ledger)->bool{self.a.clear(l) && self.b.clear(l)}
    fn saving(&self)->i64{self.b.rate-self.plate}
}
impl InitialWorld{
    pub(super) fn profile_offer(&self,o:&Order,day:i64)->Option<(String,i64)>{
        let m=self.funded_site_base(&o.maker)?;
        let b=self.funded_site_base(&o.buyer)?;
        let g=&self.technology_v2.spares.grinding;
        let q=g.copies.ready.get(&o.buyer)?;
        let model=self.copy_model(o,day)?;
        if o.remaining()<2 || !q.same(o,&model) || !q.clear(&self.ledger) || q.day>=day
            || !self.technology_known_by(&m.organization(),COPY,day-1){return None;}
        let w=self.enterprises.industry_wear.get(&o.buyer)?;
        let installed=self.finance.private_credit.sites.get(&b.organization()).map_or(b.daily_capacity,|s|s.daily_capacity);
        let target=self.org_registry.allocation.target(&b.organization(),"upkeep");
        if w.service_due(installed,target)<2{return None;}
        let setup=g.copies.masters.get(&o.maker).filter(|p|
            p.order.buyer==o.buyer && p.trace.as_ref().is_some_and(|t|t.model==model)
            && p.bills("","","").iter().all(|(id,_,_,_,_)|!self.ledger.disputed(id)))
            .map_or(0,|p|p.day);
        Some((model,setup))
    }
    pub(super) fn copying_quote(&self,p:&Piece,day:i64)->Option<Piece>{
        let o=&p.order;
        let (model,setup)=self.profile_offer(o,day)?;
        let m=self.funded_site_base(&o.maker)?;
        let market=&self.macro_economy;
        let plate=if setup==0{market.construction_input_quote(&m.polity,&o.center,PLATE.0,PLATE.1).ok()?.max(0)}else{0};
        if setup==0 && plate<=0{return None;}
        let singles=p.cost()?.checked_mul(2)?;
        let mut pair=p.clone();
        pair.trace=Some(Trace{model,setup:if setup==0{day}else{setup},plate,singles,second:None});
        pair.power=market.construction_input_quote(&m.polity,&o.center,POWER.0,POWER.1*2).ok()?;
        pair.wheel=market.factory_service_budget_quote(&o.center,&[("machinery",2)])?;
        if pair.power<=0 || pair.wheel<=0 || pair.cost()?>=singles{return None;}
        Some(pair)
    }
    pub(super) fn copy_details(&self,f:&str,rows:&mut Vec<(String,String)>){
        let c=&self.technology_v2.spares.grinding.copies;
        for q in c.ready.values().filter(|q|q.b.order.buyer==f || q.b.order.maker==f){
            let Some(p)=self.funded_site_base(f) else{continue};
            let money=self.organization_currency(&p.organization());
            let sum=q.a.cost().unwrap()+q.b.cost().unwrap();
            rows.push((String::new(),format!("{} · 第{}、{}日实装 · 两次原工料{} · 制样用1公斤钢及1工时，按后次工价估算净省{}",
                q.model,q.a.fitted.unwrap().0,q.day,money.amount(sum),money.amount(q.saving()))));
        }
    }
    pub(in crate::formal_bootstrap) fn retire_profile_stock(&mut self,day:i64){
        let g=&self.technology_v2.spares.grinding;
        let changed=g.stock.iter().filter_map(|(f,p)|{
            let t=p.trace.as_ref()?;
            (p.left()>0 && self.copy_model(&p.order,day).is_some_and(|s|s!=t.model)).then_some(f.clone())
        }).collect::<Vec<_>>();
        let g=&mut self.technology_v2.spares.grinding;
        for f in changed{
            let p=g.stock.remove(&f).unwrap();
            g.copies.retired.insert(p.id(),p);
        }
    }
    pub(super) fn validate_copying(&self)->io::Result<()>{
        let g=&self.technology_v2.spares.grinding;
        let c=&g.copies;
        let valid=|q:&Pair|q.a.order.buyer==q.b.order.buyer && q.a.order.maker==q.b.order.maker
            && q.a.order.center==q.b.order.center && q.a.order.key()!=q.b.order.key()
            && q.a.fitted.is_some_and(|v|v.0<q.b.day) && q.b.fitted.is_some_and(|v|v.0==q.day)
            && q.plate>0 && q.plate<=MAX_AMOUNT && self.prototype_model(&q.a).as_ref()==Some(&q.model)
            && self.prototype_model(&q.b).as_ref()==Some(&q.model);
        for (owner,v) in &c.studies{
            let mut seen=BTreeSet::new();
            if v.is_empty() || v.len()>STUDIES || v.windows(2).any(|w|w[1].day-w[0].day<INTERVAL)
                || v.iter().any(|q|!valid(q) || !seen.insert(q.a.order.key()) || !seen.insert(q.b.order.key())
                    || self.funded_site_base(&q.b.order.maker).is_none_or(|p|p.organization()!=*owner)
                    || self.research_committed_from(owner,COPY).is_some_and(|d|d<q.day)){
                return Err(invalid("仿形实装比较单据不符"));
            }
        }
        if c.pending.iter().any(|(f,p)|*f!=p.order.buyer || self.prototype_model(p).is_none())
            || c.ready.iter().any(|(f,q)|*f!=q.b.order.buyer || !valid(q))
            || c.retired.iter().any(|(id,p)|*id!=p.id() || p.trace.is_none())
            || c.masters.iter().any(|(f,p)|*f!=p.order.maker || p.plate()<=0){
            return Err(invalid("仿形样板或机型不符"));
        }
        for p in c.records().chain(g.stock.values()).chain(g.rail.records()){
            let Some(t)=&p.trace else{continue};
            let o=&p.order;
            let m=self.funded_site_base(&o.maker).unwrap();
            if !self.technology_known_by(&m.organization(),COPY,p.day-1)
                || t.plate<0 || (t.plate>0)!=(t.setup==p.day) || t.setup<1 || t.setup>p.day
                || t.plate>0 && c.originals.get(&p.id()).is_none_or(|q|!valid(q) || !q.same(o,&t.model) || q.day>=p.day)
                || p.fitted.is_some_and(|(d,_,_)|self.copy_model(o,d).as_ref()!=Some(&t.model))
                || self.copy_model(o,p.day).as_ref()!=Some(&t.model)
                || o.remaining()<2 || t.singles<=p.cost().unwrap() || t.singles>2*MAX_AMOUNT
                || t.setup!=p.day && !c.masters.values().chain(c.retired.values()).any(|s|s.day==t.setup
                    && s.order.buyer==o.buyer && s.order.maker==o.maker && s.plate()>0
                    && s.trace.as_ref().is_some_and(|u|u.model==t.model)){
                return Err(invalid("仿形复用缺原机床样板或实价"));
            }
            if let Some((day,n,amount))=t.second{
                let id=format!("upkeep:{}:{day}:steel",o.buyer);
                let b=self.funded_site_base(&o.buyer).unwrap();
                let market=Ledger::market_account_id(&self.macro_economy.markets()[&b.polity].id);
                if p.fitted.is_none_or(|v|v.0>day || v.0==day && (n<2 || v!=(day,n,amount)))
                    || day>self.clock.current_day() || n<1 || amount<=0
                    || self.copy_model(o,day).as_ref()!=Some(&t.model)
                    || self.ledger.payment_minute(&id)!=Some(day*MINUTES_PER_DAY)
                    || !self.ledger.has_payment(&id,&b.account(),&market,amount,"goods","steel"){
                    return Err(invalid("仿形第二件装用不符"));
                }
            }
        }
        Ok(())
    }
    pub(super) fn copy_model(&self,o:&Order,day:i64)->Option<String>{
        let line=self.enterprises.lines.get(&o.buyer)?;
        let method=line.method_on(day)?;
        if method.recipe!="railway_works"{return None;}
        let epoch=|l:&crate::formal_enterprise::Line|l.state.contracts()
            .filter(|j|j.started_minute/MINUTES_PER_DAY<day).count();
        Some(format!("{}:{}:{}",method.id,epoch(line),epoch(self.enterprises.lines.get(&o.maker)?)))
    }
    fn prototype_model(&self,p:&Piece)->Option<String>{
        let day=p.fitted?.0;
        if p.trace.is_some() || crate::calendar::date_at_day(p.day-1).0<1948{return None;}
        let model=self.copy_model(&p.order,day)?;
        (self.copy_model(&p.order,p.day)?==model).then_some(model)
    }
    pub(super) fn compare_profiles(&mut self,day:i64){
        if crate::calendar::date_at_day(day-1).0<1948{return;}
        let firms=self.technology_v2.spares.grinding.stock.iter().filter(|(_,p)|
            p.trace.is_none() && p.fitted.is_some_and(|v|v.0==day)).map(|(f,_)|f.clone()).collect::<Vec<_>>();
        for f in firms{
            let g=&self.technology_v2.spares.grinding;
            let p=&g.stock[&f];
            let Some(model)=self.prototype_model(p) else{continue};
            if !p.clear(&self.ledger){continue;}
            let Some(m)=self.funded_site_base(&p.order.maker) else{continue};
            let owner=m.organization();
            let prior=g.copies.pending.get(&f).filter(|a|a.order.maker==p.order.maker
                && a.order.center==p.order.center && a.order.key()!=p.order.key()
                && a.fitted.is_some_and(|v|v.0<p.day) && a.clear(&self.ledger)
                && self.prototype_model(a).as_ref()==Some(&model));
            let quote=self.macro_economy.construction_input_quote(&m.polity,&p.order.center,PLATE.0,PLATE.1).ok();
            let pair=prior.zip(quote).filter(|(_,n)|*n>0).map(|(a,plate)|Pair{a:a.clone(),b:p.clone(),model,day,plate});
            let learn=self.research_committed_from(&owner,COPY).is_none() && !self.technology_known_by(&owner,COPY,day-1);
            let g=&mut self.technology_v2.spares.grinding;
            let c=&mut g.copies;
            if let Some(pair)=pair{
                c.pending.remove(&f);
                if learn{
                    let rows=c.studies.entry(owner).or_default();
                    if rows.len()<STUDIES && rows.last().is_none_or(|x|day-x.day>=INTERVAL){rows.push(pair.clone());}
                }
                c.ready.insert(f,pair);
            }else{c.pending.insert(f.clone(),g.stock[&f].clone());}
        }
    }
    pub(in crate::formal_bootstrap) fn copying_record(&self,owner:&str,day:i64)->bool{
        self.technology_v2.spares.grinding.copies.studies.get(owner).and_then(|v|v.first()).is_some_and(|q|q.day<=day)
    }
    pub(in crate::formal_bootstrap) fn copying_site(&self,owner:&str)->bool{
        let c=&self.technology_v2.spares.grinding.copies;
        c.studies.get(owner).into_iter().flatten().any(|q|{
            let o=&q.b.order;
            q.saving()>0 && q.clear(&self.ledger) && self.copy_model(o,self.clock.current_day()).as_ref()==Some(&q.model)
                && self.funded_site_base(&o.maker).zip(self.funded_site_base(&o.buyer)).is_some_and(|(m,b)|
                    m.organization()==owner && self.spare_pair(b,m,&o.center))
        })
    }
    pub(in crate::formal_bootstrap) fn copying_evidence(&self,owner:&str)
        ->Option<(&'static str,usize,u32,(&'static str,&'static str))>{
        let v=self.technology_v2.spares.grinding.copies.studies.get(owner)?;
        Some((COPY,v.len(),v.last()?.day as u32,("同型轴承两次实装及制样比价","组")))
    }
    pub(in crate::formal_bootstrap) fn pending_copying(&self,owner:&str,id:&str,day:i64)->bool{
        id==COPY && self.copying_evidence(owner).is_some_and(|(_,n,d,_)|n==STUDIES-1 && day-i64::from(d)<=TERM*2+INTERVAL)
    }
}

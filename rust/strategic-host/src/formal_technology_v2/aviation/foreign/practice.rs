//! Learn from settled reciprocal deliveries, never from offers. The original
//! exchange register retains the manifests, both signatures and all payment legs.
use super::*;
use super::control::ATC;

const PERIODS:usize=6;
#[derive(Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Observation{
    day:i64,
    batch:String,
    // Domestic two-plane watches, not international controlled clearances.
    towers:Option<[i64;2]>,
}

impl Book {
    fn samples(&self,owner:&str,id:&str)->&[Observation]{
        self.practice.get(owner).and_then(|v|v.get(id)).map_or(&[],Vec::as_slice)
    }
    fn original(&self,o:&Observation)->Option<&Exchange>{
        self.paid[self.paid.partition_point(|q|q.day<o.day)..].iter()
            .take_while(|q|q.day==o.day).find(|q|q.batch()==o.batch)
    }
}

impl InitialWorld{
    fn exchange_gap(&self,id:&str)->i64{
        i64::from(self.technologies()[id].research_days.div_ceil((PERIODS-1) as u16))
    }

    fn exchange_watch(&self,q:&Exchange,after:i64,live:bool)->Option<[i64;2]>{
        let air=&self.technology_v2.air;
        let [a,b]=&q.terms.sites;
        let first=air.fields.get(&a.works)?;
        let second=air.fields.get(&b.works)?;
        self.alternate_field(first,second,q.terms.opened,live)?;
        let watch=|f:&Field|{
            f.log.iter().rev().take_while(|v|v.day>after && v.day>q.day-TERM)
                .find(|v|v.day<=q.terms.opened && matches!(v.task,Civil(Job::Run(2,_)))).map(|v|v.day)
        };
        Some([watch(first)?,watch(second)?])
    }

    fn exchange_uncontested(&self,q:&Exchange,towers:Option<[i64;2]>)->bool {
        if q.receipts().iter().any(|r|self.ledger.disputed(r)){return false;}
        let Some(days)=towers else{return true};
        q.terms.sites.iter().zip(days).all(|(s,day)|{
            let Some(f)=self.technology_v2.air.fields.get(&s.works) else{return false};
            let Ok(i)=f.log.binary_search_by_key(&day,|v|v.day) else{return false};
            let v=&f.log[i];
            let b=s.batch(day);
            let paid=|suffix:&str|!self.ledger.disputed(&format!("{b}:{suffix}"));
            paid("pay") && paid("ground") && (v.oil.is_none() || paid("oil"))
                && (0..v.costs.len()).all(|i|paid(&i.to_string()))
                && v.civil.as_ref().is_some_and(|c|c.bags.iter().enumerate().all(|(i,a)|
                    paid(&format!("post:{i}")) && paid(&format!("copy:{i}")) && !self.ledger.disputed(&a.print_receipt())))
        })
    }

    fn exchange_period(&self,owner:&str,id:&str,q:&Exchange,last:i64,live:bool)->Option<Observation>{
        let m=&q.terms;
        let row=&self.technologies()[id];
        if m.position(owner).is_none() || q.day<=last || last>0 && q.day-last<self.exchange_gap(id)
            || crate::calendar::date_at_day(m.opened).0<i64::from(row.available_from)
            || !self.retained_prerequisites(owner,row,m.opened)
            || id==AGREEMENT && m.common || id==ATC && m.control.is_some(){return None;}
        let towers=if id==ATC{Some(self.exchange_watch(q,last,live)?)}else{None};
        if live && (!self.exchange_uncontested(q,towers) || m.sites.iter().any(|s|self.jurisdiction_controller(s.d)!=Some(&s.owner))){return None;}
        Some(Observation{day:q.day,batch:q.batch(),towers})
    }

    pub(super) fn observe_air_post(&mut self,q:&Exchange){
        for s in &q.terms.sites{
            let owner=&s.owner;
            let book=&self.technology_v2.air.foreign;
            if book.practice.get(owner).is_some_and(|r|r.values().any(|v|v.last().is_some_and(|o|o.day==q.day))){continue;}
            let found=[AGREEMENT,ATC].into_iter().find_map(|id|{
                let v=book.samples(owner,id);
                if v.len()>=PERIODS || self.technology_known_by(owner,id,q.day)
                    || self.research_committed_from(owner,id).is_some(){return None;}
                let o=self.exchange_period(owner,id,q,v.last().map_or(0,|o|o.day),true)?;
                v.iter().all(|r|book.original(r).is_some_and(|q|self.exchange_uncontested(q,r.towers))).then_some((id,o))
            });
            if let Some((id,o))=found{
                self.technology_v2.air.foreign.practice.entry(owner.clone()).or_default().entry(id.into()).or_default().push(o);
            }
        }
    }

    pub(in crate::formal_bootstrap) fn postal_practice_mastered(&self,owner:&str,id:&str,day:i64)->bool{
        if !matches!(id,AGREEMENT|ATC){return false;}
        let v=self.technology_v2.air.foreign.samples(owner,id);
        v.len()==PERIODS && v[PERIODS-1].day<=day
    }

    pub(in crate::formal_bootstrap) fn pending_postal_practice(&self,owner:&str,id:&str,day:i64)->bool{
        if !matches!(id,AGREEMENT|ATC){return false;}
        let book=&self.technology_v2.air.foreign;
        let v=book.samples(owner,id);
        v.len()==PERIODS-1 && (0..=self.exchange_gap(id)+7).contains(&(day-v[PERIODS-2].day))
            && v.iter().all(|o|book.original(o).is_some_and(|q|self.exchange_uncontested(q,o.towers)))
    }

    pub(in crate::formal_bootstrap) fn postal_practice_evidence(&self,owner:&str)
        ->Vec<(&'static str,usize,u32,(&'static str,&'static str))>{
        [AGREEMENT,ATC].into_iter().filter_map(|id|{
            let v=self.technology_v2.air.foreign.samples(owner,id);
            Some((id,v.len(),v.last()?.day as u32,(if id==AGREEMENT{"两局实付分价交邮"}else{"两地双机塔班与跨境交邮"},"期")))
        }).collect()
    }

    // Called only after validating every domestic watch and foreign manifest.
    pub(super) fn validate_postal_practice(&self)->io::Result<()>{
        let book=&self.technology_v2.air.foreign;
        let bad=||invalid("航邮实践与原两局交邮批次、塔台班次或学习时序不符");
        for (owner,rows) in &book.practice{
            if rows.is_empty(){return Err(bad());}
            let mut dates=BTreeSet::new();
            for (id,v) in rows{
                if !matches!(id.as_str(),AGREEMENT|ATC) || v.is_empty() || v.len()>PERIODS{return Err(bad());}
                let paid=self.research_committed_from(owner,id);
                let mut last=0;
                for o in v{
                    let q=book.original(o).ok_or_else(bad)?;
                    if !dates.insert(o.day) || paid.is_some_and(|d|v.len()==PERIODS || o.day>d)
                        || self.exchange_period(owner,id,q,last,false).is_none_or(|r|r.towers!=o.towers){return Err(bad());}
                    last=o.day;
                }
            }
        }
        Ok(())
    }
}

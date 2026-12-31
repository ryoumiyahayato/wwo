//! Customer-operated lorry practice. A loading invoice is not a landing.
//! The buyer must operate a vehicle supplied by a separate qualified works.
use super::*;
const COUNT:usize=5;

#[derive(Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
struct Landed { run:Run, day:u32, milli:i64 }

#[derive(Default,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Lessons {
    waiting:BTreeMap<String,Run>,
    landed:BTreeMap<String,Vec<Landed>>,
}

impl Lessons {
    pub(super) fn empty(&self)->bool {self.waiting.is_empty() && self.landed.is_empty()}
    pub(super) fn tickets(&self)->impl Iterator<Item=&Run> {
        self.waiting.values().chain(self.landed.values().flatten().map(|n|&n.run))
    }
}

impl InitialWorld {
    fn lorry_gap(&self)->i64 {
        i64::from(self.technologies()[SUBJECT].research_days.div_ceil((COUNT-1) as u16))
    }

    fn clear_lorry(&self,r:&Run)->bool {
        let key=r.batch();
        !self.ledger.disputed(&r.buyer_shift) && !self.ledger.disputed(&format!("{key}:driver"))
            && !self.ledger.disputed(&format!("{key}:oil"))
            && r.build.as_ref().is_none_or(|b|!self.ledger.disputed(&b.receipt)
                && !self.ledger.disputed(&format!("{key}:order")) && !self.ledger.disputed(&format!("{key}:set")))
    }

    // A buying plant has a reason to study the missing prerequisites.
    // Its own hauls teach operation. They do not license a paid works trial.
    pub(in crate::formal_bootstrap) fn lorry_in_use(&self,owner:&str)->bool {
        let Some(f)=self.organization(owner).and_then(|o|o.firm.as_deref()) else {return false};
        let Some(v)=self.activity.trucks.fleet.get(f) else {return false};
        let r=v.latest.as_ref().unwrap_or(&v.purchase);
        v.purchase.works().is_some_and(|m|m!=f) && self.clear_lorry(&v.purchase) && self.clear_lorry(r)
            && (0..=TERM).contains(&(self.clock.current_day()-i64::from(r.day)))
            && self.funded_site_base(f).is_some_and(|p|self.truck_site(p) && p.organization()==owner)
    }

    pub(super) fn mark_lorry(&mut self,r:&Run) {
        let Some(b)=self.funded_site_base(&r.buyer) else {return};
        let owner=b.organization();
        let day=i64::from(r.day);
        let book=&self.activity.trucks;
        let purchase=book.fleet.get(&r.buyer).map_or(r,|v|&v.purchase);
        if purchase.works().is_none_or(|f|f==r.buyer) || book.lessons.waiting.contains_key(&owner)
            || book.lessons.landed.get(&owner).is_some_and(|v|v.len()>=COUNT
                || v.last().is_some_and(|n|day-i64::from(n.day)<self.lorry_gap()))
            || self.research_committed_from(&owner,SUBJECT).is_some() || self.technology_known_by(&owner,SUBJECT,day-1)
            || !self.retained_prerequisites(&owner,&self.technologies()[SUBJECT],day-1)
            || !self.clear_lorry(purchase) || !self.clear_lorry(r) {return;}
        self.macro_economy.local.get_mut(&r.center).unwrap().short_legs
            .mark_truck_lot(r.batch(),day+1,r.good.clone(),r.milli);
        self.activity.trucks.lessons.waiting.insert(owner,r.clone());
    }

    pub(super) fn learn_from_landings(&mut self,day:i64) {
        if self.activity.trucks.lessons.waiting.is_empty() {return;}
        let waiting=std::mem::take(&mut self.activity.trucks.lessons.waiting);
        for (owner,run) in waiting {
            let lot=&mut self.macro_economy.local.get_mut(&run.center).unwrap().short_legs;
            let Some(milli)=lot.take_truck_landing(&run.batch()) else {
                self.activity.trucks.lessons.waiting.insert(owner,run);
                continue;
            };
            if milli<=0 || day<=i64::from(run.day)
                || self.research_committed_from(&owner,SUBJECT).is_some() || self.technology_known_by(&owner,SUBJECT,day-1)
                || self.funded_site_base(&run.buyer).is_none_or(|p|!self.truck_site(p) || p.organization()!=owner)
                || !self.clear_lorry(&run) || !self.clear_lorry(&self.activity.trucks.fleet[&run.buyer].purchase)
                || self.activity.trucks.lessons.landed.get(&owner).is_some_and(|v|v.iter().any(|a|!self.clear_lorry(&a.run))) {continue;}
            self.activity.trucks.lessons.landed.entry(owner).or_default().push(Landed{run,day:day as u32,milli});
        }
    }

    pub(in crate::formal_bootstrap) fn lorry_mastered(&self,owner:&str,id:&str,day:i64)->bool {
        id==SUBJECT && self.activity.trucks.lessons.landed.get(owner)
            .is_some_and(|v|v.len()==COUNT && i64::from(v[COUNT-1].day)<=day)
    }

    pub(in crate::formal_bootstrap) fn lorry_evidence(&self,owner:&str)
        ->Option<(&'static str,usize,u32,(&'static str,&'static str))> {
        let rows=self.activity.trucks.lessons.landed.get(owner)?;
        Some((SUBJECT,rows.len(),rows.last()?.day,("自营厂车实卸","班")))
    }

    pub(in crate::formal_bootstrap) fn pending_lorry(&self,owner:&str,id:&str,day:i64)->bool {
        if id!=SUBJECT {return false;}
        let book=&self.activity.trucks;
        let Some(rows)=book.lessons.landed.get(owner).filter(|v|v.len()+1==COUNT) else {return false};
        let last=&rows[COUNT-2];
        let recent=book.lessons.waiting.get(owner).map_or(last.day,|r|r.day);
        (0..=TERM).contains(&(day-i64::from(recent))) && rows.iter().all(|r|self.clear_lorry(&r.run))
            && book.fleet.get(&last.run.buyer).is_some_and(|v|self.clear_lorry(&v.purchase))
            && self.funded_site_base(&last.run.buyer).is_some_and(|p|self.truck_site(p))
    }

    pub(super) fn validate_lorry_lessons(&self)->io::Result<()> {
        let book=&self.activity.trucks;
        let now=self.clock.current_day();
        let bad=||invalid("厂车装货、实卸或司机工班与学习记录不符");
        let valid=|owner:&str,r:&Run,previous:i64|{
            let day=i64::from(r.day);
            let Some(v)=book.fleet.get(&r.buyer) else {return false};
            let Some(p)=self.funded_site_base(&r.buyer) else {return false};
            v.purchase.works().is_some_and(|f|f!=r.buyer) && p.organization()==owner
                && r.center==v.purchase.center && r.day>=v.purchase.day
                && r.day<=v.latest.as_ref().unwrap_or(&v.purchase).day && r.build.is_some()==(r.day==v.purchase.day)
                && (previous==0 || day-previous>=self.lorry_gap()) && self.valid_truck_run(r,true)
                && self.retained_prerequisites(owner,&self.technologies()[SUBJECT],day-1)
        };
        for (owner,rows) in &book.lessons.landed {
            if rows.is_empty() || rows.len()>COUNT || rows.len()==COUNT && self.research_committed_from(owner,SUBJECT).is_some() {
                return Err(bad());
            }
            let mut prev=0;
            for a in rows {
                let day=i64::from(a.day);
                if !valid(owner,&a.run,prev) || !(1..=a.run.milli).contains(&a.milli)
                    || a.day<=a.run.day || day>now
                    || self.technology_known_by(owner,SUBJECT,day-1)
                    || self.research_committed_from(owner,SUBJECT).is_some_and(|start|start<day) {return Err(bad());}
                prev=day;
            }
        }
        for (owner,r) in &book.lessons.waiting {
            let rows=book.lessons.landed.get(owner);
            let prev=rows.and_then(|v|v.last()).map_or(0,|a|i64::from(a.day));
            if rows.is_some_and(|v|v.len()>=COUNT) || !valid(owner,r,prev)
                || !self.macro_economy.local[&r.center].short_legs.truck_lot_matches(&r.batch(),i64::from(r.day)+1,&r.good,r.milli) {
                return Err(bad());
            }
        }
        Ok(())
    }
}

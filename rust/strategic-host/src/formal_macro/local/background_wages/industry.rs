//! Named portions of a completed factory shift. The original claim remains
//! the only debt. Both cash windows follow its original FIFO slot.
use super::*;
use crate::formal_ledger::{producer_clearing::WorkerSplit, MAX_AMOUNT};
use crate::formal_macro::LocalMarket;
#[cfg(test)]
use crate::formal_macro::MacroEconomy;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct IndustryAttendance {
    pub site:String,
    pub operator:String,
    pub minute:i64,
    pub plant_hours:f64,
    pub ordinary_hours:f64,
    pub base_weight:f64,
    pub current_weight:f64,
    pub workers:Vec<IndustryWorker>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct IndustryWorker {
    pub person:String,
    pub start_minute:i64,
    pub end_minute:i64,
    pub base_weight:f64,
    pub current_weight:f64,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct FactoryWorkerPay {
    pub fractional:bool,
    pub hours:u32,
    pub private_paid:i64,
    pub ordinary_due:i64,
    pub ordinary_paid:i64,
    pub last_paid_minute:Option<i64>,
}

#[derive(Clone,Debug,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Record {
    #[serde(default,skip_serializing_if="Option::is_none")]
    split:Option<Box<Distribution>>,
    shift:IndustryAttendance,
    slot:Option<usize>,
    // Exclude cents carried from a different day's fractional production.
    net:i64,
    owner_funded:bool,
    private:i64,
    last:Vec<Option<i64>>,
}

// All wages in this market settle in the ledger's formal base currency.
// Each operator/person pair holds three allocation weights, never cash or
// a second debt. Unfunded crossings may exceed a cent until a later shift.
pub(super) type Remainders=BTreeMap<String,BTreeMap<String,[u64;3]>>;
const UNIT:u64=100_000_000;
const NET:usize=0;
const OWNER:usize=1;
const PREMIUM:usize=2;

#[derive(Clone,Debug,Default,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
struct Distribution {
    ordinary:Option<Division>,
    private:Option<Division>,
}

#[derive(Clone,Debug,PartialEq,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
struct Division {
    basis:f64,
    prior:Vec<u64>,
    paid:Vec<i64>,
    left:Vec<u64>,
}

impl Division {
    fn new(shift:&IndustryAttendance,book:&Remainders,source:usize,basis:f64,cap:i64)->Self {
        let prior=shift.workers.iter().map(|w|book.get(&shift.operator)
            .and_then(|m|m.get(&w.person)).map_or(0,|v|v[source])).collect();
        Self::divide(shift,source,basis,cap,prior)
    }

    fn divide(s:&IndustryAttendance,source:usize,basis:f64,cap:i64,prior:Vec<u64>)->Self {
        let mut paid=Vec::with_capacity(prior.len());
        let mut left=prior.clone();
        let mut room=cap;
        let mut waiting=Vec::new();
        for (i,w) in s.workers.iter().enumerate() {
            let (part,total)=match source {
                NET=>(w.base_weight,s.base_weight),
                OWNER=>(w.current_weight,s.current_weight),
                _=>(w.current_weight-w.base_weight,s.current_weight-s.base_weight),
            };
            if part<=0. || total<=0. || basis<=0. {paid.push(0);continue;}
            let share=basis*(part/total).min(1.);
            let whole=(share.floor() as i64).min(room);
            paid.push(whole);
            room-=whole;
            left[i]+=((share-whole as f64)*UNIT as f64).round() as u64;
            if left[i]>=UNIT {waiting.push(i);}
        }
        // First assign whole current shares. Water-fill any remaining
        // cents by largest accumulated remainder, with stable person ties.
        if room>0 && !waiting.is_empty() {
            let mut hi=waiting.iter().map(|&i|left[i]/UNIT).max().unwrap();
            let mut lo=0;
            while lo<hi {
                let mid=(lo+hi)/2;
                let need=waiting.iter().map(|&i|u128::from((left[i]/UNIT).saturating_sub(mid))).sum::<u128>();
                if need>room as u128 {lo=mid+1;} else {hi=mid;}
            }
            for &i in &waiting {
                let n=(left[i]/UNIT).saturating_sub(lo);
                paid[i]+=n as i64;
                left[i]-=n*UNIT;
                room-=n as i64;
            }
            waiting.sort_unstable_by(|&i,&j|left[j].cmp(&left[i])
                .then_with(||s.workers[i].person.cmp(&s.workers[j].person)));
            for i in waiting {
                if room==0 || left[i]<UNIT {break;}
                paid[i]+=1;
                left[i]-=UNIT;
                room-=1;
            }
        }
        Self {basis,prior,paid,left}
    }

    fn commit(&self,s:&IndustryAttendance,book:&mut Remainders,source:usize) {
        for (w,&n) in s.workers.iter().zip(&self.left) {
            if n>0 {
                book.entry(s.operator.clone()).or_default().entry(w.person.clone()).or_default()[source]=n;
            } else if let Some(people)=book.get_mut(&s.operator) {
                if let Some(v)=people.get_mut(&w.person) {
                    v[source]=0;
                    if *v==[0;3] {people.remove(&w.person);}
                }
                if people.is_empty() {book.remove(&s.operator);}
            }
        }
    }
}

fn account(person:&str)->String {
    format!("account:personal:{}",person.strip_prefix("person:").unwrap_or(person))
}

impl IndustryAttendance {
    fn validate(&self,ledger:&Ledger)->io::Result<()> {
        let bad=||invalid("invalid industrial attendance");
        if self.minute<0 || self.site.is_empty() || self.operator.is_empty() || self.workers.is_empty()
            || !self.plant_hours.is_finite() || !self.ordinary_hours.is_finite()
            || self.ordinary_hours>self.plant_hours || !self.current_weight.is_finite()
            || !self.base_weight.is_finite() || self.base_weight<=0. || self.current_weight<self.base_weight
        {return Err(bad());}
        let mut people=BTreeSet::new();
        let (mut hours,mut base,mut current)=(0.,0.,0.);
        for w in &self.workers {
            if w.start_minute<0 || w.start_minute<self.minute-1440 || w.end_minute>self.minute
                || w.end_minute<=w.start_minute || (w.end_minute-w.start_minute)%60!=0
                || !w.base_weight.is_finite() || w.base_weight<=0. || !w.current_weight.is_finite()
                || w.current_weight<w.base_weight || !people.insert(&w.person)
                || !w.person.starts_with("person:") || !ledger.default_account(&w.person)
                    .is_some_and(|a|a.account_id==account(&w.person))
            {return Err(bad());}
            hours+=((w.end_minute-w.start_minute)/60) as f64;
            base+=w.base_weight;
            current+=w.current_weight;
        }
        if hours>self.ordinary_hours+1e-8 || base>self.base_weight*(1.+1e-10)
            || current>self.current_weight*(1.+1e-10)
            || current-base>self.current_weight-self.base_weight+1e-10*self.current_weight
        {return Err(bad());}
        Ok(())
    }

    fn hours(&self)->f64 {
        self.workers.iter().map(|w|((w.end_minute-w.start_minute)/60) as f64).sum()
    }

    fn private_share(&self,w:&IndustryWorker,paid:i64,owner:bool)->i64 {
        let (part,total)=if owner {(w.current_weight,self.current_weight)}
            else {(w.current_weight-w.base_weight,self.current_weight-self.base_weight)};
        if total<=0. {return 0;}
        (paid as f64*(part/total)).floor() as i64
    }

    fn split_private(&self,paid:i64,owner:bool,division:Option<&Division>)->WorkerSplit {
        let mut split=WorkerSplit::default();
        for (i,w) in self.workers.iter().enumerate() {
            let n=division.map_or_else(||self.private_share(w,paid,owner),|d|d.paid[i]);
            if n>0 {
                split.deducted[0]+=n;
                split.recipients.insert(account(&w.person),n);
            }
        }
        split
    }
}

impl Record {
    fn due(&self,i:usize,w:&IndustryWorker)->i64 {
        if let Some(d)=self.split.as_ref().and_then(|s|s.ordinary.as_ref()) {return d.paid[i];}
        (self.net as f64*(w.base_weight/self.shift.base_weight)).floor() as i64
    }

    // Split the cumulative cleared amount, not today's cash in isolation.
    // Successive integer divisions are monotone and never assign the same
    // cent to two workers, even when a payment retires just one cent.
    fn portions(&self,principal:i64,mut cleared:i64)->impl Iterator<Item=i64>+'_ {
        let mut left=principal;
        self.shift.workers.iter().enumerate().map(move |(i,w)| {
            let due=self.due(i,w);
            let paid=if left>0 {(i128::from(cleared)*i128::from(due)/i128::from(left)) as i64} else {0};
            cleared-=paid;
            left-=due;
            paid
        })
    }

    fn allocate(&self,row:&Accrual,mut cleared:i64,amount:Shares,split:&mut WorkerSplit) {
        let principal=row.payable.iter().sum();
        for (c,n) in amount.into_iter().enumerate().filter(|(_,n)|*n>0) {
            let changes=self.portions(principal,cleared).zip(self.portions(principal,cleared+n));
            for (worker,(prior,new)) in self.shift.workers.iter().zip(changes) {
                if new>prior {
                    split.deducted[c]+=new-prior;
                    *split.recipients.entry(account(&worker.person)).or_default()+=new-prior;
                }
            }
            cleared+=n;
        }
    }
}

impl LocalMarket {
    // A cash premium expiring is not evidence of a lower base wage.
    pub(crate) fn unassisted_watch_weight(&self,person:&str,site:&str,minute:i64)->Option<(bool,f64)>{
        let r=self.background_wages.named.get(&minute)?.get(site)?;
        let w=r.shift.workers.iter().find(|w|w.person==person)?;
        (w.base_weight==w.current_weight && w.base_weight.is_finite() && w.base_weight>0.
            && (r.owner_funded || r.private==0)).then_some((r.owner_funded,w.base_weight))
    }

    pub(crate) fn ordinary_shift_hours(&self,site:&str,minute:i64)->Option<f64>{
        Some(self.background_wages.named.get(&minute)?.get(site)?.shift.ordinary_hours)
    }

    pub(crate) fn factory_operator(&self,site:&str,minute:i64)->Option<&str> {
        Some(&self.background_wages.named.get(&minute)?.get(site)?.shift.operator)
    }

    pub(crate) fn register_factory_attendance(&mut self,ledger:&Ledger,shift:IndustryAttendance)->io::Result<()> {
        self.background_wages.register(ledger,shift)
    }

    pub(crate) fn fund_owner_wages(&mut self,ledger:&mut Ledger,center:&str,minute:i64,
        payer:&str,firm:&str,site:&str,materials:i64,pay:i64)->io::Result<()> {
        let split=self.background_wages.private_split(minute,site,pay,true);
        let result=if split.recipients.is_empty() {
            ledger.fund_factory_shift(payer,firm,site,center,minute,materials,pay)
        } else {
            ledger.fund_factory_workers(payer,firm,site,center,minute,materials,pay,&split)
        };
        if let Err(e)=result {
            self.background_wages.cancel_shift(minute,site);
            return Err(e);
        }
        if let Some(r)=self.background_wages.named.get_mut(&minute).and_then(|s|s.get_mut(site)) {
            r.owner_funded=true;
        }
        self.note_owner_wages(ledger,center,minute,payer,site,pay)
    }

    pub(crate) fn factory_worker_pay(&self,person:&str,site:&str,minute:i64)->Option<FactoryWorkerPay> {
        self.background_wages.worker_pay(person,site,minute)
    }
}

#[cfg(test)]
impl MacroEconomy {
    pub(crate) fn factory_worker_pay(&self,person:&str,site:&str,work_minute:i64)->Option<FactoryWorkerPay> {
        self.local.values().find_map(|m|m.factory_worker_pay(person,site,work_minute))
    }
}

impl BackgroundWages {
    fn register(&mut self,ledger:&Ledger,shift:IndustryAttendance)->io::Result<()> {
        shift.validate(ledger)?;
        let plants=self.named.entry(shift.minute).or_default();
        if plants.contains_key(&shift.site) || plants.values().any(|r| r.shift.workers.iter()
            .any(|w|shift.workers.iter().any(|v|v.person==w.person))) {
            return Err(invalid("repeated factory worker or site"));
        }
        plants.insert(shift.site.clone(),Record {last:vec![None;shift.workers.len()],shift,
            slot:None,net:0,owner_funded:false,private:0,split:Some(Box::default())});
        Ok(())
    }

    pub(super) fn anonymous_allocation(&self,a:&Allocation,
        later:&mut BTreeMap<(i64,usize),i64>,people:Option<&mut BTreeMap<String,i128>>)->Shares {
        if self.named.is_empty() {return a.amount;}
        let Some(row)=self.claim(a.work_minute,a.row) else {return a.amount};
        let Some(r)=self.record(a.work_minute,a.row,row) else {return a.amount};
        let after=later.entry((a.work_minute,a.row)).or_default();
        *after+=a.amount.iter().sum::<i64>();
        let before=row.payable.iter().sum::<i64>()-row.unpaid.iter().sum::<i64>()-*after;
        let mut split=WorkerSplit::default();
        r.allocate(row,before,a.amount,&mut split);
        if let Some(people)=people {
            for (account,n) in split.recipients {*people.entry(account).or_default()+=i128::from(n);}
        }
        std::array::from_fn(|i|a.amount[i]-split.deducted[i])
    }

    pub(super) fn named_sector(&self,since:i64,minute:i64)->(f64,i128) {
        let (mut hours,mut paid)=(0.,0_i128);
        for (&work,plants) in self.named.range((since+1)..=minute) {
            for r in plants.values() {
                let Some(row)=r.slot.and_then(|slot|self.claim(work,slot)) else {continue};
                let gross=row.payable.iter().sum::<i64>();
                hours+=r.shift.hours();
                paid+=r.portions(gross,gross-row.unpaid.iter().sum::<i64>()).map(i128::from).sum::<i128>();
            }
        }
        (hours,paid)
    }

    pub(super) fn private_cohort(&self,p:&PrivatePayment,people:&mut BTreeMap<String,i128>)->i64 {
        let Some(r)=self.named.get(&p.minute).and_then(|m|m.get(&p.site)) else {return p.paid};
        let split=r.shift.split_private(p.paid,r.owner_funded,r.split.as_ref().and_then(|s|s.private.as_ref()));
        for (account,n) in split.recipients {*people.entry(account).or_default()+=i128::from(n);}
        p.paid-split.deducted[0]
    }

    fn cancel_shift(&mut self,minute:i64,site:&str) {
        if let Some(plants)=self.named.get_mut(&minute) {
            plants.remove(site);
            if plants.is_empty() {self.named.remove(&minute);}
        }
    }

    fn worker_pay(&self,person:&str,site:&str,minute:i64)->Option<FactoryWorkerPay> {
        let r=self.named.get(&minute)?.get(site)?;
        let i=r.shift.workers.iter().position(|w|w.person==person)?;
        let w=&r.shift.workers[i];
        let private_paid=r.split.as_ref().and_then(|s|s.private.as_ref())
            .map_or_else(||r.shift.private_share(w,r.private,r.owner_funded),|d|d.paid[i]);
        let fractional=r.split.as_ref().is_some_and(|s|s.private.iter().chain(&s.ordinary).any(|d|d.left[i]!=0));
        let mut result=FactoryWorkerPay {hours:((w.end_minute-w.start_minute)/60) as u32,
            fractional,private_paid,ordinary_due:r.due(i,w),ordinary_paid:0,
            last_paid_minute:r.last[i].or((private_paid>0).then_some(minute))};
        if let Some(row)=r.slot.and_then(|slot|self.claim(minute,slot)) {
            let principal=row.payable.iter().sum::<i64>();
            result.ordinary_paid=r.portions(principal,principal-row.unpaid.iter().sum::<i64>()).nth(i)?;
        }
        Some(result)
    }

    pub(in super::super) fn private_split(&self,minute:i64,site:&str,gross:i64,owner:bool)->WorkerSplit {
        let Some(r)=self.named.get(&minute).and_then(|s|s.get(site)) else {return WorkerSplit::default()};
        let source=if owner {OWNER}else{PREMIUM};
        let planned=(r.split.is_some() && r.private==0).then(||
            Division::new(&r.shift,&self.portions,source,gross as f64,gross));
        let division=planned.as_ref().or_else(||r.split.as_ref()?.private.as_ref());
        r.shift.split_private(gross,owner,division)
    }

    pub(super) fn bind_shift(&mut self,minute:i64,source:&Source,slot:usize,hours:f64,amounts:[f64;5],payable:Shares)->io::Result<()> {
        if source.kind!=WorkKind::Factory || hours<=0. {return Ok(());}
        let Some(r)=self.named.get_mut(&minute).and_then(|s|s.get_mut(&source.operation)) else {return Ok(())};
        if r.slot.is_some() || (hours-r.shift.plant_hours).abs()>1e-8 {return Err(invalid("factory hours differ from attendance"));}
        r.slot=Some(slot);
        r.net=amounts.into_iter().map(|q|q.floor() as i64).sum();
        if r.net>MAX_AMOUNT || r.owner_funded && r.net!=0 {return Err(invalid("invalid factory accrual"));}
        if let Some(split)=&mut r.split {
            if !r.owner_funded {
                let d=Division::new(&r.shift,&self.portions,NET,amounts.iter().sum(),payable.iter().sum());
                d.commit(&r.shift,&mut self.portions,NET);
                split.ordinary=Some(d);
            }
        }
        Ok(())
    }

    pub(super) fn record(&self,minute:i64,slot:usize,row:&Accrual)->Option<&Record> {
        if row.source.kind!=WorkKind::Factory {return None;}
        self.named.get(&minute)?.get(&row.source.operation).filter(|r|r.slot==Some(slot))
    }

    pub(in super::super) fn preview_split(&self,actual:Shares)->io::Result<WorkerSplit> {
        let mut split=WorkerSplit::default();
        if self.named.is_empty() {return Ok(split);}
        let mut matched=BTreeMap::<(i64,usize),Shares>::new();
        for (c,mut n) in actual.into_iter().enumerate() {
            for &(_,work,index) in &self.outstanding[c] {
                if n==0 {break;}
                let claim=self.claim(work,index).ok_or_else(||invalid("missing factory claim"))?;
                let part=n.min(claim.unpaid[c]);
                if self.record(work,index,claim).is_some() {matched.entry((work,index)).or_default()[c]=part;}
                n-=part;
            }
        }
        for ((work,index),amount) in matched {
            let row=self.claim(work,index).unwrap();
            let prior=row.payable.iter().sum::<i64>()-row.unpaid.iter().sum::<i64>();
            self.record(work,index,row).unwrap().allocate(row,prior,amount,&mut split);
        }
        Ok(split)
    }

    pub(super) fn record_private(&mut self,minute:i64,site:&str,paid:i64)->io::Result<()> {
        if let Some(r)=self.named.get_mut(&minute).and_then(|s|s.get_mut(site)) {
            if r.private!=0 {return Err(invalid("repeated private factory payment"));}
            if let Some(split)=&mut r.split {
                let source=if r.owner_funded {OWNER}else{PREMIUM};
                let d=Division::new(&r.shift,&self.portions,source,paid as f64,paid);
                d.commit(&r.shift,&mut self.portions,source);
                split.private=Some(d);
            }
            r.private=paid;
        }
        Ok(())
    }

    pub(super) fn check_private(&self,ledger:&Ledger,center:&str,minute:i64,payer:&str,site:&str,gross:i64)->bool {
        let id=format!("private-wage:{site}:{minute}");
        let rec=self.named.get(&minute).and_then(|s|s.get(site));
        if let Some(r)=rec {
            if r.owner_funded!=ledger.has_payment_batch(&format!("factory-own:{site}:{minute}")) {return false;}
        }
        let split=self.private_split(minute,site,gross,rec.is_some_and(|r|r.owner_funded));
        let valid=|key:&str,to:&str,n:i64| {
            if n==0 {ledger.payment(key).is_none()} else {
                ledger.payment_minute(key)==Some(minute) && ledger.has_payment(key,payer,to,n,"wage",site)
            }
        };
        valid(&id,&cohort(center,0),gross-split.deducted[0])
            && split.recipients.iter().all(|(to,&n)|valid(&format!("{id}:worker:{to}"),to,n))
    }

    pub(super) fn note_last_payment(&mut self,minute:i64) {
        for a in &self.remittances.last().expect("posted worker payroll").allocations {
            let Some(plants)=self.named.get_mut(&a.work_minute) else {continue};
            let rows=&self.accruals[&a.work_minute];
            let row=&rows[finality::position(rows,a.row).expect("posted allocation slot")];
            let Some(r)=plants.get_mut(&row.source.operation).filter(|r|r.slot==Some(a.row)) else {continue};
            let principal=row.payable.iter().sum::<i64>();
            let cleared=principal-row.unpaid.iter().sum::<i64>();
            let before=cleared-a.amount.iter().sum::<i64>();
            let mut dates=std::mem::take(&mut r.last);
            for (date,(x,y)) in dates.iter_mut().zip(r.portions(principal,before).zip(r.portions(principal,cleared))) {
                if y>x {*date=Some(minute);}
            }
            r.last=dates;
        }
    }

    pub(super) fn compact_named(&mut self,cutoff:i64) {
        if self.named.is_empty() {return;}
        // Retire each shift's allocation exactly once. Older unpaid rows
        // may remain live for years without advancing the remainder again.
        for (_,sites) in self.named.range(self.opening.through.map_or(0,|n|n+1)..=cutoff) {
            for r in sites.values() {
                if let Some(s)=&r.split {
                    if let Some(d)=&s.ordinary {d.commit(&r.shift,&mut self.portion_opening,NET);}
                    if let Some(d)=&s.private {d.commit(&r.shift,&mut self.portion_opening,
                        if r.owner_funded {OWNER}else{PREMIUM});}
                }
            }
        }
        self.named.retain(|minute,plants| {
            if *minute<=cutoff {
                plants.retain(|_,r|self.accruals.get(minute).is_some_and(|rows|
                    r.slot.is_some_and(|slot|finality::position(rows,slot).is_some())));
            }
            !plants.is_empty()
        });
    }

    pub(super) fn restore_named(&mut self,ledger:&Ledger,center:&str,now:i64,cutoff:i64)->io::Result<()> {
        let bad=||invalid("factory attendance does not reconcile with production and receipts");
        if !self.portion_opening.is_empty() && self.opening.through.is_none() {return Err(bad());}
        for (operator,people) in &self.portion_opening {
            if operator.is_empty() || people.is_empty() || people.iter().any(|(who,v)|
                !who.starts_with("person:") || v==&[0;3] || v.iter().any(|&n|n>u64::MAX/4)
                || !ledger.default_account(who).is_some_and(|a|a.account_id==account(who))) {return Err(bad());}
        }
        self.portions.clone_from(&self.portion_opening);
        if self.named.is_empty() {return Ok(());}
        let mut running=BTreeMap::new();
        let mut latest=BTreeMap::new();
        for (&minute,plants) in &self.named {
            if minute>now || plants.is_empty() {return Err(bad());}
            let mut seen=BTreeSet::new();
            for (site,r) in plants {
                r.shift.validate(ledger)?;
                let slot=r.slot.ok_or_else(bad)?;
                let row=self.claim(minute,slot).ok_or_else(bad)?;
                let gross=row.payable.iter().map(|&n|i128::from(n)).sum::<i128>();
                if minute!=r.shift.minute || *site!=r.shift.site || site!=&row.source.operation
                    || row.source.kind!=WorkKind::Factory || (r.shift.plant_hours-row.worked_hours).abs()>1e-8
                    || !(0..=MAX_AMOUNT).contains(&r.private) || !(0..=MAX_AMOUNT).contains(&r.net)
                    || r.owner_funded && (r.private==0 || r.net!=0)
                    || gross<i128::from(r.net) || gross>i128::from(r.net)+GROUPS as i128
                    || r.shift.workers.len()!=r.last.len()
                    || r.shift.workers.iter().any(|w|!seen.insert(&w.person))
                    || r.split.is_none() && r.shift.workers.iter().enumerate()
                        .map(|(i,w)|i128::from(r.due(i,w))).sum::<i128>()>i128::from(r.net)
                {return Err(bad());}
                if minute>cutoff && self.private_payments.get(&format!("private-wage:{site}:{minute}"))
                    .map_or(0,|p|p.paid)!=r.private {return Err(bad());}
                let carried=row.carried_paid.iter().sum::<i64>();
                if let Some(s)=&r.split {
                    if s.ordinary.is_some()==r.owner_funded || s.private.is_some()!=(r.private>0) {return Err(bad());}
                    let private=if r.owner_funded {OWNER}else{PREMIUM};
                    for (kind,d,cap) in [(NET,s.ordinary.as_ref(),gross as i64),(private,s.private.as_ref(),r.private)] {
                        let Some(d)=d else {continue};
                        if d.prior.len()!=r.shift.workers.len() || d.prior.iter().any(|&n|n>u64::MAX/4)
                            || !d.basis.is_finite() || (kind==NET && !(r.net as f64..=(r.net+GROUPS as i64) as f64).contains(&d.basis))
                            || (kind!=NET && d.basis!=cap as f64) {return Err(bad());}
                        if self.opening.through.is_some_and(|cut|minute<=cut) {
                            if *d!=Division::divide(&r.shift,kind,d.basis,cap,d.prior.clone()) {return Err(bad());}
                        } else {
                            if *d!=Division::new(&r.shift,&self.portions,kind,d.basis,cap) {return Err(bad());}
                            d.commit(&r.shift,&mut self.portions,kind);
                        }
                    }
                }
                running.insert((minute,slot),carried);
                latest.insert((minute,slot),vec![None;r.last.len()]);
            }
        }
        for p in &self.remittances {
            let mut split=WorkerSplit::default();
            for a in &p.allocations {
                let key=(a.work_minute,a.row);
                let Some(prior)=running.get_mut(&key) else {continue};
                let row=self.claim(key.0,key.1).ok_or_else(bad)?;
                let r=self.record(key.0,key.1,row).ok_or_else(bad)?;
                r.allocate(row,*prior,a.amount,&mut split);
                let principal=row.payable.iter().sum();
                let end=*prior+a.amount.iter().sum::<i64>();
                let changes=r.portions(principal,*prior).zip(r.portions(principal,end));
                for (date,(x,y)) in latest.get_mut(&key).unwrap().iter_mut().zip(changes) {
                    if y>x {*date=Some(p.minute);}
                }
                *prior=end;
            }
            if p.minute>cutoff {check_split(ledger,center,p.minute,p.window,p.amount,&split)?;}
        }
        for ((work,slot),cleared) in running {
            let row=self.claim(work,slot).unwrap();
            let r=self.record(work,slot,row).unwrap();
            for ((date,posted),paid) in r.last.iter().zip(&latest[&(work,slot)]).zip(r.portions(row.payable.iter().sum(),cleared)) {
                if date.is_some()!=(paid>0) || date.is_some_and(|t|t<work || t>now)
                    || (posted.is_some() || date.is_some_and(|t|t>cutoff)) && date!=posted {return Err(bad());}
            }
        }
        Ok(())
    }

    pub(in super::super) fn index_workers(&self,seen:&mut BTreeSet<(i64,String)>)->io::Result<()> {
        for (&minute,plants) in &self.named {
            for worker in plants.values().flat_map(|r|&r.shift.workers) {
                if !seen.insert((minute,worker.person.clone())) {return Err(invalid("duplicate factory attendance across centers"));}
            }
        }
        Ok(())
    }
}

pub(super) fn check_split(ledger:&Ledger,center:&str,minute:i64,window:Window,actual:Shares,
    split:&WorkerSplit)->io::Result<()> {
    if split.recipients.is_empty() {return check_remittance(ledger,center,minute,window,actual);}
    let id=format!("{}:{center}:{minute}",window.prefix());
    let mut net=actual;
    for (i,part) in split.deducted.into_iter().enumerate() {
        if part>net[i] {return Err(invalid("worker share exceeds cleared wages"));}
        net[i]-=part;
        if part>0 && net[i]==0 && ledger.payment(&format!("{id}:income:{i}")).is_some() {
            return Err(invalid("duplicate cohort wage credit"));
        }
    }
    check_remittance(ledger,center,minute,window,net)?;
    for (to,&paid) in &split.recipients {
        let ticket=format!("{id}:worker:{to}");
        if ledger.payment_minute(&ticket)!=Some(minute)
            || !ledger.has_payment(&ticket,crate::formal_ledger::SOURCE,to,paid,"producer_receipts",center)
        {return Err(invalid("worker pay differs from clearing receipt"));}
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::formal_bootstrap::market_party::LocalPopulation;

    const DAY:i64=1440;
    const PERSON:&str="person:worker";
    const CENTER:&str="market:center:local";
    const MARKET:&str="market:local";

    fn crew()->IndustryAttendance {
        IndustryAttendance {site:"mill".into(),operator:"organization:mill".into(),minute:DAY,
            plant_hours:24.,ordinary_hours:16.,base_weight:400.,current_weight:500.,
            workers:vec![IndustryWorker {person:PERSON.into(),start_minute:DAY-480,end_minute:DAY,
                base_weight:100.,current_weight:150.}]}
    }
    fn source(site:&str)->Source {Source {kind:WorkKind::Factory,operation:site.into()}}

    #[test]
    fn factory_remainders_follow_operator_across_sites_after_compaction() {
        let mut ledger=Ledger::initialize_people([(PERSON,0),("person:buyer",10)]).unwrap();
        ledger.open_firm("firm:mill","account:mill",0).unwrap();
        ledger.buy_from_market("person:buyer",MARKET,"sale",10,0).unwrap();
        ledger.redeem_producer_receipts(MARKET,CENTER,6,DAY).unwrap();
        let mut book=BackgroundWages::default();
        let add=|book:&mut BackgroundWages,ledger:&Ledger,day:i64,site:&str,operator:&str| {
            let mut s=crew();
            s.operator=operator.into();
            s.site=site.into();
            s.minute=day*DAY;
            s.workers[0].start_minute=s.minute-480;
            s.workers[0].end_minute=s.minute;
            book.register(ledger,s).unwrap();
            book.accrue(day*DAY,source(site),24.,[2.,0.,0.,0.,0.]).unwrap();
        };
        let operator="organization:mill";
        add(&mut book,&ledger,1,"mill",operator);
        let first=book.worker_pay(PERSON,"mill",DAY).unwrap();
        assert!(first.fractional);
        assert_eq!(first.ordinary_due,0);
        // An old row is still unpaid and still present beyond the cutoff.
        book.compact(40*DAY).unwrap();
        book.compact(41*DAY).unwrap();
        let saved=serde_json::to_value(&book).unwrap();
        let mut restored:BackgroundWages=serde_json::from_value(saved.clone()).unwrap();
        restored.restore(&ledger,CENTER,41*DAY).unwrap();
        assert_eq!(serde_json::to_value(&restored).unwrap(),saved);
        add(&mut restored,&ledger,42,"mill","organization:other");
        assert_eq!(restored.worker_pay(PERSON,"mill",42*DAY).unwrap().ordinary_due,0);
        add(&mut restored,&ledger,43,"annex",operator);
        let p=restored.worker_pay(PERSON,"annex",43*DAY).unwrap();
        assert_eq!((p.ordinary_due,p.ordinary_paid,p.fractional),(1,0,false));
        let paid=ledger.settle_producer_workers(CENTER,MARKET,44*DAY,6,[6,0,0,0,0],&[],
            |n|restored.preview_split(n),|_|unreachable!()).unwrap();
        restored.accept_posted(&ledger,CENTER,44*DAY,Window::Producer,paid).unwrap();
        assert_eq!(ledger.default_account(PERSON).unwrap().cash,1);
        assert_eq!(ledger.household_wallets(CENTER,44*DAY).unwrap()[0].cash,5);
        restored.restore(&ledger,CENTER,44*DAY).unwrap();
        assert_eq!(restored.worker_pay(PERSON,"annex",43*DAY).unwrap().ordinary_paid,1);
        let mut damaged=restored.clone();
        damaged.portion_opening.get_mut(operator).unwrap().get_mut(PERSON).unwrap()[NET]+=1;
        assert!(damaged.restore(&ledger,CENTER,44*DAY).is_err());
        assert_eq!(ledger.cash_conservation(),(10,10));
        let mut old:BackgroundWages=serde_json::from_value(saved).unwrap();
        old.named.get_mut(&DAY).unwrap().get_mut("mill").unwrap().split=None;
        old.portion_opening.clear();
        old.restore(&ledger,CENTER,41*DAY).unwrap();
        add(&mut old,&ledger,42,"annex",operator);
        assert_eq!(old.worker_pay(PERSON,"annex",42*DAY).unwrap().ordinary_due,0);
    }

    #[test]
    fn factory_remainders_wait_for_room_and_never_cross_wage_sources() {
        let mut s=crew();
        let mut second=s.workers[0].clone();
        second.person="person:another".into();
        s.workers.push(second);
        let mut book=Remainders::new();
        let d=Division::new(&s,&book,PREMIUM,1.,1);
        assert_eq!(d.paid,[0,0]);
        d.commit(&s,&mut book,PREMIUM);
        for kind in [NET,OWNER] {
            assert_eq!(Division::new(&s,&book,kind,1.,1).paid,[0,0]);
        }
        // Both workers cross. A single actual cent funds only one of them.
        let d=Division::new(&s,&book,PREMIUM,1.,1);
        assert_eq!(d.paid,[0,1]);
        assert_eq!(d.left,[UNIT,0]);
        d.commit(&s,&mut book,PREMIUM);
        let next=Division::new(&s,&book,PREMIUM,1.,1);
        assert_eq!(next.paid,[1,0]);
        assert_eq!(next.left,[UNIT/2,UNIT/2]);
        let blocked=Division::new(&s,&book,NET,0.8,0);
        assert_eq!(blocked.paid,[0,0]);
        assert_eq!(blocked.left,[UNIT/5,UNIT/5]);
    }

    #[test]
    fn factory_owner_and_premium_split_only_paid_weight_once() {
        for owner in [false,true] {
            let mut ledger=Ledger::initialize_people([(PERSON,0)]).unwrap();
            ledger.open_firm("firm:mill","account:mill",200).unwrap();
            ledger.open_household_accounts(CENTER,[0;5]).unwrap();
            let mut book=BackgroundWages::default();
            book.register(&ledger,crew()).unwrap();
            assert!(book.register(&ledger,crew()).is_err());
            let split=book.private_split(DAY,"mill",100,owner);
            if owner {
                ledger.fund_factory_workers("account:mill","firm:mill","mill",CENTER,DAY,20,100,&split).unwrap();
                book.named.get_mut(&DAY).unwrap().get_mut("mill").unwrap().owner_funded=true;
            } else {
                ledger.pay_hiring_premium("account:mill",CENTER,"mill",DAY,100,&split).unwrap();
            }
            book.accept_private_payment(&ledger,CENTER,DAY,"account:mill","mill",100).unwrap();
            book.accrue(DAY,source("mill"),24.,[0.;5]).unwrap();
            assert!(book.accept_private_payment(&ledger,CENTER,DAY,"account:mill","mill",100).is_err());
            let paid=if owner {30} else {50};
            assert_eq!(ledger.default_account(PERSON).unwrap().cash,paid);
            assert_eq!(ledger.household_wallets(CENTER,DAY).unwrap()[0].cash,100-paid);
            assert_eq!(ledger.default_account("firm:mill").unwrap().cash,if owner {80}else{100});
            assert_eq!(book.worker_pay(PERSON,"mill",DAY).unwrap().private_paid,paid);
            let mut copy:BackgroundWages=serde_json::from_value(serde_json::to_value(&book).unwrap()).unwrap();
            copy.restore(&ledger,CENTER,DAY).unwrap();
            copy.named.get_mut(&DAY).unwrap().get_mut("mill").unwrap().shift.workers[0].current_weight=120.;
            assert!(copy.restore(&ledger,CENTER,DAY).is_err());
            assert_eq!(ledger.cash_conservation(),(200,200));
        }
    }

    #[test]
    fn factory_fifo_retail_migration_and_compacted_arrears_follow_actual_worker() {
        let mut ledger=Ledger::initialize_people([(PERSON,0),("person:buyer",200)]).unwrap();
        ledger.open_firm("firm:mill","account:mill",0).unwrap();
        ledger.buy_from_market("person:buyer",MARKET,"sale",200,0).unwrap();
        ledger.redeem_producer_receipts(MARKET,CENTER,60,DAY).unwrap();
        let mut book=BackgroundWages::default();
        book.accrue(0,source("older"),8.,[20.,0.,0.,0.,0.]).unwrap();
        book.register(&ledger,crew()).unwrap();
        book.accrue(DAY,source("mill"),24.,[100.75,0.,0.,0.,0.]).unwrap();
        let now=2*DAY;
        let posted=ledger.settle_producer_workers(CENTER,MARKET,now,60,[120,0,0,0,0],&[],
            |n|book.preview_split(n),|_|unreachable!()).unwrap();
        book.accept_posted(&ledger,CENTER,now,Window::Producer,posted).unwrap();
        let mut pay=book.worker_pay(PERSON,"mill",DAY).unwrap();
        assert_eq!((pay.hours,pay.ordinary_due,pay.ordinary_paid),(8,25,10));
        assert_eq!(ledger.household_wallets(CENTER,now).unwrap()[0].cash,50);
        ledger.pay_household_orders(LocalPopulation{center:CENTER},MARKET,now,[20,0,0,0,0]).unwrap();
        let retail=ledger.settle_retail_workers(CENTER,MARKET,now,[60,0,0,0,0],|n|book.preview_split(n)).unwrap();
        book.accept_posted(&ledger,CENTER,now,Window::Retail,retail).unwrap();
        assert_eq!(ledger.default_account(PERSON).unwrap().cash,15);
        assert_eq!(book.paid_class_work_since(0)[0],65);
        let wages=book.factory_payroll_since(0,&BTreeMap::from([("mill".into(),0)]));
        assert_eq!(wages["mill"].0,[45,0,0,0,0]);
        assert_eq!(wages["mill"].1[&account(PERSON)],15);
        assert!(ledger.settle_retail_workers(CENTER,MARKET,now,[40,0,0,0,0],|n|book.preview_split(n)).is_err());
        book.move_claims(3*DAY,0,2,1,2).unwrap();
        book.compact(10*DAY).unwrap();
        let mut copy:BackgroundWages=serde_json::from_value(serde_json::to_value(&book).unwrap()).unwrap();
        copy.restore(&ledger,CENTER,10*DAY).unwrap();
        ledger.redeem_producer_receipts(MARKET,CENTER,40,10*DAY).unwrap();
        let next=ledger.settle_producer_workers(CENTER,MARKET,11*DAY,40,[20,0,20,0,0],&[],
            |n|copy.preview_split(n),|_|unreachable!()).unwrap();
        copy.accept_posted(&ledger,CENTER,11*DAY,Window::Producer,next).unwrap();
        pay=copy.worker_pay(PERSON,"mill",DAY).unwrap();
        assert_eq!((pay.ordinary_paid,pay.last_paid_minute),(25,Some(11*DAY)));
        assert_eq!(ledger.default_account(PERSON).unwrap().cash,25);
        copy.restore(&ledger,CENTER,11*DAY).unwrap();
        copy.compact(19*DAY).unwrap();
        assert!(copy.worker_pay(PERSON,"mill",DAY).is_none());
        assert_eq!(ledger.cash_conservation(),(200,200));
    }
}

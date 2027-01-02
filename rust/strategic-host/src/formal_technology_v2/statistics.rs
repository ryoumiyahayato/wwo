//! Separate treasury commission. Never delays the standing census, survey,
//! income or municipal settlements. Only a completed, still comparable
//! return may affect a later division of the unchanged housing envelope.
use super::*;
use crate::{formal_ledger::{Ledger,PaymentLeg,MAX_AMOUNT},formal_macro::{civic_upkeep::HOUSING_GOODS,LocalInputs}};

#[path="statistics/work.rs"]mod work;
#[path="statistics/history.rs"]mod history;
#[path="statistics/equipment.rs"]mod equipment;
#[path="statistics/births.rs"]mod births;
const TAB:&str="census_tabulation";
const TERM:i64=28;
const KEEP:i64=TERM*3;
const MAX_ROWS:usize=12;

#[derive(Default,Serialize,Deserialize)]
#[serde(default,deny_unknown_fields)]
pub(super) struct Office {
    bureaus:BTreeMap<String,Bureau>,
    // Move, do not reconstruct, the paid industrial shift's residuals.
    #[serde(skip)] remaining:Option<(BTreeMap<String,(i64,i64,i64)>,BTreeMap<String,i64>,BTreeMap<String,f64>,BTreeMap<String,(Vec<String>,i64)>)>,
}
#[derive(Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
struct Bureau{
    #[serde(default,skip_serializing_if="Option::is_none")] birth_study:Option<i64>,
    #[serde(default)] computer:equipment::Computer,
    site:Site,
    queue:Vec<File>,
    permit:Option<Permit>,
    stop:bool,
}
#[derive(Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
struct Site{d:AdminId,pool:String,center:String,unit:String,market:String}

#[derive(Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
struct File{
    #[serde(default,skip_serializing_if="Option::is_none")] birth_table:Option<births::Totals>,
    #[serde(default,skip_serializing_if="BTreeMap::is_empty")]
    births:births::Returns,
    #[serde(default)] machine:Option<equipment::Job>,
    filed:i64,band:u8,good:String,rows:Vec<Row>,work:Vec<Shift>,
    #[serde(default)] applied:Option<i64>,
}
#[derive(Debug,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
struct Row {
    center:String,residents:u64,background:u64,urban:u64,quantity:i64,
    labor:i64,industry:i64,burden:u64,
}
#[derive(Clone,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
struct Permit{signer:String,day:i64,limit:i64,filed:i64,#[serde(default)] entry_only:bool}
#[derive(Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
struct Shift{day:i64,rate:i64,paper:i64,permit:Option<Permit>}

impl Office {pub(super) fn empty(&self)->bool{self.bureaus.is_empty()}}
impl Row{
    fn receipt(&self,o:&str,f:&File)->String{format!("civic-upkeep:{o}:{}:{}:housing:{}",f.filed,self.center,f.good)}
    fn paid(&self,l:&Ledger,o:&str,f:&File,s:&Site)->bool{
        let id=self.receipt(o,f);
        l.payment_minute(&id)==Some(f.filed*MINUTES_PER_DAY)
            && l.posted_amount(&id,&format!("account:treasury:{o}"),&Ledger::market_account_id(&s.market),
                "goods",&format!("{}|{}|{}",self.center,f.good,self.quantity)).is_some_and(|n|n>0)
    }
    fn valid(&self,band:u8)->bool{
        self.background>0 && self.background<=self.residents && self.urban<=self.residents
            && self.quantity>0 && self.labor>0 && (0..=self.labor).contains(&self.industry)
            && self.burden<10_000 && (4*u128::from(self.urban)/u128::from(self.residents)).min(3) as u8==band
    }
    // Three separate comparisons. Industry wages are already included in
    // labor receipts. No additive income estimate or national extrapolation.
    fn columns(&self)->[i128;3]{
        [i128::from(self.burden),-((i128::from(self.labor)*10-i128::from(self.industry))*100/i128::from(self.background)),
            -i128::from(self.quantity)*1000/i128::from(self.residents)]
    }
}

impl File{
    // Game office: one paid intake for each group of four local schedules.
    // Each two-clerk day then cross-checks four pairs in one column.
    fn entry(&self)->usize{self.rows.len().div_ceil(4)}
    fn checks(&self)->usize{self.rows.len()*self.rows.len().saturating_sub(1)/2*3}
    fn required(&self)->usize{self.entry()+self.checks().div_ceil(4)}
    fn finished(&self)->bool{self.machine.is_some() || self.work.len()==self.required()}
    fn closed(&self)->Option<i64>{self.machine.as_ref().map(|j|j.day).or_else(||self.work.last().map(|w|w.day))}
    fn stamp(&self,o:&str,s:&Site,i:usize)->String{
        if i==0 {
            let mut stamp=format!("{}:{}:{}:{}:{}:{}:{}:{:?}",o,s.center,s.pool,s.d.index(),self.filed,self.band,self.good,self.rows);
            // Preserve the original wage reference on files with no birth schedules.
            if !self.births.is_empty(){stamp.push_str(&format!(":births:{:?}",self.births));}
            stamp
        }
        else{format!("{}:{}:{}:{}",o,s.center,self.filed,i)}
    }
    fn clear(&self,l:&Ledger,o:&str)->bool{
        self.machine.as_ref().is_none_or(|j|j.clear(l,o)) && self.rows.iter().all(|r|!l.disputed(&r.receipt(o,self)))
            && self.work.iter().all(|w|{let id=batch(o,w.day);
                !l.disputed(&id) && !l.disputed(&format!("{id}:paper")) && !l.disputed(&format!("{id}:pay"))})
    }
    fn valid_places(&self,w:&InitialWorld,o:&str,unit:&str)->bool{
        let Some(book)=w.administrative_market_book() else{return false};
        self.rows.iter().all(|r|book.nodes.get(&r.center).is_some_and(|n|
            n.unit==unit && !n.population.district_residents.is_empty()
            && n.population.district_residents.keys().all(|&d|w.fiscal_district_owner(d)==Some(o)
                && w.administration().get(d).is_some_and(|a|!a.contested))))
    }
}

fn batch(o:&str,day:i64)->String{format!("statistics:{o}:{day}")}

impl InitialWorld{
    pub(in crate::formal_bootstrap) fn rank_statistical_return(&mut self,o:&str,unit:&str,
        loads:&mut [(String,[i64;5],[i64;4],u128)]){
        let Some(b)=self.technology_v2.statistics.bureaus.get(o) else{return};
        let day=self.clock.current_day();
        if b.stop || b.site.unit!=unit || !self.statistics_right(o,&b.site)
            || self.org_registry.allocation.stopped(o,"housing"){return;}
        let ready=|f:&File|f.finished() && f.closed().is_some_and(|d|d<day)
            && (f.machine.is_none() || b.computer.clean(&self.ledger,o))
            && day-f.filed<=KEEP && f.clear(&self.ledger,o) && f.valid_places(self,o,unit);
        let Some(i)=b.queue.iter().rposition(|f|ready(f)) else{return};
        if i==0{return;}
        let (old,f)=(&b.queue[i-1],&b.queue[i]);
        if f.applied.is_some() || !ready(old) || f.filed-old.filed>TERM+7
            || old.good!=f.good || old.band!=f.band{return;}
        let matched=f.rows.iter().filter_map(|r|Some((r,old.rows.iter().find(|t|t.center==r.center)?))).collect::<Vec<_>>();
        if matched.len()<4{return;}
        let mut ranks=Vec::new();
        for &(r,prior) in &matched{
            let Some(i)=loads.iter().position(|(c,_,_,weight)|c==&r.center && *weight>0) else{return};
            if self.survey_sample(&r.center,day).is_none_or(|(gov,band,_)|gov!=o || band!=f.band){return;}
            ranks.push((r.columns(),prior.columns(),i));
        }
        // Simultaneous pairwise transfers. Only persistent undersupply and
        // persistent hardship qualify. Neither order nor ties confer priority.
        let mut shifts=vec![(0u128,0u128);loads.len()];
        for &(a,p,i) in &ranks{
            for &(b,q,j) in &ranks{
                if a[2]<=b[2] || p[2]<=q[2]{continue;}
                let score=(0..2).filter(|&k|a[k]>b[k] && p[k]>q[k]).count();
                let n=loads[i].3.min(loads[j].3)*score as u128/(40*(ranks.len()-1) as u128);
                shifts[i].0+=n;shifts[j].1+=n;
            }
        }
        for (row,(add,less)) in loads.iter_mut().zip(shifts){row.3=row.3-less+add;}
        self.technology_v2.statistics.bureaus.get_mut(o).unwrap().queue[i].applied=Some(day);
    }
    pub(in crate::formal_bootstrap) fn collect_schedules(&mut self,o:&str,unit:&str,paid:&[String]){
        let day=self.clock.current_day();
        if paid.len()<4 || !self.technology_known_by(o,TAB,day-1)
            || self.technology_v2.statistics.bureaus.get(o).is_some_and(|b|b.stop || b.site.unit!=unit
                || b.queue.last().is_some_and(|f|day-f.filed<TERM)){return;}
        let Some(book)=self.administrative_market_book() else{return};
        let mut groups=BTreeMap::<(u8,&str),Vec<Row>>::new();
        for c in paid{
            let Some((payer,band,(_,burden,_)))=self.survey_sample(c,day) else{continue};
            if payer!=o || book.nodes[c].unit!=unit {continue;}
            let n=&self.macro_economy.local[c];
            let p=&book.nodes[c].population;
            let Some((a,b))=n.settled_household_earnings(self.clock.snapshot().total_minutes) else{continue};
            let (Ok(industry),Ok(labor))=(i64::try_from(a),i64::try_from(b)) else{continue};
            let review=&n.civic_upkeep[o];
            if review.day!=day{continue;}
            for (kind,g,quantity) in review.delivered_lots(){
                if kind!="housing" || !HOUSING_GOODS.contains(&g){continue;}
                let v=groups.entry((band,g)).or_default();
                if v.len()==MAX_ROWS || v.iter().any(|r|r.center==*c){continue;}
                let r=Row{center:c.clone(),residents:p.residents,background:p.background,urban:p.urban_residents,
                    quantity,industry,labor,burden};
                if r.valid(band){v.push(r);}
            }
        }
        let Some(((band,good),mut rows))=groups.into_iter().filter(|(_,v)|v.len()>=4)
            .max_by_key(|(_,v)|v.len()) else{return};
        rows.sort_by(|a,b|a.center.cmp(&b.center));
        let mut f=File{filed:day,band,good:good.into(),rows,work:vec![],applied:None,machine:None,
            births:BTreeMap::new(),birth_table:None};
        let b=&self.technology_v2.statistics.bureaus;
        let site=if let Some(b)=b.get(o){&b.site}else{
            let Some(site)=self.find_bureau(&f,unit,day) else{return};
            if !f.rows.iter().all(|r|r.paid(&self.ledger,o,&f,&site)) || !f.clear(&self.ledger,o){return;}
            self.file_birth_returns(o,&site,&mut f);
            self.technology_v2.statistics.bureaus.insert(o.into(),Bureau{site,queue:vec![f],permit:None,stop:false,
                computer:Default::default(),birth_study:None});
            return;
        };
        if !f.rows.iter().all(|r|r.paid(&self.ledger,o,&f,site)) || !f.clear(&self.ledger,o){return;}
        self.file_birth_returns(o,site,&mut f);
        self.technology_v2.statistics.bureaus.get_mut(o).unwrap().queue.push(f);
    }
}

//! A freight booking uses one sailing slot and its cargo's billable tonnes.
//! These operating allowances are in game freight slots, not historic GRT.
use super::*;
use crate::formal_ledger::Ledger;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Gate { Suez, Kiel }
impl Gate {
    fn index(self) -> usize { match self {Self::Suez=>0,Self::Kiel=>1} }
    fn limits(self) -> (u32,u32) {match self { Self::Suez=>(12,900), Self::Kiel=>(24,600) }}
    fn operator(self) -> &'static str {match self {Self::Suez=>"firm:suez_canal_company", Self::Kiel=>"organization:gov_german_empire"}}
    fn dues(self,load:u32)->i64 {i64::from(load)*match self {Self::Suez=>8,Self::Kiel=>4}}
}

fn passages()->&'static BTreeMap<String,Gate>{
    static ROWS:std::sync::OnceLock<BTreeMap<String,Gate>>=std::sync::OnceLock::new();
    ROWS.get_or_init(||{
        let mut rows=BTreeMap::new();
        if let Ok(book)=crate::formal_bootstrap::navy::catalogue(){
            for r in book.routes.values().filter(|r|r.sea_zones.iter().any(|s|s=="suez")){
                rows.insert(r.id.clone(),Gate::Suez);
            }
        }
        for id in ["sea:110","sea:113"] {rows.insert(id.into(),Gate::Suez);}
        rows.insert("sea:canal:hamburg_kiel".into(),Gate::Kiel);
        rows
    })
}
fn passage(leg:&RouteLeg)->Option<Gate>{
    if leg.mode!=TransportMode::Shipping{return None}
    passages().get(&leg.segment_id).copied()
}
#[derive(Clone,Copy,Default,Serialize,Deserialize)]
#[serde(default)]
pub(super) struct Through { day:i64, sailings:u32, tonnes:u32 }
impl Through {
    pub(super) fn valid(&self,i:usize,now:i64)->bool{
        let (ships,tons)=if i==0{Gate::Suez}else{Gate::Kiel}.limits();
        (0..=now/MINUTES_PER_DAY).contains(&self.day) && self.sailings<=ships && self.tonnes<=tons
            && (self.sailings==0)==(self.tonnes==0)
    }
    fn record(&mut self, day:i64,load:u32){
        if self.day!=day {*self=Self{day,..Default::default()};}
        self.sailings+=1;self.tonnes+=load;
    }
}
impl Operations {
    pub(super) fn board_gate(through:&mut [Through;2], r:&Reservation) {
        if r.plan.freight_gates {
            if let Some(g)=passage(&r.plan.route.legs[r.leg]){
                through[g.index()].record(r.plan.windows[r.leg].starts/MINUTES_PER_DAY,r.plan.load);
            }
        }
    }
    pub(super) fn undo_instant_gate(through:&mut [Through;2],r:&Reservation,now:i64){
        if r.plan.freight_gates && r.status==Status::Moving && r.plan.windows[r.leg].starts==now {
            if let Some(g)=passage(&r.plan.route.legs[r.leg]){
                let row=&mut through[g.index()];
                if row.day==now/MINUTES_PER_DAY {row.sailings=row.sailings.saturating_sub(1);row.tonnes=row.tonnes.saturating_sub(r.plan.load);}
            }
        }
    }
    /// Settlement of a stopped cargo pays only its completed passages.
    pub(crate) fn pay_completed_canal_dues(&self, ledger:&mut Ledger, id:u64, carrier:&str,
        minute:i64) -> io::Result<()> {
        let r = self.state.reservations.get(&id).ok_or_else(||invalid("运河凭证缺少运输预约。"))?;
        r.plan.pay_canal_prefix(ledger, id, carrier, minute, r.leg)
    }

    pub(super) fn gate_window(&self, leg:&RouteLeg,start:i64,load:u32)->Option<i64>{
        let Some(g)=passage(leg) else{return Some(start)};
        let (ships,tons)=g.limits();
        if load>tons{return None}
        let day=start/MINUTES_PER_DAY;
        let used=self.state.canal_passages[g.index()];
        let (mut n,mut t)=if used.day==day {(used.sailings,used.tonnes)}else{(0,0)};
        // Only index reservations on the few mapped canal corridors, not all world traffic.
        for (edge,gate) in passages(){
            if *gate!=g{continue}
            for &(id,i) in self.occupied.get(edge).into_iter().flatten(){
                let r=&self.state.reservations[&id];
                if r.plan.freight_gates && r.occupies(i) && !(r.leg==i && r.status.aboard())
                    && r.plan.windows[i].starts/MINUTES_PER_DAY==day {
                    n=n.saturating_add(1); t=t.saturating_add(r.plan.load);
                }
            }
        }
        if n<ships && load<=tons.saturating_sub(t){Some(start)}
        else{day.checked_add(1)?.checked_mul(MINUTES_PER_DAY)}
    }
}
impl Plan {
    pub(super) fn gate_due(&self,i:usize)->i64{
        if self.freight_gates {passage(&self.route.legs[i]).map_or(0,|g|g.dues(self.load))}else{0}
    }
    pub(crate) fn canal_dues_allowed(&self,ledger:&Ledger,can_pay:bool)->bool{
        if !self.freight_gates{return true}
        let mut amounts=[0i64;2];
        for leg in &self.route.legs {
            if let Some(g)=passage(leg){amounts[g.index()]=amounts[g.index()].saturating_add(g.dues(self.load));}
        }
        [Gate::Suez,Gate::Kiel].into_iter().all(|g|amounts[g.index()]==0 || (can_pay &&
            ledger.default_account(g.operator()).and_then(|a|ledger.room_for_receipt(a.account_id)).is_some_and(|room|room>=amounts[g.index()])))
    }
    pub(crate) fn pay_canal_dues(&self,ledger:&mut Ledger,id:u64,carrier:&str,minute:i64)->io::Result<()>{
        self.pay_canal_prefix(ledger,id,carrier,minute,self.route.legs.len())
    }

    fn pay_canal_prefix(&self,ledger:&mut Ledger,id:u64,carrier:&str,minute:i64,completed:usize)->io::Result<()>{
        if !self.freight_gates{return Ok(())}
        for (i,leg) in self.route.legs.iter().enumerate().take(completed){
            let Some(g)=passage(leg) else{continue};
            let target=ledger.default_account(g.operator()).ok_or_else(||invalid("运河经营账户未登记。"))?.account_id.to_owned();
            let amount=g.dues(self.load); let key=format!("canal:{id}:{i}");
            if target!=carrier && !ledger.has_payment(&key,carrier,&target,amount,"service_fee",&leg.segment_id){
                ledger.transfer(&key,carrier,&target,amount,minute,"service_fee",&leg.segment_id)?;
            }
        }
        Ok(())
    }
}

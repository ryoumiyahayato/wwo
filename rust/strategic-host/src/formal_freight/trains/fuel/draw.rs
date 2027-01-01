use super::*;

#[derive(Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub(in crate::formal_bootstrap) struct Draw{
    // (actual delivery ticket, previous metered kg, this working kg).
    parts:Vec<(u64,i64,i64)>,
    pub(in crate::formal_bootstrap) price:i64,
    pub(in crate::formal_bootstrap) earlier:i64,
}
impl Draw{
    pub(in crate::formal_bootstrap) fn kg(&self)->i64{self.parts.iter().map(|p|p.2).sum()}
    pub(in crate::formal_bootstrap) fn minutes(&self)->i64{(self.kg()+79)/80}
    pub(in crate::formal_bootstrap) fn stamp(&self)->String{
        let mut mark=format!("oil:{}:{}",self.earlier,self.price);
        for (t,start,n) in &self.parts{mark.push_str(&format!(":{t}/{start}/{n}"));}
        mark
    }
}
fn portion(q:&Bid,start:i64,n:i64)->i64{
    // Difference of cumulative amounts: the last draw takes the remainder.
    let to=|kg|((i128::from(q.invoice())*i128::from(kg))/i128::from(OUTPUT)) as i64;
    to(start+n)-to(start)
}
impl Fuel{
    pub(in crate::formal_bootstrap) fn clean_draw(&self,d:&Draw,l:&Ledger)->bool{
        d.parts.iter().all(|&(t,_,_)|self.lots.get(&t).is_some_and(|lot|lot.bid.clear(t,l)
            && !l.disputed(&format!("oil-unload:{t}:wage"))))
    }
    pub(in crate::formal_bootstrap) fn draw(&self,owner:&str,coal:i64,day:i64,l:&Ledger)->Option<Draw>{
        let mut need=diesel_kg(coal)?;
        if saving(coal,need)<=0{return None}
        let mut d=Draw{parts:Vec::new(),price:0,earlier:0};
        for (&t,lot) in &self.lots{
            if lot.bid.customer!=owner || lot.spent>=OUTPUT || lot.unloaded.is_none_or(|(at,_)|at>=day)
                || !lot.bid.clear(t,l) || l.disputed(&format!("oil-unload:{t}:wage")){continue}
            let n=need.min(OUTPUT-lot.spent);
            d.parts.push((t,lot.spent,n));
            d.price+=portion(&lot.bid,lot.spent,n);
            need-=n;
            if need==0{return Some(d)}
        }
        None
    }
    pub(in crate::formal_bootstrap) fn consume(&mut self,t:u64,d:&Draw,wage:&str){
        for &(id,start,n) in &d.parts{
            let l=self.lots.get_mut(&id).expect("accepted sealed oil lot");
            l.spent=start+n;
            l.draws.push((t,n,wage.into()));
        }
    }
}
impl InitialWorld{
    pub(in crate::formal_bootstrap) fn validate_metered_oil(&self)->io::Result<()>{
        let b=&self.freight.trains;
        let f=&b.fuel;
        for (&id,lot) in &f.lots{
            let mut spent=0;
            let mut previous=id;
            for &(t,n,ref key) in &lot.draws{
                if t<=previous || !(1..=OUTPUT-spent).contains(&n){return Err(invalid("柴电油票重复或超领"))}
                if let Some(r)=b.runs.get(&t){
                    if r.owner!=lot.bid.customer || &r.ids(t)[2]!=key || r.diesel.as_ref().is_none_or(|d|!d.parts.contains(&(id,spent,n))){
                        return Err(invalid("领油单与在册机车不符"))
                    }
                }else{
                    let e=&b.engines[&lot.bid.customer];
                    if self.ledger.payment_party(key,true)!=Some(e.firm.as_str()) || !key.starts_with(&format!("express:{t}:"))
                        || !key.contains(&format!(":{id}/{spent}/{n}:")) || !key.ends_with(":wage"){
                        return Err(invalid("领油缺原车班付款"))
                    }
                }
                spent+=n;
                previous=t;
            }
            if lot.spent!=spent{return Err(invalid("机车罐余量不符"))}
        }
        for (&t,r) in &b.runs{
            if r.authorization.as_ref().is_some_and(|a|a.diesel!=r.diesel.is_some()){return Err(invalid("专班签令机型不符"))}
            let Some(d)=&r.diesel else{continue};
            if d.parts.len()>STORE as usize{return Err(invalid("机车油票过多"))}
            let mut total=0;
            let mut price=0i64;
            let mut prior=0;
            for &(id,start,n) in &d.parts{
                let lot=f.lots.get(&id).ok_or_else(||invalid("机车油票缺失"))?;
                if id<=prior || !(0..OUTPUT).contains(&start) || !(1..=OUTPUT-start).contains(&n)
                    || lot.bid.customer!=r.owner || lot.unloaded.is_none_or(|(at,_)|at>=r.day)
                    || !lot.draws.iter().any(|row|row.0==t && row.1==n){return Err(invalid("机车用油与到货单不符"))}
                total+=n;
                price=price.checked_add(portion(&lot.bid,start,n)).ok_or_else(||invalid("超额油款"))?;
                prior=id;
            }
            if !self.installed_diesel_before(&r.owner,r.day)
                || diesel_kg(r.coal)!=Some(total) || price!=d.price || !(1..=480).contains(&d.earlier)
                || saving(r.coal,total)<=0{return Err(invalid("柴电车班工时或领油成本不符"))}
        }
        Ok(())
    }
}

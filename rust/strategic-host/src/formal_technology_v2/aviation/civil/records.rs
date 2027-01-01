use super::*;
pub(in super::super) struct Posting{
    pub id:String,pub from:String,pub to:String,pub amount:i64,pub kind:&'static str,pub reference:String,
}
impl Posting{
    pub(in super::super) fn leg(&self)->PaymentLeg<'_>{
        PaymentLeg{id:&self.id,from:&self.from,to:&self.to,amount:self.amount,kind:self.kind,reference:&self.reference}
    }
}
impl Detail{
    pub(in super::super) fn postings(&self,w:&InitialWorld,b:&str,t:Task,treasury:&str)->io::Result<Vec<Posting>>{
        let mut out=Vec::new();
        if self.wage(t)>0{
            out.push(Posting{id:format!("{b}:ground"),from:treasury.into(),
                to:w.ledger.opening_class_account(&self.dest.ground.center,0)?,amount:self.wage(t),kind:"wage",reference:self.reference(t)});
        }
        for (i,a) in self.bags.iter().enumerate(){
            out.push(Posting{id:format!("{b}:post:{i}"),from:a.payer.clone(),to:treasury.into(),amount:a.fee,
                kind:"transport_fare",reference:a.reference()});
            out.push(Posting{id:format!("{b}:copy:{i}"),from:a.payer.clone(),to:a.publisher.clone(),amount:a.price,
                kind:"asset_trade",reference:format!("organization_transfer:{}",a.reader_org)});
        }
        Ok(out)
    }
    pub(in super::super) fn valid(&self,w:&InitialWorld,f:&Field,j:Job,day:i64,rate:i64)->io::Result<bool>{
        let d=&self.dest;
        let s=&f.site;
        let g=&d.ground;
        let tech=|id|w.technology_known_by(&s.owner,id,day-1);
        if !f.valid_step(j,d,day) || !tech(MAIL) || !tech("railway_post") || g.owner!=s.owner || g.d==s.d
            || g.pool.is_empty() || g.works!=s.works || g.center==s.center || g.petrol!=s.petrol
            || !w.macro_economy.markets().values().any(|m|m.id==g.market)
            || !matches!(j.ground()[3],0) && !(1..=1_000_000).contains(&self.rate)
            || j.ground()[3]==0 && self.rate!=0 || !(1..=180).contains(&d.km)
            || d.km!=distance_km(site::point(s.strip[0]),site::point(g.strip[0])).ceil() as u16
            || j.flights()>0 && (!s.flyable(day) || !g.flyable(day))
            || (self.leave,self.land,self.back)!=route::timing(j,d.km,day)
            || matches!(j,Plot(_)|Check(_)|File) && (!tech(NAV) || !tech("triangulation_mapping"))
            || matches!(j,Tower(_)|Build(2,_)|Run(2,_)) && !tech(CONTROL)
            || j==Select && w.air_strip(&format!("market:center:{}",d.place),g.d)?!=Some(g.strip){return Ok(false);}
        let n=self.bags.len();
        if !(match j{Run(1,_)=>(1..=2).contains(&n),Run(2,_)=>(3..=4).contains(&n),_=>n==0}){return Ok(false);}
        let mut unique=BTreeSet::new();
        let mut subscriptions=BTreeSet::new();
        let b=s.batch(day);
        let payer=format!("account:treasury:{}",s.owner);
        if self.bags.iter().any(|a|a.issue<0 || !(DAY..7*DAY).contains(&(day*DAY-a.issue))
            || !unique.insert((a.publication,a.issue,a.offset)) || !subscriptions.insert(&a.reader_org)
            || a.price<=0 || a.fee!=rate || a.address!=d.place || a.offset<=0 || a.reader.is_empty() || a.signer.is_empty()
            || w.ledger.payment_minute(&a.print_receipt())!=Some(a.issue)){return Ok(false);}
        Ok(self.postings(w,&b,Civil(j),&payer)?.into_iter().all(|v|
            w.ledger.payment_minute(&v.id)==Some(day*DAY) && w.ledger.has_payment(&v.id,&v.from,&v.to,v.amount,v.kind,&v.reference)))
    }
}
impl InitialWorld{
    pub(in crate::formal_bootstrap) fn active_air_copies(&self)->impl Iterator<Item=(&MailBag,&str,String)>+'_{
        let now=self.clock.snapshot().total_minutes;
        self.technology_v2.air.fields.values().flat_map(move |f|{
            f.log.iter().rev().take_while(move|w|w.day*DAY>now-7*DAY).flat_map(move |w|{
                w.civil.iter().flat_map(move|v|v.bags.iter()).filter(move|a|a.issue<=now && now-a.issue<7*DAY)
                    .map(move|a|(a,f.site.center.strip_prefix("market:center:").unwrap_or(""),f.site.batch(w.day)))
            })
        }).chain(self.active_foreign_copies())
    }
    pub(in crate::formal_bootstrap) fn current_air_copy(&self,id:&str)->Option<(&MailBag,String,usize)>{
        let now=self.clock.snapshot().total_minutes;
        self.technology_v2.air.fields.values().find_map(|f|{
            f.log.iter().rev().take_while(|w|w.day*DAY>now-7*DAY).find_map(|w|{
                let v=w.civil.as_ref()?;
                if v.land>now{return None;}
                let (i,a)=v.bags.iter().enumerate().find(|(_,a)|a.reader_org==id && a.issue<=now && now-a.issue<7*DAY)?;
                Some((a,f.site.batch(w.day),i))
            })
        }).or_else(||self.current_foreign_copy(id))
    }
}

//! The original outfit and premiere are common to the whole catalogue.
//! A follow-up cannot take a second copy of a prior reel's journey.
use super::*;

#[derive(Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Release{
    pub(super) closed:i64,
    news:Option<newsreel::Footage>,
    trip:Option<Trip>,
    dispatch:Option<dispatch::Dispatch>,
    show:Option<Show>,
}
#[derive(Clone,Copy)]
pub(super) struct Edition<'a>{
    pub(super) news:Option<&'a newsreel::Footage>,
    pub(super) trip:Option<&'a Trip>,
    pub(super) dispatch:Option<&'a dispatch::Dispatch>,
    pub(super) show:Option<&'a Show>,
    pub(super) booked:Option<&'a Order>,
    pub(super) closed:Option<i64>,
}
impl Reel{
    pub(super) fn editions(&self)->impl Iterator<Item=Edition<'_>>{
        self.catalogue.iter().map(|r|Edition{news:r.news.as_ref(),trip:r.trip.as_ref(),dispatch:r.dispatch.as_ref(),
            show:r.show.as_ref(),booked:None,closed:Some(r.closed)}).chain(std::iter::once(Edition{
                news:self.news.as_ref(),trip:self.trip.as_ref(),dispatch:self.dispatch.as_ref(),
                show:self.shows.get(1),booked:self.booked.as_ref().filter(|_|!self.shows.is_empty()),closed:None}))
    }
    pub(super) fn not_before(&self)->i64{
        self.catalogue.last().map_or_else(||self.shows.first().map_or(0,|s|s.order.close()),|s|s.closed)
    }
    pub(super) fn finish_edition(&mut self,now:i64){
        let show=if self.shows.len()==2{self.shows.pop()}else{None};
        self.catalogue.push(Release{closed:now,news:self.news.take(),trip:self.trip.take(),dispatch:self.dispatch.take(),show});
    }
    fn settled(&self,now:i64)->bool{
        if self.shows.is_empty() || self.booked.is_some() || now<=self.not_before(){return false;}
        if let Some(d)=&self.dispatch{
            if !d.closed(){return false;}
            if self.shows.len()==1{return now>=d.sent+ISSUE_INTERVAL;}
        }
        if let Some(s)=self.shows.get(1){return s.order.close()+ISSUE_INTERVAL<=now;}
        if let Some(t)=&self.trip{return t.arrival+ISSUE_INTERVAL<=now;}
        self.news.as_ref().is_some_and(|n|n.can_shelve(now))
    }
}
impl InitialWorld{
    pub(super) fn archive_option(&self,id:&str)->Option<(String,String)>{
        let x=self.character_actions.reels.get(id)?;
        let now=self.clock.snapshot().total_minutes;
        if x.operator!=self.player || !self.operator_here(id,&x.operator,&x.home)
            || !x.settled(now) || x.studio_material(){return None;}
        Some((format!("shelve:{id}:{}:{now}",x.catalogue.len()),
            "封存本卷及其原票 · 不退款，不重售；保留器械和首映，下卷须另买片基、签拍并冲印".into()))
    }
    pub(super) fn sign_archive(&mut self,id:&str,key:&str)->io::Result<()>{
        if self.archive_option(id).is_none_or(|(k,_)|k!=key){return Err(invalid("不能封存仍在执行的拷贝"));}
        self.character_actions.reels.get_mut(id).unwrap().finish_edition(self.clock.snapshot().total_minutes);
        Ok(())
    }
    pub(in crate::formal_bootstrap) fn repeat_film_bid(&self,id:&str)->Option<i64>{
        let now=self.clock.snapshot().total_minutes;
        let x=self.character_actions.reels.get(id)?;
        if !x.funded || !x.studio_material() || !x.settled(now) || x.dispatch.is_none(){return None;}
        SHOPS[2..5].iter().try_fold(0i64,|total,(g,n,_)|total.checked_add(self.film_cost(&x.home,now,g,*n)?.price))
    }
    pub(super) fn renew_studio(&mut self,now:i64){
        let eligible=self.character_actions.reels.iter().filter_map(|(id,x)|{
            let last=x.shows.get(1).map_or(x.dispatch.as_ref()?.sent+ISSUE_INTERVAL,|s|s.order.close());
            if x.operator==self.player || !x.funded || !x.studio_material()
                || !x.settled(now) || !self.operator_here(id,&x.operator,&x.home)
                || now-last<28*MINUTES_PER_DAY{return None;}
            if self.active_coordinator(id)?!=x.operator || !x.paid(id,self){return None;}
            let budget=if x.catalogue.is_empty(){self.approved_member_target(id,"film_series")?.limit(self.exchange_cap(id)?)}else{self.exchange_cap(id)?};
            if self.repeat_film_bid(id)?>budget{return None;}
            // Pre-stock one unexposed reel. close_studios only buys lot zero
            // when no stock exists. It waits at lot one for the actual event.
            Some(id.clone())
        }).collect::<Vec<_>>();
        for id in eligible{self.character_actions.reels.get_mut(&id).unwrap().finish_edition(now);}
    }
}

impl Edition<'_>{
    pub(super) fn story(&self,w:&InitialWorld,id:&str,x:&Reel)->Option<String>{
        let paid=if let Some(d)=self.dispatch{
            (!w.ledger.disputed(&d.receipt())).then_some(d.sent)?
        }else{
            let k=format!("transport:fare:{}",self.trip?.id);
            if w.ledger.disputed(&k){return None;}
            w.ledger.payment_minute(&k)?
        };
        w.edition_story(id,x,self.news?,paid)
    }
}
impl Reel{
    pub(super) fn screenings(&self)->impl Iterator<Item=(&Show,Option<Edition<'_>>)>{
        self.shows.first().map(|s|(s,None)).into_iter()
            .chain(self.editions().filter_map(|e|Some((e.show?,Some(e)))))
    }
}

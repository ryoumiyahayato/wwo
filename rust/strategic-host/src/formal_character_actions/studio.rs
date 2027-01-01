//! Funded production. The member vote covers a single institutional
//! print. A person who purchased private stock cannot be opted in later.
use super::*;
pub(super) const PROGRAM:&str="film_exchange";

impl InitialWorld{
    pub(in crate::formal_bootstrap) fn studio_bid(&self,id:&str)->Option<i64>{
        let now=self.clock.snapshot().total_minutes;
        if crate::calendar::date_at_day(now/MINUTES_PER_DAY).0<1910{return None;}
        let x=self.character_actions.reels.get(id)?;
        if !x.funded || x.trip.is_some() || x.dispatch.is_some() || x.shows.len()!=1 || !x.paid(id,self)
            || self.active_coordinator(id)?!=x.operator || !self.operator_here(id,&x.operator,&x.home){return None;}
        SHOPS[2..5].iter().try_fold(0i64,|v,(g,n,_)|v.checked_add(self.film_cost(&x.home,now,g,*n)?.price))
    }
    pub(in crate::formal_bootstrap) fn exchange_cap(&self,id:&str)->Option<i64>{
        let cap=self.film_cap(id)?;
        let base=self.approved_member_target(id,PROGRAM)?.limit(cap);
        if self.character_actions.reels.get(id).is_some_and(|x|!x.catalogue.is_empty()){
            return Some(self.approved_member_target(id,"film_series")?.limit(base));
        }
        Some(base)
    }
    pub(in crate::formal_bootstrap::character_actions::reading::cinema) fn close_studios(&mut self,minute:i64,
        worked:&BTreeMap<String,String>,actions:&BTreeMap<String,i64>,plan:&mut Evening,lesson:bool){
        if crate::calendar::date_at_day(minute/MINUTES_PER_DAY).0<1910{return;}
        let ids=self.character_actions.reels.iter().filter(|(id,x)|x.funded && x.shows.len()==1 && x.trip.is_none()
            && x.dispatch.is_none() && x.operator!=self.player && self.approved_member_target(id,PROGRAM).is_some())
            .map(|(id,_)|id.clone()).collect::<Vec<_>>();
        for id in ids{
            let Some(x)=self.camera_ready(&id,minute-1) else{continue};
            let who=x.operator.clone();
            let Some(cap)=self.exchange_cap(&id) else{continue};
            if cap<=0 || !self.scene_permitted(&id,x) || self.active_coordinator(&id)!=Some(&*who)
                || !self.free_press_shift(&who,minute,worked,actions,&plan.occupied,lesson)
                || x.news.as_ref().is_some_and(|n|!n.funded || n.request.is_some()){continue;}
            let i=x.news.as_ref().map_or(0,|n|n.lots.len());
            if i==3{
                if x.news.as_ref().and_then(|n|n.event.as_ref()).is_none_or(|e|!e.valid(self)){continue;}
                self.dispatch_print(&id,minute,cap);
                continue;
            }
            if i==0 && self.studio_bid(&id).is_none_or(|price|price>cap){continue;}
            let home=x.home.clone();
            if i==1 && x.news.as_ref().is_some_and(|n|n.event.is_none()){
                let at=minute-HOUR;
                if self.record_assigned_scene(&id,minute,cap){
                    plan.occupied.insert(who,HOUR);
                }else if let Some((receipt,caption))=self.road_opening_report(&home,at/MINUTES_PER_DAY,None,true).into_iter().next(){
                    self.character_actions.reels.get_mut(&id).unwrap().news.as_mut().unwrap().event=Some(Event::Road{minute:at,receipt,caption});
                    plan.occupied.insert(who,HOUR);
                }else if let Some(req)=self.character_actions.reels.keys().find_map(|owner|{
                    let session=self.permitted_opening(&id,owner,minute)?;
                    Some(Request{owner:owner.clone(),session,signed:minute})
                }){
                    self.character_actions.reels.get_mut(&id).unwrap().news.as_mut().unwrap().request=Some(req);
                }
                continue;
            }
            if i>0 && (!self.technology_known_by(&id,x.news.as_ref().unwrap().topic(),minute/MINUTES_PER_DAY-1)
                || x.news.as_ref().and_then(|n|n.event.as_ref()).is_none_or(|e|!e.valid(self))){continue;}
            let (good,q,_)=SHOPS[i+2];
            let Some(c)=self.film_cost(&home,minute,good,q).filter(|c|c.price<=cap) else{continue};
            let Some(wallet)=self.organization_fund(&id).map(|f|f.account_id.to_owned()) else{continue};
            let blank=Footage::default();
            let key=x.news.as_ref().unwrap_or(&blank).lot_id(&id,&who,i,&c);
            if self.pay_film_material(&home,&c,&wallet,&key,i+2).is_ok(){
                let n=self.character_actions.reels.get_mut(&id).unwrap().news.get_or_insert_with(Footage::default);
                n.funded=true;
                n.lots.push(c);
                plan.occupied.insert(who,HOUR);
            }
        }
    }
}

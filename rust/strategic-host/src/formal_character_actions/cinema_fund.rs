use super::*;

// Never pay a coordinator from a member's wallet. Only disposable funds
// under a separate session vote may purchase a workshop lot or a show.
impl InitialWorld{
    pub(in crate::formal_bootstrap) fn film_opening_candidate(&self,id:&str)->bool{
        self.character_actions.reels.get(id).is_some_and(|x|x.funded && x.shows.is_empty()
            && self.character_actions.reels.iter().any(|(other,y)|other!=id && y.home==x.home && y.shows.len()==1 && y.trip.is_none()))
    }
    pub(in crate::formal_bootstrap) fn film_cap(&self,id:&str)->Option<i64>{
        let (_,_,net)=self.civic_research_surplus(id)?;
        if !self.organization(id)?.kind.is_civic(){return None;}
        Some(self.approved_member_target(id,"film_sessions")?.limit(net))
    }
    fn cinema_partner(&self,id:&str,place:&str,who:&str,at:i64)->Option<String>{
        self.character_actions.readings.keys().find(|h|{
            if h.as_str()==id{return false;}
            self.cinema_room(h,who,at).is_some_and(|(_,site,officer)|site==place && officer!=who
                && !self.audience_for(h,who,place).is_empty()
                && self.organization_fund(h).zip(self.organization_fund(id)).is_some_and(|(a,b)|a.denomination==b.denomination))
        }).cloned()
    }
    pub(in crate::formal_bootstrap) fn film_plan_price(&self,id:&str)->Option<i64>{
        let now=self.clock.snapshot().total_minutes;
        let who=self.active_coordinator(id)?;
        if !self.organization(id)?.kind.is_civic() || self.character_actions.reels.contains_key(id){return None;}
        let (r,place,_)=self.cinema_room(id,who,now)?;
        if !self.operator_here(id,who,place) || !self.character.system.can_read(who,
            self.character.system.language(&self.reading_at(id,now)?.1.editor)?){return None;}
        let host=self.cinema_partner(id,place,who,now)?;
        let rent=self.work_opening.entry_jobs_at(place).map(|j|j.wage_per_hour).filter(|n|*n>0).min()?;
        let show=rent.checked_add(self.reading_at(&host,now)?.0.price)?.checked_add(self.film_cost(place,now,"kerosene",1)?.price)?;
        if r.copies<=0{return None;}
        SHOPS.iter().try_fold(show,|n,(good,q,_)|n.checked_add(self.film_cost(place,now,good,*q)?.price))
    }
    pub(super) fn fund_cinema(&mut self,minute:i64,worked:&BTreeMap<String,String>,actions:&BTreeMap<String,i64>,plan:&mut Evening,lesson:bool){
        let ids=self.character_actions.readings.keys().filter(|id|self.approved_member_target(id,"film_sessions").is_some())
            .cloned().collect::<Vec<_>>();
        for id in ids{
            let Some(who)=self.active_coordinator(&id).map(str::to_owned) else{continue};
            if who==self.player || !self.free_press_shift(&who,minute,worked,actions,&plan.occupied,lesson)
                || self.character_actions.reels.values().any(|x|x.operator==who && x.booked.is_some()){continue;}
            let Some(cap)=self.film_cap(&id) else{continue};
            let Some((_,place,_))=self.cinema_room(&id,&who,minute-1) else{continue};
            if !self.operator_here(&id,&who,place) || !self.reading_at(&id,minute-1).and_then(|(_,p)|
                self.character.system.language(&p.editor)).is_some_and(|lang|self.character.system.can_read(&who,lang)){continue;}
            let place=place.to_owned();
            let i=if let Some(x)=self.character_actions.reels.get(&id){
                if !x.funded || x.operator!=who || x.home!=place || !x.paid(&id,self) || !x.shows.is_empty(){continue;}
                x.steps.len()
            }else{
                if self.film_plan_price(&id).is_none_or(|cost|cost>cap){continue;}
                0
            };
            if i==SHOPS.len(){
                if !self.technology_known_by(&id,TOPIC,minute/MINUTES_PER_DAY){continue;}
                let order=self.character_actions.readings.keys().find_map(|h|self.screen_order(&id,h,minute));
                if let Some(mut o)=order{
                    o.open=self.approved_member_target(&id,"film_opening").is_some_and(|t|t.scheduled(1,minute/MINUTES_PER_DAY)>0);
                    self.character_actions.reels.get_mut(&id).unwrap().booked=Some(o);
                }
                continue;
            }
            let (good,n,_)=SHOPS[i];
            let Some(c)=self.film_cost(&place,minute,good,n).filter(|c|c.price<=cap) else{continue};
            let Some(fund)=self.organization_fund(&id).map(|a|a.account_id.to_owned()) else{continue};
            if self.buy_film_lot(&id,&who,place,i,c,&fund,true).is_ok(){plan.occupied.insert(who,HOUR);}
        }
    }
}

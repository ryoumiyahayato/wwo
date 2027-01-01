//! Only an approved newsroom may spend its own surplus for on-site notes.
//! The shift ends at settlement. Its subject must already exist at 23:00.
use super::*;
const ASSIGNMENT:&str="film_location";
impl InitialWorld{
    fn available_scene(&self,id:&str,x:&Reel,at:i64,price_at:i64)->Option<Location>{
        let day=at/MINUTES_PER_DAY;
        let year=crate::calendar::date_at_day(day).0;
        if year<1935 || !x.funded || x.operator==self.player
            || self.active_coordinator(id)?!=x.operator || !self.operator_here(id,&x.operator,&x.home){return None;}
        let stock=self.film_cost(&x.home,price_at,"paper",1)?;
        let fresh=|s:&Location|s.clean(self) && !x.editions().any(|e|e.news.and_then(|n|n.event.as_ref())
            .is_some_and(|event|event.receipt()==s.source()));
        if year>=1945{
            if let Some(subject)=self.housing_shot(x,day){
                let scene=Location{stock:stock.clone(),subject};
                if fresh(&scene) && scene.rent_reconciles(self,&x.home)
                    && scene.tickets(id,&x.operator).iter().skip(1).all(|k|self.ledger.payment_minute(k).is_some_and(|m|m<=at)){
                    return Some(scene);
                }
            }
        }
        if !self.technology_known_by(id,NEWS,day){return None;}
        self.road_shift_scenes(&x.home,day,None).into_iter().map(|(wage,caption)|
            Location{stock:stock.clone(),subject:Subject::Construction{wage,caption}}).find(fresh)
    }
    pub(in crate::formal_bootstrap) fn field_film_quote(&self,id:&str)->Option<i64>{
        let x=self.character_actions.reels.get(id)?;
        let now=self.clock.snapshot().total_minutes;
        if x.shows.is_empty() || !x.paid(id,self) || self.exchange_cap(id)?<=0{return None;}
        Some(self.available_scene(id,x,now,now)?.stock.price)
    }
    pub(in crate::formal_bootstrap::character_actions::reading::cinema) fn scene_permitted(&self,id:&str,x:&Reel)->bool{
        !x.news.as_ref().is_some_and(|n|n.funded && matches!(n.event.as_ref(),Some(Event::Location(_))))
            || self.approved_member_target(id,ASSIGNMENT).is_some()
    }
    pub(in crate::formal_bootstrap::character_actions::reading::cinema::newsreel)
    fn record_assigned_scene(&mut self,id:&str,minute:i64,cap:i64)->bool{
        let Some(goal)=self.approved_member_target(id,ASSIGNMENT) else{return false};
        let x=&self.character_actions.reels[id];
        let Some(scene)=self.available_scene(id,x,minute-HOUR,minute) else{return false};
        let Some(wallet)=self.organization_fund(id).map(|a|a.account_id.to_owned()) else{return false};
        let key=scene.batch(id,&x.operator);
        let home=x.home.clone();
        if scene.stock.price>goal.limit(cap) || self.pay_film_material(&home,&scene.stock,&wallet,&key,4).is_err(){return false;}
        self.character_actions.reels.get_mut(id).unwrap().news.as_mut().unwrap().event=Some(Event::Location(scene));
        true
    }
}

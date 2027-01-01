//! Public programme register. The case number is the producer and the
//! signed premiere minute, never a customer's receipt or a private rush.
use super::*;
use crate::formal_bootstrap::council::Measure;
impl InitialWorld{
    pub(in crate::formal_bootstrap) fn announced_premiere(&self,owner:&str,minute:i64)->bool{
        self.character_actions.reels.get(owner).and_then(|x|x.shows.first())
            .is_some_and(|s|s.order.open && s.order.signed==minute && !s.audience.is_empty())
    }
    pub(in crate::formal_bootstrap) fn public_hall(&self,host:&str,before:i64)->bool{
        self.character_actions.reels.values().filter_map(|x|x.shows.first())
            .any(|s|s.order.open && s.order.host==host && s.order.close()/MINUTES_PER_DAY<=before)
    }
    pub(in crate::formal_bootstrap) fn public_screen_practice(&self,gov:&str)->bool{
        self.character_actions.reels.iter().any(|(owner,x)|{
            let Some(s)=x.shows.first() else{return false};
            let o=&s.order;
            let batch=o.key(owner,&x.operator);
            o.open && !s.audience.is_empty() && self.screen_jurisdiction(gov,&o.place)
                && self.organization_operating(owner) && self.organization_operating(&o.host)
                && !self.ledger.disputed(&batch)
                && self.paid_study_sample(gov,o.close(),[format!("{batch}:room"),format!("{batch}:oil")])
        })
    }
    pub(in crate::formal_bootstrap) fn screen_cases(&self,gov:&str)->Vec<Measure>{
        let mut cases=Vec::new();
        let now=self.clock.snapshot().total_minutes;
        // Filter the licensed venues in this jurisdiction once per review.
        let halls=self.character_actions.reels.iter().filter_map(|(company,y)|{
            let h=&y.shows.first()?.order;
            (h.open && self.screen_jurisdiction(gov,&h.place)
                && !self.ledger.disputed(&format!("{}:room",h.key(company,&y.operator)))
                && self.current_reading(&h.host).is_some_and(|(r,p)|r.room && r.copies>=2 && !p.closed && p.place==h.place)
                && self.organization_operating(&h.host) && self.organization(&h.host).is_some_and(|org|org.kind.is_civic())).then_some(h)
        }).collect::<Vec<_>>();
        if halls.is_empty(){return cases;}
        for (owner,x) in &self.character_actions.reels{
            let Some(s)=x.shows.first() else{continue};
            let o=&s.order;
            if !o.open || o.signed/MINUTES_PER_DAY>=self.clock.current_day() || now-o.close()>112*MINUTES_PER_DAY
                || !self.organization_operating(owner) || self.ledger.disputed(&format!("{}:room",o.key(owner,&x.operator))){continue;}
            for h in &halls{
                if h.place==o.place || h.host==o.host || h.host==*owner
                    || self.character_location_at(&h.place).admin_id==self.character_location_at(&o.place).admin_id{continue;}
                let case=Measure::ScreenLimit{owner:owner.clone(),premiere:o.signed,host:h.host.clone()};
                if !cases.contains(&case){cases.push(case);}
            }
        }
        cases
    }
    pub(in crate::formal_bootstrap) fn screen_jurisdiction(&self,gov:&str,place:&str)->bool{
        self.character_location_at(place).admin_id.is_some_and(|d|self.fiscal_district_owner(d)==Some(gov)
            && self.administration().get(d).is_some_and(|a|!a.contested))
    }
    fn print_origin<'a>(&'a self,id:&'a str,x:&'a Reel,ed:series::Edition<'a>)->Option<(&'a str,i64)>{
        let first=&x.shows.first()?.order;
        if let Some(n)=ed.news.filter(|n|n.complete(i64::MAX)){
            if let Some((producer,session))=n.opening_source(){
                let original=self.character_actions.reels.get(producer)?;
                let o=&original.shows.first()?.order;
                return (o.open && o.key(producer,&original.operator)==session).then_some((producer,o.signed));
            }
            return None;
        }
        first.open.then_some((id,first.signed))
    }
    pub(super) fn public_limit(&self,id:&str,x:&Reel,host:&str,place:&str,at:i64)->Option<(String,u64)>{
        if x.shows.is_empty(){return None;}
        let gov=self.fiscal_district_owner(self.character_location_at(place).admin_id?)?;
        if !self.screen_jurisdiction(gov,place){return None;}
        let (producer,signed)=self.print_origin(id,x,x.editions().last()?)?;
        self.screen_rule(gov,producer,signed,host,at/MINUTES_PER_DAY).map(|number|(gov.into(),number))
    }
    pub(super) fn verify_screen_limit(&self,id:&str,x:&Reel,ed:series::Edition<'_>,o:&Order)->bool{
        let Some((gov,rule))=&o.restriction else{return true};
        let Some((owner,stamp))=self.print_origin(id,x,ed) else{return false};
        !o.open && o.seats.is_empty() && o.limit==1
            && self.screen_rule(gov,owner,stamp,&o.host,o.signed/MINUTES_PER_DAY)==Some(*rule)
    }
    pub(in crate::formal_bootstrap) fn restricted_shows(&self,gov:&str,out:&mut crate::formal_bootstrap::tech::Adoption<'_>){
        if !out.has("cultural_censorship"){return;}
        for x in self.character_actions.reels.values(){
            for (s,_) in x.screenings(){
                if s.order.restriction.as_ref().is_some_and(|(g,_)|g==gov){
                    out.used("cultural_censorship",s.order.signed/MINUTES_PER_DAY,s.order.host.as_str(),1,"场仅限会内");
                }
            }
        }
    }
}

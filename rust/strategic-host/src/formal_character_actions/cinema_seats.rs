use super::*;

#[derive(Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Seat{pub(super) person:String,pub(super) signed:i64}

impl Order{
    pub(super) fn seat_key(&self,id:&str,operator:&str,p:&str,minute:i64)->String{
        format!("seat:{}:{p}:{minute}:{}",self.key(id,operator),self.issue.price)
    }
    pub(super) fn personal_gate(&self,id:&str,operator:&str,s:&Seat)->String{
        format!("{}:paid",self.seat_key(id,operator,&s.person,s.signed))
    }
}

impl InitialWorld{
    fn can_buy_seat(&self,p:&str,o:&Order)->bool{
        self.current_place(p)==Some(o.place.as_str()) && self.person_age_years(p).is_ok_and(|a|a>=18)
            && self.personal_signature_available(p) && !self.character_action_busy(p)
            && self.eligible_for_civil_work(p) && !self.on_union_strike(p)
            && self.ledger.default_account(p).is_some_and(|a|a.available>=o.issue.price &&
                self.organization_fund(&o.host).is_some_and(|h|a.denomination==h.denomination))
    }
    pub(super) fn cinema_seat(&self,id:&str)->Option<(String,String)>{
        let x=self.character_actions.reels.get(id)?;
        let o=x.booked.as_ref()?;
        let p=&self.player;
        if p==&x.operator || o.restriction.is_some(){return None;}
        if let Some(s)=o.seats.iter().find(|s|s.person==*p){
            return Some((format!("withdraw:{}",o.seat_key(id,&x.operator,p,s.signed)),
                format!("撤销今晚 {} 自购票 · 尚未扣款",o.host)));
        }
        let now=self.clock.snapshot().total_minutes;
        if !(o.signed..=o.close()-HOUR).contains(&now) || !self.can_buy_seat(p,o)
            || o.seats.len() as i64>=o.issue.copies || self.character_actions.reels.values().any(|r|
                r.booked.as_ref().is_some_and(|b|r.operator==*p || b.seats.iter().any(|s|s.person==*p))){return None;}
        Some((o.seat_key(id,&x.operator,p,now),format!("{TITLE} · {} 23时至午夜 · 本人购票{}分，签后可退订。实到再付，原排班优先",o.host,o.issue.price)))
    }
    pub(super) fn sign_seat(&mut self,id:&str,key:&str)->io::Result<()>{
        if self.cinema_seat(id).is_none_or(|(k,_)|k!=key){return Err(invalid("放映订票已变"));}
        let o=self.character_actions.reels.get_mut(id).unwrap().booked.as_mut().unwrap();
        if key.starts_with("withdraw:"){o.seats.retain(|s|s.person!=self.player);}
        else{o.seats.push(Seat{person:self.player.clone(),signed:self.clock.snapshot().total_minutes});}
        Ok(())
    }
    pub(super) fn admit_buyers(&self,o:&mut Order,minute:i64,worked:&BTreeMap<String,String>,
        actions:&BTreeMap<String,i64>,plan:&Evening,lesson:bool){
        let mut seats=std::mem::take(&mut o.seats);
        seats.retain(|s|self.can_buy_seat(&s.person,o) && self.free_press_shift(&s.person,minute,worked,actions,&plan.occupied,lesson)
            && !self.ledger.personal_receipts(&s.person).take_while(|a|a.minute>=s.signed).any(|a|!a.incoming && a.kind=="transport_fare"));
        o.seats=seats;
    }
}

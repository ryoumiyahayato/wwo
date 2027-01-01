//! A hand-operated touring outfit. The weekly room owns neither the
//! print nor the operator's time. Only the original operator carries it.
use super::*;
use crate::formal_ledger::{Ledger,PaymentLeg,TRANSPORT_ACCOUNT};
use super::evening::Evening;
#[path="cinema_record.rs"]mod record;
#[path="cinema_seats.rs"]mod seats;
use seats::Seat;
#[path="dialogue.rs"]mod dialogue;
#[path="newsreel.rs"]mod newsreel;
#[path="screen_permits.rs"]mod permits;
#[path="film_series.rs"]mod series;
#[path="film_dispatch.rs"]mod dispatch;
#[path="cinema_fund.rs"]mod fund;
fn private(p:&bool)->bool{!*p}
const TOPIC:&str="film_projection";
const HOUR:i64=60;
const TITLE:&str="《末班车前》· 原创默片，学徒赶车途中送还失物";
// Game workshop lots, not a historic bill of materials. One standard
// machine is 3500 kg. Other goods trade in tonnes. Cotton and chemicals
// fund an outsourced short print, including waste. Paper is only packing.
// One reel models the 15–17 m shorts in the Lumière archive (UNESCO).
const SHOPS:[(&str,i64,&str);6]=[
    ("machinery",4,"配装手摇机件 14 公斤"),("glass",2,"装调镜组与灯室 2 公斤"),
    ("raw_cotton",1,"交片基用纤维原料 1 公斤"),("industrial_chemicals",1,"签制 16 米拷贝，交基础化工料 1 公斤"),
    ("paper",1,"分装卷盒及说明页 1 公斤"),("kerosene",1,"实机试映训练，照明油 1 公斤"),
];

#[derive(Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub(in crate::formal_bootstrap::character_actions) struct Reel{
    #[serde(default,skip_serializing_if="Option::is_none")] cast:Option<dialogue::Cast>,
    #[serde(default,skip_serializing_if="Option::is_none")] voice:Option<dialogue::Voice>,
    #[serde(default,skip_serializing_if="private")] funded:bool,
    #[serde(default,skip_serializing_if="Option::is_none")] news:Option<newsreel::Footage>,
    #[serde(default,skip_serializing_if="Option::is_none")] dispatch:Option<dispatch::Dispatch>,
    #[serde(default,skip_serializing_if="Vec::is_empty")] catalogue:Vec<series::Release>,
    operator:String, home:String, steps:Vec<Cost>,
    shows:Vec<Show>, trip:Option<Trip>, booked:Option<Order>,
}
#[derive(Clone,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
struct Cost{minute:i64,market:String,center:String,price:i64}
#[derive(Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
struct Trip{id:u64,arrival:i64,place:String}
#[derive(Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
struct Order{
    signed:i64, host:String, officer:String, place:String, issue:Reading, oil:Cost,
    #[serde(default,skip_serializing_if="Option::is_none")] restriction:Option<(String,u64)>,
    #[serde(default,skip_serializing_if="private")] open:bool,
    rent:i64, limit:i64,
    #[serde(default,skip_serializing_if="Vec::is_empty")] seats:Vec<Seat>,
}
#[derive(Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
struct Show{order:Order,audience:Vec<String>,
    #[serde(default,skip_serializing_if="Option::is_none")] questions:Option<newsreel::montage::Questions>}
impl Cost{
    fn batch(&self,id:&str,actor:&str,i:usize)->String{
        format!("cinema:{id}:{actor}:{i}:{}:{}:{}:{}",self.minute,self.market,self.center,self.price)
    }
}
impl Reel{
    fn ready(&self,now:i64)->bool{self.steps.len()==SHOPS.len() && self.steps.last().is_some_and(|c|c.minute+if self.funded{0}else{HOUR}<=now)}
    fn paid(&self,id:&str,w:&InitialWorld)->bool{
        self.steps.iter().enumerate().all(|(i,c)|!w.ledger.disputed(&format!("{}:goods",c.batch(id,&self.operator,i))))
    }
}
impl Order{
    fn close(&self)->i64{(self.signed/MINUTES_PER_DAY+1)*MINUTES_PER_DAY}
    fn key(&self,id:&str,operator:&str)->String{
        let prefix=self.restriction.as_ref().map_or_else(||if self.open{"public".to_owned()}else{"show".to_owned()},|(g,n)|format!("show:internal:{g}:{n}"));
        format!("cinema:{prefix}:{id}:{operator}:{}:{}:{}:{}:{}:{}:{}:{}:{}",
            self.signed,self.host,self.officer,self.place,self.issue.minute,self.issue.publication,self.rent,self.oil.price,self.limit)
    }
    fn total(&self,n:i64)->Option<i64>{
        self.issue.price.checked_mul(n)?.checked_add(self.rent)?.checked_add(self.oil.price)
    }
}
impl InitialWorld{
    pub(in crate::formal_bootstrap) fn film_work(&self)->impl Iterator<Item=(&str,i64)>{
        self.character_actions.reels.values().flat_map(|r|r.steps.iter().filter(move |_|!r.funded).map(move |c|(r.operator.as_str(),c.minute))
            .chain(r.news.iter().flat_map(move |n|n.work(&r.operator))))
    }
    fn operator_here(&self,id:&str,who:&str,place:&str)->bool{
        self.require_coordinator(id,who).is_ok() && self.organization_operating(id)
            && self.civic_legality(id)==Some(CivicLegality::Legal) && self.current_place(who)==Some(place)
            && self.eligible_for_civil_work(who) && !self.on_union_strike(who)
            && self.person_age_years(who).is_ok_and(|age|age>=18)
            && !self.work.industrial.contains_key(who) && !self.work.dock.contains_key(who)
            && self.work.booking(who).is_none() && !self.character_action_busy(who)
            && (who!=self.player || self.commute_base().is_none() && self.player_day.booking.is_none())
    }
    fn film_cost(&self,place:&str,minute:i64,good:&str,n:i64)->Option<Cost>{
        let unit=self.market_unit_at(place)?;
        let center=self.stock_center(unit,place);
        let market=self.macro_economy.markets().get(unit)?.id.clone();
        let price=self.retail_quote_at(unit,&center,good,n).ok()?.amount_centimes;
        (price>0).then_some(Cost{minute,market,center,price})
    }
    fn reel_step(&self,id:&str)->Option<(usize,Cost)>{
        let now=self.clock.snapshot().total_minutes;
        let place=self.organization(id)?.place.as_str();
        let (r,p)=self.reading_at(id,now)?;
        if !r.room || r.pool.is_none() || self.organization_fund(id).is_none() || p.place!=place || p.closed
            || !self.operator_here(id,&self.player,place) || now%MINUTES_PER_DAY>MINUTES_PER_DAY-HOUR
            || !self.reading_budgets().any(|(x,_)|x==id)
            || self.character_actions.reels.values().any(|x|x.operator==self.player && x.booked.is_some())
            || !self.character.system.can_read(&self.player,self.character.system.language(&p.editor)?){return None;}
        let i=if let Some(x)=self.character_actions.reels.get(id){
            if x.funded || x.home!=place || x.operator!=self.player || !x.paid(id,self){return None;}
            x.steps.len()
        }else{0};
        let &(good,n,_)=SHOPS.get(i)?;
        let c=self.film_cost(place,now,good,n)?;
        (self.ledger.default_account(&self.player)?.available>=c.price).then_some((i,c))
    }
    pub(in crate::formal_bootstrap) fn film_study_site(&self,id:&str)->bool{
        let Some(x)=self.character_actions.reels.get(id) else{return false};
        let now=self.clock.snapshot().total_minutes;
        x.ready(now) && x.paid(id,self) && self.operator_here(id,&x.operator,&x.home)
            && self.character_actions.readings.keys().any(|host|{
                if (host==id)==x.funded{return false;}
                self.cinema_room(host,&x.operator,now).is_some_and(|(r,place,officer)|
                    place==x.home && (officer==x.operator)!=x.funded
                    && self.paid_study_sample(host,r.minute,r.tickets()))
            })
    }
    pub(super) fn cinema_choices(&self,id:&str)->Vec<(String,String)>{
        let mut rows=self.cinema_seat(id).into_iter().collect::<Vec<_>>();
        rows.extend(self.dub_choices(id));
        self.newsreel_choices(id,&mut rows);
        rows.extend(self.archive_option(id));
        if let Some((i,c))=self.reel_step(id){
            rows.push((c.batch(id,&self.player,i),format!("{TITLE} · 自愿签制巡回器械与一卷短片 {}/6 · {}，自付{}，本步一小时，逐步实付不退，未完工不可开映",i+1,SHOPS[i].2,self.local_currency().amount(c.price))));
        }
        let Some(x)=self.character_actions.reels.get(id).filter(|x|x.operator==self.player) else{return rows};
        if let Some(o)=&x.booked {
            rows.push((format!("cancel:{}",o.key(id,&x.operator)),format!("撤回今晚 {} 包场 · 尚未扣款",o.place)));
        }else if (!x.funded || x.trip.is_some()) && self.technology_known_by(id,TOPIC,self.clock.current_day()) && x.shows.len()<2 {
            for host in self.character_actions.readings.keys(){
                if let Some(mut o)=self.screen_order(id,host,self.clock.snapshot().total_minutes){
                    rows.push((o.key(id,&x.operator),format!("{TITLE} · 今晚23时在 {} 包场一小时，自付场租{}分、照明油{}分，按实到每人{}分，至多{}席，总上限{}分。无人到场不付",o.host,o.rent,o.oil.price,o.issue.price,o.limit,o.total(o.limit).unwrap())));
                    if let Some((gov,rule))=&o.restriction{rows.last_mut().unwrap().1.push_str(&format!(" · {gov} 限映案 #{rule}，仅本会会员一席，拒售散票"));}
                    if x.funded{rows.last_mut().unwrap().1=rows.last().unwrap().1.replace("自付场租","从已批本会放映专款支付场租");}
                    if x.shows.is_empty(){
                        o.open=true;
                        rows.push((o.key(id,&x.operator),format!("同场另选 · 许可拍摄开场片名及公布到场总数，包场至多{}分",o.total(o.limit).unwrap())));
                    }else if let Some(story)=self.travelling_story(id,x){
                        rows.last_mut().unwrap().1.push_str(&format!(" · 同票加映现场短片 {story}"));
                    }
                }
            }
        }
        rows
    }
    pub(super) fn sign_cinema(&mut self,id:&str,key:&str)->io::Result<()>{
        if key.starts_with("shelve:"){return self.sign_archive(id,key);}
        let bad=||invalid("巡演授权、原卷、席位或价格有变");
        let now=self.clock.snapshot().total_minutes;
        if ["location:","cut:","roadshot:","filmwork:","shoot:","withdraw:shoot:"].iter().any(|p|key.starts_with(*p)){return self.sign_news(id,key);}
        if key.starts_with("seat:") || key.starts_with("withdraw:"){return self.sign_seat(id,key);}
        if key.starts_with("cancel:cinema:"){
            let x=self.character_actions.reels.get_mut(id).filter(|x|x.operator==self.player).ok_or_else(bad)?;
            if x.booked.as_ref().is_none_or(|o|format!("cancel:{}",o.key(id,&x.operator))!=key){return Err(bad());}
            x.booked=None;
        }else if key.starts_with("cinema:show:") || key.starts_with("cinema:public:"){
            if self.character_actions.reels.get(id).is_none_or(|x|x.operator!=self.player)
                || !self.technology_known_by(id,TOPIC,self.clock.current_day()){return Err(bad());}
            let order=self.character_actions.readings.keys().filter_map(|h|self.screen_order(id,h,now))
                .map(|mut o|{o.open=key.starts_with("cinema:public:");o}).find(|o|o.key(id,&self.player)==key).ok_or_else(bad)?;
            self.character_actions.reels.get_mut(id).ok_or_else(bad)?.booked=Some(order);
        }else{
            let (i,c)=self.reel_step(id).filter(|(i,c)|c.batch(id,&self.player,*i)==key).ok_or_else(bad)?;
            let place=self.player_current_place().ok_or_else(bad)?.to_owned();
            let from=self.ledger.default_account(&self.player).ok_or_else(bad)?.account_id.to_owned();
            self.buy_film_lot(id,&self.player.clone(),place,i,c,&from,false)?;
        }
        Ok(())
    }
    fn buy_film_lot(&mut self,id:&str,actor:&str,place:String,i:usize,c:Cost,from:&str,funded:bool)->io::Result<()>{
        let key=c.batch(id,actor,i);
        self.pay_film_material(&place,&c,from,&key,i)?;
            self.character_actions.reels.entry(id.into()).or_insert_with(||Reel{cast:None,voice:None,catalogue:vec![],dispatch:None,news:None,funded,operator:actor.into(),home:place,
                steps:vec![],shows:vec![],trip:None,booked:None}).steps.push(c);
        Ok(())
    }
    fn pay_film_material(&mut self,place:&str,c:&Cost,from:&str,key:&str,i:usize)->io::Result<()>{
        let bad=||invalid("巡演材料、票款或价格已变");
        let now=c.minute;
            let unit=self.market_unit_at(place).ok_or_else(bad)?.to_owned();
            let (good,n,_)=SHOPS[i];
            let q=self.retail_quote_at(&unit,&c.center,good,n)?;
            if q.amount_centimes!=c.price{return Err(bad());}
            let price=q.unit_centimes;
            let to=Ledger::market_account_id(&c.market);
            let ticket=format!("{key}:goods");
            let leg=PaymentLeg{id:&ticket,from,to:&to,amount:c.price,kind:"goods",reference:good};
            let ledger=&mut self.ledger;
            self.macro_economy.sell_existing_stock(&unit,&c.market,q,price,|_|ledger.with_market_seller(&c.market,
                |b|b.batch_payment(key,&[leg],now,&BTreeMap::new())))?;

        Ok(())
    }
    fn film_wallet(&self,id:&str,x:&Reel)->Option<String>{
        if x.funded{Some(self.organization_fund(id)?.account_id.to_owned())}
        else{Some(self.ledger.default_account(&x.operator)?.account_id.to_owned())}
    }
    fn film_authorized(&self,id:&str,x:&Reel,o:&Order)->bool{
        if x.funded{
            return self.film_cap(id).zip(o.total(o.limit)).is_some_and(|(cap,cost)|cap>=cost)
                && (x.operator!=self.player || x.trip.is_some() || x.dispatch.as_ref().is_some_and(|d|d.signed_original)) && self.active_coordinator(id)==Some(x.operator.as_str());

        }
        true
    }
}

impl InitialWorld{
    // The room's subscription is not the hire charge. The latter buys
    // its own hour at the rate of a local advertised shift. Admission
    // per guest uses the price of one currently paid reading-room copy.
    fn cinema_room(&self,host:&str,operator:&str,at:i64)->Option<(&Reading,&str,&str)>{
        let (r,p)=self.reading_at(host,at)?;
        let officer=self.active_coordinator(host)?;
        if !r.room || r.pool.is_none() || p.closed || !self.organization_operating(host)
            || self.organization(host)?.place!=p.place || self.civic_legality(host)!=Some(CivicLegality::Legal)
            || !self.reading_budgets().any(|(a,_)|a==host) || self.current_place(officer)!=Some(p.place.as_str())
            || officer!=operator && (officer==self.player || self.player_directs(host))
            || r.tickets().iter().any(|t|self.ledger.disputed(t)){return None;}
        self.require_coordinator(host,officer).ok()?;
        Some((r,&p.place,officer))
    }
    fn audience_for(&self,host:&str,operator:&str,place:&str)->Vec<String>{
        self.organization_members(host).into_iter().filter(|m|m.role==OrganizationRole::Member)
            .map(|m|m.person).filter(|&p|p!=operator && p!=self.player && self.current_place(p)==Some(place)
                && self.eligible_for_civil_work(p) && self.person_age_years(p).is_ok_and(|a|a>=18)
                && self.personal_signature_available(p) && !self.on_union_strike(p) && !self.character_action_busy(p)
                && (self.work.booking(p).is_none() || self.work.contract_booking(p).is_some())
                && !self.work.dock.contains_key(p) && !self.work.industrial.contains_key(p))
            .map(str::to_owned).collect()
    }
    fn screen_order(&self,id:&str,host:&str,now:i64)->Option<Order>{
        let x=self.character_actions.reels.get(id)?;
        let who=&x.operator;
        if x.dispatch.is_some() || !x.ready(now) || !x.paid(id,self) || x.shows.len()>=2 || now%MINUTES_PER_DAY>22*HOUR
            || self.character_actions.reels.values().any(|other|other.booked.as_ref().is_some_and(|o|o.host==host || other.operator==*who)){return None;}
        let (r,place,officer)=self.cinema_room(host,who,now)?;
        let close=(now/MINUTES_PER_DAY+1)*MINUTES_PER_DAY;
        if !r.live(close-1) || !self.operator_here(id,who,place){return None;}
        if x.shows.is_empty(){
            if x.home!=place || if x.funded{host==id || officer==who}else{officer!=who || host!=id}{return None;}
        }else{
            let trip=x.trip.as_ref()?;
            if trip.place!=place || trip.arrival>now || self.ledger.disputed(&format!("transport:fare:{}",trip.id)){return None;}
        }
        if x.funded && (id==host || officer==who){return None;}
        let available=if x.funded{self.organization_fund(id)?}else{self.ledger.default_account(who)?};
        let cap=if x.funded{self.film_cap(id)?}else{available.available};
        if self.organization_fund(host)?.denomination!=available.denomination{return None;}
        let rent=self.work_opening.entry_jobs_at(place).map(|j|j.wage_per_hour).filter(|n|*n>0).min()?;
        let oil=self.film_cost(place,close,"kerosene",1)?;
        let limit=r.copies.min((cap.checked_sub(rent)?.checked_sub(oil.price)?)/r.price.max(1));
        if limit<1 || self.audience_for(host,who,place).is_empty(){return None;}
        let restriction=self.public_limit(id,x,host,place,now);
        let limit=if restriction.is_some(){1}else{limit};
        Some(Order{restriction,open:false,signed:now,host:host.into(),officer:officer.into(),place:place.into(),issue:r.clone(),oil,rent,limit,seats:vec![]})
    }
    pub(in crate::formal_bootstrap) fn carry_reel(&mut self,ticket:u64){
        if self.character_actions.reels.is_empty(){return;}
        let Some(plan)=self.transport.plan(ticket) else{return};
        let route=plan.route();
        let Some(account)=self.ledger.default_account(&self.player) else{return};
        let Some(paid)=self.ledger.payment_minute(&format!("transport:fare:{ticket}")) else{return};
        if plan.fare_centimes()<=0 || self.transport.completed(ticket)!=Some(route.to.as_str())
            || self.character_location_at(&route.from).admin_id.is_none()
            || self.character_location_at(&route.to).admin_id.is_none()
            || self.character_location_at(&route.to).admin_id==self.character_location_at(&route.from).admin_id
            || !self.ledger.has_payment(&format!("transport:fare:{ticket}"),account.account_id,TRANSPORT_ACCOUNT,
                plan.fare_centimes(),"transport_fare",&format!("transport:{ticket}")){return;}
        if let Some(x)=self.character_actions.reels.values_mut().find(|x|x.operator==self.player && x.home==route.from
            && !x.studio_material() && x.dispatch.is_none() && x.shows.len()==1 && x.not_before()<=paid && (x.catalogue.is_empty() || x.news.as_ref().is_some_and(|n|n.complete(paid))) && paid<=plan.departure_minute() && x.booked.is_none() && x.trip.is_none()){
            x.trip=Some(Trip{id:ticket,arrival:plan.arrival_minute(),place:route.to.clone()});
        }
    }
    fn audience_now(&self,id:&str,o:&mut Order,minute:i64,worked:&BTreeMap<String,String>,actions:&BTreeMap<String,i64>,
        plan:&Evening,lesson:bool)->Option<Vec<String>>{
        let x=self.character_actions.reels.get(id)?;
        let who=x.projectionist();
        let principal=if let Some(d)=&x.dispatch{
            if !d.matches(o) || !self.dispatch_allowed(id,x,minute-1)
                || self.exchange_cap(id).zip(o.total(o.limit)).is_none_or(|(cap,cost)|cost>cap){return None;}
            o.host.as_str()
        }else{id};
        let (r,place,officer)=self.cinema_room(&o.host,who,minute-1)?;
        if !self.film_authorized(id,x,o) || !self.technology_known_by(id,TOPIC,o.signed/MINUTES_PER_DAY) || o.close()!=minute || place!=o.place || officer!=o.officer || r.order()!=o.issue.order()
            || !self.operator_here(principal,who,place) || !self.free_press_shift(who,minute,worked,actions,&plan.occupied,lesson)
            || !x.paid(id,self) || x.trip.as_ref().is_some_and(|t|self.ledger.disputed(&format!("transport:fare:{}",t.id)))
            || self.gallery_attended(&o.host,r.minute,minute/MINUTES_PER_DAY)
            || self.room_listening(&o.host,minute/MINUTES_PER_DAY-1)>0
            || plan.local_classes.contains_key(&o.host) || !plan.oral.is_empty() && plan.oral.iter().any(|g|g.4==r.publication)
            || plan.sites.get(&o.host).is_some_and(|(_,_,_,c,n)|*n!=[0;2] || c.iter().any(|v|*v>0))
            || self.ledger.personal_receipts(who).take_while(|a|a.minute>=o.signed).any(|a|!a.incoming && a.kind=="transport_fare")
            {return None;}
        let mut guests=self.audience_for(&o.host,who,place);
        guests.retain(|p|!self.character_actions.reels.values().any(|r|r.projectionist()==p && r.booked.is_some()));
        guests.retain(|p|self.free_press_shift(p,minute,worked,actions,&plan.occupied,lesson)
            && !self.ledger.personal_receipts(p).take_while(|a|a.minute>=o.signed).any(|a|!a.incoming && a.kind=="transport_fare"));
        guests.retain(|p|!o.seats.iter().any(|s|s.person==*p));
        guests.sort();guests.dedup();guests.truncate(o.limit as usize);
        o.seats.truncate(o.issue.copies as usize-guests.len());
        guests.extend(o.seats.iter().map(|s|s.person.clone()));
        (!guests.is_empty()).then_some(guests)
    }
    fn pay_screen(&mut self,id:&str,o:&Order,n:i64)->io::Result<()>{
        let bad=||invalid("放映票款、场地或照明油已变");
        let unit=self.market_unit_at(&o.place).ok_or_else(bad)?.to_owned();
        let q=self.retail_quote_at(&unit,&o.oil.center,"kerosene",1)?;
        let price=q.unit_centimes;
        if q.amount_centimes!=o.oil.price{return Err(bad());}
        let actor=&self.character_actions.reels[id].operator;
        let from=self.film_wallet(id,&self.character_actions.reels[id]).ok_or_else(bad)?;
        let room=self.organization_fund(&o.host).ok_or_else(bad)?.account_id.to_owned();
        let seller=Ledger::market_account_id(&o.oil.market);
        let batch=o.key(id,actor);
        let keys=["oil","room","gate"].map(|k|format!("{batch}:{k}"));
        let gate=o.issue.price.checked_mul(n-o.seats.len() as i64).ok_or_else(bad)?;
        let paid=o.seats.iter().map(|s|Some((o.personal_gate(id,actor,s),
            self.ledger.default_account(&s.person)?.account_id.to_owned()))).collect::<Option<Vec<_>>>().ok_or_else(bad)?;
        let mut legs=vec![
            PaymentLeg{id:&keys[0],from:&from,to:&seller,amount:o.oil.price,kind:"goods",reference:&o.oil.center},
            PaymentLeg{id:&keys[1],from:&from,to:&room,amount:o.rent,kind:"lease_rent",reference:&o.host},
        ];
        if gate>0{legs.push(PaymentLeg{id:&keys[2],from:&from,to:&room,amount:gate,kind:"service_fee",reference:TOPIC});}
        for (key,payer) in &paid{legs.push(PaymentLeg{id:key,from:payer,to:&room,amount:o.issue.price,kind:"service_fee",reference:TOPIC});}
        let ledger=&mut self.ledger;
        self.macro_economy.sell_existing_stock(&unit,&o.oil.market,q,price,|_|ledger.with_market_seller(&o.oil.market,
            |b|b.batch_payment(&batch,&legs,o.close(),&BTreeMap::new())))?;
        Ok(())
    }
    pub(in crate::formal_bootstrap) fn close_cinema(&mut self,minute:i64,worked:&BTreeMap<String,String>,
        actions:&BTreeMap<String,i64>,plan:&mut Evening,lesson:bool){
        let due=self.character_actions.reels.iter().filter(|(_,x)|x.booked.is_some()).map(|(id,_)|id.clone()).collect::<Vec<_>>();
        for id in due{
            let mut order=self.character_actions.reels.get_mut(&id).unwrap().booked.take().unwrap();
            self.admit_buyers(&mut order,minute,worked,actions,plan,lesson);
            let Some(audience)=self.audience_now(&id,&mut order,minute,worked,actions,plan,lesson) else{continue};
            if self.pay_screen(&id,&order,audience.len() as i64).is_err(){continue;}
            self.play_dialogue(&id,&order,&audience);
            let questions=self.film_questions(&id,&order,&audience);
            let x=self.character_actions.reels.get_mut(&id).unwrap();
            for p in audience.iter().chain([x.projectionist()]){plan.occupied.insert(p.clone(),HOUR);}
            x.shows.push(Show{order,audience,questions});
        }
        self.finish_shoot(minute,worked,actions,plan,lesson);
        self.finish_dialogue(minute,worked,actions,plan,lesson);
        self.fund_cinema(minute,worked,actions,plan,lesson);
        self.close_studios(minute,worked,actions,plan,lesson);
        self.schedule_guest_shows(minute);
        self.renew_studio(minute);
    }
}

impl InitialWorld{
    pub fn personal_cinema(&self)->Vec<(String,String)>{
        let ids=self.character_actions.readings.keys().chain(self.character_actions.reels.keys())
            .collect::<std::collections::BTreeSet<_>>();
        ids.into_iter().filter(|id|self.require_coordinator(id,&self.player).is_ok()
            || self.character_actions.reels.get(*id).is_some_and(|r|r.booked.is_some()))
            .flat_map(|id|self.cinema_choices(id).into_iter().map(move |(k,label)|(format!("{id} · {label}"),k))).collect()
    }
    pub fn sign_personal_cinema(&mut self,key:&str)->io::Result<String>{
        self.ensure_no_incomplete_day()?;
        if !key.starts_with("cancel:cinema:") && !key.starts_with("withdraw:"){self.check_leisure()?;}
        let id=self.character_actions.readings.keys().chain(self.character_actions.reels.keys())
            .find(|id|self.cinema_choices(id).iter().any(|(k,_)|k==key)).cloned().ok_or_else(||invalid("放映条件已变"))?;
        if key.starts_with("dub:") || key.starts_with("withdraw:dub:"){return self.sign_dub(&id,key);}
        self.sign_cinema(&id,key)?;
        Ok(if key.starts_with("shelve:"){"已封存原卷及票据，续制另签"}else if key.starts_with("withdraw:shoot:"){"已撤销拍摄"}else if key.starts_with("shoot:"){"已约现场拍摄，开场与出勤收盘后核实"}
            else if key.starts_with("roadshot:"){"已登记现场拍摄一小时"}else if key.starts_with("cinema:public:"){"已约公开首映，允许另行记录开场"}
            else if key.starts_with("withdraw:"){"已撤销购票"}else if key.starts_with("seat:"){"已签购，实到才收费"}else if key.starts_with("cancel:"){"已撤回本人包场"}else if key.starts_with("cinema:show:"){"已预约，原班优先，按实到结算"}else{"个人工料款已付，本步实训一小时"}.into())
    }
}

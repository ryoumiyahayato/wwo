//! One separate news print. The outfit travels with its named operator.
//! Only the public opening is filmed. No ticket buyer is identified.
use super::*;
#[path="studio.rs"]mod studio;
#[path="location_film.rs"]mod location;
#[path="montage.rs"]pub(super) mod montage;
pub(super) const NEWS:&str="newsreels";
#[derive(Serialize,Deserialize,Default)]
#[serde(deny_unknown_fields)]
pub(super) struct Footage{
    #[serde(default,skip_serializing_if="Option::is_none")] cut:Option<montage::Cut>,
    #[serde(default,skip_serializing_if="private")] funded:bool,
    lots:Vec<Cost>,request:Option<Request>,event:Option<Event>,
}
#[derive(Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
struct Request{owner:String,session:String,signed:i64}
#[derive(Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
enum Event{
    Location(location::Location),
    Road{receipt:String,minute:i64,caption:String},
    Premiere{request:Request,minute:i64,place:String,visitors:i64},
}
impl Event{
    fn report(&self)->String{
        match self{
            Self::Location(shot)=>{let (a,b)=shot.pieces();format!("{a} · {b}")},
            Self::Road{caption,..}=>caption.clone(),
            Self::Premiere{minute,place,visitors,..}=>format!("第{}晚，{} · {TITLE} 在当地首映，实到{}人。镜头记录开场揭幕和片名牌。",minute/MINUTES_PER_DAY-1,place,visitors)
        }
    }
    fn topic(&self)->&'static str{if let Self::Location(s)=self{s.topic()}else{NEWS}}
    fn valid(&self,w:&InitialWorld)->bool{
        let key=match self{Self::Location(s)=>return s.clean(w),Self::Road{receipt,..}=>receipt.clone(),Self::Premiere{request,..}=>format!("{}:room",request.session)};
        !w.ledger.disputed(&key)
    }
    fn receipt(&self)->&str{
        match self{Self::Location(s)=>s.source(),Self::Road{receipt,..}=>receipt,Self::Premiere{request,..}=>&request.session}
    }
}
impl Footage{
    pub(super) fn opening_source(&self)->Option<(&str,&str)>{
        let Event::Premiere{request,..}=self.event.as_ref()? else{return None};
        Some((&request.owner,&request.session))
    }
    fn lot_id(&self,id:&str,who:&str,i:usize,c:&Cost)->String{
        let stem=c.batch(id,who,SHOPS.len()+i);
        if i>=1{format!("{stem}:source:{}",self.event.as_ref().map_or("",Event::receipt))}else{stem}
    }
    pub(super) fn receipts(&self,id:&str,who:&str)->impl Iterator<Item=String>+'_{
        let (id,who)=(id.to_owned(),who.to_owned());
        self.lots.iter().enumerate().map(move |(i,c)|format!("{}:goods",self.lot_id(&id,&who,i,c)))
    }
    pub(super) fn location_receipts(&self,id:&str,who:&str)->Vec<String>{
        if let Some(Event::Location(s))=&self.event{s.tickets(id,who)}else{vec![]}
    }
    pub(super) fn topic(&self)->&'static str{self.event.as_ref().map_or(NEWS,Event::topic)}
    pub(super) fn progress(&self)->String{
        if let Some(e)=&self.event{format!("现场记录 · {} · 工单 {}/3，签购异地客票前须冲印和装盒",e.report(),self.lots.len())}
        else{"待摄录 · 仅限已许可的首映或验收次日的公路端点".into()}
    }
    pub(super) fn work<'a>(&'a self,who:&'a str)->impl Iterator<Item=(&'a str,i64)>{
        self.lots.iter().filter(move |_|!self.funded).chain(self.editing()).map(move |c|(who,c.minute)).chain(self.event.iter().filter_map(move |e|
            if let Event::Location(s)=e{(!self.funded).then_some((who,s.minute()))}else if let Event::Road{minute,..}=e{(!self.funded).then_some((who,*minute))}else{None}))
    }
}
impl InitialWorld{
    fn camera_ready(&self,id:&str,now:i64)->Option<&Reel>{
        let x=self.character_actions.reels.get(id)?;
        if crate::calendar::date_at_day(now/MINUTES_PER_DAY).0<1910 || x.shows.len()!=1 || x.trip.is_some() || x.dispatch.is_some() || x.booked.is_some() || !x.paid(id,self)
            || !self.operator_here(id,&x.operator,&x.home) || x.shows[0].order.close()>now
            || !self.technology_known_by(id,TOPIC,now/MINUTES_PER_DAY){return None;}
        if let Some(n)=&x.news{
            if matches!(&n.event,Some(Event::Location(s)) if s.minute()+HOUR>now)
                || n.location_receipts(id,&x.operator).iter().any(|k|self.ledger.disputed(k))
                || matches!(&n.event,Some(Event::Road{minute,..}) if *minute+HOUR>now)
                || n.lots.last().is_some_and(|c|c.minute+HOUR>now)
                || n.receipts(id,&x.operator).any(|key|self.ledger.disputed(&key)){return None;}
        }
        Some(x)
    }
    fn permitted_opening(&self,id:&str,owner:&str,now:i64)->Option<String>{
        let camera=self.camera_ready(id,now)?;
        let host=self.character_actions.reels.get(owner)?;
        let o=host.booked.as_ref()?;
        if !o.open || !host.shows.is_empty() || host.operator==camera.operator || o.officer==camera.operator
            || o.place!=camera.home || o.signed>now || now>o.close()-HOUR || o.seats.iter().any(|s|s.person==camera.operator)
            || !self.film_authorized(owner,host,o){return None;}
        Some(o.key(owner,&host.operator))
    }
    fn news_lot(&self,id:&str,now:i64)->Option<(String,Cost,usize)>{
        let x=self.camera_ready(id,now)?;
        if x.news.as_ref().is_some_and(|n|n.funded) || x.operator!=self.player || now%MINUTES_PER_DAY>MINUTES_PER_DAY-HOUR{return None;}
        let blank=Footage::default();
        let n=x.news.as_ref().unwrap_or(&blank);
        let i=n.lots.len();
        // Use the paid camera outfit. New stock, processing and packing
        // are separate from the original positive. No free second copy.
        if i>=3 || i>0 && (n.event.is_none() || !self.technology_known_by(id,n.topic(),now/MINUTES_PER_DAY)){return None;}
        let (good,q,_)=SHOPS[2+i];
        let c=self.film_cost(&x.home,now,good,q)?;
        if self.ledger.default_account(&self.player)?.available<c.price{return None;}
        Some((n.lot_id(id,&self.player,i,&c),c,i))
    }
    pub(super) fn newsreel_choices(&self,id:&str,rows:&mut Vec<(String,String)>){
        let now=self.clock.snapshot().total_minutes;
        let Some(x)=self.character_actions.reels.get(id).filter(|x|x.operator==self.player) else{return};
        if x.news.as_ref().is_some_and(|n|n.funded){return;}
        self.edit_actions(id,rows);
        if let Some(req)=x.news.as_ref().and_then(|n|n.request.as_ref()){
            rows.push((format!("withdraw:shoot:{}",req.session),"撤销今晚现场拍摄，不退已购片料".into()));return;
        }
        if let Some((key,c,i))=self.news_lot(id,now){
            rows.push((format!("filmwork:{key}"),format!("现场新闻短片 · {} · 本人另付{}分且占一小时，实付不退",SHOPS[i+2].2,c.price)));
        }
        if x.news.as_ref().is_some_and(|n|n.lots.len()==1 && n.event.is_none()){
            self.location_choices(id,now,rows);
            if self.camera_ready(id,now).is_some() && now%MINUTES_PER_DAY<=MINUTES_PER_DAY-HOUR{
                for (receipt,caption) in self.road_opening_report(&x.home,now/MINUTES_PER_DAY,None,true){
                    rows.push((format!("roadshot:{id}:{now}:{receipt}"),format!("本人现场拍摄一小时 · {caption}")));
                }
            }
            for h in self.character_actions.reels.keys(){
                if let Some(session)=self.permitted_opening(id,h,now){
                    rows.push((format!("shoot:{id}:{session}:{now}"),format!("本人23时到场摄录 {h} 的公开首映，只录开场与片名，须放映实收且本人空班")));
                }
            }
        }
    }
    pub(super) fn sign_news(&mut self,id:&str,key:&str)->io::Result<()>{
        let bad=||invalid("首映、工料或拍摄资格已变");
        let now=self.clock.snapshot().total_minutes;
        if key.starts_with("cut:"){return self.sign_edit(id,key);}
        if key.starts_with("location:"){return self.sign_location(id,key,now);}
        if key.starts_with("roadshot:"){
            let x=self.camera_ready(id,now).ok_or_else(bad)?;
            let (receipt,caption)=self.road_opening_report(&x.home,now/MINUTES_PER_DAY,None,true).into_iter()
                .find(|(r,_)|key==format!("roadshot:{id}:{now}:{r}")).ok_or_else(bad)?;
            self.character_actions.reels.get_mut(id).unwrap().news.as_mut().unwrap().event=Some(Event::Road{receipt,minute:now,caption});
        }else if key.starts_with("filmwork:"){
            let (batch,c,i)=self.news_lot(id,now).filter(|(b,_,_)|key==format!("filmwork:{b}")).ok_or_else(bad)?;
            let place=self.character_actions.reels[id].home.clone();
            let from=self.ledger.default_account(&self.player).ok_or_else(bad)?.account_id.to_owned();
            self.pay_film_material(&place,&c,&from,&batch,i+2)?;
            self.character_actions.reels.get_mut(id).unwrap().news.get_or_insert_with(Footage::default).lots.push(c);
        }else{
            let request=if key.starts_with("withdraw:"){None}else{
                Some(self.character_actions.reels.keys().find_map(|h|{
                    let session=self.permitted_opening(id,h,now)?;
                    (key==format!("shoot:{id}:{session}:{now}")).then(||Request{owner:h.clone(),session,signed:now})
                }).ok_or_else(bad)?)
            };
            self.character_actions.reels.get_mut(id).and_then(|x|x.news.as_mut()).ok_or_else(bad)?.request=request;
        }
        Ok(())
    }
}
impl InitialWorld{
    pub(super) fn finish_shoot(&mut self,minute:i64,worked:&BTreeMap<String,String>,actions:&BTreeMap<String,i64>,plan:&mut Evening,lesson:bool){
        let tickets=self.character_actions.reels.iter_mut().filter_map(|(id,x)|
            Some((id.clone(),x.news.as_mut()?.request.take()?))).collect::<Vec<_>>();
        for (id,request) in tickets{
            let Some(x)=self.camera_ready(&id,minute-1) else{continue};
            if x.news.as_ref().is_some_and(|n|n.funded) && (self.exchange_cap(&id).is_none_or(|v|v<=0) || x.operator==self.player){continue;}
            let who=x.operator.clone();
            let Some(src)=self.character_actions.reels.get(&request.owner) else{continue};
            let Some(s)=src.shows.first() else{continue};
            let o=&s.order;
            if src.funded && self.approved_member_target(&request.owner,"film_opening").is_none_or(|t|t.scheduled(1,o.signed/MINUTES_PER_DAY)==0){continue;}
            if !o.open || o.close()!=minute || s.audience.is_empty() || o.key(&request.owner,&src.operator)!=request.session
                || o.place!=x.home || !self.free_press_shift(&who,minute,worked,actions,&plan.occupied,lesson)
                || self.ledger.personal_receipts(&who).take_while(|a|a.minute>=request.signed).any(|a|!a.incoming && a.kind=="transport_fare"){continue;}
            let event=Event::Premiere{request,minute,place:o.place.clone(),visitors:s.audience.len() as i64};
            self.character_actions.reels.get_mut(&id).unwrap().news.as_mut().unwrap().event=Some(event);
            plan.occupied.insert(who,HOUR);
        }
    }
    pub(in crate::formal_bootstrap) fn news_study_site(&self,id:&str)->bool{
        let now=self.clock.snapshot().total_minutes;
        let Some(x)=self.camera_ready(id,now) else{return false};
        if x.funded && self.film_cap(id).is_none(){return false;}
        let Some(e)=x.news.as_ref().and_then(|n|n.event.as_ref()) else{return false};
        e.topic()==NEWS && e.valid(self)
            && self.film_cost(&x.home,now,SHOPS[3].0,1).is_some() && self.film_cost(&x.home,now,SHOPS[4].0,1).is_some()
    }
    pub(super) fn travelling_story(&self,id:&str,x:&Reel)->Option<String>{
        self.edition_story(id,x,x.news.as_ref()?,x.fare_minute(self)?)
    }
    pub(super) fn edition_story(&self,id:&str,x:&Reel,n:&Footage,paid:i64)->Option<String>{
        if n.lots.len()!=3 || n.lots[2].minute+HOUR>paid || n.receipts(id,&x.operator).any(|k|self.ledger.disputed(&k))
            || n.location_receipts(id,&x.operator).iter().any(|k|self.ledger.disputed(k))
            || !n.event.as_ref()?.valid(self){return None;}
        n.title(self,id,x,paid)
    }
    pub(super) fn check_news<'a>(&'a self,id:&str,x:&'a Reel,news:Option<&'a Footage>,start:i64,now:i64,work:&mut Vec<(&'a String,i64)>)->io::Result<()>{
        let bad=||invalid("现场实录时间、工料或首映实收不符");
        let Some(n)=news else{return Ok(())};
        if !(1..=3).contains(&n.lots.len()) || n.event.is_some() && n.request.is_some(){return Err(bad());}
        let mut after=x.shows.first().ok_or_else(bad)?.order.close().max(start);
        let actor=&x.operator;
        if n.funded && (!x.funded || n.cut.is_some()){return Err(bad());}
        let wallet=if n.funded{self.organization_fund(id)}else{self.ledger.default_account(actor)}.ok_or_else(bad)?;
        for (i,(c,key)) in n.lots.iter().zip(n.receipts(id,actor)).enumerate(){
            if !(after..=now).contains(&c.minute) || c.minute%MINUTES_PER_DAY>MINUTES_PER_DAY-HOUR
                || crate::calendar::date_at_day(c.minute/MINUTES_PER_DAY).0<1910 || c.price<=0
                || i>0 && !self.held_before_retirement(id,n.topic(),c.minute/MINUTES_PER_DAY)
                || self.ledger.payment_minute(&key)!=Some(c.minute)
                || !self.ledger.has_payment(&key,wallet.account_id,&Ledger::market_account_id(&c.market),c.price,"goods",SHOPS[2+i].0){return Err(bad());}
            if n.funded && (c.minute%MINUTES_PER_DAY!=0 || c.minute-HOUR<after){return Err(bad());}
            work.push((actor,if n.funded{c.minute-HOUR}else{c.minute}));
            after=c.minute+if n.funded{0}else{HOUR};
            if i==0{
                if let Some(Event::Premiere{request,minute,place,visitors})=&n.event{
                    let src=self.character_actions.reels.get(&request.owner).ok_or_else(bad)?;
                    let s=src.shows.first().ok_or_else(bad)?;
                    let o=&s.order;
                    if !o.open || o.close()!=*minute || *minute>now || s.audience.len() as i64!=*visitors
                        || place!=&x.home || o.place!=*place || src.operator==*actor || o.officer==*actor || s.audience.contains(actor)
                        || !(after.max(o.signed)..=*minute-HOUR).contains(&request.signed)
                        || request.session!=o.key(&request.owner,&src.operator){return Err(bad());}
                    after=*minute;
                    work.push((actor,*minute-HOUR));
                }else if let Some(Event::Road{receipt,minute,caption})=&n.event{
                    if !(after..=now).contains(minute) || *minute%MINUTES_PER_DAY>MINUTES_PER_DAY-HOUR
                        || !self.road_opening_report(&x.home,*minute/MINUTES_PER_DAY,Some(receipt),false).iter().any(|(_,c)|c==caption){return Err(bad());}
                    work.push((actor,*minute));
                    after=*minute+HOUR;
                }else if let Some(Event::Location(s))=&n.event{
                    let start=if n.funded{
                        if s.minute()<HOUR || s.minute()%MINUTES_PER_DAY!=0{return Err(bad());}
                        s.minute()-HOUR
                    }else{s.minute()};
                    if !(after..=now).contains(&start) || s.minute()>now || start%MINUTES_PER_DAY>MINUTES_PER_DAY-HOUR
                        || !s.verified(self,id,x,n.funded){return Err(bad());}
                    work.push((actor,start));
                    after=start+HOUR;
                }else if n.lots.len()>1{return Err(bad());}
            }
        }
        self.validate_edit(id,x,n,after,now,work)?;
        if let Some(req)=&n.request{
            if req.signed<after || req.signed>now || req.signed/MINUTES_PER_DAY!=now/MINUTES_PER_DAY || req.signed%MINUTES_PER_DAY>MINUTES_PER_DAY-HOUR{return Err(bad());}
        }
        Ok(())
    }
}
impl InitialWorld{
    // Discussion requires an actual viewer already in the current circle
    // and another local member who attended but has no reading seat.
    pub(in crate::formal_bootstrap::character_actions::reading) fn news_discussion(&self,id:&str)->Option<String>{
        if self.character_actions.reels.is_empty() || self.additional_postal_reader(id){return None;}
        let (r,p)=self.current_reading(id)?;
        if p.closed || !r.room || !self.organization_operating(id){return None;}
        let now=self.clock.snapshot().total_minutes;
        self.character_actions.reels.iter().find_map(|(owner,x)|{
            let s=x.shows.get(1)?;
            let o=&s.order;
            if o.host!=id || o.place!=p.place || !(o.close()..o.close()+ISSUE_INTERVAL).contains(&now)
                || self.ledger.disputed(&format!("{}:room",o.key(owner,&x.operator))){return None;}
            let mut line=self.travelling_story(owner,x)?;
            if let Some(q)=&s.questions{line.push_str(&format!(" · {}",q.report()));}
            let seated=self.seated_readers(id,r,p)?;
            if !s.audience.iter().any(|a|seated.contains(&a.as_str())){return None;}
            self.organization_members(id).into_iter().any(|m|m.role==OrganizationRole::Member
                && !seated.contains(&m.person) && self.current_place(m.person)==Some(o.place.as_str())
                && s.audience.iter().any(|a|a==m.person)).then_some(line)
        })
    }
}
impl Footage{
    pub(super) fn complete(&self,at:i64)->bool{
        self.lots.len()==3 && self.lots[2].minute+HOUR<=at && self.event.is_some()
    }
    pub(super) fn studio_copy(&self,at:i64)->bool{self.funded && self.complete(at)}
    pub(super) fn can_shelve(&self,now:i64)->bool{
        let end=now-ISSUE_INTERVAL;
        self.request.is_none() && self.lots.iter().chain(self.editing()).all(|c|c.minute+HOUR<=end)
            && self.event.as_ref().is_none_or(|e|match e{
                Event::Location(s)=>s.minute()+HOUR<=end,
                Event::Premiere{minute,..}|Event::Road{minute,..}=>*minute+HOUR<=end,
            })
    }
}
impl Reel{
    pub(super) fn studio_material(&self)->bool{self.news.as_ref().is_some_and(|n|n.funded)}
}

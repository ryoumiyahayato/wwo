//! A second print made from one witnessed event and a public title card.
//! The unedited reel can still travel if work stops before the print is ready.
use super::*;
pub(in crate::formal_bootstrap::character_actions::reading::cinema) const MONTAGE:&str="film_montage";
#[derive(Clone,Copy,PartialEq,Serialize,Deserialize)]
enum Lead{Scene,Caption}
#[derive(Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Cut{lead:Lead,materials:Vec<Cost>}

impl Event{
    fn pieces(&self)->(String,String){
        match self{
            Self::Location(s)=>s.pieces(),
            Self::Premiere{place,visitors,minute,..}=>(
                format!("{} · 揭幕，《末班车前》片名牌",place),
                format!("第{}晚公开首映，到场{}人",minute/MINUTES_PER_DAY-1,visitors)),
            Self::Road{caption,..}=>{
                let (work,location)=caption.split_once("验收，").unwrap_or((caption.as_str(),""));
                (format!("验收端现场 · {work}"),format!("公开验收记录 · {location}"))
            }
        }
    }
    fn edit(&self,lead:Lead)->String{
        let (scene,card)=self.pieces();
        match lead{
            Lead::Scene=>format!("{scene} → {card} · 从现场追问有多少实际参与"),
            Lead::Caption=>format!("{card} → {scene} · 对照记录，现场能说明什么"),
        }
    }
}
impl Cut{
    fn key(lead:Lead,id:&str,x:&Reel,e:&Event,c:&Cost,i:usize)->String{
        let mark=match lead{Lead::Scene=>"scene",Lead::Caption=>"caption"};
        format!("{}:{mark}:{}",c.batch(id,&x.operator,SHOPS.len()+3+i),e.receipt())
    }
}
const CUT:[(usize,&str);3]=[(4,"剪接与印制公开字幕卡"),(2,"新拷贝片基"),(3,"另版冲印")];
impl Footage{
    pub(in crate::formal_bootstrap::character_actions::reading::cinema) fn edit_receipts(&self,id:&str,x:&Reel)->Vec<String>{
        let (Some(cut),Some(e))=(&self.cut,&self.event) else{return vec![]};
        cut.materials.iter().enumerate().map(|(i,c)|format!("{}:goods",Cut::key(cut.lead,id,x,e,c,i))).collect()
    }
    pub(super) fn editing(&self)->impl Iterator<Item=&Cost>{self.cut.iter().flat_map(|c|c.materials.iter())}
    fn selected_copy(&self,w:&InitialWorld,id:&str,x:&Reel,paid:i64)->Option<Lead>{
        let c=self.cut.as_ref()?;
        (c.materials.len()==CUT.len() && c.materials.last()?.minute+HOUR<=paid
            && self.edit_receipts(id,x).iter().all(|k|!w.ledger.disputed(k))).then_some(c.lead)
    }
    pub(super) fn title(&self,w:&InitialWorld,id:&str,x:&Reel,paid:i64)->Option<String>{
        let e=self.event.as_ref()?;
        Some(self.selected_copy(w,id,x,paid).map_or_else(||e.report(),|lead|e.edit(lead)))
    }
}
impl InitialWorld{
    pub(in crate::formal_bootstrap) fn montage_study_site(&self,id:&str)->bool{
        let now=self.clock.snapshot().total_minutes;
        self.camera_ready(id,now).and_then(|x|x.news.as_ref()).is_some_and(|n|!n.funded && n.lots.len()==3
            && n.event.as_ref().is_some_and(|e|e.valid(self))) && self.news_study_site(id)
    }
    fn cut_bids(&self,id:&str)->Vec<(String,String,Lead,Cost,usize)>{
        let now=self.clock.snapshot().total_minutes;
        if now%MINUTES_PER_DAY>MINUTES_PER_DAY-HOUR || !self.technology_known_by(id,MONTAGE,now/MINUTES_PER_DAY)
            || !self.montage_study_site(id){return Vec::new();}
        let x=&self.character_actions.reels[id];
        if x.operator!=self.player{return vec![];}
        let n=x.news.as_ref().unwrap();
        let e=n.event.as_ref().unwrap();
        let i=n.editing().count();
        if n.editing().any(|c|c.minute+HOUR>now) || n.edit_receipts(id,x).iter().any(|k|self.ledger.disputed(k)){return vec![];}
        let Some(&(index,action))=CUT.get(i) else{return vec![]};
        let (good,q,_)=SHOPS[index];
        let Some(c)=self.film_cost(&x.home,now,good,q) else{return vec![]};
        if self.ledger.default_account(&x.operator).is_none_or(|a|a.available<c.price){return vec![];}
        [Lead::Scene,Lead::Caption].into_iter().filter(|l|n.cut.as_ref().is_none_or(|v|v.lead==*l))
            .map(|lead|(format!("cut:{}",Cut::key(lead,id,x,e,&c,i)),
                format!("{} · {} {}/3，本人一小时，自付{}分，未完成仍带原版",e.edit(lead),action,i+1,c.price),lead,c.clone(),index)).collect()
    }
    pub(super) fn edit_actions(&self,id:&str,rows:&mut Vec<(String,String)>){
        rows.extend(self.cut_bids(id).into_iter().map(|(k,label,..)|(k,label)));
    }
    pub(super) fn sign_edit(&mut self,id:&str,key:&str)->io::Result<()>{
        let bad=||invalid("剪接发行条件已变");
        let (_,_,lead,c,index)=self.cut_bids(id).into_iter().find(|b|b.0==key).ok_or_else(bad)?;
        let home=self.character_actions.reels[id].home.clone();
        let source=self.ledger.default_account(&self.player).ok_or_else(bad)?.account_id.to_owned();
        self.pay_film_material(&home,&c,&source,key.strip_prefix("cut:").ok_or_else(bad)?,index)?;
        self.character_actions.reels.get_mut(id).unwrap().news.as_mut().unwrap().cut
            .get_or_insert_with(||Cut{lead,materials:vec![]}).materials.push(c);
        Ok(())
    }
    pub(super) fn validate_edit<'a>(&self,id:&str,x:&'a Reel,n:&Footage,mut after:i64,now:i64,
        work:&mut Vec<(&'a String,i64)>)->io::Result<()>{
        let Some(cut)=&n.cut else{return Ok(())};
        let bad=||invalid("剪接工单、原片或另版冲印不符");
        if n.lots.len()!=3 || !(1..=CUT.len()).contains(&cut.materials.len()){return Err(bad());}
        let wallet=self.ledger.default_account(&x.operator).ok_or_else(bad)?;
        for (i,(c,key)) in n.editing().zip(n.edit_receipts(id,x)).enumerate(){
            if !(after..=now).contains(&c.minute) || c.minute%MINUTES_PER_DAY>MINUTES_PER_DAY-HOUR
                || c.price<=0 || !self.held_before_retirement(id,MONTAGE,c.minute/MINUTES_PER_DAY)
                || self.ledger.payment_minute(&key)!=Some(c.minute)
                || !self.ledger.has_payment(&key,wallet.account_id,&Ledger::market_account_id(&c.market),c.price,"goods",SHOPS[CUT[i].0].0){return Err(bad());}
            work.push((&x.operator,c.minute));
            after=c.minute+HOUR;
        }
        Ok(())
    }
}

// Record questions, not support for a platform. Neither the screening
// admission nor an editor's choice casts a ballot for an attendee.
#[derive(Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub(in crate::formal_bootstrap::character_actions::reading::cinema) struct Questions{
    check:u32,experience:u32,undecided:u32,
    requester:Option<String>,speaker:Option<String>,
}
impl Questions{
    pub(in crate::formal_bootstrap::character_actions::reading::cinema) fn valid(&self,guests:&[String])->bool{
        self.count()==guests.len() as u64 && self.requester.is_some()==(self.check>0)
            && self.requester.iter().chain(self.speaker.iter()).all(|p|guests.contains(p))
            && self.speaker.as_ref().is_none_or(|p|self.experience>0 && Some(p)!=self.requester.as_ref())
    }
    pub(in crate::formal_bootstrap::character_actions::reading::cinema) fn report(&self)->String{
        format!("对照出行或观影经验{}人，要求核实{}人，未表态{}人",self.experience,self.check,self.undecided)
    }
    pub(in crate::formal_bootstrap::character_actions::reading::cinema) fn count(&self)->u64{
        u64::from(self.check)+u64::from(self.experience)+u64::from(self.undecided)
    }
}
impl InitialWorld{
    pub(in crate::formal_bootstrap::character_actions::reading::cinema) fn film_questions(&self,id:&str,o:&Order,guests:&[String])->Option<Questions>{
        let x=self.character_actions.reels.get(id)?;
        let paid=x.fare_minute(self)?;
        self.travelling_story(id,x)?;
        let n=x.news.as_ref()?;
        let lead=n.selected_copy(self,id,x,paid)?;
        let (r,p)=self.reading_at(&o.host,o.close()-1)?;
        let seated=self.seated_readers(&o.host,r,p).unwrap_or_default();
        let mut q=Questions{check:0,experience:0,undecided:0,requester:None,speaker:None};
        for viewer in guests{
            if viewer==&self.player{q.undecided+=1;continue;}
            let experience=match n.event.as_ref()?{
                Event::Location(_)=>self.employed_reader(viewer,&o.place,r.minute),
                Event::Road{..}=>self.ledger.personal_receipts(viewer).take_while(|a|a.minute>=o.close()-28*MINUTES_PER_DAY)
                    .any(|a|!a.incoming && a.kind=="transport_fare" && a.amount>0 && !self.ledger.disputed(a.id)),
                Event::Premiere{..}=>self.character_actions.reels.values().any(|y|y.shows.iter()
                    .any(|s|s.order.close()<o.close() && s.audience.contains(viewer))),
            };
            let reader=seated.contains(&viewer.as_str());
            if reader && (self.late_brief(r) || matches!(lead,Lead::Caption)){
                q.requester.get_or_insert_with(||viewer.clone());
                q.check+=1;
            }else if experience{
                if reader {q.speaker.get_or_insert_with(||viewer.clone());}
                q.experience+=1;
            }else{q.undecided+=1;}
        }
        Some(q)
    }
}

// For the first day after the screening the current reading group has
// one discretionary item. Priority motions and signed business are separate.
impl InitialWorld{
    pub(in crate::formal_bootstrap::character_actions::reading) fn film_floor(&self,id:&str)->Option<String>{
        if self.character_actions.reels.is_empty(){return None;}
        let (r,p)=self.current_reading(id)?;
        if p.closed || p.underground || !r.room || !self.organization_operating(id)
            || self.civic_legality(id)!=Some(CivicLegality::Legal)
            || !self.reading_budgets().any(|(owner,_)|owner==id){return None;}
        self.character_actions.reels.iter().find_map(|(owner,x)|{
            let s=x.shows.get(1)?;
            let o=&s.order;
            if o.host!=id || o.issue.order()!=r.order() || o.close()/MINUTES_PER_DAY!=self.clock.current_day()
                || self.ledger.disputed(&format!("{}:room",o.key(owner,&x.operator))){return None;}
            let questions=s.questions.as_ref()?;
            let seats=self.seated_readers(id,r,p)?;
            if seats.len()<2{return None;}
            let present=|who:&String|who!=&self.player && seats.contains(&who.as_str()) && self.personal_signature_available(who);
            let ask=questions.requester.as_ref().is_some_and(present);
            let speak=questions.speaker.as_ref().is_some_and(present);
            if !ask && !speak{return None;}
            let original=x.news.as_ref()?.event.as_ref()?;
            let subject=match (ask,speak){
                (true,true)=>"读者要求核实，观众对照亲历发言",
                (true,false)=>"读者要求核实剪辑",
                _=>"在席观众对照出行或观影经历发言",
            };
            let answer=if original.valid(self){original.report()}else{"原件有争议，暂不援引".into()};
            Some(format!("今日读报议题 · {subject}。核对未剪原文 · {answer}。本次不据刊物立场提案。"))
        })
    }
}

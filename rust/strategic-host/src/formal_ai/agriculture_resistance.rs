//! District events are a game-calendar loss, separate from climatic shocks.
//! The witness is a pair of paid, local harvests, never an owner-wide bonus.
use super::*;
use crate::formal_macro::ag_modernization::seed::event;

fn rows(l:&Lot)->impl Iterator<Item=(usize,i64,i64,Harvest)>+'_{
    (0..3).filter_map(move|j|{
        let t=l.trial.as_ref()?;
        let (i,start,end)=if j<2{(j,l.sown,l.harvest)}else{(l.winner()?,l.extended,l.extended_harvest)};
        (start>0 && end>start && t.samples[j].control>0).then_some((i,start,end,t.samples[j]))
    })
}

fn witness(history:&[Lot],d:AdminId,good:u8,farm:&str,day:i64)->Option<[usize;2]>{
        let mut first:Option<(usize,i64,i64,bool)>=None;
    for (n,lot) in history.iter().enumerate().filter(|(_,l)|l.crop==good && l.farm==farm){
        for (i,sown,end,h) in rows(lot){
            if lot.plots[i]!=d || end>day{continue;}
            let affected=h.before>h.control;
            if let Some((k,a,b,loss))=first{
                if sown>b && sown-a>=150 && (affected || loss){return Some([k,n]);}
            }else{first=Some((n,sown,end,affected));}
        }
    }
    None
}

fn certified(history:&[Lot],d:AdminId,good:u8,farm:&str,day:i64)->bool{
    witness(history,d,good,farm,day).is_some()
}

// A delivery may serve both plots. Keep one original per issue, using
// its first qualifying pair or the last outstanding harvest for each plot.
fn retained(history:&[Lot])->BTreeSet<usize>{
    let mut keep=BTreeSet::new();
    let mut seen=BTreeSet::new();
    for (n,l) in history.iter().enumerate().rev(){
        for d in l.plots{
            if seen.insert((d,l.crop,&l.farm)){
                keep.extend(witness(history,d,l.crop,&l.farm,i64::MAX).unwrap_or([n,n]));
            }
        }
    }
    keep
}

fn complete(history:&[Lot],day:i64)->bool{
    history.iter().any(|l|l.plots.iter().any(|&d|certified(history,d,l.crop,&l.farm,day)))
}

impl InitialWorld {
    pub(super) fn note_comparison(&mut self,owner:&str){
        let book=&mut self.technology_v2.varieties;
        let l=&book.lots[owner];
        if l.trial.is_none() || l.harvest==0{return;}
        let v=book.comparisons.entry(owner.into()).or_default();
        if v.last().is_some_and(|b|b.day==l.day){v.pop();}
        v.push(l.clone());
        let keep=retained(v);
        let mut n=0usize;
        v.retain(|_|{n+=1;keep.contains(&(n-1))});
    }

    pub(in crate::formal_bootstrap) fn resistance_record(&self,owner:&str,day:i64)->bool{
        self.technology_v2.varieties.comparisons.get(owner).is_some_and(|v|complete(v,day))
    }

    fn paid_comparison(&self,v:&[Lot],plot:AdminId,good:u8,farm:&str,day:i64)->bool{
        witness(v,plot,good,farm,day).is_some_and(|pair|pair.into_iter().all(|n|{
            let l=&v[n];
            let k=l.key();
            !self.ledger.disputed(&l.output)
                && ["grain","cart","prep"].into_iter().all(|a|!self.ledger.disputed(&format!("{k}:{a}")))
                && rows(l).all(|(i,s,_,_)|!self.ledger.disputed(&format!("{k}:sow:{s}:{}",l.plots[i].index())))
        }))
    }

    pub(in crate::formal_bootstrap) fn resistance_site(&self,owner:&str,day:i64)->bool{
        let Some(v)=self.technology_v2.varieties.comparisons.get(owner) else{return false};
        v.iter().any(|l|l.plots.iter().any(|&d|self.paid_comparison(v,d,l.crop,&l.farm,day)
            && self.seed_land(owner,&l.center,l.crop,d)))
    }

    pub(super) fn certified_seed(&self,owner:&str,l:&Lot,i:usize,d:i64)->bool{
        self.technology_known_by(owner,RESISTANCE,d-1)
            && self.technology_v2.varieties.comparisons.get(owner)
                .is_some_and(|v|self.paid_comparison(v,l.plots[i],l.crop,&l.farm,d-1))
    }

    pub(super) fn valid_local_trial(&self,owner:&str,l:&Lot)->bool{
        let Some(t)=&l.trial else{return true};
        if crate::calendar::date_at_day(l.day-1).0<1930 || !self.technology_known_by(owner,"mendelian_breeding",l.day-1)
            || l.sown==0 && t.local_only
            || l.sown>0 && t.local_only==self.technology_known_by(owner,TOPIC,l.sown-1){return false;}
        for j in 0..3{
            let (start,end,actual)=if j==2{(l.extended,l.extended_harvest,l.extended_grams)}
                else{(l.sown,l.harvest,l.grams[j])};
            let h=t.samples[j];
            let Some(i)=(if j==2{l.winner()}else{Some(j)}) else{
                return h==Harvest::default() && !t.cover[j] && start==0 && end==0;
            };
            let plot=l.plots[i];
            if t.cover[j] && (start<=0 || !self.technology_known_by(owner,RESISTANCE,start-1)
                || self.technology_v2.varieties.comparisons.get(owner)
                    .is_none_or(|v|!certified(v,plot,l.crop,&l.farm,start-1))){return false;}
            if end==0{if h!=Harvest::default(){return false;}continue;}
            if !(1..=self.clock.current_day()).contains(&end){return false;}
            let Some(climate)=self.district_crop_day(plot,end-1) else{return false};
            if h.before==0 || h.before>self.district_resources.districts[&plot].strip_grams(climate){return false;}
            let loss=event(plot,l.crop,end);
            let control=if loss{(u64::from(h.before)*9/10) as u32}else{h.before};
            let got=if loss && t.cover[j]{control+h.before/20}else{control};
            if h.control!=control || h.saved!=got-control || actual!=got{return false;}
        }
        true
    }

    pub(super) fn validate_crop_comparisons(&self)->io::Result<()>{
        let mut used=BTreeSet::new();
        let b=&self.technology_v2.varieties;
        for (owner,v) in &b.comparisons{
            if v.is_empty() || v.windows(2).any(|w|w[1].day<=w[0].day.saturating_add(LIFE))
                || v.iter().any(|l|l.harvest==0 || l.trial.is_none() || !used.insert(&l.output)
                    || !self.valid_seed_lot(owner,l)
                    || b.lots.iter().chain(&b.originals)
                        .any(|(o,x)|x.output==l.output && (o!=owner || l.key()!=x.key() || x.grams!=l.grams || x.harvest!=l.harvest
                            || x.sown!=l.sown || l.extended>0 && x.extended!=l.extended
                            || l.extended_harvest>0 && x.extended_grams!=l.extended_grams)))
                || retained(v).len()!=v.len(){
                return Err(invalid("同地两季种源、实收或付款不符"));
            }
        }
        Ok(())
    }
    pub(super) fn comparison_status(&self,owner:&str,l:&Lot,i:usize,en:bool)->String{
        let Some(t)=&l.trial else{return String::new()};
        let d=l.plots[i];
        let ok=self.technology_v2.varieties.comparisons.get(owner)
            .is_some_and(|v|certified(v,d,l.crop,&l.farm,self.clock.current_day()));
        let mut text=match (en,ok){
            (true,true)=>" · Two local seasons verified",
            (false,true)=>" · 本地同源两季已核",
            (true,false)=>" · Needs two seasons including one local loss",
            (false,false)=>" · 待同地两季实收，至少一季有本作局地病损",
        }.to_owned();
        let j=if l.extended_harvest>0 && l.winner()==Some(i){2}else{i};
        let h=t.samples[j];
        if h.before>0{
            text.push_str(&if en{format!(" · Before {}g, control {}g, harvested {}g, protected {}g",h.before,h.control,h.control+h.saved,h.saved)}
                else{format!(" · 病损前{}克，对照{}克，试条实收{}克，保住{}克",h.before,h.control,h.control+h.saved,h.saved)});
        }
        text
    }
}

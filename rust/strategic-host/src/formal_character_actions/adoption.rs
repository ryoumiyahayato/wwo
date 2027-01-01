// Only the operating party sees its current mandates and receipts.
// Never expose subscriber lists, pupils, wages, editorial correspondence
// or the other party's unpublished orders to a research controller.
use super::*;
use crate::formal_bootstrap::tech::Adoption;

impl InitialWorld {
    pub(in crate::formal_bootstrap) fn civic_adoption(&self,owner:&str,out:&mut Adoption<'_>) {
        let topic="mother_tongue_education";
        if out.has(topic){
            if let Some(day)=self.bilingual_since(owner,self.clock.current_day()){
                out.signed(topic,day,owner,"准许新订刊物安排双文课");
            }
            for (site,(gov,day,text,_,_,_)) in &self.character_actions.local_classes{
                if gov==owner{out.used(topic,*day,format!("{site} · {}",text.label()),1,"练读人时");}
            }
        }
        self.road_planning_adoption(owner,out);
        self.income_report(owner,out);
        self.settlement_adoption(owner,out);
        self.demand_adoption(owner,out);
        self.arts_adoption(owner,out);
        self.film_adoption(owner,out);
        self.delegation_adoption(owner,out);
        if out.has("public_primary_schools") || out.has("vocational_education") || out.has("public_higher_education") {
            for (pool,c) in self.population.invoiced_classes().filter(|(_,c)|c.government==owner) {
                let Some(t)=&c.term else {continue};
                let Some(i)=t.invoice.as_ref().filter(|i|!i.reassigned) else {continue};
                let day=i.minute/MINUTES_PER_DAY;
                if t.higher {
                    if day>0 && out.has("public_higher_education") && self.verified_invoice(pool,c,true).is_some() {
                        let site=self.place_name(&i.center).to_string();
                        let (hours,practice)=t.adoption_hours();
                        out.signed("public_higher_education",day,site.clone(),format!("已付一班 {} 分 · 工程 {} 席",c.paid_centimes,c.graduates));
                        if hours>0 && practice>0 {
                            out.installed("public_higher_education",day,site,format!("本期授课 {hours} 小时 · 工程实习 {practice} 人时"));
                        }
                    }
                    continue;
                }
                if day<=0 || !self.technology_known_by(owner,"public_primary_schools",day-1)
                    || self.verified_invoice(pool,c,true).is_none() {continue;}
                let local=self.place_name(&i.center);
                let (theory,practice)=t.adoption_hours();
                let basic=c.graduates.saturating_sub(t.vocational.iter().sum::<u64>());
                if out.has("public_primary_schools") && basic>0 {
                    if theory==0 {
                        out.signed("public_primary_schools",day,local.to_string(),format!("初等班已付费 · {basic} 席"));
                    } else {
                        out.installed("public_primary_schools",day,local.to_string(),
                            format!("本期初等班 {basic} 席 · 全班累计授课 {theory} 小时"));
                    }
                }
                if out.has("vocational_education") && t.vocational[0]+t.vocational[1]>0
                    && self.technology_known_by(owner,"vocational_education",day-1) {
                    if practice==0 {
                        out.signed("vocational_education",day,local.to_string(),"已付费 · 等待工业实习");
                    } else {
                        out.installed("vocational_education",day,local.to_string(),format!("本期师徒实习累计 {practice} 人时"));
                    }
                }
            }
        }
        if out.has("cultural_exchange") || out.has("public_libraries") || out.has("workers_evening_schools") || out.has("adult_literacy") {
            if let Some((r,p))=self.current_reading(owner) {
                let day=r.minute/MINUTES_PER_DAY;
                let local=self.place_name(&p.place);
                if r.room && out.has("public_libraries") {
                    out.installed("public_libraries",day,local.to_string(),format!("轮阅订购 {} 份 · 分配 {} 席",r.copies,r.readers));
                }
                if let Some(&(closed,issue,_,topics,counts))=self.character_actions.evening_sites.get(owner) {
                    if issue==r.minute && closed==self.clock.current_day() {
                        if out.has("cultural_exchange") && topics[7]>0{out.used("cultural_exchange",closed,local.to_string(),1,"对到访作者译页练习");}
                        if out.has("cultural_exchange") && topics[6]>0{out.used("cultural_exchange",closed,local.to_string(),topics[6] as i64,"对作品交换练习");}
                        for (id,pairs) in ["workers_evening_schools","adult_literacy"].into_iter().zip(counts) {
                            if out.has(id) && pairs>0 {out.used(id,closed,local.to_string(),pairs as i64,"对师生");}
                        }
                    }
                }
            }
        }
        if out.has("cheap_press") || out.has("investigative_reporting") {
            let mut sales=BTreeMap::new();
            for (buyer,r) in &self.character_actions.readings {
                let Some(p)=self.character_actions.publications.get(&r.publication) else {continue};
                if p.organization!=owner || self.current_reading(buyer).is_none() {continue;}
                let counts=sales.entry((r.publication,r.minute)).or_insert([0_i64;2]);
                if r.cheap {counts[0]+=r.copies;}
                if r.report.is_some() {counts[1]+=r.copies;}
            }
            for ((press,issue),counts) in sales {
                let p=&self.character_actions.publications[&press];
                for (id,n) in ["cheap_press","investigative_reporting"].into_iter().zip(counts) {
                    if out.has(id) && n>0 {
                        out.used(id,issue/MINUTES_PER_DAY,self.place_name(&p.place).to_string(),n,"份本地实售");
                    }
                }
            }
        }
        if out.has("illustrated_weeklies") {self.illustrated_adoption(owner,out);}
        if out.has("daily_newspapers") {self.daily_adoption(owner,out);}
        if out.has("news_agencies") || out.has("wartime_press_censorship") {self.wire_adoption(owner,out);}
        if out.has("rural_post") {self.post_adoption(owner,out);} else if out.has("party_branches") {self.letter_adoption(owner,out);}
    }
}

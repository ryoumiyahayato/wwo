//! Construction is already paid by district and stage in TownWorks. Query
//! those records directly, without creating a second contract or warehouse.
use super::{InitialWorld, AllocationPhase, invalid, io, projects::Project};
use serde::{Deserialize,Serialize};
use crate::{administrative::AdminId, formal_macro::civic_upkeep::TownWorks};

const SERVICE: [&str;4]=["供水","排污","有轨电车","街灯"];
mod avenue;

#[derive(Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct CancelledWorks {
    owner:String,
    district:AdminId,
    service:usize,
    stage:u8,
    blocks:u8,
    paid:i64,
    day:i64,
}

impl InitialWorld {
    pub(super) fn validate_closed_works(&self)->io::Result<()> {
        let mut previous=0;
        for row in &self.org_registry.allocation.cancelled_works {
            if !(previous..=self.clock.current_day()).contains(&row.day) || row.paid<0
                || row.service>=4 || !(1..TownWorks::STAGES[row.service]).contains(&row.stage)
                || !(1..=16).contains(&row.blocks) || self.administration().get(row.district).is_none()
                || !self.civic_payer(self.org_registry.get(&super::OrgId::new(&row.owner)?)?) {
                return Err(invalid("市政工程终止记录无效。"));
            }
            previous=row.day;
        }
        Ok(())
    }

    pub(super) fn service_history(&self,owner:&str)->String {
        let mut closed=self.org_registry.allocation.cancelled_works.iter().rev().filter(|w|w.owner==owner);
        let mut text=closed.next().map_or_else(String::new, |last| format!(
            "。已终止 {} 项。最近一次于 {} 终止区 {} {}工程，{} 组已建 {} 期，实付 {}，未退款",
            1+closed.count(),super::super::council::meeting_date(last.day),last.district.index(),
            SERVICE[last.service],last.blocks,last.stage,self.organization_currency(owner).amount(last.paid)));
        if !self.economic_opening.industry_service() {return text;}
        let Some(market)=self.macro_economy.local.get(crate::formal_macro::paris_lighting::CENTER)
            else {return text;};
        for &district in market.town_works.keys() {
            if self.fiscal_district_owner(district)!=Some(owner) {continue;}
            let Some(lights)=self.paris_lighting_service(district) else {continue;};
            let kind=if lights.electric {"自备电灯"} else {"煤气灯"};
            text.push_str(&format!("。巴黎市场区 {} · {kind} · 已装 {} 盏，本期供灯 {} 盏",
                district.index(),lights.installed_lamps,lights.served_lamps));
            if let Some(start)=lights.service_day {
                let date=super::super::council::meeting_date;
                text.push_str(&format!("。已付供应期 {} 至 {}，今夜暗时 {} 分钟",
                    date(start),date(start+super::super::ai::REVIEW_DAYS-1),lights.dark_minutes));
                match lights.gas_minutes_per_lamp {
                    Some(n)=>text.push_str(&format!("，按均分燃料估计每灯最多 {n} 分钟，实耗未知")),
                    None=>text.push_str("，点灯时长未知"),
                }
                if lights.electric {text.push_str("，无对外售电");}
            } else if lights.installed_lamps>0 {
                text.push_str("，无当期供灯合约");
            }
            if let Some(wage)=lights.wage_centimes {
                let phase=if lights.service_day.is_some() {"运行"} else {"建设"};
                text.push_str(&format!("。{phase}工资实付 {wage} 生丁"));
                if let (Some(hours),Some(exact),Some(extra))=
                    (lights.work_hours,lights.exact_wage_centimes,lights.rounding_centimes) {
                    text.push_str(&format!("，{hours} 工时，计薪 {exact:.4} 生丁，整单进位 {extra:.4} 生丁"));
                }
            }
            for (fuel,kg,paid) in [("煤",lights.coal_kg,lights.coal_centimes),("焦炭",lights.coke_kg,lights.coke_centimes)] {
                if let Some(cost)=paid {
                    let weight=kg.map_or_else(||"数量未知".into(),|n|format!("{n} 千克"));
                    text.push_str(&format!("。{fuel} {weight}，实付 {cost} 生丁"));
                }
            }
        }
        self.append_avenue_history(owner, &mut text);
        text
    }
    pub(in crate::formal_bootstrap) fn municipal_sponsor<'a>(&'a self,w:&'a TownWorks,d:AdminId,i:usize)->Option<&'a str>{
        if let Some(p)=w.sponsor[i].as_deref() {return Some(p);}
        // Pre-project saves: search only the relevant monthly postings.
        // If the original receipts have aged out, no historical charge is
        // recreated. The next actual payer takes on the remaining works.
        let mut day=w.last_review?;
        while day>0 {
            let id=format!("municipality:{}:{day}:{i}:pay",d.index());
            if let Some(p)=self.ledger.payment_party(&id,true) {return Some(p);}
            day-=super::super::ai::REVIEW_DAYS;
        }
        self.fiscal_district_owner(d)
    }

    pub(super) fn open_municipal_works(&self,owner:&str,mut projects:Option<&mut Vec<Project>>)->usize {
        let mut n=0;
        for node in self.macro_economy.local.values() {
            for (&d,w) in &node.town_works {
                for (i,&label) in SERVICE.iter().enumerate() {
                    if w.stage[i]==0 || w.stage[i]>=TownWorks::STAGES[i] || self.municipal_sponsor(w,d,i)!=Some(owner) {continue;}
                    n+=1;
                    if let Some(v)=projects.as_mut() {
                        let lost=self.fiscal_district_owner(d)!=Some(owner);
                        let state=if lost {"财政辖权改变，原合同待处理"} else {"按原规模分期施工"};
                        let cost=if w.construction_paid[i]>0 {format!("已登记实付 {}",self.organization_currency(owner).amount(w.construction_paid[i]))}
                            else {"早期凭证按原账保留".into()};
                        v.push(Project{key:format!("municipality:{}:{i}",d.index()),name:format!("{label}工程"),
                            basis:format!("区 {}，{} 组，已建 {} / {} 期，{cost}，{state}。终止不退已用款料",
                                d.index(),w.blocks[i],w.stage[i],TownWorks::STAGES[i]),
                            external:Some(if lost || self.org_registry.allocation.stopped(owner,"services")
                                {AllocationPhase::Waiting} else {AllocationPhase::Active})});
                    }
                }
            }
        }
        n
    }

    pub(super) fn terminate_municipal_works(&mut self,owner:&str,key:&str)->io::Result<()> {
        let bad=||invalid("该分期工程已结案或不受本组织支配");
        let (d,i)=key.strip_prefix("municipality:").and_then(|k|k.split_once(':')).ok_or_else(bad)?;
        let d=d.parse().ok().and_then(AdminId::from_pixel).ok_or_else(bad)?;
        let i=i.parse::<usize>().ok().filter(|i|*i<4).ok_or_else(bad)?;
        let center=self.macro_economy.local.iter().find_map(|(k,m)|{
            let w=m.town_works.get(&d)?;
            (w.stage[i]>0 && w.stage[i]<TownWorks::STAGES[i] && self.municipal_sponsor(w,d,i)==Some(owner))
                .then(||k.clone())
        }).ok_or_else(bad)?;
        let rows=&mut self.macro_economy.local.get_mut(&center).unwrap().town_works;
        let w=rows.get_mut(&d).unwrap();
        self.org_registry.allocation.cancelled_works.push(CancelledWorks{
            owner:owner.into(),district:d,service:i,stage:w.stage[i],blocks:w.blocks[i],
            paid:w.construction_paid[i],day:self.clock.current_day(),
        });
        w.stage[i]=0;
        w.blocks[i]=0;
        w.sponsor[i]=None;
        w.construction_paid[i]=0;
        if i==3 {w.electric_lamps=false;}
        if w.stage==[0;4] {rows.remove(&d);}
        Ok(())
    }
}

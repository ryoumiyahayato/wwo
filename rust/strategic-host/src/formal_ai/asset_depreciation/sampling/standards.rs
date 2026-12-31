//! Compare two paid gauge returns for the same customer's seven-shift case.
//! Only the receiving shop and the maker on the new return see the comparison.
use super::*;

pub(super) const STANDARD:&str="interchangeable_parts_standards";
const BASIS:[&str;3]=["metric_standards","moving_assembly",SUBJECT];

#[derive(Default,Deserialize,Serialize)]
#[serde(default,deny_unknown_fields)]
pub(super) struct Comparisons {
    previous:BTreeMap<String,Order>,
    contact:BTreeMap<String,[Order;2]>,
    shared:BTreeMap<String,Vec<[Order;2]>>,
}

impl Comparisons {
    pub(super) fn empty(&self)->bool {self.previous.is_empty() && self.shared.is_empty() && self.contact.is_empty()}
    pub(super) fn orders(&self)->impl Iterator<Item=&Order> {
        self.previous.values().chain(self.shared.values().flatten().flatten()).chain(self.contact.values().flatten())
    }
    pub(super) fn mastered(&self,owner:&str,day:i64)->bool {
        self.shared.get(owner).is_some_and(|v|v.len()==STUDIES && v[STUDIES-1][1].closed<=day)
    }
    pub(super) fn previous(&self,buyer:&str)->Option<&str> {
        self.previous.get(buyer).map(|o|o.maker.as_str())
    }
}

fn measured(o:&Order)->bool {
    o.second.is_none() && o.price>0 && crate::calendar::date_at_day(o.opened-1).0>=1942
        && o.cases.iter().all(|c|c.qty==o.target)
}

fn match_pair(a:&Order,b:&Order)->bool {
    a.buyer==b.buyer && a.center==b.center && a.target==b.target && a.maker!=b.maker
        && a.closed<b.opened && measured(a) && measured(b)
}

impl InitialWorld {
    pub(super) fn current_spare_contract(&self,o:&Order,day:i64)->bool {
        let Some(b)=self.funded_site_base(&o.buyer) else {return false};
        let valid=|p:&IndustrialPlant|!self.player_directs(&p.organization())
            || self.technology_v2.spares.signed.get(&p.firm()).is_some_and(|s|s.day<o.opened
                && (s.gauge || s.second.is_some())==o.second.is_some());
        valid(b) && std::iter::once(&o.maker).chain(o.second.iter()).all(|firm|{
            self.funded_site_base(firm).is_some_and(|m|self.spare_pair(b,m,&o.center) && valid(m)
                && self.spare_limit(b,firm,day,true)>0 && self.spare_limit(m,&o.buyer,day,false)>0)
        })
    }

    pub(super) fn select_spare_mills(&self,b:&IndustrialPlant,center:&str,day:i64,
        mills:&[String],busy:&BTreeSet<String>)->Option<(String,Option<String>)> {
        let buyer=b.firm();
        let owner=b.organization();
        let book=&self.technology_v2.spares;
        let mut live=mills.iter().filter(|m|!busy.contains(*m)
            && self.enterprises.lines.get(*m).is_some_and(|l|self.spare_pair(b,&l.plant,center)
                && self.spare_limit(&l.plant,&buyer,day,false)>0 && self.spare_limit(b,m,day,true)>0))
            .collect::<Vec<_>>();
        if live.is_empty() {return None;}
        let signed=book.signed.get(&buyer).filter(|_|self.player_directs(&owner));
        let permitted=|f:&String,split:bool|!self.player_directs(&self.enterprises.lines[f].plant.organization())
            || book.signed.get(f).is_some_and(|s|s.gauge==split);
        if self.technology_known_by(&owner,STANDARD,day-1) && signed.is_none_or(|p|p.second.is_some()) {
            let mut ready=live.iter().copied().filter(|f|permitted(f,true) && self.technology_known_by(
                &self.enterprises.lines[*f].plant.organization(),STANDARD,day-1));
            if let (Some(a),Some(b))=(ready.next(),ready.next()) {return Some((a.clone(),Some(b.clone())));}
        }
        // No substitution for a signed dual-source contract.
        if signed.is_some_and(|p|p.second.is_some()) {return None;}
        if let Some(last)=book.comparisons.previous(&buyer) {
            live.sort_by_key(|m|m.as_str()==last);
        }
        live.into_iter().find(|f|permitted(f,false)).map(|m|(m.clone(),None))
    }

    pub(in crate::formal_bootstrap) fn pending_spare_acceptance(&self,owner:&str,id:&str,day:i64)->bool {
        let book=&self.technology_v2.spares;
        let last=match id {
            STANDARD=>book.comparisons.shared.get(owner).filter(|v|v.len()+1==STUDIES)
                .and_then(|v|v.last()).map(|pair|&pair[1]),
            TOPIC=>book.observations.get(owner).filter(|v|v.len()+1==STUDIES).and_then(|v|v.last()),
            _=>None,
        };
        let Some(o)=last else {return false};
        let Some(b)=self.funded_site_base(&o.buyer) else {return false};
        let Some(m)=self.funded_site_base(&o.maker) else {return false};
        let peer=if owner==b.organization() {m.organization()} else {b.organization()};
        let gap=i64::from(self.technologies()[id].research_days.div_ceil(4))
            *if self.technology_known_by(&peer,id,day) {1} else {2};
        (0..=gap+TERM).contains(&(day-o.closed)) && self.spare_pair(b,m,&o.center)
            && !self.ledger.disputed(&o.key_sale())
            && (id!=STANDARD || self.standard_site(owner))
    }

    fn comparison_interval(&self,owner:&str,peer:&str,o:&Order)->Option<i64> {
        if !BASIS.iter().all(|id|self.technology_known_by(owner,id,o.opened-1)) {return None;}
        let days=i64::from(self.technologies()[STANDARD].research_days.div_ceil(4));
        Some(if self.technology_known_by(peer,STANDARD,o.opened-1) {days} else {days*2})
    }

    pub(super) fn compare_spares(&mut self,o:&Order,buyer:&str,maker:&str) {
        if !measured(o) {return;}
        let Some(a)=self.technology_v2.spares.comparisons.previous.insert(o.buyer.clone(),o.clone())
            .filter(|a|match_pair(a,o)) else {return};
        for (owner,peer) in [(buyer,maker),(maker,buyer)] {
            self.technology_v2.spares.comparisons.contact.insert(owner.into(),[a.clone(),o.clone()]);
            let Some(gap)=self.comparison_interval(owner,peer,o) else {continue};
            if self.technology_known_by(owner,STANDARD,o.closed-1)
                || self.research_committed_from(owner,STANDARD).is_some() {continue;}
            let v=self.technology_v2.spares.comparisons.shared.entry(owner.into()).or_default();
            if v.len()<STUDIES && v.last().is_none_or(|pair|pair[1].closed<a.opened && o.closed-pair[1].closed>=gap) {
                v.push([a.clone(),o.clone()]);
            }
        }
    }

    pub(in crate::formal_bootstrap) fn standard_record(&self,owner:&str,day:i64)->bool {
        self.technology_v2.spares.comparisons.shared.get(owner)
            .and_then(|v|v.first()).is_some_and(|pair|pair[1].closed<=day)
    }

    pub(in crate::formal_bootstrap) fn standard_site(&self,owner:&str)->bool {
        let c=&self.technology_v2.spares.comparisons;
        c.shared.get(owner).into_iter().flatten().chain(c.contact.get(owner)).any(|pair|{
            let Some(b)=self.funded_site_base(&pair[0].buyer) else {return false};
            pair.iter().all(|o|self.funded_site_base(&o.maker).is_some_and(|m|self.spare_pair(b,m,&o.center)))
        })
    }

    pub(in crate::formal_bootstrap) fn standard_evidence(&self,owner:&str)
        ->Option<(&'static str,usize,u32,(&'static str,&'static str))> {
        let rows=self.technology_v2.spares.comparisons.shared.get(owner)?;
        Some((STANDARD,rows.len(),rows.last()?[1].closed as u32,("两厂同额备件实收对照","组")))
    }

    pub(super) fn validate_comparisons(&self)->io::Result<()> {
        let c=&self.technology_v2.spares.comparisons;
        if c.previous.iter().any(|(f,o)|o.buyer!=*f || !measured(o)) {
            return Err(invalid("invalid earlier parts gauge return"));
        }
        for (owner,[a,b]) in &c.contact {
            if !match_pair(a,b) || [&b.buyer,&b.maker].into_iter()
                .all(|f|self.funded_site_base(f).unwrap().organization()!=*owner) {
                return Err(invalid("invalid parts comparison participant"));
            }
        }
        for (owner,v) in &c.shared {
            if v.is_empty() || v.len()>STUDIES {return Err(invalid("invalid parts comparison count"));}
            let mut prev=0;
            for [a,b] in v {
                let customer=self.funded_site_base(&b.buyer).unwrap().organization();
                let mill=self.funded_site_base(&b.maker).unwrap().organization();
                let peer=if owner==&customer {&mill} else {&customer};
                if !match_pair(a,b) || owner!=&customer && owner!=&mill || a.opened<=prev ||
                    self.comparison_interval(owner,peer,b).is_none_or(|gap|prev>0 && b.closed-prev<gap) {
                    return Err(invalid("invalid cross-shop gauge return"));
                }
                prev=b.closed;
            }
        }
        Ok(())
    }
}

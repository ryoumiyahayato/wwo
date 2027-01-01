//! Installed pairs come from two different inspected lines. The receiving
//! factory keeps a full case for itself. Its old, single-mill bins never qualify.
use super::*;
#[path="field/government.rs"]
mod government;
use crate::org_core::parliament::{Bill,is_veto};

#[derive(Clone,Deserialize,Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Issue {
    owner:String, army:String, day:i64, pairs:i64, prior:i64, amount:i64,
}

#[derive(Deserialize,Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Consent {pub(super) day:i64,limit:i64}

impl Order {
    pub(super) fn remaining(&self)->i64 {
        self.qty()-self.used-self.installed.as_ref().map_or(0,|i|i.pairs*2)
    }

    fn pairs(&self,prior:i64)->i64 {
        // Issue shop stock alternately, then use the larger bin alone.
        let left=self.cases.iter().step_by(2).map(|c|c.qty).sum::<i64>();
        let right=self.qty()-left;
        (left-(prior+1)/2).min(right-prior/2).min((self.qty()-prior-self.target)/2).max(0)
    }

    fn reimbursement(&self,n:i64)->Option<i64> {
        let total=i128::from(self.price)+i128::from(self.paid());
        let count=i128::from(self.qty());
        if count<=0 || n<=0 {return None;}
        i64::try_from((total*i128::from(n)*2+count-1)/count).ok().filter(|v|(1..=MAX_AMOUNT).contains(v))
    }

    pub(super) fn field_id(&self)->Option<String> {
        self.installed.as_ref().map(|i|format!("{}:fit:{}:{}:{}:{}",self.key(),i.day,i.army,i.prior,i.pairs))
    }

    pub(super) fn field_label(&self,owner:&str)->Option<String> {
        let i=self.installed.as_ref()?;
        (i.owner==owner).then(||format!("第{}日 · 部队 {} 已装两厂备件各{}件 · 抵检修钢材{}公斤",i.day,i.army,i.pairs,i.pairs*6))
    }
}

impl InitialWorld {
    fn field_consent(&self,owner:&str,day:i64)->i64 {
        if !self.player_directs(owner) {return MAX_AMOUNT;}
        self.technology_v2.spares.consents.get(owner)
            .filter(|c|(1..=TERM).contains(&(day-c.day))).map_or(0,|c|c.limit)
    }

    pub(super) fn fitting_choices(&self,owner:&str)->Vec<(String,String)> {
        let day=self.clock.current_day();
        if self.clock.current_date().year<1942 || !self.player_directs(owner) {return Vec::new();}
        let government=self.political_organization(owner).is_some();
        let mut out=Vec::new();
        let book=&self.technology_v2.spares;
        if government {
            for o in book.orders.values() {
                if let Some(label)=o.field_label(owner) {out.push((String::new(),label));}
            }
        }
        if let Some(c)=book.consents.get(owner) {
            out.push((format!("field:off:{}",c.day),format!("撤回战时备件授权 · 第{}日到期",c.day+TERM)));
        } else if government {
            if let Some(a)=self.ledger.default_account(owner) {
                for cap in [a.available/100,a.available/10].into_iter().filter(|n|*n>0) {
                    out.push((format!("field:{day}:{cap}"),format!(
                        "准本方部队战时就地购装两厂标准件一次 · 仅补检修缺钢 · 28日上限 {}",self.organization_currency(owner).amount(cap))));
                }
            }
        } else if self.technology_known_by(owner,STANDARD,day)
            && self.organization(owner).is_some_and(|o|o.firm.is_some()) {
            out.push((format!("field:{day}:{MAX_AMOUNT}"),
                "准本区战时部队按成本领一次两厂标准件 · 留足一箱自用 · 28日有效".into()));
        }
        out
    }

    pub(super) fn sign_fitting(&mut self,owner:&str,key:&str)->io::Result<()> {
        let day=self.clock.current_day();
        let book=&mut self.technology_v2.spares.consents;
        if key.starts_with("field:off:") {book.remove(owner);}
        else {
            let limit=key.rsplit(':').next().unwrap().parse().map_err(|_|invalid("无效备件额度"))?;
            book.insert(owner.into(),Consent{day,limit});
        }
        Ok(())
    }

    // The inspected recipe consumes 3.25 kg of steel per 3.5 kg fitting
    // with at most 40 g of total residue. Allow only 3 kg toward maintenance.
    pub(in crate::formal_bootstrap) fn install_field_parts(&mut self,id:&str,sources:&[(String,String,bool)],
        missing:i64)->io::Result<(i64,i64)> {
        let day=self.clock.current_day();
        if missing<6 || sources.is_empty() || self.technology_v2.spares.orders.is_empty() {return Ok((0,0));}
        let a=&self.armies.units[id];
        let owner=a.government.clone();
        let Some(district)=self.deployed_district(a) else {return Ok((0,0))};
        if !self.army_supplied_by_home(a) || a.ordnance.peacetime || self.active_opponent(&owner).is_none()
            || a.ordnance.equipment_milli.get("machinery").copied().unwrap_or(0)<2
            || self.org_registry.allocation.stopped(id,"steel") {return Ok((0,0));}
        let cap=self.field_consent(&owner,day);
        if cap==0 {return Ok((0,0));}
        let minute=self.clock.snapshot().total_minutes;
        let Some(treasury)=self.ledger.default_account(&owner) else {return Ok((0,0))};
        let arrears=i64::try_from(self.wages.unpaid_for(treasury.account_id)).unwrap_or(i64::MAX);
        let free=self.discretionary_cash(&owner).saturating_sub(arrears);
        let cash=cap.min(free/if self.player_directs(&owner) {1} else {10});
        if cash<=0 {return Ok((0,0));}
        let Some((firm,holder,account,issue))=self.technology_v2.spares.orders.iter().find_map(|(firm,o)|{
            if o.second.is_none() || o.price<=0 || o.qty()<=0 || o.closed>=day || o.installed.is_some()
                || !sources.iter().any(|(_,c,_)|c==&o.center) {return None;}
            let p=self.funded_site_base(firm)?;
            let holder=p.organization();
            if p.district_id!=district || self.field_consent(&holder,day)==0
                || self.maintenance_principal(p)!=Some((holder.clone(),firm.clone()))
                || self.credit_center(p).ok().as_ref()!=Some(&o.center)
                || self.org_registry.allocation.stopped(&holder,"consumables")
                || self.ledger.disputed(&o.key_sale()) {return None;}
            let limit=cash.min(self.ledger.room_for_receipt(&p.account())?);
            let affordable=i128::from(limit)*i128::from(o.qty())/((i128::from(o.price)+i128::from(o.paid()))*2);
            let pairs=o.pairs(o.used).min(missing/6).min(affordable.min(i128::from(MAX_AMOUNT)) as i64);
            if pairs<=0 {return None;}
            Some((firm.clone(),holder,p.account(),Issue{owner:owner.clone(),army:id.into(),day,
                pairs,prior:o.used,amount:o.reimbursement(pairs)?}))
        }) else {return Ok((0,0))};
        if let Err(e)=self.review_budget_bill(&owner,Bill::Army(1)) {
            if is_veto(&e) {return Ok((0,0));}
            return Err(e);
        }
        let payer=self.ledger.treasury_account(&owner)?;
        let result=(issue.pairs*6,issue.amount);
        let book=&mut self.technology_v2.spares;
        let o=book.orders.get_mut(&firm).unwrap();
        o.installed=Some(issue);
        if let Err(e)=self.ledger.transfer(&o.field_id().unwrap(),&payer,&account,result.1,minute,"purchase",id) {
            o.installed=None;
            return Err(e);
        }
        // Keep the first paid issue past replacement of the buyer's bin.
        // This is a read-only copy, never a second withdrawable inventory.
        book.fittings.entry(owner.clone()).or_insert_with(||o.clone());
        book.consents.remove(&owner);
        book.consents.remove(&holder);
        Ok(result)
    }

    pub(super) fn valid_fitting(&self,o:&Order,now:i64)->bool {
        let Some(i)=&o.installed else {return true};
        let id=o.field_id().unwrap();
        let b=self.funded_site_base(&o.buyer).unwrap();
        o.second.is_some() && o.price>0 && (o.closed+1..=now).contains(&i.day)
            && (0..=o.used).contains(&i.prior) && (1..=o.pairs(i.prior)).contains(&i.pairs)
            && (o.last>=i.day || i.prior==o.used) && o.remaining()>=0 && Some(i.amount)==o.reimbursement(i.pairs)
            && self.ledger.payment_minute(&id).is_some_and(|m|m/MINUTES_PER_DAY==i.day)
            && self.ledger.has_payment(&id,&format!("account:treasury:{}",i.owner),&b.account(),i.amount,"purchase",&i.army)
    }

    pub(super) fn valid_consents(&self,now:i64)->bool {
        self.technology_v2.spares.consents.iter().all(|(owner,c)|(0..=now).contains(&c.day) && now-c.day<=TERM
            && (1..=MAX_AMOUNT).contains(&c.limit) && (self.political_organization(owner).is_some()
                || c.limit==MAX_AMOUNT && self.technology_known_by(owner,STANDARD,c.day)))
    }
}

//! The payer is recovered from the original conversion, never from today's owner.
use super::*;
use crate::{formal_bootstrap::finance::private_credit::PrivateCredit,
    formal_enterprise::IndustrialPlant, tech_pm::Retrofit};

#[derive(Serialize,Deserialize,PartialEq,Eq)]
#[serde(deny_unknown_fields)]
struct Prior {
    target:String, previous:String, buyer:String, account:String,
    acquisition_minute:i64, price:i64, resolved:i64,
    fee:u32, machinery_milli:u32, lines:u32, scale:u32,
}

#[derive(Default,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Signatures {
    until:Option<i64>,
    prior:BTreeMap<String,Prior>,
    // Finance is loaded after PM replay. Reconstruct from the original bills.
    #[serde(skip)]
    payers:BTreeMap<String,String>,
}

impl InitialWorld {
    pub(in crate::formal_bootstrap) fn rolling_pair_for_operator(&self,operator:&str,p:&IndustrialPlant,day:i64)->bool {
        if operator==p.organization() {return self.paid_rolling_pair(p,day,true);}
        if day<2 || p.recipe!="steelworks" {return false;}
        let Some((owner,_,account))=self.industrial_principal(p) else {return false};
        let Ok(center)=self.credit_center(p) else {return false};
        let Ok(recipient)=self.ledger.opening_class_account(&center,0) else {return false};
        let line=self.enterprises.lines.get(&p.firm());
        owner==operator && (day-1..=day).all(|d|{
            let at=d*MINUTES_PER_DAY;
            let key=format!("private-wage:{}:{at}",p.site());
            line.is_none_or(|l|l.method_on(d).is_some_and(|m|m.id=="steelworks.continuous"))
                && !self.ledger.disputed(&key)
                && self.ledger.payment(&key).is_some_and(|pay|pay.minute==at && pay.amount>0
                    && self.ledger.has_payment(&key,&account,&recipient,pay.amount,"wage",&p.site()))
        })
    }

    fn acquisition_at(&self,c:&PrivateCredit,p:&IndustrialPlant,minute:i64,
        old:bool)->Option<(String,String,i64,i64,i64)> {
        let org=p.organization();
        let site=c.sites.get(&org)?;
        let case=c.cases.get(&org)?;
        let buyer=case.acquirer.as_deref()?;
        let settled=case.resolved_day?;
        let day=minute/MINUTES_PER_DAY;
        if buyer==org || case.organization!=org || site.organization!=org || site.site!=p.site()
            || site.firm!=p.firm() || site.operator!=buyer || !site.original_equity_extinguished
            || settled<case.opened_day || day<settled || (!old && day==settled)
            || c.cases.get(buyer).is_some_and(|b| b.opened_day<day) {return None;}
        let owner=self.organization(buyer)?;
        let account=owner.account.as_deref()?;
        let firm=owner.firm.as_deref()?;
        if account==p.account() || site.settlement_account!=account
            || self.ledger.registered_account_owner(account)!=Some(firm) {return None;}
        let verify=|id:&str,from:&str,to:&str| {
            let flow=c.flows.get(id)?;
            if flow.id!=id || flow.from!=from || flow.to!=to || flow.amount<=0
                || flow.kind!="asset_trade" || flow.reference!=org
                || flow.minute>minute || flow.minute/MINUTES_PER_DAY<case.opened_day
                || flow.minute/MINUTES_PER_DAY>settled
                || self.ledger.payment_minute(id)!=Some(flow.minute)
                || !self.ledger.has_payment(id,from,to,flow.amount,"asset_trade",&org) {return None;}
            Some((flow.minute,flow.amount))
        };
        let (at,price)=verify(&format!("private_credit:acquire:{org}"),account,&p.account())?;
        let cash=format!("private_credit:acquired_cash:{org}");
        if c.flows.contains_key(&cash) || self.ledger.payment_minute(&cash).is_some() {
            let (released,_)=verify(&cash,&p.account(),account)?;
            if released<at || released/MINUTES_PER_DAY!=settled {return None;}
        }
        Some((buyer.into(),account.into(),at,price,settled))
    }

    pub(in crate::formal_bootstrap) fn retrofit_signer(&self,p:&IndustrialPlant)->Option<String> {
        let (operator,_,payer)=self.industrial_principal(p)?;
        if !self.organization_operating(&operator) {return None;}
        if operator==p.organization() {
            return (payer==p.account() && !self.private_credit().cases.contains_key(&operator)).then_some(operator);
        }
        let (buyer,account,..)=self.acquisition_at(self.private_credit(),p,self.clock.snapshot().total_minutes,false)?;
        (operator==buyer && payer==account).then_some(operator)
    }

    pub(in crate::formal_bootstrap) fn operator_pm_known_on(&self,operator:&str,p:&IndustrialPlant,tech:&str,day:i64)->bool {
        // New construction is commissioned by the investing organization
        // before the proposed plant has a ledger account or operating site.
        if day!=self.clock.current_day() {return false;}
        if self.funded_site_base(&p.firm()).is_some() {
            if self.retrofit_signer(p).as_deref()!=Some(operator) {return false;}
            if operator==p.organization() {
                return self.site_pm_known_on(operator,&p.polity,&p.recipe,tech,day);
            }
        }
        if !self.technology_known_by(operator,tech,day) {return false;}
        if !matches!(tech,"continuous_rolling"|"synthetic_fibres"|"automatic_regulators") {return true;}
        crate::tech_pm::expansion::trial(tech).is_some_and(|t|
            crate::tech_pm::catalog().method(t.method).is_ok_and(|m|
                m.recipe==p.recipe && self.extension_market_ready(p,m,true)))
    }

    pub(super) fn retrofit_authority(&self,p:&IndustrialPlant,j:&Retrofit)->Option<String> {
        let key=j.receipt(&p.site());
        let firm=self.ledger.payment_party(&key,true)?;
        if firm==p.firm() {return Some(p.organization());}
        let book=self.technology_v2.signatures.as_ref()?;
        if let Some(prior)=book.prior.get(&key) {
            return (prior.target==j.target_id && book.until.is_some_and(|end|j.started_minute<end)
                && self.ledger.registered_account_owner(&prior.account)==Some(firm)).then(||p.organization());
        }
        let buyer=match book.payers.get(&key) {
            Some(buyer)=>buyer.clone(),
            None=>self.acquisition_at(self.private_credit(),p,j.started_minute,false)?.0,
        };
        (self.organization(&buyer)?.firm.as_deref()==Some(firm)).then_some(buyer)
    }

    /// FacilityPmState has checked fee, equipment and predecessor. Match the
    /// very same posting against the legal account before technology replay.
    pub(in crate::formal_bootstrap) fn validate_retrofit_signatures(&mut self,c:&PrivateCredit,no_v2:bool)->io::Result<()> {
        let limit=self.clock.snapshot().total_minutes.saturating_add(1);
        let saved=self.technology_v2.signatures.as_ref().filter(|_|!no_v2);
        let until=match saved {Some(b)=>b.until,None=>Some(limit)};
        if until.is_some_and(|end|!(1..=limit).contains(&end)) {return Err(invalid("invalid PM import boundary"));}
        let mut result=Signatures{until,..Default::default()};
        for line in self.enterprises.lines.values() {
            let p=&line.plant;
            let org=p.organization();
            let mut previous=p.recipe.as_str();
            for j in line.state.contracts() {
                let key=j.receipt(&p.site());
                let day=j.started_minute/MINUTES_PER_DAY;
                let payer=if self.ledger.payment_party(&key,true)==Some(p.firm().as_str()) {
                    if c.cases.get(&org).is_some_and(|b| b.opened_day<day)
                        || c.flows.get(&format!("private_credit:acquire:{org}")).is_some_and(|f|f.minute<j.started_minute) {
                        return Err(invalid("conversion charged to closed plant"));
                    }
                    p.account()
                } else {
                    let old=until.is_some_and(|end|j.started_minute<end)
                        && saved.is_none_or(|b|b.prior.contains_key(&key));
                    let (buyer,account,acquisition_minute,price,resolved)=self.acquisition_at(c,p,j.started_minute,old)
                        .ok_or_else(||invalid("missing original conversion acquisition"))?;
                    if old {
                        result.prior.insert(key.clone(),Prior{target:j.target_id.clone(),previous:previous.into(),
                            buyer,account:account.clone(),acquisition_minute,price,resolved,
                            fee:j.paid_centimes,machinery_milli:j.machinery_milli,lines:j.lines,scale:j.scale});
                    } else {
                        result.payers.insert(key.clone(),buyer);
                    }
                    account
                };
                let market=self.macro_economy.markets().get(&p.polity).ok_or_else(||invalid("unknown PM market"))?;
                let seller=crate::formal_ledger::Ledger::market_account_id(&market.id);
                if !self.ledger.has_payment(&key,&payer,&seller,i64::from(j.paid_centimes),
                    "capital_equipment",&format!("{previous}:{}",j.target_id)) {
                    return Err(invalid("wrong conversion payer or target"));
                }
                previous=&j.target_id;
            }
        }
        if saved.is_some_and(|b| b.prior!=result.prior) {return Err(invalid("changed legacy conversion receipt"));}
        self.technology_v2.signatures=Some(result);
        Ok(())
    }
}

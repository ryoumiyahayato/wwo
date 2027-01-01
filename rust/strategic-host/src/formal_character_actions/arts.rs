use super::*;
use crate::formal_bootstrap::{market_party::OrgId,organization_registration::GovernmentAnchor,tech::Adoption};
use crate::org_core::{Actor,OrgAction,PermissionDecision};

const TOPIC:&str="arts_funding";
// A closing class can first claim the day after the issue was printed.
fn week(now:i64)->i64 {(now-MINUTES_PER_DAY).div_euclid(ISSUE_INTERVAL)}

struct Claim {
    recipient:String,
    issue:i64,
    price:i64,
    donor:GovernmentAnchor,
    previous:bool,
    period:i64,
}

impl Claim {
    fn order(&self)->String {format!("arts_{}_{}",self.donor.0,self.period)}
    fn key(&self)->String {format!("{}:{}:{}:{}",self.order(),self.recipient,self.issue,self.price)}
}

impl InitialWorld {
    // Only the current uncontroverted weekly transfer counts. Walk backwards
    // from that debit. An older debit has first claim on earlier dues.
    pub(super) fn dues_paid_room(&self,id:&str,r:&Reading)->bool {
        let Ok(org)=OrgId::new(id) else{return false};
        let [transfer,print]=r.tickets();
        if self.ledger.disputed(&print) || self.ledger.disputed(&transfer){return false;}
        let purpose=format!("organization_dues:{id}");
        let mut debit=0i128;
        let mut found=false;
        for row in self.ledger.org_fund_receipts(&org){
            if !found {
                if row.id!=transfer {continue;}
                if row.incoming || row.amount!=r.price*r.copies {return false;}
                found=true;
            }
            if row.minute<self.clock.snapshot().total_minutes-ISSUE_INTERVAL || self.ledger.disputed(row.id){break;}
            if !row.incoming {debit+=i128::from(row.amount);}
            else if row.kind=="service_fee" && (row.reference==purpose || row.reference=="civic_entry") {
                debit-=i128::from(row.amount);
                if debit<=0 {return true;}
            }
        }
        false
    }

    // Preserve last week's award while the association is still subscribing.
    // A lapsed local programme does not retain or inherit priority.
    pub(super) fn arts_receipts(&self)->impl Iterator<Item=String> + '_ {
        let cutoff=(week(self.clock.snapshot().total_minutes)-1)*ISSUE_INTERVAL;
        self.character_actions.readings.keys().filter_map(|id|OrgId::new(id).ok())
            .flat_map(move |id|self.ledger.org_fund_receipts(&id)
                .take_while(|r|r.minute>=cutoff)
                .filter(|r|r.incoming && r.id.starts_with("organization_fund:arts_"))
                .map(|r|r.id.to_owned()).collect::<Vec<_>>())
    }

    fn arts_claim(&self,owner:&str)->Option<Claim>{
        if self.character_actions.evening_sites.is_empty(){return None;}
        let actor=self.government_cabinet(owner)?.leader.as_deref()?;
        let org=OrgId::new(owner).ok()?;
        if !self.government_signatory(owner,actor) || !self.personal_signature_available(actor)
            || self.org_registry.can_act_for(Actor::Person(actor),&org,OrgAction::BorrowOrTransferAsset).ok()?
                !=PermissionDecision::Allowed{return None;}
        let donor=self.government_scaffolds().find(|g|g.organization==owner)?.anchor;
        let now=self.clock.snapshot().total_minutes;
        let period=week(now);
        let order=format!("organization_fund:arts_{}_{period}",donor.0);
        if self.ledger.has_payment_batch(&order) || self.ledger.retired_order(&order){return None;}
        let treasury=self.ledger.default_account(owner)?;
        let cap=self.discretionary_cash(owner);
        // One copy per week, for a real cultural sitting only. A new issue
        // must qualify afresh. Last week's winner goes behind other applicants.
        self.character_actions.evening_sites.iter().filter_map(|(id,&(day,issue,_,counts,_))|{
            if day!=self.clock.current_day() || issue/ISSUE_INTERVAL!=period || (!self.gallery_attended(id,issue,day)
                && (counts[9]==0 || counts[..5].iter().all(|n|*n==0) && counts[8]==0)){return None;}
            let (r,p)=self.current_reading(id)?;
            let leader=self.active_coordinator(id)?;
            if r.minute!=issue || !r.room || p.closed || r.price>cap || !self.dues_paid_room(id,r)
                || self.require_coordinator(id,leader).is_err() || self.civic_legality(id)!=Some(CivicLegality::Legal)
                || self.organization_fund(id)?.denomination!=treasury.denomination
                || self.administrative_state.get(*self.administrative_opening.places.get(&p.place)?)?
                    .controlling_government_org_id.as_deref()!=Some(owner){return None;}
            let recipient=OrgId::new(id).ok()?;
            let mut previous=false;
            for row in self.ledger.org_fund_receipts(&recipient).take_while(|x|x.minute>=(period-1)*ISSUE_INTERVAL){
                if row.incoming && row.id.starts_with("organization_fund:arts_") {
                    if week(row.minute)==period{return None;}
                    previous|=row.id==format!("organization_fund:arts_{}_{}:{id}",donor.0,period-1);
                }
            }
            Some(Claim{recipient:id.clone(),issue,price:r.price,donor,previous,period})
        }).min_by_key(|c|(c.previous,c.issue,c.recipient.clone()))
    }

    pub(in crate::formal_bootstrap) fn arts_study_site(&self,owner:&str)->bool{
        self.arts_claim(owner).is_some()
    }

    pub(in crate::formal_bootstrap) fn arts_choice(&self,owner:&str)->Option<(String,String)>{
        if !self.government_signatory(owner,&self.player)
            || !self.technology_known_by(owner,TOPIC,self.clock.current_day()-1){return None;}
        let c=self.arts_claim(owner)?;
        Some((c.key(),format!("签拨本周夜校文艺补助（含临展，仅补会刊） · {} · 第{}日刊一份 · {} 分 · 每周一席，上周受助者后排",
            c.recipient,c.issue/MINUTES_PER_DAY,c.price)))
    }

    pub(in crate::formal_bootstrap) fn sign_arts(&mut self,owner:&str,key:&str)->io::Result<()>{
        if !self.government_signatory(owner,&self.player)
            || !self.technology_known_by(owner,TOPIC,self.clock.current_day()-1){return Err(invalid("文艺拨付权限已变更"));}
        let c=self.arts_claim(owner).filter(|c|c.key()==key).ok_or_else(||invalid("文艺资助名额或实付依据已变更"))?;
        self.grant_organization_funds(&c.order(),c.donor,&self.player.clone(),c.price,
            &BTreeMap::from([(c.recipient,c.price)]))?;
        Ok(())
    }

    pub(super) fn arts_result(&self,id:&str,r:&Reading)->Option<String>{
        let period=week(self.clock.snapshot().total_minutes);
        let org=OrgId::new(id).ok()?;
        if let Some(p)=self.ledger.org_fund_receipts(&org).find(|x|x.incoming
            && week(x.minute)==period && x.id.starts_with("organization_fund:arts_")){
            return Some(format!("本周文艺补助到账 {} 分。下周如有新班，先审其他合格申请。",p.amount));
        }
        let &(day,issue,_,counts,_)=self.character_actions.evening_sites.get(id)?;
        if day!=self.clock.current_day() || issue!=r.minute || issue/ISSUE_INTERVAL!=period || (!self.gallery_attended(id,issue,day)
            && (counts[9]==0 || counts[..5].iter().all(|n|*n==0) && counts[8]==0)) || !self.dues_paid_room(id,r){return None;}
        let place=&self.organization(id)?.place;
        let owner=self.administrative_state.get(*self.administrative_opening.places.get(place)?)?
            .controlling_government_org_id.as_deref()?;
        let g=self.government_scaffolds().find(|g|g.organization==owner)?;
        self.ledger.has_payment_batch(&format!("organization_fund:arts_{}_{period}",g.anchor.0))
            .then(||"本周补助名额已用，本会自担刊款。下周须重新履约，先于本周受助者评审。".into())
    }

    pub(super) fn arts_adoption(&self,owner:&str,out:&mut Adoption<'_>){
        if !out.has(TOPIC){return;}
        let Some(g)=self.government_scaffolds().find(|g|g.organization==owner) else{return};
        let period=week(self.clock.snapshot().total_minutes);
        let prefix=format!("organization_fund:arts_{}_{period}:",g.anchor.0);
        for id in self.character_actions.readings.keys(){
            let ticket=format!("{prefix}{id}");
            if let Some(r)=self.ledger.payment(&ticket).filter(|_|!self.ledger.disputed(&ticket)){
                out.used(TOPIC,r.minute/MINUTES_PER_DAY,id.clone(),r.amount,"分夜校文艺补助");
            }
        }
    }
}

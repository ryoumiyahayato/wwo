//! A local workshop may compare delivered equipment, buy technical drawings,
//! or learn from arriving tradespeople. Only its own settled manufacturing
//! shifts can validate the method. No additional goods or labor are booked here.
#[path="formal_technology_exchange/licenses.rs"]
mod licenses;
pub(super) use licenses::LicenseDesk;
use super::{countries, invalid, GameClock, HostTechnology, InitialWorld, MINUTES_PER_DAY};
use crate::{formal_enterprise::IndustrialPlant, formal_macro::SettlementMode};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, io};

#[derive(Clone,Copy,Debug,Eq,PartialEq,Ord,PartialOrd,Serialize,Deserialize)]
enum Trade { Machine, Railway }
impl Trade {
    fn line(p: &IndustrialPlant) -> Option<Self> {
        match p.recipe.as_str() {
            "machine_works" => Some(Self::Machine), "railway_works" => Some(Self::Railway), _ => None,
        }
    }
    fn cargo(g: &str) -> Option<Self> {
        match g { "machinery" => Some(Self::Machine), "railway_equipment" => Some(Self::Railway), _ => None }
    }
    fn tech(self) -> &'static str { match self { Self::Machine => "machine_tools", Self::Railway => "steam_railway" } }
    fn good(self) -> &'static str { match self { Self::Machine => "machinery", Self::Railway => "railway_equipment" } }
}

#[derive(Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Workshop {
    // A present workshop must identify an actual trade; the enum has no legacy default.
    trade: Trade,
    #[serde(default)] sample: bool,
    #[serde(default)] independent: bool,
    #[serde(default)] school_supervised: bool,
    #[serde(default)] demonstration: bool,
    #[serde(default,skip_serializing_if="Option::is_none")] license: Option<License>,
    #[serde(default,skip_serializing_if="std::ops::Not::not")] calibrated_exhibit: bool,
    #[serde(default,skip_serializing_if="Vec::is_empty")] shift_seals: Vec<ShiftSeal>,
    #[serde(default,skip_serializing_if="Option::is_none")] delivered: Option<DeliverySeal>,
    #[serde(default)] shift_days: u8,
    #[serde(default,skip_serializing_if="Option::is_none")] verified: Option<u32>,
}
#[derive(Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
struct License {
    #[serde(deserialize_with = "crate::formal_save::record_field::id")]
    grantor: String,
    #[serde(deserialize_with = "crate::formal_save::record_field::id")]
    payer: String,
    #[serde(deserialize_with = "crate::formal_save::record_field::id")]
    payee: String,
    #[serde(deserialize_with = "crate::formal_save::record_field::principal")]
    centimes: i64,
    #[serde(deserialize_with = "crate::formal_save::record_field::minute")]
    at: i64,
}
#[derive(Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct ShiftSeal {pub(super) day:u32,pub(super) receipt:String}
#[derive(Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
struct DeliverySeal { seller:String, buyer:String, goods:String, carriage:String, arrived:i64 }

// A registered line has its own account but no settlement override. The
// same line may be projected with that account at checkout, yielding a
// site-qualified invoice. These are alternative lookup keys, not extra
// shifts. shift_present must still authenticate the actual posting.
pub(super) fn shift_receipts(p: &IndustrialPlant, minute: i64) -> [String; 3] {
    let site = p.site();
    let account = p.account();
    [format!("plant:{account}:{minute}"), format!("plant:{site}:{account}:{minute}"),
        format!("private-wage:{site}:{minute}")]
}

pub(in crate::formal_bootstrap) fn shift_present(ledger:&crate::formal_ledger::Ledger,p:&IndustrialPlant,day:u32,receipt:&str)->bool {
    let minute=i64::from(day)*MINUTES_PER_DAY;
    let site=p.site(); let firm=p.firm();
    let Some(from)=ledger.payment_party(receipt,true).and_then(|o|ledger.default_account(o)).map(|a|a.account_id) else{return false;};
    let Some(to)=ledger.payment_party(receipt,false).and_then(|o|ledger.default_account(o)).map(|a|a.account_id) else{return false;};
    let Some(pay)=ledger.payment(receipt) else{return false;};
    if pay.minute!=minute || pay.amount<=0 {return false;}
    let wage=format!("private-wage:{site}:{minute}");
    // No imported stock, material reservation or national figure is evidence
    // for this plant's accepted shift. Both alternatives are real postings.
    if receipt==wage {return ledger.registered_account_owner(from)==Some(firm.as_str()) &&
        ledger.has_payment(receipt,from,to,pay.amount,"wage",&site);}
    let expected=format!("plant:{to}:{minute}"); let located=format!("plant:{site}:{to}:{minute}");
    (receipt==expected || receipt==located) && ledger.registered_account_owner(to)==Some(firm.as_str())
        && ledger.has_payment(receipt,from,to,pay.amount,"goods",&site)
}
impl Workshop {
    fn record_shift(&mut self,day:u32,receipt:String) {
        self.shift_seals.push(ShiftSeal{day,receipt});
        self.shift_days=if self.verified.is_none() {
            self.shift_seals.len().min(4) as u8
        } else {
            self.shift_days.saturating_add(1).min(4)
        };
    }
    fn valid_shift_progress(&self,day:i64)->bool {
        if self.shift_days>4 {return false;}
        if let Some(d)=self.verified {
            return i64::from(d)<=day && self.shift_days>=self.required();
        }
        // Older continuations added sealed shifts to an unsealed legacy counter.
        // The caller authenticates each seal before checking this counter.
        self.shift_days<4 || ((1..=3).contains(&self.shift_seals.len()) && !self.earned_at(day))
    }
    fn earned_at(&self,day:i64)->bool {
        let (shifts,assisted) = self.acceptances(day, |_| true);
        shifts >= 4 || assisted >= 3
    }
    fn acceptances(&self,day:i64,valid:impl Fn(&ShiftSeal)->bool)->(usize,usize) {
        let mut shifts=0; let mut assisted=0;
        for s in self.shift_seals.iter().filter(|s|i64::from(s.day)<=day && valid(s)) {
            shifts+=1;
            let opening=i64::from(s.day.saturating_sub(1))*MINUTES_PER_DAY;
            // Sample delivery does not itself prove acquisition, nor does an anonymous crew.
            if self.license.as_ref().is_some_and(|l|l.at<=opening){assisted+=1;}
        }
        (shifts,assisted)
    }
}
impl Workshop {
    fn new(trade: Trade) -> Self {
        Self { trade,sample:false,independent:false,school_supervised:false,demonstration:false,shift_seals:Vec::new(),delivered:None,license:None,calibrated_exhibit:false,shift_days:0,verified:None }
    }
    // A sample requires a separate comparison shift. Licensed drawings
    // replace layout reconstruction; an instructor replaces setup rehearsal.
    // In every case a local paid manufacturing acceptance shift is mandatory.
    fn required(&self) -> u8 { 1 + u8::from(!self.sample && self.license.is_none() && !self.demonstration) + u8::from(self.license.is_none() && !(self.calibrated_exhibit && self.demonstration)) + u8::from(!self.demonstration && !(self.calibrated_exhibit && self.license.is_some())) }
}

impl HostTechnology {
    pub(in crate::formal_bootstrap) fn earned_workshop_on(&self,org:&str,tech:&str,day:i64)->bool {
        self.workshops.get(org).is_some_and(|w|w.trade.tech()==tech && w.earned_at(day))
    }
    pub(in crate::formal_bootstrap) fn workshop_verified(&self,org:&str,tech:&str,day:i64)->bool{
        self.workshops.get(org).is_some_and(|w|w.trade.tech()==tech && w.verified.is_some_and(|d|i64::from(d)<=day))
    }
}

impl InitialWorld {
    // Return only dated local acceptances. The old workshop flags and
    // undelivered orders cannot reveal a subject or add to these counts.
    pub(in crate::formal_bootstrap) fn local_study_evidence(&self, owner: &str)
        -> Vec<(&str, usize, u32, (&'static str,&'static str))> {
        let book=&self.technology_v2;
        let mut evidence=Vec::new();
        evidence.extend(self.labor_study_evidence(owner));
        evidence.extend(self.postal_practice_evidence(owner));
        evidence.extend(self.print_evidence(owner));
        evidence.extend(self.field_study_evidence(owner));
        evidence.extend(self.spare_evidence(owner));
        evidence.extend(self.grinding_evidence(owner));
        evidence.extend(self.cutter_evidence(owner));
        evidence.extend(self.copying_evidence(owner));
        evidence.extend(self.plate_evidence(owner));
        evidence.extend(self.fitting_evidence(owner));
        evidence.extend(self.yard_evidence(owner));
        evidence.extend(self.road_evidence(owner));
        evidence.extend(book.paid_works.evidence(owner));
        evidence.extend(self.lorry_evidence(owner));
        evidence.extend(self.rubber_evidence(owner));
        evidence.extend(self.train_evidence(owner));
        evidence.extend(book.dealings.evidence(owner));
        evidence.extend(self.station_time_evidence(owner));
        evidence.extend(self.refinery_evidence(owner));
        evidence.extend(self.standard_evidence(owner));
        if let Some((n,d))=book.tariffs.observation(owner) {
            evidence.push(("trade_protection",n,d,("本厂完税到货比对","期")));
        }
        evidence.extend(book.classes.observations(owner).into_iter().map(|(id,n,d)|(id,n,d,("实付校班结课","期"))));
        evidence.extend(book.records.observations(owner).into_iter().map(|(id,n,d)|(id,n,d,("会务核账","期"))));
        evidence.extend(book.municipal.observations(owner).into_iter().map(|(id,n,d)|(id,n,d,("市政实付调查","期"))));
        evidence.extend(book.drills.observations(owner).map(|(id,n,d)|(id,n,d,("驻军实装勤务","次"))));
        evidence.extend(self.motor_evidence(owner).map(|(id,n,d)|(id,n,d,("军车实付接触","次"))));
        evidence.extend(book.sea_trials.observations(owner).map(|(id,n,d)|(id,n,d,("舰艇实付返航","次"))));
        evidence.extend(book.comparisons.observations(owner).map(|(id,n,d)|(id,n,d,("商号异地交收","批"))));
        let (Some(day),Some(plant))=(book.last_closed_day,self.operating_workshop(owner)) else{return evidence};
        fn summary(mut days: impl DoubleEndedIterator<Item = u32>) -> Option<(usize, u32)> {
            let last = days.next_back()?;
            Some((days.count() + 1, last))
        }
        let accepted = |d, receipt: &str| d <= day && shift_present(&self.ledger, plant, d, receipt);
        let practice = book.practice.observations(owner).map(|(id, samples)| {
            (id, summary(samples.iter().filter_map(|s| accepted(s.day, &s.receipt).then_some(s.day))))
        });
        let workshop = book.workshops.get(owner).map(|w| {
            (w.trade.tech(), summary(w.shift_seals.iter().filter_map(|s| accepted(s.day, &s.receipt).then_some(s.day))))
        });
        evidence.extend(practice.chain(workshop).filter_map(|(subject, counts)| {
            let (count, last) = counts?;
            Some((subject,count,last,("本厂验收","班")))
        }));
        evidence
    }

    // Called by the staggered spending review only. A workshop contract
    // still needs the same local mentors and paid shifts after commissioning.
    pub(in crate::formal_bootstrap) fn defer_automatic_study(&self,owner:&str,id:&str)->bool {
        let day=self.clock.current_day();
        if self.shop_process_matches(owner,id) {
            return !self.reservation_advances_workshop(owner);
        }
        self.pending_industrial_acceptance(owner,id,day)
            || self.pending_spare_acceptance(owner,id,day)
            || self.pending_grinding(owner,id,day)
            || self.pending_cutters(owner,id,day)
            || self.pending_copying(owner,id,day)
            || self.pending_plate_acceptance(owner,id,day)
            || self.pending_fitting(owner,id,day)
            || self.pending_yard_work(owner,id,day)
            || self.pending_road_learning(owner,id,day)
            || self.pending_paid_works(owner,id,day)
            || self.pending_lorry(owner,id,day)
            || self.pending_rubber(owner,id,day)
            || self.pending_train_study(owner,id)
            || self.pending_market_contact(owner,id,day)
            || self.pending_station_time(owner,id,day)
            || self.pending_postal_practice(owner,id,day)
            || self.pending_refinery_run(owner,id)
            || self.pending_print_acceptance(owner,id,day)
            || self.pending_class_acceptance(owner,id,day)
            || self.pending_field_acceptance(owner,id,day)
            || self.technology_v2.tariffs.pending(owner,id,day)
            || self.pending_municipal_acceptance(owner,id,day)
            || self.pending_service_acceptance(owner,id,day)
            || self.pending_motor_acceptance(owner,id,day)
            || self.pending_naval_acceptance(owner,id,day)
            || self.pending_civic_acceptance(owner,id,day)
            || self.pending_merchant_acceptance(owner,id,day)
    }

    pub(in crate::formal_bootstrap) fn workshop_acceptances(&self, owner:&str, id:&str) -> (usize,Option<usize>) {
        let Some(plant) = self.operating_workshop(owner) else {return (0,None)};
        let Some(shop) = self.technology_v2.workshops.get(owner).filter(|s|s.trade.tech()==id)
            else {return (0,None)};
        let (count,assisted) = shop.acceptances(self.clock.current_day(),
            |s|shift_present(&self.ledger,plant,s.day,&s.receipt));
        (count, shop.license.as_ref().map(|_|assisted))
    }

    pub(in crate::formal_bootstrap) fn paid_rolling_pair(&self,p:&IndustrialPlant,day:i64,live:bool)->bool {
        if day<2 || p.recipe!="steelworks" {return false;}
        let firm=p.firm();
        let line=self.enterprises.lines.get(&firm);
        // The PM dispatcher temporarily removes the line during its own
        // review. Its predecessor check still requires the continuous mill.
        if !live && line.is_none() {return false;}
        (day-1..=day).all(|d|{
            let key=format!("private-wage:{}:{}",p.site(),d*MINUTES_PER_DAY);
            line.is_none_or(|l|l.method_on(d).is_some_and(|m|m.id=="steelworks.continuous"))
                && (!live || !self.ledger.disputed(&key))
                && u32::try_from(d).is_ok_and(|n|shift_present(&self.ledger,p,n,&key))
        })
    }
    pub(super) fn staffed_technology_shift(&self,firm:&str)->Option<i64> {
        let [ordinary, skilled, _] = self.settled_industry_posts(firm, self.clock.current_day())?;
        ordinary.checked_add(skilled)
    }

    // Enterprise apprenticeships and higher engineering sections require
    // the operating employer's own cleared payroll on this exact shift.
    pub(in crate::formal_bootstrap) fn paid_trade_posts(&self, plant:&IndustrialPlant, day:i64)
        -> Option<([u64; 2], u64)> {
        let posts = self.settled_industry_posts(&plant.firm(), day)?;
        self.commercial_payroll(plant, day)
            .then(|| (IndustrialPlant::training_pairs(posts), posts[1] as u64))
    }

    // Budget review runs after production but before the technology close.
    // Use the current shift and payroll directly; no player visibility filter.
    pub(in crate::formal_bootstrap) fn paid_commercial_shift(&self,p:&IndustrialPlant)->bool {
        self.paid_commercial_shift_on(p,self.clock.current_day())
    }

    pub(in crate::formal_bootstrap) fn paid_commercial_shift_on(&self,p:&IndustrialPlant,day:i64)->bool {
        self.settled_industry_posts(&p.firm(),day).is_some() && self.commercial_payroll(p,day)
    }

    fn commercial_payroll(&self,p:&IndustrialPlant,day:i64)->bool {
        let firm=p.firm();
        let wage=format!("private-wage:{}:{}",p.site(),day*MINUTES_PER_DAY);
        day>0
            && self.industrial_shift_principal(p).is_some_and(|(owner,payer)|owner==p.organization() && payer==firm)
            && !self.ledger.disputed(&wage) && u32::try_from(day).is_ok_and(|d|shift_present(&self.ledger,p,d,&wage))
    }

    pub(in crate::formal_bootstrap) fn last_production_close(&self, owner: &str)
        -> Option<(u32, i64)> {
        let day = self.technology_v2.last_closed_day?;
        if i64::from(day) != self.clock.current_day() || day == 0 { return None; }
        let minute = i64::from(day) * MINUTES_PER_DAY;
        let plant = self.operating_workshop(owner)?;
        let firm = plant.firm();
        let batches = *self.enterprises.industry_daily_batches.get(&firm)?;
        self.settled_industry_posts(&firm, i64::from(day))?;
        let (operator,_,account)=self.industrial_principal(plant)?;
        let wage=format!("private-wage:{}:{minute}",plant.site());
        if operator!=owner {
            // A buyer's first shift must have a named payment after transfer.
            let case=self.private_credit().cases.get(owner)?;
            if case.acquirer.as_ref()!=Some(&operator) || case.resolved_day? >= i64::from(day) {return None;}
            let paid=self.ledger.payment(&wage)?;
            let center=self.credit_center(plant).ok()?;
            let workers=self.ledger.opening_class_account(&center,0).ok()?;
            return (paid.amount>0 && paid.minute==minute && !self.ledger.disputed(&wage)
                && self.ledger.has_payment(&wage,&account,&workers,paid.amount,"wage",&plant.site()))
                .then_some((day,batches));
        }
        shift_receipts(plant, minute)
            .iter().any(|receipt|!self.ledger.disputed(receipt)
                && shift_present(&self.ledger, plant, day, receipt)).then_some((day, batches))
    }

    fn operating_workshop(&self, org:&str)->Option<&IndustrialPlant>{
        let firm=format!("firm:{}",org.strip_prefix("organization:")?);
        let p=&self.enterprises.lines.get(&firm)?.plant;
        (p.organization()==org).then_some(p)
    }
    pub(in crate::formal_bootstrap) fn shop_process_matches(&self,org:&str,tech:&str)->bool{
        self.operating_workshop(org).and_then(Trade::line).is_some_and(|t|t.tech()==tech)
    }
    pub(in crate::formal_bootstrap) fn open_shop_project(&mut self,org:&str,tech:&str)->bool{
        let Some(t)=self.operating_workshop(org).and_then(Trade::line).filter(|t|t.tech()==tech) else{return false};
        let shop=self.technology_v2.workshops.entry(org.to_owned()).or_insert_with(||Workshop::new(t));
        shop.independent=true;shop.school_supervised=false;
        true
    }
    pub(super) fn exchange_government(&self, org:&str)->Option<&str>{
        let p=self.operating_workshop(org)?;
        let d=self.administration().get(p.district_id)?;
        (!d.contested).then_some(d.controlling_government_org_id.as_deref()).flatten()
    }

    fn exchange_supplier(&self, org: &str, country: &str, t: Trade, day: i64) -> bool {
        self.technology_v2.state.blueprints().remembers_at(org, country,t.tech())
            || self.exchange_verified_on(org,t.tech(),day)
            || self.technology_known_by(org,t.tech(),day)
    }
    pub(in crate::formal_bootstrap) fn exchange_verified_on(&self, org: &str, tech: &str, day: i64) -> bool {
        self.technology_v2.earned_workshop_on(org,tech,day)
    }
    pub(in crate::formal_bootstrap) fn validate_exchange_workshops(&self) -> io::Result<()> {
        let now=self.clock.snapshot().total_minutes;
        self.validate_license_desk()?;
        if self.technology_v2.license_offers.iter().any(|id| self.operating_workshop(id).and_then(Trade::line).is_none()){
            return Err(invalid("工艺许可挂牌记录无效。"));
        }
        for (id,w) in &self.technology_v2.workshops {
            let Some(plant)=self.operating_workshop(id) else {return Err(invalid("invalid workshop site"));};
            if w.shift_seals.len()>4 || w.shift_seals.windows(2).any(|v|v[0].day>=v[1].day)
                || w.shift_seals.iter().any(|s|i64::from(s.day)>self.clock.current_day() ||
                    !shift_present(&self.ledger,plant,s.day,&s.receipt))
                || w.delivered.as_ref().is_some_and(|d|!w.sample ||
                    d.buyer!=plant.organization() || d.seller==d.buyer || !(0..=now).contains(&d.arrived)
                    || !self.valid_delivered_sample(d,w.trade)) {
                return Err(invalid("unbacked workshop delivery or manufacturing shift"));
            }
            if self.operating_workshop(id).and_then(Trade::line)!=Some(w.trade) || id.len()>512 || !(w.independent || w.sample || w.demonstration || w.license.is_some())
                || w.calibrated_exhibit && !w.sample || !w.valid_shift_progress(self.clock.current_day())
                || w.license.as_ref().is_some_and(|l| l.grantor==*id || !l.grantor.starts_with("organization:")
                    || self.operating_workshop(&l.grantor).and_then(Trade::line)!=Some(w.trade)
                    || self.operating_workshop(id).and_then(|p|self.ledger.default_account(&p.firm())).is_none_or(|a|a.account_id!=l.payer)
                    || self.operating_workshop(&l.grantor).and_then(|p|self.ledger.default_account(&p.firm())).is_none_or(|a|a.account_id!=l.payee)
                    || l.grantor.len()>512 || l.centimes<=0 || !(0..=now).contains(&l.at) || {
                        let r=format!("patent:{}:{id}",w.trade.tech()); let receipt=format!("{r}:grant");
                        !self.ledger.has_payment(&receipt,&l.payer,&l.payee,l.centimes,"service_fee",&r)
                            || self.ledger.payment_minute(&receipt)!=Some(l.at)
                    }) {
                return Err(invalid("工艺许可或车间验证记录无效。"));
            }
        }
        Ok(())
    }

    // At restore this verifies a posted equipment exchange between these
    // parties, not an archived physical arrival. Consequently the marker is
    // observational only: earned_at never uses it, even to shorten training.
    fn valid_delivered_sample(&self,d:&DeliverySeal,trade:Trade)->bool {
        let (Some(buyer),Some(seller))=(self.operating_workshop(&d.buyer),self.operating_workshop(&d.seller)) else{return false;};
        if Trade::line(buyer)!=Some(trade) || Trade::line(seller)!=Some(trade){return false;}
        let Some(shipment)=d.goods.strip_prefix("goods:formal_shipment:").and_then(|n|n.parse::<u64>().ok()) else{return false;};
        let id=format!("formal_shipment:{shipment}");
        let Some(ticket)=d.carriage.strip_prefix("carriage:").and_then(|n|n.parse::<u64>().ok()) else{return false;};
        if d.goods!=format!("goods:{id}") || d.carriage!=format!("carriage:{ticket}"){return false;}
        let (Some(g),Some(f))=(self.ledger.payment(&d.goods),self.ledger.payment(&d.carriage)) else{return false;};
        let account=|sender|self.ledger.payment_party(&d.goods,sender)
            .and_then(|o|self.ledger.default_account(o)).map(|a|a.account_id);
        let (Some(from),Some(to))=(account(true),account(false)) else{return false;};
        g.amount>0 && f.amount>0 && g.minute<=d.arrived && f.minute<=d.arrived
            && self.ledger.registered_account_owner(from)==Some(buyer.firm().as_str())
            && self.ledger.registered_account_owner(to)==Some(seller.firm().as_str())
            && self.ledger.has_payment(&d.goods,from,to,g.amount,"goods",&id)
            && self.ledger.has_payment(&d.carriage,from,crate::formal_ledger::TRANSPORT_ACCOUNT,f.amount,"freight",&id)
    }

    pub(in crate::formal_bootstrap) fn workshop_license_receipts(&self) -> impl Iterator<Item=String> + '_ {
        self.technology_v2.workshops.iter().filter(|(_,w)|w.license.is_some())
            .map(|(id,w)|format!("patent:{}:{id}:grant",w.trade.tech())).chain(self.exhibition_receipts()).chain(self.retained_research_payments())
            .chain(self.technology_v2.practice.receipts())
            .chain(self.rolling_practice_receipts())
            .chain(self.technology_v2.records.receipts())
            .chain(self.print_receipts())
            .chain(self.class_receipts())
            .chain(self.technology_v2.tariffs.receipts())
            .chain(self.technology_v2.municipal.receipts())
            .chain(self.report_receipts())
            .chain(self.technology_v2.drills.receipts())
            .chain(self.technology_v2.sea_trials.receipts())
            .chain(self.technology_v2.workshops.values().flat_map(|w|w.shift_seals.iter().map(|s|s.receipt.clone())
                .chain(w.delivered.iter().flat_map(|d|[d.goods.clone(),d.carriage.clone()]))))
    }

    fn exchange_plants(&self) -> BTreeMap<(String, Trade),Vec<(String,String)>> {
        let mut map=BTreeMap::new();
        let Some(book)=&self.administrative_market_book else {return map};
        for (firm,line) in &self.enterprises.lines {
            let p=&line.plant;
            let Some(t)=Trade::line(p) else {continue};
            if self.enterprises.construction.removed(firm) {continue;}
            let Some(center)=self.macro_economy.markets().get(&p.polity)
                .and_then(|m|book.plant_market(p,&m.id)) else {continue};
            map.entry((center.to_owned(),t)).or_insert_with(Vec::new)
                .push((p.organization(),p.polity.clone()));
        }
        map
    }

    // Old pending exhibitions may have retained just their freight invoice.
    // They can still settle, but a new comparison needs both original parties.
    pub(super) fn exhibition_parties_match(&self, shop: &str, guest: &str,
        shipment: &str, ticket: u64, arrived: i64) -> bool {
        let goods = format!("goods:{shipment}");
        let Some(firm) = self.ledger.payment_party(&goods, false) else { return false };
        let Some(line) = self.enterprises.lines.get(firm) else { return false };
        let Some(trade) = Trade::line(&line.plant) else { return false };
        let seller = line.plant.organization();
        self.exchange_government(&seller) == Some(guest) && seller != shop
            && self.valid_delivered_sample(&DeliverySeal {
                seller, buyer: shop.into(), goods, carriage: format!("carriage:{ticket}"), arrived,
            }, trade)
    }

    pub(super) fn receive_exchange_equipment(&mut self, boundary:GameClock, contacts: &mut super::contacts::Contacts)->io::Result<()> {
        let minute=boundary.snapshot().total_minutes;
        // No shipment row, no scan of the enterprise register.
        let mut lots=Vec::new();
        for s in self.macro_economy.last_arrivals() {
            let Some(t)=Trade::cargo(&s.commodity) else {continue};
            let Some(c)=&s.carriage else {continue};
            let SettlementMode::InternalReference(terms)=&c.settlement else {continue};
            let Some([from,to])=&c.stock_markets else {continue};
            if !c.locally_made_equipment || s.origin==s.destination || c.returning || c.held || c.fare_centimes<=0 ||
                c.arrival_minute<=minute-MINUTES_PER_DAY || c.arrival_minute>minute ||
                s.received_units()<1.0 || c.import_duties.is_none() || !s.valid_invoice()
                || !s.check_payments(c,&self.ledger,from,to) {continue;}
            let Some(dispatch)=super::contacts::named_dispatch(&self.ledger,&s.id,c.reservation,
                s.dispatch_hour,c.arrival_minute) else {continue};
            // Check live parties only for a new observation. A subsequent
            // acquisition or dispute cannot invalidate an archived sample.
            if ![&terms.seller,&terms.buyer].into_iter().all(|party| {
                let org=party.org.as_str();
                self.market_firm(&party.org).ok().as_ref()==Some(party) && self.organization_operating(org)
                    && self.operating_workshop(org).and_then(|p|self.industrial_principal(p))
                        .is_some_and(|(owner,firm,account)|owner==org && firm==party.firm && account==party.account)
            }) {continue;}
            let contract=(terms.seller.org.as_str().to_owned(),terms.buyer.org.as_str().to_owned());
            lots.push((t,from.clone(),to.clone(),s.origin.clone(),s.destination.clone(),contract,
                (s.id.clone(),c.reservation,s.dispatch_hour,c.fare_centimes,terms.buyer.account.clone(),dispatch)));
        }
        if lots.is_empty(){return Ok(())}
        let lines=self.exchange_plants();
        for (t,from,to,origin,dest,contract,freight) in lots {
            let Some(sellers)=lines.get(&(from,t)) else {continue};
            let Some(buyers)=lines.get(&(to,t)) else {continue};
            let (id,carriage,hour,fare,payer,dispatch)=freight;
            let dispatch_day=dispatch/MINUTES_PER_DAY;
            let Some(exporter)=sellers.iter().find(|(id,polity)| *polity==origin &&
                id==&contract.0 &&
                self.technology_known_by(id,t.tech(),dispatch_day)) else {continue};
            // This comparison is visible only to the two contracting shops.
            let eligible=|(id,polity): &(String,String)| *polity==dest &&
                id==&contract.1 &&
                self.exchange_government(&exporter.0).zip(self.exchange_government(id)).is_some_and(|(a,b)|a!=b) &&
                !self.exchange_supplier(id,polity,t,boundary.current_day());
            let local_buyer=buyers.iter().any(|(id,polity)| *polity==dest && id==&contract.1);
            let mut buyers=buyers.iter().filter(|p|eligible(p));
            let workshop=buyers.clone().find(|(id,_)|self.technology_v2.workshops.get(id).is_none_or(|w|!w.sample));
            // The seal dates the close that observed delivery and may review
            // a license. Payment deadlines above use physical arrival instead.
            let delivery=DeliverySeal{seller:contract.0.clone(),buyer:contract.1.clone(),goods:format!("goods:{id}"),
                carriage:format!("carriage:{carriage}"),arrived:minute};
            if !self.valid_delivered_sample(&delivery,t){continue;}
            if local_buyer {
                contacts.delivered(self, &contract.0, &contract.1, dispatch_day);
            }
            if let Some((shop,_))=workshop.or_else(||buyers.next()) {
                self.register_delivered_exhibit(&exporter.0,shop,id,carriage,hour,fare,payer,minute);
            }
            let Some((org,_))=workshop else{continue};
            let w=self.technology_v2.workshops.entry(org.clone()).or_insert_with(||Workshop::new(t));
            w.sample=true;w.delivered=Some(delivery);
        }
        Ok(())
    }

    // A grant signed at the close can only shorten the next three shifts.
    // Process today's acceptance first, even if delivery preceded payroll.
    pub(super) fn review_delivered_licenses(&mut self,minute:i64,
        mut introductions:std::collections::BTreeSet<(String,String)>)->io::Result<()> {
        if self.technology_v2.license_offers.is_empty() {return Ok(());}
        introductions.extend(self.technology_v2.workshops.iter().filter_map(|(org,w)| {
            let seal=w.delivered.as_ref()?;
            (seal.arrived==minute && w.license.is_none() && w.shift_seals.is_empty()
                && self.technology_v2.license_offers.contains(&seal.seller)
                && self.research_progress(org).is_some_and(|p|p.technology==w.trade.tech())
                && !self.ledger.disputed(&seal.goods) && !self.ledger.disputed(&seal.carriage)
                && self.valid_delivered_sample(seal,w.trade))
                .then(||(org.clone(),seal.seller.clone()))
        }));
        for (org,seller) in introductions {
            let Some(t)=self.operating_workshop(&org).and_then(Trade::line) else {continue};
            // A worker introduces the firms; only the existing signed
            // research reservation authorizes an autonomous purchase.
            if !self.technology_v2.license_offers.contains(&seller)
                || self.paid_workshop_priority(&org,t.tech(),None).is_none() {continue;}
            let fee=i64::from(self.technologies()[t.tech()].research_days);
            if self.patent_request(&org).is_some() {continue;}
            self.settle_workshop_license(&seller,&org,t,fee,minute)?;
        }
        Ok(())
    }
    fn settle_workshop_license(&mut self,seller:&str,buyer:&str,t:Trade,fee:i64,minute:i64)->io::Result<bool>{
        if !self.useful_license(buyer,seller,t,fee,minute) {return Ok(false);}
        let Some(firm)=self.organization(buyer).and_then(|o|o.firm.as_deref()) else {return Ok(false)};
        let Some(line)=self.enterprises.lines.get(firm).filter(|l|Trade::line(&l.plant)==Some(t)) else {return Ok(false)};
        let b=&line.plant;
        let Some(s)=self.organization(seller) else {return Ok(false)};
        if b.polity==s.unit || !self.exchange_supplier(seller,&s.unit,t,self.clock.current_day()) ||
            self.exchange_supplier(buyer,&b.polity,t,self.clock.current_day()){return Ok(false)}
        let Some(from)=self.ledger.default_account(firm).filter(|a|a.account_id==b.account() && a.available>=fee) else {return Ok(false)};
        let Some(to)=s.firm.as_deref().and_then(|f|self.ledger.default_account(f))
            .filter(|a|s.account.as_deref()==Some(a.account_id)) else {return Ok(false)};
        if self.ledger.room_for_receipt(to.account_id).is_none_or(|n|n<fee)
            || from.account_id==to.account_id || from.denomination!=to.denomination {return Ok(false);}
        let (from,to)=(from.account_id.to_owned(),to.account_id.to_owned());
        let reference=format!("patent:{}:{buyer}",t.tech());
        self.ledger.transfer(&format!("{reference}:grant"),&from,&to,fee,minute,"service_fee",&reference)?;
        self.technology_v2.workshops.entry(buyer.to_owned()).or_insert_with(||Workshop::new(t)).license=
            Some(License{grantor:seller.to_owned(),payer:from,payee:to,centimes:fee,at:minute});
        Ok(true)
    }

    /// This migration callback proves arrival of a literate cohort, not their
    /// previous craft, employer, signed teaching shift, or receiving shop.
    /// Residents and local skill pools are already moved by migration.
    pub(in crate::formal_bootstrap) fn receive_workshop_technicians(&mut self,_from:&str,_to:&str){}

    pub(in crate::formal_bootstrap) fn patent_offer(&self,org:&str)->Option<(&'static str,bool)> {
        let p=self.operating_workshop(org)?;
        let t=Trade::line(p)?;
        let listed=self.technology_v2.license_offers.contains(org);
        (listed || self.may_supply_drawings(org,t)).then_some((t.tech(),listed))
    }

    fn workshop_capacity(&self,pool:&str,day:u32)->u64 {
        let school=self.population.industrial_school_claims(pool,i64::from(day));
        let away=self.migration_reserved_at(pool).saturating_add(school).saturating_add(self.research_post(pool,i64::from(day))).saturating_add(self.phone_mentor(pool));
        self.population.school_qualifications(pool)[1].saturating_sub(away).saturating_sub(self.flight_mentors(pool,i64::from(day)))
    }

    // Both the allocation and the next review use the same closed shift.
    // Stable sort preserves the original firm order for equal timestamps.
    fn workshop_queue(&self,day:u32,pool:Option<&str>)->Vec<(i64,String,Trade,String)> {
        let mut queue=Vec::new();
        let minute=i64::from(day)*MINUTES_PER_DAY;
        for (firm,&count) in &self.enterprises.industry_daily_batches {
            if count<=0 {continue;}
            let Some(p)=self.enterprises.lines.get(firm).map(|l|&l.plant) else {continue};
            if pool.is_some_and(|key|key!=p.labor_pool) {continue;}
            let Some(t)=Trade::line(p) else {continue};
            if !p.outputs.get(t.good()).is_some_and(|q|*q>0) ||
                !p.inputs.get("steel").is_some_and(|q|*q>0) || !p.method.as_ref().is_some_and(|m|m.hours_per_worker>0 &&
                    m.labor.iter().any(|l|l.workers>0 && l.occupation_id=="skilled_worker")) {continue;}
            let org=p.organization();
            let Some((operator,payer,account))=self.industrial_principal(p) else {continue};
            if operator!=org || payer!=*firm || self.wages.unpaid_for(&account)>0
                || self.enterprises.stopped.contains(firm) || self.org_registry.allocation.stopped(&org,"production")
                || self.staffed_technology_shift(firm).is_none_or(|staff|staff<2)
                || self.technology_v2.workshops.get(&org).is_some_and(|w|w.earned_at(i64::from(day)) || w.trade!=t)
            {continue;}
            let candidates=shift_receipts(p, minute);
            if candidates.iter().any(|r|self.ledger.disputed(r)) {continue;}
            let Some(receipt)=candidates.into_iter().find(|r|shift_present(&self.ledger,p,day,r)) else {continue;};
            // Forward estimates include signed reservations that start next shift.
            let priority_day=pool.is_none().then_some(day);
            let signed=self.paid_workshop_priority(&org,t.tech(),priority_day)
                .or_else(||self.returning_workshop(&org,t.tech(),i64::from(day)));
            // A paid contract still needs its own sealed shifts. A spontaneous
            // comparison cannot teach an existing holder the same process.
            if signed.is_none() && self.technology_known_by(&org,t.tech(),i64::from(day)) {continue;}
            queue.push((signed.unwrap_or(i64::MAX),firm.clone(),t,receipt));
        }
        queue.sort_by_key(|row|row.0);
        queue
    }

    pub(in crate::formal_bootstrap) fn workshop_days(&self,org:&str,id:&str)->Vec<i64> {
        self.technology_v2.workshops.get(org).filter(|w|w.trade.tech()==id)
            .map(|w|w.shift_seals.iter().map(|s|i64::from(s.day)).collect()).unwrap_or_default()
    }

    pub(in crate::formal_bootstrap) fn workshop_block(&self,org:&str)->Option<&'static str> {
        let Some(p)=self.operating_workshop(org) else {return Some("无在册工场");};
        if self.maintenance_principal(p)!=Some((org.into(),p.firm())) {return Some("原厂经营权或开工许可失效");}
        if self.enterprises.stopped.contains(&p.firm()) || self.org_registry.allocation.stopped(org,"production") {
            return Some("生产已停");
        }
        let Some(day)=self.technology_v2.last_workshop_shift_day else {return Some("尚无结算班");};
        if !(0..=1).contains(&(self.clock.current_day()-i64::from(day))) {return Some("近期没有结算班");}
        let cap=self.workshop_capacity(&p.labor_pool,day);
        if cap==0 {return Some("本工区无空闲导师");}
        let queue=self.workshop_queue(day,Some(&p.labor_pool));
        let Some(i)=queue.iter().position(|r|r.1==p.firm()) else {return Some("未取得足员实产班的结清凭据");};
        (i as u64>=cap).then_some("导师班额已由在先合同占用")
    }

    fn reservation_advances_workshop(&self,org:&str)->bool {
        let Some(day)=self.technology_v2.last_workshop_shift_day else {return false};
        if !(0..=1).contains(&(self.clock.current_day()-i64::from(day))) {return false;}
        let Some(p)=self.operating_workshop(org) else {return false};
        let cap=self.workshop_capacity(&p.labor_pool,day);
        if cap==0 {return false;}
        let queue=self.workshop_queue(day,Some(&p.labor_pool));
        let ahead=queue.iter().take_while(|r|r.0!=i64::MAX).count() as u64;
        let firm=p.firm();
        ahead<cap && queue.iter().position(|r|r.1==firm).is_some_and(|index|index as u64>=cap)
    }
    pub(super) fn verify_exchange_shifts(&mut self,day:u32,introductions:&std::collections::BTreeSet<(String,String)>){
        // A world-close retry must not allocate a used mentor to a different
        // firm. Old saves have only the parent close watermark.
        if self.technology_v2.last_closed_day.is_some_and(|d| d >= day)
            || self.technology_v2.last_workshop_shift_day.is_some_and(|d| d >= day) { return; }
        // Engineer credentials and salaried technician headcounts are not
        // disjoint cohorts. Keep one shared usage count for each labor pool.
        let mut mentors=BTreeMap::<String,(u64,u64)>::new();
        let ids=countries(&self.sources).map(|(i,s)|(s.to_owned(),i)).collect::<BTreeMap<_,_>>();
        let mut queue=self.workshop_queue(day,None);
        if !introductions.is_empty() {
            let receiving=introductions.iter().filter_map(|(org,_)|
                self.organization(org)?.firm.as_deref()).collect::<std::collections::BTreeSet<_>>();
            // Only spontaneous shifts compete for a comparison slot.
            // Signed reservations keep the whole head of the queue in order.
            let unpaid=queue.partition_point(|r|r.0!=i64::MAX);
            queue[unpaid..].sort_by_key(|r|!receiving.contains(r.1.as_str()));
        }
        for (_,firm,t,receipt) in queue {
            let p=&self.enterprises.lines[&firm].plant;
            let org=p.organization();
            let (school,used)=mentors.entry(p.labor_pool.clone())
                .or_insert_with(||(self.workshop_capacity(&p.labor_pool,day),0));
            if *used>=*school {continue;}
            *used+=1;
            let w=self.technology_v2.workshops.entry(org).or_insert_with(|| {
                let mut w=Workshop::new(t); w.independent=true; w.school_supervised=true; w
            });
            w.record_shift(day,receipt);
            if w.verified.is_none() && w.earned_at(i64::from(day)) {
                w.verified=Some(day);
                if let Some(&country)=ids.get(&p.polity) {
                    self.technology_v2.state.attest_local_practice(crate::tech_v2::diffusion::Site{
                        country,locality:p.district_id.index() as u32},t.tech());
                }
            }
        }
        self.technology_v2.last_workshop_shift_day=Some(day);
    }
}

impl InitialWorld {
    pub(super) fn certify_exhibition_sample(&mut self, shop: &str) {
        if let Some(w)=self.technology_v2.workshops.get_mut(shop) {
            if w.sample && w.verified.is_none() { w.calibrated_exhibit=true; }
        }
    }
}

#[cfg(test)]
mod b3_receipt_tests {
    use super::*;
    #[test]
    fn b3_legacy_paid_pm_is_not_a_new_workshop_license() -> io::Result<()> {
        use crate::tech_pm::{FacilityPmState,FacilitySnapshot};
        use crate::formal_enterprise::Line;
        // Purpose-built old-wire component fixture: actual registered machine
        // shop and actual conversion payment. Unreceipted workshop flag has
        // exactly the shape accepted by the old implementation and no new
        // learning witness. No mock economic outputs are created.
        let mut world=crate::formal_bootstrap::WorldBootstrap::load()?.create("german_empire")?;
        let org="organization:siemens_halske";
        let firm="firm:siemens_halske";
        let plant=world.funded_site_base(firm).unwrap().clone();
        assert_eq!(plant.recipe,"machine_works");
        world.technology.dated_enterprise_opening=false; // source mode of imported legacy workshop
        assert!(!world.technology_known_by(org,"machine_tools",0));
        let mut old=Workshop::new(Trade::Machine);
        old.independent=true;old.school_supervised=true;old.shift_days=4;old.verified=Some(4);
        world.technology_v2.workshops.insert(org.into(),old);
        let target="machine_works.ground";
        let method=crate::tech_pm::catalog().method(target)?;
        let site=plant.site();let account=plant.account();
        let contractor="account:b3_legacy_paid_contractor";
        let sponsor="account:b3_legacy_paid_sponsor";
        world.ledger.open_firm("firm:b3_legacy_paid_contractor",contractor,20)?;
        world.ledger.open_firm("firm:b3_legacy_paid_sponsor",sponsor,500_000)?;
        world.ledger.transfer("b3-old-payroll-funds",sponsor,&account,200_000,0,"service_fee",&site)?;
        let minute=8*MINUTES_PER_DAY;
        let receipt=format!("tech_pm:{site}:{minute}");
        world.clock.advance_minutes(minute)?;
        let fee=i64::from(method.retrofit_centimes);
        world.ledger.transfer(&receipt,&account,contractor,fee,minute,
            "capital_equipment","machine_works:machine_works.ground")?;
        world.ledger.transfer(&format!("{receipt}:equipment"),&account,contractor,100,minute,
            "capital_equipment",&receipt)?;
        let wire=serde_json::json!({"key":site,"current_id":"machine_works","as_of_minute":minute,
            "retrofit":{"target_id":target,"paid_centimes":fee,"machinery_milli":method.equipment_milli["machinery"],
                "remaining_days":method.retrofit_days,"started_minute":minute,"lines":1,"scale":1,
                "equipment_cost":100,"payer":account,"contractor":contractor}});
        let witnessed=FacilityPmState::restore(crate::tech_pm::catalog(),
            serde_json::from_value::<FacilitySnapshot>(wire.clone())?,&world.ledger,world.clock)?;
        world.enterprises.lines.insert(firm.into(),Line::install(&plant,witnessed)?);
        let contract=|w:&InitialWorld| {
            let job=w.production_method(firm).unwrap().retrofit().unwrap();
            w.contracted_pm_known_on(&plant,job,"machine_tools")
        };
        assert!(!contract(&world));
        assert!(world.admit_legacy_paid_pm(false).is_ok()); // modern load cannot implicitly import an old flag
        assert!(!contract(&world));
        world.admit_legacy_paid_pm(true)?;
        assert!(contract(&world));
        assert!(!world.technology_known_by(org,"machine_tools",world.clock.current_day()));
        assert!(world.admit_legacy_paid_pm(false).is_ok());
        assert!(world.admit_legacy_paid_pm(true).is_err()); // cannot run the original import twice
        world.technology_v2.legacy_paid_pm.get_mut(&receipt).unwrap().target="machine_works.assembly".into();
        assert!(!contract(&world));assert!(world.admit_legacy_paid_pm(false).is_err());
        let mut changed=wire;
        changed["retrofit"]["paid_centimes"]=serde_json::json!(fee+1);
        assert!(FacilityPmState::restore(crate::tech_pm::catalog(),serde_json::from_value(changed)?,&world.ledger,world.clock).is_err());
        Ok(())
    }

    #[test]
    fn b3_shift_witness_requires_this_site_and_day_real_ledger() -> io::Result<()> {
        use crate::formal_ledger::{producer_clearing::PlantInvoice,Ledger};
        let mut w=crate::formal_bootstrap::WorldBootstrap::load()?.create("german_empire")?;
        let p=w.industrial_plants().find(|(p,_)|p.recipe=="machine_works" &&
            w.ledger.default_account(&p.firm()).is_some()).expect("registered machine works").0.clone();
        let other=w.industrial_plants().find(|(other,_)|other.firm()!=p.firm()).unwrap().0.clone();
        let market=w.macro_economy.markets()[&p.polity].id.clone();
        let market_account=Ledger::market_account_id(&market);
        let site=p.site(); let firm=p.firm(); let account=p.account();
        w.ledger.ensure_market_seller(&market)?;
        let sponsor="account:b3_receipt_test_sponsor";
        w.ledger.open_firm("firm:b3_receipt_test_sponsor",sponsor,100_000)?;
        w.ledger.transfer("b3-real-shop-cash",sponsor,&account,10_000,0,"service_fee",&site)?;
        w.ledger.transfer("b3-real-market-cash",sponsor,&market_account,10_000,0,"service_fee",&site)?;
        let minute=MINUTES_PER_DAY;
        w.ledger.opening_class_account(&market,0)?;
        w.ledger.fund_factory_shift(&account,&firm,&site,&market,minute,0,5)?;
        let wage=format!("private-wage:{site}:{minute}");
        assert!(shift_present(&w.ledger,&p,1,&wage)); assert!(!shift_present(&w.ledger,&other,1,&wage));
        let reference=p.production_payment_reference(minute);
        PlantInvoice{account,site,reference:reference.clone(),surplus:10,premium:0}.pay(&mut w.ledger,&market,minute,10)?;
        assert!(shift_present(&w.ledger,&p,1,&reference)); assert!(!shift_present(&w.ledger,&p,2,&reference));
        assert!(!shift_present(&w.ledger,&p,1,"b3-real-market-cash"));
        Ok(())
    }
    #[test]
    fn v164_technology_recognizes_located_plant_sale_not_private_payroll() -> io::Result<()> {
        use crate::formal_ledger::{producer_clearing::PlantInvoice, Ledger};
        let mut w = crate::formal_bootstrap::WorldBootstrap::load()?.create("german_empire")?;
        let p = w.industrial_plants().find(|(p, _)| p.recipe == "machine_works"
            && w.industrial_principal(p).is_some_and(|(owner, firm, _)| owner == p.organization() && firm == p.firm()))
            .expect("registered operating machine works").0.clone();
        let (owner, firm, account, site) = (p.organization(), p.firm(), p.account(), p.site());
        let market = w.macro_economy.markets()[&p.polity].id.clone();
        w.ledger.ensure_market_seller(&market)?;
        let sponsor = "account:v164_sale_fixture";
        w.ledger.open_firm("firm:v164_sale_fixture", sponsor, 100)?;
        w.ledger.transfer("v164_fixture_float", sponsor, &Ledger::market_account_id(&market),
            100, 0, "service_fee", &site)?;
        w.clock.advance_minutes(MINUTES_PER_DAY)?;
        w.technology_v2.last_closed_day = Some(1);
        let mut settled = p.clone();
        settled.set_settlement_account(account.clone()); // same owner and wallet; a different real sale key
        let receipt = settled.production_payment_reference(MINUTES_PER_DAY);
        assert_ne!(receipt, p.production_payment_reference(MINUTES_PER_DAY));
        PlantInvoice { account, site: site.clone(), reference: receipt.clone(), surplus: 10, premium: 0 }
            .pay(&mut w.ledger, &market, MINUTES_PER_DAY, 10)?;
        let cash = w.ledger.cash_conservation();
        assert!(shift_present(&w.ledger, &p, 1, &receipt));
        assert!(w.last_production_close(&owner).is_none(), "sale without completed shift");
        // Controlled one-batch shift, with a genuine positive sale and no private payroll.
        let posts = p.assigned_posts(1, p.workers_per_batch);
        w.enterprises.industry_daily_batches.insert(firm.clone(), 1);
        w.enterprises.industry_staffed_positions.insert(firm.clone(), posts);
        assert_eq!(w.last_production_close(&owner), Some((1, 1)));
        assert!(w.paid_trade_posts(&p, 1).is_none(), "sale cannot sponsor apprentices");
        assert!(!w.paid_commercial_shift_on(&p, 1));
        w.enterprises.industry_staffed_positions.remove(&firm);
        assert!(w.last_production_close(&owner).is_none(), "no recorded posts");
        assert_eq!(cash, w.ledger.cash_conservation(), "learning must not move money");
        Ok(())
    }

    #[test]
    fn v164_workshop_partial_legacy_counts_only_sealed_shifts() {
        let mut w=Workshop::new(Trade::Machine);
        w.independent=true;
        w.shift_days=4;
        assert!(!w.valid_shift_progress(4));
        w.shift_days=3;
        for day in 1..=3 {
            w.record_shift(day,format!("fixture:{day}"));
            assert_eq!(w.shift_days,day as u8);
            assert!(!w.earned_at(4));
            w.shift_days=4; // saturated mixed save before the next shift
            assert!(w.valid_shift_progress(4));
        }
        w.license=Some(License{grantor:"a".into(),payer:"p".into(),payee:"q".into(),centimes:100,at:0});
        assert!(!w.valid_shift_progress(4)); // three licensed shifts already qualify
        w.license=None;
        w.record_shift(4,"fixture:4".into());
        assert!(!w.valid_shift_progress(4));
        w.verified=Some(4);
        assert!(w.valid_shift_progress(4));
    }

    #[test]
    fn b3_unsupported_flags_cannot_become_holder_knowledge() {
        let mut w=Workshop::new(Trade::Machine);
        w.sample=true;w.demonstration=true;w.verified=Some(1);w.shift_days=4;w.calibrated_exhibit=true;
        assert!(!w.earned_at(100));
        w.shift_seals=(1..=3).map(|day|ShiftSeal{day,receipt:format!("fixture:{day}")}).collect();
        assert!(!w.earned_at(100));  // invoice seals need an independent ledger check on load
        w.license=Some(License{grantor:"a".into(),payer:"p".into(),payee:"q".into(),centimes:100,at:2*MINUTES_PER_DAY});
        assert!(!w.earned_at(3)); // third day alone postdates the grant
        w.shift_seals.push(ShiftSeal{day:4,receipt:"fixture:4".into()});
        assert!(w.earned_at(4)); assert!(!w.earned_at(3));
    }
}

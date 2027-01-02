//! One close only. A comparison may guide a paid local shift, never replace it.
use super::{practice::{subjects, working_method}, InitialWorld, MINUTES_PER_DAY};
use crate::{formal_work::FactoryBooking, tech_pm::ProductionMethod};
use serde::{Deserialize, Serialize};
use std::{borrow::Cow, collections::{BTreeMap, BTreeSet}};

// The closing shift can have several comparisons. Record only their kinds:
// an installation or an open-market purchase does not identify an instructor.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PracticeContact {
    WorkerTransfer,
    SpotPurchase,
    NamedMaterials,
    NamedEquipment,
    Commissioning,
    CalibratedExhibit,
}

type Comparisons = BTreeMap<&'static str, BTreeSet<PracticeContact>>;

#[derive(Default)]
pub(super) struct Contacts(BTreeMap<String, Comparisons>, SpotSamples);

// The goods posting dates release from stock. A replacement carriage can
// have a later ticket, but the surviving fare must be paid by arrival.
pub(super) fn named_dispatch(ledger:&crate::formal_ledger::Ledger, shipment:&str,
                            ticket:u64, hour:i64, arrived:i64)->Option<i64> {
    let goods=format!("goods:{shipment}");
    let freight=format!("carriage:{ticket}");
    let dispatch=ledger.payment_minute(&goods)?;
    let fare=ledger.payment_minute(&freight)?;
    (dispatch>=0 && dispatch/60==hour && (dispatch..=arrived).contains(&fare)
        && !ledger.disputed(&goods) && !ledger.disputed(&freight)
        && ledger.payment(&format!("return:{shipment}")).is_none()
        && ledger.payment(&format!("held-refund:{ticket}")).is_none()).then_some(dispatch)
}

fn transfer(old: &FactoryBooking, current: &FactoryBooking) -> bool {
    old.end > 0 && old.end <= current.start && current.end - old.end < 7 * MINUTES_PER_DAY
        && old.site != current.site && old.operator != current.operator
}

fn paid_method<'a>(w: &'a InitialWorld, who: &str, b: &FactoryBooking, cutoff: i64, minute: i64)
    -> Option<Cow<'a, ProductionMethod>> {
    let market = w.macro_economy.local.get(b.center.as_ref()?)?;
    let pay = market.factory_worker_pay(who, &b.site, b.end)?;
    if market.factory_operator(&b.site, b.end) != Some(b.operator.as_str())
        || pay.hours == 0 || i64::from(pay.hours) * 60 != b.end - b.start
        || !(pay.private_paid > 0 || pay.ordinary_paid > 0
            && pay.last_paid_minute.is_some_and(|t| t >= b.end && t <= cutoff)) {
        return None;
    }
    let firm = w.organization(&b.operator)?.firm.as_deref()?;
    let line = w.enterprises.lines.get(firm)?;
    if line.plant.site() != b.site || line.plant.organization() != b.operator { return None; }
    w.contact_method(firm, b.end / MINUTES_PER_DAY, minute / MINUTES_PER_DAY)
}

// A workshop comparison needs a fully paid, identified worker at
// both ends. No inferences from a public market or a job application.
fn settled_introduction(w:&InitialWorld,who:&str,b:&FactoryBooking,cutoff:i64)->bool {
    let Some(pay)=b.center.as_ref().and_then(|c|w.macro_economy.local.get(c))
        .and_then(|m|m.factory_worker_pay(who,&b.site,b.end)) else {return false};
    let Some(line)=w.organization(&b.operator).and_then(|o|o.firm.as_deref())
        .and_then(|firm|w.enterprises.lines.get(firm)) else {return false};
    let wage=format!("private-wage:{}:{}",b.site,b.end);
    !pay.fractional && pay.ordinary_paid==pay.ordinary_due && pay.private_paid>0
        && pay.last_paid_minute.is_some_and(|m|m>=b.end && m<=cutoff)
        && !w.ledger.disputed(&wage) && u32::try_from(b.end/MINUTES_PER_DAY)
            .is_ok_and(|d|super::exchange::shift_present(&w.ledger,&line.plant,d,&wage))
}
fn operating_shift<'a>(w:&'a InitialWorld,party:&crate::formal_bootstrap::market_party::MarketFirm,
                       unit:&str,center:&str,minute:i64)->Option<Cow<'a, ProductionMethod>> {
    let line=w.enterprises.lines.get(&party.firm)?;
    let plant=&line.plant;
    let method=plant.method.as_deref()?;
    let day=u32::try_from(minute/MINUTES_PER_DAY).ok()?;
    let batches=*w.enterprises.industry_daily_batches.get(&party.firm)?;
    if batches<=0 || plant.polity!=unit || plant.organization()!=party.org.as_str()
        || !w.organization_operating(party.org.as_str())
        || line.state.operating_id()!=Some(method.id.as_str())
        || w.credit_center(plant).ok().as_deref()!=Some(center)
        || w.staffed_technology_shift(&party.firm).is_none()
        || !w.industrial_shift_principal(plant).is_some_and(|(o,f)|o==party.org.as_str() && f==party.firm) {
        return None;
    }
    super::exchange::shift_receipts(plant, minute)
        .iter().any(|r|!w.ledger.disputed(r) && super::exchange::shift_present(&w.ledger,plant,day,r))
        .then(||working_method(plant, method, Some(batches)))
}

impl Contacts {
    fn record(&mut self, org: &str, id: &'static str, contact: PracticeContact) {
        self.0.entry(org.into()).or_default().entry(id).or_default().insert(contact);
    }

    pub(super) fn sources(&self, org: &str, id: &str) -> impl Iterator<Item = PracticeContact> + '_ {
        self.0.get(org).and_then(|topics| topics.get(id)).into_iter().flatten().copied()
    }

    pub(super) fn supports(&self, org: &str, id: &str) -> bool {
        self.sources(org, id).next().is_some()
    }

    pub(super) fn measured(&mut self, shop: &str) {
        self.record(shop, "metric_standards", PracticeContact::CalibratedExhibit);
    }

    fn compare(&mut self, buyer: &str, source: &ProductionMethod, local: &ProductionMethod,
               contact: PracticeContact, known: impl Fn(&str) -> bool) {
        if source.recipe != local.recipe { return; }
        // The advanced operator has actually run the corresponding downstream
        // process. The receiving shop must still work the exact powered base.
        for (method,id) in [("steelworks.continuous","continuous_rolling"),
                            ("steelworks.regulated","continuous_rolling"),
                            ("steelworks.regulated","automatic_regulators"),
                            ("steelworks.regulated","individual_electric_drives"),
                            ("cotton_mill.blended","synthetic_fibres")] {
            if source.id==method && subjects(local).contains(&id) && known(id) {
                self.record(buyer, id, contact);
            }
        }
        for &id in subjects(source) {
            if !matches!(id,"continuous_rolling"|"synthetic_fibres")
                && !(source.recipe=="steelworks" && matches!(id,"automatic_regulators"|"individual_electric_drives"))
                && subjects(local).contains(&id) && known(id) {
                self.record(buyer, id, contact);
            }
        }
    }

    pub(super) fn delivered(&mut self, w: &InitialWorld, seller: &str, buyer: &str, day: i64) {
        if seller == buyer || day < 0 { return; }
        let line = |org: &str| w.enterprises.lines.get(w.organization(org)?.firm.as_deref()?);
        let Some(source) = line(seller).and_then(|l| l.method_on(day + 1)) else { return };
        let Some(local) = line(buyer).and_then(|l| l.plant.method.as_deref()) else { return };
        self.compare(buyer, source, local, PracticeContact::NamedEquipment,
            |id| w.technology_known_by(seller, id, day));
    }


    // The shared task is bounded by both working recipes and by the material
    // connecting them. A generic "machinery" label cannot confer a patent.
    fn compare_operation(&mut self, buyer:&str, source:&ProductionMethod, local:&ProductionMethod,
                         good:&str, contact:PracticeContact, known:impl Fn(&str)->bool) {
        if source.recipe==local.recipe || source.outputs_milli.get(good).is_none_or(|&n|n==0)
            || local.inputs_milli.get(good).is_none_or(|&n|n==0) {return;}
        for &id in material_operations(good) {
            if subjects(source).contains(&id) && subjects(local).contains(&id) && known(id) {
                self.record(buyer, id, contact);
            }
        }
    }

    pub(super) fn named_materials(&mut self,w:&InitialWorld,minute:i64) {
        for shipment in w.macro_economy.last_arrivals() {
            let Some(c)=&shipment.carriage else {continue};
            let crate::formal_macro::SettlementMode::InternalReference(terms)=&c.settlement else {continue};
            let Some([from,to])=&c.stock_markets else {continue};
            let good=shipment.commodity.as_str();
            if c.held || c.returning || c.import_duties.is_none() || c.fare_centimes<=0
                || c.arrival_minute<=minute-MINUTES_PER_DAY || c.arrival_minute>minute
                || shipment.dispatch_hour<0 || shipment.value_centimes<=0
                || terms.invoice((shipment.units*1000.).round() as i64).ok()!=Some(shipment.value_centimes)
                || good=="machinery" && !c.locally_made_equipment
                || w.market_firm(&terms.buyer.org).ok().as_ref()!=Some(&terms.buyer)
                || w.market_firm(&terms.seller.org).ok().as_ref()!=Some(&terms.seller) {continue;}
            let Some(dispatch)=named_dispatch(&w.ledger,&shipment.id,c.reservation,shipment.dispatch_hour,
                c.arrival_minute) else {continue};
            if !shipment.check_payments(c,&w.ledger,from,to) {continue;}
            // Dispatch is out of a stock market. It never proves provenance.
            // Require both actual paid plants at the two contracting centers
            // today, and the seller's relevant process already at dispatch.
            let Some(source)=operating_shift(w,&terms.seller,&shipment.origin,from,minute) else {continue};
            let Some(local)=operating_shift(w,&terms.buyer,&shipment.destination,to,minute) else {continue};
            let Some(&batch)=local.inputs_milli.get(good) else {continue};
            let received=shipment.received_units();
            let day=dispatch/MINUTES_PER_DAY;
            if !received.is_finite() || received * 1000.0 < f64::from(batch)
                || w.contact_method(&terms.seller.firm, day+1, minute/MINUTES_PER_DAY)
                    .is_none_or(|m|m.id!=source.id || m.recipe=="oil_refinery"
                        && m.outputs_milli.get(good).is_none_or(|&n|n==0)) {continue;}
            self.compare_operation(terms.buyer.org.as_str(),&source,&local,good,PracticeContact::NamedMaterials,
                |id|w.technology_known_by(terms.seller.org.as_str(),id,day-1));
        }
    }
    pub(super) fn commissioning(&mut self,w:&InitialWorld,minute:i64) {
        for owner in w.commissioned_machines(minute) {
            let Some(firm)=w.organization(&owner).and_then(|o|o.firm.as_deref()) else {continue};
            let Some(m)=w.enterprises.lines.get(firm).and_then(|l|l.plant.method.as_deref()) else {continue};
            // Installation supports calibration and mechanical operation only.
            // The usual shift receipt, staffing, date and study minimum still apply.
            for &id in subjects(m) {
                if commissioning_subject(id) {
                    self.record(&owner, id, PracticeContact::Commissioning);
                }
            }
        }
    }

    pub(super) fn employees(&mut self, w: &InitialWorld, minute: i64)->BTreeSet<(String,String)> {
        let mut introductions=BTreeSet::new();
        for (who, current) in &w.work.factory_staff {
            if current.end != minute || w.population.unit_for_person(who).is_none() { continue; }
            let Some(history) = w.work.factory_history.get(who) else { continue };
            for old in history.iter().rev().filter(|b| transfer(b, current)) {
                let Some(source) = paid_method(w, who, old, current.start, minute) else { continue };
                let Some(local) = paid_method(w, who, current, minute, minute) else { break };
                if source.recipe==local.recipe && matches!(source.recipe.as_str(),"machine_works"|"railway_works")
                    // A paid local comparison needs no public patent offer.
                    && w.technology_known_by(&old.operator,if source.recipe=="machine_works" {"machine_tools"}
                        else {"steam_railway"},old.end/MINUTES_PER_DAY-1)
                    && settled_introduction(w,who,old,current.start) && settled_introduction(w,who,current,minute) {
                    introductions.insert((current.operator.clone(),old.operator.clone()));
                }
                if source.recipe!=local.recipe {
                    for good in source.outputs_milli.keys() {
                        self.compare_operation(&current.operator,&source,&local,good,PracticeContact::WorkerTransfer,
                            |id|w.technology_known_by(&old.operator,id,old.end/MINUTES_PER_DAY-1));
                    }
                }
                self.compare(&current.operator, &source, &local, PracticeContact::WorkerTransfer, |id|
                    w.technology_known_by(&old.operator, id, old.end / MINUTES_PER_DAY - 1));
            }
        }
        introductions
    }
}


// An open-market buyer can compare material available at its own counter.
// Neither warehouse ownership nor the identity of the seller follows the lot.
#[derive(Default)]
struct SpotSamples {
    available:BTreeMap<String,BTreeMap<String,i64>>,
    opening:BTreeMap<String,SpotOpening>,
}

struct SpotOpening {
    center:String,
    method:String,
    account:String,
    retained:BTreeMap<String,i64>,
}

fn material_operations(good: &str) -> &'static [&'static str] {
    match good {
        "steel" | "copper" | "copper_ore" => &["metric_standards", "foundry_reference_samples"],
        "pig_iron" => &["ironworks", "foundry_reference_samples"],
        "machinery" => &["metric_standards", "gauge_blocks", "abrasive_wheels", "self_aligning_bearings"],
        "industrial_chemicals" => &["chemical_processing", "process_air_control"],
        "wheat" => &["grain_grading"],
        "meat" => &["meat_inspection"],
        _ => &[],
    }
}

fn commissioning_subject(id: &str) -> bool {
    matches!(id, "metric_standards" | "gauge_blocks" | "abrasive_wheels" | "self_aligning_bearings"
        | "individual_electric_drives" | "mechanical_reaping" | "process_air_control" | "turbine_generation")
}

// Restore can check the historical local method. Transient arrivals and staff
// bookings are not retained for every old shift. Never infer a missing contact.
impl PracticeContact {
    pub(super) fn applies(self, method: &ProductionMethod, id: &str) -> bool {
        let workshop = matches!(method.recipe.as_str(), "machine_works" | "railway_works");
        match self {
            Self::WorkerTransfer => true,
            Self::SpotPurchase => method.inputs_milli.iter().any(|(g, &n)| n > 0 && comparison_subject(g) == Some(id)),
            Self::NamedMaterials => method.inputs_milli.iter().any(|(g, &n)| n > 0 && material_operations(g).contains(&id)),
            Self::NamedEquipment => workshop,
            Self::Commissioning => commissioning_subject(id),
            Self::CalibratedExhibit => workshop && id == "metric_standards",
        }
    }
}

fn comparison_subject(good:&str)->Option<&'static str> {
    Some(match good {
        "steel"|"copper"=>"metric_standards",
        "pig_iron"=>"foundry_reference_samples",
        "wheat"=>"grain_grading",
        "meat"=>"meat_inspection",
        "crude_petroleum"=>"petroleum_distillation",
        _=>return None,
    })
}

impl Contacts {
    pub(super) fn open_spot(&mut self,w:&InitialWorld,minute:i64) {
        use crate::formal_ledger::{Ledger,TRANSPORT_ACCOUNT};
        let markets=w.macro_economy.markets();
        let mut units=BTreeSet::new();
        for shipment in w.macro_economy.last_arrivals() {
            let Some(c)=&shipment.carriage else {continue};
            let Some(dues)=&c.import_duties else {continue};
            if !matches!(c.settlement,crate::formal_macro::SettlementMode::OpenMarket)
                || c.held || c.returning || c.arrival_minute<=minute-MINUTES_PER_DAY || c.arrival_minute>minute
                || shipment.origin==shipment.destination || c.fare_centimes<=0 || shipment.value_centimes<=0
                || comparison_subject(&shipment.commodity).is_none() {continue;}
            let net=shipment.received_units()*1000.;
            if !net.is_finite() || net<1. {continue;}
            let center=w.macro_economy.receiving_market(shipment);
            let source=c.stock_markets.as_ref().map_or(&markets[&shipment.origin].id,|p|&p[0]);
            if source==&center || w.macro_economy.local.get(source).is_none_or(|n|n.unit!=shipment.origin)
                || w.macro_economy.local.get(&center).is_none_or(|n|n.unit!=shipment.destination) {continue;}
            let payer=Ledger::market_account_id(&markets[&shipment.destination].id);
            let seller=Ledger::market_account_id(&markets[&shipment.origin].id);
            let goods=format!("goods:{}",shipment.id);
            let freight=format!("carriage:{}",c.reservation);
            let Some(at)=w.ledger.payment_minute(&goods) else {continue};
            if at<0 || at/60!=shipment.dispatch_hour || at>c.arrival_minute
                || w.ledger.payment_minute(&freight)!=Some(at)
                || w.ledger.disputed(&goods) || w.ledger.disputed(&freight)
                || w.ledger.payment(&format!("held-refund:{}",c.reservation)).is_some()
                || !w.ledger.has_payment(&goods,&payer,&seller,shipment.value_centimes,"goods",&shipment.id)
                || !w.ledger.has_payment(&freight,&payer,TRANSPORT_ACCOUNT,c.fare_centimes,"freight",&shipment.id)
                || w.ledger.held_import_duty(&shipment.id,&payer).ok()!=Some(0)
                || dues.iter().enumerate().any(|(i,(gov,amount))|{
                    let id=format!("arrival-duty:{}:{i}",shipment.id);
                    w.ledger.disputed(&id) || !w.ledger.has_payment(&id,&payer,&format!("account:treasury:{gov}"),
                        *amount,"import_duty",&shipment.destination)
                }) {continue;}
            units.insert(shipment.destination.as_str());
            let qty=self.1.available.entry(center).or_default().entry(shipment.commodity.clone()).or_default();
            *qty=qty.saturating_add(net.floor() as i64);
        }
        if units.is_empty() {return;}
        for (firm,line) in &w.enterprises.lines {
            let p=&line.plant;
            if !units.contains(p.polity.as_str()) {continue;}
            let Some(m)=p.method.as_deref() else {continue};
            let Ok(center)=w.credit_center(p) else {continue};
            let Some(lots)=self.1.available.get(&center) else {continue};
            let matching=|g:&str|comparison_subject(g).is_some_and(|id|subjects(m).contains(&id))
                && p.inputs.get(g).is_some_and(|&q|q>0 && lots.get(g).is_some_and(|&n|n>=q));
            if !p.inputs.keys().any(|g|matching(g)) {continue;}
            let stock=p.shift_stock(w.enterprises.material_stock(firm),w.finance.private_credit.sites.get(&p.organization()));
            let retained=p.inputs.keys().filter(|g|matching(g))
                .map(|g|(g.clone(),stock.remaining_material_milli(g))).collect();
            self.1.opening.insert(firm.clone(),SpotOpening{center,method:m.id.clone(),account:stock.account(),retained});
        }
    }

    pub(super) fn close_spot(&mut self,w:&InitialWorld,minute:i64) {
        // A spot invoice is issued only for self-funded runs without direct
        // deliveries. Compare one batch per works, consuming its local quota.
        for (firm,start) in std::mem::take(&mut self.1.opening) {
            let Some(&batches)=w.enterprises.industry_daily_batches.get(&firm) else {continue};
            let Some(line)=w.enterprises.lines.get(&firm) else {continue};
            let p=&line.plant;
            let Some(m)=p.method.as_deref() else {continue};
            let owner=p.organization();
            let wage=format!("private-wage:{}:{minute}",p.site());
            let inputs=format!("factory-spot-inputs:{}:{minute}",p.site());
            if batches<=0 || m.id!=start.method || line.state.operating_id()!=Some(m.id.as_str())
                || w.staffed_technology_shift(&firm).is_none()
                || w.credit_center(p).ok().as_ref()!=Some(&start.center)
                || !w.industrial_shift_principal(p).is_some_and(|(o,f)|o==owner && f==firm)
                || !w.organization_operating(&owner) || w.ledger.disputed(&inputs) || w.ledger.disputed(&wage)
                || w.ledger.payment_minute(&inputs)!=Some(minute)
                || !w.ledger.posted_amount(&inputs,&start.account,crate::formal_ledger::SOURCE,"goods",&start.center).is_some_and(|n|n>0)
                || !super::exchange::shift_present(&w.ledger,p,(minute/MINUTES_PER_DAY) as u32,&wage) {continue;}
            let Some(lots)=self.1.available.get_mut(&start.center) else {continue};
            for (good,own) in start.retained {
                let Some(id)=comparison_subject(&good) else {continue};
                let Some(&q)=p.inputs.get(&good) else {continue};
                let Some(left)=lots.get_mut(&good) else {continue};
                if q<=0 || *left<q || own<0 || q.checked_mul(batches).is_none_or(|n|n-own<q)
                    || self.0.get(&owner).is_some_and(|t|t.contains_key(id))
                    || w.technology_known_by(&owner,id,minute/MINUTES_PER_DAY)
                    || w.research_committed_from(&owner,id).is_some() {continue;}
                *left-=q;
                self.record(&owner, id, PracticeContact::SpotPurchase);
                break;
            }
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn v164_named_dispatch_keeps_original_time_across_rebooking() -> std::io::Result<()> {
        use crate::formal_ledger::{Exception, Ledger, TRANSPORT_ACCOUNT};
        let mut ledger=Ledger::initialize_people(std::iter::empty())?;
        let (buyer,seller)=("account:buyer","account:seller");
        ledger.open_firm("firm:buyer",buyer,100)?;
        ledger.open_firm("firm:seller",seller,0)?;
        ledger.ensure_transport_account()?;
        let lot="formal_shipment:1";
        let sent=MINUTES_PER_DAY-2;
        let arrival=MINUTES_PER_DAY+15;
        ledger.checkout_cargo(lot,"port","machinery",buyer,seller,7,20,5,0,25,sent)?;
        assert_eq!(named_dispatch(&ledger,lot,7,23,sent+1),Some(sent));
        assert_eq!(named_dispatch(&ledger,lot,7,23,sent-1),None);
        assert_eq!(named_dispatch(&ledger,lot,7,24,arrival),None);
        ledger.transfer("held-refund:7",TRANSPORT_ACCOUNT,buyer,5,sent+1,"cargo_refund",lot)?;
        assert_eq!(named_dispatch(&ledger,lot,7,23,arrival),None);
        ledger.transfer("carriage:8",buyer,TRANSPORT_ACCOUNT,6,MINUTES_PER_DAY,"freight",lot)?;
        assert_eq!(named_dispatch(&ledger,lot,8,23,MINUTES_PER_DAY-1),None);
        assert_eq!(named_dispatch(&ledger,lot,8,23,arrival),Some(sent));
        for receipt in ["goods:formal_shipment:1","carriage:8"] {
            ledger.mark_exception(receipt,Exception::Dispute)?;
            assert_eq!(named_dispatch(&ledger,lot,8,23,arrival),None);
            ledger.resolve_exception(receipt,Exception::Dispute)?;
        }
        ledger.transfer("return:formal_shipment:1",seller,buyer,20,arrival,"cargo_refund",lot)?;
        assert_eq!(named_dispatch(&ledger,lot,8,23,arrival),None);
        Ok(())
    }

    #[test]
    fn tech_contact_match_requires_source_knowledge_and_local_process() -> std::io::Result<()> {
        let catalog = crate::tech_pm::catalog();
        let machine = catalog.method("machine_works")?;
        let rail = catalog.method("railway_works")?;
        let mut c = Contacts::default();
        use PracticeContact::{NamedMaterials, WorkerTransfer};
        c.compare("a", machine, rail, WorkerTransfer, |_| true);
        assert!(!c.supports("a", "metric_standards"));
        c.compare("a", machine, machine, WorkerTransfer, |id| id == "abrasive_wheels");
        assert!(c.supports("a", "abrasive_wheels"));
        assert!(!c.supports("a", "metric_standards"));
        c.compare_operation("mill",catalog.method("farm_wheat")?,catalog.method("flour_mill")?,"wheat",NamedMaterials,|_|true);
        assert!(c.supports("mill","grain_grading"));
        assert!(!c.supports("mill","seed_testing"));
        c.compare_operation("other",machine,rail,"steel",NamedMaterials,|_|true);
        assert!(!c.supports("other","metric_standards"));
        let mixed = catalog.method("oil_refinery")?;
        let mut original = mixed.clone();
        original.outputs_milli.remove("industrial_chemicals");
        c.compare("still", mixed, &original, WorkerTransfer, |_| true);
        c.compare("still", &original, mixed, WorkerTransfer, |_| true);
        assert!(c.supports("still", "petroleum_distillation"));
        assert!(!c.supports("still", "chemical_processing"));
        let paper = catalog.method("paper_mill")?;
        c.compare_operation("paper", &original, paper, "industrial_chemicals", NamedMaterials, |_| true);
        assert!(!c.supports("paper", "chemical_processing"));
        c.compare_operation("paper", mixed, paper, "industrial_chemicals", NamedMaterials, |_| true);
        assert!(c.supports("paper", "chemical_processing"));
        c.measured("b");
        assert!(c.supports("b", "metric_standards"));
        assert!(!c.supports("b", "abrasive_wheels"));
        Ok(())
    }

    #[test]
    fn tech_practice_sources_keep_each_matching_channel_once() -> std::io::Result<()> {
        use PracticeContact::{CalibratedExhibit, NamedEquipment, NamedMaterials, WorkerTransfer};
        let catalog = crate::tech_pm::catalog();
        let machine = catalog.method("machine_works")?;
        let steel = catalog.method("steelworks")?;
        let mut c = Contacts::default();
        for _ in 0..2 {
            c.measured("shop");
            c.compare("shop", machine, machine, NamedEquipment, |id| id == "metric_standards");
            c.compare_operation("shop", steel, machine, "steel", NamedMaterials, |_| true);
            c.compare_operation("shop", steel, machine, "steel", WorkerTransfer, |_| true);
        }
        assert_eq!(c.sources("shop", "metric_standards").collect::<Vec<_>>(),
            [WorkerTransfer, NamedMaterials, NamedEquipment, CalibratedExhibit]);
        assert!(!c.supports("shop", "gauge_blocks"));
        assert!(!c.supports("other", "metric_standards"));
        Ok(())
    }

    #[test]
    fn tech_practice_sources_attach_only_to_selected_paid_shifts() -> std::io::Result<()> {
        use crate::formal_bootstrap::WorldBootstrap;
        let mut w = WorldBootstrap::load()?.create("german_empire")?;
        w.clock.advance_minutes(MINUTES_PER_DAY)?;
        let mut local = w.local_economic_inputs(&BTreeMap::new());
        w.settle_industrial_plants(w.clock, &mut local)?;
        // Supply comparisons at the observer boundary. This fixture does
        // not create workers or claim to exercise the transfer payroll.
        let mut contacts = Contacts::default();
        for line in w.enterprises.lines.values() {
            let Some(m) = line.plant.method.as_deref() else { continue };
            for &id in subjects(m) {
                contacts.record(&line.plant.organization(), id, PracticeContact::WorkerTransfer);
            }
        }
        w.observe_industrial_practice(1, &contacts);
        w.technology_v2.last_closed_day = Some(1);
        w.validate_industrial_practice()?;
        let mut selected = 0;
        for (org, topics) in &contacts.0 {
            let mut count = 0;
            for &id in topics.keys() {
                for sample in w.industrial_practice_sources(org, id) {
                    assert_eq!(sample.contacts.as_deref(), Some(&[PracticeContact::WorkerTransfer][..]));
                    assert_eq!(w.ledger.payment_minute(&sample.receipt), Some(MINUTES_PER_DAY));
                    assert_eq!(w.industrial_practice_assisted(org, id), None);
                    count += 1;
                }
            }
            assert!(count <= 1);
            selected += count;
        }
        assert!(selected > 0);
        Ok(())
    }

    #[test]
    fn tech_contact_worker_order_and_window() {
        let booking = |key: &str, day| FactoryBooking {
            operator: key.into(), site: key.into(), center: Some("center".into()), rank: 1,
            start: day * MINUTES_PER_DAY - 480, end: day * MINUTES_PER_DAY,
        };
        let now = booking("b", 8i64);
        assert!(transfer(&booking("a", 2), &now));
        assert!(!transfer(&booking("a", 1), &now));
        assert!(!transfer(&booking("a", 8), &now));
        assert!(!transfer(&booking("b", 7), &now));
    }
}

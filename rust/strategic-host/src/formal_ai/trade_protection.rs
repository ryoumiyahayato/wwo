//! A factory may argue about a real local import. No warehouse transaction
//! is attributed to a particular consumer without a named purchase order.
use super::*;
use crate::{formal_clock::MINUTES_PER_DAY,formal_macro::SettlementMode};
use crate::formal_bootstrap::market_party::OrgId;

#[derive(Default)]
struct Petition {
    protect:bool,
    oppose:bool,
    dependent:bool,
}

impl InitialWorld {
    fn tariff_case(&self,firm:&str)->Option<(String,Petition)> {
        let p=&self.enterprises.lines.get(firm)?.plant;
        let owner=p.organization();
        if !self.enterprises.industry_daily_batches.get(firm).is_some_and(|&n|n>0)
            || !self.organization_operating(&owner) || !self.paid_commercial_shift(p) {return None;}
        let district=self.administration().get(p.district_id)?;
        let government=self.fiscal_district_owner(p.district_id)?;
        if district.contested || district.controlling_government_org_id.as_deref()!=Some(government)
            || self.elected_revenue(&OrgId::new(government).ok()?).is_none() {return None;}
        let center=self.credit_center(p).ok()?;
        let node=self.macro_economy.local.get(&center)?;
        if self.administrative_market_book()?.districts.get(&p.district_id)?.0!=center
            || node.unit!=p.polity {return None;}
        let now=self.clock.snapshot().total_minutes;
        let mut case=Petition::default();
        for shipment in self.macro_economy.local_customs_arrivals(&center) {
            let good=shipment.commodity.as_str();
            let output=p.outputs.get(good).copied().unwrap_or(0);
            let input=p.inputs.get(good).copied().unwrap_or(0);
            if output<=0 && input<=0 || shipment.destination!=p.polity {continue;}
            let Some(c)=&shipment.carriage else {continue};
            let Some((index,(_,amount)))=c.import_duties.as_ref().and_then(|v|v.iter().enumerate()
                .find(|(_, (payee,n))|payee==government && *n>0)) else {continue};
            let receipt=format!("arrival-duty:{}:{index}",shipment.id);
            let Some(payer)=shipment.settlement().payer(&self.macro_economy.markets()[&p.polity].id) else {continue};
            if c.arrival_minute<=now-REVIEW_DAYS*MINUTES_PER_DAY || c.arrival_minute>now
                || !self.ledger.payment_minute(&receipt).is_some_and(|m|(c.arrival_minute..=now).contains(&m))
                || self.ledger.disputed(&receipt) || self.ledger.disputed(&format!("goods:{}",shipment.id))
                || self.ledger.disputed(&format!("carriage:{}",c.reservation))
                || !self.ledger.has_payment(&receipt,&payer,&format!("account:treasury:{government}"),
                    *amount,"import_duty",&p.polity) {continue;}
            let Some(stock)=node.goods.get(good) else {continue};
            let (sales,open)=self.macro_economy.commissioned_orders(&center,good);
            // The engine holds a two-order buffer. Do not interpret that
            // working inventory, or scarcity, as an unsold import overhang.
            case.protect |= output>0 && stock.produced>0. && stock.unmet<=0.
                && stock.inventory>(2.*(sales+open).max(stock.demanded)).max(output as f64/1000.);
            if input>0 {
                let named=matches!(shipment.settlement(),SettlementMode::InternalReference(t)
                    if t.buyer.org.as_str()==owner && t.buyer.firm==firm);
                case.dependent |= named || stock.unmet>0. || stock.produced<stock.demanded
                    && stock.inventory<stock.demanded;
                case.oppose |= named || case.dependent || node.input_orders.get(good).is_some_and(|&n|n>stock.produced);
            }
        }
        (case.protect || case.oppose).then(||(government.to_owned(),case))
    }

    pub(in crate::formal_bootstrap) fn trade_protection_site(&self,owner:&str)->bool {
        self.organization(owner).and_then(|org|org.firm.as_deref())
            .filter(|firm|self.enterprises.lines.get(*firm).is_some_and(|line|line.plant.organization()==owner))
            .and_then(|firm|self.tariff_case(firm)).is_some()
    }

    // Once per staggered budget group. The import levy is common to the
    // jurisdiction, so a dependency at a second local works can block a rise.
    pub(super) fn tariff_requests(&self,units:&[String])->BTreeMap<String,i8> {
        let mut cases=BTreeMap::<String,Petition>::new();
        let day=self.clock.current_day();
        if !self.technology.research.keys().any(|o|self.technology_known_by(o,"trade_protection",day-1)) {
            return BTreeMap::new();
        }
        for firm in self.enterprises.industry_daily_batches.keys() {
            let Some(line)=self.enterprises.lines.get(firm) else {continue};
            if !units.contains(&line.plant.polity) {continue;}
            let Some((gov,case))=self.tariff_case(firm) else {continue};
            let owner=line.plant.organization();
            let row=cases.entry(gov).or_default();
            row.dependent|=case.dependent;
            if self.player_directs(&owner) || !self.technology_known_by(&owner,"trade_protection",day-1) {continue;}
            row.protect|=case.protect;
            row.oppose|=case.oppose;
        }
        cases.into_iter().map(|(gov,r)|{
            let step=if r.oppose {-1} else if r.protect && !r.dependent {1} else {0};
            (gov,step)
        }).collect()
    }
}

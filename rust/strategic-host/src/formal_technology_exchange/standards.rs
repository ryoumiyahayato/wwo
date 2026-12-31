//! Separate signed operating protocols from publicly co-funded visits by actual exhibitors.
use super::{invalid, GameClock, InitialWorld, WorldSources};
use crate::{formal_ledger::{PaymentLeg, TRANSPORT_ACCOUNT}, transport::{Route, TransportMode}};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, io, sync::OnceLock};

const MAX: usize = 60;
const RAIL: u8 = 1;
const REGAUGE:u8=8;
const MEASURES: u8 = 2;
const CODE: u8 = 4;

#[derive(Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Registry {
    #[serde(default)] pairs: BTreeMap<String, Accord>,
}
#[derive(Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Accord {
    #[serde(default)] units: [String;2], // host first
    #[serde(default)] governments: [String;2],
    #[serde(default)] instruments: [u8;2],
    #[serde(default)] exhibit_budget: [i64;2],
    #[serde(default)] first_dispatch: i64,
    #[serde(default)] interval_years: u8,
    #[serde(default)] held_year: Option<i64>,
    #[serde(default)] sample: Option<Arrival>,
}
#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Arrival {
    #[serde(default)] shipment: String,
    #[serde(default)] carriage: u64,
    #[serde(default)] fare: i64,
    #[serde(default)] payer: String,
    #[serde(default)] workshop: String,
    #[serde(default)] minute: i64,
}
fn key(a:&str,b:&str)->String {format!("{a}|{b}")}
fn slot(s:&str)->i64 {
    (s.bytes().fold(0u64, |n,b|n.wrapping_mul(31).wrapping_add(u64::from(b))) % 28) as i64
}
impl Registry {
    pub(super) fn empty(&self)->bool {self.pairs.is_empty()}
    pub(super) fn valid(&self,clock:GameClock,sources:&WorldSources)->bool {
        let now=clock.snapshot().total_minutes;
        self.pairs.len()<=MAX && self.pairs.iter().all(|(id,p)|{
            *id==key(&p.units[0],&p.units[1]) && p.units[0]!=p.units[1] &&
            p.units.iter().all(|u|sources.polities.contains_key(u)) &&
            p.governments[0]!=p.governments[1] && p.governments.iter().all(|g|!g.is_empty() && g.len()<=512) &&
            p.instruments.iter().all(|bits|*bits<=15) && p.exhibit_budget.iter().all(|&c|(0..=crate::formal_ledger::MAX_AMOUNT).contains(&c)) &&
            (0..=now).contains(&p.first_dispatch) && p.interval_years<=10 &&
            p.held_year.is_none_or(|y|(1900..=clock.current_date().year).contains(&y)) &&
            p.sample.as_ref().is_none_or(|r|r.fare>=2 && (p.first_dispatch..=now).contains(&r.minute) &&
                [&r.payer,&r.workshop,&r.shipment].into_iter().all(|x|!x.is_empty() && x.len()<=512))
        })
    }
    fn signed(&self,a:&str,b:&str,instrument:u8,live: impl Fn(&Accord)->bool)->bool{
        if self.empty(){return false}
        [(a,b),(b,a)].into_iter().any(|(x,y)|self.pairs.get(&key(x,y))
            .is_some_and(|p|p.instruments[0]&p.instruments[1]&instrument!=0 && live(p)))
    }
}

impl InitialWorld {
    fn diplomatic_units(&self,host:&str,guest:&str)->io::Result<[String;2]>{
        let Some(relation)=self.bilateral_relation(host,guest) else{return Err(invalid("双方须为不同政体。"));};
        if matches!(relation.conflict, crate::formal_bootstrap::organization_diplomacy::Conflict::War) {
            return Err(invalid("交战双方不能缔结新工约。"));
        }
        let unit=|id:&str| self.political_organization(id)?.opening_polity_id.as_deref()?.strip_prefix("state:");
        let (Some(a),Some(b))=(unit(host),unit(guest)) else{return Err(invalid("政体辖区不明。"));};
        if a==b || ![a,b].into_iter().all(|s|self.sources.polities.contains_key(s)){return Err(invalid("工约辖区不明。"));}
        Ok([a.to_owned(),b.to_owned()])
    }
    fn accord_entry(&mut self,host:&str,guest:&str)->io::Result<(&mut Accord,usize)> {
        let party = [host, guest].iter().position(|government| self.player_commands_government(government))
            .ok_or_else(|| invalid("无权代表缔约政府。"))?;
        let units=self.diplomatic_units(host,guest)?;
        let id=key(&units[0],&units[1]); let pairs=&mut self.technology_v2.standards.pairs;
        if !pairs.contains_key(&id)&&pairs.len()>=MAX{return Err(invalid("在办工约已满。"));}
        let p=pairs.entry(id).or_insert_with(||Accord{units,governments:[host.into(),guest.into()],..Default::default()});
        if p.governments[0]!=host || p.governments[1]!=guest{return Err(invalid("工约签署方已变更。"));}
        Ok((p,party))
    }
    /// Independent signatures: neither a single minister nor attendance at a fair
    /// commits the other government. Acts on the appointed government's behalf only.
    pub fn sign_industrial_protocol(&mut self,host:&str,guest:&str,protocol:&str)->io::Result<bool>{
        let (bit,headline)=match protocol{"rail_interchange"=>(RAIL,"铁路联运规程议定"),
            "rail_regauging"=>(REGAUGE,"两国改轨工程议定"),
            "metric_measures"=>(MEASURES,"共用度量规程议定"),"wire_code"=>(CODE,"电报码本议定"),
            _=>return Err(invalid("未知工约。"))};
        let (p,side)=self.accord_entry(host,guest)?;
        let before=p.instruments[0]&p.instruments[1]&bit;
        p.instruments[side]|=bit;
        let new=before==0 && p.instruments[0]&p.instruments[1]&bit!=0;
        if new{self.report_technical_exchange(host,guest,headline,self.clock.snapshot().total_minutes);}
        Ok(new)
    }
    /// Lodge a domestic spending ceiling, not an immediate subsidy. Both letters
    /// must authorize the same interval before an exhibit can even be dispatched.
    pub fn authorize_industrial_exhibition(&mut self,host:&str,guest:&str,ceiling:i64,years:u8)->io::Result<()>{
        if !(0..=crate::formal_ledger::MAX_AMOUNT).contains(&ceiling) || !(1..=10).contains(&years){
            return Err(invalid("展览预算或会期无效。"));}
        let now=self.clock.snapshot().total_minutes;
        let (p,side)=self.accord_entry(host,guest)?;
        if p.interval_years!=0 && p.interval_years!=years {return Err(invalid("两方会期不合。"));}
        if p.exhibit_budget[side]!=ceiling {p.sample=None;p.first_dispatch=now;}
        p.interval_years=years;p.exhibit_budget[side]=ceiling;Ok(())
    }
    pub(in crate::formal_bootstrap) fn gauge_conversion_mandated(&self,id:&str)->bool {
        rail_book().mixed.get(id).is_some_and(|[a,b]|self.protocol_in_force(a,b,REGAUGE))
    }
    fn protocol_in_force(&self,a:&str,b:&str,bit:u8)->bool {
        self.technology_v2.standards.signed(a,b,bit,|p|self.bilateral_relation(&p.governments[0],&p.governments[1])
            .is_some_and(|r|!matches!(r.conflict,crate::formal_bootstrap::organization_diplomacy::Conflict::War)))
    }
    pub(in crate::formal_bootstrap) fn common_wire_code(&self,a:(&str,&str),b:(&str,&str))->bool {
        if self.technology_v2.standards.empty(){return false}
        let government=|(unit,place):(&str,&str)| {
            let district=self.administrative_opening.places.get(place)?;
            let govt=self.administrative_state.get(*district)?.controlling_government_org_id.as_deref()?;
            let id=self.political_organization(govt)?.opening_polity_id.as_deref()?.strip_prefix("state:")?;
            (unit==id || self.sources.polity_population_bindings().get(id).is_some_and(|u|u==unit)).then_some(id)
        };
        government(a).zip(government(b)).is_some_and(|(x,y)|self.protocol_in_force(x,y,CODE))
    }
    pub(in crate::formal_bootstrap) fn rail_interchange_wait(&self,route:&Route)->i64 {
        // A joint through-wagon manifest removes border unloading/inspection time
        // ONLY at continuously gauged, independently catalogued rail interchanges.
        // Mixed-gauge transshipment, rail mileage, capacity and line speed never change.
        let mut minutes=0;
        for leg in &route.legs {
            if leg.mode!=TransportMode::Rail {continue}
            let book=rail_book();
            if let Some(pair)=book.segments.get(&leg.segment_id)
                .or_else(||book.endpoints.get(leg.from.as_str()).and_then(|row|row.get(leg.to.as_str()))){
                if !self.protocol_in_force(&pair[0],&pair[1],RAIL){minutes+=30;}
            }
        }
        minutes
    }
    #[allow(clippy::too_many_arguments)]
    pub(super) fn register_delivered_exhibit(&mut self,exporter:&str,shop:&str,
        shipment:String,carriage:u64,hour:i64,fare:i64,payer:String,minute:i64){
        if fare<2{return}
        let (Some(host),Some(guest))=(self.exchange_government(shop),self.exchange_government(exporter)) else{return};
        let Ok(units)=self.diplomatic_units(host,guest) else{return};
        let id=key(&units[0],&units[1]);
        if !self.technology_v2.standards.pairs.contains_key(&id){
            // A first verified import is evidence for a *future* exhibit, not an
            // expense already authorized. Each cabinet must have a free budget and
            // an independent negotiating mandate. Never act for the player's cabinet.
            if self.technology_v2.standards.pairs.len()>=MAX || slot(&id)%7!=self.clock.current_day().rem_euclid(7)
                || [host,guest].iter().any(|g| self.player_commands_government(g))
                || self.bilateral_relation(host,guest).is_none_or(|r|r.treaty_index(
                    crate::formal_bootstrap::organization_diplomacy::TreatyKind::TradeAgreement,host).is_none())
                || ![host,guest].iter().all(|g|self.government_decision_profile(g).is_some_and(|p|p.bilateral_appetite(true)>=0)
                    && self.discretionary_cash(g)/4>=fare){return}
            let governments=[host.to_owned(),guest.to_owned()];
            self.technology_v2.standards.pairs.insert(id,Accord{units,governments,
                exhibit_budget:[fare,fare],first_dispatch:minute,interval_years:1,..Default::default()});
            return
        }
        let p=&self.technology_v2.standards.pairs[&id];
        if p.sample.is_some() || p.interval_years==0 || p.exhibit_budget[0]<fare-fare/2 || p.exhibit_budget[1]<fare/2 ||
            hour.saturating_mul(60)<p.first_dispatch || p.held_year.is_some_and(|y|self.clock.current_date().year-y<i64::from(p.interval_years)) ||
            self.exchange_government(shop)!=Some(&p.governments[0]) || self.exchange_government(exporter)!=Some(&p.governments[1]) {return}
        self.technology_v2.standards.pairs.get_mut(&id).unwrap().sample=Some(Arrival{
            shipment,carriage,fare,payer,workshop:shop.into(),minute});
    }
    pub(super) fn exhibition_receipts(&self)->impl Iterator<Item=String>+'_ {
        self.technology_v2.standards.pairs.values().filter_map(|p|p.sample.as_ref()).flat_map(|s|[format!("carriage:{}",s.carriage),format!("goods:{}",s.shipment)])
    }
    fn review_technical_protocols(&mut self,id:&str,minute:i64) {
        let p=&self.technology_v2.standards.pairs[id];
        let [host,guest]=p.governments.clone();
        let Some(rel)=self.bilateral_relation(&host,&guest) else{return};
        if matches!(rel.conflict,crate::formal_bootstrap::organization_diplomacy::Conflict::War)
            || rel.treaty_index(crate::formal_bootstrap::organization_diplomacy::TreatyKind::TradeAgreement,&host).is_none(){return}
        let previous=p.instruments;
        let mut next=previous;
        // A metrology proposal follows completed physical comparison. Ratification
        // of a counterpart's proposal is a later, separate cabinet decision.
        for (side,gov) in [&host,&guest].into_iter().enumerate(){
            if self.player_commands_government(gov) ||
                !self.government_decision_profile(gov).is_some_and(|d|d.bilateral_appetite(true)>=0){continue}
            next[side]|=previous[1-side];
            if side==0 && p.held_year.is_some(){next[side]|=MEASURES;}
        }
        if previous==next{return}
        self.technology_v2.standards.pairs.get_mut(id).unwrap().instruments=next;
        let ratified=(next[0]&next[1]) & !(previous[0]&previous[1]);
        for (flag,label) in [(REGAUGE,"两国改轨工程议定"),(RAIL,"铁路联运规程议定"),(MEASURES,"共用度量规程议定"),(CODE,"电报码本议定")] {
            if ratified&flag!=0{self.report_technical_exchange(&host,&guest,label,minute);}
        }
    }
    pub(super) fn settle_exhibitions(&mut self,boundary:GameClock,contacts:&mut super::contacts::Contacts)->io::Result<()>{
        let day=boundary.current_day();let minute=boundary.snapshot().total_minutes;let year=boundary.current_date().year;
        let due:Vec<_>=self.technology_v2.standards.pairs.keys().filter_map(|id|{
            (slot(id)==day.rem_euclid(28)).then(||id.clone())
        }).collect();
        for id in due{
            self.review_technical_protocols(&id,minute);
            let p=&self.technology_v2.standards.pairs[&id];
            let Some(s)=p.sample.clone() else{continue};
            let [host,guest]=p.governments.clone();
            let calibrated=self.protocol_in_force(&p.units[0],&p.units[1],MEASURES);
            if minute-s.minute>28*super::MINUTES_PER_DAY || self.diplomatic_units(&host,&guest).is_err() ||
                self.exchange_government(&s.workshop)!=Some(host.as_str()) ||
                !self.ledger.has_payment(&format!("carriage:{}",s.carriage),&s.payer,TRANSPORT_ACCOUNT,s.fare,"freight",&s.shipment){
                self.technology_v2.standards.pairs.get_mut(&id).unwrap().sample=None;continue;
            }
            let amounts=[s.fare-s.fare/2,s.fare/2]; // Exact shares of an actual carrier invoice.
            let funds=|gov:&str,n:i64|self.ledger.default_account(gov)
                .filter(|b|b.available>=n && self.discretionary_cash(gov)>=n && b.account_id==format!("account:treasury:{gov}"))
                .map(|b|b.account_id.to_owned());
            let (Some(a),Some(b))=(funds(&host,amounts[0]),funds(&guest,amounts[1])) else{continue};
            if s.payer==a || s.payer==b || self.ledger.room_for_receipt(&s.payer).is_none_or(|room|room<s.fare){continue}
            let ticket=format!("exposition:{id}:{year}");let refs=[format!("{ticket}:host"),format!("{ticket}:guest")];
            self.ledger.batch_payment(&ticket,&[
                PaymentLeg{id:&refs[0],from:&a,to:&s.payer,amount:amounts[0],kind:"service_fee",reference:&s.shipment},
                PaymentLeg{id:&refs[1],from:&b,to:&s.payer,amount:amounts[1],kind:"service_fee",reference:&s.shipment}],
                minute,&Default::default())?;
            let p=self.technology_v2.standards.pairs.get_mut(&id).unwrap();p.sample=None;p.held_year=Some(year);
            if calibrated {
                self.certify_exhibition_sample(&s.workshop);
                if s.minute <= minute && amounts.iter().all(|&n| n > 0)
                    && self.exhibition_parties_match(&s.workshop, &guest, &s.shipment, s.carriage, s.minute) {
                    contacts.measured(&s.workshop);
                }
            }
            self.report_technical_exchange(&host,&guest,"两国工业展品到会",minute);
        }
        Ok(())
    }
}

#[derive(Deserialize)] struct RailBook {nodes:Vec<Station>,edges:Vec<Line>}
#[derive(Deserialize)] struct Station {id:String,coordinate_id:String,name_1900:String}
#[derive(Deserialize)] struct Line {id:String,kind:String,path:Vec<String>,jurisdictions_1900:Vec<String>,gauge_mm:Vec<u16>,gauge_handling:String}
#[derive(Deserialize)] struct InstalledRail {id:String,origin_entity_id:String,destination_entity_id:String,origin_city:String,destination_city:String}
#[derive(Default)] struct BorderBook {mixed:BTreeMap<String,[String;2]>,segments:BTreeMap<String,[String;2]>, endpoints:BTreeMap<String,BTreeMap<String,[String;2]>>}
fn rail_book()->&'static BorderBook{
    static BOOK:OnceLock<BorderBook>=OnceLock::new();
    BOOK.get_or_init(||{
        let book:RailBook=serde_json::from_str(crate::transport_v2::RAIL_JSON).expect("invalid rail interchange catalog");
        let stations:BTreeMap<_,_>=book.nodes.into_iter().map(|n|(n.id.clone(),n)).collect();
        let host:Vec<_>=[
            include_str!("../../../../data/alpha/historical_transport_network_1900/international_rail.json"),
            include_str!("../../../../data/alpha/historical_transport_network_1900/named_rail.json"),
        ].into_iter().flat_map(|s| serde_json::from_str::<Vec<InstalledRail>>(s).expect("invalid registered rail catalog")).collect();
        let mut map=BorderBook::default();
        for e in book.edges{
            if e.kind=="cross_border" && e.gauge_handling=="transship" {
                if let [a,b]=e.jurisdictions_1900.as_slice(){
                    map.mixed.insert(format!("interchange:{}",e.id),[a.clone(),b.clone()]);
                }
            }
            if e.kind!="cross_border" || e.gauge_handling!="continuous" || e.gauge_mm.len()!=1 || e.gauge_mm[0]==0{continue}
            let [a,b]=e.jurisdictions_1900.as_slice() else{continue};
            let (Some(x),Some(y))=(e.path.first().and_then(|s|stations.get(s)),e.path.last().and_then(|s|stations.get(s))) else{continue};
            for (left,right,origin,dest) in [(x,y,a,b),(y,x,b,a)]{
                map.endpoints.entry(left.coordinate_id.clone()).or_default().insert(right.coordinate_id.clone(),[origin.clone(),dest.clone()]);
                for rail in &host {
                    if &rail.origin_entity_id==origin && &rail.destination_entity_id==dest &&
                        rail.origin_city==left.name_1900 && rail.destination_city==right.name_1900 {
                        map.segments.insert(rail.id.clone(),[origin.clone(),dest.clone()]);
                    }
                }
            }
        }map
    })
}

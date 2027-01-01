//! One furnace order at a time. The marine bill and the inland cart hold
//! belong to the same buyer. The road is a cost model, never a network arc.
use super::*;
use crate::formal_macro::{MacroEconomy,Shipment,short_legs::Leg};
use crate::administrative::AdministrativeOpening;

const ESCROW: &str = "susu_cart:reserved";
const MILL: [f64;2] = [98.2782,4.0238]; // geonames:1214302
const UNIT: &str = "cshapes_gw_850";

#[derive(Clone,Copy,Debug,Serialize,Deserialize,PartialEq)]
#[serde(deny_unknown_fields)]
pub(crate) struct Haul { effort: f64, rate: u32 }

impl Haul {
    pub(crate) fn survey(opening:&AdministrativeOpening, rate:u32) -> Option<Self> {
        let id=AdminId::from_pixel(4381)?;
        if rate==0 {return None;}
        let leg=|a,b| {
            if !opening.land_segment(a,b).ok()? {return None;}
            Some(Leg::from_site(id,a,b).effort_km)
        };
        // Stay on mapped land. Search a small inland bend if the direct
        // segment cuts the estuary. No ferry, railway or assumed bridge.
        let effort=leg(POINT,MILL).or_else(|| {
            let mut best=None::<f64>;
            for i in -4..=3 {
                for j in 0..=5 {
                    let via=[POINT[0]+0.02*f64::from(i),MILL[1]+0.02*f64::from(j)];
                    if opening.district_at(via)!=Some(id) {continue;}
                    if let (Some(a),Some(b))=(leg(POINT,via),leg(via,MILL)) {
                        best=Some(best.map_or(a+b,|x|x.min(a+b)));
                    }
                }
            }
            best
        })?;
        Some(Self {effort,rate})
    }
    fn leg(self)->Leg {Leg {effort_km:self.effort}}
    fn hours(self)->f64 {2.*HANDLING_HOURS+self.effort/3.}
    fn wage(self,q:f64)->i64 {(q*self.hours()*f64::from(self.rate)/1000.).ceil() as i64}
    pub(crate) fn fee(self,q:f64)->i64 {
        self.wage(q).max((q*self.leg().fee_per_tonne()).ceil() as i64)
    }
}

#[derive(Clone,Debug,Serialize,Deserialize,PartialEq)]
#[serde(deny_unknown_fields)]
pub(super) struct Road {
    pub(super) id:String,
    pub(super) landed:f64,
    gross:f64,
    cost:f64,
    invoice:i64,
    terms:Haul,
    left_at:Option<i64>,
}

impl Susu {
    pub(in crate::formal_macro) fn landed_cost(&mut self,id:&str,cost:f64) {
        if let Some(r)=self.road.as_mut().filter(|r|r.id==id) {r.cost+=cost;} else {self.bunker_cost+=cost;}
    }
    pub(crate) fn furnace_pending(&self)->bool {self.road.is_some()}
    pub(crate) fn furnace_ticket(&self,id:&str)->bool {self.road.as_ref().is_some_and(|r|r.id==id)}
    pub(crate) fn bunker(&self)->f64 {self.coal}
    pub(crate) fn on_road(&self)->f64 {self.road.as_ref().map_or(0.,|r|r.landed)}
    pub(super) fn queued(&self)->f64 {self.on_road()-self.moving()}
    pub(crate) fn moving(&self)->f64 {self.road.as_ref().filter(|r|r.left_at.is_some()).map_or(0.,|r|r.landed)}
    pub(super) fn valid_road(&self,now:i64,market:&str,ledger:&Ledger)->bool {
        let hold=self.road.as_ref().map_or(0,|r|r.terms.fee(r.gross));
        ledger.corridor_payroll_reserved(ESCROW,&Ledger::market_account_id(market),hold)
            && self.road.as_ref().is_none_or(|r| {
                r.terms.rate>0 && r.terms.effort.is_finite() && r.terms.effort>0.
                    && r.id.strip_prefix("formal_shipment:").is_some_and(|n|n.parse::<u64>().is_ok())
                    && r.gross>0. && r.gross.is_finite() && (0.0..=r.gross).contains(&r.landed)
                    && r.cost.is_finite() && r.cost>=0. && r.invoice>0
                    && ledger.payment(&format!("goods:{}",r.id)).is_some()
                    && r.left_at.is_none_or(|t| r.landed>0. && (0..=now).contains(&t))
            })
    }
    fn haul(&mut self,now:i64,input:&mut LocalInputs,dock:&mut f64,ledger:&mut Ledger,
        market:&str,capital:&mut f64)->io::Result<f64> {
        let Some(r)=self.road.as_mut() else {return Ok(0.)};
        let q=r.landed;
        if q<=0. || q>handling_room(input,*dock) || input.classes[0]<=0. {return Ok(0.);}
        let Ok(worker)=ledger.opening_class_account(CENTER,0) else {return Ok(0.)};
        let Some(left)=r.left_at else {
            let district=AdminId::from_pixel(4381).unwrap();
            let travel=q*r.terms.effort/3.;
            let hours=input.resources.district_budget(district).unwrap();
            if q*HANDLING_HOURS+travel>input.hours.min(*hours) {return Ok(0.);}
            *hours-=travel;
            input.hours-=travel;
            handle(input,dock,q);
            r.left_at=Some(now);
            return Ok(0.);
        };
        if (now-left)/MINUTES_PER_DAY<r.terms.leg().days() {return Ok(0.);}
        let fee=r.terms.fee(q);
        let gross=r.terms.fee(r.gross);
        let wage=r.terms.wage(q);
        let sender=Ledger::market_account_id(market);
        let batch=format!("susu_cart:{}",r.id);
        let wages=format!("{batch}:wage");
        let fare=format!("{batch}:fare");
        ledger.ensure_transport_account()?;
        if ledger.room_for_receipt(&worker).unwrap_or(0)<wage
            || ledger.room_for_receipt(TRANSPORT_ACCOUNT).unwrap_or(0)<fee-wage {return Ok(0.);}
        let mut legs=vec![PaymentLeg {id:&wages,from:&sender,to:&worker,amount:wage,kind:"wage",reference:&r.id}];
        if fee>wage {legs.push(PaymentLeg {id:&fare,from:&sender,to:TRANSPORT_ACCOUNT,
            amount:fee-wage,kind:"service_fee",reference:&r.id});}
        ledger.batch_payment(&batch,&legs,now,&BTreeMap::from([(ESCROW,gross)]))?;
        *capital+=(gross-fee) as f64;
        handle(input,dock,q);
        self.to_mill+=q;
        self.road=None;
        Ok(q)
    }
}

impl MacroEconomy {
    pub(crate) fn reserve_cart(&self,ledger:&mut Ledger,fee:i64)->io::Result<()> {
        let claims=Self::producer_receipts_due(&self.producer_receipts,UNIT);
        if self.markets[UNIT].available_cash(ledger,claims)<fee {
            return Err(io::Error::from(io::ErrorKind::WouldBlock));
        }
        ledger.reserve(ESCROW,&Ledger::market_account_id(&self.markets[UNIT].id),fee)
    }
    pub(crate) fn undo_cart(ledger:&mut Ledger,fee:i64)->io::Result<()> {ledger.release(ESCROW,fee)}
    pub(crate) fn commit_cart(&mut self,terms:Haul,gross:f64) {
        let row=self.shipments.last_key_value().unwrap().1;
        let id=row.id.clone();
        let local=self.local.get_mut(CENTER).unwrap();
        local.producer_cash-=terms.fee(gross) as f64;
        local.susu.as_mut().unwrap().road=Some(Road {id,terms,gross,invoice:row.value_centimes,
            cost:0.,landed:0.,left_at:None});
    }
    pub(in crate::formal_macro) fn cancel_susu_cart(&mut self,row:&Shipment,ledger:&mut Ledger)->io::Result<()> {
        if !self.inputs.industry_susu || row.commodity!="coal" {return Ok(());}
        let Some(node)=self.local.get_mut(CENTER) else {return Ok(())};
        let Some(port)=node.susu.as_mut() else {return Ok(())};
        if let Some(r)=port.road.as_ref().filter(|r|r.id==row.id && r.landed==0.) {
            let fee=r.terms.fee(r.gross);
            ledger.release(ESCROW,fee)?;
            node.producer_cash+=fee as f64;
            port.road=None;
        }
        Ok(())
    }
    pub(crate) fn validate_susu_road_ticket(&self,ledger:&Ledger)->io::Result<()> {
        let Some(r)=self.local.get(CENTER).and_then(|n|n.susu.as_ref()).and_then(|p|p.road.as_ref()) else {return Ok(())};
        let sea=self.shipments.values().find(|row|row.id==r.id);
        if !ledger.has_payment(&format!("goods:{}",r.id),&Ledger::market_account_id(&self.markets[UNIT].id),
            &Ledger::market_account_id(&self.markets["cshapes_gw_827"].id),r.invoice,"goods",&r.id)
            || (r.landed==0.)!=sea.is_some() || sea.is_some_and(|row|row.commodity!="coal" || row.value_centimes!=r.invoice
            || row.units!=r.gross || !row.carriage.as_ref().is_some_and(|c|dedicated(c.centers.as_ref()))) {
            return Err(invalid("Susu cart and marine bill disagree"));
        }
        Ok(())
    }
    pub(crate) fn susu_shift(&mut self,now:i64,input:&mut LocalInputs,ledger:&mut Ledger,
        pump:Option<PipeOrder>)->io::Result<()> {
        let Some(node)=self.local.get_mut(CENTER) else {return Ok(())};
        let Some(port)=node.susu.as_mut() else {return Ok(())};
        let market=self.markets.get_mut(UNIT).unwrap();
        let dock=&mut node.short_legs.remaining_dock;
        let cost=port.road.as_ref().map_or(0.,|r|r.cost+r.terms.fee(r.landed) as f64);
        let delivered=port.haul(now,input,dock,ledger,&market.id,&mut node.producer_cash)?;
        if delivered>0. {
            let stock=node.goods.get_mut("coal").unwrap();
            stock.landed_unit_cost=Some((stock.inventory*stock.landed_unit_cost.unwrap_or_else(||stock.unit_price())+cost)
                /(stock.inventory+delivered));
            stock.inventory+=delivered;
            stock.manufactured_here=false;
            market.commodities.get_mut("coal").unwrap().inventory+=delivered;
            self.stock_revision+=1;
        }
        port.unload(now,input,dock,ledger)?;
        if let Some(order)=pump {
            let claims=Self::producer_receipts_due(&self.producer_receipts,UNIT);
            let shelf=&mut node.goods.get_mut("kerosene").unwrap().inventory;
            let before=*shelf;
            port.load(now,&order,input,dock,shelf,&mut node.producer_cash,market,claims,ledger)?;
            if before!=*shelf {self.stock_revision+=1;}
        }
        Ok(())
    }
}

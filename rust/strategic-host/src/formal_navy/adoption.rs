use super::*;
use crate::formal_clock::MINUTES_PER_DAY as DAY;

// Dates are observations, not scheduled delivery dates. Old hulls can
// acquire a later sailing record without inventing a commissioning day.
#[derive(Default,Serialize,Deserialize)]
#[serde(default,deny_unknown_fields)]
pub(super) struct Service {
    pub(super) delivered:Option<i64>,
    pub(super) sailed:Option<i64>,
    pub(super) escort:Option<(i64,u64,String)>,
}

impl Service {
    pub(super) fn valid(&self,o:&ShipyardOrder,today:i64,surface:bool)->bool {
        let first=self.delivered.unwrap_or(o.completes_day);
        self.delivered.is_none_or(|d|o.completed && (o.completes_day..=today).contains(&d))
            && self.sailed.is_none_or(|d|o.completed && (first..=today).contains(&d))
            && self.escort.as_ref().is_none_or(|(d,t,e)|surface && o.completed && *t>0
                && (first..=today).contains(d) && catalogue().is_ok_and(|c|c.routes.contains_key(e)))
    }
}

impl InitialWorld {
    pub(in crate::formal_bootstrap) fn naval_adoption(&self,owner:&str,
        out:&mut crate::formal_bootstrap::tech::Adoption<'_>) {
        self.series_adoption(owner,out);
        self.fast_adoption(owner,out);
        let dd=out.has("destroyers");
        let escort=out.has("convoy_escort");
        let sonar=out.has("active_sonar");
        let coastal=out.has("coastal_submarines");
        let ocean=out.has("ocean_submarines");
        if !(dd || escort || sonar || coastal || ocean || out.has("ocean_cruisers") || out.has("dreadnoughts") || out.has("aircraft_carriers")) {return;}
        let Ok(c)=catalogue() else {return};
        for (key,o) in &self.navy.shipyards {
            if self.navy.fleets.get(&o.fleet).is_none_or(|f|f.government!=owner) {continue;}
            let Some(port)=c.ports.get(&o.port_id) else {continue};
            let (id,service,other)=if let Some(d)=self.navy.destroyers.get(key) {
                if !(dd || escort || sonar) {continue;}
                ("destroyers",&d.service,"coal")
            } else if let Some(c)=self.navy.cruisers.get(key) {
                if !(escort || out.has("ocean_cruisers")) {continue;}
                ("ocean_cruisers",&c.service,"coal")
            } else if let Some(c)=self.navy.dreadnoughts.get(key) {
                if !out.has("dreadnoughts") {continue;}
                ("dreadnoughts",&c.service,"coal")
            } else if let Some(c)=self.navy.carriers.get(key) {
                if !out.has("aircraft_carriers") || self.ledger.disputed(key){continue;}
                ("aircraft_carriers",&c.service,"coal")
            } else if let Some(b)=self.navy.submarines.get(key) {
                let subject=if b.ocean {"ocean_submarines"} else {"coastal_submarines"};
                if !out.has(subject) {continue;}
                (subject,&b.service,"copper")
            } else {continue};
            let Some(minute)=self.ledger.payment_minute(&format!("{key}:steel")) else {continue};
            if !self.ledger.has_payment_batch(key) || ["steel","machinery",other].iter().any(|g|{
                let receipt=format!("{key}:{g}");
                self.ledger.payment_minute(&receipt)!=Some(minute) || self.ledger.disputed(&receipt)
            }) {continue;}
            if !o.completed {
                if out.has(id) {out.signed(id,minute/DAY,&port.name,"已付造舰材料款，待交舰");}
                continue;
            }
            if out.has(id) {
                if let Some(d)=service.delivered {out.installed(id,d,&port.name,"船坞已交舰");}
                if let Some(d)=service.sailed {out.used(id,d,&port.name,1,"艘出航");}
            }
            if !matches!(id,"destroyers"|"ocean_cruisers") {continue;}
            let vessel=if id=="destroyers" {format!("fleet:destroyer:{key}")} else {format!("fleet:ocean-cruiser:{key}")};
            if escort {
                if let Some(m)=self.navy.convoys.get(&vessel) {
                    if service.escort.as_ref().is_none_or(|(_,t,_)|*t!=m.ticket) {
                        out.signed("convoy_escort",m.ordered/DAY,&port.name,format!("商票{}待会合",m.ticket));
                    }
                }
                if let Some((d,t,_))=&service.escort {
                    out.used("convoy_escort",*d,format!("{} · 商票{t}",port.name),1,"次在站护航");
                }
            }
            if sonar && id=="destroyers" {self.sonar_adoption(owner,&vessel,out);}
        }
    }
}

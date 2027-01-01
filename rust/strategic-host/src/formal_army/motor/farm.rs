// Provenance only, never a second stock. Ordinary sales have priority.
// Take the lower bound still on the shelf after every other source.
use super::*;

#[derive(Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct FarmLot {
    pub(super) maker:String,
    pub(super) day:u32,
    pub(super) output:String,
    pub(super) center:String,
    milli:i64,
}

pub(super) struct Seal {maker:String,day:u32,output:String,milli:i64,opening:f64,imports:f64}

impl InitialWorld {
    pub(in crate::formal_bootstrap) fn seal_farm_sets(&mut self,day:u32,
        makers:&BTreeMap<String,Vec<String>>,busy:&BTreeSet<String>) {
        let installed=self.armies.motors.farms.iter()
            .filter(|(id,s)|self.clear_farm_set(**id,s))
            .map(|(_,s)|s.maker.clone()).collect::<BTreeSet<_>>();
        for (center,firms) in makers {
            let available=self.macro_economy.spare_output(center);
            if available<=0 {continue;}
            let node=&self.macro_economy.local[center];
            let station=center.strip_prefix("market:center:").or_else(||self.transport.network().area_node(&node.unit));
            let Some(d)=station.and_then(|s|self.administrative_opening.station_district(self.transport.network(),s))
                else {continue};
            let row=&node.goods["machinery"];
            let Some(seal)=firms.iter().filter(|f|!busy.contains(*f) && !installed.contains(*f)).find_map(|f|{
                let p=self.enterprises.lines.get(f).map(|l|&l.plant).or_else(||self.funded_site_base(f))?;
                if p.district_id!=d || p.polity!=node.unit {return None;}
                let output=self.truck_shift(p,day)?;
                let milli=available.min(p.outputs.get("machinery")?.checked_mul(*self.enterprises.industry_daily_batches.get(f)?)?);
                (milli>0 && !self.ledger.disputed(&output))
                    .then(||Seal{maker:f.clone(),day,output,milli,opening:row.inventory,imports:row.imports})
            }) else {continue};
            self.armies.motors.seals.insert(center.clone(),seal);
        }
    }

    pub(in crate::formal_bootstrap) fn supply_farm_set(&mut self,center:&str,lot:u64,n:i64) {
        let Some(seal)=self.armies.motors.seals.remove(center) else {return};
        let row=&self.macro_economy.local[center].goods["machinery"];
        // Credit_purchase already removed this lot at the agreed price.
        // Even withdrawn off-market output counts against the floor.
        let other=(row.produced-seal.milli as f64/1000.).max(0.)+(row.imports-seal.imports).max(0.);
        let left=((row.inventory-seal.opening-other)*1000.).floor() as i64;
        let milli=left.saturating_add(n).min(n).min(seal.milli);
        if milli<=0 || row.inventory+n as f64/1000.>seal.opening+row.produced+crate::formal_macro::QUANTITY_EPSILON {return;}
        self.armies.motors.farms.insert(lot,FarmLot{
            maker:seal.maker,day:seal.day,output:seal.output,center:center.to_owned(),milli});
    }

    pub(in crate::formal_bootstrap) fn release_farm_sets(&mut self) {
        self.armies.motors.seals.clear();
    }

    pub(super) fn validate_farm_sets(&self)->io::Result<()> {
        for (&id,s) in &self.armies.motors.farms {
            let Some(p)=self.funded_site_base(&s.maker) else {return Err(invalid("农机承制厂不存在"))};
            if p.recipe!="machine_works" || s.milli<=0 || crate::calendar::date_at_day(i64::from(s.day)).0<1910
                || !self.macro_economy.local.get(&s.center).is_some_and(|n|n.unit==p.polity)
                || !shift_present(&self.ledger,p,s.day,&s.output)
                || !self.farm_kit_source(id,&s.center,s.day,s.milli,false) {
                return Err(invalid("农机具名供货、生产班和改装单不符"));
            }
        }
        Ok(())
    }

    fn clear_farm_set(&self,id:u64,s:&FarmLot)->bool {
        !self.ledger.disputed(&s.output) && self.farm_kit_source(id,&s.center,s.day,s.milli,true)
    }

    pub(super) fn installed_farm_set(&self,f:&str)->bool {
        self.armies.motors.farms.iter().any(|(&id,s)|s.maker==f && self.clear_farm_set(id,s))
    }

    pub(super) fn farm_set_record(&self,f:&str,by:i64)->bool {
        self.armies.motors.farms.iter().any(|(&id,s)|s.maker==f && self.farm_kit_installed(id).is_some_and(|d|d<=by))
    }
}

impl ArmyBook {
    pub(in crate::formal_bootstrap) fn retain_farm_sets(&mut self,live:impl Fn(&u64)->bool) {
        self.motors.farms.retain(|id,_|live(id));
    }
}

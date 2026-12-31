use super::*;

// Reference design load for public carriage only. No vehicles or employees
// are created here. A named dispatch supplies its own complete gross weight.
pub(in crate::transport) const EMPTY_KG:u64=3500+80;

#[derive(Clone,Copy,Serialize,Deserialize)]
pub(super) enum Crossing {
    GoodsGrams(u64),
    VehicleKg(u32),
    FootParty(u32),
}

impl Plan {
    pub(crate) fn temporary_party(&self)->bool {matches!(self.crossing,Some(Crossing::FootParty(_)))}
    pub(crate) fn gross_goods_kg(&self)->Option<u64>{
        let Crossing::GoodsGrams(g)=self.crossing? else{return None};
        Some(EMPTY_KG+g.div_ceil(1000))
    }
    pub(crate) fn with_goods(mut self,grams:u64)->Self {
        if self.route.legs.iter().any(|l|l.mode==TransportMode::Road) {
            self.crossing=Some(Crossing::GoodsGrams(grams));
        }
        self
    }
    pub(crate) fn cargo_matches(&self,grams:u64)->bool {
        match self.crossing {
            None=>true,
            Some(Crossing::GoodsGrams(g))=>g==grams,
            _=>false,
        }
    }
    pub(crate) fn vehicle_matches(&self,kg:u32)->bool {
        self.crossing.is_none() || matches!(self.crossing,Some(Crossing::VehicleKg(g)) if g==kg)
    }
}

impl Operations {
    pub(crate) fn temporary_parties(&self)->impl Iterator<Item=u64>+'_ {
        self.state.reservations.iter().filter_map(|(&id,r)|r.plan.temporary_party().then_some(id))
    }
    pub(crate) fn bulk_payload_kg(&self,path:&BulkRoute)->Option<u32> {
        if self.network.bridge_limits.is_empty(){return None;}
        path.route.legs.iter().filter_map(|l|self.network.bridge_limits.get(&l.segment_id))
            .map(|kg|kg-EMPTY_KG as u32).min()
    }
    // A partially filled last slot may fit where a full slot would not.
    // Never put the resulting mass-specific path in the shared slot cache.
    pub(crate) fn weighed_station_route(&mut self,start:usize,end:usize,modes:ModeSet,load:u32,grams:u64)
        ->Option<Arc<BulkRoute>> {
        if self.network.bridge_limits.is_empty() || !modes.contains(TransportMode::Road)
            || self.network.bridge_limits.values().all(|&limit| {
                let room=u64::from(limit)-EMPTY_KG;
                room<=1000*u64::from(load.saturating_sub(1)) || room>=1000*u64::from(load)
            }) {
            return self.one_off_station_route(start,end,modes,load);
        }
        let req=TransportRequest{from:self.network.nodes.get(start)?.id.clone(),to:self.network.nodes.get(end)?.id.clone(),
            allowed_modes:modes,capacity_units:load};
        let mut route=self.network.route_with_weight(&req,Some(Traffic::Trade),&self.freight_technology,None,Some(grams)).ok()?;
        if route.legs.is_empty(){return None;}
        self.nominal_profiles(&mut route);
        let lines=route.legs.iter().map(|l|self.network.segment_ids[&l.segment_id]).collect();
        let departures=route.legs.iter().map(|l|self.network.node_ids[&l.from]).collect();
        Some(Arc::new(BulkRoute{heavy:BTreeMap::new(),route:Arc::new(route),lines,departures,ceiling:load}))
    }
    pub(crate) fn vehicle_fits(&self,id:&str,kg:u32)->bool {
        kg>0 && self.network.bridge_limits.get(id).is_none_or(|&limit|kg<=limit)
    }
    pub(super) fn deck_ok(&self,p:&Plan,t:Traffic)->bool {
        let kg=match p.crossing {
            None if t.seats()=>Some(EMPTY_KG+80*u64::from(p.load)),
            // Temporary infantry deck. 80 kg per person plus 20 kg of kit.
            // Materials used to erect it stay on the site.
            Some(Crossing::FootParty(kg)) if t==Traffic::Passenger && (6..=12).contains(&p.load)
                && kg==100*p.load && p.route.legs.len()==1 && self.network.bridge_limits.contains_key(&p.route.legs[0].segment_id)
                =>Some(u64::from(kg)),
            None=>None,
            Some(Crossing::GoodsGrams(g)) if !t.seats() && g>0 && g.div_ceil(1_000_000)==u64::from(p.load)
                =>Some(EMPTY_KG+g.div_ceil(1000)),
            Some(Crossing::VehicleKg(g)) if t==Traffic::Trade && g>0 && p.route.legs.len()==1
                && p.route.legs[0].mode==TransportMode::Road=>Some(u64::from(g)),
            _=>return false,
        };
        self.network.bridge_limits.is_empty() || p.route.legs.iter().all(|l|
            self.network.bridge_limits.get(&l.segment_id).is_none_or(|&limit|kg.is_some_and(|g|g<=u64::from(limit))))
    }
}

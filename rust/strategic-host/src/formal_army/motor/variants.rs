// Physical kits share a chassis but carry different armour, engine and
// maintenance requirements. A model change consumes a complete new package.
use super::*;
pub(in crate::formal_bootstrap::army::motor::chassis) use crate::land_battle::TankModel;

impl TankModel {
    pub(in crate::formal_bootstrap::army::motor::chassis) fn subject(self)->&'static str {
        match self {Self::Early=>SUBJECT,Self::Light=>"light_tanks",Self::Infantry=>"infantry_tanks",Self::Medium=>"medium_tanks",
            Self::Destroyer=>"tank_destroyers",Self::Howitzer=>"self_propelled_artillery",Self::Carrier=>"armoured_personnel_carriers",Self::Heavy=>"heavy_tanks",Self::Universal=>"universal_tanks"}
    }
    pub(in crate::formal_bootstrap::army::motor::chassis) fn label(self)->&'static str {
        match self {Self::Early=>"早期坦克",Self::Light=>"轻型坦克",Self::Infantry=>"步兵坦克",Self::Medium=>"中型坦克",
            Self::Destroyer=>"坦克歼击车",Self::Howitzer=>"自行火炮",Self::Carrier=>"装甲输送车",Self::Heavy=>"重型坦克",Self::Universal=>"通用坦克"}
    }
    pub(in crate::formal_bootstrap::army::motor::chassis) fn description(self)->&'static str {
        match self {
            Self::Universal=>"试车线路任一端1.5公里内按中坦机动，断路停用机动射击。其他地点低速伴随步兵，同场不换任务",
            Self::Early=>"壕前突击",
            Self::Light=>"开阔地侦察追击，反装甲命中易损，未铺面深泥风险按地区水分可用度估计",
            Self::Infantry=>"低速伴随，压制固定阵地时近距掩护步兵",
            Self::Medium=>"指定出厂路端点1.5公里内机动直射，须整车运力充足且无断桥，离路限壕前突击",
            Self::Heavy=>"含平车满油50货位，单段铁路调防另签，距卸车站1.5公里内会合，停稳近攻工事，返厂须另运",
            Self::Destroyer=>"另占实领制式野炮一套和一名炮手，机动拦击装甲，粗糙地形须停车",
            Self::Howitzer=>"另占实领制式野炮一套和一名炮手，伴随装甲压制远处步兵与近距工事",
            Self::Carrier=>"同令接续先行坦克，10席分批，含空返每满或不足10公里计一次，末批接敌时受护",
        }
    }
    pub(in crate::formal_bootstrap::army::motor::chassis) fn burn(self)->i64 {
        match self {Self::Early=>20,Self::Light=>15,Self::Infantry=>30,Self::Medium=>35,Self::Destroyer=>32,Self::Howitzer=>38,Self::Carrier=>18,Self::Heavy=>45,Self::Universal=>40}
    }
    pub(in crate::formal_bootstrap::army::motor::chassis) fn fill(self)->i64 {self.burn()*LIMIT as i64}
    pub(super) fn hours(self,service:bool)->i64 {
        match (self,service) {
            (Self::Early,false)=>96,(Self::Early,true)=>16,
            (Self::Light,false)=>88,(Self::Light,true)=>14,
            (Self::Infantry,false)=>144,(Self::Infantry,true)=>24,
            (Self::Medium,false)=>160,(Self::Medium,true)=>28,
            (Self::Universal,false)=>216,(Self::Universal,true)=>40,
            (Self::Heavy,false)=>320,(Self::Heavy,true)=>64,
            (Self::Destroyer,false)=>168,(Self::Destroyer,true)=>32,
            (Self::Howitzer,false)=>184,(Self::Howitzer,true)=>36,
            (Self::Carrier,false)=>112,(Self::Carrier,true)=>18,
        }
    }
    pub(super) fn steel(self,service:bool)->i64 {
        match (self,service) {
            (Self::Early,false)=>2000,(Self::Early,true)=>100,
            (Self::Light,false)=>1500,(Self::Light,true)=>75,
            (Self::Infantry,false)=>4500,(Self::Infantry,true)=>225,
            (Self::Medium,false)=>6000,(Self::Medium,true)=>300,
            (Self::Universal,false)=>7200,(Self::Universal,true)=>360,
            (Self::Heavy,false)=>23500,(Self::Heavy,true)=>1200,
            (Self::Destroyer,false)=>5250,(Self::Destroyer,true)=>265,
            (Self::Howitzer,false)=>5700,(Self::Howitzer,true)=>285,
            (Self::Carrier,false)=>1750,(Self::Carrier,true)=>90,
        }
    }
}

impl Vehicle {
    pub(super) fn model(&self)->TankModel {
        self.jobs.last().and_then(|o|o.kit.as_ref()).map_or(TankModel::Early,|k|k.target.model)
    }
}

impl InitialWorld {
    pub(in crate::formal_bootstrap::army::motor::chassis) fn tank_preference(&self,o:&Order)->u8 {
        let Some(k)=&o.kit else {return 0};
        let armor=self.armies.units.values().any(|a|self.military_counter_public(a) && a.deployed_armor_bp()>0
            && self.at_war(&o.owner,&a.government) && ground_distance_metres(a.point,self.armies.units[&o.army].point)<=50_000.);
        let fortified=self.armies.units.values().any(|a|self.military_counter_public(a) && a.condition.post.is_some() && self.at_war(&o.owner,&a.government)
            && ground_distance_metres(a.point,self.armies.units[&o.army].point)<=50_000.);
        match k.target.model {
            TankModel::Universal if !k.target.convert || fortified && armor=>0,
            TankModel::Heavy if fortified || !k.target.convert=>0,
            TankModel::Carrier if self.nearby_lead(&o.army)=>0,
            TankModel::Destroyer if armor=>0,
            TankModel::Howitzer if !armor && fortified=>0,
            _ if k.target.convert=>4,
            TankModel::Destroyer|TankModel::Howitzer=>3,
            TankModel::Medium if !fortified=>1,
            TankModel::Infantry if fortified=>1,
            TankModel::Light if !fortified=>2,
            TankModel::Early=>3,
            _=>4,
        }
    }
    pub(in crate::formal_bootstrap::army) fn tank_model(&self,id:&str)->TankModel {
        self.armies.motors.chassis.tanks.values().find(|v|v.crew()==id).map_or(TankModel::Early,Vehicle::model)
    }

    pub(in crate::formal_bootstrap) fn tank_design_site(&self,owner:&str)->bool {
        let w=&self.armies.motors.chassis;
        w.deliveries.values().any(|o|o.owner==owner && self.uncontested_chassis(o)
            && self.funded_site_base(&o.maker).is_some_and(|p|self.supply_controller(p.district_id)==Some(owner)
                && (self.tank_candidate(o,p.district_id).is_some() || w.tanks.get(&o.slot()).is_some_and(|v|
                    self.tank_paid(v) && self.tank_crew(v.crew(),owner) && self.chassis_unit(v.crew(),p.district_id,owner)))))
    }
}

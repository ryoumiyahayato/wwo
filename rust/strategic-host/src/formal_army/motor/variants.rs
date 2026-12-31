// Physical kits share a chassis but carry different armour, engine and
// maintenance requirements. A model change consumes a complete new package.
use super::*;
pub(in crate::formal_bootstrap::army::motor::chassis) use crate::land_battle::TankModel;

impl TankModel {
    pub(in crate::formal_bootstrap::army::motor::chassis) fn subject(self)->&'static str {
        match self {Self::Early=>SUBJECT,Self::Light=>"light_tanks",Self::Infantry=>"infantry_tanks",Self::Medium=>"medium_tanks"}
    }
    pub(in crate::formal_bootstrap::army::motor::chassis) fn label(self)->&'static str {
        match self {Self::Early=>"早期坦克",Self::Light=>"轻型坦克",Self::Infantry=>"步兵坦克",Self::Medium=>"中型坦克"}
    }
    pub(in crate::formal_bootstrap::army::motor::chassis) fn description(self)->&'static str {
        match self {
            Self::Early=>"壕前突击",
            Self::Light=>"开阔地侦察追击，反装甲命中易损，未铺面深泥风险按地区水分可用度估计",
            Self::Infantry=>"低速伴随，压制固定阵地时近距掩护步兵",
            Self::Medium=>"指定出厂路端点1.5公里内机动直射，须整车运力充足且无断桥，离路限壕前突击",
        }
    }
    pub(in crate::formal_bootstrap::army::motor::chassis) fn burn(self)->i64 {
        match self {Self::Early=>20,Self::Light=>15,Self::Infantry=>30,Self::Medium=>35}
    }
    pub(in crate::formal_bootstrap::army::motor::chassis) fn fill(self)->i64 {self.burn()*LIMIT as i64}
    pub(super) fn hours(self,service:bool)->i64 {
        match (self,service) {
            (Self::Early,false)=>96,(Self::Early,true)=>16,
            (Self::Light,false)=>88,(Self::Light,true)=>14,
            (Self::Infantry,false)=>144,(Self::Infantry,true)=>24,
            (Self::Medium,false)=>160,(Self::Medium,true)=>28,
        }
    }
    pub(super) fn steel(self,service:bool)->i64 {
        match (self,service) {
            (Self::Early,false)=>2000,(Self::Early,true)=>100,
            (Self::Light,false)=>1500,(Self::Light,true)=>75,
            (Self::Infantry,false)=>4500,(Self::Infantry,true)=>225,
            (Self::Medium,false)=>6000,(Self::Medium,true)=>300,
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
        if k.target.convert {return 3;}
        let fortified=self.armies.units.values().any(|a|self.military_counter_public(a) && a.condition.post.is_some() && self.at_war(&o.owner,&a.government)
            && ground_distance_metres(a.point,self.armies.units[&o.army].point)<=50_000.);
        match k.target.model {
            TankModel::Medium if !fortified=>0,
            TankModel::Infantry if fortified=>0,
            TankModel::Light if !fortified=>1,
            TankModel::Early=>2,
            _=>3,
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

//! Commodity seals and the public quotation sheet. The group keys are the
//! original catalogue filters. Row labels describe the actual finer category.
use super::*;
use super::bourse::change;
use crate::skin1900::{palette,rule,alpha};

fn category(key:&str,en:bool)->&'static str {
    let (zh,eng)=match key {
        "agricultural_food"=>("基础食品","Staples"),
        "processed_food"=>("加工食品","Processed"),
        "colonial_consumable"=>("茶烟等","Colonial"),
        "agricultural_raw"=>("农牧原料","Farm goods"),
        "industrial_raw"=>("工业原料","Raw inputs"),
        "industrial_intermediate"=>("中间品","Intermed."),
        "energy_raw"=>("能源","Energy"),
        "mineral_raw"=>("矿产","Minerals"),
        "mass_manufacture"=>("量产制品","Mass mfg."),
        "local_service"=>("本地服务","Local svc."),
        "household_consumable"=>("日用品","Household"),
        "capital_good"=>("设备","Equip."),
        "military_good"=>("军用品","Military"),
        "luxury"=>("高档品","Luxury"),
        "order"=>("企业订单","Orders"),
        _=>("—","—"),
    };
    if en {eng} else {zh}
}

// Stock and unit price use the same lot size. Keep the stock multiplier
// separate from its quantity, e.g. 0.257 (1M sticks).
pub(super) fn book_unit(unit:&str,en:bool)->&str {
    if !en {return unit;}
    match unit {
        "百万发"=>"1M rds", "百万支"=>"1M sticks", "千支"=>"1k arms",
        "标准车组"=>"std trainset", "标准机组"=>"std mach. set",
        "百吨公里"=>"100 t-km", "百头"=>"100 head", "千件"=>"1k pcs",
        "百件"=>"100 pcs", "百套"=>"100 sets", "百匹"=>"100 bolts",
        "百箱"=>"100 cases", _=>market_unit(unit,en),
    }
}

pub(super) fn seal(m:&mut Mesh,x:f32,y:f32,id:&str,cat:&str) {
    let p=palette();
    let ink=match cat {
        "agricultural_food"|"agricultural_raw"|"colonial_consumable"=>p.success,
        "processed_food"|"luxury"=>p.gold,
        "military_good"|"energy_raw"=>p.warning,
        _=>p.ivory,
    };
    let line=|m:&mut Mesh,a:f32,b:f32,c:f32,d:f32|m.line([x+a,y+b],[x+c,y+d],1.7,ink);
    let paper=p.shade;
    m.shape(&[[x-11.,y-7.],[x-7.,y-11.],[x+7.,y-11.],[x+11.,y-7.],
        [x+11.,y+7.],[x+7.,y+11.],[x-7.,y+11.],[x-11.,y+7.]],paper);
    let cut=|m:&mut Mesh,a:f32,b:f32,c:f32,d:f32|m.line([x+a,y+b],[x+c,y+d],1.5,paper);
    // Local outlines are convex. Interior cuts use the same paper as the seal.
    macro_rules! face {
        ($([$a:expr,$b:expr]),+) => {m.shape(&[$([x+$a,y+$b]),+],ink)};
    }
    let round=|m:&mut Mesh,a:f32,b:f32,r:f32| {
        let d=r*0.45;
        let (u,v)=(x+a,y+b);
        m.shape(&[[u-d,v-r],[u+d,v-r],[u+r,v-d],[u+r,v+d],
            [u+d,v+r],[u-d,v+r],[u-r,v+d],[u-r,v-d]],ink);
    };
    match id {
        "raw_cotton"=>{
            round(m,0.,-5.,4.);round(m,-4.,-1.,4.);round(m,4.,-1.,4.);
            for s in [-1.,1.] {face!([s*8.,4.],[0.,5.],[0.,9.]);}
            line(m,0.,2.,0.,8.);
        }
        "raw_silk"=>{
            // Cocoon and the unwinding filament.
            face!([-7.,-4.],[-4.,-8.],[0.,-8.],[3.,-4.],[3.,3.],[0.,7.],[-4.,7.],[-7.,3.]);
            cut(m,-7.,0.,3.,-4.);cut(m,-7.,4.,3.,0.);
            line(m,0.,6.,5.,7.);line(m,5.,7.,8.,3.);line(m,8.,3.,8.,-4.);
        }
        "wool"=>{
            round(m,-1.,-1.,7.);
            cut(m,-7.,-5.,4.,5.);cut(m,-3.,-8.,6.,0.);cut(m,-7.,4.,-2.,0.);
            line(m,-2.,5.,4.,8.);line(m,4.,8.,9.,5.);
        }
        "wool_cloth"=>{
            m.rect(x-7.,y-8.,14.,13.,ink);
            for a in [-3.,3.] {cut(m,a,-8.,a,5.);}
            cut(m,-7.,0.,7.,0.);
            for a in [-6.,-2.,2.,6.] {line(m,a,4.,a,8.);}
        }
        "silk_goods"=>{
            face!([-9.,-7.],[0.,-3.],[0.,2.],[-8.,5.]);
            face!([9.,-7.],[0.,-3.],[0.,2.],[8.,5.]);
            for s in [-1.,1.] {
                face!([0.,1.],[3.*s,2.],[6.*s,9.],[s,7.]);
                cut(m,2.*s,-4.,2.*s,3.);
            }
        }
        "perfume_cosmetics"=>{
            m.rect(x-3.,y-9.,6.,3.,ink);line(m,0.,-7.,0.,-2.);
            face!([-7.,0.],[-4.,-3.],[4.,-3.],[7.,0.],[6.,8.],[-6.,8.]);
            m.rect(x-3.,y+1.,6.,4.,paper);line(m,5.,-7.,9.,-8.);
        }
        "porcelain_fine_glass"=>{
            line(m,-5.,-8.,5.,-8.);m.rect(x-3.,y-7.,6.,6.,ink);
            face!([-7.,1.],[-3.,-3.],[3.,-3.],[7.,1.],[5.,6.],[3.,8.],[-3.,8.],[-5.,6.]);
            cut(m,-7.,1.,0.,4.);cut(m,0.,4.,7.,1.);
        }
        "potatoes"=>{
            face!([-9.,-1.],[-6.,-6.],[2.,-8.],[7.,-6.],[9.,0.],[4.,6.],[-3.,8.],[-8.,5.]);
            for (a,b) in [(-5.,0.),(0.,-5.),(4.,0.),(-1.,3.)] {m.rect(x+a,y+b,2.,2.,paper);}
        }
        "pulses"=>{
            face!([-9.,6.],[-6.,-2.],[1.,-7.],[9.,-8.],[7.,0.],[1.,5.],[-6.,8.]);
            for (a,b) in [(-5.,3.),(-1.,0.),(3.,-4.)] {m.rect(x+a,y+b,3.,3.,paper);}
        }
        "rice"=>{
            round(m,-4.,-2.,3.);round(m,0.,-4.,4.);round(m,5.,-2.,3.);
            face!([-9.,1.],[9.,1.],[5.,6.],[-5.,6.]);line(m,-3.,8.,3.,8.);
        }
        "rye"=>{
            line(m,-6.,9.,5.,-7.);
            for i in [0.,1.,2.] {
                let a=-4.+i*3.;let b=5.-i*4.;
                line(m,a,b,a,b-6.);line(m,a,b,a+6.,b-2.);
            }
        }
        "wheat"=>{
            line(m,0.,8.,0.,-8.);
            for b in [-4.,1.,6.] {
                for s in [-1.,1.] {face!([0.,b],[s*6.,b-5.],[s*5.,b-1.],[0.,b+2.]);}
            }
        }
        "salt"=>{
            m.rect(x-4.,y-8.,8.,4.,ink);
            for a in [-3.,1.] {m.rect(x+a,y-7.,2.,2.,paper);}
            face!([-4.,-3.],[4.,-3.],[7.,8.],[-7.,8.]);cut(m,-5.,1.,5.,1.);
        }
        "sugar"=>{
            face!([-8.,-4.],[0.,-8.],[8.,-4.],[8.,4.],[0.,8.],[-8.,4.]);
            cut(m,-8.,-4.,0.,0.);cut(m,0.,0.,8.,-4.);cut(m,0.,0.,0.,8.);
        }
        "preserved_food"=>{
            m.rect(x-6.,y-5.,12.,10.,ink);
            for b in [-7.,7.] {line(m,-7.,b,7.,b);}
            cut(m,-5.,3.,5.,-3.);
        }
        "vegetable_oil"=>{
            face!([-7.,-2.],[-3.,-8.],[1.,-2.],[1.,4.],[-3.,8.],[-7.,4.]);
            face!([3.,0.],[4.,-5.],[9.,-8.],[8.,-2.]);line(m,2.,6.,6.,-4.);
        }
        "soap"=>{
            face!([-8.,2.],[-5.,-1.],[6.,-1.],[9.,2.],[7.,7.],[-6.,7.]);
            cut(m,-7.,4.,8.,4.);round(m,-4.,-6.,3.);round(m,3.,-5.,2.);
        }
        "railway_equipment"=>{
            for s in [-1.,1.] {line(m,3.*s,-9.,7.*s,9.);}
            for b in [-6.,-2.,2.,6.] {line(m,-7.-b*0.25,b,7.+b*0.25,b);}
        }
        "small_arms"=>{
            face!([-9.,5.],[-2.,-1.],[0.,1.],[-6.,9.]);
            line(m,-2.,1.,8.,-8.);line(m,-2.,-1.,4.,-6.);line(m,0.,1.,3.,4.);
        }
        "coke"=>{
            face!([-9.,3.],[-7.,-5.],[-2.,-8.],[6.,-6.],[9.,1.],[5.,7.],[-5.,7.]);
            for (a,b) in [(-5.,-4.),(1.,-5.),(-2.,0.),(4.,0.),(-6.,3.),(1.,4.)] {
                m.rect(x+a,y+b,2.5,2.5,paper);
            }
        }
        "phosphate_guano"=>{
            face!([-9.,7.],[-4.,0.],[2.,-1.],[9.,7.]);
            for (a,b) in [(-7.,-4.),(-1.,-7.),(5.,-5.)] {round(m,a,b,2.);}
            cut(m,-5.,5.,-2.,2.);
        }
        "sulfur"=>{
            face!([-8.,5.],[-5.,-5.],[0.,-9.],[5.,-5.],[8.,5.],[0.,8.]);
            cut(m,-5.,-5.,0.,5.);cut(m,5.,-5.,0.,5.);cut(m,-7.,1.,7.,1.);
        }
        "bread"=>{
            m.shape(&[[x-8.,y+4.],[x-8.,y-1.],[x-5.,y-5.],[x+5.,y-5.],[x+8.,y-1.],[x+8.,y+4.]],ink);
            for dx in [-4.,0.,4.] { m.line([x+dx-1.,y-5.],[x+dx+1.,y-1.],1.4,paper); }
            line(m,-7.,6.,7.,6.);
        }
        "butter"=>{
            face!([-7.,-2.],[-3.,-6.],[7.,-6.],[7.,1.],[3.,4.],[-7.,4.]);
            cut(m,-7.,-2.,3.,-2.);cut(m,3.,-2.,7.,-6.);cut(m,3.,-2.,3.,4.);
            line(m,-8.,6.,8.,6.);
        }
        "candles_matches"=>{
            m.rect(x-5.,y-1.,6.,8.,ink);
            face!([-2.,-9.],[1.,-5.],[-2.,-2.],[-4.,-4.]);
            line(m,3.,7.,6.,-2.);m.rect(x+5.,y-4.,3.,4.,ink);
            line(m,-7.,7.,2.,7.);
        }
        "cement"|"flour"=>{
            line(m,-4.,-7.,4.,-7.);
            face!([-4.,-5.],[4.,-5.],[7.,5.],[5.,7.],[-5.,7.],[-7.,5.]);
            if id=="cement" {
                cut(m,-5.,-1.,5.,-1.);cut(m,-6.,3.,6.,3.);cut(m,0.,-1.,0.,3.);
            } else {cut(m,0.,-3.,0.,5.);cut(m,-3.,0.,0.,3.);cut(m,3.,-2.,0.,1.);}
        }
        "clothing"|"fine_clothing"=>{
            m.rect(x-5.,y-6.,10.,13.,ink);
            for s in [-1.,1.] {
                face!([4.*s,-6.],[9.*s,-2.],[7.*s,1.],[4.*s,0.]);
                cut(m,3.*s,-6.,0.,-3.);
            }
            if id=="fine_clothing" {cut(m,0.,-3.,0.,7.);cut(m,-4.,0.,0.,3.);cut(m,4.,0.,0.,3.);}
        }
        "cigars"=>{
            face!([-8.,3.],[4.,-7.],[7.,-7.],[9.,-4.],[8.,-2.],[-4.,8.]);
            cut(m,0.,-4.,4.,2.);cut(m,3.,-6.,7.,0.);
            cut(m,-6.,2.,-2.,7.);
        }
        "coffee"=>{
            face!([-7.,1.],[-3.,-5.],[2.,-8.],[6.,-6.],[7.,-1.],[3.,5.],[-2.,8.],[-6.,6.]);
            cut(m,-5.,7.,0.,2.);cut(m,0.,2.,0.,-2.);cut(m,0.,-2.,5.,-7.);
        }
        "cocoa"=>{
            face!([0.,-7.],[5.,-4.],[6.,1.],[3.,6.],[0.,9.],[-3.,6.],[-6.,1.],[-5.,-4.]);
            line(m,0.,-6.,3.,-9.);
            for s in [-1.,1.] {cut(m,s,-6.,s*3.,0.);cut(m,s*3.,0.,s,7.);}
        }
        "tobacco"|"tea"=>{
            face!([-6.,5.],[-5.,-2.],[0.,-6.],[7.,-8.],[6.,-1.],[2.,4.]);
            line(m,-8.,8.,-4.,4.);cut(m,-5.,5.,5.,-6.);
            if id=="tobacco" {cut(m,-1.,1.,-2.,-4.);cut(m,1.,-2.,6.,-2.);}
            else {line(m,-7.,-7.,-5.,-4.);line(m,-7.,-7.,-3.,-6.);}
        }
        "livestock"=>{
            face!([-5.,-5.],[5.,-5.],[3.,7.],[-3.,7.]);
            for s in [-1.,1.] {
                face!([3.*s,-4.],[9.*s,-9.],[8.*s,-4.],[4.*s,-2.]);
                face!([4.*s,-2.],[9.*s,-2.],[7.*s,1.],[4.*s,0.]);
                m.rect(x+2.*s-1.,y-1.,2.,2.,paper);
            }
            cut(m,-4.,3.,4.,3.);
        }
        "maize"=>{
            face!([-4.,2.],[-4.,-5.],[-2.,-9.],[2.,-9.],[4.,-5.],[4.,2.],[0.,6.]);
            cut(m,0.,-9.,0.,4.);
            for b in [-5.,-1.] {cut(m,-4.,b,4.,b);}
            for s in [-1.,1.] {face!([8.*s,-1.],[6.*s,5.],[0.,9.],[0.,6.]);}
        }
        "oilseeds"=>{
            face!([0.,-9.],[4.,-3.],[2.,0.],[-2.,0.],[-4.,-3.]);
            for s in [-1.,1.] {
                face!([s,1.],[6.*s,2.],[9.*s,6.],[6.*s,8.],[2.*s,6.]);
            }
        }
        "fish"=>{
            face!([-9.,0.],[-5.,-4.],[0.,-5.],[6.,0.],[0.,5.],[-5.,4.]);
            face!([4.,0.],[9.,-5.],[9.,5.]);
            m.rect(x-6.,y-1.,2.,2.,paper);
            cut(m,-2.,-4.,-1.,0.);cut(m,-1.,0.,-2.,4.);
        }
        "meat"=>{
            line(m,0.,0.,7.,7.);
            m.rect(x+4.,y+6.,4.,3.,ink);m.rect(x+6.,y+4.,3.,4.,ink);
            face!([-9.,-3.],[-5.,-8.],[1.,-8.],[5.,-4.],[4.,3.],[-3.,5.],[-8.,2.]);
            cut(m,-6.,2.,-5.,-3.);cut(m,-5.,-3.,0.,-6.);
        }
        "fine_wine_spirits"=>{
            m.rect(x-7.,y-9.,3.,6.,ink);
            face!([-7.,-4.],[-4.,-4.],[-2.,-1.],[-2.,8.],[-9.,8.],[-9.,-1.]);
            m.rect(x-8.,y+1.,5.,4.,paper);
            face!([1.,-5.],[9.,-5.],[8.,0.],[5.,3.],[2.,0.]);
            cut(m,2.,-3.,8.,-3.);line(m,5.,2.,5.,7.);line(m,2.,7.,8.,7.);
        }
        "cotton_cloth"=>{
            // A bolt with a loose corner and a hollow core.
            face!([-8.,-5.],[-5.,-8.],[8.,-8.],[8.,-2.],[5.,1.],[-8.,1.]);
            cut(m,-3.,-8.,-3.,1.);m.rect(x-7.,y-5.,2.,3.,paper);
            face!([-5.,2.],[6.,2.],[3.,8.],[-9.,8.]);
            cut(m,3.,2.,0.,8.);
        }
        "glass"=>{
            m.rect(x-5.,y-8.,13.,13.,ink);
            cut(m,-3.,-2.,1.,-6.);cut(m,-2.,2.,5.,-5.);
            line(m,-8.,-4.,-8.,8.);line(m,-8.,8.,4.,8.);
        }
        "hides"=>{
            face!([-4.,-6.],[4.,-6.],[5.,6.],[-5.,6.]);
            for s in [-1.,1.] {
                face!([2.*s,-5.],[6.*s,-9.],[9.*s,-6.],[4.*s,-1.]);
                face!([4.*s,1.],[9.*s,6.],[6.*s,9.],[2.*s,5.]);
            }
            cut(m,0.,-4.,0.,4.);
        }
        "leather_goods"=>{
            face!([-8.,-8.],[0.,-8.],[0.,3.],[-8.,3.]);
            face!([-8.,-2.],[0.,-2.],[8.,1.],[9.,4.],[-8.,4.]);
            cut(m,-5.,-4.,0.,-4.);cut(m,-5.,-1.,0.,-1.);
            line(m,-8.,7.,9.,7.);
        }
        "industrial_chemicals"=>{
            line(m,-4.,-8.,4.,-8.);
            m.rect(x-3.,y-7.,6.,6.,ink);
            face!([-3.,-2.],[3.,-2.],[9.,6.],[8.,8.],[-8.,8.],[-9.,6.]);
            cut(m,0.,-7.,0.,-1.);cut(m,-6.,2.,6.,2.);
            m.rect(x+1.,y+4.,2.,2.,paper);
        }
        "jute"=>{
            for s in [-1.,1.] {
                face!([-3.,s],[3.,s],[7.,8.*s],[-7.,8.*s]);
                cut(m,-s,2.*s,-3.*s,8.*s);
            }
            line(m,-5.,0.,5.,0.);
        }
        "natural_rubber"=>{
            // Latex runs down a sloping tap into a collection cup.
            m.rect(x-8.,y-9.,7.,17.,ink);
            cut(m,-8.,-7.,-1.,-3.);cut(m,-8.,-3.,-1.,1.);
            line(m,-2.,-3.,4.,-1.);
            face!([4.,0.],[6.,3.],[2.,3.]);
            face!([0.,4.],[9.,4.],[7.,8.],[2.,8.]);
        }
        "nitrates"=>{
            face!([-3.,-5.],[0.,-9.],[3.,-5.],[2.,7.],[-2.,7.]);
            for s in [-1.,1.] {
                face!([4.*s,0.],[8.*s,-4.],[9.*s,1.],[4.*s,7.]);
            }
            cut(m,-3.,-5.,3.,-5.);
        }
        "limestone"=>{
            face!([-9.,1.],[-4.,-6.],[6.,-6.],[9.,1.],[7.,6.],[-8.,6.]);
            cut(m,-7.,-2.,8.,-2.);cut(m,-9.,3.,9.,1.);
        }
        "paper"=>{
            face!([-6.,-9.],[1.,-9.],[7.,-3.],[7.,9.],[-6.,9.]);
            cut(m,1.,-9.,1.,-3.);cut(m,1.,-3.,7.,-3.);
            for b in [1.,5.] {cut(m,-4.,b,4.,b);}
        }
        "paper_pulp"=>{
            face!([-8.,-4.],[-4.,-8.],[1.,-7.],[6.,-3.],[8.,0.],[-8.,0.]);
            face!([-9.,1.],[9.,1.],[6.,8.],[-6.,8.]);
            cut(m,-7.,4.,7.,4.);line(m,2.,-2.,8.,-9.);
        }
        "timber"=>{
            face!([-8.,0.],[2.,-7.],[6.,-7.],[8.,-3.],[8.,1.],[-2.,8.],[-6.,8.],[-8.,5.]);
            cut(m,-8.,0.,-3.,0.);cut(m,-3.,0.,-1.,4.);cut(m,-1.,4.,-2.,8.);
            cut(m,-4.,0.,5.,-6.);m.rect(x-6.,y+3.,2.,2.,paper);
        }
        "lumber"=>{
            for dy in [-6.,-1.,4.] {m.rect(x-8.,y+dy,16.,3.,ink);cut(m,4.,dy,4.,dy+3.);}
        }
        "crude_petroleum"=>{
            face!([0.,-9.],[6.,1.],[5.,5.],[2.,8.],[-2.,8.],[-5.,5.],[-6.,1.]);
            cut(m,-3.,1.,-2.,4.);cut(m,-2.,4.,1.,5.);
        }
        "kerosene"=>{
            m.rect(x-6.,y-3.,12.,11.,ink);m.rect(x-5.,y-7.,4.,4.,ink);
            line(m,1.,-3.,1.,-7.);line(m,1.,-7.,5.,-7.);line(m,5.,-7.,5.,-3.);
            cut(m,-4.,-1.,4.,6.);cut(m,4.,-1.,-4.,6.);
        }
        "steel"=>{
            for b in [-8.,5.] {m.rect(x-7.,y+b,14.,3.,ink);}
            m.rect(x-2.,y-5.,4.,10.,ink);
        }
        "pig_iron"|"copper"=>{
            for (a,b) in [(-4.,2.),(4.,2.),(0.,-5.)] {
                face!([a-2.,b],[a+2.,b],[a+3.5,b+5.],[a-3.5,b+5.]);
            }
        }
        "iron_ore"|"copper_ore"=>{
            face!([-8.,5.],[-6.,-2.],[0.,-8.],[6.,-5.],[8.,4.],[3.,7.],[-4.,7.]);
            cut(m,-6.,-2.,1.,0.);cut(m,1.,0.,5.,-6.);cut(m,1.,0.,3.,7.);
            if id=="copper_ore" {cut(m,-5.,3.,-1.,4.);}
        }
        "ammunition"=>{
            for dx in [-5.,0.,5.] {
                m.rect(x+dx-1.5,y-3.,3.,8.,ink);
                m.shape(&[[x+dx-1.5,y-4.],[x+dx,y-8.],[x+dx+1.5,y-4.]],ink);
            }
            line(m,-7.,7.,7.,7.);
        }
        "jewelry_watches"=>{
            for sign in [-1.,1.] {
                line(m,0.,7.,sign*7.,-2.);line(m,sign*7.,-2.,sign*4.,-6.);
                line(m,sign*4.,-6.,0.,-6.);line(m,0.,7.,sign*2.,-2.);
            }
            line(m,-7.,-2.,7.,-2.);
        }
        _=>match cat {
        "military_good"=>{
            face!([-7.,-7.],[7.,-7.],[6.,2.],[0.,8.],[-6.,2.]);
            cut(m,0.,-6.,0.,6.);cut(m,-6.,-2.,6.,-2.);
        }
        "luxury"=>{
            line(m,-6.,6.,6.,6.);
            face!([-8.,-5.],[-3.,-1.],[0.,3.],[-6.,3.]);
            face!([8.,-5.],[3.,-1.],[0.,3.],[6.,3.]);
            face!([0.,-8.],[3.,-2.],[0.,3.],[-3.,-2.]);
        }
        "agricultural_food"|"agricultural_raw"|"colonial_consumable"|"order"=>{
            line(m,0.,8.,0.,-8.);
            for dy in [-5.,-1.,3.] {
                for dx in [-5.,5.] {line(m,0.,dy+2.,dx,dy-1.);}
            }
        }
        "processed_food"|"household_consumable"=>{
            line(m,-6.,-5.,6.,-5.);line(m,-5.,-3.,-4.,6.);
            line(m,5.,-3.,4.,6.);line(m,-4.,6.,4.,6.);line(m,-4.,0.,4.,0.);
        }
        "mineral_raw"|"energy_raw"=>{
            m.shape(&[[x-8.,y+4.],[x-3.,y-6.],[x+3.,y-7.],[x+8.,y+1.],[x+5.,y+6.],[x-4.,y+6.]],ink);
            m.line([x-6.,y+1.],[x+4.,y-2.],1.5,paper);
            m.line([x+4.,y-2.],[x+2.,y+6.],1.5,paper);
        }
        "capital_good"|"local_service"=>{
            for i in 0..8 {
                let (s,c)=(std::f32::consts::FRAC_PI_4*i as f32).sin_cos();
                line(m,c*4.,s*4.,c*8.,s*8.);
            }
            m.rect(x-3.,y-3.,6.,6.,ink);m.rect(x-1.,y-1.,2.,2.,paper);
        }
        _=>{
            for dy in [-6.,-2.,2.,6.] {line(m,-7.,dy,7.,dy);}
            line(m,-6.,-6.,-6.,6.);line(m,6.,-6.,6.,6.);
        }
        },
    }
}

impl Market {
    pub(crate) fn quote_last_start(&self,visible:usize)->usize {
        self.book.len().saturating_sub(1)/visible*visible
    }

    pub(crate) fn quote_first(&self,hud:&crate::formal_ui::Hud,visible:usize)->usize {
        let last=self.quote_last_start(visible);
        // A page turn after a wheel scroll may start between page boundaries.
        // Keep that exact offset so the reverse turn returns to the same row.
        let Some(origin)=hud.quote_origin.as_ref() else {
            return if hud.market_offset<self.book.len() {hud.market_offset} else {last};
        };
        if origin.scope!=self.scope || origin.polity!=self.polity || origin.market!=self.market_id
            || origin.region!=self.region || origin.good!=self.good {return 0;}
        let Some(index)=self.book.iter().position(|row|row.id==origin.good) else {return 0;};
        // Preserve a scrolled window when possible. Reflow after a resize
        // or a changed offer list only if the selected good would be hidden.
        let first=origin.first;
        if (first..first+visible).contains(&index) {first} else {index/visible*visible}
    }
}

impl Display<'_> {
    pub(super) fn empty_market(&self,m:&mut Mesh,t:&mut Mesh,hits:&mut Vec<Hit>,[x,y,w,h]:[f32;4],title:&str,
                             body:&str,verb:&'static str,button:&str) {
        let p=palette();
        m.rect(x,y,w,h.min(110.),p.shade);
        m.rect(x,y,3.,h.min(110.),p.edge);
        self.ledger_text(t,title,[x+15.,y+9.,w-30.],p.gold,false);
        self.ledger_text(t,body,[x+15.,y+36.,w-30.],p.ivory,false);
        self.market_tab(m,t,hits,[x+15.,y+67.,(w*0.42).min(180.),29.],button,command(verb,0),false);
    }

    pub(super) fn book_panel(&self,m:&mut Mesh,t:&mut Mesh,hits:&mut Vec<Hit>,v:&Market,[x,y,w,h]:[f32;4]) {
        let skin=self.skin;
        let p=palette();
        let en=skin.english();
        let catalog=v.content=="goods";
        let list=if catalog {&v.catalog} else {&v.book};
        let (offset,footer,pitch)=book_layout(h,catalog);
        let header=if catalog && list.is_empty() {y+32.} else {y+offset-27.};
        if catalog {
            let span=(w+5.)/GOODS_GROUPS.len() as f32;
            for (i,(key,label)) in GOODS_GROUPS.into_iter().enumerate() {
                let label=if en {["All","Staples","Industrial inputs","Other goods"][i]} else {label};
                self.market_tab(m,t,hits,[x+i as f32*span,header-32.,span-5.,26.],label,command("goods_group",i),v.goods_group==key);
            }
        }
        let money=currency(&v.polity);
        let price=if catalog && en && w<600. {format!("Unit price {}",money.symbol)}
            else {format!("{} · {}",skin.choose("报价","Unit price"),if en {money.symbol} else {money.name})};
        let cols=if en {[0.,0.298,0.439,0.636,0.758,1.]} else {[0.,0.285,0.435,0.613,0.754,1.]};
        let usable=w-18.;
        let column=|i:usize| {
            let pad=if en {4.} else {5.};
            (x+usable*cols[i]+pad,usable*(cols[i+1]-cols[i])-2.*pad)
        };
        let category_scale=if en {((column(1).1-1.)/skin.width("Household",0).max(1.)).min(0.93)} else {1.};
        m.rect(x,header,w,25.,p.shade);
        for (i,label) in [skin.choose("商品","Commodity"),skin.choose("类别","Category"),price.as_str(),
                            skin.choose("较前次","Change"),skin.choose("报价点库存","Site stock")].into_iter().enumerate() {
            let (left,width)=column(i);
            self.ledger_text(t,label,[left,header+2.,width],p.muted,i>=2);
        }
        let start=header+27.;
        let visible=book_page_size(h,catalog);
        let quotes=v.content=="quotes";
        let last=if quotes {list.len().saturating_sub(1)} else {list.len().saturating_sub(visible)};
        let first=if quotes {v.quote_first(self.hud,visible)} else {self.hud.market_offset.min(last)};
        let end=(first+visible).min(list.len());
        if list.is_empty() {
            self.empty_market(m,t,hits,[x,start+7.,w,y+h-start-7.],
                if catalog {skin.choose("该分类暂无商品","No products in this group")} else {skin.choose("所选国暂无可见卖方报价","No visible offers for this country")},
                if catalog {skin.choose("请选择其他分类或查看报价簿。","Select another group or view the quote book.")}
                else {skin.choose("报价须已送达，商品须可采购且有库存。空表无法判断当地库存。","Only received, purchasable offers in stock appear. Local stock may be unknown.")},
                if catalog {"quotes"} else {"goods"},if catalog {skin.choose("查看报价簿","View quotes")} else {skin.choose("查看商品目录","Catalogue")});
            return;
        }
        for (i,row) in list.iter().enumerate().take(end).skip(first) {
            let top=start+(i-first) as f32*pitch;
            let area=[x,top,w-9.,pitch-1.];
            let hover=crate::lobby::contains(area,self.cursor);
            let active=v.good==row.id;
            let fill=if hover {p.accent} else if active {p.raised} else if i%2==0 {alpha(p.raised,85)} else {alpha(p.face,100)};
            m.rect(x,top,w-9.,pitch-1.,fill);
            if hover||active {m.rect(x,top,3.,pitch-1.,p.gold);}
            let center=top+(pitch-1.)*0.5;
            seal(m,x+17.,center,&row.id,&row.category);
            let name=names::entity_or("commodities",&row.id,&row.label,en);
            let delta=change(row.change_bp);
            let color=match row.change_bp {Some(n) if n>0=>p.success, Some(n) if n<0=>p.danger,_=>p.muted};
            let unit=book_unit(&row.unit,en);
            let quantity=if en && !row.unit.is_empty() {
                row.quantity.strip_suffix(row.unit.as_str()).map(|prefix|{
                    if unit.starts_with(|c:char|c.is_ascii_digit()) {format!("{prefix}({unit})")}
                    else {format!("{prefix}{unit}")}
                })
            } else {None};
            let quote=if en && row.price=="按企业订单" {"Firm order".to_owned()}
                else if unit.is_empty() || row.price=="—" {row.price.clone()}
                else {format!("{}/{unit}",row.price)};
            for (k,(value,ink)) in [(name.as_str(),p.ivory),(category(&row.category,en),p.muted),(quote.as_str(),p.gold),
                                     (delta.as_str(),color),(quantity.as_deref().unwrap_or(&row.quantity),p.ivory)].into_iter().enumerate() {
                let (left,width)=column(k);
                let inset=if k==0 {29.} else {0.};
                let (left,width)=(left+inset,width-inset);
                if en && k==1 {
                    let scale=category_scale.min((width-1.)/skin.width(value,0).max(1.));
                    skin.text_scaled(t,value,0,[left,center-10.+(1.-scale)*9.,width],ink,scale,false);
                    continue;
                }
                if en && k==0 && skin.width(value,0)*0.81>width-1. {
                    let split=value.match_indices(' ').map(|(at,_)|{
                        let (a,b)=(&value[..at],&value[at+1..]);
                        (a,b,skin.width(a,0).max(skin.width(b,0)))
                    }).min_by(|a,b|a.2.total_cmp(&b.2));
                    if let Some((a,b,longest))=split {
                        let step=(pitch-2.)*0.5;
                        let scale=(step/19.).min((width-1.)/longest.max(1.));
                        for (line,offset) in [(a,-step*0.5),(b,step*0.5)] {
                            skin.text_scaled(t,line,0,[left,center+offset-10.*scale,width],ink,scale,false);
                        }
                        continue;
                    }
                }
                self.ledger_text(t,value,[left,center-10.,width],ink,k>=2);
            }
            hits.push(Hit {area,action:Action::Hud(Command::Market(if catalog {"catalog_good"} else {"good"},i))});
        }
        if let Some((track,thumb))=crate::formal_ui::drawer_scrollbar([x,start,w,visible as f32*pitch],end-first,list.len(),first) {
            m.rect(track[0],track[1],track[2],track[3],p.shade);
            m.rect(thumb[0]+3.,thumb[1],thumb[2]-6.,thumb[3],p.gold);
        }
        let footer=y+footer;
        rule(m,x,footer-4.,w);
        let range=format!("{} – {end} / {}",first+1,list.len());
        self.ledger_text(t,&range,[x,footer+4.,w*0.23],p.ivory,false);
        let note=if catalog {skin.choose("含无报价商品 · 点行查详情","Includes unquoted items")}
            else if v.scope=="international" {skin.choose("仅列所选国可购报价 · 可切换国家","Selected country only · Change country above")}
            else {skin.choose("已送达 · 有库存 · 点行查行情","Received · in stock · select a row")};
        self.ledger_text(t,note,[x+w*0.23,footer+4.,w*0.52],p.muted,false);
        for (i,(label,offset,enabled)) in [("<",first.saturating_sub(visible),first>0),(">",end.min(last),end<list.len())].into_iter().enumerate() {
            self.market_tab(m,t,hits,[x+w-84.+44.*i as f32,footer,40.,27.],label,
                enabled.then(||command("book_page",offset)).flatten(),false);
        }
    }
}

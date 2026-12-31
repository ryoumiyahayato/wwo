//! The ditch blade and fertilizer spreader work consecutively on the same
//! public plot. A field-bound tractor can do neither job for another site.
use super::{*,trials::{lowland,fertility}};

pub(super) const RUN_GOODS:&[&str] = &["cement","machinery","kerosene","phosphate_guano","nitrates"];
pub(super) const INSTALL_GOODS:&[&str] = &["steel","cement","machinery","kerosene","phosphate_guano","nitrates"];

fn bill(action:&str,soil:f64,blocks:i64) -> Vec<(&'static str,i64)> {
    // The tractor itself uses the row-crop equipment bill. Fittings, the
    // three-block pass and the interchange time are simulation assumptions.
    let (equipment,steel) = match action {
        "tractor" => (3500,55),
        "hitch" => (35,5),
        _ => (0,0),
    };
    let (phosphate,nitrate) = if soil >= 0.7 {(16,20)} else {(18,23)};
    let mut lots = vec![("cement",100), ("machinery",equipment+14), ("kerosene",33*blocks),
        ("phosphate_guano",blocks*phosphate), ("nitrates",blocks*nitrate)];
    if steel != 0 {lots.push(("steel",steel));}
    lots
}

impl InitialWorld {
    pub(super) fn tractor_plot(&self,d:AdminId,day:i64) -> bool {
        lowland(d) && fertility(d).is_some_and(|soil|soil >= 0.4)
            && self.district_crop_day(d,day-1).is_some_and(|crop|
                crop.phase == CropPhase::Growing && crop.shock != Shock::Flood)
    }

    pub(super) fn tractor_methods(&self,owner:&str,day:i64) -> bool {
        ["irrigation_drainage","soil_nutrient_analysis","row_crop_tractors"].iter()
            .all(|k| self.technology_known_by(owner,k,day))
    }

    pub(super) fn tractor_study_site(&self,center:&str,d:AdminId,owner:&str,f:&Field,now:i64) -> bool {
        if f.projects.ditch == 0 || f.projects.hitch > 0 || !self.tractor_plot(d,now+1)
            || !self.technology_known_by(owner,"soil_nutrient_analysis",now)
            || !self.technology_known_by(owner,"irrigation_drainage",now) {return false;}
        let node = &self.macro_economy.local[center];
        let action = if f.projects.tractor > 0 {"hitch"} else {"tractor"};
        bill(action,fertility(d).unwrap(),1).into_iter().all(|(good,n)|
            self.macro_economy.construction_input_quote(&node.unit,center,good,n).is_ok_and(|cost| cost > 0))
            && self.field_driver(center,d,now+1).is_some()
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn operate_tractor(&mut self, center:&str, d:AdminId, day:i64, minute:i64,
        rate:i64, hectares:u32, field:&mut Field, input:&mut LocalInputs, room:&mut i64, owner:&str) -> io::Result<bool> {
        let Some(pool) = self.field_driver(center,d,day) else {return Ok(false)};
        if input.resources.combine_drivers.contains(&pool) {return Ok(false);}
        let Some(soil) = fertility(d) else {return Ok(false)};
        let mut p = field.projects;
        let known = self.technology_known_by(owner,"universal_tractor_hitch",day-1);
        let action = if p.tractor == 0 {"tractor"} else if p.hitch == 0 && known {"hitch"}
            else if p.hitch == 0 || known {"passes"} else {return Ok(false)};
        let payer = format!("account:treasury:{owner}");
        // Blade 3h, change 2h (1h with coupling), spread 1h per block.
        // Installation also pays a fitter. The operator stays within 8h.
        let change = if action == "hitch" || p.hitch > 0 {1} else {2};
        let fitting = match action {"tractor"=>16,"hitch"=>4,_=>0};
        for n in (1..=hectares.min(3)).rev() {
            let q = i64::from(n);
            let cost = self.purchase_field_lot(center,d,minute,day,action,&payer,*room,rate,
                fitting+3+change+q,&bill(action,soil,q),input)?;
            if cost <= 0 {continue;}
            *room -= cost;
            input.resources.combine_drivers.insert(pool);
            if action == "tractor" {p.tractor = day;}
            if action == "hitch" {p.hitch = day;}
            p.tractor_shift = day;
            p.maintained = day;
            p.analysis = day;
            field.projects = p;
            field.soil.add(day,n*160,112,hectares*200);
            return Ok(true);
        }
        Ok(false)
    }
}

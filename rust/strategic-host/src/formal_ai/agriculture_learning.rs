//! Learning stays with the paying organization. A former operator's invoice
//! identifies a comparison on one plot. It never counts as a local review.
use super::{*,trials::key};
use crate::formal_macro::ag_modernization::{FieldContact,FieldSample,FieldProjects};

pub(super) fn exhibit(id:&str) -> Option<&'static str> {
    match id {
        "combine_harvesters" => Some("combine"),
        "mechanical_grain_drying" => Some("drying"),
        "universal_tractor_hitch" => Some("hitch"),
        _ => None,
    }
}

pub(super) fn drive_action(p:FieldProjects,day:i64) -> &'static str {
    if p.tractor == day {"tractor"} else if p.hitch == day {"hitch"} else {"passes"}
}

impl InitialWorld {
    pub(super) fn field_contact(&self, owner:&str, id:&str, center:&str,d:AdminId,
        field:&Field,day:i64) -> Option<FieldContact> {
        let p = field.projects;
        let (at,kg) = match exhibit(id)? {
            "combine" => (p.combine,p.combined_kg),
            "drying" => (p.drying,p.dried_kg),
            _ => (p.hitch,0),
        };
        let source = FieldContact {day:at,kg};
        self.valid_field_contact(owner,id,center,d,field,day,source).then_some(source)
    }

    pub(super) fn valid_field_contact(&self, owner:&str, id:&str, center:&str,d:AdminId,
        field:&Field,first:i64,source:FieldContact) -> bool {
        let Some(action) = exhibit(id) else {return false};
        let at = source.day;
        if at <= 0 || at >= first || first-at < REVIEW_DAYS {return false;}
        let Some(old) = self.ledger.payment_party(&format!("{}:pay",key(d,at,action)),true) else {return false};
        if old == owner || !self.technology_known_by(old,id,at-1) {return false;}
        let p = field.projects;
        let Some(crop) = self.district_crop_day(d,at-1) else {return false};
        let goods:&[&str] = if action == "hitch" {
            if at != p.hitch || source.kg != 0 || !self.tractor_plot(d,at)
                || !self.tractor_methods(old,at-1) {return false;}
            tractor::INSTALL_GOODS
        } else {
            let Some(g) = self.macro_economy.commodity_index(CEREALS[usize::from(field.crop)]) else {return false};
            if !(1..=1000).contains(&source.kg) || first-at > 420
                || self.district_resources.districts.get(&d).is_none_or(|slot|slot.surveyed_ceiling_kg(g,crop)<source.kg)
                || crop.phase != CropPhase::Harvest || crop.output_bp == 0 {return false;}
            if action == "combine" {
                if !self.combine_terrain(d,field.crop) || crop.shock == Shock::Flood
                    || p.combine < at || p.combine == at && p.combined_kg != source.kg {return false;}
                &["kerosene","machinery"]
            } else {
                if !self.wet_harvest(d,at) || p.drying < at || p.drying == at && p.dried_kg != source.kg {return false;}
                &["coal","machinery"]
            }
        };
        self.field_bill(center,d,at,action,&format!("account:treasury:{old}"),goods)
    }

    pub(super) fn machine_sample(&self, owner:&str, id:&str, center:&str,d:AdminId,
        field:&Field,n:&FieldSample,contact:Option<FieldContact>) -> bool {
        let p = field.projects;
        let day = n.day;
        let payer = format!("account:treasury:{owner}");
        match id {
            "mechanical_grain_drying" => {
                // Under ordinary harvest conditions only a recent wet lot on
                // this same plot allows comparing fresh retention with drying.
                return n.drive == 0 && n.retained_kg > 0 && n.retained_kg <= n.harvested_kg
                    && (self.wet_harvest(d,day) || contact.is_some_and(|source| day-source.day < 112
                        && self.district_crop_day(d,day-1).is_some_and(|c|c.phase==CropPhase::Harvest && c.output_bp>0)));
            }
            "combine_harvesters" => {
                if n.harvested_kg == 0 || !self.combine_terrain(d,field.crop)
                    || self.district_crop_day(d,day-1).is_none_or(|c|c.phase!=CropPhase::Harvest
                        || c.output_bp==0 || c.shock==Shock::Flood) {return false;}
                if contact.is_some() {return n.drive == 0;}
                // Independent comparison needs a paid machine crew from this
                // growing season. Do not reuse a single drive for five harvests.
                if n.drive <= 0 || n.drive >= day || !(REVIEW_DAYS..=182).contains(&(day-n.drive)) {return false;}
            }
            "universal_tractor_hitch" => {
                if !self.tractor_plot(d,day) || !self.tractor_methods(owner,day-1) {return false;}
                if contact.is_some() {
                    // The inherited attachment is not operated without the
                    // know-how. Pay both ordinary crews on the same day.
                    return n.drive == 0 && self.field_bill(center,d,day,"clear",&payer,&["cement","machinery"])
                        && self.field_bill(center,d,day,"analysis",&payer,&["phosphate_guano","nitrates"]);
                }
                if n.drive != day || p.hitch > 0 && p.hitch <= day {return false;}
            }
            _ => return false,
        }
        let at = n.drive;
        if p.tractor <= 0 || at < p.tractor || at > p.tractor_shift || !self.tractor_plot(d,at)
            || !self.tractor_methods(owner,at-1) || p.hitch > 0 && p.hitch <= at
                && !self.technology_known_by(owner,"universal_tractor_hitch",at-1) {return false;}
        let action = drive_action(p,at);
        let goods = if action == "passes" {tractor::RUN_GOODS} else {tractor::INSTALL_GOODS};
        self.field_bill(center,d,at,action,&payer,goods)
    }
}

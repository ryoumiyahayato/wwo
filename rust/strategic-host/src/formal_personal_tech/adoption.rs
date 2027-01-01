//! Read-only projection for the visible owner. Domain callers supply their
//! own receipts. Missing evidence produces no state on the player's page.
use super::*;

#[derive(Default)]
struct Status {
    pending:Option<(i64,String)>,
    installed:Option<(i64,String)>,
    used:Option<(i64,String)>,
}

pub(in crate::formal_bootstrap) struct Adoption<'a> {
    world:&'a InitialWorld,
    owner:&'a str,
    now:i64,
    visible:BTreeSet<&'a str>,
    entries:BTreeMap<String,Status>,
}

fn latest(slot:&mut Option<(i64,String)>,day:i64,text:String) {
    if slot.as_ref().is_none_or(|(last,_)|day>*last) {*slot=Some((day,text));}
}

impl Adoption<'_> {
    pub(in crate::formal_bootstrap) fn has(&self,id:&str)->bool {self.visible.contains(id)}

    fn row(&mut self,id:&str,day:i64)->Option<&mut Status> {
        if !self.has(id) || !(0..=self.now).contains(&day) || !self.world.technology_known_by(self.owner,id,day) {return None;}
        Some(self.entries.entry(id.into()).or_default())
    }
    pub(in crate::formal_bootstrap) fn signed(&mut self,id:&str,day:i64,site:impl Into<String>,detail:impl Into<String>) {
        if let Some(r)=self.row(id,day) {
            latest(&mut r.pending,day,format!("已签待实施 · 第{day}日 · {} · {}",site.into(),detail.into()));
        }
    }
    pub(in crate::formal_bootstrap) fn installed(&mut self,id:&str,day:i64,site:impl Into<String>,detail:impl Into<String>) {
        if let Some(r)=self.row(id,day) {
            latest(&mut r.installed,day,format!("已采用 · 第{day}日 · {} · {}",site.into(),detail.into()));
        }
    }
    pub(in crate::formal_bootstrap) fn used(&mut self,id:&str,day:i64,site:impl Into<String>,amount:i64,unit:&str) {
        if amount<=0 {return;}
        if let Some(r)=self.row(id,day) {
            latest(&mut r.used,day,format!("最近实际使用 · 第{day}日 · {} · {amount}{unit}",site.into()));
        }
    }
    fn field_lot(&mut self,id:&str,start:i64,site:&str,kg:u32) {
        if kg==0 {return;}
        if let Some(r)=self.row(id,start) {
            latest(&mut r.used,start,format!("最近实绩 · 第{start}日起的作业期 · {site} · 累计{kg}千克"));
        }
    }
    fn finish(self)->(BTreeMap<String,Vec<String>>,Option<[usize;4]>) {
        let mut totals=[self.visible.len(),0,0,0];
        let rows=self.entries.into_iter().map(|(id,status)|{
            totals[1]+=usize::from(status.pending.is_some());
            totals[2]+=usize::from(status.installed.is_some() || status.used.is_some());
            totals[3]+=usize::from(status.used.is_some());
            let rows=[status.pending,status.installed,status.used].into_iter().flatten().map(|(_,s)|s).collect();
            (id,rows)
        }).collect();
        (rows,Some(totals))
    }
}

impl InitialWorld {
    pub(super) fn adoption_rows(&self,owner:&str,known:&[(&str,&Technology)])
        ->(BTreeMap<String,Vec<String>>,Option<[usize;4]>) {
        if !self.may_direct_research(owner) {return (BTreeMap::new(),None);}
        if known.is_empty(){return (BTreeMap::new(),Some([0;4]));}
        let mut out=Adoption{world:self,owner,now:self.clock.current_day(),visible:known.iter().map(|&(id,_)|id).collect(),
            entries:BTreeMap::new()};
        if self.political_organization(owner).is_some() {
            self.plot_adoption(owner,&mut out);
            self.rail_adoption(owner,&mut out);
            self.road_adoption(owner,&mut out);
            self.prefab_adoption(owner,&mut out);
            self.rebuilding_adoption(owner,&mut out);
            self.clinic_adoption(owner,&mut out);
            self.seat_adoption(owner,&mut out);
            self.screen_adoption(owner,&mut out);
            self.army_adoption(owner,&mut out);
            self.flight_adoption(owner,&mut out);
            self.watch_adoption(owner,&mut out);
        } else if let Some(firm)=self.organization(owner).and_then(|o|o.firm.as_deref()) {
            self.shop_adoption(owner,firm,firm,&mut out);
            let credit=self.private_credit();
            for site in credit.operator_assets.get(owner).into_iter().flatten() {
                if site==owner {continue;}
                if let Some(plant)=credit.sites.get(site) {
                    self.shop_adoption(owner,firm,&plant.firm,&mut out);
                }
            }
            self.spare_adoption(owner,&mut out);
            self.grid_adoption(owner,&mut out);
            self.refining_adoption(owner,&mut out);
            self.freezing_adoption(owner,&mut out);
            self.train_adoption(owner,&mut out);
            self.diesel_adoption(owner,&mut out);
            self.intermodal_adoption(owner,&mut out);
            self.inquiry_adoption(owner,&mut out);
        }
        if out.has("alloy_steel") || out.has("supercharged_engines") {self.alloy_adoption(owner,&mut out);}
        self.truck_adoption(owner, &mut out);
        self.naval_adoption(owner, &mut out);
        self.welding_adoption(owner,&mut out);
        self.civic_adoption(owner, &mut out);
        self.computer_adoption(owner,&mut out);
        self.consumer_adoption(owner,&mut out);
        self.broadcast_adoption(owner,&mut out);
        self.disc_adoption(owner,&mut out);
        self.administrative_adoption(owner,&mut out);
        out.finish()
    }

    fn plot_adoption(&self,owner:&str,out:&mut Adoption<'_>) {
        let id="disease_resistant_crops";
        if let Some(l)=self.technology_v2.varieties.lots.get(owner).filter(|_|out.has(id)){
            if let Some(t)=&l.trial{
                for j in 0..3{
                    if !t.cover[j]{continue;}
                    let (i,start,end)=if j==2{(l.winner().unwrap_or(0),l.extended,l.extended_harvest)}
                        else{(j,l.sown,l.harvest)};
                    let Some(name)=self.administrative_opening.market_regions.get(&l.plots[i]) else{continue};
                    out.installed(id,start,&name.name,format!("{} · 第{}日种批，实付试播",l.farm,l.day));
                    if t.samples[j].saved>0{
                        out.used(id,end,&name.name,i64::from(t.samples[j].saved),"克局地病损减免");
                    }
                }
            }
        }
        let trial="regional_variety_trials";
        if let Some(lot)=self.technology_v2.varieties.lots.get(owner).filter(|l|out.has(trial) && l.sown>0
            && l.trial.as_ref().is_none_or(|t|!t.local_only)) {
            let plot=|i:usize|self.administrative_opening.market_regions.get(&lot.plots[i]).map(|r|r.name.as_str());
            if let (Some(a),Some(b))=(plot(0),plot(1)) {
                let pair=format!("{a}、{b}");
                out.installed(trial,lot.sown,&pair,format!("同批试播 · {} #{}",lot.farm,lot.day));
                if lot.harvest>0 {
                    out.used(trial,lot.harvest,format!("{a} {}克、{b} {}克",lot.grams[0],lot.grams[1]),2,"地实收");
                }
                if let Some(name)=lot.winner().and_then(plot).filter(|_|lot.extended>0) {
                    out.used(trial,lot.extended,name,lot.dose(),"克留种推广");
                    out.used(trial,lot.extended_harvest,name,i64::from(lot.extended_grams),"克推广实收");
                }
            }
        }
        if !["row_crop_tractors","universal_tractor_hitch","combine_harvesters","mechanical_grain_drying",
            "irrigation_drainage","crop_rotation","soil_nutrient_analysis"].iter().any(|id|out.has(id)) {return;}
        for node in self.macro_economy.local.values() {
            for (&d,f) in &node.farm_fields {
                let p=f.projects;
                if f.private_works || f.stage!=3 || p==Default::default() {continue;}
                let Some(region)=self.administrative_opening.market_regions.get(&d) else {continue;};
                let site=region.name.as_str();
                for (action,day) in p.bills().into_iter().filter(|&(_,d)|d>0) {
                    let key=format!("farm-field:{}:{day}:{action}",d.index());
                    let pay=format!("{key}:pay");
                    if self.ledger.payment_party(&pay,true)!=Some(owner)
                        || self.ledger.payment_minute(&pay)!=Some(day*MINUTES_PER_DAY)
                        || !self.ledger.has_payment_batch(&key) || self.ledger.disputed(&pay) {continue;}
                    match action {
                        "combine"=>out.field_lot("combine_harvesters",day,site,p.combined_kg),
                        "drying"=>out.field_lot("mechanical_grain_drying",day,site,p.dried_kg),
                        "ditch"=>out.installed("irrigation_drainage",day,site,"建成排水渠"),
                        "clear"=>out.used("irrigation_drainage",day,site,1,"次清渠"),
                        "analysis"=>out.used("soil_nutrient_analysis",day,site,1,"次测土配肥"),
                        "rest"=>out.used("crop_rotation",day,site,1,"片轮休田"),
                        "return"=>out.used("crop_rotation",day,site,1,"片复耕田"),
                        "tractor"|"hitch"|"passes"=>{
                            if action=="tractor" {out.installed("row_crop_tractors",day,site,"装配行耕拖拉机");}
                            if action=="hitch" {out.installed("universal_tractor_hitch",day,site,"装配通用挂接器");}
                            if p.hitch>0 && day>=p.hitch {out.used("universal_tractor_hitch",day,site,1,"次换具");}
                            out.used("row_crop_tractors",day,site,1,"班清渠及施肥");
                            out.used("irrigation_drainage",day,site,1,"次机械清渠");
                            out.used("soil_nutrient_analysis",day,site,1,"次测土配肥");
                        }
                        _=>{}
                    }
                }
            }
        }
    }

    // A training shift is evidence of learning only. Count adoption on
    // the shop's own signed conversion and subsequent paid production.
    fn shop_adoption(&self,owner:&str,payer:&str,firm:&str,out:&mut Adoption<'_>) {
        let Some(line)=self.enterprises.lines.get(firm) else {return;};
        let p=&line.plant;
        if self.industrial_shift_principal(p)!=Some((owner.into(),payer.into())) {return;}
        for contract in line.state.contracts() {
            let Ok(method)=catalog().method(&contract.target_id) else {continue;};
            let receipt=contract.receipt(&p.site());
            if self.ledger.payment_party(&receipt,true)!=Some(payer)
                || self.ledger.payment_minute(&receipt)!=Some(contract.started_minute)
                || self.ledger.disputed(&receipt) {continue;}
            let start=contract.started_minute/MINUTES_PER_DAY;
            for id in method.required_technologies().filter(|id|self.technology_known_by(owner,id,start)) {
                if contract.remaining_days>0 {
                    out.signed(id,start,&p.name,&method.name_zh);
                } else if method.id==line.state.current_id() {
                    out.installed(id,start+i64::from(method.retrofit_days),&p.name,&method.name_zh);
                }
            }
        }
        let Some(method)=p.method.as_deref() else {return;};
        if !method.required_technologies().any(|id|out.has(id)) {return;}
        let Some((day,batches))=self.last_production_close(&p.organization()) else {return;};
        for id in method.required_technologies() {
            if self.technology_known_by(owner,id,i64::from(day)-1) {
                out.used(id,i64::from(day),&p.name,batches,"批");
            }
        }
    }
}

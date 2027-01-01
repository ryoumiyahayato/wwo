use super::*;
#[path="agriculture_resistance.rs"]
mod resistance;
use crate::formal_macro::ag_modernization::seed::{RESISTANCE,LocalTrial,Harvest};
use crate::{formal_clock::MINUTES_PER_DAY,formal_macro::ag_modernization::seed::{Offer,Lot,TOPIC,LIFE},
    formal_ledger::TRANSPORT_ACCOUNT,formal_bootstrap::technology_v2::tariff_shift_present};

impl InitialWorld {
    fn seed_land(&self,owner:&str,center:&str,crop:u8,d:AdminId)->bool {
        let Some(f)=self.macro_economy.local.get(center).and_then(|n|n.farm_fields.get(&d)) else {return false};
        let Some(good)=self.macro_economy.commodity_index(CEREALS[usize::from(crop)]) else {return false};
        self.fiscal_district_owner(d)==Some(owner) && self.administration().get(d).is_some_and(|s|!s.contested)
            && self.administrative_market_book.as_ref().and_then(|b|b.districts.get(&d)).is_some_and(|(c,_)|c==center)
            && !f.private_works && f.stage==3 && f.crop==crop
            && self.district_resources.districts.get(&d).is_some_and(|s|
                s.annual_slots().any(|(i,base,field)|field && i==good && base*365.>=40.))
    }

    pub(in crate::formal_bootstrap) fn received_seed_pair(&self,owner:&str,day:i64)->bool {
        self.technology_v2.varieties.lots.get(owner).is_some_and(|lot|lot.arrived(day)
            && lot.plots.iter().all(|&d|self.seed_land(owner,&lot.center,lot.crop,d)))
    }

    pub(super) fn prepare_seed_strips(&mut self,day:i64,inputs:&mut BTreeMap<String,LocalInputs>,
        shared:&BTreeMap<String,i64>)->io::Result<()> {
        let mut offers=std::mem::take(&mut self.technology_v2.varieties.offers);
        for (center,plots) in &mut offers {
            for p in plots.iter_mut() {
                if let Some(&left)=shared.get(&p.owner) {p.cap=p.cap.min(left);}
            }
            let Some(input)=inputs.get_mut(center) else {continue};
            let owners:BTreeSet<_>=plots.iter().map(|p|p.owner.as_str()).collect();
            for owner in owners {
                let Some(lot)=self.technology_v2.varieties.lots.get(owner) else {continue};
                if lot.center!=*center || !lot.arrived(day) || lot.extended!=0
                    || lot.remaining(day)<lot.dose() {continue;}
                let extend=lot.sown>0;
                let regional=self.technology_known_by(owner,TOPIC,day-1);
                let indices=if extend {
                    let Some(i)=lot.winner() else {continue};
                    if day<=lot.harvest || day-lot.sown<150 {continue;}
                    vec![i]
                } else {vec![0,1]};
                let Some(pair)=indices.iter().map(|&i|plots.iter().find(|p|
                    p.owner==owner && p.plot==lot.plots[i] && p.crop==lot.crop
                    && self.seed_land(owner,center,lot.crop,p.plot)
                    && self.district_crop_day(p.plot,day-1).is_some_and(|c|c.phase==CropPhase::Sowing)))
                    .collect::<Option<Vec<_>>>() else {continue};
                let local=lot.trial.is_some() && pair.iter().all(|p|p.local);
                if !regional && !local || extend && lot.trial.is_some() && !local {continue;}
                let mut trial=if local{lot.trial.clone()}else if extend{lot.trial.clone()}else{None};
                if let Some(t)=&mut trial{
                    if !extend{t.local_only=!regional;}
                    for &i in &indices{
                        t.cover[if extend{2}else{i}]=local && self.certified_seed(owner,lot,i,day);
                    }
                }
                let key=format!("{}:sow:{day}",lot.key());
                if self.pay_seed_crews(owner,center,day,input,&pair,&key)? {
                    if trial.is_some(){
                        let fields=&mut self.macro_economy.local.get_mut(center).unwrap().farm_fields;
                        for p in &pair{fields.get_mut(&p.plot).unwrap().sow_review=Some(day);}
                    }
                    let lot=self.technology_v2.varieties.lots.get_mut(owner).unwrap();
                    lot.trial=trial;
                    if extend {lot.extended=day;} else {lot.sown=day;}
                }
            }
        }
        self.technology_v2.varieties.offers=offers;
        for (owner,lot) in &self.technology_v2.varieties.lots {
            let Some(input)=inputs.get_mut(&lot.center) else {continue};
            for i in 0..2 {
                if !self.seed_harvest_due(owner,lot,i,day,false) {continue;}
                if self.macro_economy.local[&lot.center].farm_fields[&lot.plots[i]].reviewed==day{
                    input.resources.mark_seed_strip(lot.plots[i]);
                }
                if let Some(t)=&lot.trial{
                    let second=lot.extended>0 && lot.winner()==Some(i);
                    input.resources.register_seed_crop(lot.plots[i],t.cover[if second{2}else{i}]);
                }
            }
        }
        Ok(())
    }

    fn pay_seed_crews(&mut self,owner:&str,center:&str,day:i64,input:&mut LocalInputs,
        fields:&[&Offer],key:&str)->io::Result<bool> {
        let Some(wage)=fields[0].rate.checked_mul(8) else {return Ok(false)};
        let Some(total)=wage.checked_mul(fields.len() as i64) else {return Ok(false)};
        let payer=format!("account:treasury:{owner}");
        let Ok(worker)=self.ledger.opening_class_account(center,0) else {return Ok(false)};
        if self.discretionary_cash(owner)<total || self.ledger.room_for_receipt(&worker).unwrap_or(0)<total
            || fields.iter().any(|p|p.cap<if self.player_directs(owner) {wage} else {total})
            || self.ledger.has_payment_batch(key) {return Ok(false);}
        let mut crews=input.resources.clone();
        let mut available=input.hours;
        let mut ids=Vec::new();
        for p in fields {
            let Some(left)=crews.district_budget(p.plot) else {return Ok(false)};
            if available.min(*left)<8. {return Ok(false);}
            *left-=8.;
            available-=8.;
            ids.push(format!("{key}:{}",p.plot.index()));
        }
        let legs=ids.iter().map(|id|PaymentLeg{id,from:&payer,to:&worker,amount:wage,kind:"wage",reference:center})
            .collect::<Vec<_>>();
        self.ledger.batch_payment(key,&legs,day*MINUTES_PER_DAY,&BTreeMap::new())?;
        input.resources=crews;
        input.hours=available;
        Ok(true)
    }

    fn seed_harvest_due(&self,owner:&str,lot:&Lot,i:usize,day:i64,review:bool)->bool {
        // Taking a paid observation must not stop the rest of that crop's
        // harvest. Only the receipt is single-use, not the seasonal exposure.
        let planted=if !review && lot.trial.is_some(){
            if lot.extended>0 && lot.winner()==Some(i){lot.extended}else{lot.sown}
        }else if lot.harvest==0 {lot.sown} else if lot.extended_harvest==0 && lot.winner()==Some(i) {
            lot.extended
        } else {return false};
        let d=lot.plots[i];
        if planted<=0 || !(1..=300).contains(&(day-planted))
            || self.macro_economy.local.get(&lot.center).and_then(|n|n.farm_fields.get(&d))
                .is_none_or(|f|review && f.reviewed!=day || f.private_works
                    || lot.trial.is_some() && f.sow_review!=Some(planted))
            || !self.seed_land(owner,&lot.center,lot.crop,d) {return false;}
        self.district_crop_day(d,day-1).is_some_and(|c|c.phase==CropPhase::Harvest && c.output_bp>0)
            && !(planted..day-1).any(|n|self.district_crop_day(d,n).is_some_and(|c|
                matches!(c.phase,CropPhase::Dormant)))
    }

    pub(super) fn observe_seed_strips(&mut self,day:i64) {
        let mut records=Vec::new();
        for (owner,lot) in &self.technology_v2.varieties.lots {
            let sample=|i:usize| {
                let d=lot.plots[i];
                let f=self.macro_economy.local.get(&lot.center)?.farm_fields.get(&d)?;
                if f.trial_grams==0 || !self.seed_harvest_due(owner,lot,i,day,true) {return None;}
                let climate=self.district_crop_day(d,day-1)?;
                let sample=Harvest{before:f.before_grams,control:f.control_grams,saved:f.trial_grams-f.control_grams};
                Some((f.trial_grams,10_000_u32.saturating_sub(climate.yield_bp),climate.season_output_bp,sample))
            };
            if lot.harvest==0 {
                if let (Some(a),Some(b))=(sample(0),sample(1)) {
                    if a.2==b.2 {records.push((owner.clone(),[a.0,b.0],[a.1,b.1],[a.3,b.3]));}
                }
            } else if let Some(x)=lot.winner().and_then(sample) {
                records.push((owner.clone(),[x.0,0],[0,0],[x.3,Harvest::default()]));
            }
        }
        for (owner,grams,loss_bp,samples) in records {
            let lot=self.technology_v2.varieties.lots.get_mut(&owner).unwrap();
            if lot.harvest==0 {
                if let Some(t)=&mut lot.trial {t.samples[..2].copy_from_slice(&samples);}
                lot.harvest=day; lot.grams=grams; lot.loss_bp=loss_bp;
            } else {
                if let Some(t)=&mut lot.trial {t.samples[2]=samples[0];}
                lot.extended_harvest=day;lot.extended_grams=grams[0];
            }
            self.note_comparison(&owner);
        }
    }

    pub(in crate::formal_bootstrap) fn dispatch_seed_lots(&mut self,day:i64,
        inputs:&mut BTreeMap<String,LocalInputs>)->io::Result<()> {
        let book=&mut self.technology_v2.varieties;
        for lot in book.lots.values_mut() {
            if lot.transfer==0 && day>=lot.day+lot.days[0] && day<=lot.day+LIFE {
                if let Some(input)=inputs.get_mut(&lot.center) {
                    if self.macro_economy.transfer_seed(&lot.center,day,input,lot.plots,lot.days) {
                        lot.transfer=day;
                    }
                }
            }
        }
        let offers=std::mem::take(&mut book.offers);
        if offers.is_empty() {return Ok(());}
        let minute=day*MINUTES_PER_DAY;
        let farms:Vec<_>=self.enterprises.industry_daily_batches.iter().filter_map(|(firm,&batches)| {
            let line=self.enterprises.lines.get(firm)?;
            let p=&line.plant;
            let crop=match line.state.operating_id()? {
                "farm_maize.hybrid"=>3u8,
                "farm_wheat.spring"=>0,
                _=>return None,
            };
            let center=self.credit_center(p).ok()?;
            if !offers.contains_key(&center) || p.resource_lot().is_none()
                || p.outputs.get(CEREALS[usize::from(crop)])?.checked_mul(batches)?<200
                || self.maintenance_principal(p)?!=(p.organization(),firm.clone())
                || p.method.as_deref()?.id.as_str()!=line.state.operating_id()? {return None;}
            let output=p.production_payment_reference(minute);
            tariff_shift_present(&self.ledger,p,u32::try_from(day).ok()?,&output)
                .then_some((firm.clone(),center,p.district_id,crop,output))
        }).collect();
        for (farm,center,origin,crop,output) in farms {
            let Some(input)=inputs.get_mut(&center) else {continue};
            let plots=&offers[&center];
            'source: for (idx,a) in plots.iter().enumerate() {
                let owner=a.owner.as_str();
                if a.crop!=crop || a.cap<=0
                    || self.technology_v2.varieties.lots.get(owner).is_some_and(|l|
                        day<=l.day+LIFE || l.sown>0 && day-l.sown<=300 || l.extended>0 && day-l.extended<=300)
                    || !["seed_testing","field_trials"].iter().all(|id|self.technology_known_by(owner,id,day-1)) {continue;}
                for b in &plots[idx+1..] {
                    if b.owner!=owner || b.crop!=crop || b.cap<=0 {continue;}
                    let local=a.local && b.local;
                    if !local && crate::calendar::date_at_day(day-1).0<1945{continue;}
                    let pair=[a.plot,b.plot];
                    let Some((left,right))=self.district_crop_day(a.plot,day-1).zip(self.district_crop_day(b.plot,day-1)) else {continue};
                    if left.season!=right.season || left.phase!=right.phase
                        || !pair.iter().all(|&d|self.seed_land(owner,&center,crop,d)) {continue;}
                    let Some((price,fare,days))=self.macro_economy.seed_quote(&center,day,input,origin,pair,CEREALS[usize::from(crop)])
                        else {continue};
                    let lot=Lot {day,days,center:center.clone(),farm:farm.clone(),output:output.clone(),
                        trial:local.then(LocalTrial::default),
                        crop,plots:pair,price,fare,rate:a.rate,transfer:0,sown:0,harvest:0,grams:[0;2],loss_bp:[0;2],
                        extended:0,extended_harvest:0,extended_grams:0};
                    if !self.buy_seed_pair(owner,&lot,[a.cap,b.cap])? {continue;}
                    self.macro_economy.ship_seed(&center,day,input,origin,lot.good(),price);
                    let original=self.seed_study_payment_day(owner);
                    let book=&mut self.technology_v2.varieties;
                    if let Some(old)=book.lots.insert(owner.into(),lot) {
                        if original.is_some_and(|start|old.arrived(start)) {
                            book.originals.insert(owner.into(),old);
                        }
                    }
                    break 'source;
                }
            }
        }
        Ok(())
    }

    fn buy_seed_pair(&mut self,owner:&str,lot:&Lot,cap:[i64;2])->io::Result<bool> {
        let Some(wage)=lot.rate.checked_mul(4) else {return Ok(false)};
        let Some(total)=wage.checked_add(lot.price).and_then(|n|n.checked_add(lot.fare)) else {return Ok(false)};
        let payer=format!("account:treasury:{owner}");
        let key=lot.key();
        if total>self.discretionary_cash(owner) || total>MAX_AMOUNT || self.ledger.has_payment_batch(&key)
            || if self.player_directs(owner) {cap[0]<total-total/2 || cap[1]<total/2}
                else {cap[0].min(cap[1])<total} {return Ok(false);}
        let center=lot.center.as_str();
        let unit=&self.macro_economy.local[center].unit;
        let market=&self.macro_economy.markets()[unit].id;
        let seller=Ledger::market_account_id(market);
        let Ok(worker)=self.ledger.opening_class_account(center,0) else {return Ok(false)};
        self.ledger.ensure_transport_account()?;
        if self.ledger.room_for_receipt(&worker).unwrap_or(0)<wage
            || self.ledger.room_for_receipt(TRANSPORT_ACCOUNT).unwrap_or(0)<lot.fare
            || self.ledger.room_for_receipt(&seller).unwrap_or(MAX_AMOUNT)<lot.price {return Ok(false);}
        let [grain,prep,cart]=["grain","prep","cart"].map(|s|format!("{key}:{s}"));
        let legs=[
            PaymentLeg{id:&grain,from:&payer,to:&seller,amount:lot.price,kind:"goods",reference:lot.good()},
            PaymentLeg{id:&prep,from:&payer,to:&worker,amount:wage,kind:"wage",reference:center},
            PaymentLeg{id:&cart,from:&payer,to:TRANSPORT_ACCOUNT,amount:lot.fare,kind:"service_fee",reference:center},
        ];
        self.ledger.with_market_seller(market,|l|l.batch_payment(&key,&legs,lot.day*MINUTES_PER_DAY,&BTreeMap::new()))?;
        Ok(true)
    }

    pub(super) fn seed_receipts(&self)->impl Iterator<Item=String>+'_ {
        let b=&self.technology_v2.varieties;
        b.lots.values().chain(b.originals.values()).chain(b.comparisons.values().flatten()).flat_map(|lot|{
            let mut ids=vec![lot.output.clone(),lot.key()];
            for at in [lot.sown,lot.extended] {
                if at>0 {ids.push(format!("{}:sow:{at}",lot.key()));}
            }
            ids
        })
    }

    pub(super) fn validate_seed_trials(&self)->io::Result<()> {
        let b=&self.technology_v2.varieties;
        let mut output=BTreeSet::new();
        for (owner,lot) in b.lots.iter().chain(&b.originals) {
            if !output.insert(&lot.output) || !self.valid_seed_lot(owner,lot) {
                return Err(invalid("invalid breeding farm lot or trial receipts"));
            }
        }
        if b.originals.iter().any(|(owner,old)|b.lots.get(owner).is_none_or(|new|new.day<=old.day+LIFE)) {
            return Err(invalid("invalid archived seed delivery"));
        }
        self.validate_crop_comparisons()
    }

    pub fn public_seed_status(&self,owner:&str,d:AdminId,en:bool)->Option<String> {
        if !self.player_commands_government(owner) || self.fiscal_district_owner(d)!=Some(owner) {return None;}
        let lot=self.technology_v2.varieties.lots.get(owner)?;
        let i=lot.plots.iter().position(|&id|id==d)?;
        let now=self.clock.current_day();
        let id=if lot.crop==0 {if en {"Spring wheat"} else {"早熟春麦"}}
            else if en {"Double-cross maize"} else {"双交玉米"};
        let batch=format!("{id} · {} · #{}",lot.farm,lot.day);
        let state=if lot.transfer==0 {
            if en {"Awaiting transfer".into()} else {"待集站转运".into()}
        } else if lot.transfer+lot.days[i+1]>now {
            let due=lot.transfer+lot.days[i+1];
            if en {format!("Due day {due}")} else {format!("预计第{due}日到田")}
        } else if lot.harvest==0 {
            if lot.sown>0 {
                if en {format!("Sown day {}",lot.sown)} else {format!("第{}日同批播种，待两地实收",lot.sown)}
            } else if en {"Delivered · waiting for paired trial".into()} else {"已到田，待配对试播".into()}
        } else {
            let name=|j:usize|self.administrative_opening.market_regions.get(&lot.plots[j]).map(|r|r.name.as_str());
            let result=|j:usize|format!("{} {}g · {}bp",name(j).unwrap_or("?"),lot.grams[j],lot.loss_bp[j]);
            let action=if let Some(j)=lot.winner() {
                let place=name(j)?;
                let follow=if lot.trial.as_ref().is_some_and(|t|t.local_only){"本地续试"}else{"推广"};
                if lot.extended_harvest>0 {
                    if en {format!("{place} follow-up {}g",lot.extended_grams)}
                    else {format!("{place} {follow}实收{}克",lot.extended_grams)}
                } else if lot.extended>0 {
                    if en {format!("{place} sown again day {}",lot.extended)}
                    else {format!("{place} 第{}日已用留种{follow}",lot.extended)}
                } else if en {format!("Renew {place} to plant retained seed next season")}
                    else {format!("下季续签{place}可用该地留种{follow}，停签则不播")}
            } else if en {"Tie".into()} else {"实收和风险相同，不推广".into()};
            if en {format!("Strip harvest / climate loss · {} · {} · {action}",result(0),result(1))}
            else {format!("试条实收及气候减产基点 · {} · {} · {action}",result(0),result(1))}
        };
        let reserve=if lot.extended>0 && lot.winner()==Some(i) || now>lot.day+LIFE || lot.remaining(now)<lot.dose() {
            if en {"No further planting dose".into()} else {"留种不足再播".into()}
        } else {
            let balance=lot.remaining(now)-if lot.sown==now {lot.dose()} else {0};
            if en {format!("Local seed {balance}g")} else {format!("本田种批余量{balance}克")}
        };
        let local=self.comparison_status(owner,lot,i,en);
        Some(format!("{batch} · {state} · {reserve}{local}"))
    }

    fn valid_seed_lot(&self,owner:&str,lot:&Lot)->bool {
        let now=self.clock.current_day();
        let Some(p)=self.funded_site_base(&lot.farm) else {return false};
        let Some(node)=self.macro_economy.local.get(&lot.center) else {return false};
        let Ok(worker)=self.ledger.opening_class_account(&lot.center,0) else {return false};
        let Ok(day)=u32::try_from(lot.day) else {return false};
        let Some(wage)=lot.rate.checked_mul(4) else {return false};
        if !(1..=now).contains(&lot.day) || !matches!(lot.crop,0|3) || lot.plots[0]==lot.plots[1]
            || lot.plots.iter().any(|d|!self.district_resources.districts.contains_key(d))
            || lot.days.iter().any(|n|!(1..=LIFE).contains(n))
            || node.unit!=p.polity || self.political_organization(owner).is_none()
            || self.enterprises.lines.get(&lot.farm).and_then(|l|l.method_on(lot.day)).is_none_or(|m|m.id!=lot.method())
            || !["seed_testing","field_trials"].iter().all(|id|self.technology_known_by(owner,id,lot.day-1))
            || lot.output!=p.production_payment_reference(lot.day*MINUTES_PER_DAY)
            || !tariff_shift_present(&self.ledger,p,day,&lot.output)
            || lot.transfer!=0 && !(lot.day+lot.days[0]..=now.min(lot.day+LIFE)).contains(&lot.transfer) {return false;}
        let market=Ledger::market_account_id(&self.macro_economy.markets()[&node.unit].id);
        let payer=format!("account:treasury:{owner}");
        let key=lot.key();
        if !self.ledger.has_payment_batch(&key) || ![
            ("grain",market.as_str(),lot.price,"goods",lot.good()),
            ("prep",worker.as_str(),wage,"wage",lot.center.as_str()),
            ("cart",TRANSPORT_ACCOUNT,lot.fare,"service_fee",lot.center.as_str())
        ].into_iter().all(|(suffix,to,amount,kind,reference)|{
            let id=format!("{key}:{suffix}");
            amount>0 && self.ledger.payment_minute(&id)==Some(lot.day*MINUTES_PER_DAY)
                && self.ledger.has_payment(&id,&payer,to,amount,kind,reference)
        }) {return false;}
        let planted=|i:usize,at:i64| {
            let batch=format!("{key}:sow:{at}");
            let id=format!("{batch}:{}",lot.plots[i].index());
            at<=now && lot.arrived(at) && lot.remaining(at)>=lot.dose()
                && (self.technology_known_by(owner,TOPIC,at-1) || lot.trial.as_ref().is_some_and(|t|t.local_only))
                && self.district_crop_day(lot.plots[i],at-1).is_some_and(|c|c.phase==CropPhase::Sowing)
                && self.ledger.has_payment_batch(&batch)
                && self.ledger.payment(&id).is_some_and(|r|r.amount>0 && r.minute==at*MINUTES_PER_DAY
                    && self.ledger.has_payment(&id,&payer,&worker,r.amount,"wage",&lot.center))
        };
        let yield_ok=|i:usize,at:i64,start:i64,grams:u32,loss:Option<u32>| {
            at>start && at<=now && at-start<=300 && grams>0
                && self.district_crop_day(lot.plots[i],at-1).is_some_and(|c|c.phase==CropPhase::Harvest
                    && grams<=self.district_resources.districts[&lot.plots[i]].strip_grams(c)
                    && loss.is_none_or(|n|n==10_000_u32.saturating_sub(c.yield_bp)))
        };
        if lot.sown!=0 && !(0..2).all(|i|planted(i,lot.sown)) {return false;}
        if !(0..=now).contains(&lot.extended) || !self.valid_local_trial(owner,lot){return false;}
        if lot.harvest==0 {
            return lot.grams==[0;2] && lot.loss_bp==[0;2] && lot.extended==0
                && lot.extended_harvest==0 && lot.extended_grams==0;
        }
        if lot.sown==0 || !(0..2).all(|i|yield_ok(i,lot.harvest,lot.sown,lot.grams[i],Some(lot.loss_bp[i]))) {
            return false;
        }
        if lot.extended==0 {return lot.extended_harvest==0 && lot.extended_grams==0;}
        lot.winner().is_some_and(|i|lot.extended>lot.harvest && lot.extended-lot.sown>=150 && planted(i,lot.extended)
            && if lot.extended_harvest==0 {lot.extended_grams==0}
                else {yield_ok(i,lot.extended_harvest,lot.extended,lot.extended_grams,None)})
    }
}

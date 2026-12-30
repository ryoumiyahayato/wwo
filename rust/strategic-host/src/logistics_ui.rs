use crate::{formal_ui::Display, overlay::Mesh, transport_ui::ObjectId, ui::{Action,Hit}};
use wwo_map_lab::{formal_bootstrap::{InitialWorld, freight::{FreightState, logistics::*}},
    transport::{ModeSet, operations::Plan}};

#[derive(Clone,Copy)]
pub enum Command { Overview, Good(i32), Heat, Shop, Quantity(i64), Preview, PauseQuote, Reset, Dispatch,
    NextLot, Reroute(u64), CommerceLot(u64) }

#[derive(Default)]
pub struct State {
    pub good: Option<String>,
    pub debug: bool,
    pub heat: bool,
    pub selected: Option<ObjectId>,
    pub hover: Option<ObjectId>,
    pub preview_edges: Vec<String>,
    published: std::cell::RefCell<crate::overlay::PanelBuffer>,
    published_area: std::cell::Cell<Option<[f32;4]>>,
    viewer: Option<(String,bool,Option<String>)>,
    recheck: bool,
    detail: Option<LogisticsEdgeDetail>,
    detail_key: Option<(String,Option<String>,bool,String,i64)>,
    origin: Option<String>,
    destination: Option<String>,
    shops: Vec<String>,
    shop_filter: bool,
    held: Vec<u64>,
    quantity: i64,
    preview: Option<ShipmentPreview>,
    schedule: Option<(i64,i64)>,
    reroute: Option<u64>,
    plan: Option<Plan>,
    quoted_at: Option<i64>,
    note: String,
}

fn denied(reason:DenyReason)->&'static str {
    match reason {
        DenyReason::Unauthorized=>"无权调度该商号",
        DenyReason::InvalidRoute=>"起讫站、货品或货量不符",
        DenyReason::NoCash=>"商号资金不足",
        DenyReason::NoStock=>"发货地可售库存不足",
        DenyReason::Blocked=>"商号停业或运输受阻",
        DenyReason::LowMargin=>"预计净利不足",
        DenyReason::NoPublishedQuote=>"尚无目的地行情电报",
        DenyReason::NoFundedDemand=>"买方需求或收购资金不足",
    }
}

fn telegram_age(now:i64,observed:i64)->Option<String> {
    report_age(now,observed,false)
}

fn report_age(now:i64,observed:i64,en:bool)->Option<String> {
    let minutes=now.checked_sub(observed).filter(|age|*age>=0 && observed>=0)?;
    Some(if en {format!("{}h {}m",minutes/60,minutes%60)} else {format!("{}时{}分",minutes/60,minutes%60)})
}

fn report_unit(unit:&str,en:bool)->&str {
    if !en {return unit;}
    match unit {
        "吨"=>"t","千克"=>"kg","百头"=>"100 head","兆瓦时"=>"MWh","百吨公里"=>"100 t-km",
        "千件"=>"1k items","标准机组"=>"std machine set","标准车组"=>"std trainset",
        "千支"=>"1k arms","百万发"=>"1M rounds","百套"=>"100 sets","百匹"=>"100 bolts",
        "百箱"=>"100 cases","百件"=>"100 items","百万支"=>"1M sticks",_=>unit,
    }
}

fn confirmable(paused:bool,now:i64,quoted_at:Option<i64>)->bool {
    paused && quoted_at==Some(now)
}

impl State {
    pub fn clear_scope(&mut self) {
        self.reset();
        self.viewer=None;
        *self.published.get_mut() = Default::default();
        self.published_area.set(None);
        self.hover=None;
        self.invalidate_detail();
    }

    pub fn invalidate_detail(&mut self) {
        self.recheck=true;
        self.detail=None;
        self.detail_key=None;
    }

    pub(crate) fn discard_map_hover(&mut self, invalid_scope:bool) {
        if self.hover.take().is_some() || invalid_scope {
            self.detail=None;
            self.detail_key=None;
            self.published_area.set(None);
        }
    }

    pub(crate) fn published_preview(&self, session:&crate::formal_ui::Session) -> &[String] {
        if self.quoted_at.and_then(|m|u64::try_from(m).ok())==Some(session.total_minutes) {
            &self.preview_edges
        } else {&[]}
    }

    pub fn sync_viewer(&mut self,w:&InitialWorld) {
        let actor=&w.player().id;
        let place=w.player_current_place();
        if self.viewer.as_ref().is_some_and(|(id,alive,location)|
            id!=actor || *alive!=w.player_alive() || location.as_deref()!=place) {
            self.clear_scope();
        }
        self.viewer.get_or_insert_with(||(actor.clone(),w.player_alive(),place.map(str::to_owned)));
        let recheck=std::mem::take(&mut self.recheck);
        if recheck && (
            self.shops.iter().any(|org|!w.org_can_manage_standing_route(org,actor))
            || self.reroute.is_some_and(|id|!w.freight_lots().any(|lot|lot.id==id))) {
            self.reset();
            self.note=denied(DenyReason::Unauthorized).into();
        }
        if recheck && self.reroute.is_none() && self.destination.is_none() {self.refresh_held(w);}
    }

    pub fn set_hover(&mut self, hit:Option<ObjectId>, w:&InitialWorld) {
        let actor=&w.player().id;
        self.hover = hit;
        let Some(ObjectId::Segment(edge)) = self.hover.as_ref().or(self.selected.as_ref()) else {
            self.detail=None;
            self.detail_key=None;
            return;
        };
        // Same-day route, access and policy changes invalidate via Logistics::update.
        let day=w.clock().current_day();
        if self.detail_key.as_ref().is_some_and(|(id,good,debug,owner,t)|
            id==edge && good==&self.good && *debug==self.debug && owner==actor && *t==day) {return;}
        let scope=if self.debug {ViewerScope::DebugGlobal} else {ViewerScope::Player{actor_id:actor}};
        self.detail=w.query_edge_detail(scope,LogisticsQuery{good:self.good.as_deref()},edge).ok().flatten();
        self.detail_key=Some((edge.clone(),self.good.clone(),self.debug,actor.clone(),day));
    }

    pub fn active(&self)->bool { self.selected.is_some() || self.origin.is_some() || !self.note.is_empty() }

    pub fn reset(&mut self) {
        self.selected=None;
        self.origin=None;
        self.destination=None;
        self.shops.clear();
        self.shop_filter=false;
        self.held.clear();
        self.quantity=1000;
        self.reroute=None;
        self.clear_quote();
    }

    fn clear_quote(&mut self) {
        self.quoted_at=None;
        self.note.clear();
        self.preview=None;
        self.schedule=None;
        self.preview_edges.clear();
        self.plan=None;
    }

    fn refresh_held(&mut self,w:&InitialWorld) {
        self.held.clear();
        let Some(from)=&self.origin else {return;};
        // Until a merchant is explicitly selected, include personal and visiting lots.
        let firm=if self.shop_filter {
            let Some(firm)=self.shops.first().and_then(|id|w.organization(id)).and_then(|o|o.firm.as_deref()) else{return;};
            Some(firm)
        } else {None};
        self.held.extend(w.freight_lots().filter(|lot|
            self.good.as_ref().is_none_or(|g|g==&lot.good)
            && firm.is_none_or(|owner|lot.owner()==owner)
            && matches!(&lot.state,FreightState::Interrupted{place} if place==from))
            .map(|lot|lot.id));
    }

    pub fn current_held(&mut self,w:&InitialWorld,id:u64)->bool {
        self.sync_viewer(w);
        if self.destination.is_some() || self.reroute.is_some() || self.held.first()!=Some(&id) {return false;}
        self.refresh_held(w);
        self.held.contains(&id)
    }

    pub fn reroute(&mut self,w:&InitialWorld,id:u64) {
        self.sync_viewer(w);
        self.reset();
        let Some(lot)=w.freight_lots().find(|lot|lot.id==id) else {self.note="货批不存在".into();return;};
        let from=match &lot.state {
            FreightState::Interrupted{place}=>place,
            FreightState::Delivered{destination}=>destination,
            FreightState::Purchased=>&lot.origin,
            _=>{self.note="该批货物无法改道".into();return;}
        };
        self.reroute=Some(id);
        self.good=Some(lot.good.clone());
        self.quantity=lot.quantity_milli;
        self.origin=Some(from.clone());
        self.selected=Some(ObjectId::Node(from.clone()));
    }

    pub fn pick(&mut self,w:&mut InitialWorld,hit:ObjectId,observer:bool) {
        self.selected=Some(hit.clone());
        let ObjectId::Node(node)=hit else {return;};
        if observer {return;}
        self.clear_quote();
        if self.origin.is_some() {
            self.destination=Some(node);
            self.quote(w);
            return;
        }
        self.origin=Some(node.clone());
        self.quantity=1000;
        self.refresh_held(w);
        self.shops=w.shipment_merchants(&w.player().id,&node).unwrap_or_default();
        if !self.shops.is_empty() && self.held.is_empty() && self.good.is_none(){self.choose_good(w);}
    }

    fn choose_good(&mut self,w:&InitialWorld) {
        let Some(org)=self.shops.first().and_then(|id|w.organization(id)) else {
            self.note=denied(DenyReason::Unauthorized).into();
            return;
        };
        if !org.goods.iter().any(|g|Some(g)==self.good.as_ref()) {self.good=org.goods.first().cloned();}
    }

    fn quote(&mut self,w:&mut InitialWorld) {
        self.clear_quote();
        let Some(to)=self.destination.clone() else {return;};
        if let Some(id)=self.reroute {
            match w.quote_freight(id,&to,ModeSet::ALL) {
                Ok(plan)=>{
                    self.quoted_at=Some(w.clock().snapshot().total_minutes);
                    self.preview_edges=plan.route().legs.iter().map(|l|l.segment_id.clone()).collect();
                    self.plan=Some(plan);
                }
                Err(e)=>self.note=e.to_string(),
            }
            return;
        }
        let Some(origin)=self.origin.as_deref() else {return;};
        match w.shipment_merchants(&w.player().id,origin) {
            Err(reason)=>{self.note=denied(reason).into();return;}
            Ok(shops) if self.shops.first().is_none_or(|org|!shops.contains(org))=>{
                self.shops=shops;
                self.choose_good(w);
            }
            Ok(_)=>{}
        }
        if self.good.is_none(){self.choose_good(w);}
        let (Some(org),Some(good))=(self.shops.first(),&self.good) else {
            self.note=denied(DenyReason::InvalidRoute).into();return;
        };
        let actor=w.player().id.clone();
        let request=ShipmentRequest{organization:org.clone(),destination:to,good:good.clone(),
            quantity_milli:self.quantity,minimum_margin_centimes:0};
        match w.preview_shipment_schedule(&actor,&request) {
            Ok((preview,schedule))=>{
                self.quoted_at=Some(w.clock().snapshot().total_minutes);
                self.schedule=schedule;
                self.preview_edges=preview.legs.iter().map(|leg|leg.0.clone()).collect();
                self.preview=Some(preview);
            }
            Err(reason)=>self.note=denied(reason).into(),
        }
    }

    // Observers share only the immutable map controls.
    pub fn filter(&mut self,w:&InitialWorld,cmd:Command) {
        match cmd {
            Command::Reset=>self.reset(),
            Command::Overview=>{self.reset(); self.good=None; self.heat=false;}
            Command::Heat=>self.heat=self.good.is_some() && !self.heat,
            Command::Good(step) if self.reroute.is_none()=>{
                let economy=w.macro_economy();
                let choices=if let Some(org)=self.shops.first().and_then(|id|w.organization(id)) {
                    org.goods.iter().map(String::as_str).collect::<Vec<_>>()
                } else {
                    economy.markets().values().next().into_iter().flat_map(|m|m.commodities.keys())
                        .filter(|id|economy.freight_tonnes(id,1.).is_some()).map(String::as_str).collect()
                };
                if !choices.is_empty() {
                    let i=choices.iter().position(|g|Some(*g)==self.good.as_deref())
                        .map_or(if step>0 {0}else{choices.len()-1},|i|(i as i32+step).rem_euclid(choices.len() as i32) as usize);
                    self.good=Some(choices[i].to_owned());
                }
                self.refresh_held(w);
            }
            _=>{}
        }
    }

    // Return true only after a real reservation was written.
    pub fn command(&mut self,w:&mut InitialWorld,cmd:Command,observer:bool)->bool {
        match cmd {
            Command::Reset | Command::Overview | Command::Heat | Command::Good(_)=>{
                self.filter(w,cmd);
                if !observer && matches!(cmd,Command::Good(_)) && self.destination.is_some() && self.reroute.is_none() {
                    self.quote(w);
                }
            }
            _ if observer=>return false,
            Command::NextLot if self.held.len()>1=>self.held.rotate_left(1),
            Command::Reroute(id) if self.current_held(w,id)=>self.reroute(w,id),
            Command::Shop if self.shops.len()>1=>{
                self.shops.rotate_left(1);
                self.shop_filter=true;
                self.choose_good(w);
                self.refresh_held(w);
                if self.destination.is_some(){self.quote(w);}
            }
            Command::Quantity(step) if self.reroute.is_none()=>{
                self.quantity=self.quantity.saturating_add(step).max(1);
                if self.destination.is_some(){self.quote(w);}
            }
            Command::Preview=>self.quote(w),
            Command::Dispatch=>{
                if self.quoted_at!=Some(w.clock().snapshot().total_minutes) {
                    self.quote(w);
                    return false;
                }
                if let Some(preview)=self.preview.take() {
                    self.preview_edges.clear();
                    let actor=w.player().id.clone();
                    match w.submit_shipment(&actor,&preview) {
                        Ok(Ok(id))=>{
                            self.reset();
                            let money=w.currency_at(&preview.origin);
                            self.note=format!("货批 #{id} 已付 {} · 进口税冻结 {}",money.amount(preview.payment_centimes),
                                money.amount(preview.duty_centimes));
                            self.detail_key=None;
                            return true;
                        }
                        Ok(Err(reason))=>self.note=denied(reason).into(),
                        Err(e)=>self.note=e.to_string(),
                    }
                }
                if let (Some(id),Some(plan))=(self.reroute,self.plan.take()) {
                    if plan.departure_minute()<w.clock().snapshot().total_minutes {
                        self.quote(w);
                        if self.plan.is_some(){self.note="班次已更新，请再次确认".into();}
                        return false;
                    }
                    self.preview_edges.clear();
                    match w.dispatch_quoted_freight(id,plan) {
                        Ok(_)=>{self.reset();self.note=format!("货批 #{id} 已改道");self.detail_key=None;return true;}
                        Err(e)=>self.note=e.to_string(),
                    }
                }
            }
            _=>{}
        }
        false
    }
}

impl State {
    pub fn bounds(&self,size:[u32;2])->[f32;4] {
        // Reserve the full message tab and a gap, including when details expand on hover.
        let right=44.;
        let width=322_f32.min(size[0] as f32-15.-right);
        let height=if self.origin.is_some() {if self.detail.is_some(){478.}else{372.}} else if self.detail.is_some() || self.hover.is_some() || self.selected.is_some(){224.}else{158.};
        [size[0] as f32-width-right,121.,width,height]
    }

    pub(crate) fn panel_bounds(&self,hud:&crate::formal_ui::Hud,size:[u32;2])->[f32;4] {
        let kind=crate::ui::floating::Kind::Logistics;
        let mut area=self.bounds(size);
        if self.origin.is_none() && size[1]<580 {
            let right=area[0]+area[2];
            let available=(right-size[0] as f32*0.5-126.).max(230.).min(area[2]);
            let width=hud.floating.placement_width(kind,available,area[2]);
            if width<area[2] {
                // A hover is picked against the previous frame. Keep both
                // dimensions stable so the report never swallows its own target.
                area=[right-width,area[1],width,248.];
            }
        }
        hud.floating.bounds(kind,size,area)
    }

    pub fn draw(&self,d:&Display<'_>,logistics:&crate::thematic_map::Logistics,resources:bool,
        mesh:&mut Mesh,text:&mut Mesh,hits:&mut Vec<Hit>) {
        let mut published = self.published.borrow_mut();
        let kind=crate::ui::floating::Kind::Logistics;
        if let Some(world) = d.written_world {
            let area=self.panel_bounds(d.hud,d.size);
            hits.push(Hit{area,action:Action::Floating(kind)});
            published.update(|fill, text| self.draw_live(d, logistics, resources, world, fill, text, hits));
            self.published_area.set(Some(area));
            published.append(mesh, text);
            return;
        }
        // The panel stays visible during a world step. Its old action targets
        // must not authorize transactions at a new price or for a new owner.
        if let Some(old)=self.published_area.get() {
            let area=d.hud.floating.bounds(kind,d.size,old);
            hits.push(Hit{area,action:Action::Floating(kind)});
            let (fill_start,text_start)=(mesh.vertices.len(),text.vertices.len());
            published.append(mesh,text);
            let delta=[area[0]-old[0],area[1]-old[1]];
            crate::ui::floating::shift(&mut mesh.vertices[fill_start..],delta);
            crate::ui::floating::shift(&mut text.vertices[text_start..],delta);
        }
    }

    fn draw_live(&self,d:&Display<'_>,logistics:&crate::thematic_map::Logistics,resources:bool,
        w:&InitialWorld,mesh:&mut Mesh,text:&mut Mesh,hits:&mut Vec<Hit>) {
        use Command::*;
        let skin=d.skin;
        let palette=crate::skin1900::palette();
        let bounds=self.panel_bounds(d.hud,d.size);
        let [left,top,width,_]=bounds;
        let compact=width<self.bounds(d.size)[2];
        let narrow=compact && width<266.;
        let x=left+11.;
        let span=width-22.;
        let row=|offset,dy,width| [x+offset,top+dy,width,26.];
        let place=|id:&str| {
            // Keep catalogue precedence for IDs also present in the map's geography table.
            let en=skin.english();
            match skin.geographic_name(id) {
                Some(name)=>wwo_map_lab::display_names::place_ref(id,en).unwrap_or(name).to_owned(),
                None=>w.place_display_name(id,en).to_owned(),
            }
        };
        let label=|t:&mut Mesh,dy,value:&str,ink| skin.text(t,value,0,[x,top+dy],span,ink);
        let report=|t:&mut Mesh,dy,value:&str,ink| {
            let scale=(span/(skin.width(value,0)+1.)).min(1.);
            skin.text_scaled(t,value,0,[x,top+dy+8.*(1.-scale),span],ink,scale,false);
        };
        crate::skin1900::panel(mesh,bounds);
        if (self.preview.is_some() || self.plan.is_some()) && logistics.has_summary_access() {
            let title=skin.choose("商路与货运 · 点线为汇总接入","Trade routes · Dots mark aggregate access");
            let available=span-92.;
            let scale=(available/(skin.width(title,0)+1.)).min(1.);
            skin.text_scaled(text,title,0,[x,top+9.,available],palette.gold,scale,false);
        } else {
            label(text,9.,skin.choose("商路与货运","Trade routes"),palette.gold);
        }
        if self.active() {
            d.row(mesh,text,hits,row(span-86.,6.,86.),skin.choose("重选","Reset"),Some(Action::Logistics(Reset)),false);
        } else {
            use crate::{thematic_map::{Command as MapCommand,atlas::Choice},transport_scene::logistics::network::Lens};
            let network=logistics.lens()!=Lens::Freight && !resources;
            if !network || d.hud.floating.hidden(crate::ui::floating::Kind::LogisticsLegend) {
                let lens=if network {Lens::Freight} else {Lens::Routes};
                let title=if network {skin.choose("返回物流","Freight")} else {skin.choose("交通网络","Routes")};
                let tab=if narrow {86.} else {106.};
                d.row(mesh,text,hits,row(span-tab,6.,tab),title,Some(Action::Thematic(MapCommand::Atlas(Choice::Network(lens)))),false);
            }
        }
        let all=if narrow {42.} else if compact {52.} else {76.};
        let arrow=if narrow {26.} else {32.};
        // Keep the button face, enabled state and hit area. The standard 9 px
        // side insets leave less than two characters on the compact overview.
        let tab=|m:&mut Mesh,t:&mut Mesh,hits:&mut Vec<Hit>,area:[f32;4],title:&str,action:Option<Action>,active| {
            let ink=if action.is_some() {palette.ivory} else {palette.muted};
            d.row(m,t,hits,area,if narrow {""} else {title},action,active);
            if narrow {
                let [ax,ay,aw,ah]=area;
                skin.tab_label(t,title,[ax+3.,ay,aw-6.,ah],ink);
            }
        };
        tab(mesh,text,hits,row(0.,38.,all),skin.choose("综合","All"),Some(Action::Logistics(Overview)),self.good.is_none());
        let info=self.good.as_ref().and_then(|id|w.macro_economy().commodity_info(id));
        let name=self.good.as_ref().map(|id|wwo_map_lab::display_names::entity_or("commodities",id,
            info.map_or("",|v|v.0),skin.english())).unwrap_or_else(||skin.choose("选择单品","Commodity").into());
        if self.reroute.is_none() {
            d.row(mesh,text,hits,row(all+4.,38.,arrow),"<",Some(Action::Logistics(Good(-1))),false);
            let selector=row(all+arrow+8.,38.,span-all-2.*arrow-12.);
            d.row(mesh,text,hits,selector,if compact {""} else {&name},Some(Action::Logistics(Good(1))),self.good.is_some());
            if compact {
                let [sx,sy,sw,sh]=selector;
                skin.tab_label(text,&name,[sx+5.,sy,sw-8.,sh],palette.ivory);
            }
            d.row(mesh,text,hits,row(span-arrow,38.,arrow),">",Some(Action::Logistics(Good(1))),false);
        } else {
            skin.text(text,&name,0,[x+92.,top+40.],span-96.,palette.ivory);
        }
        tab(mesh,text,hits,row(0.,68.,span*0.5-2.),skin.choose("政区温差","District heat"),
            self.good.as_ref().map(|_|Action::Logistics(Heat)),self.heat);
        tab(mesh,text,hits,row(span*0.5+2.,68.,span*0.5-2.),skin.choose("资源分布","Resources"),
            Some(Action::Resources(crate::resource_map::Command::Toggle)),resources);
        if let Some(from)=&self.origin {
            let to=self.destination.as_deref().map(place).unwrap_or_else(||skin.choose("选择终点","Pick destination").into());
            label(text,101.,&format!("{} → {to}",place(from)),palette.ivory);
            if let Some(id)=self.reroute {
                label(text,129.,&format!("货批 #{id} · {:.3} {}",self.quantity as f64/1000.,info.map_or("",|v|v.2)),palette.ivory);
            } else if let Some(org)=self.shops.first() {
                let title=w.organization_display_name(org,skin.english());
                if self.shops.len()>1 {
                    d.row(mesh,text,hits,row(0.,126.,span),&format!("{title}  >"),Some(Action::Logistics(Shop)),false);
                } else {label(text,129.,&title,palette.ivory);}
                label(text,158.,&format!("货量 {:.3} {}",self.quantity as f64/1000.,info.map_or("",|v|v.2)),palette.muted);
                for (i,step) in [-10000,-1000,-100,100,1000,10000].into_iter().enumerate() {
                    let cell=(span+3.)/6.;
                    d.row(mesh,text,hits,row(i as f32*cell,181.,cell-3.),&format!("{:+}",step as f64/1000.),
                        (step>0||self.quantity>1).then_some(Action::Logistics(Quantity(step))),false);
                }
            }
            if self.shops.is_empty() && self.reroute.is_none() && self.destination.is_none(){
                label(text,129.,"点选终点查验商号调度权",palette.muted);
            }
            if let Some(&id)=self.held.first().filter(|_|self.destination.is_none()) {
                if let Ok(c)=w.freight_charges(id) {
                    let money=w.currency_at(from);
                    let mut charges=Vec::new();
                    if c.refunded_centimes>0 {charges.push(format!("运费已退 {}",money.ledger_amount(c.refunded_centimes)));}
                    if c.premium_centimes>0 {charges.push(format!("海险已付 {}",money.amount(c.premium_centimes)));}
                    if !charges.is_empty() {report(text,305.,&charges.join(" · "),palette.ivory);}
                }
                let caption=format!("滞留货批 #{id}");
                if self.held.len()>1 {
                    d.row(mesh,text,hits,row(0.,241.,span),&format!("{caption} · 共 {} 批  >",self.held.len()),Some(Action::Logistics(NextLot)),false);
                } else {label(text,244.,&caption,palette.gold);}
                if w.freight_lots().any(|lot|lot.id==id && lot.quantity_milli==0) {
                    label(text,273.,"该货批已无余货，无法出售或改道。",palette.muted);
                } else {
                    d.row(mesh,text,hits,row(0.,273.,span*0.5-2.),"选点改道",Some(Action::Logistics(Reroute(id))),false);
                    d.row(mesh,text,hits,row(span*0.5+2.,273.,span*0.5-2.),"就地出售",Some(Action::Logistics(CommerceLot(id))),false);
                }
            }
            let schedule=|text:&mut Mesh,start,end| {
                let first=crate::market_ui::shipment_time(start);
                let last=crate::market_ui::shipment_time(end);
                let offset=if first.get(..4)==last.get(..4) {5} else {0};
                let first=first.get(offset..).unwrap_or(&first);
                let last=last.get(offset..).unwrap_or(&last);
                skin.tab_label(text,&format!("预览 · 发 {first} → 到 {last}"),[x,top+209.,span,21.],palette.gold);
            };
            if let Some(q)=&self.preview {
                let money=w.currency_at(from);
                let elapsed=q.arrival_minute-q.departure_minute;
                if let Some((start,end))=self.schedule {schedule(text,start,end);}
                let row=|t:&mut Mesh,y,value:String,ink| skin.tab_label(t,&value,[x,top+y,span,17.],ink);
                let age=telegram_age(w.clock().snapshot().total_minutes,q.quote_minute)
                    .map_or(String::new(),|age|format!(" · 电报距今 {age}"));
                row(text,230.,format!("含等候 {}时{}分{age}",elapsed/60,elapsed%60),palette.muted);
                row(text,247.,format!("货本 {} · 运费 {}",money.amount(q.purchase_centimes),money.amount(q.fare_centimes)),palette.ivory);
                let cover=if q.premium_centimes>0 {format!("含海险 {}",money.amount(q.premium_centimes))} else {"无海险费".into()};
                row(text,264.,format!("签单支付 {} · {cover}",money.amount(q.payment_centimes)),palette.ivory);
                row(text,281.,format!("进口税冻结 {} · 共占用 {}",money.amount(q.duty_centimes),money.amount(q.required_centimes)),palette.ivory);
                row(text,298.,format!("电报货值 {} · 毛利 {}",money.amount(q.telegraph_value_centimes),money.amount(q.gross_margin_centimes)),palette.ivory);
                row(text,315.,format!("预计损耗 {} · 预计净利 {}",money.amount(q.expected_loss_centimes),money.amount(q.expected_margin_centimes)),palette.gold);
            }
            if let Some(p)=&self.plan {
                let elapsed=p.arrival_minute()-p.departure_minute();
                label(text,159.,&format!("改道 {}时{}分 · 运费 {}",elapsed/60,elapsed%60,w.currency_at(from).amount(p.fare_centimes())),palette.ivory);
                if !p.route().legs.is_empty() {schedule(text,p.first_departure_minute(),p.arrival_minute());}
            }
            if self.destination.is_some(){
                let paused=d.session.is_some_and(|s|s.paused);
                let (title,cmd)=if paused {(skin.choose("重新询价","Update quote"),Preview)}
                    else {(skin.choose("暂停并询价","Pause & quote"),PauseQuote)};
                d.row(mesh,text,hits,row(0.,335.,span*0.5-2.),title,Some(Action::Logistics(cmd)),false);
                if self.preview.is_some() || self.plan.is_some() {
                    if confirmable(paused,w.clock().snapshot().total_minutes,self.quoted_at) {
                        let confirm=if self.plan.is_some(){skin.choose("确认改道","Reroute")}else{skin.choose("确认发运","Dispatch")};
                        d.row(mesh,text,hits,row(span*0.5+2.,335.,span*0.5-2.),confirm,Some(Action::Logistics(Dispatch)),true);
                    } else {
                        let hint=if paused {"时刻已变，请询价"}else{"暂停后可确认"};
                        skin.text(text,hint,0,[x+span*0.5+6.,top+339.],span*0.5-6.,palette.muted);
                    }
                }
            }
            if !self.note.is_empty(){label(text,216.,&self.note,palette.gold);}
        } else if !self.note.is_empty() && self.detail.is_none() {
            report(text,107.,&self.note,palette.gold);
        } else if self.detail.is_none() && resources {
            report(text,104.,skin.choose("资源分布 · 按品类查看资源点","Resources · Browse by category"),palette.ivory);
            report(text,128.,skin.choose("再点「资源分布」收起资源图","Select Resources again to close"),palette.muted);
        } else if self.detail.is_none() {
            if let Some(ObjectId::Node(id))=self.hover.as_ref().or(self.selected.as_ref()) {
                let en=skin.english();
                let unit=report_unit(info.map_or("",|v|v.2),en);
                if let Some(node)=logistics.snapshot().and_then(|s|s.nodes.binary_search_by(|n|n.id.cmp(id)).ok()
                    .and_then(|i|s.nodes.get(i))) {
                    let status=match node.status {
                        NodeStatus::Normal=>skin.choose("未报短缺","No shortage reported"),
                        NodeStatus::Shortage=>skin.choose("短缺","Shortage"),
                        NodeStatus::Congested=>skin.choose("压港","Queue"),
                        NodeStatus::NoData=>skin.choose("暂无站报","No report"),
                    };
                    let location=place(id);
                    let station=format!("{} · {location}",skin.choose("站报","Station"));
                    let held=self.debug && self.good.is_some() && node.held_trade_count>0;
                    let line_step=if narrow && (held || node.quote_price_centimes.is_some()) {17.5}
                        else if narrow {19.5} else {20.5};
                    let browse_line=|i:usize|102.+i as f32*line_step;
                    if compact {
                        let title=if self.good.is_some() {
                            let full=format!("{station} · {name}");
                            if narrow && skin.width(&full,0)*0.88>span {format!("{location} · {name}")} else {full}
                        } else {station};
                        report(text,browse_line(0),&title,palette.gold);
                        report(text,browse_line(1),status,palette.ivory);
                    } else {
                        let mut title=format!("{station} · {status}");
                        if self.good.is_some() {
                            let single=format!("{station} · {name} · {status}");
                            if skin.width(&single,0)*0.84<span {title=single;}
                            else {
                                let short=format!("{location} · {name} · {status}");
                                if skin.width(&short,0)*0.84<span {title=short;}
                            }
                        }
                        report(text,104.,&title,palette.gold);
                    }
                    let links=logistics.visible_links(id);
                    let slots=node.throughput_slots;
                    if narrow {
                        let count=if en {links.to_string()} else {format!("{links} 条")};
                        let capacity=if en {format!("{slots} {}",if slots==1 {"slot"} else {"slots"})}
                            else {format!("{slots} 舱位")};
                        let split=span*0.51;
                        for (dx,key,value) in [(0.,skin.choose("可见通道","Visible links"),count),
                            (split,skin.choose("吞吐","Throughput"),capacity)] {
                            for (i,s,ink) in [(2,key,palette.muted),(3,value.as_str(),palette.ivory)] {
                                let room=split.min(span-split)-3.;
                                let scale=(room/(skin.width(s,0)+1.)).min(1.);
                                skin.text_scaled(text,s,0,[x+dx,top+browse_line(i)+8.*(1.-scale),room],ink,scale,false);
                            }
                        }
                    } else {
                        let line=if en {
                            format!("{links} visible {} · Throughput {slots} {}",if links==1 {"link"} else {"links"},if slots==1 {"slot"} else {"slots"})
                        } else {format!("可见 {links} 条 · 吞吐 {slots} 舱位")};
                        report(text,if compact {browse_line(2)} else {127.},&line,palette.muted);
                    }
                    let balance_row=if narrow {4} else {3};
                    let balance_y=if compact {browse_line(balance_row)} else {150.};
                    let mut quote_y=if compact {browse_line(balance_row+1)} else {174.};
                    if let Some(balance)=&node.balance {
                        let basis=if unit.is_empty() {skin.choose("每日","Daily").to_owned()}
                            else if en {format!("{unit}/day")} else {format!("{unit}/日")};
                        // A small non-zero reading must still agree with the marker and report.
                        let amount=|v:f64| {
                            if v==0. {"0.0".to_owned()}
                            else if v.abs()<0.001 {format!("{v:.2e}")}
                            else if v.abs()<0.1 {format!("{v:.3}")}
                            else {format!("{v:.1}")}
                        };
                        let net=balance.net_units_per_day;
                        let sign=if net>0. {"+"} else {""};
                        let values=[
                            format!("{} {sign}{}",skin.choose("产需净值","Net"),amount(net)),
                            format!("{} {}",skin.choose("未满足量","Unmet"),amount(balance.unmet_units_per_day)),
                            format!("({basis})"),
                        ];
                        let widths=values.each_ref().map(|v|skin.width(v,0)+1.);
                        let mut scale=((span-20.)/widths.iter().sum::<f32>()).min(1.);
                        let split=compact && (!held || narrow) && scale<0.90;
                        if split {
                            scale=((span-10.)/(widths[0]+widths[1])).min(1.);
                            report(text,browse_line(balance_row+1),&values[2],palette.muted);
                            quote_y=browse_line(balance_row+2);
                        }
                        let mut left=x;
                        for (i,value) in values.iter().take(if split {2} else {3}).enumerate() {
                            let width=widths[i]*scale;
                            let ink=if i==2 {palette.muted} else {palette.gold};
                            skin.text_scaled(text,value,0,[left,top+balance_y+8.*(1.-scale),width],ink,scale,false);
                            left+=width+10.;
                        }
                    } else if self.good.is_some() {
                        report(text,balance_y,skin.choose("产需净值 — · 未满足量 —","Net — · Unmet —"),palette.muted);
                    }
                    if let Some(price)=node.quote_price_centimes {
                        let age=node.balance.as_ref().and_then(|b|report_age(w.clock().snapshot().total_minutes,b.observed_minute,en));
                        let suffix=age.map_or_else(String::new,|age|if en {format!(" · Report {age} ago")} else {format!(" · 电报距今 {age}")});
                        let per=if unit.is_empty() {String::new()} else {format!("/{unit}")};
                        let reading=format!("{} {}{per}",skin.choose("报价","Quote"),w.currency_at(id).localized(price,en));
                        let full=format!("{reading}{suffix}");
                        if narrow && !held && !suffix.is_empty() && skin.width(&full,0)*0.88>span {
                            report(text,quote_y,&reading,palette.muted);
                            report(text,quote_y+line_step,suffix.trim_start_matches(" · "),palette.muted);
                        } else {report(text,quote_y,&full,palette.muted);}
                    } else if self.good.is_some() {
                        report(text,quote_y,skin.choose("暂无成交报价","No traded quote"),palette.muted);
                    }
                    if held {
                        let count=node.held_trade_count;
                        let held=if en {format!("Held trade lots · {count}")} else {format!("滞留商运 {count} 批")};
                        report(text,if compact {quote_y+line_step} else {197.},&held,palette.gold);
                    }
                } else {
                    report(text,104.,&format!("{} · {}",skin.choose("站点","Station"),place(id)),palette.gold);
                }
            } else if self.selected.is_none() && self.preview.is_none() && logistics.snapshot().is_none() {
                report(text,104.,skin.choose("暂无可见运输记录","No visible transport records"),palette.gold);
            } else if self.selected.is_none() && self.preview.is_none()
                && crate::transport_ribbons::logistics_opacity(d.camera.mpp)<=0.01 {
                report(text,104.,skin.choose("缩小地图查看运输网络","Zoom out to see the network"),palette.gold);
                report(text,128.,skin.choose("再悬停站点或通道查看详情","Then hover a station or route"),palette.ivory);
            } else {
                use crate::transport_scene::logistics::network::Lens;
                let hint=match logistics.lens() {
                    Lens::Routes=>skin.choose("线路类型 · 颜色区分线路与限制","Routes · Type and restrictions"),
                    Lens::Load=>skin.choose("在途占用 · 查看通道负荷","Load · Capacity in use"),
                    Lens::Pressure=>skin.choose("运营瓶颈 · 查看受限通道","Pressure · Route restrictions"),
                    Lens::Hubs=>skin.choose("城市枢纽 · 条数为可见通道数","Hubs · Visible links per station"),
                    Lens::Freight if d.session.is_some_and(|s|s.observer)=>skin.choose("观察模式 · 商路与货运","Observer · Trade routes"),
                    Lens::Freight=>skin.choose("点站选起点 · 发货需商号调度权","Pick origin · Dispatch rights needed"),
                };
                if compact {
                    for (i,line) in hint.split(" · ").enumerate() {
                        report(text,106.+i as f32*23.,line,if i==0 {palette.gold} else {palette.ivory});
                    }
                    crate::skin1900::rule(mesh,x,top+158.,span);
                    report(text,165.,skin.choose("悬停站点看站报","Hover a station for its report"),palette.muted);
                    report(text,188.,skin.choose("悬停通道看运力","Hover a route for details"),palette.muted);
                } else {
                    label(text,104.,hint,palette.ivory);
                    label(text,128.,skin.choose("悬停站点看站报，悬停通道看运力","Hover a station or route for details"),palette.muted);
                }
            }
        }
        if let Some(detail)=&self.detail {
            let edge=&detail.edge;
            let mut y=if self.origin.is_some(){366.}else if compact {101.}else{105.};
            let split_reasons=compact && detail.interruptions.len()>1;
            let mut step=if split_reasons {17.5} else if narrow {19.5} else if compact {20.5} else {22.};
            let en=skin.english();
            let mode=match edge.mode {
                wwo_map_lab::transport::TransportMode::Road=>skin.choose("公路","Road"),
                wwo_map_lab::transport::TransportMode::Rail=>skin.choose("铁路","Rail"),
                wwo_map_lab::transport::TransportMode::Shipping=>skin.choose("海运","Sea"),
                wwo_map_lab::transport::TransportMode::InlandWaterway=>skin.choose("河运","River"),
                wwo_map_lab::transport::TransportMode::PortTransfer=>skin.choose("转港","Port transfer"),
                _=>skin.choose("转运","Transfer"),
            };
            let from=place(&edge.from);
            let to=place(&edge.to);
            if self.origin.is_none() {
                let route=skin.choose("线路","Route");
                let title=format!("{route} · {from} — {to}");
                // Give a long endpoint pair the spare line unless it is
                // needed for multiple independently reported restrictions.
                if compact && !split_reasons && skin.width(&title,0)*0.8>span {
                    step=17.5;
                    report(text,y,&format!("{route} · {from}"),palette.gold);
                    y+=step;
                    report(text,y,&format!("— {to}"),palette.gold);
                } else {
                    report(text,y,&title,palette.gold);
                }
            } else {
                report(text,y,&format!("{from} — {to}"),palette.ivory);
            }
            let moving=detail.flows.iter().map(|f|f.moving_slots).sum::<u64>();
            let booked=detail.flows.iter().map(|f|f.booked_slots).sum::<u64>();
            let access=if !edge.open {skin.choose("停运","Closed")}
                else if edge.restricted || !detail.interruptions.is_empty() {skin.choose("受限","Restricted")}
                else {skin.choose("通行","Open")};
            // Only current movement counts against the displayed capacity. Bookings
            // can span later departures and aren't a measure of free cargo space.
            let traffic=if self.debug {
                format!("{} {moving} / {} {}",skin.choose("在途","Moving"),skin.choose("运力","Capacity"),edge.capacity_slots)
            } else {
                let load=edge.load_bp.map_or_else(||skin.choose("无运报","No load report").to_owned(),
                    |bp|format!("{} {:.2}%",skin.choose("可见占用","Visible load"),f32::from(bp)/100.));
                format!("{} {moving} · {load}",skin.choose("在途","Moving"))
            };
            let status=if en {format!("{mode} · {access}")} else {format!("{mode}{access}")};
            if compact {
                report(text,y+step,&status,palette.gold);
                report(text,y+2.*step,&traffic,palette.gold);
            } else {
                report(text,y+step,&format!("{status} · {traffic}"),palette.gold);
            }
            // Keep a separate booking column without using the restriction rows.
            let booking=format!("{} {booked}",skin.choose("预约舱位","Slots booked"));
            let fare=format!("{} {}",skin.choose("基础运费","Base fare"),
                w.currency_at(&edge.from).localized(detail.base_fare_centimes,en));
            if narrow {
                report(text,y+3.*step,&booking,palette.ivory);
                y+=step;
                report(text,y+3.*step,&fare,palette.muted);
            } else {
                let booking_width=skin.width(&booking,0)+1.;
                let gap=12.;
                let scale=((span-gap)/(booking_width+skin.width(&fare,0)+1.)).min(1.);
                let offset=booking_width*scale+gap;
                let costs_y=top+y+step*(if compact {3.}else{2.})+8.*(1.-scale);
                skin.text_scaled(text,&booking,0,[x,costs_y,offset-gap],palette.ivory,scale,false);
                skin.text_scaled(text,&fare,0,[x+span,costs_y,span-offset],palette.muted,scale,true);
            }
            let rate=|v:Option<i64>|v.map_or_else(||"—".into(),|bp|format!("{:.2}%",bp as f64/100.));
            let outbound=rate(detail.bilateral_tariff_bp);
            let returning=rate(detail.reverse_tariff_bp);
            if narrow && detail.interruptions.is_empty()
                && logistics.lens()==crate::transport_scene::logistics::network::Lens::Freight {
                report(text,y+4.*step,&format!("{} {outbound}",skin.choose("去程关税","Outbound tariff")),palette.muted);
                report(text,y+5.*step,&format!("{} {returning}",skin.choose("返程关税","Return tariff")),palette.muted);
            } else if compact {
                let tariff=if narrow && en {format!("Tariff out {outbound} / back {returning}")}
                    else if en {format!("Tariff · Out {outbound} · Return {returning}")}
                    else {format!("去程关税 {outbound} · 返程关税 {returning}")};
                report(text,y+4.*step,&tariff,palette.muted);
            } else {
                report(text,y+66.,&format!("{} {outbound} · {} {returning}",skin.choose("去程关税","Outbound tariff"),
                    skin.choose("返程关税","Return tariff")),palette.muted);
            }
            if !detail.interruptions.is_empty() {
                use LogisticsRestriction::*;
                let reasons=detail.interruptions.iter().map(|reason|match reason {
                    BrokenBridge=>skin.choose("桥梁中断","Bridge out"),Blockade=>skin.choose("通道封锁","Blockade"),
                    Closed=>skin.choose("通道关闭","Route closed"),NoCapacity=>skin.choose("无运力","No capacity"),
                    ReducedCapacity=>skin.choose("运力削减","Reduced capacity"),Embargo=>skin.choose("双向禁运","Two-way embargo"),
                    ForwardEmbargo=>skin.choose("去程禁运","Outbound embargo"),ReverseEmbargo=>skin.choose("返程禁运","Return embargo"),
                    NavalRestriction=>skin.choose("海军局部封锁","Partial naval blockade"),
                }).collect::<Vec<_>>();
                if compact {
                    let count=if split_reasons {reasons.len().div_ceil(2)} else {reasons.len()};
                    for (i,group) in reasons.chunks(count).enumerate() {
                        report(text,y+(5+i) as f32*step,&group.join(" · "),palette.gold);
                    }
                } else {
                    skin.tab_label(text,&reasons.join(" · "),row(0.,y+85.,span),palette.gold);
                }
            } else if logistics.lens()!=crate::transport_scene::logistics::network::Lens::Freight {
                let capacity=edge.capacity.map_or_else(||skin.choose("余舱未公开","Free slots not disclosed").to_owned(),
                    |v|if en {format!("Available cargo slots · {}",v.available_cargo_slots)} else {format!("可用货舱 {} 个",v.available_cargo_slots)});
                report(text,if compact {y+5.*step} else {y+88.},&capacity,palette.gold);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use wwo_map_lab::formal_bootstrap::WorldBootstrap;

    #[test]
    fn logistics_frontend_two_picks_show_denial_and_clear_cached_selection() {
        let mut w=WorldBootstrap::load().unwrap().create("british_isles_1900").unwrap();
        let viewer=ViewerScope::Player{actor_id:&w.player().id};
        let map=w.logistics_map_snapshot(viewer,LogisticsQuery::default()).unwrap();
        let from=map.nodes.iter().find(|n|matches!(
            w.shipment_merchants(&w.player().id,&n.id),Err(DenyReason::Unauthorized))).unwrap();
        let to=map.nodes.iter().find(|n|n.id!=from.id).unwrap();
        let mut state=State::default();
        state.pick(&mut w,ObjectId::Node(from.id.clone()),false);
        assert_eq!(state.origin.as_ref(),Some(&from.id));
        assert!(state.destination.is_none());
        state.pick(&mut w,ObjectId::Node(to.id.clone()),false);
        assert_eq!(state.destination.as_ref(),Some(&to.id));
        assert_eq!(state.note,denied(DenyReason::Unauthorized));
        assert!(state.preview.is_none());
        assert!(!state.command(&mut w,Command::Dispatch,false));
        state.set_hover(Some(ObjectId::Segment(map.edges[0].id.clone())),&w);
        assert_eq!(state.detail.as_ref().unwrap().edge.id,map.edges[0].id);
        let hovered=state.detail.clone();
        state.pick(&mut w,ObjectId::Segment(map.edges[0].id.clone()),false);
        state.set_hover(None,&w);
        assert_eq!(state.detail,hovered);
        state.viewer=Some(("previous-player".into(),true,None));
        state.sync_viewer(&w);
        assert!(state.detail.is_none() && state.hover.is_none() && !state.active());
        state.filter(&w,Command::Good(1));
        state.filter(&w,Command::Heat);
        assert!(state.good.is_some() && state.heat);
        state.filter(&w,Command::Dispatch);
        assert!(!state.active());
        state.command(&mut w,Command::Overview,false);
        assert!(state.good.is_none() && !state.heat);
    }

    #[test]
    fn logistics_frontend_reroute_survives_viewer_change_and_filters_drop_stale_lots() {
        let mut w=WorldBootstrap::load().unwrap().create("country_fra").unwrap();
        let price=w.quote_stock("potatoes",1000).unwrap().unit_centimes;
        let id=w.buy_freight("potatoes",1000,price).unwrap();
        let origin=w.freight_lots().find(|lot|lot.id==id).unwrap().origin.clone();
        let mut state=State::default();
        state.viewer=Some((w.player().id.clone(),w.player_alive(),Some("place:london".into())));
        state.reroute(&w,id);
        state.sync_viewer(&w);
        assert_eq!(state.reroute,Some(id));
        assert_eq!(state.origin.as_ref(),Some(&origin));
        state.reset();
        state.origin=Some(origin);
        state.held.push(id);
        state.filter(&w,Command::Good(1));
        assert!(state.held.is_empty());
        assert!(!state.current_held(&w,id));
        state.shops=vec!["old".into(),"new".into()];
        state.held.push(id);
        state.command(&mut w,Command::Shop,false);
        assert!(state.held.is_empty());
        state.command(&mut w,Command::Reroute(id),false);
        assert!(state.reroute.is_none());
    }

    #[test]
    fn logistics_frontend_confirmation_needs_paused_current_quote() {
        assert!(!confirmable(false,1500,Some(1500)));
        assert!(!confirmable(true,1515,Some(1500)));
        assert!(!confirmable(true,1515,None));
        assert!(confirmable(true,1515,Some(1515)));
    }

    #[test]
    fn logistics_frontend_telegram_age_is_elapsed_since_observation() {
        assert_eq!(telegram_age(1500,1338).as_deref(),Some("2时42分"));
        assert_eq!(telegram_age(1440,1440).as_deref(),Some("0时0分"));
        assert_eq!(telegram_age(1439,1440),None);
        assert_eq!(telegram_age(0,-1),None);
    }

    #[test]
    fn logistics_frontend_resource_drawer_does_not_cover_route_controls() {
        let state=State{origin:Some("station".into()),..State::default()};
        for size in [[800,600],[1280,720],[1600,900],[1920,1080]] {
            let [left,_,width,_]=crate::resource_map::bounds(size);
            let [x,y,w,h]=state.bounds(size);
            assert!(left+width < x && x+w < size[0] as f32-36. && y+h <= size[1] as f32);
        }
    }
}

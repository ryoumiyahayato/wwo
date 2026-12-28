//! Commodity seals and the public quotation sheet. The group keys are the
//! original catalogue filters. Row labels describe the actual finer category.
use super::*;
use super::bourse::change;
use crate::skin1900::{palette,rule,alpha};

fn category(key:&str,en:bool)->&'static str {
    let (zh,eng)=match key {
        "agricultural_food"=>("基础食品","Staples"),
        "processed_food"=>("加工食品","Processed"),
        "colonial_consumable"=>("茶烟等","Tea & tobacco"),
        "agricultural_raw"=>("农牧原料","Farm goods"),
        "industrial_raw"=>("工业原料","Raw inputs"),
        "industrial_intermediate"=>("中间品","Intermediates"),
        "energy_raw"=>("能源","Energy"),
        "mineral_raw"=>("矿产","Minerals"),
        "mass_manufacture"=>("量产制品","Manufactures"),
        "local_service"=>("本地服务","Local service"),
        "household_consumable"=>("日用品","Household"),
        "capital_good"=>("设备","Equipment"),
        "military_good"=>("军用品","Military"),
        "luxury"=>("高档品","Luxury"),
        "order"=>("企业订单","Orders"),
        _=>("—","—"),
    };
    if en {eng} else {zh}
}

fn seal(m:&mut Mesh,x:f32,y:f32,row:&Book) {
    let p=palette();
    let cat=row.category.as_str();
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
    match cat {
        "agricultural_food"|"agricultural_raw"|"colonial_consumable"|"order"=>{
            line(m,0.,8.,0.,-8.);
            for dy in [-5.,-1.,3.] {
                for dx in [-5.,5.] {line(m,0.,dy+2.,dx,dy-1.);}
            }
        }
        "processed_food" if row.id=="bread"=>{
            m.shape(&[[x-8.,y+4.],[x-8.,y-1.],[x-5.,y-5.],[x+5.,y-5.],[x+8.,y-1.],[x+8.,y+4.]],ink);
            for dx in [-4.,0.,4.] { m.line([x+dx-1.,y-5.],[x+dx+1.,y-1.],1.4,paper); }
            line(m,-7.,6.,7.,6.);
        }
        "processed_food"|"household_consumable"=>{
            line(m,-6.,-5.,6.,-5.);line(m,-5.,-3.,-4.,6.);
            line(m,5.,-3.,4.,6.);line(m,-4.,6.,4.,6.);line(m,-4.,0.,4.,0.);
        }
        "military_good"=>{
            for dx in [-5.,0.,5.] {
                m.rect(x+dx-1.5,y-3.,3.,8.,ink);
                m.shape(&[[x+dx-1.5,y-4.],[x+dx,y-8.],[x+dx+1.5,y-4.]],ink);
            }
            line(m,-7.,7.,7.,7.);
        }
        "mineral_raw"|"energy_raw"=>{
            m.shape(&[[x-8.,y+4.],[x-3.,y-6.],[x+3.,y-7.],[x+8.,y+1.],[x+5.,y+6.],[x-4.,y+6.]],ink);
            m.line([x-6.,y+1.],[x+4.,y-2.],1.5,paper);
            m.line([x+4.,y-2.],[x+2.,y+6.],1.5,paper);
        }
        "luxury"=>{
            for sign in [-1.,1.] {
                line(m,0.,7.,sign*7.,-2.);line(m,sign*7.,-2.,sign*4.,-6.);
                line(m,sign*4.,-6.,0.,-6.);line(m,0.,7.,sign*2.,-2.);
            }
            line(m,-7.,-2.,7.,-2.);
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
        let header=if catalog {
            let span=(w+5.)/GOODS_GROUPS.len() as f32;
            for (i,(key,label)) in GOODS_GROUPS.into_iter().enumerate() {
                let label=if en {["All","Staples","Industrial inputs","Other goods"][i]} else {label};
                self.market_tab(m,t,hits,[x+i as f32*span,y,span-5.,26.],label,command("goods_group",i),v.goods_group==key);
            }
            y+32.
        } else {y};
        let money=currency(&v.polity);
        let price=format!("{} · {}",skin.choose("报价","Quote"),if en {money.symbol} else {money.name});
        let cols=[0.,0.285,0.435,0.613,0.754,1.];
        let column=|i:usize| (x+(w-9.)*cols[i]+5.,(w-9.)*(cols[i+1]-cols[i])-10.);
        m.rect(x,header,w,25.,p.shade);
        for (i,label) in [skin.choose("商品","Commodity"),skin.choose("类别","Category"),price.as_str(),
                            skin.choose("较前次","Change"),skin.choose("可见库存","Reported stock")].into_iter().enumerate() {
            let (left,width)=column(i);
            self.ledger_text(t,label,[left,header+2.,width],p.muted,i>=2);
        }
        let start=header+27.;
        let pitch=if h>=295. {33.} else {29.};
        let visible=book_page_size(h,catalog);
        let first=self.hud.market_offset.min(list.len().saturating_sub(visible));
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
            seal(m,x+17.,center,row);
            let name=names::entity_or("commodities",&row.id,&row.label,en);
            let delta=change(row.change_bp);
            let color=match row.change_bp {Some(n) if n>0=>p.success, Some(n) if n<0=>p.danger,_=>p.muted};
            let quote=if row.unit.is_empty() || row.price=="—" {row.price.clone()} else {format!("{}/{}",row.price,row.unit)};
            for (k,(value,ink)) in [(name.as_str(),p.ivory),(category(&row.category,en),p.muted),(quote.as_str(),p.gold),
                                     (delta.as_str(),color),(row.quantity.as_str(),p.ivory)].into_iter().enumerate() {
                let (left,width)=column(k);
                let inset=if k==0 {28.} else {0.};
                self.ledger_text(t,value,[left+inset,center-10.,width-inset],ink,k>=2);
            }
            hits.push(Hit {area,action:Action::Hud(Command::Market(if catalog {"catalog_good"} else {"good"},i))});
        }
        if let Some((track,thumb))=crate::formal_ui::drawer_scrollbar([x,start,w,visible as f32*pitch],visible,list.len(),first) {
            m.rect(track[0],track[1],track[2],track[3],p.shade);
            m.rect(thumb[0]+3.,thumb[1],thumb[2]-6.,thumb[3],p.gold);
        }
        let footer=y+h-30.;
        rule(m,x,footer-4.,w);
        let range=format!("{} – {end} / {}",first+1,list.len());
        self.ledger_text(t,&range,[x,footer+4.,w*0.23],p.ivory,false);
        let note=if catalog {skin.choose("含无报价商品 · 点行查详情","Includes unquoted items")}
            else if v.scope=="international" {skin.choose("仅列所选国可购报价 · 可切换国家","Selected country only · Change country above")}
            else {skin.choose("已送达 · 有库存 · 点行查行情","Received · in stock · select a row")};
        self.ledger_text(t,note,[x+w*0.23,footer+4.,w*0.52],p.muted,false);
        for (i,(label,offset,enabled)) in [("<",first.saturating_sub(visible),first>0),(">",end.min(list.len().saturating_sub(visible)),end<list.len())].into_iter().enumerate() {
            self.market_tab(m,t,hits,[x+w-84.+44.*i as f32,footer,40.,27.],label,
                enabled.then(||command("book_page",offset)).flatten(),false);
        }
    }
}

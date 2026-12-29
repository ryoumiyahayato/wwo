//! The quantity field is a draft until a new quote has been returned. The
//! player may only commit an accepted quote, once, using its original token.
use super::*;
use crate::skin1900::{palette,rule};

// Currency names describe the existing quote. Several currencies share a
// symbol, and several distinct denominations use the same Chinese name.
fn currency_label<'a>(name:&'a str,symbol:&str)->&'a str {
    match (name,symbol) {
        ("克朗","kr")=>"krone", ("克朗","K")=>"krone", ("克朗","kran")=>"kran",
        ("法郎",_)=>"franc", ("卢布",_)=>"ruble", ("马克",_)=>"mark",
        ("英镑",_)=>"pound sterling", ("卢比",_)=>"rupee", ("盾",_)=>"guilder",
        ("米尔雷斯",_)=>"mil-réis", ("比塞塔",_)=>"peseta", ("里拉",_)=>"lira",
        ("第纳尔",_)=>"dinar", ("德拉克马",_)=>"drachma", ("列弗",_)=>"lev",
        ("列伊",_)=>"leu", ("奥斯曼里拉",_)=>"Ottoman lira", ("埃及镑",_)=>"Egyptian pound",
        ("关平银两",_)=>"Haikwan tael", ("日元",_)=>"yen", ("两",_)=>"yang",
        ("铢",_)=>"tical", ("皮阿斯特",_)=>"piastre", ("银元",_)=>"silver dollar",
        ("美元",_)=>"US dollar", ("加元",_)=>"Canadian dollar", ("纽芬兰元",_)=>"Newfoundland dollar",
        ("比索",_)=>"peso", ("古德",_)=>"gourde", ("科朗",_)=>"colón",
        ("玻利瓦尔",_)=>"bolívar", ("苏克雷",_)=>"sucre", ("索尔",_)=>"sol",
        ("玻利维亚诺",_)=>"boliviano", ("金比索",_)=>"gold peso", ("里亚尔",_)=>"rial",
        ("比尔",_)=>"birr", ("莫哈尔（估）",_)=>"mohar (est.)", ("德布卢比",_)=>"deb rupee",
        _=>name,
    }
}

impl Display<'_> {
    pub(super) fn quote_panel(&self,m:&mut Mesh,t:&mut Mesh,hits:&mut Vec<Hit>,v:&Market,
                              [x,y,w,h]:[f32;4],q:&Quote) {
        let skin=self.skin;
        let p=palette();
        let left=x+22.;
        let width=w-44.;
        let top=y+68.;
        let money=currency(&v.polity);
        let editing=self.hud.quantity.is_some();
        let valid=self.hud.quantity.as_ref().is_some_and(|s|parse_quantity(s,q.scale).is_some());
        let submitted=self.hud.purchase_token==Some(q.token);
        let ready=q.accepted && !editing && !submitted;
        let shipping=self.session.is_some_and(|s|s.transport.is_some());
        let shown=format_quantity(q.quoted_quantity as i64,q.scale as i64);
        let input=self.hud.quantity.clone().unwrap_or_else(||format_quantity(q.quantity as i64,q.scale as i64));
        self.good_header(m,t,hits,v,[left,top,width],"quote_back");
        let field=top+45.;
        let split=width*0.66;
        self.ledger_text(t,skin.choose("数量","Quantity"),[left,field+7.,width*0.14],p.ivory,false);
        let box_x=left+width*0.15;
        let box_w=width*0.30;
        self.market_tab(m,t,hits,[box_x,field,box_w,33.],"",
            (!submitted).then(||command("edit",0)).flatten(),editing);
        // A numeric draft must never pass through identifier localization.
        let mut visible=input.as_str();
        while skin.width(visible,0)>box_w-21. && !visible.is_empty() {
            visible=&visible[visible.chars().next().unwrap().len_utf8()..];
        }
        skin.text_raw(t,visible,0,[box_x+9.,field+7.],box_w-18.,p.ivory);
        if editing {
            m.rect(box_x+10.+skin.width(visible,0),field+6.,1.5,21.,p.gold);
        }
        let unit=market_unit(&q.unit,skin.english());
        let unit_x=left+width*0.47;
        let unit_w=width*0.17;
        let long_unit=q.onsite && skin.width(unit,0)>unit_w;
        if let Some((first,last))=unit.split_once(' ').filter(|_|long_unit) {
            self.ledger_text(t,first,[unit_x,field-2.,unit_w],p.ivory,false);
            self.ledger_text(t,last,[unit_x,field+14.,unit_w],p.ivory,false);
        } else {
            self.ledger_text(t,unit,[unit_x,field+7.,unit_w],p.ivory,false);
        }
        self.market_tab(m,t,hits,[left+split,field,width-split,33.],skin.choose("更新报价","Refresh quote"),
            (valid && !submitted).then(||command("requote",0)).flatten(),valid);
        let status=if submitted {skin.choose("已提交，等待交易结果","Submitted · awaiting result")}
            else if editing && valid {skin.choose("新数量尚未报价 · 按回车或点更新报价","New quantity · Enter to refresh quote")}
            else if editing {skin.choose("请输入可用数量，再更新报价","Enter a valid quantity, then refresh")}
            else if !q.accepted {skin.choose("未获报价 · 点数量修改","Quote unavailable · edit quantity")}
            else {skin.choose("当前报价 · 点数量可修改","Quote · click qty to edit")};
        let card=field+75.;
        let card_h=if h>=440. {106.} else {86.};
        let buttons=card+card_h+16.;
        let retail=ready && q.onsite && q.amount.is_some();
        let compact=retail && buttons+93.>=y+h-43.;
        // The quote supplies the display price and the payable amount
        // independently. The finer price used for billing is not in this view.
        let calculation=skin.choose("按精确单价 × 数量计货款","Exact unit price × quantity");
        let rounding=|| {
            let step=money.localized(1,skin.english());
            if skin.english() {format!("Total rounds up in accounting centimes ({step} each)")}
            else {format!("货款以 1 记账生丁（{step}）为单位向上取整")}
        };
        if compact {
            let span=(skin.width(status,0)+4.).min(width*0.41);
            let right=left+span+10.;
            let room=width-span-10.;
            self.ledger_text(t,status,[left,field+42.,span],p.success,false);
            self.ledger_text(t,calculation,[right,field+33.,room],p.ivory,true);
            self.ledger_text(t,&rounding(),[right,field+51.,room],p.muted,true);
        } else {
            self.ledger_text(t,status,[left,field+42.,width],if ready {p.success} else {p.warning},false);
        }
        m.rect(left,card,width,card_h,p.shade);
        m.rect(left,card,3.,card_h,if ready {p.gold} else {p.line});
        let heading=if editing {skin.choose("上次报价 · 仅供对照","Previous quote · reference only")}
            else if submitted {skin.choose("提交的报价","Submitted quote")}
            else if compact && shipping {skin.choose("同一货款报价 · 两种购入均扣款 · 货批另选目的地，运费另计","Both charge the same goods total · choose destination later · shipping extra")}
            else if ready && q.onsite && shipping {skin.choose("两种购入均按同一货款报价扣款 · 运费另计","Both purchases charge the same goods total · shipping extra")}
            else if ready {skin.choose("核对本次采购","Review purchase")}
            else {skin.choose("无法按此数量购买","Unable to buy this quantity")};
        self.ledger_text(t,heading,[left+13.,card+6.,width-26.],if ready {p.gold} else {p.muted},false);
        if let Some(amount)=q.amount {
            let currency=if skin.english() && q.currency_name==money.name {money.symbol} else {q.currency_name.as_str()};
            let price=q.price.map_or_else(||"—".into(),|price|format!("{} {currency}/{unit}",money.number(price)));
            let mut value=format!("{} {currency}",money.number(amount));
            let mut due=if q.onsite {skin.choose("应付货款","Amount due")} else {skin.choose("应付总额","Total due")}.to_owned();
            if skin.english() && q.currency_name==money.name {
                let denomination=currency_label(money.name,money.symbol);
                let title=format!("{due} · {denomination}");
                if skin.width(&title,0)*0.86<=(width-22.)/3.-19. {
                    due=title;
                } else {
                    value=format!("{} {denomination}",money.number(amount));
                }
            }
            let price_label=if q.onsite {skin.choose("显示单价（精度有限）","Approx. unit price")}
                else {skin.choose("核定单价","Unit price")};
            let edges=if long_unit {[0.,0.36,0.66,1.]} else {[0.,0.35,0.62,1.]};
            for (i,(label,value)) in [
                (price_label,price),
                (skin.choose("交付数量","Quantity"),format!("{shown} {unit}")),
                (due.as_str(),value)
            ].into_iter().enumerate() {
                let span=(width-22.)*(edges[i+1]-edges[i]);
                let x=left+11.+(width-22.)*edges[i];
                if i>0 {m.rect(x,card+32.,1.,card_h-43.,p.line);}
                let total=i==2 && ready;
                self.ledger_text(t,label,[x+9.,card+31.,span-18.],if total {p.gold} else {p.muted},false);
                let center=card+if card_h>90. {76.} else {66.};
                let ink=if !ready {p.muted} else if total {p.gold} else {p.ivory};
                if total || card_h>90. {
                    self.ledger_value(t,&value,[x+span-9.,center,span-18.],ink,total);
                } else {
                    self.ledger_text(t,&value,[x+9.,center-11.,span-18.],ink,true);
                }
            }
        } else {
            self.ledger_text(t,&names::text(&q.error,skin.english()),[left+13.,card+44.,width-26.],p.warning,false);
        }
        let bw=if shipping {(width-12.)*0.5} else {width};
        let buy=if q.onsite {skin.choose("个人购入 · 存入持有物","Buy for personal inventory")} else {skin.choose("购买","Buy")};
        // Both commands spend the quote immediately. Neither is a selected tab.
        self.market_tab(m,t,hits,[left,buttons,bw,34.],buy,ready.then(||command("buy",0)).flatten(),false);
        if shipping {
            self.market_tab(m,t,hits,[left+bw+12.,buttons,bw,34.],skin.choose("购入货批 · 另办运输","Buy freight lot · ship separately"),
                ready.then(||command("freight_buy",0)).flatten(),false);
        }
        if buttons+68.<y+h-28. && !(compact && shipping) {
            if q.onsite && shipping {
                for (i,tip) in [
                    skin.choose("扣款后现场交付，存入个人持有物","Pay and collect on site"),
                    skin.choose("扣款后另选目的地、查询运费","Pay, then choose a destination and check freight")
                ].into_iter().enumerate() {
                    skin.tab_label(t,tip,[left+i as f32*(bw+12.),buttons+40.,bw,25.],p.ivory);
                }
            } else {
                let tip=if !q.onsite {skin.choose("购买后预留资金，到货后取得物品。","Payment is reserved until delivery.")}
                    else {skin.choose("确认购买后现场交付。","Collected on site after purchase.")};
                self.ledger_text(t,tip,[left,buttons+44.,width],p.ivory,false);
            }
        }
        if retail && !compact {
            let ink=if q.amount==Some(1) {p.gold} else {p.muted};
            let detail=rounding();
            if buttons+118.<y+h-43. {
                let note=skin.choose("显示单价精度有限","The displayed unit price has limited precision");
                self.ledger_text(t,&format!("{note} · {calculation}"),[left,buttons+70.,width],p.ivory,false);
                self.ledger_text(t,&detail,[left,buttons+93.,width],ink,false);
            } else {
                self.ledger_text(t,&format!("{calculation} · {detail}"),[left,buttons+70.,width],ink,false);
            }
        }
        if !v.result.is_empty() {
            rule(m,left,y+h-43.,width);
            self.ledger_text(t,&names::text(&v.result,skin.english()),[left,y+h-35.,width],p.warning,false);
        }
    }
}

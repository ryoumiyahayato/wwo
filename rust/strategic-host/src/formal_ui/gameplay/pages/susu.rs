use super::*;

pub(super) fn show(list: &mut List, w: &InitialWorld, en: bool) {
    let Some(record) = w.player_susu_statement() else { return };
    let language = |zh: &str, english: &str| if en { english.to_owned() } else { zh.to_owned() };
    list.entries.push(Entry::LedgerTitle(language("苏苏港与新加坡 · 批发询价", "Pangkalan Susu and Singapore · wholesale inquiry")));
    let Some(r) = record else {
        list.note(language("本班预询记录未知。读档不恢复询价。", "No current inquiry on file. Quotes are not restored on load."));
        return;
    };
    list.note(format!("{} · {}", instant(r.minute),
        language("询价时的库存和报价，金额按生丁计。", "Stocks and prices at inquiry time, in centimes.")));
    if let Some(b) = r.buyer {
        list.text(format!("{} {:.3} t · {} {:.3} t · {} {:.3} t",
            language("新加坡每日有款需求", "Singapore funded daily demand"), b.daily,
            language("现油", "On shelf"), b.shelf, language("在途", "Inbound"), b.inbound));
        list.text(format!("{} {:.3} t · {} {:.3}/t", language("扣除在途后缺油", "Net shortfall"), b.short,
            language("本地油价", "Local price"), b.price));
        if let Some(t) = b.surplus_coal {
            list.text(format!("{} {t:.3} t", language("本港扣除留存与装船承诺后的余煤", "Coal after reserves and booked bunkers")));
        }
    }
    if let Some(t) = r.terminal {
        list.text(format!("{} {:.3} t · {} {:.3} t · {} {:.3} t",
            language("朗卡特可调油", "Langkat surplus"), t.spare, language("管内", "Pipeline"), t.pipeline,
            language("港罐", "Tank"), t.tank));
        list.text(format!("{} {:.3}/t · {} {:.3} t · {} {:.3} t",
            language("含输油费报出价", "Price incl. pumping"), t.price,
            language("港煤", "Bunker coal"), t.bunker, language("已承诺装煤", "Booked"), t.committed));
        if let Some(request) = t.request {
            list.text(format!("{} {request:.3} t", language("拟补船煤", "Bunker purchase sought")));
        }
    }
    if r.probe.is_none() {
        list.note(language("本轮没有成立的油运预询。", "No viable oil probe this round."));
    }
    if r.dispatched.is_none() {
        list.note(language("本轮未签发油运单。预询按港煤报价试算，未核实有煤。", "No oil dispatch this round. The probe uses coal prices without requiring stock."));
    }
    for (label, record) in [
        (language("苏苏至新加坡 · 补煤前油运预询", "Susu to Singapore · provisional oil probe"), r.probe),
        (language("苏苏至新加坡 · 港罐现货询价", "Susu to Singapore · tank offer"), r.offer),
        (language("苏苏至新加坡 · 已签发油运单", "Susu to Singapore · oil booked"), r.dispatched),
        (language("新加坡至苏苏 · 船煤询价", "Singapore to Susu · bunker offer"), r.bunker_offer),
        (language("新加坡至苏苏 · 已签发船煤运单", "Singapore to Susu · coal booked"), r.bunker_dispatch),
    ] {
        let Some(p) = record else { continue };
        list.text(label);
        list.note(format!("{:.3} t · {} {} · {} {} kg · {} → {}", p.tonnes,
            p.slots, language("槽", "slots"), language("起点装煤", "Fuel at origin"), p.fuel_kg,
            instant(p.leave), instant(p.due)));
        list.note(format!("{} {} · {} {} · {} {} · {} {}", language("货", "Goods"), p.value,
            language("运", "Freight"), p.fare, language("税险", "Duty and insurance"), p.charges,
            language("到岸", "Landed"), p.total));
    }
}

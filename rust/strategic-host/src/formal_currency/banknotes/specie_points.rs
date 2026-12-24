//! Sight balances between convertible issuers. Gold is not a warehouse commodity:
//! the transport reservation owns the physical load until delivery or a booked casualty.
use super::*;
use crate::{formal_ledger::{MARINE_MUTUAL, TRANSPORT_ACCOUNT}, formal_macro::marine_premium,
    transport::{ModeSet, TransportMode, operations::{Plan, Traffic}}};

const SEA: ModeSet = ModeSet::only(TransportMode::Shipping).with(TransportMode::PortTransfer);
const LIMIT: usize = 60;

pub(super) fn gold_issuer(id: &str) -> bool {
    matches!(sovereign::regime(id), Some(sovereign::Regime::K | sovereign::Regime::G))
}

#[derive(Default, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub(super) struct Clearing {
    // Lower issuer ID first. Positive means first owes second; opposite invoices net.
    balances: BTreeMap<String, BTreeMap<String, i64>>,
    cargo: BTreeMap<u64, Shipment>,
    // Signed net gold already delivered or written off, per issuing bank.
    completed: BTreeMap<String, i64>,
    lost: i64,
    delivered: i64,
}

#[derive(Clone, Default, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
struct Shipment {
    from: String, to: String, gold: i64, payer: String, premium: i64, refunded: bool,
}

fn slots(gold: i64) -> u32 {
    // One freight slot per tonne; one ledger centime is 9/3100 g fine gold.
    ((i128::from(gold) * 9 + 3_100_000_000 - 1) / 3_100_000_000) as u32
}

fn weekly(id: &str, day: i64) -> bool {
    id.bytes().fold(0u64, |a,v| a.wrapping_mul(31).wrapping_add(u64::from(v))) % 7 == day.rem_euclid(7) as u64
}

impl Clearing {
    pub(super) fn invoice(&mut self, from: &str, to: &str, n: i64) -> io::Result<()> {
        let (lo, hi, amt) = if from < to {(from,to,n)} else {(to,from,-n)};
        let rows = self.balances.entry(lo.into()).or_default();
        let next = rows.get(hi).copied().unwrap_or(0).checked_add(amt)
            .filter(|v| (-MAX_AMOUNT..=MAX_AMOUNT).contains(v)).ok_or_else(|| invalid("bill balance overflow"))?;
        if next == 0 { rows.remove(hi); } else { rows.insert(hi.into(), next); }
        if rows.is_empty() { self.balances.remove(lo); }
        Ok(())
    }

    #[cfg(test)]
    pub(super) fn shipped(&self) -> i64 { self.delivered }

    fn net_after(&self, id: &str, change: i64) -> io::Result<i64> {
        self.completed.get(id).copied().unwrap_or(0).checked_add(change).ok_or_else(||invalid("specie position overflow"))
    }
    fn set_net(&mut self, id: String, net: i64) {
        if net == 0 { self.completed.remove(&id); } else { self.completed.insert(id,net); }
    }
}

impl InitialWorld {
    pub(in crate::formal_bootstrap) fn specie_reservations(&self) -> impl Iterator<Item=u64> + '_ {
        self.finance.currency.iter().flat_map(|b| b.specie_shipping.cargo.keys().copied())
    }

    pub(super) fn validate_specie_shipping(&self, b: &Book, net: &mut BTreeMap<String,Specie>) -> io::Result<i128> {
        let c=&b.specie_shipping;
        if c.cargo.len()>LIMIT || c.lost<0 || c.delivered<0
            || c.balances.iter().any(|(lo,rows)| !b.issuers.contains_key(lo) || !gold_issuer(lo) || rows.is_empty()
                || rows.iter().any(|(hi,n)| lo>=hi || !gold_issuer(hi) || !b.issuers.contains_key(hi)
                    || *n==0 || !(-MAX_AMOUNT..=MAX_AMOUNT).contains(n)))
            || c.completed.values().map(|&n| i128::from(n)).sum::<i128>() != -i128::from(c.lost)
        { return Err(invalid("invalid specie clearing balances")); }
        for (id,v) in &c.completed {
            let m=net.get_mut(id).filter(|_|gold_issuer(id)).ok_or_else(||invalid("unknown bullion issuer"))?;
            m.gold=m.gold.checked_add(*v).ok_or_else(||invalid("invalid bullion net"))?;
        }
        let mut metal=i128::from(c.lost);
        let ports=crate::formal_bootstrap::navy::catalogue()?;
        for (&id,s) in &c.cargo {
            let plan=self.transport.plan(id).ok_or_else(||invalid("unbooked reserve gold"))?;
            let reference=format!("transport:{id}");
            self.macro_economy.validate_pooled_bunkers(&self.ledger,&self.transport,id)?;
            if s.from==s.to || !gold_issuer(&s.from) || !gold_issuer(&s.to) || !b.issuers.contains_key(&s.to)
                || !(1..=MAX_AMOUNT).contains(&s.gold) || !(0..=s.gold).contains(&s.premium)
                || ![(&s.from,plan.naval_origin()),(&s.to,plan.route().to.as_str())].into_iter().all(|(issuer,at)| {
                    ports.ports.values().any(|p| &p.naval_government==issuer &&
                        self.transport.network().routing_node(&p.transport_node_id)==Some(at))
                })
                || plan.route().legs.iter().any(|l|l.mode==TransportMode::Shipping)!=(s.premium>0)
                || s.refunded && self.transport.held(id).is_none()
                || self.ledger.posted_amount(&format!("bullion-refund:{id}"),TRANSPORT_ACCOUNT,&s.payer,"transport_refund",&reference)
                    != self.transport.unused_fare(id).filter(|n|s.refunded && *n>0)
                || s.payer != format!("account:treasury:{}",s.from) || self.transport.traffic(id)!=Some(Traffic::Trade)
                || plan.load_units()!=slots(s.gold)
                || !self.ledger.has_payment(&format!("bullion-fare:{id}"), &s.payer, TRANSPORT_ACCOUNT, plan.fare_centimes(),"freight",&reference)
                || self.ledger.posted_amount(&format!("marine-premium:{reference}"), &s.payer, MARINE_MUTUAL,"marine_premium",&reference) != (s.premium>0).then_some(s.premium) {
                return Err(invalid("unfunded bullion carriage"));
            }
            let m=net.get_mut(&s.from).ok_or_else(||invalid("invalid bullion consignor"))?;
            m.gold=m.gold.checked_sub(s.gold).ok_or_else(||invalid("invalid gold in transit"))?;
            metal+=i128::from(s.gold);
        }
        Ok(metal)
    }

    fn book_specie(&mut self, plan:Plan, cargo:Shipment, now:i64) -> io::Result<Option<u64>> {
        let fare=plan.fare_centimes();
        if !plan.canal_dues_allowed(&self.ledger,true) || fare<=0 || cargo.premium<0 || fare.checked_add(cargo.premium).is_none_or(|cost|
            !self.ledger.default_account(&cargo.from).is_some_and(|a|a.account_id==cargo.payer && a.available>=cost))
        {return Ok(None);}
        let Ok(ticket)=self.transport.prepare_trade(plan) else {return Ok(None)};
        let id=ticket.id();
        self.ledger.book_bullion_carriage(id,&cargo.payer,fare,cargo.premium,now)?;
        ticket.commit();
        self.finance.currency.as_mut().unwrap().specie_shipping.cargo.insert(id, cargo);
        Ok(Some(id))
    }

    pub(in crate::formal_bootstrap) fn hold_restricted_specie(&mut self,policy:&crate::formal_bootstrap::bilateral_rules::BilateralTradeRules)->io::Result<()> {
        let Some(b)=self.finance.currency.as_ref() else {return Ok(())};
        if b.specie_shipping.cargo.is_empty() || policy.is_empty() {return Ok(())}
        let units=self.currency_units();
        for (&id,s) in &b.specie_shipping.cargo {
            let plan=self.transport.plan(id).ok_or_else(||invalid("missing bullion booking"))?;
            let ends=[plan.naval_origin().to_owned(),plan.route().to.clone()];
            if policy.modes(&units[&s.from],&units[&s.to],Some(&ends)).is_none_or(|modes|
                self.transport.remaining_modes(id).any(|mode|!modes.contains(mode))) {self.transport.stop(id)?;}
        }
        Ok(())
    }

    pub(super) fn review_specie_shipments(&mut self,day:i64,units:&BTreeMap<String,String>) -> io::Result<()> {
        let now=self.clock.snapshot().total_minutes;
        self.settle_specie_arrivals(now)?;
        let policy=self.trade_policy();
        let held:Vec<_>=self.finance.currency.as_ref().unwrap().specie_shipping.cargo.iter().filter_map(|(&id,s)|
            weekly(&s.from,day).then(|| self.transport.held(id).map(|p|(id,s.clone(),p.to_owned()))).flatten()).collect();
        for (id,mut s,at) in held {
            let original=self.transport.plan(id).unwrap();
            let destination=original.route().to.clone();
            let ends=[original.naval_origin().to_owned(),destination.clone()];
            let Some(modes)=policy.modes(&units[&s.from],&units[&s.to],Some(&ends)) else {continue};
            let Ok(plan)=self.transport.quote_held_trade(id,&at,&destination,modes.intersection(SEA),slots(s.gold),now)
                .and_then(|plan| self.macro_economy.quote_pooled_sea(&self.transport,plan,Traffic::Trade,i64::MAX))
                else {continue};
            s.premium=marine_premium(self.transport.marine_cover_bp(plan.route()),s.gold);
            // No new marine premium if only a local quay transfer remains.
            s.refunded=false;
            if self.book_specie(plan,s,now)?.is_some() {
                self.transport.finish(id);
                self.finance.currency.as_mut().unwrap().specie_shipping.cargo.remove(&id);
            }
        }
        let c=&self.finance.currency.as_ref().unwrap().specie_shipping;
        if c.cargo.len()>=LIMIT {return Ok(());}
        let mut pairs=Vec::new();
        for (lo,rows) in &c.balances {
            for (hi,&balance) in rows {
                let (from,to)=if balance>0 {(lo,hi)}else{(hi,lo)};
                if weekly(from,day) {pairs.push((from.clone(),to.clone(),balance.abs()));}
            }
        }
        if pairs.is_empty() {return Ok(());}
        let catalogue=crate::formal_bootstrap::navy::catalogue()?;
        let mut quotes=BTreeMap::new();
        for (from,to,debt) in pairs {
            if self.finance.currency.as_ref().unwrap().specie_shipping.cargo.len()>=LIMIT {break;}
            for id in [&from,&to] {
                if !quotes.contains_key(id) {quotes.insert(id.clone(),self.banknote_quote(id));}
            }
            let (Some(fx),Some(foreign))=(quotes[&from],quotes[&to]) else {continue};
            if fx.suspension.is_some() || foreign.suspension.is_some() || fx.outstanding<=0 || foreign.outstanding<=0
                || fx.price_bp>=foreign.price_bp {continue;}
            let free=fx.reserves.gold.saturating_sub(fraction(fx.outstanding,RESUME_BP,BP)).max(0);
            // At most one tonne in one review. Other debt remains payable on the next review.
            let amount=debt.min(free).min(3_100_000_000/9);
            if amount<=0 {continue;}
            let payer=format!("account:treasury:{from}");
            if !self.ledger.default_account(&from).is_some_and(|a|a.account_id==payer && a.available>0) {continue;}
            let ports=|id:&str| catalogue.ports.values().filter(|p|p.market_unit==units[id] && p.naval_government==id)
                .map(|p|p.transport_node_id.clone()).collect::<Vec<_>>();
            let mut best:Option<(i64,Plan,i64)>=None;
            for origin in ports(&from) {
                for dest in ports(&to) {
                    let ends=[origin.clone(),dest.clone()];
                    let Some(modes)=policy.modes(&units[&from],&units[&to],Some(&ends)) else {continue};
                    let Ok(plan)=self.transport.quote_service(&origin,&dest,modes.intersection(SEA),slots(amount),now,Traffic::Trade)
                        .and_then(|plan| self.macro_economy.quote_pooled_sea(&self.transport,plan,Traffic::Trade,i64::MAX))
                        else {continue};
                    let premium=marine_premium(self.transport.marine_cover_bp(plan.route()),amount);
                    if premium<=0 {continue;}
                    let cost=plan.fare_centimes().saturating_add(premium);
                    // Note quotations have common fine-gold par. Strict inequality:
                    // the exchange loss avoided must pay the actual freight AND premium.
                    if i128::from(amount)*i128::from(foreign.price_bp-fx.price_bp)>i128::from(cost)*i128::from(fx.price_bp)
                        && best.as_ref().is_none_or(|(prior,_,_)|cost<*prior) {best=Some((cost,plan,premium));}
                }
            }
            if let Some((_,plan,premium))=best {
                let cargo=Shipment{from:from.clone(),to:to.clone(),gold:amount,payer,premium,refunded:false};
                if self.book_specie(plan,cargo,now)?.is_some() {
                    let b=self.finance.currency.as_mut().unwrap();
                    b.issuers.get_mut(&from).unwrap().reserves.gold-=amount;
                    b.specie_shipping.invoice(&to,&from,amount)?;
                    // The next bilateral shipment must price only the gold still in reserve.
                    quotes.remove(&from);
                }
            }
        }
        Ok(())
    }

    pub(in crate::formal_bootstrap) fn settle_specie_arrivals(&mut self,now:i64)->io::Result<()> {
        let Some(b)=self.finance.currency.as_ref() else {return Ok(())};
        if b.specie_shipping.cargo.is_empty() {return Ok(())}
        let refunds:Vec<_>=b.specie_shipping.cargo.iter().filter_map(|(&id,s)| {
            if s.refunded {return None;}
            self.transport.unused_fare(id).map(|fare|(id,s.payer.clone(),fare))
        }).collect();
        for (id,payer,unused) in refunds {
            self.transport.pay_completed_canal_dues(&mut self.ledger,id,TRANSPORT_ACCOUNT,now)?;
            if unused>0 {self.ledger.transfer(&format!("bullion-refund:{id}"),TRANSPORT_ACCOUNT,&payer,unused,now,
                "transport_refund",&format!("transport:{id}"))?;}
            self.finance.currency.as_mut().unwrap().specie_shipping.cargo.get_mut(&id).unwrap().refunded=true;
        }
        let changed:Vec<_>=self.finance.currency.as_ref().unwrap().specie_shipping.cargo.iter().filter_map(|(&id,s)|{
            let loss=self.transport.merchant_casualty_debit(id);
            (loss.is_some() || self.transport.completed(id).is_some()).then_some((id,s.clone(),loss))
        }).collect();
        for (id,s,loss) in changed {
            let b=self.finance.currency.as_mut().unwrap();
            let c=&mut b.specie_shipping;
            let debit=c.net_after(&s.from,-s.gold)?;
            if let Some((edge,n))=loss {
                let lost=c.lost.checked_add(s.gold).ok_or_else(||invalid("lost bullion overflow"))?;
                self.ledger.settle_marine_loss(&format!("transport:{id}"),&s.payer,s.premium,s.gold,now)?;
                c.invoice(&s.from,&s.to,s.gold)?;
                self.transport.apply_merchant_casualty(edge,n);
                c.lost=lost;
            } else {
                let credit=c.net_after(&s.to,s.gold)?;
                let reserve=&mut b.issuers.get_mut(&s.to).unwrap().reserves.gold;
                // Destination custody is not free reserve until it can accept the whole lot.
                if *reserve>MAX_AMOUNT-s.gold {continue;}
                self.transport.plan(id).expect("arrived bullion carriage")
                    .pay_canal_dues(&mut self.ledger,id,TRANSPORT_ACCOUNT,now)?;
                *reserve+=s.gold;
                c.set_net(s.to,credit);
                c.delivered=c.delivered.saturating_add(s.gold);
                self.transport.earn_settled_line_fare(id,&self.macro_economy.markets()[&self.currency_units()[&s.from]].id,&self.ledger);
            }
            let c=&mut self.finance.currency.as_mut().unwrap().specie_shipping;
            c.set_net(s.from,debit);
            c.cargo.remove(&id);
            self.transport.finish(id);
        }
        Ok(())
    }
}

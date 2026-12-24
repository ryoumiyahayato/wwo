//! Postal drafts are instructions between two resident tills, not deposits or new money.
//! A link is a current aggregate, one per pair of physical settlement markets.
use super::{household_account, review_slot, InitialWorld, MigrationFunds, ModeSet, MINUTES_PER_DAY};
use crate::{formal_ledger::{PaymentLeg, MAX_AMOUNT}, formal_save::invalid};
use serde::{Deserialize, Serialize};
use std::{collections::{BTreeMap, BTreeSet}, io};

#[derive(Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub(super) struct FamilyLink {
    // Current resident members, and those present at the previous monthly close.
    members: [u64; 5],
    mature: [u64; 5],
    // One unexecuted instruction per class. This is not a liability or spendable cash.
    pending: [i64; 5],
    last_month: i64,
    last_arrival_minute: i64,
    home_station: String,
    work_station: String,
}

#[derive(Clone)]
struct Office {
    account: String,
    bank: Option<String>,
}

impl InitialWorld {
    pub(super) fn record_family_arrival(&mut self, f: &MigrationFunds, home: String, work: String, minute: i64) {
        if f.source_market == f.destination_market { return; }
        // Onward travel removes the moving share from the former pool, including
        // its unposted instructions. Do not leave a fictitious second household.
        if let Some(links) = self.migration.family_links.get_mut(&f.source_market) {
            let census = self.administrative_market_book.as_ref().and_then(|b| b.nodes.get(&f.source_market))
                .map(|n| n.population.classes).unwrap_or_default();
            let totals = links.values().fold([0_u64; 5], |mut sum, row| {
                for (n,v) in sum.iter_mut().zip(row.members) { *n = n.saturating_add(v); }
                sum
            });
            for row in links.values_mut() {
                for c in 0..5 {
                    let before = row.members[c];
                    let population = census[c].max(totals[c]).max(f.classes[c]).max(1);
                    let left = u128::from(before) * u128::from(population - f.classes[c]) / u128::from(population);
                    row.members[c] = left as u64;
                    row.mature[c] = (u128::from(row.mature[c]) * left / u128::from(before.max(1))) as u64;
                    row.pending[c] = (i128::from(row.pending[c]) * left as i128 / i128::from(before.max(1))) as i64;
                }
            }
            links.retain(|_, r| r.members != [0; 5]);
            if links.is_empty() { self.migration.family_links.remove(&f.source_market); }
        }
        let link = self.migration.family_links.entry(f.destination_market.clone()).or_default()
            .entry(f.source_market.clone()).or_default();
        for (n, moved) in link.members.iter_mut().zip(f.classes) { *n = n.saturating_add(moved); }
        link.last_arrival_minute = minute;
        link.home_station = home;
        link.work_station = work;
    }

    pub(super) fn valid_family_links(&self) -> bool {
        let date = self.clock.current_date();
        let month = date.year * 12 + i64::from(date.month);
        let net = self.transport.network();
        self.migration.family_links.iter().all(|(work, rows)| {
            self.macro_economy.local.contains_key(work) && !rows.is_empty()
                && rows.iter().all(|(home,r)| work!=home && self.macro_economy.local.contains_key(home)
                    && net.routing_node(&r.work_station).is_some() && net.routing_node(&r.home_station).is_some()
                    && (0..=self.clock.snapshot().total_minutes).contains(&r.last_arrival_minute)
                    && (0..=month).contains(&r.last_month) && r.members != [0; 5]
                    && (0..5).all(|c| r.mature[c]<=r.members[c] && (0..=MAX_AMOUNT).contains(&r.pending[c])
                        && (r.members[c]!=0 || r.pending[c]==0)))
        })
    }

    fn remittance_offices(&self) -> BTreeMap<String, Office> {
        let mut offices = BTreeMap::new();
        // Bank window where one is registered; a solvent commercial counter
        // can act as postal agent at markets without such a window.
        for b in self.private_credit().banks() {
            let Some(org) = self.organization(&b.organization) else { continue };
            let Some(center) = self.market_center_at(&org.place) else {continue};
            if self.institution_order("family-window", &org.id).is_ok() {
                offices.entry(center).or_insert_with(|| Office {account:b.account.clone(),bank:Some(org.id.clone())});
            }
        }
        for org in self.organizations().filter(|o| o.is_merchant() && self.counter_open(&o.id)) {
            if self.merchant_operator(org).is_none() {continue;}
            let Some(center) = self.market_center_at(&org.place) else { continue };
            if offices.contains_key(&center) {continue;}
            let Some(agent) = self.market_org_id(&org.id).ok().and_then(|id|self.market_firm(&id).ok()) else {continue};
            if !self.ledger.is_corridor_bank(&agent.account) {
                offices.insert(center, Office {account:agent.account,bank:None});
            }
        }
        offices
    }

    fn family_route_open(&mut self, home: &str, work: &str, stopped: &BTreeSet<String>) -> bool {
        let row = &self.migration.family_links[work][home];
        let (from, to) = (row.work_station.clone(), row.home_station.clone());
        let (a,b) = (&self.macro_economy.local[work].unit, &self.macro_economy.local[home].unit);
        if stopped.contains(a) || stopped.contains(b) {return false;}
        let net = self.transport.network();
        let govt = |s: &str| self.administrative_opening.station_district(net, s)
            .and_then(|d|self.administration().get(d)?.controlling_government_org_id.as_deref());
        let (ga,gb)=(govt(&from),govt(&to));
        if a!=b && ga.zip(gb).is_some_and(|(g,h)| g!=h && self.diplomacy_status_bridge(None)
            .bilateral(g,h).is_some_and(|t|t.conflict==super::super::organization_diplomacy::Conflict::War
                || t.exporter_embargoes_importer || t.importer_embargoes_exporter)) {
            return false;
        }
        let point = |s:&str| net.node_coordinates(s).or_else(||self.place_coordinates(s));
        if point(&from).zip(point(&to)).is_some_and(|(p,q)| matches!(self.civil_wire_delay((a,p),(b,q),false),Some(None))) {
            return false;
        }
        self.transport.bulk_route(&from,&to,ModeSet::ALL).is_some_and(|r| r.ceiling > 0)
    }

    pub(in crate::formal_bootstrap) fn settle_family_remittances(&mut self) -> io::Result<()> {
        let date = self.clock.current_date();
        if date.day>28 {return Ok(());}
        let month = date.year * 12 + i64::from(date.month);
        let due: Vec<_> = self.migration.family_links.iter().filter(|(work,rows)|
            review_slot(work,i64::from(date.day)-1,28) && rows.values().any(|r|r.last_month<month))
            .map(|(k,_)|k.clone()).collect();
        if due.is_empty() {return Ok(());}
        let offices = self.remittance_offices();
        let stopped = self.stopped_family_exchanges();
        let minute = self.clock.snapshot().total_minutes;
        // Use the retained six complete days, never project vanished vouchers
        // into a full month's income. No purchase is funded from an opening endowment.
        let since = minute - 6*MINUTES_PER_DAY;
        for work in due {
            let Some(node) = self.administrative_market_book.as_ref().and_then(|b| b.nodes.get(&work)) else {continue};
            let census = node.population.classes;
            let ties = &self.migration.family_links[&work];
            let total = ties.values().fold([0_u128;5], |mut s,r|{for(c,n)in r.members.iter().enumerate(){s[c]+=u128::from(*n);}s});
            let mut surplus = self.macro_economy.local[&work].paid_class_work_since(since);
            let held = self.reserved_migration_cash(&work);
            let wallets = self.ledger.household_wallets(&work,minute)?;
            for c in 0..5 {
                let owner = format!("cohort:producers:{work}:{c}");
                for r in self.ledger.personal_receipts(&owner).take_while(|r|r.minute>since) {
                    if r.incoming && r.kind=="wage" {surplus[c]+=i128::from(r.amount);}
                    else if !r.incoming {surplus[c]-=i128::from(r.amount);}
                }
                surplus[c]=surplus[c].clamp(0,i128::from(wallets[c].available.saturating_sub(held[c].ceil() as i64).max(0)));
            }
            let homes:Vec<_>=ties.iter().filter(|(_,r)|r.last_month<month).map(|(h,_)|h.clone()).collect();
            for home in homes {
                let recipient = self.administrative_market_book.as_ref().and_then(|b| b.nodes.get(&home))
                    .map(|n|n.population.classes).unwrap_or_default();
                let link = &self.migration.family_links[&work][&home];
                let mut proposed = link.pending;
                for c in 0..5 {
                    // A tenth of the newly settled, unspent wage share is available
                    // for a new family order. An interrupted order is not duplicated.
                    if proposed[c]<=1 && recipient[c]>0 {
                        let eligible = if link.last_arrival_minute <= since {link.members[c]} else {link.mature[c]};
                        proposed[c]+=(surplus[c] as u128 * u128::from(eligible)
                            / total[c].max(u128::from(census[c])).max(1) /10) as i64;
                    }
                }
                let next = if let Some(office)=offices.get(&work).or_else(||offices.get(&home))
                    .filter(|_|proposed.iter().any(|v|*v>=2)) {
                    if self.family_route_open(&home,&work,&stopped) {
                        self.cash_family_order(&work,&home,office,proposed,recipient,held,minute,month)?
                    } else {proposed}
                } else {proposed};
                let r=self.migration.family_links.get_mut(&work).unwrap().get_mut(&home).unwrap();
                r.pending=next;
                r.last_month=month;
                r.mature=r.members;

            }
        }
        Ok(())
    }

    fn cash_family_order(&mut self, work:&str,home:&str,office:&Office,mut amounts:[i64;5],
        recipient:[u64;5],held:[f64;5],minute:i64,month:i64)->io::Result<[i64;5]> {
        for c in 0..5 {
            if amounts[c]<2 || recipient[c]==0 {continue;}
            let owner=format!("cohort:producers:{work}:{c}");
            let Some(wallet)=self.ledger.default_account(&owner) else {continue};
            let account=household_account(work,c);
            let to=household_account(home,c);
            let Some(room)=self.ledger.room_for_receipt(&to) else {continue};
            // An accepted consignment keeps its fare/savings; a postal order
            // is never an overdraft and is never paid to an empty family class.
            let gross=amounts[c].min(wallet.available.saturating_sub(held[c].ceil() as i64))
                .min(room);
            if gross<2 {continue;}
            let fee=((gross+99)/100).max(1);
            if self.ledger.room_for_receipt(&office.account).unwrap_or(0)<fee {continue;}
            if let Some(bank)=&office.bank {
                if self.private_credit().banks[bank].remittance_fees>MAX_AMOUNT-fee {continue;}
            }
            // Include lengths so colons in market IDs cannot alias another pair.
            let key=format!("{month}:{}:{work}:{}:{home}:{c}",work.len(),home.len());
            let id=format!("family-draft:{key}");
            let net_id=format!("family-draft-net:{key}");
            let fee_id=format!("family-draft-fee:{key}");
            let legs=[PaymentLeg{id:&net_id,from:&account,to:&to,amount:gross-fee,kind:"fx_principal",reference:&id},
                PaymentLeg{id:&fee_id,from:&account,to:&office.account,amount:fee,kind:"fx_fee",reference:&id}];
            self.ledger.batch_payment(&id,&legs,minute,&BTreeMap::new())?;
            if let Some(bank)=&office.bank {
                self.finance.private_credit.banks.get_mut(bank).ok_or_else(||invalid("missing remittance bank"))?.remittance_fees+=fee;
                self.finance.private_credit.update_reserve(&mut self.ledger,bank)?;
            }
            amounts[c]-=gross;
            for center in [work,home] {
                let balance=self.ledger.default_account(&format!("cohort:producers:{center}:{c}")).unwrap().cash;
                let node=self.macro_economy.local.get_mut(center).unwrap();
                if let Some(accounts)=node.class_accounts.as_mut() {
                    accounts[c].cash=balance as f64;
                    node.household_cash=accounts.iter().map(|a|a.cash).sum();
                }
            }
        }
        Ok(amounts)
    }
}

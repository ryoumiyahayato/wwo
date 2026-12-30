//! One posting horizon. Before it, only live claims and their atomic siblings
//! remain individually addressable. They are outside the carried net balance.
use super::*;
use crate::formal_bootstrap::ai::REVIEW_DAYS;
use crate::formal_clock::MINUTES_PER_DAY;

pub(crate) const WINDOW: i64 = 7 * MINUTES_PER_DAY;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Exception {
    Dispute,
    Detention,
    Freeze,
    Default,
    RefundPending,
    Arbitration,
}

#[derive(Default)]
pub(crate) struct Retention {
    opening: Option<Opening>,
    batches: Option<ExpiredBatches>,
    // Membership only. Ledger order always comes from the journal.
    pub ids: std::collections::HashSet<String>,
    pub references: std::collections::HashSet<String>,
}

struct ExpiredBatches {
    cutoff: i64,
    end: usize,
    rows: Vec<(String, Vec<usize>)>,
}

#[derive(Clone, Default, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct FirmSummary {
    pub(super) operating: BTreeMap<i64, i128>,
    pub(super) non_counter_funding: bool,
    pub(super) retained: i128,
    pub(super) last_dividend: Option<i64>,
    subsidy: BTreeMap<i64, i128>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    opening_capital: Option<(String, i64)>,
    received: bool,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    opening_stock: BTreeMap<String, i64>,
}

impl FirmSummary {
    pub(super) fn record(&mut self, receipt: &Receipt<'_>, kind: &str, reference: &str, incoming: bool) {
        self.received |= incoming;
        let amount = i128::from(if incoming { receipt.amount } else { -receipt.amount });
        let day = receipt.minute / MINUTES_PER_DAY;
        if receipt.minute == 0 {
            if incoming && kind == "equity_issue" && receipt.id.starts_with("market_subscription:") {
                self.opening_capital = Some((reference.into(), receipt.amount));
            } else if !incoming && kind == "goods" && receipt.id.starts_with("market_material:") {
                if let Some((_, good)) = receipt.id.rsplit_once(':') {
                    self.opening_stock.insert(good.to_owned(), receipt.amount);
                }
            }
        }
        if matches!(
            kind,
            "goods"
                | "purchase"
                | "wage"
                | "freight"
                | "freight_sale"
                | "service_fee"
                | "lease_rent"
                | "dividend"
                | "insurance_contribution"
                | "market_levy"
                | "import_duty"
                | "private_loan_interest"
                | "bond_interest"
                | "fx_fee"
                | "transport_fare"
                | "transport_refund"
                | "person_travel"
                | "cargo_refund"
                | "cargo_damages"
                | "cargo_extra_freight"
                | "research"
                | "war_reparations"
        ) {
            self.retained += amount;
        }
        if !incoming && kind == "dividend" {
            self.last_dividend = Some(receipt.minute);
        }
        self.non_counter_funding |= if incoming {
            kind != "service_fee" || !receipt.id.starts_with("service:counter:")
        } else {
            kind != "wage"
        };
        let bucket = if incoming && kind == "production_subsidy" {
            &mut self.subsidy
        } else if matches!(
            kind,
            "purchase" | "goods" | "wage" | "freight" | "freight_sale" | "service_fee" | "lease_rent"
        ) {
            &mut self.operating
        } else {
            return;
        };
        while bucket.first_key_value().is_some_and(|(d, _)| *d <= day - 2 * REVIEW_DAYS) {
            bucket.pop_first();
        }
        *bucket.entry(day).or_default() += amount;
    }
}

#[derive(Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Fiscal {
    pub income: i64,
    pub expense: i64,
    pub interest: i64,
    pub subsidies: i64,
    pub committed: bool,
}

/// Independent cash-side proof for retired gold and silver treasury receipts.
#[derive(Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct ReserveCash {
    receipts: u64,
    net: BTreeMap<String, i128>,
}

impl ReserveCash {
    fn is_empty(&self) -> bool { self.receipts == 0 && self.net.is_empty() }

    fn record(&mut self, receipt: &PostedReceipt, accounts: &BTreeMap<String, Account>) -> io::Result<()> {
        let Some(suffix) = receipt.id.strip_prefix("reserve:") else { return Ok(()); };
        let counter = "account:market_receipts:market:specie_exchange";
        let pair = if receipt.from.as_ref() == counter { Some((&*receipt.to, -1_i128)) }
            else if receipt.to.as_ref() == counter { Some((&*receipt.from, 1_i128)) }
            else { None };
        let (treasury, sign) = pair.filter(|(id, _)| accounts.get(*id).is_some_and(|a|
            a.role == "public_treasury" && a.denomination == CURRENCY))
            .ok_or_else(|| invalid("invalid finalized reserve cash account"))?;
        if receipt.currency.as_ref() != CURRENCY || receipt.kind.as_ref() != "asset_trade"
            || !suffix.parse::<u64>().is_ok_and(|n| n != 0)
        { return Err(invalid("invalid finalized reserve cash receipt")); }
        let owner = &accounts[treasury].owner;
        let net = self.net.get(owner).copied().unwrap_or(0) + sign * i128::from(receipt.amount);
        if net == 0 { self.net.remove(owner); } else { self.net.insert(owner.clone(), net); }
        self.receipts = self.receipts.checked_add(1).ok_or_else(|| invalid("reserve cash receipt count overflow"))?;
        Ok(())
    }
}

// One compact, audit-only record per expired original population fare. Debit
// ids, payer accounts, currency, kind and reference are derivable exactly;
// this map is never fed back into any debit/credit or account balance.
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct FinalPopulationFare {
    market: String, carrier: String, minute: i64, paid: [i64;5],
}
impl FinalPopulationFare {
    fn from_batch(booking:u64, rows:&[usize], tx:&[PostedReceipt]) -> io::Result<Self> {
        let bad=||invalid("不能封存不完整的原迁籍票据。");
        let first=rows.first().and_then(|&i|tx.get(i)).ok_or_else(bad)?;
        let (market,_) = first.from.strip_prefix("account:cohort:producers:")
            .and_then(|a|a.rsplit_once(':')).ok_or_else(bad)?;
        if booking == 0 || market.is_empty() || rows.len() > 5 { return Err(bad()); }
        let mut result=Self { market:market.to_owned(),carrier:first.to.to_string(),minute:first.minute,paid:[0;5] };
        let reference=format!("transport:{booking}");
        let prefix=format!("population-ticket:{booking}:");
        for &i in rows {
            let p=tx.get(i).ok_or_else(bad)?;
            let c=p.id.strip_prefix(&prefix).and_then(|n|n.parse::<usize>().ok()).filter(|&n|n<5).ok_or_else(bad)?;
            if p.id.as_ref() != format!("{prefix}{c}") || p.from.as_ref() != format!("account:cohort:producers:{market}:{c}")
                || p.to.as_ref()!=result.carrier || p.currency.as_ref()!=CURRENCY || p.kind.as_ref()!="transport_fare"
                || p.reference.as_ref()!=reference || p.minute!=result.minute || !(1..=MAX_AMOUNT).contains(&p.amount)
                || result.paid[c] != 0 { return Err(bad()); }
            result.paid[c]=p.amount;
        }
        Ok(result)
    }
}

// Audit summary of actual household-to-household postings, strictly separate
// from the carrier's fare receipt. It never credits cash or invents a debt.
const SAVINGS_PREFIX: &str="cohort-migration-v3:";
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct FinalHouseholdSavings {
    source:String, destination:String, paid:[i64;5], minute:i64,
}
fn savings_key(id:&str)->Option<u64> {
    let number=id.strip_prefix(SAVINGS_PREFIX)?;
    let n=number.parse::<u64>().ok()?;
    (n>0 && n.to_string()==number).then_some(n)
}
impl FinalHouseholdSavings {
    fn from_batch(id:u64,rows:&[usize],tx:&[PostedReceipt])->io::Result<Self> {
        let bad=||invalid("储蓄划款分录不是同一原预约的完整复式付款。");
        let first=rows.first().and_then(|&i|tx.get(i)).ok_or_else(bad)?;
        fn market(s:&str)->Option<&str> {s.strip_prefix("account:cohort:producers:")?.rsplit_once(':').map(|v|v.0)}
        let source=market(&first.from).ok_or_else(bad)?;
        let destination=market(&first.to).ok_or_else(bad)?;
        if id==0 || source.is_empty() || destination.is_empty() || source==destination
            || first.minute<0 || rows.len()>5 {return Err(bad());}
        let mut paid=[0;5];
        let prefix=format!("{SAVINGS_PREFIX}{id}:");
        for &i in rows {
            let r=tx.get(i).ok_or_else(bad)?;
            let c=r.id.strip_prefix(&prefix).and_then(|n|n.parse::<usize>().ok()).filter(|&c|c<5).ok_or_else(bad)?;
            if r.id.as_ref()!=format!("{prefix}{c}") || paid[c]!=0
                || r.from.as_ref()!=format!("account:cohort:producers:{source}:{c}")
                || r.to.as_ref()!=format!("account:cohort:producers:{destination}:{c}")
                || r.currency.as_ref()!=CURRENCY || r.kind.as_ref()!="cohort_migration"
                || r.reference.as_ref()!=source || r.minute!=first.minute || !(1..=MAX_AMOUNT).contains(&r.amount) {
                return Err(bad());
            }
            paid[c]=r.amount;
        }
        Ok(Self{source:source.into(),destination:destination.into(),paid,minute:first.minute})
    }
}

#[derive(Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Carry {
    #[serde(default,skip_serializing_if="BTreeMap::is_empty")]
    population_fares:BTreeMap<u64,FinalPopulationFare>,
    #[serde(default,skip_serializing_if="BTreeMap::is_empty")]
    household_migration_savings:BTreeMap<u64,FinalHouseholdSavings>,
    pub(super) cutoff: i64,
    pub(super) last_minute: i64,
    // A signed net: an excluded, disputed inflow can already have been spent.
    balances: BTreeMap<String, i64>,
    #[serde(default, skip_serializing_if = "ReserveCash::is_empty")]
    reserve_cash: ReserveCash,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    family_fees: BTreeMap<String, i64>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    factory_bank_premiums: BTreeMap<String, i128>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    bank_distributions: BTreeMap<String, (i64, i64)>,
    // Compacted actual loan disbursement, principal return and discount receipts, by bank.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    ocean_bills: BTreeMap<String, [i128; 3]>,
    base: i64,
    deposits: BTreeMap<String, i64>,
    subscriptions: bool,
    firms: BTreeMap<String, FirmSummary>,
    producers: producer_clearing::Positions,
    fiscal: BTreeMap<String, BTreeMap<i64, Fiscal>>,
    stores: BTreeMap<String, BTreeMap<String, i64>>,
    // Paid ordnance by treasury, good and original market. Older national
    // totals in stores have no recoverable warehouse and stay separate.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    armories: BTreeMap<String, BTreeMap<String, BTreeMap<String, i64>>>,
    // One founding stake per merchant, plus later paid-in contributions.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    partnerships: BTreeMap<String, (String, String, i64, i64)>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    contributed: BTreeMap<String, i128>,
    // Arbitrary client order IDs must still reject duplicate settlement.
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    fund_orders: BTreeSet<String>,
}

// Summary of the immutable prefix leaving the seven-day window.
// Disputes can still keep individual rows live. Only close_history decides
// retention and posts the resulting cash balances.
struct Opening {
    previous: i64,
    cutoff: i64,
    end: usize,
    firms: BTreeMap<String, FirmSummary>,
    producers: producer_clearing::Positions,
    roles: BTreeMap<String, bool>,
}

impl Ledger {
    // The journal and payment batches are append-only between closes. Once
    // last_minute reaches the cutoff, even an empty new batch cannot expire.
    pub(crate) fn prepare_expired_batches(&self, now: i64, live: &mut Retention) {
        let cutoff = now - WINDOW;
        if cutoff <= self.carry.as_ref().map_or(0, |c| c.cutoff) || self.last_minute < cutoff { return; }
        live.batches = Some(self.expired_batches(cutoff));
    }

    fn expired_batches(&self, cutoff: i64) -> ExpiredBatches {
        let end = self.transactions.partition_point(|r| r.minute < cutoff);
        let rows = self.regional.iter().flat_map(|r| &r.payment_batches).filter_map(|(id, batch)| {
            let fields = map(batch).unwrap();
            if integer(field(fields, "minute").unwrap()).unwrap() >= cutoff { return None; }
            let ids = tagged(field(fields, "transactions").unwrap(), "array").unwrap();
            Some((id.clone(), ids.iter().map(|v| self.transaction_indexes[v.as_str().unwrap()]).collect()))
        }).collect();
        ExpiredBatches { cutoff, end, rows }
    }

    pub(crate) fn prepare_receipt_history(&self, now: i64) -> Retention {
        let cutoff = now - WINDOW;
        let previous = self.carry.as_ref().map_or(0, |c| c.cutoff);
        if cutoff <= previous { return Retention::default(); }
        let start = self.transactions.partition_point(|r| r.minute < previous);
        let end = self.transactions.partition_point(|r| r.minute < cutoff);
        let prefix = &self.transactions[start..end];
        let ((firms, roles), producers) = rayon::join(|| {
            let mut firms = self.carry.as_ref().map(|c| c.firms.clone()).unwrap_or_default();
            let mut roles = BTreeMap::new();
            for r in prefix {
                for (id, incoming) in [(&*r.from, false), (&*r.to, true)] {
                    let firm = *roles.entry(id).or_insert_with(|| self.accounts[id].firm_role());
                    if firm {
                        firms.entry(id.into()).or_default().record(&r.receipt(), &r.kind, &r.reference, incoming);
                    }
                }
            }
            (firms, roles.into_iter().map(|(id, firm)| (id.to_owned(), firm)).collect())
        }, || {
            let mut producers = self.carry.as_ref().map(|c| c.producers.clone()).unwrap_or_default();
            for r in prefix { producers.record(&r.receipt(), &r.kind, &r.reference); }
            producers
        });
        Retention { opening: Some(Opening { previous, cutoff, end, firms, producers, roles }), ..Default::default() }
    }

    // Bounded by five class legs, by original booking. Excludes any extra
    // class leg, even if a corrupted manifest omits it from its purported fare.
    pub(crate) fn population_fare_proof(&self,booking:u64,market:&str,carrier:&str,
        paid:[i64;5]) -> Option<i64> {
        let proof=self.read_population_fare(booking)?;
        (proof.market==market && proof.carrier==carrier && proof.paid==paid).then_some(proof.minute)
    }

    fn read_population_fare(&self,booking:u64)->Option<FinalPopulationFare> {
        let id=format!("population-ticket:{booking}");
        if let Some(c)=self.carry.as_ref().and_then(|c|c.population_fares.get(&booking)) {
            return (!self.has_payment_batch(&id)).then(||c.clone());
        }
        let batch=self.regional.as_ref()?.payment_batches.get(&id)?;
        let fields=map(batch).ok()?;
        let ids=tagged(field(fields,"transactions").ok()?,"array").ok()?;
        let indexes=ids.iter().map(|s|self.transaction_indexes.get(s.as_str()?).copied()).collect::<Option<Vec<_>>>()?;
        FinalPopulationFare::from_batch(booking,&indexes,&self.transactions).ok()
    }

    pub(crate) fn retained_legacy_savings(&self,id:u64)->bool {
        let batch=format!("cohort-migration:{id}");
        let prefix=format!("{batch}:");
        self.has_payment_batch(&batch) || self.transaction_indexes.range(prefix.clone()..)
            .next().is_some_and(|(k,_)|k.starts_with(&prefix))
    }

    /// At most five live class entries or one compact receipt, by original
    /// obligation identity. Malformed/partial evidence is not "unpaid".
    pub(crate) fn witnessed_savings(&self,booking:u64)->io::Result<Option<(String,String,[i64;5],i64)>> {
        let bad=||invalid("原预约储蓄实付索引冲突或分录不完整。");
        let id=format!("{SAVINGS_PREFIX}{booking}");
        let prefix=format!("{id}:");
        let live=self.transaction_indexes.range(prefix.clone()..).take_while(|(k,_)|k.starts_with(&prefix)).take(6).count();
        let current=self.regional.as_ref().and_then(|r|r.payment_batches.get(&id));
        let retired=self.carry.as_ref().and_then(|c|c.household_migration_savings.get(&booking));
        let p=match (current,retired) {
            (None,None) if live==0=>return Ok(None),
            (None,Some(p)) if live==0=>p.clone(),
            (Some(b),None)=>{
                let f=map(b)?;
                let ids=tagged(field(f,"transactions")?,"array")?;
                if live!=ids.len() || live==0 || live>5 {return Err(bad());}
                let rows=ids.iter().map(|s|self.transaction_indexes.get(s.as_str()?).copied()).collect::<Option<Vec<_>>>().ok_or_else(bad)?;
                let proof=FinalHouseholdSavings::from_batch(booking,&rows,&self.transactions)?;
                if integer(field(f,"minute")?)?!=proof.minute {return Err(bad());}
                proof
            }
            _=>return Err(bad()),
        };
        Ok(Some((p.source,p.destination,p.paid,p.minute)))
    }

    // Save/restore only. Enumerate exactly this new receipt namespace, not
    // pre-feature pair settlements, which cannot truthfully name each contributor.
    pub(crate) fn witnessed_savings_bookings(&self)->io::Result<BTreeSet<u64>> {
        let bad=||invalid("储蓄凭据索引重复、孤立或不规范。");
        let mut ids=BTreeSet::new();
        for (k,_) in self.regional.iter().flat_map(|r|r.payment_batches.range(SAVINGS_PREFIX.to_owned()..)
            .take_while(|(k,_)|k.starts_with(SAVINGS_PREFIX))) {
            if !ids.insert(savings_key(k).ok_or_else(bad)?) {return Err(bad());}
        }
        for (k,_) in self.transaction_indexes.range(SAVINGS_PREFIX.to_owned()..).take_while(|(k,_)|k.starts_with(SAVINGS_PREFIX)) {
            let (batch,c)=k.rsplit_once(':').ok_or_else(bad)?;
            if !matches!(c,"0"|"1"|"2"|"3"|"4") || !ids.contains(&savings_key(batch).ok_or_else(bad)?) {return Err(bad());}
        }
        for id in self.carry.iter().flat_map(|c|c.household_migration_savings.keys()) {
            if !ids.insert(*id) {return Err(bad());}
        }
        Ok(ids)
    }

    pub(crate) fn original_population_fare(&self,booking:u64)->Option<(String,i64,i64)> {
        let p=self.read_population_fare(booking)?;
        let total=i64::try_from(p.paid.into_iter().map(i128::from).sum::<i128>()).ok()?;
        (total>0 && total<=MAX_AMOUNT).then_some((p.carrier,p.minute,total))
    }

    /// Read only this original ticket's lexical prefix. Never infer paid legs
    /// from today's timetable or concession rates. Keep an empty settled batch
    /// as well: not owing an external party is distinct from needing to retry.
    pub(crate) fn original_population_rail(&self,booking:u64,carrier:&str,paid_at:i64,
        segments:Option<&[String]>,beneficiary:impl Fn(&str,usize,&str)->bool) -> io::Result<BTreeMap<usize,[i64;2]>> {
        let bad=||invalid("原车票的铁路收据、区段或收款批次无效。");
        let prefix=format!("rail-rent:{booking}:");
        let regional=self.regional.as_ref().ok_or_else(bad)?;
        let mut result=BTreeMap::new();
        let mut counted=0usize;
        for (id,v) in regional.payment_batches.range(prefix.clone()..).take_while(|(id,_)|id.starts_with(&prefix)) {
            let i=id[prefix.len()..].parse::<usize>().map_err(|_|bad())?;
            if *id!=format!("{prefix}{i}") || segments.is_some_and(|s|i>=s.len()) {return Err(bad());}
            let b=map(v)?;
            let at=integer(field(b,"minute")?)?;
            if at<paid_at {return Err(bad());}
            let mut money=[0;2];
            let mut segment=None;
            for child in tagged(field(b,"transactions")?,"array")? {
                let key=child.as_str().ok_or_else(bad)?;
                let role=if key==format!("{id}:host"){0}else if key==format!("{id}:investor"){1}else{return Err(bad());};
                let row=self.transaction_indexes.get(key).and_then(|&k|self.transactions.get(k)).ok_or_else(bad)?;
                if money[role]!=0 || row.minute!=at || row.from.as_ref()!=carrier || row.to.as_ref()==carrier
                    || row.kind.as_ref()!="lease_rent" || row.currency.as_ref()!=CURRENCY || !(1..=MAX_AMOUNT).contains(&row.amount)
                    || segments.is_some_and(|s|s[i].as_str()!=row.reference.as_ref())
                    || !beneficiary(&row.reference,role,&row.to)
                    || segment.is_some_and(|s:&str|s!=row.reference.as_ref()) {return Err(bad());}
                segment=Some(row.reference.as_ref());
                money[role]=row.amount;
                counted+=1;
            }
            result.insert(i,money);
        }
        // A bare payment with no matching original-leg atomic batch is not evidence.
        if self.transaction_indexes.range(prefix.clone()..).take_while(|(id,_)|id.starts_with(&prefix)).count()!=counted {return Err(bad());}
        Ok(result)
    }

    // Restore only: prefix-range for open batches, compact keys for retired
    // ones. No full journal/world scan added to a settlement or normal tick.
    pub(crate) fn population_fare_bookings(&self)->impl Iterator<Item=Option<u64>>+'_ {
        self.regional.iter().flat_map(|r|r.payment_batches.range("population-ticket:".to_owned()..)
            .take_while(|(id,_)|id.starts_with("population-ticket:"))
            .map(|(id,_)|id.strip_prefix("population-ticket:")?.parse::<u64>().ok()))
            .chain(self.carry.iter().flat_map(|c|c.population_fares.keys().copied().map(Some)))
    }

    pub(crate) fn has_any_population_fare(&self,booking:u64) -> bool {
        self.has_payment_batch(&format!("population-ticket:{booking}"))
            || self.carry.as_ref().is_some_and(|c|c.population_fares.contains_key(&booking))
    }

    pub(crate) fn before_window(&self, minute: i64) -> bool {
        self.carry.as_ref().is_some_and(|c| (0..c.cutoff).contains(&minute))
    }

    pub(crate) fn civic_payment_ids_since(&self, since: i64) -> BTreeSet<&str> {
        self.transaction_indexes.range("civic-upkeep:".to_owned()..)
            .take_while(|(id, _)| id.starts_with("civic-upkeep:"))
            .filter_map(|(id, &index)| (self.transactions[index].minute > since).then_some(id.as_str()))
            .collect()
    }

    pub(crate) fn carried_treasury_expense(&self, owner: &str, minute: i64) -> i64 {
        self.carry.as_ref().and_then(|c| c.fiscal.get(owner))
            .and_then(|rows| rows.get(&minute)).map_or(0, |row| row.expense)
    }

    pub(crate) fn retired_order(&self, id: &str) -> bool {
        self.carry.as_ref().is_some_and(|c| c.fund_orders.contains(id)
            || savings_key(id).is_some_and(|booking|c.household_migration_savings.contains_key(&booking))
            || id.strip_prefix("population-ticket:").and_then(|n|n.parse::<u64>().ok())
                .is_some_and(|booking|c.population_fares.contains_key(&booking)))
    }

    pub(crate) fn partnership(&self, id: &str) -> Option<&(String, String, i64, i64)> {
        self.carry.as_ref()?.partnerships.get(id.strip_prefix("partnership:")?)
    }

    pub fn mark_exception(&mut self, payment: &str, reason: Exception) -> io::Result<()> {
        if !self.transaction_indexes.contains_key(payment) {
            return Err(invalid("unknown payment"));
        }
        self.exceptions.entry(payment.into()).or_default().insert(reason);
        Ok(())
    }

    pub fn resolve_exception(&mut self, payment: &str, reason: Exception) -> io::Result<()> {
        let set = self.exceptions.get_mut(payment).ok_or_else(|| invalid("unknown case"))?;
        if !set.remove(&reason) {
            return Err(invalid("unknown exception"));
        }
        if set.is_empty() {
            self.exceptions.remove(payment);
        }
        Ok(())
    }

    pub(crate) fn closing_handovers(&self, cutoff: i64) -> impl Iterator<Item = (&str, i64)> {
        let since = self.carry.as_ref().map_or(0, |c| c.cutoff);
        self.transactions
            .iter()
            .filter(move |r| r.minute >= since && r.minute < cutoff && r.id.starts_with("service:counter:"))
            .map(|r| (self.accounts[&*r.to].owner.as_str(), r.minute / MINUTES_PER_DAY))
    }

    // Journal rows are append-only between closes. Disputes are live at close.
    pub(crate) fn wage_candidates(&self) -> (usize, Vec<usize>) {
        use rayon::prelude::*;
        let rows = self.transactions.par_iter().enumerate().with_min_len(1024)
            .filter_map(|(i,r)| (r.id.starts_with("service:counter:") ||
                r.reference.starts_with("work:")).then_some(i)).collect();
        (self.transactions.len(), rows)
    }

    pub(crate) fn wage_dependencies(&self, cutoff: i64, days: &mut BTreeSet<i64>, live: &mut Retention,
        candidates: Option<(usize, Vec<usize>)>) {
        let (start, rows) = candidates.unwrap_or_default();
        for i in rows.into_iter().chain(start..self.transactions.len()) {
            let r = &self.transactions[i];
            if r.id.starts_with("service:counter:")
                && (r.minute >= cutoff
                    || self.disputed(&r.id)
                    || self.disputed(&format!("purchase:personal_life:{}", &r.id["service:counter:".len()..])))
            {
                days.insert(r.minute / MINUTES_PER_DAY);
            }
            if r.reference.starts_with("work:") && (r.minute >= cutoff || self.disputed(&r.id)) {
                live.references.insert(r.reference.to_string());
            }
        }
    }

    pub(crate) fn disputed_shipments(&self) -> BTreeSet<&str> {
        self.exceptions.keys().filter_map(|id| {
            let row = &self.transactions[self.transaction_indexes[id]];
            row.reference.starts_with("formal_shipment:").then_some(&*row.reference)
        }).collect()
    }

    pub(crate) fn has_default(&self, id: &str) -> bool {
        self.exceptions.get(id).is_some_and(|set| set.contains(&Exception::Default))
    }

    pub fn disputed(&self, id: &str) -> bool {
        self.exceptions.contains_key(id)
    }

    // Current proof plus the retired receipt prefix; never retain a monthly order for life.
    pub(crate) fn settled_family_bank_fees(&self, account: &str) -> i128 {
        let carry = self.carry.as_ref().and_then(|c| c.family_fees.get(account)).copied().unwrap_or(0);
        i128::from(carry) + self.receipts_for_account(self.accounts.get_key_value(account).map(|(id,_)|id.as_str()))
            .filter(|r| r.incoming && r.kind == "fx_fee" && r.id.starts_with("family-draft-fee:"))
            .map(|r| i128::from(r.amount)).sum::<i128>()
    }

    // A bank which actually operates an acquired factory pays its premiums
    // from the same operating account as wages. Reconcile its posted expense.
    pub(crate) fn settled_factory_bank_premiums(&self, account: &str) -> i128 {
        let carry=self.carry.as_ref().and_then(|c| c.factory_bank_premiums.get(account)).copied().unwrap_or_default();
        carry + self.receipts_for_account(self.accounts.get_key_value(account).map(|(id,_)| id.as_str()))
            .filter(|r| !r.incoming && r.kind=="insurance_contribution" && r.id.starts_with("mutual-premium:"))
            .map(|r|i128::from(r.amount)).sum::<i128>()
    }

    pub(crate) fn settled_bank_distributions(&self, account: &str) -> (i128, i64) {
        let (sum, minute) = self.carry.as_ref().and_then(|c| c.bank_distributions.get(account)).copied().unwrap_or_default();
        self.receipts_for_account(self.accounts.get_key_value(account).map(|(id,_)|id.as_str()))
            .filter(|r| !r.incoming && r.kind == "dividend" && r.id.starts_with("bank-dividend:"))
            .fold((i128::from(sum),minute), |(n,at),r| (n+i128::from(r.amount),at.max(r.minute)))
    }

    pub(crate) fn ocean_bill_receipts(&self, account: &str) -> [i128;3] {
        let mut sum = self.carry.as_ref().and_then(|c|c.ocean_bills.get(account)).copied().unwrap_or_default();
        for r in self.receipts_for_account(self.accounts.get_key_value(account).map(|(id,_)|id.as_str()))
            .filter(|r| r.id.starts_with("ocean-bill:")) {
            let slot = match (r.incoming, r.kind) {
                (false,"loan_issue") => 0, (true,"loan_repayment") => 1,
                (true,"bill_discount_interest") => 2, _ => continue,
            };
            sum[slot] = sum[slot].saturating_add(i128::from(r.amount));
        }
        sum
    }

    pub(crate) fn final_reserve_cash(&self) -> (u64, Option<&BTreeMap<String, i128>>) {
        self.carry.as_ref().map_or((0, None), |c| (c.reserve_cash.receipts, Some(&c.reserve_cash.net)))
    }

    pub fn carried_forward(&self, account: &str) -> Option<i64> {
        self.accounts.get(account)?;
        Some(self.carry.as_ref().and_then(|c| c.balances.get(account)).copied().unwrap_or(0))
    }

    pub(crate) fn ever_received(&self, firm: &str) -> bool {
        self.default_account(firm).is_some_and(|a| self.accounts[a.account_id].summary.received)
    }

    pub(crate) fn carried_opening(&self, account: &str, center: &str, good: Option<&str>) -> Option<i64> {
        let summary = self.carry.as_ref()?.firms.get(account)?;
        let (origin, amount) = summary.opening_capital.as_ref()?;
        if origin != center { return None; }
        match good {
            Some(good) => summary.opening_stock.get(good).copied(),
            None => Some(*amount),
        }
    }

    pub(crate) fn opening_subscriptions(&self) -> bool {
        self.carry.as_ref().is_some_and(|c| c.subscriptions)
    }

    pub(crate) fn carried_stores(&self) -> BTreeMap<String, BTreeMap<String, i64>> {
        self.carry.as_ref().map(|c| c.stores.clone()).unwrap_or_default()
    }

    pub(crate) fn carried_armories(&self) -> BTreeMap<String, BTreeMap<String, BTreeMap<String, i64>>> {
        self.carry.as_ref().map(|c| c.armories.clone()).unwrap_or_default()
    }

    pub(crate) fn carried_fiscal(&self, owner: &str, since: i64) -> Fiscal {
        let mut result = Fiscal::default();
        if let Some(rows) = self.carry.as_ref().and_then(|c| c.fiscal.get(owner)) {
            for (_, row) in rows.range((since + 1)..) {
                result.income += row.income;
                result.expense += row.expense;
                result.interest += row.interest;
                result.subsidies += row.subsidies;
                result.committed |= row.committed;
            }
        }
        result
    }

    pub(crate) fn subsidy_result(&self, firm: &str, start: i64, end: i64) -> i128 {
        self.default_account(firm)
            .map_or(0, |a| self.accounts[a.account_id].summary.subsidy.range(start..end).map(|(_, v)| v).sum())
    }

    pub(crate) fn realized_profit(&self, firm: &str) -> i128 {
        self.default_account(firm).map_or(0, |a| self.accounts[a.account_id].summary.retained)
    }

    pub(super) fn restore_carry(&mut self, c: Carry) -> io::Result<()> {
        let bad = || invalid("invalid ledger carry");
        if !(1..=MAX_AMOUNT).contains(&c.cutoff)
            || !(0..c.cutoff).contains(&c.last_minute)
            || self.budget != c.base
        {
            return Err(bad());
        }
        let mut totals = BTreeMap::<String, i128>::new();
        for (id, account) in &mut self.accounts {
            account.balance = c.balances.get(id).copied().unwrap_or_default();
            *totals.entry(account.denomination.clone()).or_default() += i128::from(account.balance);
        }
        if c.balances.keys().any(|id| !self.accounts.contains_key(id)) {
            return Err(bad());
        }
        for (bank, &liability) in &c.deposits {
            if !(1..=MAX_AMOUNT).contains(&liability)
                || !self.accounts.get(bank).is_some_and(|a| a.role == "commercial_bank")
            {
                return Err(bad());
            }
            *totals.entry(CURRENCY.into()).or_default() -= i128::from(liability);
        }
        if totals.remove(CURRENCY) != Some(i128::from(c.base)) {
            return Err(bad());
        }
        for pair in optional_map(self.regional.as_ref().and_then(|r| r.currency_budgets.as_ref()))? {
            if totals.remove(pair[0].as_str().ok_or_else(bad)?) != Some(i128::from(amount(&pair[1])?)) {
                return Err(bad());
            }
        }
        if !totals.is_empty() {
            return Err(bad());
        }
        for (id, summary) in &c.firms {
            let account = self.accounts.get_mut(id).filter(|a| a.firm_role()).ok_or_else(bad)?;
            if summary.last_dividend.is_some_and(|m| !(0..c.cutoff).contains(&m))
                || [&summary.operating, &summary.subsidy].iter().any(|rows| {
                    rows.len() > (2 * REVIEW_DAYS) as usize
                        || rows.keys().any(|d| *d < 0 || *d > c.last_minute / MINUTES_PER_DAY)
                })
            {
                return Err(bad());
            }
            account.summary = summary.clone();
        }
        for (org, (from, to, capital, minute)) in &c.partnerships {
            if org.is_empty() || !(0..c.cutoff).contains(minute) || !(1..=MAX_AMOUNT).contains(capital)
                || !self.accounts.get(from).is_some_and(|a| a.role == PERSONAL_ROLE)
                || !self.accounts.get(to).is_some_and(|a| a.firm_role()) {
                return Err(bad());
            }
        }
        if c.contributed.iter().any(|(id, n)| *n <= 0 || !self.accounts.contains_key(id))
            || c.fund_orders.iter().any(|id| !id.starts_with("organization_fund:")) {
            return Err(bad());
        }
        if c.bank_distributions.iter().any(|(id,(n,minute))| !self.is_corridor_bank(id)
            || !(1..=MAX_AMOUNT).contains(n) || !(0..c.cutoff).contains(minute)) { return Err(bad()); }
        if c.factory_bank_premiums.iter().any(|(id,n)| !self.is_corridor_bank(id) || *n <= 0 || *n > i128::from(MAX_AMOUNT)*i128::from(c.cutoff.max(1))) { return Err(bad()); }
        if c.family_fees.iter().any(|(id, n)| !self.is_corridor_bank(id) || !(1..=MAX_AMOUNT).contains(n)) {
            return Err(bad());
        }
        if c.household_migration_savings.iter().any(|(&id,p)| id==0 || !(0..c.cutoff).contains(&p.minute)
            || p.source.is_empty() || p.destination.is_empty() || p.source==p.destination || p.paid==[0;5]
            || p.paid.iter().enumerate().any(|(c,&n)|!(0..=MAX_AMOUNT).contains(&n) || n>0 &&
                [&p.source,&p.destination].into_iter().any(|m| {
                    let owner=format!("cohort:producers:{m}:{c}");
                    self.accounts.get(&format!("account:{owner}")).is_none_or(|a|a.owner!=owner || a.denomination!=CURRENCY)
                }))) {return Err(bad());}
        if c.population_fares.iter().any(|(&id,p)|id==0 || !(0..c.cutoff).contains(&p.minute)
            || p.market.is_empty() || p.carrier!=TRANSPORT_ACCOUNT && !self.is_carrier_account(&p.carrier)
            || p.paid.iter().copied().map(i128::from).sum::<i128>() > i128::from(MAX_AMOUNT)
            || !p.paid.iter().any(|&v|v>0) || p.paid.iter().enumerate().any(|(i,&v)|v<0 ||
                v>0 && self.accounts.get(&format!("account:cohort:producers:{}:{i}",p.market))
                    .is_none_or(|a|a.denomination!=CURRENCY))) { return Err(bad()); }
        if (c.reserve_cash.receipts == 0 && !c.reserve_cash.net.is_empty()) ||
            c.reserve_cash.net.iter().any(|(owner, &net)| net == 0
                || !((-(8 * i128::from(MAX_AMOUNT)))..=8 * i128::from(MAX_AMOUNT)).contains(&net)
                || !self.accounts.get(&format!("account:treasury:{owner}"))
                    .is_some_and(|a| a.role == "public_treasury" && a.denomination == CURRENCY)) {
            return Err(bad());
        }
        self.money.liabilities.clone_from(&c.deposits);
        self.producer_clearing = c.producers.clone();
        self.carry = Some(c);
        Ok(())
    }

    // The original intervening transfers are final. Only their net remains,
    // so a pre-window exception cannot be funds-tested in isolation.
    pub(super) fn replay_exception(&mut self, rows: &[Receipt<'_>]) -> io::Result<()> {
        for row in rows {
            for (id, delta) in [(row.from, -row.amount), (row.to, row.amount)] {
                let a = self
                    .accounts
                    .get_mut(id)
                    .filter(|a| row.from != row.to && a.denomination == row.currency)
                    .ok_or_else(|| invalid("invalid carried claim account"))?;
                a.balance = a.balance.checked_add(delta).ok_or_else(|| invalid("carried claim overflow"))?;
            }
        }
        Ok(())
    }

    pub(crate) fn close_history(&mut self, now: i64, mut live: Retention) -> io::Result<()> {
        use MonetaryVoucherKind::*;
        let cutoff = now - WINDOW;
        if cutoff <= self.carry.as_ref().map_or(0, |c| c.cutoff) {
            return Ok(());
        }
        let end = self.transactions.partition_point(|r| r.minute < cutoff);
        let batches = live.batches.take().filter(|p| p.cutoff == cutoff && p.end == end)
            .unwrap_or_else(|| self.expired_batches(cutoff));
        let carry = self.carry.get_or_insert_with(|| {
            let base = self.money.opening_base.unwrap_or(self.budget);
            Carry { base, balances: BTreeMap::from([(SOURCE.to_owned(), base)]), ..Default::default() }
        });
        if carry.cutoff == 0 {
            for pair in optional_map(self.regional.as_ref().and_then(|r| r.currency_budgets.as_ref()))? {
                let currency = pair[0].as_str().unwrap();
                carry.balances.insert(format!("account:scenario_currency:{currency}"), amount(&pair[1])?);
            }
        }
        live.ids.extend(self.exceptions.keys().cloned());
        for id in self.exceptions.keys() {
            let row = &self.transactions[self.transaction_indexes[id]];
            if row.reference.starts_with("formal_shipment:") {
                live.references.insert(row.reference.to_string());
            }
        }
        // If another leg of a disputed basket survives, keep the refund
        // receipt too. Otherwise a second dispute could reclaim it twice.
        for id in self.exceptions.keys() {
            if let Some((batch, _)) = id.rsplit_once(':') {
                if batch.starts_with("facility-service:") || batch.starts_with("upkeep:") {
                    for good in ["steel", "machinery", "pig_iron", "coal", "lumber"] {
                        live.ids.insert(format!("factory-refund:{batch}:{good}"));
                    }
                }
            }
        }
        let prepared = live.opening.take().filter(|p| p.previous == carry.cutoff && p.cutoff == cutoff
            && p.end == end && p.roles.iter().all(|(id, firm)| self.accounts.get(id)
                .is_some_and(|a| (a.firm_role()) == *firm)));
        let summarized = prepared.is_some();
        if let Some(prefix) = prepared {
            carry.firms = prefix.firms;
            carry.producers = prefix.producers;
        }
        use rayon::prelude::*;
        // A civic invoice remains a live claim against the four-week appropriation.
        let civic_since = now - REVIEW_DAYS * MINUTES_PER_DAY;
        let mut keep: Vec<_> = self.transactions[..end].par_iter().with_min_len(256)
            .map(|r| live.ids.contains(&*r.id) || live.references.contains(&*r.reference)
                || (r.minute > civic_since && r.id.starts_with("civic-upkeep:"))).collect();
        if let Some(regional) = &mut self.regional {
            for (id, indices) in batches.rows {
                // One private credit payment can cover independent borrowers.
                // Decide retention only now, with today's exceptions and references.
                if id.starts_with("private_credit:service:") {
                    let batch = regional.payment_batches.get_mut(&id).unwrap();
                    let ids = batch[1].as_array_mut().unwrap().iter_mut()
                        .find(|pair| pair[0] == "transactions").unwrap()[1][1].as_array_mut().unwrap();
                    let mut rows = indices.iter().copied();
                    ids.retain(|_| keep[rows.next().unwrap()]);
                    if !ids.is_empty() { continue; }
                } else if live.ids.contains(&id) || indices.iter().any(|&i| keep[i]) {
                    for i in indices { keep[i] = true; }
                    continue;
                }
                if let Some(number)=id.strip_prefix("population-ticket:") {
                    let booking=number.parse::<u64>().map_err(|_|invalid("不合法的迁籍原票号。"))?;
                    let proof=FinalPopulationFare::from_batch(booking,&indices,&self.transactions)?;
                    if carry.population_fares.contains_key(&booking) {
                        return Err(invalid("原迁籍票据不能重复封存。"));
                    }
                    carry.population_fares.insert(booking,proof);
                }
                if id.starts_with(SAVINGS_PREFIX) {
                    let booking=savings_key(&id).ok_or_else(||invalid("储蓄划款原预约号无效。"))?;
                    let proof=FinalHouseholdSavings::from_batch(booking,&indices,&self.transactions)?;
                    if carry.household_migration_savings.insert(booking,proof).is_some() {
                        return Err(invalid("同一储蓄实付不能重复归档。"));
                    }
                }
                regional.payment_batches.remove(&id);
                if id.starts_with("organization_fund:") { carry.fund_orders.insert(id); }
            }
        }
        let money = &mut self.money;
        let count = money.monetary_vouchers.partition_point(|v| v.minute < cutoff);
        for v in money.monetary_vouchers.drain(..count) {
            money.ids.remove(&v.id);
            carry.last_minute = carry.last_minute.max(v.minute);
            carry.subscriptions |= v.minute == 0
                && (v.id.starts_with("issuance:reserve_conversion:") || v.id.starts_with("issuance:opening_cash:"))
                && v.id.contains(":market_subscription:firm:market_opening_");
            let signed = if v.kind == CurrencyRetirement { -v.amount } else { v.amount };
            *carry.balances.entry(v.account).or_default() += signed;
            if v.kind == BankDepositCreation {
                *carry.deposits.entry(v.bank.unwrap()).or_default() += signed;
            } else {
                carry.base += signed;
            }
        }
        money.opening_base = (!money.monetary_vouchers.is_empty()).then_some(carry.base);
        let removed = keep.iter().filter(|&&retain| !retain).count();
        for v in &mut money.monetary_vouchers {
            v.after_payments -= removed;
        }
        let mut remap = vec![usize::MAX; self.transactions.len()];
        let mut retained = Vec::with_capacity(self.transactions.len() - removed);
        for (index, r) in self.transactions.drain(..).enumerate() {
            if index < end && r.minute >= carry.cutoff {
                carry.last_minute = carry.last_minute.max(r.minute);
            }
            if !summarized && index < end && r.minute >= carry.cutoff {
                for (id, incoming) in [(&*r.from, false), (&*r.to, true)] {
                    if self.accounts[id].firm_role() {
                        carry.firms.entry(id.into()).or_default().record(&r.receipt(), &r.kind, &r.reference, incoming);
                    }
                }
                carry.producers.record(&r.receipt(), &r.kind, &r.reference);
            }
            if index >= end || keep[index] {
                remap[index] = retained.len();
                retained.push(r);
                continue;
            }
            *carry.balances.entry(r.from.to_string()).or_default() -= r.amount;
            *carry.balances.entry(r.to.to_string()).or_default() += r.amount;
            if &*r.kind == "equity_issue" {
                if let Some(org) = r.id.strip_prefix("partnership:") {
                    carry.partnerships.insert(org.into(), (r.from.to_string(), r.to.to_string(), r.amount, r.minute));
                } else if r.id.starts_with("contribution:") {
                    *carry.contributed.entry(r.to.to_string()).or_default() += i128::from(r.amount);
                }
            }
            if r.kind.as_ref() == "fx_fee" && r.id.starts_with("family-draft-fee:")
                && self.accounts[&*r.to].role == "commercial_bank" {
                let value = carry.family_fees.entry(r.to.to_string()).or_default();
                *value = value.checked_add(r.amount).filter(|n| *n <= MAX_AMOUNT)
                    .ok_or_else(|| invalid("household exchange fees exceed denomination limit"))?;
            }
            if r.kind.as_ref() == "dividend" && r.id.starts_with("bank-dividend:") {
                if self.accounts[&*r.from].role != "commercial_bank" { return Err(invalid("invalid bank dividend source")); }
                let proof = carry.bank_distributions.entry(r.from.to_string()).or_default();
                proof.0 = proof.0.checked_add(r.amount).filter(|n| *n <= MAX_AMOUNT)
                    .ok_or_else(||invalid("bank dividend carry exceeds denomination limit"))?;
                proof.1 = proof.1.max(r.minute);
            }
            if r.kind.as_ref()=="insurance_contribution" && r.id.starts_with("mutual-premium:")
                && self.accounts[&*r.from].role=="commercial_bank" {
                let sum=carry.factory_bank_premiums.entry(r.from.to_string()).or_default();
                *sum=sum.checked_add(i128::from(r.amount)).ok_or_else(||invalid("保险累计缴费超限。"))?;
            }
            if r.id.starts_with("ocean-bill:") {
                let leg = match r.kind.as_ref() {
                    "loan_issue" => Some((r.from.as_ref(),0)),
                    "loan_repayment" => Some((r.to.as_ref(),1)),
                    "bill_discount_interest" => Some((r.to.as_ref(),2)), _ => None,
                };
                if let Some((bank,slot))=leg {
                    if self.accounts[bank].role!="commercial_bank" { return Err(invalid("海运票据对应行无效")); }
                    let row=carry.ocean_bills.entry(bank.to_owned()).or_default();
                    row[slot]=row[slot].checked_add(i128::from(r.amount)).ok_or_else(||invalid("海运票据累计金额超限"))?;
                }
            }
            carry.reserve_cash.record(&r, &self.accounts)?;
            carry.record_fiscal(&r, &self.accounts)?;
            self.transaction_indexes.remove(&*r.id);
        }
        carry.cutoff = cutoff;
        for rows in carry.fiscal.values_mut() {
            rows.retain(|&m, _| m > now - REVIEW_DAYS * MINUTES_PER_DAY);
        }
        self.transactions = retained;
        // Preserve both account order and receipt order without re-searching
        // three string-keyed maps for every surviving transaction.
        let accounts = &mut self.accounts;
        let indexes = &mut self.transaction_indexes;
        rayon::join(
            || for i in indexes.values_mut() { *i = remap[*i]; },
            || for a in accounts.values_mut() {
                a.receipts.retain_mut(|i| {
                    *i = remap[*i];
                    *i != usize::MAX
                });
            },
        );
        Ok(())
    }
}

impl Carry {
    fn record_fiscal(&mut self, r: &PostedReceipt, accounts: &BTreeMap<String, Account>) -> io::Result<()> {
        for (id, incoming) in [(&*r.from, false), (&*r.to, true)] {
            let a = &accounts[id];
            if a.role != "public_treasury" {
                continue;
            }
            let row = self.fiscal.entry(a.owner.clone()).or_default().entry(r.minute).or_default();
            if incoming {
                if matches!(&*r.kind, "market_levy" | "import_duty") {
                    row.income += r.amount;
                }
            } else {
                row.expense += r.amount;
                if &*r.kind == "bond_interest" {
                    row.interest += r.amount;
                }
                if &*r.kind == "production_subsidy" {
                    row.subsidies += r.amount;
                }
                row.committed |= r.id.starts_with("public_rations:")
                    || r.id.starts_with("public_stock:")
                    || &*r.kind == "bank_rescue";
                if r.id.starts_with("public_stock:") {
                    let good = r.id.rsplit(':').next().unwrap();
                    let mut fields = r.reference.splitn(4, ':');
                    let milli = fields.nth(1).and_then(|v| v.parse::<i64>().ok())
                        .filter(|n| (1..=MAX_AMOUNT).contains(n)).ok_or_else(|| invalid("invalid public stock purchase"))?;
                    let center = fields.nth(1).filter(|v| v.starts_with("market:center:"));
                    let balance = match (good, center) {
                        ("small_arms" | "ammunition", Some(place)) => self.armories.entry(a.owner.clone())
                            .or_default().entry(good.into()).or_default().entry(place.into()).or_default(),
                        _ => self.stores.entry(a.owner.clone()).or_default().entry(good.into()).or_default(),
                    };
                    *balance = balance.checked_add(milli).ok_or_else(|| invalid("public stock receipts overflow"))?;
                }
            }
        }
        Ok(())
    }
}

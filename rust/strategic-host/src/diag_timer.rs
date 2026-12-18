const LABELS: [&str; 63] = ["advance_migrated_domains", "prepare_hour", "settle_day", "settle_death_with_roll", "settle_transport_arrivals", "settle_market_orders", "place_restock_bids", "clear_offers", "aggregate_offers", "inbound_by", "match_quotes", "quote_stock", "approve_buyers", "spot_cash_shortfall", "ship_legacy", "dispatch_order", "settle_transport", "validate_arrival_duties", "validate_transport", "settle_dispatch", "import_duties", "customs_shares", "assess_arrivals", "book_arrival_duty", "settle_customs", "settle_freight", "close_receipts", "checkout_cargo", "checkout_counter", "checkout_frozen", "checkout_invoice", "lock_destination_order", "settle_destination_order", "lock_import_duty", "settle_import_duty", "held_import_duty", "reserve_checked", "commit_batch", "batch_payment", "expired_batches", "prepare_receipt_history", "ledger_close", "settle_arbitrage_with", "merchant_quote", "book_arbitrage", "freight_merchants", "sweep_estate_receipts", "fund_inherited_coupons", "settle_estate", "review_ai_day", "settle_factory_shifts", "finish_resident_settlement", "settle_population_day", "freight_bid_at", "quote_service_from_origin", "preapprove_queue", "parallel_limits", "parallel_routes", "serial_auction", "merchant_rebudget", "merchant_requote", "ledger_keep", "ledger_compact"];

use std::{cell::Cell,time::Instant};
const N: usize = LABELS.len();
#[derive(Clone, Copy)]
struct Row { calls:u64, work:u64, inc:u64, exc:u64 }
const ZERO:Row=Row{calls:0,work:0,inc:0,exc:0};
thread_local!{
    static ROWS:[Cell<Row>; N] = const { [const {Cell::new(ZERO)}; N] };
    static CHILD:Cell<u64> = const { Cell::new(0) };
    static DEPTH:Cell<usize> = const { Cell::new(0) };
}
pub(crate) struct Guard{begin:Instant, old:u64, index:usize, work:usize}
#[inline(always)]
pub(crate) fn scope(index:usize,work:usize)->Guard{
    let depth=DEPTH.get();
    if index==0 && depth==0 { CHILD.set(0); }
    DEPTH.set(depth+1);
    let old=CHILD.replace(0);
    Guard{old,index,work,begin:Instant::now()}
}
impl Drop for Guard{
    #[inline(always)]
    fn drop(&mut self){
        let elapsed=self.begin.elapsed().as_nanos() as u64;
        let nested=CHILD.replace(self.old+elapsed);
        DEPTH.set(DEPTH.get()-1);
        ROWS.with(|rows|{
            let dest=&rows[self.index];
            let mut row=dest.get();
            row.calls+=1;
            row.work+=self.work as u64;
            row.inc+=elapsed;
            row.exc+=elapsed.saturating_sub(nested);
            dest.set(row);
        });
    }
}
pub(crate) fn flush(day:u32){
    use std::io::Write;
    assert_eq!(DEPTH.get(),0,"timing called in live measurement");
    let mut path=std::path::PathBuf::from(std::env::var_os("WWO_P73_SCRATCH").expect("WWO_P73_SCRATCH"));
    path.push("timing.csv");
    let mut out=std::io::BufWriter::new(std::fs::OpenOptions::new().create(true).append(true).open(&path).unwrap());
    if out.get_ref().metadata().unwrap().len()==0{ writeln!(out,"day,section,calls,work,inclusive_ns,exclusive_ns").unwrap(); }
    ROWS.with(|rows|{
        for (i,cell) in rows.iter().enumerate(){
            let r=cell.replace(ZERO);
            writeln!(out,"{},{},{},{},{},{}",day,LABELS[i],r.calls,r.work,r.inc,r.exc).unwrap();
        }
    });
    out.flush().unwrap();
    CHILD.set(0);
}

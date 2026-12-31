// The two income columns overlap. The public purchases are a weekly
// equivalent of the previous four-week municipal appropriation. None
// of the three is a national total or an estimate for unreported places.
use super::*;

pub(super) const TOPIC:&str="national_income_accounting";

pub(super) struct Account {
    residents:i128,
    background:i128,
    industry:i128,
    household:i128,
    public:i128,
    incoming:i128,
    outgoing:i128,
}

impl Account {
    pub(super) fn priority(&self)->i128 {
        // Cents per 1000 residents. Discount household receipts by at most
        // 10% for exposure to one sector. Transfers never enter production.
        let exposed=self.household-self.industry/10;
        exposed*1000/self.background+self.public*1000/(4*self.residents)
    }
}

impl InitialWorld {
    // Caller has already checked the common unit, fiscal jurisdiction,
    // population coverage and a paid consumption sample at this centre.
    pub(super) fn income_return(&self,owner:&str,center:&str,transfers:bool)->Option<Account>{
        let node=self.administrative_market_book()?.nodes.get(center)?;
        let local=self.macro_economy.local.get(center)?;
        let now=self.clock.snapshot().total_minutes;
        let (industry,household)=local.settled_household_earnings(now)?;
        let municipal=local.civic_upkeep.get(owner)?;
        let mut row=Account{residents:i128::from(node.population.residents),background:i128::from(node.population.background),industry,household,
            public:i128::from(municipal.paid_centimes),incoming:0,outgoing:0};
        if row.background==0 || row.background>row.residents || row.public<=0{return None;}
        if transfers {
            for c in 0..5 {
                let wallet=self.ledger.default_account(&format!("cohort:producers:{center}:{c}"))?;
                for r in self.ledger.account_receipts(&wallet).take_while(|r|r.minute>now-crate::formal_ledger::WINDOW) {
                    if r.minute>now || r.kind!="fx_principal" || !r.id.starts_with("family-draft-net:"){continue;}
                    if r.incoming {row.incoming+=i128::from(r.amount);}else{row.outgoing+=i128::from(r.amount);}
                }
            }
        }
        Some(row)
    }

    pub(super) fn rank_income_returns(&self,groups:&mut BTreeMap<u8,Vec<(i128,usize)>>,
        loads:&mut [(String,[i64;5],[i64;4],u128)]) {
        for rows in groups.values_mut(){
            rows.sort_unstable();
            for (&(low,i),&(high,j)) in rows.iter().zip(rows.iter().rev()).take(rows.len()/2){
                if high<=low {continue;}
                // At most one tenth of the smaller funded offer. Keep
                // missing returns out of both sides of the comparison.
                let bp=((high-low)*1000/high) as u128;
                let step=loads[i].3.min(loads[j].3)*bp/10_000;
                loads[i].3+=step;
                loads[j].3-=step;
            }
        }
    }

    pub(in crate::formal_bootstrap) fn income_report(&self,owner:&str,out:&mut crate::formal_bootstrap::tech::Adoption<'_>){
        let day=self.clock.current_day();
        if !out.has(TOPIC) || !self.technology_known_by(owner,TOPIC,day-1){return;}
        let Some(book)=self.administrative_market_book() else{return};
        let mut groups=BTreeMap::new();
        for (center,node) in &book.nodes {
            if !self.macro_economy.local.get(center).is_some_and(|m|m.civic_upkeep.contains_key(owner)){continue;}
            let Some((payer,band,_))=self.survey_sample(center,day) else{continue};
            if payer!=owner {continue;}
            let Some(a)=self.income_return(owner,center,true) else{continue};
            let v=groups.entry((&node.unit,band)).or_insert([0i128;6]);
            for (n,delta) in v.iter_mut().zip([1,a.household,a.industry,a.public,a.incoming,a.outgoing]){*n+=delta;}
        }
        let mut reports=Vec::new();
        for ((unit,band),[n,house,industrial,public,receive,send]) in groups {
            if n<2 {continue;}
            reports.push(format!("{unit} · 城镇档{} · {n}处 · 七日居民分户账劳动与经营实收（不含具名个人工资） {house} 分（含工矿工坊工资 {industrial} 分），上轮市政采购周均 {} 分，另列分户账家庭汇入 {receive} 分、汇出 {send} 分",band+1,public/4));
        }
        if !reports.is_empty(){out.installed(TOPIC,day,"已报同档地区，缺报留空。比较时分户收入按非具名居民，市政采购按全体居民折算",reports.join("；"));}
    }
}

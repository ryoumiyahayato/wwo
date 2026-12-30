//! Immutable booking terms and the survivor-only side of the daily population commit.
use super::*;

// This is the savings issuer's decision at booking (or a provable legacy
// import), not a property inferred from a paid ticket or today's wallet.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
enum SavingsPosting { HouseholdLedger, MarketMirror }

#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct SavingsBasis {
    source_market: String,
    destination_market: String,
    posting: SavingsPosting,
}

impl SavingsBasis {
    fn from_funds(funds: &MigrationFunds) -> Self {
        Self {
            source_market: funds.source_market.clone(),
            destination_market: funds.destination_market.clone(),
            posting: if funds.ledger_backed { SavingsPosting::HouseholdLedger }
                else { SavingsPosting::MarketMirror },
        }
    }

    fn agrees(&self, funds: &MigrationFunds) -> bool {
        self.source_market == funds.source_market
            && self.destination_market == funds.destination_market
            && (self.posting == SavingsPosting::HouseholdLedger) == funds.ledger_backed
    }
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct MigrationOriginal {
    pub(super) contract_load: u32,
    pub(super) classes: [u64; 5],
    pub(super) net_cash: [f64; 5],
    // Optional for decoding old candidates only. A v3 row never lacks this.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    savings_basis: Option<SavingsBasis>,
}

impl MigrationOriginal {
    pub(super) fn from_funds(funds: &MigrationFunds, members: u32) -> Result<Self, String> {
        survivor_finance::validate_principal(funds, members)?;
        Ok(Self { contract_load: members, classes: funds.classes, net_cash: funds.cash,
            savings_basis: Some(SavingsBasis::from_funds(funds)) })
    }
}

impl Migration {
    // No fallback to L on new journeys. Missing metadata is only legal during
    // legacy admission, before the existing contract is sealed exactly once.
    pub(super) fn contract_load(&self) -> u32 {
        self.original.as_ref().map_or(self.members, |o| o.contract_load)
    }

    pub(super) fn verified_savings_basis(&self) -> Result<(bool, &str, &str, [f64; 5]), String> {
        survivor_finance::validate_survivors(self)?;
        let original = self.original.as_ref().ok_or("缺少原始储蓄清单。")?;
        let basis = original.savings_basis.as_ref().ok_or("缺少原始储蓄记账属性。")?;
        Ok((basis.posting == SavingsPosting::HouseholdLedger, &basis.source_market,
            &basis.destination_market, original.net_cash))
    }

    pub(super) fn savings_basis_matches(&self, funds: &MigrationFunds) -> bool {
        self.original.as_ref().and_then(|o| o.savings_basis.as_ref())
            .is_some_and(|b| b.agrees(funds))
    }

    pub(super) fn original_funds(&self) -> Option<MigrationFunds> {
        let original = self.original.as_ref()?;
        let mut funds = self.funds.clone()?;
        funds.classes = original.classes;
        funds.cash = original.net_cash;
        Some(funds)
    }

    fn capture_original(&mut self) -> Result<(), String> {
        if self.original.is_some() { return Err("旧票带有不应存在的新格式原始清单。".into()); }
        let funds = self.funds.as_ref().ok_or("缺少已核实的旧迁移资金记录。")?;
        self.original = Some(MigrationOriginal::from_funds(funds, self.members)?);
        survivor_finance::initialize_survivor_hold(self)
    }
}

pub(in crate::formal_bootstrap) struct PreparedVitalLoss {
    key: String,
    updated: Migration,
    extinct: Option<super::p114_transport::ExtinctTransition>,
}

impl InitialWorld {
    pub(in crate::formal_bootstrap) fn migration_vital_has_class_evidence(&self, key: &str) -> bool {
        self.migration.pending.get(key).is_some_and(|row| row.ticket.is_some())
    }

    // No global scan: the existing admission rule has at most one batch in a
    // pool, but the population allocator uses batch boundaries, never a second
    // mortality rate. A shared cohort identifier does not merge origin pools.
    pub(in crate::formal_bootstrap) fn migration_vital_batches(&self, source: &str)
        -> io::Result<Vec<(String, Option<CohortId>, [u64; 5])>>
    {
        let Some(row) = self.migration.pending.get(source) else { return Ok(Vec::new()); };
        survivor_finance::validate_survivors(row).map_err(invalid)?;
        if row.members == 0 { return Err(invalid("已全灭的旅客未从迁籍表转入运输结案。")); }
        let classes = row.funds.as_ref().expect("validated live classes").classes;
        Ok(vec![(source.to_owned(), row.cohort.clone(), classes)])
    }

    pub(in crate::formal_bootstrap) fn prepare_migration_vital_losses(&self, key: &str,
        expected: [u64; 5], losses: [u64; 5]) -> io::Result<PreparedVitalLoss>
    {
        let row = self.migration.pending.get(key).ok_or_else(|| invalid("人口日结引用了不存在的迁移批次。"))?;
        if row.funds.as_ref().map(|f| f.classes) != Some(expected) || losses == [0; 5] {
            return Err(invalid("人口日结的旅客基数或减员记录不符。"));
        }
        let mut left = [0; 5];
        for c in 0..5 {
            left[c] = expected[c].checked_sub(losses[c]).ok_or_else(|| invalid("旅客减员超过本阶类存活人数。"))?;
        }
        let mut updated = row.clone();
        survivor_finance::apply_survivors(&mut updated, left).map_err(invalid)?;
        let extinct = if updated.members == 0 { Some(self.prepare_extinct_migration(key, &updated)?) } else { None };
        Ok(PreparedVitalLoss { key: key.to_owned(), updated, extinct })
    }

    pub(in crate::formal_bootstrap) fn commit_migration_vital_losses(&mut self, change: PreparedVitalLoss) {
        let PreparedVitalLoss { key, updated, extinct } = change;
        if let Some(action) = extinct {
            self.commit_extinct_migration(key, action);
        } else {
            *self.migration.pending.get_mut(&key).expect("preflight kept batch") = updated;
        }
        self.migration.revision = self.migration.revision.wrapping_add(1);
    }

    // Only for the old, independently selected wire generation. Its boolean
    // encoded true explicitly but normally omitted false. Once an old market
    // has joined the ledger, absence + integral original P is ambiguous:
    // reject, do not silently choose either wallet. A genuinely fractional
    // original P could never have been issued by the integer ledger. The
    // production checkout upgrades unpaid_income to Some, never back to None.
    pub(in crate::formal_bootstrap) fn admit_pre_v3_savings(
        &mut self, saved_markets: Option<&BTreeMap<String, crate::formal_macro::LocalMarket>>,
    ) -> io::Result<()> {
        for row in self.migration.pending.values_mut() {
            let Some(funds) = row.funds.as_ref() else { continue; }; // original no-wallet import below
            // Use the input slot, not the opening/candidate market book. Its
            // full restore_local validation still must pass before publication.
            let accounts = saved_markets.and_then(|local| local.get(&funds.source_market))
                .and_then(|m| m.class_accounts.as_ref())
                .ok_or_else(|| invalid("旧迁移储蓄的原市场账户不存在。"))?;
            let now_posted = accounts.iter().all(|a| a.unpaid_income.is_some());
            let principal = row.original.as_ref().map_or(funds.cash, |o| o.net_cash);
            if funds.ledger_backed && !now_posted || !funds.ledger_backed && now_posted
                && !principal.iter().any(|p| p.is_finite() && p.fract() != 0.) {
                return Err(invalid("旧档缺乏可区分的原始储蓄记账证据；禁止根据票款、现余额或整数本金补造。"));
            }
            if let Some(original) = row.original.as_mut() {
                if original.savings_basis.is_some() {
                    return Err(invalid("旧版迁移档不能包含新版储蓄见证。"));
                }
                original.savings_basis = Some(SavingsBasis::from_funds(funds));
            }
        }
        Ok(())
    }

    pub(in crate::formal_bootstrap) fn preflight_p114_migrations(&self, strict: bool) -> io::Result<()> {
        for row in self.migration.pending.values() {
            if strict {
                if row.original.is_none() || row.funds.is_none() {
                    return Err(invalid("新档缺少迁移原单或当前冻结清单。"));
                }
                survivor_finance::validate_survivors(row).map_err(invalid)?;
            } else if row.original.is_some() || row.members == 0 || row.ticket.is_some() && row.funds.is_none() {
                return Err(invalid("旧档的购票凭据和迁移清单矛盾。"));
            }
        }
        Ok(())
    }

    pub(in crate::formal_bootstrap) fn prepare_p114_migration_restore(&mut self, strict: bool) -> io::Result<()> {
        for row in self.migration.pending.values_mut() {
            if !strict {
                if self.transport.plan(row.reservation).map(|p| p.load_units()) != Some(row.members) {
                    return Err(invalid("无法从原运输合同确认旧迁移人数。"));
                }
                row.capture_original().map_err(invalid)?;
            }
            survivor_finance::validate_survivors(row).map_err(invalid)?;
        }
        Ok(())
    }
}

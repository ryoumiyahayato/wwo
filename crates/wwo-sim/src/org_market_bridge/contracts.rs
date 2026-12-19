use super::*;

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SupplyContract {
    pub id: String,
    pub seller: OrganizationId,
    pub buyer: OrganizationId,
    pub commodity: CommodityId,
    pub currency: CurrencyId,
    /// Integer stock units per dispatch and minor currency units per stock unit.
    pub units: Amount,
    pub unit_price: Amount,
    pub period_days: Day,
    pub first_due: Day,
    /// Per breaching party, bounded by that party's pre-settlement cash.
    pub late_penalty: Amount,
    /// Absolute organization credit points per missed dispatch.
    pub credit_penalty: u8,
}

impl SupplyContract {
    fn price(&self) -> Result<Amount, Error> {
        self.units
            .checked_mul(self.unit_price)
            .ok_or(Error::Overflow)
    }

    fn check(&self, books: &BTreeMap<OrganizationId, OrganizationBooks>) -> Result<(), Error> {
        if [&self.id, &self.seller, &self.buyer, &self.currency]
            .iter()
            .any(|k| !id(k))
        {
            return Err(Error::InvalidId);
        }
        if self.seller == self.buyer
            || self.units == 0
            || self.unit_price == 0
            || self.period_days == 0
            || self.late_penalty == 0
            || !(1..=CREDIT_AT_OPEN).contains(&self.credit_penalty)
        {
            return Err(Error::BadTerms);
        }
        if !books.contains_key(&self.seller) || !books.contains_key(&self.buyer) {
            return Err(Error::UnknownOrganization);
        }
        if !standard_commodities().contains(&self.commodity) {
            return Err(Error::UnknownCommodity);
        }
        self.price()?;
        Ok(())
    }
}

/// The host authenticates these organization assents. They bind all terms,
/// not merely the contract ID. Ordered or reversed signatures mean the same.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ContractAssent {
    pub organization: OrganizationId,
    pub terms: SupplyContract,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(tag = "outcome", rename_all = "snake_case")]
pub enum SupplyOutcome {
    Delivered {
        units: Amount,
        paid_by_buyer: Amount,
    },
    Default {
        seller_short: bool,
        buyer_short: bool,
        paid_by_seller: Amount,
        paid_by_buyer: Amount,
        seller_credit_debit: u8,
        buyer_credit_debit: u8,
    },
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ContractReceipt {
    pub contract: String,
    pub day: Day,
    pub outcome: SupplyOutcome,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct ContractState {
    terms: SupplyContract,
    signed_at: Day,
    next_due: Option<Day>,
    receipts: BTreeMap<Day, ContractReceipt>,
}

impl OrganizationMarketBridge {
    /// Returns false for an exact replay. Does not debit a deposit or reserve
    /// stock. Renewals are distinct, separately signed contract IDs.
    pub fn sign_supply(
        &mut self,
        terms: SupplyContract,
        assents: &[ContractAssent; 2],
    ) -> Result<bool, Error> {
        terms.check(&self.books)?;
        let actual = BTreeSet::from([&assents[0].organization, &assents[1].organization]);
        if actual != BTreeSet::from([&terms.seller, &terms.buyer])
            || assents.iter().any(|s| s.terms != terms)
        {
            return Err(Error::BadAssent);
        }
        if let Some(old) = self.contracts.get(&terms.id) {
            return if old.terms == terms {
                Ok(false)
            } else {
                Err(Error::Conflict)
            };
        }
        if terms.first_due <= self.day {
            return Err(Error::BadDay);
        }
        self.contracts.insert(
            terms.id.clone(),
            ContractState {
                next_due: Some(terms.first_due),
                terms,
                signed_at: self.day,
                receipts: BTreeMap::new(),
            },
        );
        Ok(true)
    }

    pub fn contract(&self, contract: &str) -> Option<&SupplyContract> {
        self.contracts.get(contract).map(|c| &c.terms)
    }

    pub fn next_due(&self, contract: &str) -> Option<Day> {
        self.contracts.get(contract).and_then(|c| c.next_due)
    }

    pub fn supply_receipt(&self, contract: &str, day: Day) -> Option<&ContractReceipt> {
        self.contracts
            .get(contract)
            .and_then(|c| c.receipts.get(&day))
    }

    /// Advance exactly one day; contract dispatch happens before the host's
    /// public clearing. No order book is consulted. A repeated current day
    /// returns no fresh postings; historical receipts remain queryable.
    /// Equal-day contracts compete by stable contract ID. Check the day's
    /// proposals on affected accounts only before committing any posting.
    pub fn open_day(&mut self, day: Day) -> Result<Vec<ContractReceipt>, Error> {
        if day == self.day {
            return Ok(Vec::new());
        }
        if self.day.checked_add(1) != Some(day) {
            return Err(Error::BadDay);
        }
        let mut touched: BTreeMap<OrganizationId, OrganizationBooks> = BTreeMap::new();
        let mut receipts = Vec::new();
        for (key, c) in &self.contracts {
            if c.next_due != Some(day) {
                continue;
            }
            let s = &c.terms.seller;
            let b = &c.terms.buyer;
            let mut seller = touched.remove(s).unwrap_or_else(|| self.books[s].clone());
            let mut buyer = touched.remove(b).unwrap_or_else(|| self.books[b].clone());
            let outcome = execute(&c.terms, &mut seller, &mut buyer)?;
            touched.insert(s.clone(), seller);
            touched.insert(b.clone(), buyer);
            receipts.push(ContractReceipt {
                contract: key.clone(),
                day,
                outcome,
            });
        }
        for r in &receipts {
            let c = self
                .contracts
                .get_mut(&r.contract)
                .expect("a known due contract");
            c.receipts.insert(day, r.clone());
            c.next_due = day.checked_add(c.terms.period_days);
        }
        self.books.extend(touched);
        self.day = day;
        Ok(receipts)
    }
}

fn execute(
    c: &SupplyContract,
    seller: &mut OrganizationBooks,
    buyer: &mut OrganizationBooks,
) -> Result<SupplyOutcome, Error> {
    let invoice = c.price()?;
    let seller_stock = seller.stock(&c.commodity);
    let seller_short = seller_stock < c.units;
    let buyer_short = buyer.cash(&c.currency) < invoice;
    if !seller_short && !buyer_short {
        let buyer_stock = buyer
            .stock(&c.commodity)
            .checked_add(c.units)
            .ok_or(Error::Overflow)?;
        transfer_between(buyer, seller, &c.currency, invoice)?;
        seller
            .stock
            .insert(c.commodity.clone(), seller_stock - c.units);
        buyer.stock.insert(c.commodity.clone(), buyer_stock);
        return Ok(SupplyOutcome::Delivered {
            units: c.units,
            paid_by_buyer: invoice,
        });
    }
    // When both sides breach, cap each debit on their own prior cash. Newly
    // collected damages cannot fund the other half of this same settlement.
    let s = seller.cash(&c.currency);
    let b = buyer.cash(&c.currency);
    let from_seller = if seller_short {
        s.min(c.late_penalty)
    } else {
        0
    };
    let from_buyer = if buyer_short {
        b.min(c.late_penalty)
    } else {
        0
    };
    let seller_after = (s - from_seller)
        .checked_add(from_buyer)
        .ok_or(Error::Overflow)?;
    let buyer_after = (b - from_buyer)
        .checked_add(from_seller)
        .ok_or(Error::Overflow)?;
    if from_seller != 0 || from_buyer != 0 {
        seller.cash.insert(c.currency.clone(), seller_after);
        buyer.cash.insert(c.currency.clone(), buyer_after);
    }
    let seller_debit = if seller_short {
        seller.credit.min(c.credit_penalty)
    } else {
        0
    };
    let buyer_debit = if buyer_short {
        buyer.credit.min(c.credit_penalty)
    } else {
        0
    };
    seller.credit -= seller_debit;
    buyer.credit -= buyer_debit;
    Ok(SupplyOutcome::Default {
        seller_short,
        buyer_short,
        paid_by_seller: from_seller,
        paid_by_buyer: from_buyer,
        seller_credit_debit: seller_debit,
        buyer_credit_debit: buyer_debit,
    })
}

impl ContractState {
    pub(super) fn validate(
        &self,
        key: &str,
        day: Day,
        books: &BTreeMap<OrganizationId, OrganizationBooks>,
    ) -> Result<(), Error> {
        let c = &self.terms;
        c.check(books).map_err(|_| Error::BadSave)?;
        if key != c.id || self.signed_at > day || c.first_due <= self.signed_at {
            return Err(Error::BadSave);
        }
        let mut due = Some(c.first_due);
        for (d, r) in &self.receipts {
            if due != Some(*d) || *d > day || r.day != *d || r.contract != key {
                return Err(Error::BadSave);
            }
            match r.outcome {
                SupplyOutcome::Delivered {
                    units,
                    paid_by_buyer,
                } if units == c.units
                    && paid_by_buyer == c.price().map_err(|_| Error::BadSave)? => {}
                SupplyOutcome::Default {
                    seller_short,
                    buyer_short,
                    paid_by_seller,
                    paid_by_buyer,
                    seller_credit_debit,
                    buyer_credit_debit,
                } if (seller_short || buyer_short)
                    && (seller_short || (paid_by_seller == 0 && seller_credit_debit == 0))
                    && (buyer_short || (paid_by_buyer == 0 && buyer_credit_debit == 0))
                    && paid_by_seller <= c.late_penalty
                    && paid_by_buyer <= c.late_penalty
                    && seller_credit_debit <= c.credit_penalty
                    && buyer_credit_debit <= c.credit_penalty => {}
                _ => return Err(Error::BadSave),
            }
            due = d.checked_add(c.period_days);
        }
        if due != self.next_due || due.is_some_and(|d| d <= day) {
            return Err(Error::BadSave);
        }
        Ok(())
    }
}

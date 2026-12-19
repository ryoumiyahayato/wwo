use super::*;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AssetKind {
    Railway,
    Fleet,
    Warehouse,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LogisticsFeeKind {
    Freight,
    Storage,
}

impl AssetKind {
    fn billable(self, fee: LogisticsFeeKind) -> bool {
        match (self, fee) {
            (Self::Railway | Self::Fleet, LogisticsFeeKind::Freight) => true,
            (Self::Warehouse, LogisticsFeeKind::Storage) => true,
            _ => false,
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LogisticsAsset {
    pub id: String,
    pub owner: OrganizationId,
    pub kind: AssetKind,
}

/// An authenticated actual service, from the host's freight or warehouse
/// journal. A service instance may bill one line per asset (one distinct leg
/// or warehouse stay per instance). Renaming a voucher cannot bill it twice.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ServiceFeeVoucher {
    pub id: String,
    pub service: String,
    pub asset: String,
    pub kind: LogisticsFeeKind,
    pub payer: OrganizationId,
    pub provider: OrganizationId,
    pub currency: CurrencyId,
    pub amount: Amount,
    pub incurred_on: Day,
}

impl ServiceFeeVoucher {
    fn check(&self, books: &BTreeMap<OrganizationId, OrganizationBooks>) -> Result<(), Error> {
        if [
            &self.id,
            &self.service,
            &self.asset,
            &self.payer,
            &self.provider,
            &self.currency,
        ]
        .iter()
        .any(|v| !id(v))
            || self.amount == 0
            || self.payer == self.provider
        {
            return Err(Error::BadVoucher);
        }
        if !books.contains_key(&self.payer) || !books.contains_key(&self.provider) {
            return Err(Error::UnknownOrganization);
        }
        Ok(())
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LogisticsFeeReceipt {
    pub voucher: ServiceFeeVoucher,
    pub settled_on: Day,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct FeeEntry {
    voucher: ServiceFeeVoucher,
    settled_on: Option<Day>,
}

#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LogisticsFeeLedger {
    assets: BTreeMap<String, LogisticsAsset>,
    entries: BTreeMap<String, FeeEntry>,
    /// Service ID -> asset ID -> voucher ID. Validated against entries on load.
    service_lines: BTreeMap<String, BTreeMap<String, String>>,
}

impl LogisticsFeeLedger {
    pub fn asset(&self, id: &str) -> Option<&LogisticsAsset> {
        self.assets.get(id)
    }

    pub fn voucher(&self, id: &str) -> Option<&ServiceFeeVoucher> {
        self.entries.get(id).map(|e| &e.voucher)
    }

    pub fn receipt(&self, id: &str) -> Option<LogisticsFeeReceipt> {
        self.entries.get(id).and_then(|e| {
            e.settled_on.map(|settled_on| LogisticsFeeReceipt {
                voucher: e.voucher.clone(),
                settled_on,
            })
        })
    }

    pub(super) fn validate(
        &self,
        day: Day,
        books: &BTreeMap<OrganizationId, OrganizationBooks>,
    ) -> Result<(), Error> {
        for (key, a) in &self.assets {
            if key != &a.id || !id(key) || !books.contains_key(&a.owner) {
                return Err(Error::BadSave);
            }
        }
        let mut seen = BTreeMap::<String, BTreeMap<String, String>>::new();
        for (key, entry) in &self.entries {
            let v = &entry.voucher;
            v.check(books).map_err(|_| Error::BadSave)?;
            let asset = self.assets.get(&v.asset).ok_or(Error::BadSave)?;
            if key != &v.id
                || !asset.kind.billable(v.kind)
                || v.incurred_on > day
                || entry
                    .settled_on
                    .is_some_and(|d| d < v.incurred_on || d > day)
                || seen
                    .entry(v.service.clone())
                    .or_default()
                    .insert(v.asset.clone(), key.clone())
                    .is_some()
            {
                return Err(Error::BadSave);
            }
        }
        if seen != self.service_lines {
            return Err(Error::BadSave);
        }
        Ok(())
    }
}

impl OrganizationMarketBridge {
    pub fn register_asset(&mut self, asset: LogisticsAsset) -> Result<bool, Error> {
        if !id(&asset.id) || !id(&asset.owner) {
            return Err(Error::InvalidId);
        }
        if !self.books.contains_key(&asset.owner) {
            return Err(Error::UnknownOrganization);
        }
        if let Some(old) = self.logistics.assets.get(&asset.id) {
            return if old == &asset {
                Ok(false)
            } else {
                Err(Error::Conflict)
            };
        }
        self.logistics.assets.insert(asset.id.clone(), asset);
        Ok(true)
    }

    /// Apply an authoritative host title change after recording earlier
    /// completed services. A transfer never changes an existing voucher.
    pub fn update_asset_owner(
        &mut self,
        asset: &str,
        current_owner: &str,
        new_owner: &str,
    ) -> Result<(), Error> {
        if !self.books.contains_key(new_owner) {
            return Err(Error::UnknownOrganization);
        }
        let a = self
            .logistics
            .assets
            .get_mut(asset)
            .ok_or(Error::UnknownAsset)?;
        if a.owner != current_owner {
            return Err(Error::Conflict);
        }
        a.owner = new_owner.to_owned();
        Ok(())
    }

    /// Record a just-completed freight leg or a completed warehouse stay. The
    /// provider must be the asset's current recorded owner. Delayed *payment*
    /// is allowed; backdating a new bill to a different owner is not.
    pub fn record_fee(&mut self, voucher: ServiceFeeVoucher) -> Result<bool, Error> {
        if let Some(old) = self.logistics.entries.get(&voucher.id) {
            return if old.voucher == voucher {
                Ok(false)
            } else {
                Err(Error::Conflict)
            };
        }
        voucher.check(&self.books)?;
        if voucher.incurred_on != self.day {
            return Err(Error::BadDay);
        }
        let asset = self
            .logistics
            .assets
            .get(&voucher.asset)
            .ok_or(Error::UnknownAsset)?;
        if voucher.provider != asset.owner || !asset.kind.billable(voucher.kind) {
            return Err(Error::BadVoucher);
        }
        let lines = self
            .logistics
            .service_lines
            .entry(voucher.service.clone())
            .or_default();
        if lines.contains_key(&voucher.asset) {
            return Err(Error::Conflict);
        }
        lines.insert(voucher.asset.clone(), voucher.id.clone());
        self.logistics.entries.insert(
            voucher.id.clone(),
            FeeEntry {
                voucher,
                settled_on: None,
            },
        );
        Ok(true)
    }

    /// Transfer existing funds exactly once. A short payer leaves the invoice
    /// pending with no negative cash, receipt, conversion or partial posting.
    /// A successful replay returns the original receipt and no new debit.
    pub fn pay_fee(&mut self, id: &str) -> Result<(LogisticsFeeReceipt, bool), Error> {
        let entry = self
            .logistics
            .entries
            .get_mut(id)
            .ok_or(Error::UnknownVoucher)?;
        let v = &entry.voucher;
        if let Some(settled_on) = entry.settled_on {
            return Ok((
                LogisticsFeeReceipt {
                    voucher: v.clone(),
                    settled_on,
                },
                false,
            ));
        }
        let mut payer = self.books[&v.payer].clone();
        let mut provider = self.books[&v.provider].clone();
        transfer_between(&mut payer, &mut provider, &v.currency, v.amount)?;
        self.books.insert(v.payer.clone(), payer);
        self.books.insert(v.provider.clone(), provider);
        entry.settled_on = Some(self.day);
        Ok((
            LogisticsFeeReceipt {
                voucher: v.clone(),
                settled_on: self.day,
            },
            true,
        ))
    }
}

//! Compact, reversible forms of background payroll. Never shorten the receipt window here:
//! row positions are part of the settlement proof. Readers accept the original WWOB data.
use super::{PrivatePayment, Shares, GROUPS};
use serde::{de::Error as _, ser::Error as _, Deserialize, Deserializer, Serialize, Serializer};
use std::collections::BTreeMap;

pub(super) fn is_zero(v: &Shares) -> bool { *v == [0; GROUPS] }

pub(super) mod shares {
    use super::*;

    pub(in super::super) fn serialize<S: Serializer>(v: &Shares, s: S) -> Result<S::Ok, S::Error> {
        let mut present = v.iter().copied().enumerate().filter(|(_, n)| *n != 0);
        match (present.next(), present.next()) {
            (None, _) => ().serialize(s),
            (Some((i, amount)), None) => (i, amount).serialize(s),
            _ => v.serialize(s),
        }
    }

    pub(in super::super) fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Shares, D::Error> {
        // Length five is the original representation (including negative values, which the
        // existing ledger validator must see). A pair represents a single occupied wallet.
        #[derive(Deserialize)]
        #[serde(untagged)]
        enum Wire { Full(Shares), Single((usize, i64)), Zero(()) }
        match Wire::deserialize(d)? {
            Wire::Full(v) => Ok(v),
            Wire::Zero(()) => Ok([0; GROUPS]),
            Wire::Single((i, n)) if i < GROUPS && n != 0 => {
                let mut v = [0; GROUPS]; v[i] = n; Ok(v)
            }
            Wire::Single(_) => Err(D::Error::custom("invalid payroll class share")),
        }
    }
}

pub(super) mod payments {
    use super::*;
    type Payments = BTreeMap<String, PrivatePayment>;
    type Group = (String, String, Vec<(i64, i64)>);

    pub(in super::super) fn serialize<S: Serializer>(v: &Payments, s: S) -> Result<S::Ok, S::Error> {
        let mut groups = BTreeMap::<(&str, &str), Vec<(i64, i64)>>::new();
        for (id, row) in v {
            if *id != format!("private-wage:{}:{}", row.site, row.minute) {
                return Err(S::Error::custom("mismatched private wage receipt ID"));
            }
            groups.entry((&row.site, &row.firm_account)).or_default().push((row.minute, row.paid));
        }
        s.collect_seq(groups.into_iter().map(|((site, payer), mut rows)| {
            rows.sort_unstable_by_key(|&(minute, _)| minute);
            (site, payer, rows)
        }))
    }

    pub(in super::super) fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Payments, D::Error> {
        #[derive(Deserialize)]
        #[serde(untagged)]
        enum Wire { Grouped(Vec<Group>), Legacy(Payments) }
        let groups = match Wire::deserialize(d)? {
            Wire::Legacy(rows) => return Ok(rows),
            Wire::Grouped(groups) => groups,
        };
        let mut result = BTreeMap::new();
        for (site, payer, rows) in groups {
            if site.is_empty() || payer.is_empty() || rows.is_empty() {
                return Err(D::Error::custom("empty private wage receipt group"));
            }
            for (minute, paid) in rows {
                let id = format!("private-wage:{site}:{minute}");
                let row = PrivatePayment { minute, paid, site: site.clone(), firm_account: payer.clone() };
                if result.insert(id, row).is_some() {
                    return Err(D::Error::custom("repeated private wage receipt"));
                }
            }
        }
        Ok(result)
    }
}

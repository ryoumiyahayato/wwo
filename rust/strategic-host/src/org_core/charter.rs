use super::*;
use crate::formal_macro::{Agreement, SettlementMode};

#[derive(Clone, Copy, Debug, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum Power {
    Capital,
    Members,
    Command,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum Succession {
    Inheritance,
    Election,
    Appointment,
    Designation,
    Rotation,
}

impl Succession {
    pub fn label(self) -> &'static str {
        match self {
            Self::Inheritance => "世袭",
            Self::Election => "选举",
            Self::Appointment => "任命",
            Self::Designation => "指定",
            Self::Rotation => "轮替",
        }
    }
}
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct SocialLaw {
    pub max_daily_hours: Option<u8>,
    pub minimum_work_age: Option<u8>,
    pub social_security: Option<Percent>,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum Distribution {
    Dividends,
    ProfitSharing,
    Budget { law: Option<SocialLaw> },
}
#[derive(Clone, Copy, Debug, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Charter {
    pub power: Power,
    pub succession: Succession,
    pub distribution: Distribution,
    pub openness: Percent,
}

pub enum Amendment {
    Power(Power),
    Succession(Succession),
    Distribution(Distribution),
    Openness(Percent),
}

impl Charter {
    pub(super) fn validate(self, kind: Kind) -> io::Result<()> {
        if let Distribution::Budget { law: Some(law) } = self.distribution {
            if kind != Kind::CentralGovernment
                || law.max_daily_hours.is_some_and(|h| !(1..=24).contains(&h))
            {
                return Err(invalid("invalid central social law"));
            }
        }
        Ok(())
    }

    pub(super) fn amended(mut self, kind: Kind, change: Amendment) -> io::Result<Self> {
        match change {
            Amendment::Power(v) => self.power = v,
            Amendment::Succession(v) => self.succession = v,
            Amendment::Distribution(v) => self.distribution = v,
            Amendment::Openness(v) => self.openness = v,
        }
        self.validate(kind)?;
        Ok(self)
    }

    /// A description, never an input to settlement or an independently saved title.
    pub fn name(self) -> &'static str {
        match (self.power, self.succession, self.distribution) {
            (Power::Members, Succession::Election, Distribution::ProfitSharing) => "合作制",
            (Power::Capital, Succession::Inheritance, Distribution::Dividends) => "家族持股制",
            (Power::Command, Succession::Appointment, Distribution::Budget { .. }) => "委任预算制",
            _ => "混合制",
        }
    }
}

impl Org {
    pub fn charter(&self) -> Charter {
        self.charter
    }
}

impl Organizations {
    /// The distribution clause sets internal terms. Openness concerns
    /// disclosure, and does not authorize free transfers.
    pub fn settlement(
        &self,
        issuer: &OrgId,
        from: &OrgId,
        to: &OrgId,
        unit_centimes: i64,
        milli: i64,
    ) -> io::Result<SettlementMode> {
        let charter = self.live(issuer)?.charter;
        if from == to || !(1..=crate::formal_ledger::MAX_AMOUNT).contains(&milli) {
            return Err(invalid("invalid internal transfer"));
        }
        for endpoint in [from, to] {
            let mut row = self.live(endpoint)?;
            while row.id() != issuer {
                let permitted = match charter.distribution {
                    Distribution::Dividends => true,
                    Distribution::Budget { .. } => row.can_direct(SuperiorRight::Property)
                        || endpoint == to && row.supplied_by_parent(),
                    Distribution::ProfitSharing => row.can_direct(SuperiorRight::Finance),
                };
                if !permitted { return Err(invalid("insufficient control for internal settlement")); }
                row = self.live(
                    row.parent()
                        .ok_or_else(|| invalid("outside issuer hierarchy"))?,
                )?;
            }
        }
        match charter.distribution {
            Distribution::Dividends => Ok(SettlementMode::OpenMarket),
            Distribution::Budget { .. } => Ok(SettlementMode::DirectAllocation),
            Distribution::ProfitSharing => {
                let party = |id| match &self.live(id)?.holdings {
                    Holdings::Firm(f) => Ok(f.clone()),
                    _ => Err(invalid("reference pricing requires registered firms")),
                };
                let terms = Agreement {
                    seller: party(from)?,
                    buyer: party(to)?,
                    unit_centimes,
                };
                terms.invoice(milli)?;
                Ok(SettlementMode::InternalReference(Box::new(terms)))
            }
        }
    }
}

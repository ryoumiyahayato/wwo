//! One Balakhany working shared by all Black Town stills. A replacement
//! estimate never conveys title and never increases material on hand.
use super::CRUDE_KG;

/// At most one outstanding batch for this site. Count paid material in
/// the workshop first, then the private tank. Pipeline oil only offsets
/// the order, never the workshop's physical requirement.
pub(crate) fn order_kg(
    batch_kg: i64, paid_kg: i64, received_kg: i64, moving_kg: i64,
) -> Option<i64> {
    if batch_kg <= 0 || paid_kg < 0 || received_kg < 0 || !(0..=CRUDE_KG).contains(&moving_kg) {
        return None;
    }
    let covered = paid_kg.checked_add(received_kg)?.checked_add(moving_kg)?;
    let due = batch_kg.checked_sub(covered)?.min(CRUDE_KG);
    (due > 0).then_some(due)
}

/// Cents cover a whole well and pump shift and any required cart work.
/// Startup oil is an internal withdrawal. Value it once for comparison,
/// without generating a purchase invoice or an extra payroll.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct FeedQuote {
    net_kg: i64,
    pay_cents: i64,
    cart_kg: i64,
}

impl FeedQuote {
    pub(crate) fn new(net_kg: i64, pay_cents: i64, cart_kg: u64) -> Option<Self> {
        if !(1..=CRUDE_KG).contains(&net_kg) || pay_cents <= 0 {
            return None;
        }
        Some(Self { net_kg, pay_cents, cart_kg: i64::try_from(cart_kg).ok()? })
    }

    /// Price in cents per tonne times kg gives thousandths of a cent.
    /// Pay the whole quoted shift even for a smaller draw. A higher
    /// alternative cost leaves the existing public quote untouched.
    pub(crate) fn saving_milli(self, kg: i64, public: f64) -> f64 {
        if kg <= 0 || !public.is_finite() || public <= 0. {
            return 0.;
        }
        let replaced = kg.min(self.net_kg) - self.cart_kg;
        (public * replaced as f64 - 1000. * self.pay_cents as f64).max(0.)
    }

    /// Cost of just the lot following prior_kg. The full-day saving
    /// cannot be claimed again for a later still or expansion.
    pub(crate) fn interval_cents(self, prior_kg: i64, kg: i64, public: f64) -> f64 {
        let before = self.saving_milli(prior_kg, public);
        let after = self.saving_milli(prior_kg.saturating_add(kg), public);
        (public * kg as f64 - (after - before)) / 1000.
    }

    pub(crate) fn average_price(self, kg: i64, public: f64) -> f64 {
        if kg <= 0 { return public; }
        if self.cart_kg == 0 && kg == CRUDE_KG && self.net_kg == kg {
            return (self.pay_cents as f64 / 10.).min(public);
        }
        self.interval_cents(0, kg, public) * 1000. / kg as f64
    }

    pub(crate) fn payroll(self) -> i64 { self.pay_cents }
    pub(crate) fn starting(self) -> bool { self.cart_kg > 0 }
}

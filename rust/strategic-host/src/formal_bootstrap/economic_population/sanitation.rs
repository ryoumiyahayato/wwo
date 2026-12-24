use super::{GameClock, InitialWorld};
use std::collections::BTreeSet;

impl InitialWorld {
    /// One current municipal status per existing market. All observations are
    /// from the closed household market, current administration or paid service reviews.
    pub(super) fn close_municipal_health(&mut self, boundary: GameClock) {
        let Some(book) = self.administrative_market_book.as_ref() else { return };
        let day = boundary.current_day();
        let minute = boundary.snapshot().total_minutes;
        let contested: BTreeSet<_> = book.districts.iter().filter_map(|(&d, (center, _))|
            self.administration().get(d).is_some_and(|s| s.contested).then_some(center.clone())
        ).collect();
        let mut notices = Vec::new();
        for (center, row) in &book.nodes {
            let Some(market) = self.macro_economy.local.get_mut(center) else { continue };
            let pop = &row.population;
            let urban = pop.urban_residents;
            // Census concentration is used where there is no measured city footprint;
            // never treat an unobserved water supply or clinic as deficient by default.
            let concentrated = market.housing.as_ref().is_some_and(|h|
                h.crowded_residents >= 1000 && u128::from(h.crowded_residents)*4 >= u128::from(urban))
                || urban >= 1000 && u128::from(urban) * 4 >= u128::from(pop.residents);
            let poor = market.class_accounts.as_ref().is_some_and(|wallets|
                wallets[..2].iter().zip(&pop.classes[..2]).any(|(w,&n)| n > 0 &&
                    w.basic_cost_centimes.is_some_and(|cost| cost > 0 && w.cash < cost as f64)));
            let hungry = market.nutrition < 0.8;
            let (water, care, short) = market.civic_upkeep.values().map(|r| r.health_service(day))
                .fold((0u64,0u64,false), |(a,b,c),(w,m,g)| (a.saturating_add(w),b.saturating_add(m),c||g));
            // Only commissioned, operating municipal works provide these services;
            // ordinary medical deliveries and the underlying health formula remain unchanged.
            let [_, _, _, _, protected] = market.active_town_service(day);
            let water = water.saturating_add(protected.min(urban) / 1000);
            if market.civic_health.advance(day, urban, concentrated, poor, hungry,
                    contested.contains(center), short, water, care) {
                notices.push((center.clone(), pop.district_residents.keys().next().copied()));
            }
        }
        for (center, district) in notices { self.report_municipal_health(&center, district, minute); }
    }
}

//! Observer-side resource projection. No coordinates, cluster counts, hit records or
//! labels are built for an undisclosed entry. A projection is valid for *one*
//! observer and instant; do not retain it over travel, dossier use or logout.

use super::contract::{
    AccessRequirement as Access, CommodityStack, ResourceAnchor, ResourceEntry, ResourceLayerKind as Kind,
    ResourceStatus as Status, ResourceSummary, ResourceVisibility as Visibility,
};
use crate::{
    administrative::AdminId,
    formal_bootstrap::{market_party::OrgId, market_quotes::MarketQuoteSnapshot, InitialWorld},
};
use std::collections::{BTreeMap, BTreeSet};

pub const MAX_CLUSTERS: usize = 144;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pass {
    Economic(Option<Kind>),
    Military(u8),
}

impl Pass {
    pub fn accepts(self, row: &ResourceEntry) -> bool {
        match self {
            Self::Economic(filter) => filter.is_none_or(|kind| row.kind == kind),
            Self::Military(25 | 5) => matches!(
                (row.kind, row.status),
                (Kind::InTransitAndDetained, Status::Detained)
                    | (
                        Kind::UnclearedBattlefield,
                        Status::Recoverable | Status::Clearing | Status::Decaying
                    )
            ),
            Self::Military(_) => false,
        }
    }
}

/// The caller supplies the *current* organization register's admission policy.
/// Publishing accounts does not make a private warehouse public to outsiders.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Openness {
    Custodians,
    Members,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Role {
    Custodian,
    Member,
    Outsider,
}

pub struct Observer<'w> {
    world: Option<&'w InitialWorld>,
    actor: Option<&'w str>,
    market: Option<String>,
    now: i64,
    region: Option<AdminId>,
    organizations: BTreeSet<String>,
    intel: BTreeMap<String, BTreeSet<String>>,
}

impl<'w> Observer<'w> {
    /// No private grants, no local-region privileges, no telegraph feed.
    pub fn public(now: i64) -> Self {
        Self {
            world: None,
            actor: None,
            market: None,
            now,
            region: None,
            organizations: BTreeSet::new(),
            intel: BTreeMap::new(),
        }
    }

    /// The region is an independently established level-2 region, not an
    /// arbitrary district containing the camera or a clicked site.
    pub fn for_player(world: &'w InitialWorld, region: Option<AdminId>) -> Self {
        let mut viewer = Self::public(world.clock().snapshot().total_minutes);
        if world.player_alive() {
            viewer.actor = Some(&world.player().id);
            viewer.world = Some(world);
            viewer.region = region;
            if world.can_read_translated_records() {
                viewer.market = world
                    .player_current_place()
                    .and_then(|place| world.market_center_at(place));
            }
        }
        viewer
    }

    /// Consume an authenticated membership row, never names/IDs supplied by a UI control.
    pub fn register_membership(&mut self, person: &str, organization: &OrgId, openness: Openness, role: Role) {
        if self.actor == Some(person)
            && !person.trim().is_empty()
            && !organization.as_str().trim().is_empty()
            && self
                .world
                .is_none_or(|world| world.market_org_id(organization.as_str()).as_ref().ok() == Some(organization))
        {
            if role == Role::Custodian || (role == Role::Member && openness == Openness::Members) {
                self.organizations.insert(organization.as_str().to_owned());
            } else {
                self.organizations.remove(organization.as_str());
            }
        }
    }

    /// Called only for a source-verified site ↔ dossier binding. Recheck the
    /// holder and formal lifetime here. One valid dossier never opens a layer.
    pub fn register_dossier(&mut self, entry_id: &str, site: u64, dossier: u64) -> bool {
        let (Some(world), Some(actor)) = (self.world, self.actor) else {
            return false;
        };
        if site == 0
            || dossier == 0
            || entry_id != format!("hoard:{site}")
            || !world.character_leverage_available(actor, dossier)
        {
            return false;
        }
        self.intel
            .entry(entry_id.into())
            .or_default()
            .insert(format!("hoard:{site}:dossier:{dossier}"));
        true
    }

    /// Source-provided exploration rights are scoped to one *deposit*, never
    /// accepted as a substitute for a treasure dossier.
    pub fn register_survey(&mut self, person: &str, deposit: &ResourceEntry, key: &str) {
        if self.actor == Some(person)
            && deposit.kind == Kind::UndergroundDeposit
            && !key.trim().is_empty()
            && !key.starts_with("hoard:")
        {
            self.intel.entry(deposit.id.clone()).or_default().insert(key.into());
        }
    }

    fn permits(&self, row: &ResourceEntry) -> bool {
        let org = |o: &OrgId| self.organizations.contains(o.as_str());
        let clue = |key: &str| self.intel.get(&row.id).is_some_and(|keys| keys.contains(key));
        if matches!(row.kind, Kind::PrivateHoards | Kind::LostTreasureAndWreck) {
            return row.visibility == Visibility::SecretIntel
                && matches!(&row.access, Access::Intel(key) if key.starts_with("hoard:") && clue(key));
        }
        if matches!(row.status, Status::Geological | Status::PrivateStock)
            && row.visibility != Visibility::SecretIntel
        {
            return false;
        }
        match &row.access {
            Access::None => row.visibility != Visibility::SecretIntel,
            Access::Organization(id) => org(id),
            Access::Intel(key) => clue(key),
            Access::OrganizationOrIntel { organization, intel } => org(organization) || clue(intel),
        }
    }

    fn quote(&self, row: &ResourceEntry) -> Option<Notice> {
        let (source, good) = row.id.strip_prefix("spot:")?.rsplit_once(':')?;
        let world = self.world?;
        let observer = self.market.as_deref()?;
        // A quotation cannot relocate a market or identify a masked place.
        match (&row.anchor, source.strip_prefix("market:center:")) {
            (ResourceAnchor::Place(id), Some(place)) if id == place && world.can_read_place_record(place) => {}
            (ResourceAnchor::Admin(id), None)
                if world.administration().get(*id).and_then(|s| s.market_id.as_deref()) == Some(source) => {}
            _ => return None,
        }
        let delay = world.market_quote_delay_minutes(observer, source)?;
        let snapshot = world.market_quote_snapshot(observer, source, good)?;
        delivered_notice(row, source, good, snapshot, self.now, delay)
    }

    fn see(&self, row: &ResourceEntry) -> Option<Sight> {
        if self.now < 0
            || !self.permits(row)
            || !row.is_well_formed()
            || row.observed_minute.is_some_and(|minute| minute > self.now)
            || row.decay.is_some_and(|d| d.basis_points() == 10_000)
            || row.status == Status::Recovered
        {
            return None;
        }
        let notice = match (row.kind, row.status) {
            (Kind::PublicAndPrivateStock, Status::PublicStock) => Some(self.quote(row)?),
            (Kind::PublicAndPrivateStock, Status::PrivateStock) => None,
            (Kind::PublicAndPrivateStock, _) | (_, Status::PublicStock) => return None,
            _ => None,
        };
        if row.visibility == Visibility::RegionalEstimate && row.regional_admin != self.region {
            return Some(Sight::Regional(row.regional_admin?));
        }
        Some(Sight::Exact(notice))
    }
}

enum Sight {
    Regional(AdminId),
    Exact(Option<Notice>),
}

/// Delayed reports are rebuilt from the authoritative publication, including
/// the hover text. Never reuse a producer's live quantity, title or detail.
fn delivered_notice(
    row: &ResourceEntry,
    source: &str,
    good: &str,
    snapshot: &MarketQuoteSnapshot,
    now: i64,
    delay: i64,
) -> Option<Notice> {
    let [stack] = row.stacks.as_slice() else {
        return None;
    };
    if source.is_empty()
        || good != stack.commodity.as_str()
        || snapshot.stock_milli() <= 0
        || delay < 0
        || snapshot.observed_minute < 0
        || !snapshot.inventory.is_finite()
        || snapshot.inventory < 0.
        || snapshot.observed_minute > now.checked_sub(delay)?
        || row.observed_minute != Some(snapshot.observed_minute)
    {
        return None;
    }
    let quantity_milli = u64::try_from(snapshot.stock_milli()).ok()?;
    Some(Notice {
        summary: ResourceSummary {
            title: format!("{source} · {good}"),
            detail: Some(format!(
                "电报延迟 {} 分钟 · 库存 {}.{:03}",
                delay,
                quantity_milli / 1000,
                quantity_milli % 1000
            )),
        },
        stacks: vec![CommodityStack {
            commodity: stack.commodity,
            quantity_milli,
        }],
        observed_minute: Some(snapshot.observed_minute),
    })
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Zoom {
    pub km: f64,
    /// Continuous crossfade weights. Foreground facility geometry belongs to
    /// the resident 3-D scene, not to this overlay.
    pub overview: f32,
    pub wash: f32,
    pub details: f32,
}

fn smooth(x: f64) -> f32 {
    let x = x.clamp(0., 1.) as f32;
    x * x * (3. - 2. * x)
}

impl Zoom {
    pub fn kilometres(km: f64) -> Option<Self> {
        if !km.is_finite() || km <= 0. {
            return None;
        }
        let km = km.max(2.);
        let details = smooth((5. - km) / 3.);
        Some(Self {
            km,
            overview: smooth((km - 25.) / 25.),
            wash: 1. - details,
            details,
        })
    }

    /// Interpolate the existing military grid breakpoints. Never change camera
    /// zoom or create a 1 km resource layer below the map's 2 km floor.
    pub fn from_mpp(mpp: f64) -> Option<Self> {
        if !mpp.is_finite() || mpp <= 0. {
            return None;
        }
        Self::kilometres(if mpp >= 400. {
            mpp / 16.
        } else if mpp >= 180. {
            5. + (mpp - 180.) / 11.
        } else {
            2. + (mpp - 36.) / 48.
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Symbol {
    Site,
    Working,
    Discovered,
    Suspended,
    Former,
    Detained,
    Battlefield,
    Brass,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Density {
    Sparse,
    Scattered,
    Dense,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Notice {
    pub summary: ResourceSummary,
    pub stacks: Vec<CommodityStack>,
    pub observed_minute: Option<i64>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Marker {
    pub at: [f32; 2],
    pub symbol: Symbol,
    pub kind: Kind,
    pub remaining_bp: u16,
    pub count: usize,
    pub includes_mines: bool,
    pub notice: Notice,
}

/// No site point, exact totals, source IDs or statuses are stored in this type.
/// 'at' is the *administrative centroid*, never the mean of source locations.
#[derive(Clone, Debug, PartialEq)]
pub struct RegionWash {
    pub admin: AdminId,
    pub at: [f32; 2],
    pub density: Density,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Projection {
    pub zoom: Zoom,
    pub markers: Vec<Marker>,
    pub regions: Vec<RegionWash>,
}

impl Projection {
    pub fn hit_test(&self, [x, y]: [f32; 2]) -> Option<&Notice> {
        self.markers
            .iter()
            .rev()
            .find(|m| (m.at[0] - x).hypot(m.at[1] - y) <= 9.)
            .map(|m| &m.notice)
    }
}

fn symbol(row: &ResourceEntry) -> Symbol {
    match (row.kind, row.status) {
        (Kind::UnclearedBattlefield, _) => Symbol::Battlefield,
        (Kind::InTransitAndDetained, Status::Detained) => Symbol::Detained,
        (Kind::UndergroundDeposit, Status::Working) => Symbol::Working,
        (Kind::UndergroundDeposit, Status::Discovered) => Symbol::Discovered,
        (Kind::UndergroundDeposit, Status::Suspended) => Symbol::Suspended,
        (Kind::UndergroundDeposit, Status::Former) => Symbol::Former,
        _ if row.visibility == Visibility::SecretIntel => Symbol::Brass,
        _ => Symbol::Site,
    }
}

struct Cluster<'a> {
    row: &'a ResourceEntry,
    at: [f32; 2],
    notice: Option<Notice>,
    count: usize,
    includes_mines: bool,
}

impl Cluster<'_> {
    fn priority(row: &ResourceEntry) -> (u8, std::cmp::Reverse<&str>) {
        let rank = match symbol(row) {
            Symbol::Battlefield | Symbol::Detained => 4,
            Symbol::Brass => 3,
            Symbol::Working | Symbol::Discovered | Symbol::Former | Symbol::Suspended => 2,
            Symbol::Site => 1,
        };
        (rank, std::cmp::Reverse(&row.id))
    }
    fn marker(self) -> Marker {
        let row = self.row;
        Marker {
            at: self.at,
            kind: row.kind,
            symbol: symbol(row),
            count: self.count,
            includes_mines: self.includes_mines,
            remaining_bp: 10_000 - row.decay.map_or(0, |d| d.basis_points()),
            notice: self.notice.unwrap_or_else(|| Notice {
                summary: row.hover.clone(),
                stacks: row.stacks.clone(),
                observed_minute: row.observed_minute,
            }),
        }
    }
}

/// Pass only already validated anchors to the camera. Even in the presence of
/// a corrupt producer the renderer never receives source-index or raw-row handles.
pub fn project(
    viewer: &Observer<'_>,
    pass: Pass,
    rows: &[ResourceEntry],
    zoom: Zoom,
    size: [u32; 2],
    mut screen: impl FnMut(&ResourceAnchor) -> Option<[f32; 2]>,
) -> Projection {
    let mut out = Projection {
        zoom,
        markers: Vec::new(),
        regions: Vec::new(),
    };
    let [w, h] = size.map(|v| v as f32);
    if w <= 0. || h <= 0. {
        return out;
    }
    let mut locate =
        |anchor: &ResourceAnchor| screen(anchor).filter(|[x, y]| *x >= 0. && *x < w && *y >= 0. && *y < h);
    let mut estimates = BTreeMap::<AdminId, u8>::new();
    let mut bins = BTreeMap::<(u32, u32), Cluster<'_>>::new();
    // At overview fit the grid to screen aspect. 16×9 on a 16:9 monitor;
    // smaller viewports can only reduce this, never exceed 144.
    let nx = ((MAX_CLUSTERS as f32 * w / h).sqrt().round() as u32).clamp(1, MAX_CLUSTERS as u32);
    let ny = MAX_CLUSTERS as u32 / nx;
    let span = |pixels: f32, cells: u32| 24. + (pixels / cells as f32 - 24.).max(0.) * zoom.overview;
    let (dx, dy) = (span(w, nx), span(h, ny));
    for row in rows {
        if !pass.accepts(row) {
            continue;
        }
        let Some(sight) = viewer.see(row) else {
            continue;
        };
        let notice = match sight {
            Sight::Regional(admin) => {
                if zoom.wash > 0. {
                    let density = estimates.entry(admin).or_default();
                    *density = density.saturating_add(1);
                }
                continue;
            }
            Sight::Exact(notice) => notice,
        };
        // The close-up layer belongs to miniature facilities. Keep military
        // and private indications legible without retaining invisible hitboxes.
        if zoom.wash == 0. && !matches!(symbol(row), Symbol::Brass | Symbol::Battlefield | Symbol::Detained) {
            continue;
        }
        let Some([x, y]) = locate(&row.anchor) else {
            continue;
        };
        let key = ((x / dx).floor() as u32, (y / dy).floor() as u32);
        let cluster = bins.entry(key).or_insert(Cluster {
            row,
            at: [x, y],
            notice: None,
            count: 0,
            includes_mines: false,
        });
        cluster.includes_mines |= row.kind == Kind::UndergroundDeposit;
        if cluster.count == 0 || Cluster::priority(row) > Cluster::priority(cluster.row) {
            cluster.row = row;
            cluster.at = [x, y];
            cluster.notice = notice;
        }
        cluster.count += 1;
    }
    for (admin, records) in estimates {
        let Some(at) = locate(&ResourceAnchor::Admin(admin)) else {
            continue;
        };
        let density = match records {
            0..=2 => Density::Sparse,
            3..=8 => Density::Scattered,
            _ => Density::Dense,
        };
        out.regions.push(RegionWash { admin, at, density });
    }
    let mut sorted: Vec<_> = bins.into_values().collect();
    sorted.sort_unstable_by(|a, b| {
        Cluster::priority(b.row)
            .cmp(&Cluster::priority(a.row))
            .then_with(|| a.at[1].total_cmp(&b.at[1]))
            .then_with(|| a.at[0].total_cmp(&b.at[0]))
    });
    out.markers = sorted
        .into_iter()
        .take(MAX_CLUSTERS)
        .rev()
        .map(Cluster::marker)
        .collect();
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::resource_layers::contract::{DecayProgress, StandardCommodity};

    fn row(id: &str, kind: Kind, status: Status) -> ResourceEntry {
        ResourceEntry {
            id: id.into(),
            kind,
            anchor: ResourceAnchor::GeoCoord([10., 17.]),
            stacks: vec![CommodityStack {
                commodity: StandardCommodity::from_id("coal").unwrap(),
                quantity_milli: 991_357,
            }],
            status,
            decay: None,
            visibility: Visibility::Public,
            access: Access::None,
            observed_minute: Some(11),
            regional_admin: None,
            hover: ResourceSummary {
                title: format!("site:{id}"),
                detail: Some("exact address".into()),
            },
        }
    }

    fn marker_frame(viewer: &Observer<'_>, rows: &[ResourceEntry], pass: Pass, km: f64) -> Projection {
        project(
            viewer,
            pass,
            rows,
            Zoom::kilometres(km).unwrap(),
            [1280, 720],
            |anchor| match anchor {
                ResourceAnchor::GeoCoord([lon, lat]) => Some([(*lon as f32 + 180.) * 3., (*lat as f32 + 90.) * 3.]),
                ResourceAnchor::Admin(_) => Some([280., 310.]),
                _ => None,
            },
        )
    }

    fn treasure() -> ResourceEntry {
        let mut t = row("hoard:7", Kind::LostTreasureAndWreck, Status::Unclaimed);
        t.visibility = Visibility::SecretIntel;
        t.access = Access::Intel("hoard:7:dossier:12".into());
        t
    }

    #[test]
    fn zero_spoilers_even_when_hidden_and_public_rows_share_a_cluster() {
        let visible = row("farm", Kind::NaturalBase, Status::Available);
        let viewer = Observer::public(20);
        for km in [90., 50., 25., 5., 2.] {
            let pass = Pass::Economic(None);
            let reference = marker_frame(&viewer, std::slice::from_ref(&visible), pass, km);
            let mut with_secret = vec![treasure(), visible.clone(), treasure()];
            let mut offscreen = treasure();
            offscreen.anchor = ResourceAnchor::Place("never-resolve".into());
            with_secret.push(offscreen);
            let checked = project(
                &viewer,
                pass,
                &with_secret,
                Zoom::kilometres(km).unwrap(),
                [1280, 720],
                |anchor| {
                    let ResourceAnchor::GeoCoord([lon, lat]) = anchor else {
                        panic!("secret anchor requested")
                    };
                    Some([(*lon as f32 + 180.) * 3., (*lat as f32 + 90.) * 3.])
                },
            );
            assert_eq!(reference, checked);
            assert_eq!(reference.hit_test([570., 321.]), checked.hit_test([570., 321.]));
            assert!(checked.hit_test([f32::NAN, 42.]).is_none());
        }
    }

    #[test]
    fn dossier_requires_exact_site_key_and_unrelated_rights_never_open_private_sites() {
        let mut viewer = Observer::public(20);
        viewer.actor = Some("a");
        let site = treasure();
        viewer
            .intel
            .insert(site.id.clone(), BTreeSet::from(["hoard:7:dossier:11".into()]));
        viewer
            .intel
            .insert("hoard:8".into(), BTreeSet::from(["hoard:7:dossier:12".into()]));
        assert!(!viewer.register_dossier("hoard:7", 7, 12)); // no formal backing
        viewer.register_survey("a", &site, "hoard:7:dossier:12");
        assert!(viewer.see(&site).is_none());
        viewer
            .intel
            .get_mut(&site.id)
            .unwrap()
            .insert("hoard:7:dossier:12".into());
        let visible = marker_frame(&viewer, &[site], Pass::Economic(None), 2.);
        assert_eq!(visible.markers[0].symbol, Symbol::Brass);
        assert_eq!(
            visible.hit_test(visible.markers[0].at).unwrap().summary.title,
            "site:hoard:7"
        );
    }

    #[test]
    fn same_org_and_membership_openness_both_required() {
        let org: OrgId = serde_json::from_str("\"org:1\"").unwrap();
        let unrelated: OrgId = serde_json::from_str("\"org:11\"").unwrap();
        let mut viewer = Observer::public(20);
        viewer.actor = Some("a");
        let mut stock = row("store", Kind::PublicAndPrivateStock, Status::PrivateStock);
        stock.visibility = Visibility::SecretIntel;
        stock.access = Access::Organization(org.clone());
        viewer.register_membership("b", &org, Openness::Members, Role::Custodian);
        viewer.register_membership("a", &unrelated, Openness::Members, Role::Custodian);
        viewer.register_membership("a", &org, Openness::Custodians, Role::Member);
        assert!(viewer.see(&stock).is_none());
        viewer.register_membership("a", &org, Openness::Members, Role::Member);
        assert!(viewer.see(&stock).is_some());
        viewer.register_membership("a", &org, Openness::Members, Role::Outsider);
        assert!(viewer.see(&stock).is_none());
    }

    #[test]
    fn region_is_a_coarse_density_not_a_sanitized_exact_marker() {
        let mut viewer = Observer::public(20);
        viewer.region = AdminId::from_pixel(3);
        let mut row = row("restricted", Kind::RuinsHeritageAndSoftFactors, Status::SkillPool);
        row.visibility = Visibility::RegionalEstimate;
        row.regional_admin = AdminId::from_pixel(8);
        let pass = Pass::Economic(None);
        let masked = project(
            &viewer,
            pass,
            &[row.clone()],
            Zoom::kilometres(25.).unwrap(),
            [1280, 720],
            |a| {
                assert_eq!(a, &ResourceAnchor::Admin(AdminId::from_pixel(8).unwrap()));
                Some([280., 310.])
            },
        );
        assert_eq!(masked.regions.len(), 1);
        assert!(masked.markers.is_empty() && masked.hit_test([280., 310.]).is_none());
        row.anchor = ResourceAnchor::GeoCoord([-140., -45.]);
        row.stacks[0].quantity_milli = u64::MAX;
        row.hover.title = "different".into();
        assert_eq!(masked, marker_frame(&viewer, &[row.clone(), row.clone()], pass, 25.));
        let dense = marker_frame(&viewer, &vec![row.clone(); 100], pass, 25.);
        assert_eq!(dense.regions[0].density, Density::Dense);
        viewer.region = row.regional_admin;
        assert_eq!(marker_frame(&viewer, &[row.clone()], pass, 25.).markers.len(), 1);
        row.regional_admin = None;
        assert!(viewer.see(&row).is_none());
    }

    #[test]
    fn delivered_quote_never_uses_a_live_hover_or_inventory_and_no_snapshot_means_no_pin() {
        let mut item = row(
            "spot:market:center:a:coal",
            Kind::PublicAndPrivateStock,
            Status::PublicStock,
        );
        let snap = MarketQuoteSnapshot {
            observed_minute: 11,
            unit_centimes: 1,
            change_bp: None,
            volume: None,
            inventory: 8.5,
            production: 0.,
            demand: 0.,
            unmet: 0.,
            price_index_bp: 10_000,
            bid_funded: false,
        };
        let lookup = |r: &ResourceEntry, now| delivered_notice(r, "market:center:a", "coal", &snap, now, 60);
        assert!(Observer::public(90).see(&item).is_none());
        assert!(lookup(&item, 70).is_none());
        let arrived = lookup(&item, 71).unwrap();
        assert_eq!(arrived.stacks[0].quantity_milli, 8500);
        assert_ne!(arrived.summary, item.hover);
        item.hover.title.clear();
        item.stacks[0].quantity_milli = 0;
        assert_eq!(arrived, lookup(&item, 71).unwrap());
        item.observed_minute = Some(12);
        assert!(lookup(&item, 80).is_none());
    }

    #[test]
    fn military_pass_is_not_a_fourth_economic_tab() {
        let mut battle = row("camp", Kind::UnclearedBattlefield, Status::Decaying);
        battle.decay = DecayProgress::from_basis_points(2750);
        let mut detained = row("halt", Kind::InTransitAndDetained, Status::Detained);
        detained.anchor = ResourceAnchor::GeoCoord([-85., 15.]);
        let rows = [
            battle,
            detained,
            row("shipment", Kind::InTransitAndDetained, Status::InTransit),
            row("mine", Kind::UndergroundDeposit, Status::Working),
            row("locked", Kind::UnclearedBattlefield, Status::Locked),
        ];
        for grid in [1, 5, 25, 50] {
            let output = marker_frame(&Observer::public(20), &rows, Pass::Military(grid), grid as f64);
            if grid == 5 || grid == 25 {
                assert_eq!(output.markers.len(), 2);
                assert_eq!(
                    output
                        .markers
                        .iter()
                        .find(|m| m.symbol == Symbol::Battlefield)
                        .unwrap()
                        .remaining_bp,
                    7250
                );
                assert!(output.markers.iter().any(|m| m.symbol == Symbol::Detained));
            } else {
                assert!(output.markers.is_empty());
            }
        }
    }

    #[test]
    fn strict_expiry_future_and_unexplored_gates_precede_projection() {
        let mut old = row("old", Kind::UnclearedBattlefield, Status::Decaying);
        old.decay = DecayProgress::from_basis_points(10_000);
        let mut future = row("future", Kind::NaturalBase, Status::Available);
        future.observed_minute = Some(21);
        let unknown = row("unknown", Kind::UndergroundDeposit, Status::Geological);
        let mut malformed = treasure();
        malformed.access = Access::None;
        let frame = project(
            &Observer::public(20),
            Pass::Economic(None),
            &[old, future, unknown, malformed],
            Zoom::kilometres(25.).unwrap(),
            [700, 400],
            |_| panic!("ineligible site entered projection"),
        );
        assert!(frame.markers.is_empty() && frame.regions.is_empty());
    }

    #[test]
    fn mine_states_and_survey_keys_are_independent() {
        let mut viewer = Observer::public(20);
        viewer.actor = Some("a");
        for (status, icon) in [
            (Status::Working, Symbol::Working),
            (Status::Discovered, Symbol::Discovered),
            (Status::Former, Symbol::Former),
            (Status::Suspended, Symbol::Suspended),
        ] {
            let mut mine = row("mine", Kind::UndergroundDeposit, status);
            mine.visibility = Visibility::SecretIntel;
            mine.access = Access::Intel("survey:1".into());
            viewer.register_survey("b", &mine, "survey:1");
            assert!(viewer.see(&mine).is_none());
            viewer.register_survey("a", &mine, "survey:1");
            let frame = marker_frame(&viewer, &[mine], Pass::Economic(Some(Kind::UndergroundDeposit)), 25.);
            assert_eq!(frame.markers[0].symbol, icon);
            viewer.intel.clear();
        }
    }

    #[test]
    fn overview_budget_and_projection_are_stable_under_input_permutations() {
        let mut rows: Vec<_> = (0..4000)
            .map(|n| {
                let mut r = row(&format!("m{n:04}"), Kind::UndergroundDeposit, Status::Working);
                r.anchor = ResourceAnchor::GeoCoord([(n % 100) as f64 * 3.6 - 180., (n / 100) as f64 * 4.5 - 90.]);
                r
            })
            .collect();
        let viewer = Observer::public(20);
        for km in [120., 50., 25., 5.] {
            let expected = marker_frame(&viewer, &rows, Pass::Economic(None), km);
            assert!(!expected.markers.is_empty() && expected.markers.len() <= MAX_CLUSTERS);
            if km >= 50. {
                assert_eq!(expected.markers.iter().map(|m| m.count).sum::<usize>(), rows.len());
            }
            rows.reverse();
            assert_eq!(expected, marker_frame(&viewer, &rows, Pass::Economic(None), km));
        }
    }

    #[test]
    fn one_hundred_forty_four_full_clusters_unchanged_by_unknown_sites() {
        let mut rows: Vec<_> = (0..144)
            .map(|n| {
                let mut r = row(&format!("field:{n}"), Kind::NaturalBase, Status::Available);
                r.anchor = ResourceAnchor::GeoCoord([(n % 16) as f64, (n / 16) as f64]);
                r
            })
            .collect();
        let viewer = Observer::public(20);
        let frame = |rows: &[ResourceEntry]| {
            let mut requests = 0;
            let projection = project(
                &viewer,
                Pass::Economic(None),
                rows,
                Zoom::kilometres(65.).unwrap(),
                [1600, 900],
                |anchor| {
                    let ResourceAnchor::GeoCoord([x, y]) = anchor else {
                        panic!("private location query")
                    };
                    requests += 1;
                    Some([50. + *x as f32 * 100., 50. + *y as f32 * 100.])
                },
            );
            assert_eq!(requests, 144);
            assert_eq!(projection.markers.len(), 144);
            projection
        };
        let reference = frame(&rows);
        for n in 0..500 {
            let mut hidden = treasure();
            hidden.anchor = ResourceAnchor::Place(format!("private:{n}"));
            rows.push(hidden);
        }
        rows.reverse();
        assert_eq!(reference, frame(&rows));
    }

    #[test]
    fn zoom_transitions_are_continuous_and_floor_at_two_km() {
        for (mpp, km) in [(800., 50.), (400., 25.), (180., 5.), (36., 2.), (1., 2.)] {
            let zoom = Zoom::from_mpp(mpp).unwrap();
            assert_eq!(zoom.km, km);
            for other in [mpp - 0.001, mpp + 0.001] {
                let z = Zoom::from_mpp(other).unwrap();
                assert!((z.wash - zoom.wash).abs() < 0.001 && (z.overview - zoom.overview).abs() < 0.001);
            }
        }
        assert_eq!(Zoom::kilometres(50.).unwrap().overview, 1.);
        assert_eq!(Zoom::kilometres(25.).unwrap().overview, 0.);
        assert_eq!(Zoom::kilometres(3.5).unwrap().wash, 0.5);
        assert_eq!(Zoom::kilometres(2.).unwrap().wash, 0.);
        assert!(Zoom::kilometres(f64::NAN).is_none() && Zoom::from_mpp(0.).is_none());
    }
}

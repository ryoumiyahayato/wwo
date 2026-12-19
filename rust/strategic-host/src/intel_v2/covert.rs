//! Fictional, day-stepped intelligence ledger. Inputs are authoritative game snapshots;
//! neither a save file nor a world snapshot is a player-facing response.
//! The only presentation entry points are the public counters, authority-scoped case
//! receipts, and an individual character's cached, redacted briefing.
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// Fixed-point open disclosure. Input validation rejects values above 100%.
pub const PUBLIC_BP: u16 = 5_000;
pub const MAX_BP: u16 = 10_000;
/// Game information points, not detection probabilities. Each paid/active game-day
/// yields at most 4 points per named recipient and observed target.
pub const TIER_GATES: [u16; 4] = [4, 8, 12, 16];
pub const MAX_DAILY_POINTS: u16 = 4;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ActionMarks {
    pub liaison: u16,
    pub equipment_transfer: u16,
    pub mobilization: u16,
    pub missing_paper: u16,
}

impl ActionMarks {
    pub fn total(self) -> u32 {
        [
            self.liaison,
            self.equipment_transfer,
            self.mobilization,
            self.missing_paper,
        ]
        .into_iter()
        .map(u32::from)
        .sum()
    }
}

/// Strict inequality; equality leaves the case unopened. These abstract point
/// units are independent of the public map's basis points.
pub fn exposed(marks: ActionMarks, invested_points: u16, concealment: u32) -> bool {
    marks.total() + u32::from(invested_points) > concealment
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OrganizationSnapshot {
    pub district: String,
    pub openness_bp: u16,
    pub concealment: u32,
    pub action_marks: ActionMarks,
    pub holdings: Holdings,
}

/// Host-side facts. Only observed, game-facing labels belong in either clues set.
/// No secret treaty text, complete recipe, counterpart identity or account IDs.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Holdings {
    pub cash_units: u64,
    pub personnel: u64,
    pub process_clues: BTreeSet<String>,
    pub material_clues: BTreeSet<String>,
    pub treaty_clues: BTreeSet<String>,
}

/// A game character's own live directed contact links, from district to district.
/// A valid path alone is insufficient: an actual active post in the target's
/// current district must also provide target-specific observation points.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Contacts {
    pub home: String,
    pub links: BTreeMap<String, BTreeSet<String>>,
    pub posts: BTreeMap<String, BTreeMap<String, u16>>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct District {
    pub investigating_authority: String,
    pub invested_points: u16,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorldDay {
    pub day: u32,
    pub districts: BTreeMap<String, District>,
    pub organizations: BTreeMap<String, OrganizationSnapshot>,
    pub contacts: BTreeMap<String, Contacts>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Error {
    InvalidDay,
    BadDistrict,
    BadOrganization,
    BadObserver,
    BadLink,
    BadPost,
    OutOfOrderDay,
}

impl WorldDay {
    fn validate(&self) -> Result<(), Error> {
        if self.day == 0 {
            return Err(Error::InvalidDay);
        }
        if self
            .districts
            .iter()
            .any(|(id, d)| id.is_empty() || d.investigating_authority.is_empty())
        {
            return Err(Error::BadDistrict);
        }
        for (id, org) in &self.organizations {
            if id.is_empty()
                || org.openness_bp > MAX_BP
                || !self.districts.contains_key(&org.district)
            {
                return Err(Error::BadOrganization);
            }
        }
        for (id, contacts) in &self.contacts {
            if id.is_empty() || !self.districts.contains_key(&contacts.home) {
                return Err(Error::BadObserver);
            }
            for (from, tos) in &contacts.links {
                if !self.districts.contains_key(from)
                    || tos
                        .iter()
                        .any(|to| from == to || !self.districts.contains_key(to))
                {
                    return Err(Error::BadLink);
                }
            }
            for (where_, posts) in &contacts.posts {
                if !self.districts.contains_key(where_)
                    || posts.keys().any(|id| !self.organizations.contains_key(id))
                {
                    return Err(Error::BadPost);
                }
            }
        }
        Ok(())
    }
    /// Strategic map: never expose an underground organization or infer a unit count.
    pub fn public_counters(&self) -> Result<Vec<MapCounter>, Error> {
        self.validate()?;
        Ok(self
            .organizations
            .iter()
            .filter(|(_, o)| o.openness_bp >= PUBLIC_BP)
            .map(|(id, o)| MapCounter {
                organization: id.clone(),
                district: o.district.clone(),
            })
            .collect())
    }
}

impl Contacts {
    fn reachable(&self) -> BTreeSet<&str> {
        let mut seen = BTreeSet::new();
        let mut todo = vec![self.home.as_str()];
        while let Some(site) = todo.pop() {
            if seen.insert(site) {
                if let Some(next) = self.links.get(site) {
                    todo.extend(next.iter().map(String::as_str));
                }
            }
        }
        seen
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MapCounter {
    pub organization: String,
    pub district: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CaseReceipt {
    pub day: u32,
    pub authority: String,
    pub organization: String,
    pub located_district: String,
    pub disposition: CaseDisposition,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum CaseDisposition {
    LocatedForInquiry,
}

/// Deliberately coarse. No exact balance can appear in a character's briefing.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum FinanceBand {
    UnderOneThousand,
    UnderTenThousand,
    TenThousandOrMore,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StrengthBand {
    pub min: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max: Option<u64>,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Report {
    pub organization: String,
    pub observed_on: u32,
    pub finance: FinanceBand,
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub process_clues: BTreeSet<String>,
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub material_clues: BTreeSet<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub strength: Option<StrengthBand>,
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub treaty_clues: BTreeSet<String>,
}

fn report(id: &str, org: &OrganizationSnapshot, day: u32, points: u16) -> Option<Report> {
    if points < TIER_GATES[0] {
        return None;
    }
    let h = &org.holdings;
    let mut out = Report {
        organization: id.into(),
        observed_on: day,
        finance: match h.cash_units {
            0..=999 => FinanceBand::UnderOneThousand,
            1000..=9999 => FinanceBand::UnderTenThousand,
            _ => FinanceBand::TenThousandOrMore,
        },
        process_clues: BTreeSet::new(),
        material_clues: BTreeSet::new(),
        strength: None,
        treaty_clues: BTreeSet::new(),
    };
    if points >= TIER_GATES[1] {
        out.process_clues = h.process_clues.clone();
        out.material_clues = h.material_clues.clone();
    }
    if points >= TIER_GATES[2] {
        let (min, max) = match h.personnel {
            0..=99 => (0, Some(99)),
            100..=999 => (100, Some(999)),
            1000..=9999 => (1000, Some(9999)),
            _ => (10000, None),
        };
        out.strength = Some(StrengthBand { min, max });
    }
    if points >= TIER_GATES[3] {
        out.treaty_clues = h.treaty_clues.clone();
    }
    Some(out)
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
struct Notebook {
    points: BTreeMap<String, u16>,
    reports: BTreeMap<String, Report>,
}

/// Persistent host-only state. Saves preserve prior *observations*, not live
/// subscriptions to private world fields. Skip-days never grant retroactive intel.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "CovertSave")]
pub struct CovertState {
    last_day: Option<u32>,
    books: BTreeMap<String, Notebook>,
    // One receipt for each authority/target/district episode, not one per tick.
    active: BTreeMap<String, BTreeMap<String, String>>,
    cases: BTreeMap<String, Vec<CaseReceipt>>,
}

// Briefing presents these cached observations, so restore enforces the same
// visible tier and coarse-band constraints as newly produced reports.
#[derive(Deserialize)]
struct CovertSave {
    last_day: Option<u32>,
    books: BTreeMap<String, Notebook>,
    active: BTreeMap<String, BTreeMap<String, String>>,
    cases: BTreeMap<String, Vec<CaseReceipt>>,
}

impl TryFrom<CovertSave> for CovertState {
    type Error = &'static str;

    fn try_from(save: CovertSave) -> Result<Self, Self::Error> {
        let last = save.last_day.unwrap_or(0);
        for notebook in save.books.values() {
            for (id, &points) in &notebook.points {
                if points == 0 || points > TIER_GATES[3]
                    || (points >= TIER_GATES[0]) != notebook.reports.contains_key(id)
                {
                    return Err("inconsistent intelligence report tier");
                }
            }
            for (id, observed) in &notebook.reports {
                let points = notebook.points.get(id).copied().unwrap_or(0);
                if observed.organization != *id
                    || observed.observed_on == 0
                    || observed.observed_on > last
                    || points < TIER_GATES[0]
                    || (points < TIER_GATES[1]
                        && !(observed.process_clues.is_empty() && observed.material_clues.is_empty()))
                    || (points >= TIER_GATES[2]) != observed.strength.is_some()
                    || observed.strength.is_some_and(|band| {
                        !matches!((band.min, band.max), (0, Some(99)) | (100, Some(999))
                            | (1000, Some(9999)) | (10000, None))
                    })
                    || (points < TIER_GATES[3] && !observed.treaty_clues.is_empty())
                {
                    return Err("invalid redacted intelligence report");
                }
            }
        }
        Ok(Self {
            last_day: save.last_day,
            books: save.books,
            active: save.active,
            cases: save.cases,
        })
    }
}
impl CovertState {
    pub fn advance(&mut self, world: &WorldDay) -> Result<(), Error> {
        if self.last_day.is_some_and(|d| world.day <= d) {
            return Err(Error::OutOfOrderDay);
        }
        world.validate()?; // Every failure returns before the first write.
        let mut active: BTreeMap<String, BTreeMap<String, String>> = BTreeMap::new();
        for (target, org) in &world.organizations {
            let district = &world.districts[&org.district];
            if !exposed(org.action_marks, district.invested_points, org.concealment) {
                continue;
            }
            let who = &district.investigating_authority;
            if self.active.get(who).and_then(|m| m.get(target)) != Some(&org.district) {
                self.cases
                    .entry(who.clone())
                    .or_default()
                    .push(CaseReceipt {
                        day: world.day,
                        authority: who.clone(),
                        organization: target.clone(),
                        located_district: org.district.clone(),
                        disposition: CaseDisposition::LocatedForInquiry,
                    });
            }
            active
                .entry(who.clone())
                .or_default()
                .insert(target.clone(), org.district.clone());
        }
        self.active = active;
        for (viewer, contacts) in &world.contacts {
            let reachable = contacts.reachable();
            for (site, posts) in &contacts.posts {
                if !reachable.contains(site.as_str()) {
                    continue;
                }
                for (id, &points) in posts {
                    let org = &world.organizations[id];
                    if org.district != *site || points == 0 {
                        continue;
                    }
                    let book = self.books.entry(viewer.clone()).or_default();
                    let earned = book.points.entry(id.clone()).or_default();
                    *earned = earned
                        .saturating_add(points.min(MAX_DAILY_POINTS))
                        .min(TIER_GATES[3]);
                    if let Some(observed) = report(id, org, world.day, *earned) {
                        book.reports.insert(id.clone(), observed);
                    }
                }
            }
        }
        self.last_day = Some(world.day);
        Ok(())
    }

    /// Return no row for unrevealed targets, not a hidden marker or a placeholder.
    /// Views use registered game actor identity supplied by the trusted caller;
    /// this is not an external authentication service.
    pub fn briefing(&self, viewer: &str) -> Vec<&Report> {
        self.books
            .get(viewer)
            .map_or_else(Vec::new, |b| b.reports.values().collect())
    }

    /// A case is delivered to the appropriate simulated authority only; opening
    /// it does not publish a counter, teach the officer a recipe or remove anyone.
    pub fn case_receipts(&self, authority: &str) -> &[CaseReceipt] {
        self.cases.get(authority).map_or(&[], Vec::as_slice)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn set(xs: &[&str]) -> BTreeSet<String> {
        xs.iter().map(|s| s.to_string()).collect()
    }
    fn bytes<T: Serialize>(x: &T) -> Vec<u8> {
        serde_json::to_vec(x).unwrap()
    }
    fn district(a: &str, n: u16) -> District {
        District {
            investigating_authority: a.into(),
            invested_points: n,
        }
    }
    fn scenario() -> WorldDay {
        WorldDay {
            day: 1,
            districts: BTreeMap::from([
                ("home".into(), district("A", 100)),
                ("transit".into(), district("B", 0)),
                ("target".into(), district("C", 2)),
            ]),
            organizations: BTreeMap::from([(
                "guild".into(),
                OrganizationSnapshot {
                    district: "target".into(),
                    openness_bp: 4999,
                    concealment: 8,
                    action_marks: ActionMarks {
                        liaison: 1,
                        equipment_transfer: 1,
                        mobilization: 2,
                        missing_paper: 2,
                    },
                    holdings: Holdings {
                        cash_units: 4135,
                        personnel: 835,
                        process_clues: set(&["observed-weaving"]),
                        material_clues: set(&["observed-cloth"]),
                        treaty_clues: set(&["observed-negotiation"]),
                    },
                },
            )]),
            contacts: BTreeMap::from([(
                "person-a".into(),
                Contacts {
                    home: "home".into(),
                    links: BTreeMap::from([
                        ("home".into(), set(&["transit"])),
                        ("transit".into(), set(&["target"])),
                    ]),
                    posts: BTreeMap::from([(
                        "target".into(),
                        BTreeMap::from([("guild".into(), 4)]),
                    )]),
                },
            )]),
        }
    }
    fn days(state: &mut CovertState, w: &mut WorldDay, n: u32) {
        for _ in 0..n {
            state.advance(w).unwrap();
            w.day += 1;
        }
    }
    fn org(w: &mut WorldDay) -> &mut OrganizationSnapshot {
        w.organizations.get_mut("guild").unwrap()
    }
    fn person(w: &mut WorldDay) -> &mut Contacts {
        w.contacts.get_mut("person-a").unwrap()
    }

    #[test]
    fn public_threshold_is_inclusive_and_map_has_no_personal_dossier() {
        let mut w = scenario();
        for (op, shown) in [
            (0, false),
            (4999, false),
            (5000, true),
            (5001, true),
            (10000, true),
        ] {
            org(&mut w).openness_bp = op;
            let v = w.public_counters().unwrap();
            assert_eq!(v.len(), usize::from(shown));
            if shown {
                assert_eq!(
                    serde_json::to_value(v).unwrap(),
                    serde_json::json!([{"organization":"guild","district":"target"}])
                );
            }
        }
    }
    #[test]
    fn equality_is_not_detection_and_uses_every_kind_of_mark() {
        let marks = scenario().organizations["guild"].action_marks;
        assert_eq!(marks.total(), 6);
        assert!(!exposed(marks, 2, 8));
        assert!(exposed(marks, 3, 8));
        assert!(!exposed(ActionMarks::default(), 0, 0));
    }
    #[test]
    fn marks_and_authority_points_never_reverse_the_detection_direction() {
        for t in 0..22 {
            for p in 0u16..10 {
                for m in 0u16..10 {
                    let base = ActionMarks {
                        liaison: m,
                        ..Default::default()
                    };
                    if exposed(base, p, t) {
                        assert!(exposed(
                            ActionMarks {
                                liaison: m + 1,
                                ..base
                            },
                            p,
                            t
                        ));
                        assert!(exposed(base, p + 1, t));
                    }
                }
            }
        }
    }
    #[test]
    fn concealment_only_reduces_exposure_and_wide_sums_do_not_wrap() {
        let m = ActionMarks {
            liaison: u16::MAX,
            equipment_transfer: u16::MAX,
            mobilization: u16::MAX,
            missing_paper: u16::MAX,
        };
        let threshold = 5 * u32::from(u16::MAX);
        assert!(exposed(m, u16::MAX, threshold - 1));
        assert!(!exposed(m, u16::MAX, threshold));
        let a = scenario().organizations["guild"].action_marks;
        for t in 0..100 {
            if !exposed(a, 7, t) {
                assert!(!exposed(a, 7, t + 1));
            }
        }
        assert!(!exposed(a, u16::MAX, u32::MAX));
    }
    #[test]
    fn location_receipt_is_scoped_to_the_district_authority_and_not_a_map_counter() {
        let mut w = scenario();
        let mut s = CovertState::default();
        s.advance(&w).unwrap();
        assert!(s.case_receipts("A").is_empty());
        assert!(s.case_receipts("C").is_empty());
        w.day = 2;
        org(&mut w).action_marks.liaison += 1;
        s.advance(&w).unwrap();
        assert_eq!(
            s.case_receipts("C"),
            &[CaseReceipt {
                day: 2,
                authority: "C".into(),
                organization: "guild".into(),
                located_district: "target".into(),
                disposition: CaseDisposition::LocatedForInquiry
            }]
        );
        assert!(s.case_receipts("person-a").is_empty());
        assert!(w.public_counters().unwrap().is_empty());
    }
    #[test]
    fn open_case_survives_restore_without_a_second_receipt_and_can_reopen_after_quiet() {
        let mut s = CovertState::default();
        let mut w = scenario();
        org(&mut w).concealment = 7;
        days(&mut s, &mut w, 1);
        s = serde_json::from_slice(&bytes(&s)).unwrap();
        days(&mut s, &mut w, 1);
        assert_eq!(s.case_receipts("C").len(), 1);
        org(&mut w).concealment = 8;
        days(&mut s, &mut w, 1);
        org(&mut w).concealment = 7;
        days(&mut s, &mut w, 1);
        assert_eq!(
            s.case_receipts("C")
                .iter()
                .map(|r| r.day)
                .collect::<Vec<_>>(),
            vec![1, 4]
        );
    }
    #[test]
    fn wrong_site_disconnected_network_and_zero_intake_earn_no_points() {
        for failure in 0..4 {
            let mut w = scenario();
            let c = person(&mut w);
            match failure {
                0 => {
                    c.links.remove("transit");
                }
                1 => {
                    let wrong = c.posts.remove("target").unwrap();
                    c.posts.insert("transit".into(), wrong);
                }
                2 => {
                    c.posts.get_mut("target").unwrap().insert("guild".into(), 0);
                }
                _ => {
                    c.links.clear();
                    c.links.insert("target".into(), set(&["home"]));
                }
            }
            let mut s = CovertState::default();
            days(&mut s, &mut w, 8);
            assert_eq!(bytes(&s.briefing("person-a")), b"[]");
        }
    }
    #[test]
    fn two_actual_paths_or_cycles_do_not_multiply_a_single_posts_credit() {
        let mut w = scenario();
        person(&mut w)
            .links
            .get_mut("home")
            .unwrap()
            .insert("target".into());
        person(&mut w)
            .links
            .insert("target".into(), set(&["home", "transit"]));
        let mut s = CovertState::default();
        days(&mut s, &mut w, 1);
        assert_eq!(s.books["person-a"].points["guild"], 4);
        assert!(s.briefing("person-a")[0].process_clues.is_empty());
    }
    #[test]
    fn no_map_label_or_report_before_first_gate_and_no_national_sharing() {
        let mut w = scenario();
        person(&mut w)
            .posts
            .get_mut("target")
            .unwrap()
            .insert("guild".into(), 1);
        let other = Contacts {
            home: "target".into(),
            links: BTreeMap::new(),
            posts: BTreeMap::new(),
        };
        w.contacts.insert("local-neighbor".into(), other);
        let mut s = CovertState::default();
        days(&mut s, &mut w, 3);
        assert_eq!(bytes(&s.briefing("person-a")), b"[]");
        days(&mut s, &mut w, 1);
        assert_eq!(s.briefing("person-a").len(), 1);
        assert_eq!(bytes(&s.briefing("local-neighbor")), b"[]");
    }
    #[test]
    fn all_four_tiers_release_only_their_own_categories_and_never_exact_values() {
        let mut w = scenario();
        let mut s = CovertState::default();
        for tier in 1..=4 {
            days(&mut s, &mut w, 1);
            let v = serde_json::to_value(s.briefing("person-a")).unwrap();
            let v = &v[0];
            assert_eq!(v.get("finance").unwrap(), "UnderTenThousand");
            assert_eq!(v.get("process_clues").is_some(), tier >= 2);
            assert_eq!(v.get("material_clues").is_some(), tier >= 2);
            assert_eq!(v.get("strength").is_some(), tier >= 3);
            assert_eq!(v.get("treaty_clues").is_some(), tier >= 4);
            if tier >= 3 {
                assert_eq!(v["strength"], serde_json::json!({"min":100,"max":999}));
            }
            let json = v.to_string();
            assert!(
                !json.contains("4135")
                    && !json.contains("835")
                    && !json.contains("████")
                    && !json.contains('?')
            );
        }
    }
    #[test]
    fn low_tier_bytes_do_not_change_when_protected_facts_change_or_an_unknown_target_appears() {
        let mut a = scenario();
        let mut b = a.clone();
        let h = &mut org(&mut b).holdings;
        h.cash_units += 1;
        h.personnel = 99_876;
        h.material_clues = set(&["secret-x"]);
        h.process_clues = set(&["secret-y"]);
        h.treaty_clues = set(&["secret-z"]);
        b.organizations
            .insert("hidden-other".into(), b.organizations["guild"].clone());
        let mut sa = CovertState::default();
        let mut sb = sa.clone();
        days(&mut sa, &mut a, 1);
        days(&mut sb, &mut b, 1);
        assert_eq!(
            bytes(&sa.briefing("person-a")),
            bytes(&sb.briefing("person-a"))
        );
        assert_eq!(
            bytes(&sa.briefing("unrelated")),
            bytes(&sb.briefing("unrelated"))
        );
    }
    #[test]
    fn reload_preserves_low_tier_bytes_and_validates_redaction_levels() {
        let mut world = scenario();
        let mut state = CovertState::default();
        days(&mut state, &mut world, 1);
        let reopened: CovertState = serde_json::from_slice(&bytes(&state)).unwrap();
        assert_eq!(bytes(&reopened.briefing("person-a")), bytes(&state.briefing("person-a")));

        let mut wrong_tier = serde_json::to_value(&state).unwrap();
        wrong_tier["books"]["person-a"]["reports"]["guild"]["treaty_clues"] =
            serde_json::json!(["unavailable-in-current-tier"]);
        assert!(serde_json::from_value::<CovertState>(wrong_tier).is_err());

        days(&mut state, &mut world, 2);
        let mut invalid_band = serde_json::to_value(&state).unwrap();
        invalid_band["books"]["person-a"]["reports"]["guild"]["strength"] =
            serde_json::json!({"min": 835, "max": 835});
        assert!(serde_json::from_value::<CovertState>(invalid_band).is_err());
    }
    #[test]
    fn no_live_updates_to_reports_after_contact_is_lost() {
        let mut w = scenario();
        let mut s = CovertState::default();
        days(&mut s, &mut w, 4);
        let old = bytes(&s.briefing("person-a"));
        person(&mut w).links.clear();
        org(&mut w).holdings.cash_units = u64::MAX;
        org(&mut w).holdings.treaty_clues.clear();
        days(&mut s, &mut w, 2);
        assert_eq!(bytes(&s.briefing("person-a")), old);
    }
    #[test]
    fn skip_days_do_not_credit_guessed_contacts_and_duplicate_days_have_no_side_effects() {
        let mut w = scenario();
        let mut s = CovertState::default();
        person(&mut w)
            .posts
            .get_mut("target")
            .unwrap()
            .insert("guild".into(), u16::MAX);
        s.advance(&w).unwrap();
        w.day = 200;
        s.advance(&w).unwrap();
        assert_eq!(s.books["person-a"].points["guild"], 8);
        let before = bytes(&s);
        assert_eq!(s.advance(&w), Err(Error::OutOfOrderDay));
        w.day = 2;
        assert_eq!(s.advance(&w), Err(Error::OutOfOrderDay));
        assert_eq!(bytes(&s), before);
    }
    #[test]
    fn invalid_input_is_atomic_including_receipts_and_future_views() {
        let mut w = scenario();
        let mut s = CovertState::default();
        days(&mut s, &mut w, 1);
        let before = bytes(&s);
        org(&mut w).concealment = 0;
        person(&mut w)
            .posts
            .get_mut("target")
            .unwrap()
            .insert("unknown".into(), 1);
        assert_eq!(s.advance(&w), Err(Error::BadPost));
        assert_eq!(bytes(&s), before);
        person(&mut w).posts.clear();
        org(&mut w).openness_bp = 10001;
        assert_eq!(s.advance(&w), Err(Error::BadOrganization));
        assert_eq!(bytes(&s), before);
        assert_eq!(w.public_counters(), Err(Error::BadOrganization));
    }
    #[test]
    fn branch_after_restore_is_byte_identical_and_order_is_canonical() {
        let mut w = scenario();
        for k in ["z", "a"] {
            let mut o = w.organizations["guild"].clone();
            o.concealment = 0;
            o.openness_bp = 10000;
            w.organizations.insert(k.into(), o);
            person(&mut w)
                .posts
                .get_mut("target")
                .unwrap()
                .insert(k.into(), 4);
        }
        let mut left = CovertState::default();
        days(&mut left, &mut w, 1);
        let snap = bytes(&left);
        let mut right: CovertState = serde_json::from_slice(&snap).unwrap();
        assert_eq!(bytes(&right), snap);
        let mut reversed = w.clone();
        reversed.organizations = w
            .organizations
            .iter()
            .rev()
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect();
        days(&mut left, &mut w, 4);
        days(&mut right, &mut reversed, 4);
        assert_eq!(bytes(&left), bytes(&right));
        assert_eq!(
            right
                .briefing("person-a")
                .iter()
                .map(|r| r.organization.as_str())
                .collect::<Vec<_>>(),
            ["a", "guild", "z"]
        );
        assert_eq!(
            w.public_counters()
                .unwrap()
                .iter()
                .map(|r| r.organization.as_str())
                .collect::<Vec<_>>(),
            ["a", "z"]
        );
    }
}

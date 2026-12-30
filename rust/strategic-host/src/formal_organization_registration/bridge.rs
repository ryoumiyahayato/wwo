//! Shared world queries and reconstruction of the native organization snapshot.
use super::*;
use crate::formal_clock::MINUTES_PER_DAY;

impl InitialWorld {
    pub(super) fn civic_network(&self, key: &str) -> io::Result<&Network> {
        self.organization_members.civic_registry.networks.get(key).ok_or_else(|| invalid("unknown civic network"))
    }

    pub fn civic_registration(&self, key: &str) -> Option<&CivicRegistration> {
        Some(&self.civic_network(key).ok()?.registration)
    }

    pub fn chapter_registration(&self, id: &str) -> Option<&CivicRegistration> {
        let network = self.civic_network(network_key(id)?).ok()?;
        network.live.contains_key(id).then_some(&network.registration)
    }

    pub fn chapter_has_mandate(&self, id: &str) -> bool {
        self.civic_chapter(id).is_some_and(|c| c.state == CivicState::Active && c.mandate.is_some())
    }

    pub fn civic_chapters(&self, key: &str) -> impl Iterator<Item = (&str, &Chapter)> {
        self.civic_network(key).into_iter().flat_map(|net| net.live.iter().map(|(id, c)| (id.as_str(), c)))
    }

    pub fn civic_chapter(&self, id: &str) -> Option<&Chapter> {
        self.civic_network(network_key(id)?).ok()?.live.get(id)
    }

    pub(in crate::formal_bootstrap) fn civic_chapter_mut(&mut self, id: &str) -> Option<&mut Chapter> {
        self.organization_members.civic_registry.networks.get_mut(network_key(id)?)?.live.get_mut(id)
    }

    pub fn civic_retirement(&self, id: &str) -> Option<&Retirement> {
        self.organization_members.civic_registry.retired.get(id)
    }

    pub(in crate::formal_bootstrap) fn civic_retired(&self, id: &str) -> bool {
        self.civic_retirement(id).is_some()
    }

    pub fn civic_legality(&self, id: &str) -> Option<CivicLegality> {
        if self.civic_retired(id) {
            return None;
        }
        if self.civic_chapter(id).is_some() {
            return Some(self.civic_registration(network_key(id)?)?.legality);
        }
        Some(self.civic_organization(id)?.legality)
    }

    pub fn civic_state(&self, id: &str) -> Option<CivicState> {
        if self.civic_retired(id) {
            return Some(CivicState::Dissolved);
        }
        if let Some(chapter) = self.civic_chapter(id) {
            return Some(chapter.state);
        }
        if let Some(union) = self.labor_union(id) {
            return Some(if union.dissolved() { CivicState::Dissolved } else { CivicState::Active });
        }
        if let Some(chamber) = self.chamber(id) {
            return Some(if chamber.members().next().is_some() { CivicState::Active } else { CivicState::Dormant });
        }
        self.civic_organization(id).map(|_| CivicState::Active)
    }

    pub(super) fn validate_registration(&self, key: &str, r: &CivicRegistration) -> io::Result<()> {
        let gov = self.government_scaffold(r.anchor).ok_or_else(|| invalid("unknown civic jurisdiction"))?;
        let rules = r.charter;
        if !r.kind.is_civic()
            || r.name.trim().is_empty()
            || r.name.len() > 240
            || !r.platform.valid()
            || !(1..=MAX_ROLL).contains(&rules.quorum)
            || !(1..=MAX_ROLL).contains(&rules.daily_capacity)
            || !(1..=MAX_AMOUNT).contains(&rules.entry_fee)
            || rules.persistence == 0
            || rules.reunion_bp >= rules.split_bp
            || rules.split_bp > 5000
        {
            return Err(invalid("invalid civic charter or platform"));
        }
        if key.starts_with("civic_") {
            let id = chapter_id(key, 1);
            let c = self.civic_organization(&id).ok_or_else(|| invalid("unknown opening association"))?;
            if c.polity != gov.polity
                || c.legality != r.legality
                || c.organization_kind != r.kind
                || c.name_zh != r.name
                || self.organization_directory.rows[&id].place != r.place
            {
                return Err(invalid("altered opening civic identity"));
            }
        } else {
            let location = self.character_location_at(&r.place);
            // Some geographic anchors have a registered district but no city or cabinet.
            let district = location
                .admin_id
                .or_else(|| self.district_resources.by_region.get(&r.place).copied())
                .and_then(|id| self.district_government_scaffold(id));
            if !key.strip_prefix(&format!("movement_{}_", r.anchor.0)).is_some_and(|s| local_id(s) && s.len() <= 96)
                || !district.map_or_else(|| location.polity_id == Some(gov.polity.as_str()), |g| g.anchor == r.anchor)
            {
                return Err(invalid("unregistered civic place or jurisdiction"));
            }
        }
        Ok(())
    }

    pub(super) fn chapter_identity(&self, id: &str, r: &CivicRegistration) -> io::Result<Option<Organization>> {
        if self.civic_organization(id).is_some() {
            return Ok(None);
        }
        if self.organization_directory.rows.contains_key(id) || self.runtime_organizations.contains_key(id) {
            return Err(invalid("duplicate civic identity"));
        }
        let gov = self.government_scaffold(r.anchor).ok_or_else(|| invalid("unknown civic jurisdiction"))?;
        let unit = self
            .sources
            .polity_population_bindings()
            .get(&gov.polity)
            .ok_or_else(|| invalid("missing civic population binding"))?
            .clone();
        Ok(Some(Organization {
            id: id.into(),
            name: r.name.clone(),
            place: r.place.clone(),
            kind: r.kind,
            unit,
            basis: "实名联署登记",
            firm: None,
            site: None,
            account: None,
            goods: vec![],
            jobs: vec![],
            officer: None,
            opening_member: None,
            historical_office: None,
            terms: None,
        }))
    }

    pub(in crate::formal_bootstrap::organization_registration) fn restore_civic_registry(&mut self) -> io::Result<()> {
        let day = self.clock.current_day();
        let registry = &self.organization_members.civic_registry;
        let mut counts = BTreeMap::<&str, u64>::new();
        for (key, net) in &registry.networks {
            let r = &net.registration;
            self.validate_registration(key, r)?;
            if net.live.len() > 2
                || net.size() > MAX_ROLL
                || !(0..=day).contains(&net.last_day)
                || net.live.len() != 1 && net.dissent_days != 0
                || i64::from(net.dissent_days) > net.last_day
                || key.starts_with("civic_") && net.serial == 0
            {
                return Err(invalid("invalid saved civic network or date"));
            }
            let mut members = BTreeSet::new();
            let subscriptions = format!("civic_day:{key}:");
            let founding = format!("civic_open:{key}:");
            for (id, c) in &net.live {
                if c.serial == 0
                    || c.serial > net.serial
                    || chapter_id(key, c.serial) != *id
                    || !(0..=net.last_day).contains(&c.founded)
                    || registry.retired.contains_key(id)
                    || c.state == CivicState::Dissolved
                    || !c.platform.valid()
                    || !c.members.contains(&c.coordinator)
                    || c.state == CivicState::Active && c.members.len() < r.charter.quorum
                    || c.members.iter().any(|p| {
                        !members.insert(p)
                            || !self.identities.contains_key(p)
                            || self.ledger.default_account(p).is_none()
                            || !self.person_age_years(p).is_ok_and(|a| a >= 18)
                            || !self.ledger.personal_receipts(p).any(|receipt| {
                                !receipt.incoming
                                    && receipt.reference == "civic_entry"
                                    && (receipt.id.starts_with(&subscriptions) || receipt.id.starts_with(&founding))
                            })
                    })
                    || c.mandate.as_ref().is_some_and(|m| !m.valid(self, r, c.founded))
                {
                    return Err(invalid("invalid chapter, mandate or named roll"));
                }
                if let Some(org) = self.chapter_identity(id, r)? {
                    self.runtime_organizations.insert(id.clone(), org);
                }
                let opening = format!("civic_open:{key}");
                let close = format!("civic_day:{key}:{}", c.founded);
                if self.organization_fund(id).is_none()
                    || !(c.serial == 1 && self.ledger.has_payment_batch(&opening)
                        || self.ledger.has_payment_batch(&close))
                {
                    return Err(invalid("chapter lacks its opening settlement"));
                }
            }
            counts.insert(key, net.live.len() as u64);
            if let Some(q) = &net.pending {
                self.validate_close(net, q)?;
            }
        }
        for (id, retired) in &registry.retired {
            let key = network_key(id).ok_or_else(|| invalid("unknown retired network"))?;
            let net = self.civic_network(key)?;
            let serial = if id == &chapter_id(key, 1) {
                1
            } else {
                id.strip_prefix("organization:chapter_")
                    .and_then(|s| s.split_once('_'))
                    .and_then(|(s, _)| s.parse().ok())
                    .ok_or_else(|| invalid("invalid retired serial"))?
            };
            if serial == 0
                || serial > net.serial
                || id != &chapter_id(key, serial)
                || !(0..=day).contains(&retired.day)
                || !(0..=MAX_AMOUNT).contains(&retired.returned)
                || self.organization_fund(id).is_none_or(|b| b.cash != 0)
                || retired.recipients.len() > MAX_ROLL
                || retired.recipients.is_empty() != retired.successor.is_some()
                || retired.batch != format!("civic_day:{key}:{}", retired.day)
                    && retired.batch != format!("civic_exit:{id}")
                || !self.ledger.has_payment_batch(&retired.batch)
            {
                return Err(invalid("invalid civic retirement"));
            }
            let check = |suffix: &str, to: &str, value: i64, kind: &str, purpose: &str| {
                let tx = format!("{}:{suffix}", retired.batch);
                if value == 0 {
                    return self.ledger.payment(&tx).is_none();
                }
                self.ledger.has_payment(&tx, &fund_account(id), to, value, kind, purpose)
                    && self.ledger.payment_minute(&tx).is_some_and(|m| m / MINUTES_PER_DAY == retired.day)
            };
            if let Some(successor) = &retired.successor {
                if !net.live.contains_key(successor) && !registry.retired.contains_key(successor)
                    || network_key(successor) != Some(key)
                    || successor == id
                    || registry.retired.get(successor).is_some_and(|r| r.day < retired.day)
                    || !check(
                        &format!("merge:{id}"),
                        &fund_account(successor),
                        retired.returned,
                        "asset_trade",
                        "civic_merger",
                    )
                {
                    return Err(invalid("invalid merger settlement"));
                }
            }
            for (p, amount) in retired.shares() {
                if !self.identities.contains_key(p)
                    || !check(
                        &format!("refund:{id}:{p}"),
                        &self.personal_fund(p)?,
                        amount,
                        "crisis_relief",
                        "civic_refund",
                    )
                {
                    return Err(invalid("refund differs from Ledger"));
                }
            }
            *counts.get_mut(key).unwrap() += 1;
        }
        if registry.networks.iter().any(|(k, n)| counts[k.as_str()] != n.serial) {
            return Err(invalid("missing civic serial or retirement"));
        }
        for id in self.ledger.organization_fund_ids() {
            let Some(key) = network_key(id) else { continue };
            if (id.starts_with("organization:chapter_")
                || id.starts_with("organization:movement_")
                || self.ledger.has_payment_batch(&format!("civic_open:{key}")))
                && self.civic_chapter(id).is_none()
                && !self.civic_retired(id)
            {
                return Err(invalid("orphaned civic fund"));
            }
        }
        Ok(())
    }
}

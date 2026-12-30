//! Read the owner, operating account, permit and district separately. These
//! views never register a site, assign an office or create a payment.
use super::{EnterpriseStatus, InitialWorld, Kind, Org, OrgId, Owner};
use crate::{
    administrative::{AdminId, Occupation},
    formal_bootstrap::{organization_registration::historical_offices, CityParcel, ConstructionKind, ConstructionPhase},
    org_core::Principal,
};

impl InitialWorld {
    fn holding_organization(&self, key: &str) -> Option<&Org> {
        if !key.starts_with("firm:") { return self.org_registry.reporting_row(key); }
        // Commissioned factories can be absent from the opening alias table.
        if let Some(plant) = self.funded_site_base(key) {
            return self.org_registry.reporting_row(&plant.organization());
        }
        self.org_registry.reporting_row(self.work_opening.organization(key)?)
    }

    pub(in crate::formal_bootstrap) fn knows_holding(&self, org: &Org) -> bool {
        if !matches!(org.kind(), Kind::Enterprise | Kind::Bank | Kind::Exchange) { return false; }
        let holder = |key: &str| {
            let owner = self.estate_owner(key);
            owner == self.player || self.holding_organization(owner).is_some_and(|o|
                self.org_registry.office_held_by(o.id(), &self.player) || self.council_member(o.id(), &self.player))
        };
        let raw = org.id().as_str();
        if self.par_register(raw).is_some_and(|(_, owners)| owners.keys().any(|owner| holder(owner))) { return true; }
        if let Some(eq) = self.enterprise_equity(raw) {
            return eq.shares.iter().any(|(key, share)| *share > 0 && holder(key));
        }
        if let Some(payer) = self.ledger.payment_party(&format!("partnership:{raw}"), true) {
            return holder(payer);
        }
        match org.owner() {
            Owner::Person(person) => holder(person),
            _ => self.proprietor(org).as_deref().is_some_and(holder),
        }
    }

    pub(in crate::formal_bootstrap) fn holding_party(&self, key: &str) -> String {
        if let Some(org) = self.holding_organization(key) { return self.council_name(org.id()); }
        if let Some((s, _)) = self.fiscal_subject(key) { return s.name.clone(); }
        if self.political_organization(key).is_some() { return self.organization_display_name(key, false); }
        "登记名称待核".into()
    }

    pub(in crate::formal_bootstrap) fn council_shareholder_name(&self, id: &OrgId, key: &str) -> String {
        let holder = self.estate_owner(key);
        if holder == self.player { return "本人".into(); }
        if holder.starts_with("person:") {
            return self.principal_name(id, &Principal::Person(holder.to_owned()));
        }
        self.holding_party(holder)
    }

    pub(super) fn holding_title(&self, row: &Org) -> Vec<String> {
        if !matches!(row.kind(), Kind::Enterprise | Kind::Bank | Kind::Exchange) { return Vec::new(); }
        let raw = row.id().as_str();
        let mut lines = Vec::new();
        let owner = |key: &str| self.council_shareholder_name(row.id(), key);
        if let Some(weights) = self.mixed_capital(raw) {
            let total = weights.values().sum::<u64>();
            for (holder, n) in weights {
                let name = if holder.is_empty() { "开局集体出资".to_owned() } else { owner(&holder) };
                let label = if n > total / 2 { "控股" } else { "出资" };
                lines.push(format!("{label}  {name}  {:.2}% · 票权 {n}/{total}", 100.0 * n as f64 / total as f64));
            }
        } else if let Some(eq) = self.enterprise_equity(raw) {
            if let Some((holder, share)) = eq.shares.iter().max_by_key(|(_, share)| **share) {
                let label = if *share > 5000 { "控股股东" } else { "最大持股" };
                lines.push(format!("股东 {} 名 · {label} {}  {:.2}%", eq.shares.len(), owner(holder),
                    f64::from(*share) / 100.));
            }
        } else if let Some(payer) = self.ledger.payment_party(&format!("partnership:{raw}"), true) {
            lines.push(format!("合伙出资权益  {}", owner(payer)));
        } else {
            match row.owner() {
                Owner::Organization(org) => lines.push(format!("登记产权方  {}", owner(org.as_str()))),
                Owner::Person(person) => lines.push(format!("登记业主  {}", owner(person))),
                _ => {
                    if let Some(sponsor) = self.construction_title(raw) {
                        lines.push(format!("建厂委托方  {}", self.holding_party(sponsor)));
                    } else if let Some(person) = self.organization(raw).and_then(|org|
                        org.principal().filter(|p| self.registered_site_owner(org, p))) {
                        lines.push(format!("登记业主  {}", owner(person)));
                    }
                }
            }
        }
        if let Some(treasury) = row.treasury() {
            lines.push(format!("财政归口  {}", self.holding_party(treasury.as_str())));
        }
        lines
    }

    pub(super) fn holding_jurisdiction(&self, district: AdminId) -> String {
        let Some(state) = self.administration().get(district) else { return "辖区待核".into() };
        let legal = state.legal_polity_id.as_deref().map(|p| {
            self.government_scaffold_for_polity(p).map(|s| s.name.clone()).or_else(||
                self.organization_directory.governments.for_polity(p).map(|g| self.holding_party(g)))
                .unwrap_or_else(|| p.to_owned())
        }).unwrap_or_else(|| "未登记".into());
        let actual = if state.contested { "争议中".into() } else {
            self.jurisdiction_controller(district).map(|g| self.holding_party(g))
                .unwrap_or_else(|| "未确认".into())
        };
        let status = if state.occupation == Occupation::Occupied { " · 已占领" }
            else if !state.occupied_sites.is_empty() { " · 区内有据点被占" } else { "" };
        format!("法定辖区 {legal} · 现管辖 {actual}{status}")
    }

    /// A shareholder can see its own stake without gaining access to another
    /// organization's internal accounts, contracts or payroll.
    pub fn council_holding_details(&self, id: &OrgId) -> Vec<String> {
        let Ok(row) = self.org_registry.live(id) else { return Vec::new() };
        let raw = id.as_str();
        let mut lines = Vec::new();
        if self.council_access(id) < 75 {
            if let Some(weights) = self.mixed_capital(raw) {
                let total = weights.values().sum::<u64>();
                for (key, n) in weights {
                    if key == self.player || self.holding_organization(&key).is_some_and(|org|
                        self.org_registry.office_held_by(org.id(), &self.player)) {
                        lines.push(format!("{}出资 {:.2}%", self.council_shareholder_name(id, &key),
                            100.0 * n as f64 / total as f64));
                    }
                }
            } else if let Some(eq) = self.enterprise_equity(raw) {
                for (key, share) in &eq.shares {
                    let owner = self.estate_owner(key);
                    if owner == self.player || self.holding_organization(owner).is_some_and(|org|
                        self.org_registry.office_held_by(org.id(), &self.player)) {
                        lines.push(format!("{}持股 {:.2}%", self.council_shareholder_name(id, key),
                            f64::from(*share) / 100.));
                    }
                }
            }
            return lines;
        }
        if self.organization_operating(raw) {
            lines.extend(self.holding_title(row));
            if matches!(row.kind(), Kind::Enterprise | Kind::Bank | Kind::Exchange) {
                if let Some(principal) = self.org_registry.office_holder(id) {
                    let status = if self.org_registry.office_is_acting(id) { "代理负责人" } else { "现任负责人" };
                    let name = match &principal {
                        Principal::Organization(k) => self.holding_party(k.as_str()),
                        _ => self.principal_name(id, &principal),
                    };
                    lines.push(format!("{status} {name} · 职务掌控 {}%", self.org_registry.office_control(id)));
                }
            }
        }
        if row.kind() == Kind::Guild {
            for issuer in self.subscription_issuers() {
                let n = self.organization_capital(raw, issuer);
                if n <= 0 { continue; }
                let name = self.holding_party(issuer);
                let registered = self.mixed_capital(issuer).and_then(|weights| {
                    let total = weights.values().sum::<u64>();
                    weights.get(raw).map(|share| format!("资本票权 {:.2}%", 100.0 * *share as f64 / total as f64))
                }).unwrap_or_else(|| "当前无有效资本票权".into());
                lines.push(format!("认购 {name} · {n} 份 · {registered}"));
            }
        }
        if row.kind().is_government() || matches!(row.kind(), Kind::Enterprise | Kind::Bank | Kind::Exchange | Kind::Department) {
            let firm = self.organization(raw).and_then(|org| org.firm.as_deref());
            for (company, eq) in &self.enterprises.equity {
                let share = u32::from(eq.shares.get(raw).copied().unwrap_or(0))
                    + u32::from(firm.and_then(|f| eq.shares.get(f)).copied().unwrap_or(0));
                if share == 0 { continue; }
                // A holder's own portfolio is part of its books, even if the
                // issuer does not publish its other shareholders.
                let name = self.holding_party(company);
                let status = if self.removed_factory(company) { " · 厂房已拆除" }
                    else if !self.organization_operating(company) { " · 经营权暂停" } else { "" };
                lines.push(format!("对外持股  {name}  {:.2}%{status}", f64::from(share) / 100.));
            }
            if let Some(plant) = firm.and_then(|f| self.funded_site_base(f)) {
                lines.push(format!("厂址 {} · {}", plant.site_name, self.holding_jurisdiction(plant.district_id)));
                lines.push(self.plant_operator_note(plant));
            }
            if let Some(sites) = self.private_credit().operator_assets.get(raw) {
                for site in sites.iter().filter(|k| k.as_str() != raw) {
                    let Some(record) = self.private_credit().sites.get(site) else { continue };
                    let Some(plant) = self.funded_site_base(&record.firm) else { continue };
                    if !self.industrial_principal(plant).is_some_and(|(op, _, _)| op == raw) { continue; }
                    lines.push(format!("接管经营  {} · {}", plant.site_name, self.holding_jurisdiction(plant.district_id)));
                }
            }
            self.holding_projects(raw, &mut lines);
        }
        if let Some(chamber) = self.chamber(raw) {
            for member in chamber.members() {
                let terms = if chamber.signed(member) { "已签约" } else { "未签约" };
                lines.push(format!("商会会员  {} · {terms}", self.holding_party(member)));
            }
        }
        if row.kind().is_government() || row.kind() == Kind::MilitaryUnit {
            self.holding_reserves(raw, &mut lines);
        }
        if row.kind().is_government() {
            for (left, right) in self.active_trade_agreements() {
                let partner = if left == raw { right } else if right == raw { left } else { continue };
                lines.push(format!("贸易协定  {}", self.holding_party(partner)));
            }
            for (port, host, other, _, factories) in self.commercial_ports().filter(|(_, h, o, _, _)| *h == raw || *o == raw) {
                lines.push(format!("通商口岸 {} · 许可方 {} · 获准方 {} · {}", self.place_name(port),
                    self.holding_party(host), self.holding_party(other),
                    if factories { "含设厂许可" } else { "不含设厂许可" }));
            }
        }
        lines
    }

    fn plant_operator_note(&self, plant: &crate::formal_enterprise::IndustrialPlant) -> String {
        if let Some((op, _, _)) = self.industrial_principal(plant) {
            return format!("经营与结算方  {}", self.holding_party(&op));
        }
        let raw = plant.organization();
        if self.removed_factory(&raw) { return "厂房已拆除".into(); }
        match self.private_credit().sites.get(&raw).map(|s| s.status) {
            Some(EnterpriseStatus::Administration) => "司法接管中".into(),
            Some(EnterpriseStatus::Liquidating) => "清算中".into(),
            Some(EnterpriseStatus::Closed) => "已停业清算".into(),
            _ => "暂无有效经营方".into(),
        }
    }

    fn holding_projects(&self, raw: &str, lines: &mut Vec<String>) {
        use ConstructionPhase::*;
        let branch = raw.strip_prefix("organization:construction_");
        for record in self.construction_records() {
            let p = &record.project;
            let sponsor = p.organization == raw;
            if !sponsor && !(branch.is_some() && branch == p.id.strip_prefix("construction:")) { continue; }
            let phase = record.phase();
            let kind = if p.kind == ConstructionKind::Expansion { "扩建" } else { "新厂" };
            let state = match phase { Building => "在建", Suspended => "停建", Completed => "竣工",
                Cancelled => "已撤销，原用地已释放", Removed => "已拆除，原用地已释放" };
            let [x, y] = p.parcel.parcel_id;
            let city = record.economy.as_ref().map_or("地点待核", |e| self.place_name(&e.place));
            lines.push(format!("{kind} · {city} 地块 {x},{y} · {} 平方米 · {state}", p.footprint_m2));
            if phase.holds_parcel() {
                lines.push(format!("建设委托方 {} · 工业用地登记未载明土地所有权", self.holding_party(&p.organization)));
            } else {
                lines.push(format!("原建设委托方 {}", self.holding_party(&p.organization)));
            }
            if let Some((payer, public, grant)) = self.construction_funding(record) {
                let label = if public { "建设费财政代付方" } else { "建设费付款方" };
                lines.push(format!("{label}  {}", self.holding_party(payer)));
                if let Some(source) = grant {
                    lines.push(format!("建设补贴拨款方  {}", self.holding_party(source)));
                }
            }
            if !phase.holds_parcel() { continue; }
            let Some(e) = &record.economy else { continue };
            if sponsor {
                lines.push(self.holding_jurisdiction(e.plant.district_id));
                if phase == Completed {
                    lines.push(self.plant_operator_note(&e.plant));
                    if let Some(branch) = self.org_registry.reporting_row(&e.plant.organization())
                        .filter(|r| self.council_access(r.id()) >= 75 && self.organization_operating(r.id().as_str())
                            && self.enterprise_equity(r.id().as_str()).is_some()) {
                        lines.extend(self.holding_title(branch));
                    }
                }
            }
            let source = self.organization(&p.organization).and_then(|o| self.character_location_at(&o.place).admin_id)
                .and_then(|d| self.jurisdiction_controller(d));
            if let (Some(home), Some(host)) = (source, self.jurisdiction_controller(e.plant.district_id)) {
                if home == host { continue; }
                let port = self.commercial_ports().find(|(p, h, o, _, factories)| *factories && *h == host && *o == home
                    && self.transport.network().routing_node(&e.place)
                        .is_some_and(|s| self.treaty_port_terminals(p).iter().any(|t| t == s)));
                let permit = port.map(|(p, ..)| format!("现有设厂许可  {}", self.place_name(p)))
                    .unwrap_or_else(|| "当前未查到对应口岸设厂许可".into());
                lines.push(format!("委托方现辖 {} · {permit}", self.holding_party(home)));
            }
        }
    }

    fn reserve_issuer(&self, office: &str) -> Option<&str> {
        historical_offices().ok().and_then(|rows| rows.iter().find(|o| o.organization == office))
            .and_then(|o| self.sources.polities().get(o.polity))
            .and_then(|polity| self.organization_directory.governments.for_polity(&polity.runtime_id()))
    }

    // A city plan key is not a place ID. Only expose the parcel details
    // through a register that the player can inspect.
    pub fn readable_district_parcels(&self, district: AdminId)
        -> Vec<(&'static str, &CityParcel, Option<&str>)> {
        let mut rows = Vec::new();
        let readable = |raw: &str| self.org_registry.reporting_row(raw)
            .is_some_and(|row| self.council_access(row.id()) >= 75);
        for record in self.construction_records().filter(|r| r.phase().holds_parcel()) {
            let p = &record.project;
            let economy = record.economy.as_ref();
            if economy.map(|e| e.plant.district_id).or_else(|| self.parcel_district(&p.parcel)) != Some(district) {
                continue;
            }
            if !readable(&p.organization) && !economy.is_some_and(|e| readable(&e.plant.organization())
                || self.industrial_principal(&e.plant).is_some_and(|(op, _, _)| readable(&op))) { continue; }
            rows.push(("工业", &p.parcel, economy.map(|e| e.place.as_str())));
        }
        for (key, record) in self.military_reserve_uses().filter(|(_, r)| r.released.is_none()) {
            let p = &record.parcel;
            if self.parcel_district(p) != Some(district) { continue; }
            let lease = self.administration().get(district)
                .and_then(|state| state.concessions.iter().find(|l| l.reserve == key));
            if !readable(&record.organization) && !self.reserve_issuer(&record.organization).is_some_and(readable)
                && !lease.is_some_and(|l| readable(&l.host) || readable(&l.foreign) || readable(l.branch.as_str())) {
                continue;
            }
            rows.push(("军事", p, self.military_reserve_place(&p.city_id)));
        }
        rows
    }

    fn holding_reserves(&self, raw: &str, lines: &mut Vec<String>) {
        for (key, record) in self.military_reserve_uses() {
            let issuer = self.reserve_issuer(&record.organization);
            let district = self.parcel_district(&record.parcel);
            let lease = district.and_then(|d| self.administration().get(d))
                .and_then(|state| state.concessions.iter().find(|l| l.reserve == key));
            if issuer != Some(raw) && record.organization != raw
                && !lease.is_some_and(|l| l.host == raw || l.foreign == raw || l.branch.as_str() == raw) { continue; }
            let [x, y] = record.parcel.parcel_id;
            let status = if record.released.is_none() { "占用登记有效" } else { "已释放" };
            let city = self.military_reserve_place(&record.parcel.city_id)
                .map_or("地点待核", |place| self.place_name(place));
            lines.push(format!("军用预留地 {city} · 地块 {x},{y} · {status}"));
            if record.released.is_some() { continue; }
            if let Some(d) = district { lines.push(self.holding_jurisdiction(d)); }
            if let Some(l) = lease {
                if district.and_then(|d| self.administration().get(d)).is_some_and(|state|
                    state.occupied_sites.iter().any(|(site, _)| *site == l.cell)) {
                    lines.push("租界据点遭占领，军用地登记变更受限".into());
                }
                let branch = if self.council_access(&l.branch) >= 50 {
                    self.holding_party(l.branch.as_str())
                } else { "未公开".into() };
                lines.push(format!("军用租界 · 授予方 {} · 承租方 {} · 获准部队 {}",
                    self.holding_party(&l.host), self.holding_party(&l.foreign), branch));
            }
        }
    }
}

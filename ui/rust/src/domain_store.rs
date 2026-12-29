use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;
use std::time::Duration;

use nsh_core::prelude::*;
use serde_json::{Value, json};

use crate::model::{
    AboutDomain, ConfigDomain, ConnectionsDomain, DnsDomain, DomainInterest, DomainName,
    DomainProjection, DomainRevision, GeodataDomain, HomeSummary, LogsDomain, ObservationMeta,
    Profile, ProfilesDomain, ProvidersDomain, ProxiesDomain, RequestsDomain, RulesDomain,
    StateBarrier, StateChanged, StatusDomain, TrafficDetail, normalize_js_numbers,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DomainPhase {
    Idle,
    Loading,
    Ready,
    Error,
}

#[derive(Clone)]
pub struct DomainEntry {
    pub interest: DomainInterest,
    pub raw: Signal<Option<Value>>,
    pub has_data: Signal<bool>,
    pub proxies_parsed: Signal<Option<ProxiesDomain>>,
    pub phase: Signal<DomainPhase>,
    pub error: Signal<String>,
    pub version: Signal<i64>,
    pub applied_generation: Signal<i64>,
    pub observation: Signal<Option<ObservationMeta>>,
    pub target: Cell<u64>,
    pub fresh_target: Cell<u64>,
    pub in_flight: Cell<bool>,
    pub failed_generation: Cell<Option<u64>>,
}

impl DomainEntry {
    fn new(interest: DomainInterest) -> Self {
        Self {
            interest,
            raw: signal(None),
            has_data: signal(false),
            proxies_parsed: signal(None),
            phase: signal(DomainPhase::Idle),
            error: signal(String::new()),
            version: signal(-1),
            applied_generation: signal(-1),
            observation: signal(None),
            target: Cell::new(0),
            fresh_target: Cell::new(0),
            in_flight: Cell::new(false),
            failed_generation: Cell::new(None),
        }
    }
}

#[derive(Debug, Clone)]
pub struct CommittedStateError(pub String);

impl CommittedStateError {
    pub fn new(reason: &str) -> Self {
        Self(format!(
            "Changes were applied, but state synchronization failed: {reason}. Reload the state before continuing."
        ))
    }
}

pub struct DomainLease {
    release: Option<Box<dyn FnOnce()>>,
}

impl DomainLease {
    pub fn new(release: impl FnOnce() + 'static) -> Self {
        Self {
            release: Some(Box::new(release)),
        }
    }
}

impl Drop for DomainLease {
    fn drop(&mut self) {
        if let Some(release) = self.release.take() {
            release();
        }
    }
}

type DomainSendFn = Rc<dyn Fn(&str, Value, Box<dyn FnOnce(Result<Value, String>)>)>;
type BarrierNotifyFn = Box<dyn FnOnce(Result<(), CommittedStateError>)>;

struct PendingBarrier {
    required: Vec<DomainRevision>,
    notify: RefCell<Option<BarrierNotifyFn>>,
    timer_handle: Cell<Option<Spawned<()>>>,
}

#[derive(Default, PartialEq, Eq)]
struct ProfileUsage {
    upload_bytes: u64,
    download_bytes: u64,
}

struct StoreInner {
    pub config_revision: Signal<u64>,
    pub latest_revision: Signal<u64>,
    pub subscription_error: Signal<String>,
    pub config: Signal<Option<ConfigDomain>>,
    pub status: Signal<Option<StatusDomain>>,
    pub summary: Signal<Option<HomeSummary>>,
    pub profiles: Signal<Option<ProfilesDomain>>,
    pub profile_usage: Signal<BTreeMap<String, ProfileUsage>>,
    pub proxies: Signal<Option<ProxiesDomain>>,
    pub rules: Signal<Option<RulesDomain>>,
    pub providers: Signal<Option<ProvidersDomain>>,
    pub geodata: Signal<Option<GeodataDomain>>,
    pub traffic: Signal<Option<TrafficDetail>>,
    pub connections: Signal<Option<ConnectionsDomain>>,
    pub requests: Signal<Option<RequestsDomain>>,
    pub logs: Signal<Option<LogsDomain>>,
    pub dns: Signal<Option<DnsDomain>>,
    pub about: Signal<Option<AboutDomain>>,
    profiles_config_revision: Cell<i64>,
    entries: RefCell<BTreeMap<String, Rc<DomainEntry>>>,
    leases: RefCell<BTreeMap<u64, Vec<DomainInterest>>>,
    barriers: RefCell<Vec<Rc<PendingBarrier>>>,
    page: RefCell<Vec<DomainInterest>>,
    interests: RefCell<BTreeMap<String, DomainInterest>>,
    generation: Cell<u64>,
    subscribed_generation: Cell<i64>,
    subscribing_generation: Cell<i64>,
    lease_sequence: Cell<u64>,
    connected: Cell<bool>,
    disposed: Cell<bool>,
    scheduled: Cell<bool>,
    owner: Owner,
    send_fn: RefCell<Option<DomainSendFn>>,
    report_error: Rc<dyn Fn(String)>,
    last_reported_error: RefCell<Option<(u64, String)>>,
    timeout_ms: u64,
}

#[derive(Clone)]
pub struct DomainStore {
    inner: Rc<StoreInner>,
}

const CRITICAL_INTERESTS: [DomainName; 2] = [DomainName::Config, DomainName::Status];

pub fn domain_key(interest: &DomainInterest) -> String {
    interest.key()
}

fn validate_data(domain: DomainName, data: &Value) -> Result<(), String> {
    let Some(obj) = data.as_object() else {
        return Err(format!("Invalid {} query data", domain.as_str()));
    };
    let check = |key: &str, pred: fn(&Value) -> bool| -> Result<(), String> {
        match obj.get(key) {
            None => Err(format!("Invalid {} query: missing {key}", domain.as_str())),
            Some(v) if !pred(v) => Err(format!("Invalid {} query: invalid {key}", domain.as_str())),
            Some(_) => Ok(()),
        }
    };
    let is_str_or_null = |v: &Value| v.is_null() || v.is_string();
    let is_bool = |v: &Value| v.is_boolean();
    let is_array = |v: &Value| v.is_array();
    let is_obj = |v: &Value| v.is_object();
    let is_count = |v: &Value| v.as_u64().is_some();

    match domain {
        DomainName::Config => {
            check("activeProfile", is_str_or_null)?;
            check("mode", |v| {
                matches!(v.as_str(), Some("rule" | "global" | "direct"))
            })?;
            check("vpnOptions", is_obj)?;
            check("controllerAccess", is_obj)?;
            check("networkPorts", is_obj)?;
        }
        DomainName::Status => {
            check("vpnSessionId", is_str_or_null)?;
            check("vpnLifecycle", |v| {
                matches!(
                    v.as_str(),
                    Some(
                        "stopped"
                            | "engine-loaded"
                            | "starting"
                            | "connected"
                            | "protect-failed"
                            | "failed"
                    )
                )
            })?;
            check("engineLoaded", is_bool)?;
            check("activeEngine", is_str_or_null)?;
            check("running", is_bool)?;
            check("vpnRunning", is_bool)?;
            check("networkProtected", is_bool)?;
            check("networkProtectError", is_str_or_null)?;
            check("controllerRunning", is_bool)?;
            check("controllerAddr", is_str_or_null)?;
            check("exitLocation", is_obj)?;
            if let Some(v) = obj.get("vpnConnectedAt")
                && !v.is_null()
                && !v.as_f64().is_some_and(|n| n.is_finite() && n >= 0.0)
            {
                return Err("Invalid status query: invalid vpnConnectedAt".to_owned());
            }
        }
        DomainName::Summary => {
            check("appVersion", |v| v.is_string())?;
            check("profileCount", is_count)?;
            check("activeProfileName", is_str_or_null)?;
            check("globalNodeCount", is_count)?;
            check("nodeCount", is_count)?;
            check("groupCount", is_count)?;
            check("primarySelectedNode", is_str_or_null)?;
            check("globalSelectedNode", is_str_or_null)?;
            check("latestRuleNode", is_str_or_null)?;
            check("groups", is_array)?;
        }
        DomainName::Profiles => check("profiles", is_array)?,
        DomainName::Proxies => check("proxyGroups", is_array)?,
        DomainName::Rules => check("rules", is_array)?,
        DomainName::Providers => check("providers", is_array)?,
        DomainName::Geodata => check("geodata", is_array)?,
        DomainName::Traffic => {
            check("traffic", is_obj)?;
            check("trafficHistory", is_array)?;
            check("controllerDiagnostics", is_obj)?;
            check("activeProfileUsage", |v| v.is_null() || v.is_object())?;
            check("connectionSummary", is_obj)?;
        }
        DomainName::Connections => check("connections", is_array)?,
        DomainName::Requests => check("requestHistory", is_array)?,
        DomainName::Logs => check("logs", is_array)?,
        DomainName::Dns => check("dns", is_obj)?,
        DomainName::About => check("about", is_obj)?,
    }
    Ok(())
}

impl DomainStore {
    pub fn new(owner: Owner, report_error: impl Fn(String) + 'static, timeout_ms: u64) -> Self {
        Self {
            inner: Rc::new(StoreInner {
                config_revision: signal(0),
                latest_revision: signal(0),
                subscription_error: signal(String::new()),
                config: signal(None),
                status: signal(None),
                summary: signal(None),
                profiles: signal(None),
                profile_usage: signal(BTreeMap::new()),
                proxies: signal(None),
                rules: signal(None),
                providers: signal(None),
                geodata: signal(None),
                traffic: signal(None),
                connections: signal(None),
                requests: signal(None),
                logs: signal(None),
                dns: signal(None),
                about: signal(None),
                profiles_config_revision: Cell::new(-1),
                entries: RefCell::new(BTreeMap::new()),
                leases: RefCell::new(BTreeMap::new()),
                barriers: RefCell::new(Vec::new()),
                page: RefCell::new(Vec::new()),
                interests: RefCell::new(BTreeMap::new()),
                generation: Cell::new(0),
                subscribed_generation: Cell::new(-1),
                subscribing_generation: Cell::new(-1),
                lease_sequence: Cell::new(0),
                connected: Cell::new(false),
                disposed: Cell::new(false),
                scheduled: Cell::new(false),
                owner,
                send_fn: RefCell::new(None),
                report_error: Rc::new(report_error),
                last_reported_error: RefCell::new(None),
                timeout_ms,
            }),
        }
    }

    pub fn set_sender(
        &self,
        sender: impl Fn(&str, Value, Box<dyn FnOnce(Result<Value, String>)>) + 'static,
    ) {
        *self.inner.send_fn.borrow_mut() = Some(Rc::new(sender));
    }

    pub fn observing(&self) -> bool {
        self.inner.connected.get()
    }

    pub fn connect(&self) {
        if !self.inner.connected.get() && !self.inner.disposed.get() {
            self.inner.connected.set(true);
            self.schedule(false);
        }
    }

    pub fn config_revision(&self) -> u64 {
        self.inner.config_revision.get()
    }

    pub fn config_revision_untracked(&self) -> u64 {
        self.inner.config_revision.get_untracked()
    }

    pub fn latest_revision(&self) -> u64 {
        self.inner.latest_revision.get()
    }

    pub fn with_config<R>(&self, f: impl FnOnce(Option<&ConfigDomain>) -> R) -> R {
        self.inner.config.with(|v| f(v.as_ref()))
    }

    pub fn with_config_untracked<R>(&self, f: impl FnOnce(Option<&ConfigDomain>) -> R) -> R {
        self.inner.config.with_untracked(|v| f(v.as_ref()))
    }

    pub fn with_status<R>(&self, f: impl FnOnce(Option<&StatusDomain>) -> R) -> R {
        self.inner.status.with(|v| f(v.as_ref()))
    }

    pub fn with_status_untracked<R>(&self, f: impl FnOnce(Option<&StatusDomain>) -> R) -> R {
        self.inner.status.with_untracked(|v| f(v.as_ref()))
    }

    pub fn with_summary<R>(&self, f: impl FnOnce(Option<&HomeSummary>) -> R) -> R {
        self.inner.summary.with(|v| f(v.as_ref()))
    }

    pub fn with_summary_untracked<R>(&self, f: impl FnOnce(Option<&HomeSummary>) -> R) -> R {
        self.inner.summary.with_untracked(|v| f(v.as_ref()))
    }

    pub fn with_traffic<R>(&self, f: impl FnOnce(Option<&TrafficDetail>) -> R) -> R {
        self.inner.traffic.with(|v| f(v.as_ref()))
    }

    pub fn with_traffic_untracked<R>(&self, f: impl FnOnce(Option<&TrafficDetail>) -> R) -> R {
        self.inner.traffic.with_untracked(|v| f(v.as_ref()))
    }

    pub fn with_profiles<R>(&self, f: impl FnOnce(Option<&ProfilesDomain>) -> R) -> R {
        self.inner.profiles.with(|v| f(v.as_ref()))
    }

    pub fn with_profiles_untracked<R>(&self, f: impl FnOnce(Option<&ProfilesDomain>) -> R) -> R {
        self.inner.profiles.with_untracked(|v| f(v.as_ref()))
    }

    pub fn with_proxies<R>(&self, f: impl FnOnce(Option<&ProxiesDomain>) -> R) -> R {
        self.inner.proxies.with(|v| f(v.as_ref()))
    }

    pub fn with_proxies_untracked<R>(&self, f: impl FnOnce(Option<&ProxiesDomain>) -> R) -> R {
        self.inner.proxies.with_untracked(|v| f(v.as_ref()))
    }

    pub fn with_proxies_group<R>(
        &self,
        group_key: &str,
        f: impl FnOnce(Option<&ProxiesDomain>) -> R,
    ) -> R {
        let entry = self.entry(&DomainInterest {
            domain: DomainName::Proxies,
            group_key: Some(group_key.to_owned()),
        });
        entry.proxies_parsed.with(|v| f(v.as_ref()))
    }

    pub fn with_proxies_group_untracked<R>(
        &self,
        group_key: &str,
        f: impl FnOnce(Option<&ProxiesDomain>) -> R,
    ) -> R {
        let entry = self.entry(&DomainInterest {
            domain: DomainName::Proxies,
            group_key: Some(group_key.to_owned()),
        });
        entry.proxies_parsed.with_untracked(|v| f(v.as_ref()))
    }

    pub fn with_rules<R>(&self, f: impl FnOnce(Option<&RulesDomain>) -> R) -> R {
        self.inner.rules.with(|v| f(v.as_ref()))
    }

    pub fn with_rules_untracked<R>(&self, f: impl FnOnce(Option<&RulesDomain>) -> R) -> R {
        self.inner.rules.with_untracked(|v| f(v.as_ref()))
    }

    pub fn with_providers<R>(&self, f: impl FnOnce(Option<&ProvidersDomain>) -> R) -> R {
        self.inner.providers.with(|v| f(v.as_ref()))
    }

    pub fn with_providers_untracked<R>(&self, f: impl FnOnce(Option<&ProvidersDomain>) -> R) -> R {
        self.inner.providers.with_untracked(|v| f(v.as_ref()))
    }

    pub fn with_geodata<R>(&self, f: impl FnOnce(Option<&GeodataDomain>) -> R) -> R {
        self.inner.geodata.with(|v| f(v.as_ref()))
    }

    pub fn with_geodata_untracked<R>(&self, f: impl FnOnce(Option<&GeodataDomain>) -> R) -> R {
        self.inner.geodata.with_untracked(|v| f(v.as_ref()))
    }

    pub fn with_connections<R>(&self, f: impl FnOnce(Option<&ConnectionsDomain>) -> R) -> R {
        self.inner.connections.with(|v| f(v.as_ref()))
    }

    pub fn with_connections_untracked<R>(
        &self,
        f: impl FnOnce(Option<&ConnectionsDomain>) -> R,
    ) -> R {
        self.inner.connections.with_untracked(|v| f(v.as_ref()))
    }

    pub fn with_requests<R>(&self, f: impl FnOnce(Option<&RequestsDomain>) -> R) -> R {
        self.inner.requests.with(|v| f(v.as_ref()))
    }

    pub fn with_requests_untracked<R>(&self, f: impl FnOnce(Option<&RequestsDomain>) -> R) -> R {
        self.inner.requests.with_untracked(|v| f(v.as_ref()))
    }

    pub fn with_logs<R>(&self, f: impl FnOnce(Option<&LogsDomain>) -> R) -> R {
        self.inner.logs.with(|v| f(v.as_ref()))
    }

    pub fn with_logs_untracked<R>(&self, f: impl FnOnce(Option<&LogsDomain>) -> R) -> R {
        self.inner.logs.with_untracked(|v| f(v.as_ref()))
    }

    pub fn with_dns<R>(&self, f: impl FnOnce(Option<&DnsDomain>) -> R) -> R {
        self.inner.dns.with(|v| f(v.as_ref()))
    }

    pub fn with_dns_untracked<R>(&self, f: impl FnOnce(Option<&DnsDomain>) -> R) -> R {
        self.inner.dns.with_untracked(|v| f(v.as_ref()))
    }

    pub fn with_about<R>(&self, f: impl FnOnce(Option<&AboutDomain>) -> R) -> R {
        self.inner.about.with(|v| f(v.as_ref()))
    }

    pub fn with_about_untracked<R>(&self, f: impl FnOnce(Option<&AboutDomain>) -> R) -> R {
        self.inner.about.with_untracked(|v| f(v.as_ref()))
    }

    pub fn config(&self) -> Option<ConfigDomain> {
        self.inner.config.get()
    }

    pub fn status(&self) -> Option<StatusDomain> {
        self.inner.status.get()
    }

    pub fn summary(&self) -> Option<HomeSummary> {
        self.inner.summary.get()
    }

    pub fn profiles(&self) -> Option<ProfilesDomain> {
        self.inner.profiles.get()
    }

    pub fn profile_usage(&self, id: &str) -> (u64, u64) {
        self.inner.profile_usage.with(|map| {
            map.get(id)
                .map_or((0, 0), |u| (u.upload_bytes, u.download_bytes))
        })
    }

    pub fn proxies(&self) -> Option<ProxiesDomain> {
        self.inner.proxies.get()
    }

    pub fn proxies_group(&self, group_key: &str) -> Option<ProxiesDomain> {
        self.with_proxies_group(group_key, |d| d.cloned())
    }

    pub fn rules(&self) -> Option<RulesDomain> {
        self.inner.rules.get()
    }

    pub fn providers(&self) -> Option<ProvidersDomain> {
        self.inner.providers.get()
    }

    pub fn geodata(&self) -> Option<GeodataDomain> {
        self.inner.geodata.get()
    }

    pub fn traffic(&self) -> Option<TrafficDetail> {
        self.inner.traffic.get()
    }

    pub fn connections(&self) -> Option<ConnectionsDomain> {
        self.inner.connections.get()
    }

    pub fn requests(&self) -> Option<RequestsDomain> {
        self.inner.requests.get()
    }

    pub fn logs(&self) -> Option<LogsDomain> {
        self.inner.logs.get()
    }

    pub fn dns(&self) -> Option<DnsDomain> {
        self.inner.dns.get()
    }

    pub fn about(&self) -> Option<AboutDomain> {
        self.inner.about.get()
    }

    pub fn seed(&self, projections: &[DomainProjection]) {
        if self.inner.disposed.get() || projections.is_empty() {
            return;
        }
        batch(|| {
            for raw_value in projections {
                let mut value = raw_value.clone();
                normalize_js_numbers(&mut value.data);
                if validate_data(value.domain, &value.data).is_err() {
                    continue;
                }
                let interest = DomainInterest {
                    domain: value.domain,
                    group_key: value.group_key.clone(),
                };
                let entry = self.entry(&interest);
                if entry.has_data.get_untracked() || entry.version.get_untracked() >= 0 {
                    continue;
                }
                if self.apply_entry(&entry, &value).is_err() {
                    continue;
                }
                if value.observation.is_some() {
                    entry.observation.set(value.observation.clone());
                }
                entry.phase.set(DomainPhase::Ready);
                let prev_latest = self.inner.latest_revision.get_untracked();
                if value.revision > prev_latest {
                    self.inner.latest_revision.set(value.revision);
                }
                if value.domain == DomainName::Config {
                    let prev_cfg = self.inner.config_revision.get_untracked();
                    if value.config_revision > prev_cfg {
                        self.inner.config_revision.set(value.config_revision);
                    }
                }
            }
        });
    }

    pub fn set_page(&self, inputs: Vec<DomainInterest>) {
        *self.inner.page.borrow_mut() = inputs;
        self.schedule(false);
    }

    pub fn acquire(&self, inputs: Vec<DomainInterest>) -> impl FnOnce() + 'static {
        let id = self.inner.lease_sequence.get() + 1;
        self.inner.lease_sequence.set(id);
        self.inner.leases.borrow_mut().insert(id, inputs);
        self.schedule(false);
        let store = self.clone();
        move || {
            if store.inner.leases.borrow_mut().remove(&id).is_some() {
                store.schedule(false);
            }
        }
    }

    pub fn has(&self, domains: &[DomainName]) -> bool {
        domains
            .iter()
            .all(|d| self.entry(&DomainInterest::from(*d)).has_data.get())
    }

    pub fn has_untracked(&self, domains: &[DomainName]) -> bool {
        domains.iter().all(|d| {
            self.entry(&DomainInterest::from(*d))
                .has_data
                .get_untracked()
        })
    }

    pub fn has_interests(&self, inputs: &[DomainInterest]) -> bool {
        inputs.iter().all(|i| self.entry(i).has_data.get())
    }

    pub fn acquire_lease(&self, inputs: Vec<DomainInterest>) -> DomainLease {
        DomainLease::new(self.acquire(inputs))
    }

    pub fn set_page_domains(&self, domains: &[DomainName]) {
        self.set_page(domains.iter().copied().map(DomainInterest::from).collect());
    }

    pub fn fresh_domains(&self, domains: &[DomainName]) -> bool {
        let interests: Vec<DomainInterest> =
            domains.iter().copied().map(DomainInterest::from).collect();
        self.fresh(&interests)
    }

    pub fn error_domains(&self, domains: &[DomainName]) -> String {
        let interests: Vec<DomainInterest> =
            domains.iter().copied().map(DomainInterest::from).collect();
        self.error_for(&interests)
    }

    pub fn retry_domains(&self, domains: &[DomainName]) {
        let interests: Vec<DomainInterest> =
            domains.iter().copied().map(DomainInterest::from).collect();
        self.retry(Some(&interests));
    }

    pub fn fresh(&self, inputs: &[DomainInterest]) -> bool {
        let generation = self.inner.generation.get() as i64;
        inputs.iter().all(|i| {
            let entry = self.entry(i);
            entry.phase.get() == DomainPhase::Ready
                && entry.applied_generation.get() == generation
                && entry.version.get() >= entry.fresh_target.get() as i64
        })
    }

    pub fn ready_for_command(&self, domains: &[DomainName]) -> bool {
        let generation = self.inner.generation.get() as i64;
        domains.iter().all(|&d| {
            let interest = DomainInterest::from(d);
            if d != DomainName::Profiles {
                return self.fresh(&[interest]);
            }
            let entry = self.entry(&interest);
            self.fresh(&[DomainInterest::from(DomainName::Config)])
                && entry.has_data.get()
                && entry.phase.get() != DomainPhase::Error
                && entry.applied_generation.get() == generation
                && self.inner.profiles_config_revision.get()
                    == self.inner.config_revision.get() as i64
        })
    }

    pub fn error_for(&self, inputs: &[DomainInterest]) -> String {
        let sub_err = self.inner.subscription_error.get();
        if !sub_err.is_empty() {
            return sub_err;
        }
        for input in inputs {
            let err = self.entry(input).error.get();
            if !err.is_empty() {
                return err;
            }
        }
        String::new()
    }

    pub fn issues_for(&self, inputs: &[DomainInterest]) -> String {
        let mut seen = BTreeSet::new();
        let mut lines = Vec::new();
        for input in inputs {
            if let Some(obs) = self.entry(input).observation.get() {
                for issue in obs.issues {
                    let line = format!("{}: {}", issue.field, issue.reason);
                    if seen.insert(line.clone()) {
                        lines.push(line);
                    }
                }
            }
        }
        lines.join("\n")
    }

    pub fn retry(&self, inputs: Option<&[DomainInterest]>) {
        if !self.inner.subscription_error.get_untracked().is_empty() {
            self.inner.subscribed_generation.set(-1);
            self.schedule(true);
            return;
        }
        let targets: Vec<DomainInterest> = match inputs {
            Some(list) => list.to_vec(),
            None => self.inner.interests.borrow().values().cloned().collect(),
        };
        let mut to_query = Vec::new();
        batch(|| {
            for input in targets {
                let entry = self.entry(&input);
                entry.failed_generation.set(None);
                entry.applied_generation.set(-1);
                entry.error.set(String::new());
                if self
                    .inner
                    .interests
                    .borrow()
                    .contains_key(&domain_key(&entry.interest))
                {
                    entry.phase.set(DomainPhase::Loading);
                    to_query.push(entry);
                }
            }
        });
        for entry in to_query {
            self.query_entry(entry);
        }
    }

    pub fn changed(&self, value: StateChanged) {
        self.apply_changed(value, None);
    }

    fn apply_changed(&self, value: StateChanged, silent_continuous: Option<&BTreeSet<String>>) {
        if self.inner.disposed.get() || value.generation != self.inner.generation.get() {
            return;
        }
        let mut to_query = Vec::new();
        batch(|| {
            let generation = self.inner.generation.get() as i64;
            for change in &value.changes {
                let interest = DomainInterest {
                    domain: change.domain,
                    group_key: change.group_key.clone(),
                };
                let key = domain_key(&interest);
                if !self.inner.interests.borrow().contains_key(&key) {
                    continue;
                }
                let entry = self.entry(&interest);
                let prev_target = entry.target.get();
                if change.revision > prev_target {
                    entry.target.set(change.revision);
                }
                if silent_continuous.is_some_and(|set| set.contains(&key))
                    && entry.has_data.get_untracked()
                    && entry.phase.get_untracked() == DomainPhase::Ready
                {
                    entry.failed_generation.set(None);
                    entry.applied_generation.set(generation);
                    if entry.version.get_untracked() < entry.target.get() as i64 {
                        to_query.push(entry);
                    }
                    continue;
                }
                if change.revision > entry.fresh_target.get() {
                    entry.fresh_target.set(change.revision);
                }
                if entry.has_data.get_untracked()
                    && entry.phase.get_untracked() == DomainPhase::Ready
                    && entry.version.get_untracked() >= entry.target.get() as i64
                {
                    entry.failed_generation.set(None);
                    entry.applied_generation.set(generation);
                } else if entry.applied_generation.get_untracked() != generation
                    || entry.version.get_untracked() < entry.target.get() as i64
                {
                    entry.failed_generation.set(None);
                    entry.phase.set(DomainPhase::Loading);
                    to_query.push(entry);
                }
            }
        });
        for entry in to_query {
            self.query_entry(entry);
        }
        self.check_barriers();
    }

    pub fn wait_for(
        &self,
        barrier: StateBarrier,
        on_done: impl FnOnce(Result<(), CommittedStateError>) + 'static,
    ) {
        if self.inner.disposed.get() {
            on_done(Err(CommittedStateError::new("View disposed")));
            return;
        }
        let pending = Rc::new(PendingBarrier {
            required: barrier.required,
            notify: RefCell::new(Some(Box::new(on_done))),
            timer_handle: Cell::new(None),
        });
        let store_timer = self.clone();
        let pending_timer = pending.clone();
        if self.inner.owner.is_live() {
            let handle = self.inner.owner.run(|| {
                set_timeout(Duration::from_millis(self.inner.timeout_ms), move || {
                    store_timer.finish_barrier(
                        &pending_timer,
                        Err(CommittedStateError::new(
                            "The requested state did not arrive in time",
                        )),
                    );
                })
            });
            pending.timer_handle.set(Some(handle));
        }
        self.inner.barriers.borrow_mut().push(pending.clone());

        let mut to_query = Vec::new();
        let generation = self.inner.generation.get();
        batch(|| {
            for req in &pending.required {
                let interest = DomainInterest {
                    domain: req.domain,
                    group_key: req.group_key.clone(),
                };
                if !self
                    .inner
                    .interests
                    .borrow()
                    .contains_key(&domain_key(&interest))
                {
                    continue;
                }
                let entry = self.entry(&interest);
                if req.revision > entry.target.get() {
                    entry.target.set(req.revision);
                }
                if req.revision > entry.fresh_target.get() {
                    entry.fresh_target.set(req.revision);
                }
                if !self.fresh(std::slice::from_ref(&entry.interest))
                    && entry.failed_generation.get() != Some(generation)
                {
                    entry.phase.set(DomainPhase::Loading);
                    to_query.push(entry);
                }
            }
        });
        for entry in to_query {
            self.query_entry(entry);
        }
        self.check_barriers();
    }

    fn entry(&self, interest: &DomainInterest) -> Rc<DomainEntry> {
        let key = domain_key(interest);
        if let Some(existing) = self.inner.entries.borrow().get(&key) {
            return existing.clone();
        }
        let created = self
            .inner
            .owner
            .run(|| Rc::new(DomainEntry::new(interest.clone())));
        self.inner.entries.borrow_mut().insert(key, created.clone());
        created
    }

    fn schedule(&self, force: bool) {
        if force {
            self.inner.subscribed_generation.set(-1);
            self.inner.subscribing_generation.set(-1);
        }
        if self.inner.scheduled.get() || self.inner.disposed.get() || !self.inner.owner.is_live() {
            return;
        }
        self.inner.scheduled.set(true);
        let store = self.clone();
        self.inner.owner.run(|| {
            set_timeout(Duration::ZERO, move || {
                store.inner.scheduled.set(false);
                store.reconcile();
            });
        });
    }

    fn reconcile(&self) {
        if self.inner.disposed.get() {
            return;
        }
        let prev_interests = self.inner.interests.borrow().clone();
        let prev_generation = self.inner.generation.get();
        let mut desired: BTreeMap<String, DomainInterest> = BTreeMap::new();
        for d in CRITICAL_INTERESTS {
            let interest = DomainInterest::from(d);
            desired.insert(domain_key(&interest), interest);
        }
        for interest in self.inner.page.borrow().iter() {
            desired.insert(domain_key(interest), interest.clone());
        }
        for list in self.inner.leases.borrow().values() {
            for interest in list {
                desired.insert(domain_key(interest), interest.clone());
            }
        }
        let same = desired.len() == prev_interests.len()
            && desired.keys().all(|k| prev_interests.contains_key(k));
        *self.inner.interests.borrow_mut() = desired.clone();
        self.check_barriers();
        let cur_gen = self.inner.generation.get() as i64;
        if !self.inner.connected.get()
            || (same
                && (self.inner.subscribed_generation.get() == cur_gen
                    || self.inner.subscribing_generation.get() == cur_gen))
        {
            return;
        }

        let generation = self.inner.generation.get() + 1;
        self.inner.generation.set(generation);
        self.inner.subscribed_generation.set(-1);
        self.inner.subscribing_generation.set(generation as i64);

        let mut continuous_keys = BTreeSet::new();
        batch(|| {
            self.inner.subscription_error.set(String::new());
            for (key, interest) in &desired {
                let entry = self.entry(interest);
                entry.failed_generation.set(None);
                entry.error.set(String::new());
                let continuous_fresh = prev_interests.contains_key(key)
                    && entry.phase.get_untracked() == DomainPhase::Ready
                    && entry.applied_generation.get_untracked() == prev_generation as i64
                    && entry.version.get_untracked() >= entry.fresh_target.get() as i64
                    && entry.has_data.get_untracked();
                if continuous_fresh {
                    continuous_keys.insert(key.clone());
                    entry.applied_generation.set(generation as i64);
                } else if !entry.has_data.get_untracked()
                    || entry.phase.get_untracked() == DomainPhase::Error
                {
                    entry.phase.set(DomainPhase::Loading);
                }
            }
        });

        let Some(sender) = self.inner.send_fn.borrow().clone() else {
            return;
        };
        let domains_payload: Vec<DomainInterest> = desired.values().cloned().collect();
        let payload = json!({
            "generation": generation,
            "domains": domains_payload,
        });
        let store = self.clone();
        let desired_after = desired;
        sender(
            "state.subscribe",
            payload,
            Box::new(move |res| {
                if store.inner.disposed.get() || store.inner.generation.get() != generation {
                    return;
                }
                match res.and_then(|v| {
                    serde_json::from_value::<StateChanged>(v)
                        .map_err(|e| format!("Invalid state subscription receipt: {e}"))
                }) {
                    Ok(changed) => {
                        if changed.generation != generation {
                            let msg = "Invalid state subscription receipt".to_owned();
                            store.fail_generation(generation, &desired_after, &msg);
                            return;
                        }
                        store.inner.subscribed_generation.set(generation as i64);
                        store.apply_changed(changed, Some(&continuous_keys));
                        for interest in desired_after.values() {
                            let entry = store.entry(interest);
                            store.query_entry(entry);
                        }
                    }
                    Err(msg) => {
                        store.fail_generation(generation, &desired_after, &msg);
                    }
                }
            }),
        );
    }

    fn report_background_error(&self, generation: u64, message: &str) {
        let trimmed = message.trim();
        if trimmed.is_empty() {
            return;
        }
        let mut last = self.inner.last_reported_error.borrow_mut();
        if let Some((prev_gen, ref prev_msg)) = *last
            && prev_gen == generation
            && prev_msg == trimmed
        {
            return;
        }
        *last = Some((generation, trimmed.to_owned()));
        drop(last);
        (self.inner.report_error)(trimmed.to_owned());
    }

    fn has_barrier_waiting_for(&self, interest: &DomainInterest) -> bool {
        self.inner.barriers.borrow().iter().any(|barrier| {
            barrier
                .required
                .iter()
                .any(|req| req.domain == interest.domain && req.group_key == interest.group_key)
        })
    }

    fn fail_generation(
        &self,
        generation: u64,
        desired: &BTreeMap<String, DomainInterest>,
        message: &str,
    ) {
        let had_cached = desired
            .values()
            .any(|interest| self.entry(interest).has_data.get_untracked());
        let has_active_barrier = !self.inner.barriers.borrow().is_empty();
        batch(|| {
            self.inner.subscription_error.set(message.to_owned());
            if had_cached && !has_active_barrier {
                self.report_background_error(generation, message);
            }
            for interest in desired.values() {
                let entry = self.entry(interest);
                entry.failed_generation.set(Some(generation));
                entry.phase.set(DomainPhase::Error);
                entry.error.set(message.to_owned());
            }
        });
        self.check_barriers();
    }

    fn query_entry(&self, entry: Rc<DomainEntry>) {
        if entry.in_flight.get()
            || self.inner.disposed.get()
            || !self.inner.connected.get()
            || self.inner.subscribed_generation.get() != self.inner.generation.get() as i64
            || !self
                .inner
                .interests
                .borrow()
                .contains_key(&domain_key(&entry.interest))
            || entry.failed_generation.get() == Some(self.inner.generation.get())
        {
            return;
        }
        let generation = self.inner.generation.get();
        if entry.applied_generation.get_untracked() == generation as i64
            && entry.version.get_untracked() >= entry.target.get() as i64
            && entry.has_data.get_untracked()
        {
            entry.phase.set(DomainPhase::Ready);
            self.check_barriers();
            return;
        }
        let Some(sender) = self.inner.send_fn.borrow().clone() else {
            return;
        };
        entry.in_flight.set(true);
        let payload = match entry.interest.group_key.as_deref() {
            Some(group_key) => json!({
                "generation": generation,
                "domain": entry.interest.domain,
                "groupKey": group_key,
            }),
            None => json!({
                "generation": generation,
                "domain": entry.interest.domain,
            }),
        };
        let store = self.clone();
        let entry_done = entry.clone();
        sender(
            "state.query",
            payload,
            Box::new(move |res| {
                let mut valid = true;
                if store.inner.disposed.get()
                    || generation != store.inner.generation.get()
                    || !store
                        .inner
                        .interests
                        .borrow()
                        .contains_key(&domain_key(&entry_done.interest))
                {
                    valid = false;
                }
                if valid {
                    match res.and_then(|mut v| {
                        normalize_js_numbers(&mut v);
                        let proj: DomainProjection = serde_json::from_value(v)
                            .map_err(|_| "Invalid state query identity".to_owned())?;
                        if proj.generation != generation
                            || proj.domain != entry_done.interest.domain
                            || proj.group_key != entry_done.interest.group_key
                        {
                            return Err("Invalid state query identity".to_owned());
                        }
                        validate_data(proj.domain, &proj.data)?;
                        Ok(proj)
                    }) {
                        Ok(proj) => {
                            let stale_rev = (proj.revision as i64)
                                < (entry_done.target.get() as i64)
                                || (proj.revision as i64) < entry_done.version.get_untracked();
                            let stale_cfg = proj.domain == DomainName::Config
                                && proj.config_revision
                                    < store.inner.config_revision.get_untracked();
                            if !stale_rev && !stale_cfg {
                                let had_cached = entry_done.has_data.get_untracked();
                                let waiting_barrier =
                                    store.has_barrier_waiting_for(&entry_done.interest);
                                batch(|| {
                                    let apply_res = if (proj.revision as i64)
                                        > entry_done.version.get_untracked()
                                        || !had_cached
                                    {
                                        store.apply_entry(&entry_done, &proj)
                                    } else {
                                        Ok(())
                                    };
                                    match apply_res {
                                        Ok(()) => {
                                            if entry_done.observation.get_untracked()
                                                != proj.observation
                                            {
                                                entry_done
                                                    .observation
                                                    .set(proj.observation.clone());
                                            }
                                            entry_done.version.set(proj.revision as i64);
                                            entry_done.applied_generation.set(generation as i64);
                                            entry_done.error.set(String::new());
                                            entry_done.phase.set(DomainPhase::Ready);
                                            let latest =
                                                store.inner.latest_revision.get_untracked();
                                            if proj.revision > latest {
                                                store.inner.latest_revision.set(proj.revision);
                                            }
                                            if proj.domain == DomainName::Config {
                                                store
                                                    .inner
                                                    .config_revision
                                                    .set(proj.config_revision);
                                            }
                                            *store.inner.last_reported_error.borrow_mut() = None;
                                        }
                                        Err(msg) => {
                                            entry_done.failed_generation.set(Some(generation));
                                            entry_done.phase.set(DomainPhase::Error);
                                            entry_done.error.set(msg.clone());
                                            if had_cached && !waiting_barrier {
                                                store.report_background_error(generation, &msg);
                                            }
                                        }
                                    }
                                });
                            }
                        }
                        Err(msg) => {
                            let had_cached = entry_done.has_data.get_untracked();
                            let waiting_barrier =
                                store.has_barrier_waiting_for(&entry_done.interest);
                            batch(|| {
                                entry_done.failed_generation.set(Some(generation));
                                entry_done.phase.set(DomainPhase::Error);
                                entry_done.error.set(msg.clone());
                                if had_cached && !waiting_barrier {
                                    store.report_background_error(generation, &msg);
                                }
                            });
                        }
                    }
                }
                entry_done.in_flight.set(false);
                store.check_barriers();
                store.query_entry(entry_done);
            }),
        );
    }

    fn apply_entry(&self, entry: &DomainEntry, value: &DomainProjection) -> Result<(), String> {
        let parse_err =
            |e: serde_json::Error| format!("Invalid {} query payload: {e}", value.domain.as_str());
        if value.domain != DomainName::Profiles {
            if entry.has_data.get_untracked()
                && entry
                    .raw
                    .with_untracked(|prev| prev.as_ref() == Some(&value.data))
            {
                return Ok(());
            }
            if !value.interest_is_default() && value.domain == DomainName::Proxies {
                let parsed = serde_json::from_value::<ProxiesDomain>(value.data.clone())
                    .map_err(parse_err)?;
                entry.raw.set(Some(value.data.clone()));
                if !entry.has_data.get_untracked() {
                    entry.has_data.set(true);
                }
                entry.proxies_parsed.set(Some(parsed));
                return Ok(());
            }
            if value.interest_is_default() {
                match value.domain {
                    DomainName::Config => {
                        let parsed = serde_json::from_value::<ConfigDomain>(value.data.clone())
                            .map_err(parse_err)?;
                        entry.raw.set(Some(value.data.clone()));
                        if !entry.has_data.get_untracked() {
                            entry.has_data.set(true);
                        }
                        self.inner.config.set(Some(parsed));
                    }
                    DomainName::Status => {
                        let parsed = serde_json::from_value::<StatusDomain>(value.data.clone())
                            .map_err(parse_err)?;
                        entry.raw.set(Some(value.data.clone()));
                        if !entry.has_data.get_untracked() {
                            entry.has_data.set(true);
                        }
                        self.inner.status.set(Some(parsed));
                    }
                    DomainName::Summary => {
                        let parsed = serde_json::from_value::<HomeSummary>(value.data.clone())
                            .map_err(parse_err)?;
                        entry.raw.set(Some(value.data.clone()));
                        if !entry.has_data.get_untracked() {
                            entry.has_data.set(true);
                        }
                        self.inner.summary.set(Some(parsed));
                    }
                    DomainName::Proxies => {
                        let parsed = serde_json::from_value::<ProxiesDomain>(value.data.clone())
                            .map_err(parse_err)?;
                        entry.raw.set(Some(value.data.clone()));
                        if !entry.has_data.get_untracked() {
                            entry.has_data.set(true);
                        }
                        self.inner.proxies.set(Some(parsed));
                    }
                    DomainName::Rules => {
                        let parsed = serde_json::from_value::<RulesDomain>(value.data.clone())
                            .map_err(parse_err)?;
                        entry.raw.set(Some(value.data.clone()));
                        if !entry.has_data.get_untracked() {
                            entry.has_data.set(true);
                        }
                        self.inner.rules.set(Some(parsed));
                    }
                    DomainName::Providers => {
                        let parsed = serde_json::from_value::<ProvidersDomain>(value.data.clone())
                            .map_err(parse_err)?;
                        entry.raw.set(Some(value.data.clone()));
                        if !entry.has_data.get_untracked() {
                            entry.has_data.set(true);
                        }
                        self.inner.providers.set(Some(parsed));
                    }
                    DomainName::Geodata => {
                        let parsed = serde_json::from_value::<GeodataDomain>(value.data.clone())
                            .map_err(parse_err)?;
                        entry.raw.set(Some(value.data.clone()));
                        if !entry.has_data.get_untracked() {
                            entry.has_data.set(true);
                        }
                        self.inner.geodata.set(Some(parsed));
                    }
                    DomainName::Traffic => {
                        let parsed = serde_json::from_value::<TrafficDetail>(value.data.clone())
                            .map_err(parse_err)?;
                        entry.raw.set(Some(value.data.clone()));
                        if !entry.has_data.get_untracked() {
                            entry.has_data.set(true);
                        }
                        self.inner.traffic.set(Some(parsed));
                    }
                    DomainName::Connections => {
                        let parsed =
                            serde_json::from_value::<ConnectionsDomain>(value.data.clone())
                                .map_err(parse_err)?;
                        entry.raw.set(Some(value.data.clone()));
                        if !entry.has_data.get_untracked() {
                            entry.has_data.set(true);
                        }
                        self.inner.connections.set(Some(parsed));
                    }
                    DomainName::Requests => {
                        let parsed = serde_json::from_value::<RequestsDomain>(value.data.clone())
                            .map_err(parse_err)?;
                        entry.raw.set(Some(value.data.clone()));
                        if !entry.has_data.get_untracked() {
                            entry.has_data.set(true);
                        }
                        self.inner.requests.set(Some(parsed));
                    }
                    DomainName::Logs => {
                        let parsed = serde_json::from_value::<LogsDomain>(value.data.clone())
                            .map_err(parse_err)?;
                        entry.raw.set(Some(value.data.clone()));
                        if !entry.has_data.get_untracked() {
                            entry.has_data.set(true);
                        }
                        self.inner.logs.set(Some(parsed));
                    }
                    DomainName::Dns => {
                        let parsed = serde_json::from_value::<DnsDomain>(value.data.clone())
                            .map_err(parse_err)?;
                        entry.raw.set(Some(value.data.clone()));
                        if !entry.has_data.get_untracked() {
                            entry.has_data.set(true);
                        }
                        self.inner.dns.set(Some(parsed));
                    }
                    DomainName::About => {
                        let parsed = serde_json::from_value::<AboutDomain>(value.data.clone())
                            .map_err(parse_err)?;
                        entry.raw.set(Some(value.data.clone()));
                        if !entry.has_data.get_untracked() {
                            entry.has_data.set(true);
                        }
                        self.inner.about.set(Some(parsed));
                    }
                    DomainName::Profiles => unreachable!(),
                }
            } else {
                entry.raw.set(Some(value.data.clone()));
                if !entry.has_data.get_untracked() {
                    entry.has_data.set(true);
                }
            }
            return Ok(());
        }

        let parsed =
            serde_json::from_value::<ProfilesDomain>(value.data.clone()).map_err(parse_err)?;
        let mut usage_map: BTreeMap<String, ProfileUsage> = BTreeMap::new();
        for p in &parsed.profiles {
            usage_map.insert(
                p.id.clone(),
                ProfileUsage {
                    upload_bytes: p.upload_bytes,
                    download_bytes: p.download_bytes,
                },
            );
        }
        if self
            .inner
            .profile_usage
            .with_untracked(|old| old != &usage_map)
        {
            self.inner.profile_usage.set(usage_map);
        }
        // Local traffic counters tick independently of the provider's quota.
        // A refreshed quota can also arrive without a config revision change.
        if self.inner.profiles_config_revision.get() == value.config_revision as i64
            && entry.has_data.get_untracked()
            && self.with_profiles_untracked(|previous| {
                previous.is_some_and(|old| {
                    old.profiles.len() == parsed.profiles.len()
                        && old.profiles.iter().zip(&parsed.profiles).all(|(a, b)| {
                            a.id == b.id && a.subscription_user_info == b.subscription_user_info
                        })
                })
            })
        {
            return Ok(());
        }
        self.inner
            .profiles_config_revision
            .set(value.config_revision as i64);
        entry.raw.set(Some(value.data.clone()));
        if !entry.has_data.get_untracked() {
            entry.has_data.set(true);
        }
        self.inner.profiles.set(Some(parsed));
        Ok(())
    }

    fn check_barriers(&self) {
        let current = self.inner.barriers.borrow().clone();
        let sub_err = self.inner.subscription_error.get_untracked();
        for barrier in current {
            let mut pending = false;
            let mut failure = String::new();
            for req in &barrier.required {
                let interest = DomainInterest {
                    domain: req.domain,
                    group_key: req.group_key.clone(),
                };
                if !self
                    .inner
                    .interests
                    .borrow()
                    .contains_key(&domain_key(&interest))
                {
                    continue;
                }
                let entry = self.entry(&interest);
                if entry.phase.get_untracked() == DomainPhase::Error {
                    let e = entry.error.get_untracked();
                    failure = if e.is_empty() { sub_err.clone() } else { e };
                    break;
                }
                if !self.fresh(std::slice::from_ref(&entry.interest))
                    || entry.version.get_untracked() < req.revision as i64
                {
                    pending = true;
                }
            }
            if !failure.is_empty() {
                self.finish_barrier(&barrier, Err(CommittedStateError::new(&failure)));
            } else if !pending {
                self.finish_barrier(&barrier, Ok(()));
            }
        }
    }

    fn finish_barrier(
        &self,
        barrier: &Rc<PendingBarrier>,
        result: Result<(), CommittedStateError>,
    ) {
        {
            let mut list = self.inner.barriers.borrow_mut();
            let before = list.len();
            list.retain(|b| !Rc::ptr_eq(b, barrier));
            if list.len() == before {
                return;
            }
        }
        if let Some(handle) = barrier.timer_handle.take() {
            handle.cancel();
        }
        if let Some(notify) = barrier.notify.borrow_mut().take() {
            notify(result);
        }
    }

    pub fn dispose(&self) {
        self.inner.disposed.set(true);
        let barriers = self.inner.barriers.borrow().clone();
        for b in barriers {
            self.finish_barrier(&b, Err(CommittedStateError::new("View disposed")));
        }
        self.inner.leases.borrow_mut().clear();
        self.inner.interests.borrow_mut().clear();
    }
}

trait ProjectionExt {
    fn interest_is_default(&self) -> bool;
}

impl ProjectionExt for DomainProjection {
    fn interest_is_default(&self) -> bool {
        self.group_key.as_deref().is_none_or(str::is_empty)
    }
}

pub fn profiles_list_with_live_usage(store: &DomainStore) -> Vec<Profile> {
    let Some(domain) = store.profiles() else {
        return Vec::new();
    };
    domain
        .profiles
        .into_iter()
        .map(|mut p| {
            let (up, down) = store.profile_usage(&p.id);
            p.upload_bytes = up;
            p.download_bytes = down;
            p
        })
        .collect()
}

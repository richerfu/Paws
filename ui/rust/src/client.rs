use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;
use std::time::Duration;

use nsh_core::prelude::*;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

use crate::command_data::command_domains;
use crate::domain_store::{CommittedStateError, DomainPhase, DomainStore};
use crate::model::{
    AboutDomain, ConfigDomain, ConnectionsDomain, CoreResult, DnsDomain, DomainInterest,
    DomainName, GeodataDomain, HomeSummary, LaunchParams, LogsDomain, Preferences, Profile,
    ProfilesDomain, ProvidersDomain, ProxiesDomain, RequestsDomain, RulesDomain, StateChanged,
    StatusDomain, TrafficDetail, UiOperationEvent, UiState, VpnAction, VpnConfirmation,
    normalize_js_numbers,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PendingRequestInfo {
    pub id: u64,
    pub is_stop: bool,
}

struct PendingEntry {
    command: String,
    payload: Value,
    action: Option<VpnAction>,
    expired: bool,
    settled: bool,
    timer: Option<Spawned<()>>,
}

struct CoreClientInner {
    pub domains: DomainStore,
    pub preferences: Signal<Preferences>,
    pub pending: Signal<usize>,
    pub pending_commands: Signal<BTreeSet<String>>,
    pub pending_revision: Signal<u64>,
    pub vpn_operation: Signal<Option<VpnAction>>,
    pub vpn_unconfirmed: Signal<Option<(u64, VpnAction)>>,
    pub notice: Signal<(u64, String)>,
    pub warning: Signal<(u64, String)>,
    pub error: Signal<(u64, String)>,
    pub can_scan_qr: Signal<bool>,
    pub can_generate_qr: Signal<bool>,

    owner: Owner,
    disposed: Cell<bool>,
    init_applied: Cell<bool>,
    sequence: Cell<u64>,
    vpn_request_id: Cell<u64>,
    import_sequence: Cell<u64>,
    message_seq: Cell<u64>,
    waiting: RefCell<BTreeMap<u64, PendingEntry>>,
    command_timeout_ms: u64,
    state_timeout_ms: u64,
}

#[derive(Clone)]
pub struct CoreClient {
    inner: Rc<CoreClientInner>,
}

fn is_stop_command(command: &str) -> bool {
    matches!(command, "vpn.stop" | "vpn.recover")
}

fn vpn_action_for_command(command: &str) -> Option<VpnAction> {
    match command {
        "vpn.start" => Some(VpnAction::Start),
        "vpn.stop" | "vpn.recover" => Some(VpnAction::Stop),
        "vpn.restart" => Some(VpnAction::Restart),
        _ => None,
    }
}

fn is_background_command(command: &str) -> bool {
    command.starts_with("state.")
        || matches!(
            command,
            "engines.decision" | "proxies.select" | "proxies.unfix"
        )
}

impl CoreClient {
    pub fn new() -> Self {
        Self::with_timeouts(180_000, 15_000)
    }

    pub fn with_timeouts(command_timeout_ms: u64, state_timeout_ms: u64) -> Self {
        let owner = Owner::current();
        let error_sig = signal((0u64, String::new()));
        let seq_cell = Rc::new(Cell::new(1u64));
        let err_push = error_sig;
        let seq_push = seq_cell.clone();
        let domains = DomainStore::new(
            owner,
            move |msg| {
                let trimmed = msg.trim().to_owned();
                if trimmed.is_empty() {
                    return;
                }
                let seq = seq_push.get();
                seq_push.set(seq + 1);
                err_push.set((seq, trimmed));
            },
            state_timeout_ms,
        );

        let desktop = is_desktop();
        let inner = Rc::new(CoreClientInner {
            domains,
            preferences: signal(Preferences::default()),
            pending: signal(0),
            pending_commands: signal(BTreeSet::new()),
            pending_revision: signal(0),
            vpn_operation: signal(None),
            vpn_unconfirmed: signal(None),
            notice: signal((0, String::new())),
            warning: signal((0, String::new())),
            error: error_sig,
            can_scan_qr: signal(!desktop),
            can_generate_qr: signal(true),
            owner,
            disposed: Cell::new(false),
            init_applied: Cell::new(false),
            sequence: Cell::new(0),
            vpn_request_id: Cell::new(0),
            import_sequence: Cell::new(0),
            message_seq: Cell::new(10_000),
            waiting: RefCell::new(BTreeMap::new()),
            command_timeout_ms,
            state_timeout_ms,
        });
        let client = Self { inner };

        // Wire DomainStore's transport sender to send `core.subscribe` / `core.query`.
        let c_send = client.clone();
        client.inner.domains.set_sender(move |cmd, payload, cb| {
            let method = if cmd == "state.subscribe" {
                "core.subscribe"
            } else {
                "core.query"
            };
            let timeout = Duration::from_millis(c_send.inner.state_timeout_ms);
            let req_id = c_send.next_seq();
            let c_done = c_send.clone();
            let cmd_str = cmd.to_owned();
            c_send.spawn_task(async move {
                let opts = HostCallOptions::default().timeout(timeout);
                let body = json!({
                    "id": req_id,
                    "command": cmd_str,
                    "payload": payload,
                });
                match host_call_with(method, body, opts).await {
                    Ok(mut val) => {
                        if c_done.inner.disposed.get() {
                            return;
                        }
                        normalize_js_numbers(&mut val);
                        if let Ok(result) = serde_json::from_value::<CoreResult>(val.clone()) {
                            if result.ok {
                                cb(Ok(result.data.unwrap_or(Value::Null)));
                            } else {
                                cb(Err(result
                                    .error
                                    .unwrap_or_else(|| "The operation failed".to_owned())));
                            }
                        } else {
                            cb(Ok(val));
                        }
                    }
                    Err(err) => {
                        if !c_done.inner.disposed.get() {
                            cb(Err(err.to_string()));
                        }
                    }
                }
            });
        });

        // Subscribe to host push events.
        let c_init = client.clone();
        on_host_event("core.init", move |data| {
            if c_init.inner.disposed.get() {
                return;
            }
            let mut normalized = data.clone();
            normalize_js_numbers(&mut normalized);
            if let Ok(parsed) = serde_json::from_value::<LaunchParams>(normalized) {
                c_init.apply_launch_params(parsed);
            }
        });

        let c_prefs = client.clone();
        on_host_event("core.preferences", move |data| {
            if c_prefs.inner.disposed.get() {
                return;
            }
            let mut normalized = data.clone();
            normalize_js_numbers(&mut normalized);
            if let Ok(prefs) = serde_json::from_value::<Preferences>(normalized) {
                c_prefs.inner.preferences.set(prefs);
            }
        });

        let c_changed = client.clone();
        on_host_event("core.changed", move |data| {
            if c_changed.inner.disposed.get() {
                return;
            }
            let mut normalized = data.clone();
            normalize_js_numbers(&mut normalized);
            if let Ok(changed) = serde_json::from_value::<StateChanged>(normalized) {
                c_changed.inner.domains.changed(changed);
            }
        });

        let c_op = client.clone();
        on_host_event("core.operation", move |data| {
            if c_op.inner.disposed.get() {
                return;
            }
            let mut normalized = data.clone();
            normalize_js_numbers(&mut normalized);
            if let Ok(ev) = serde_json::from_value::<UiOperationEvent>(normalized) {
                c_op.accept_operation(ev);
            }
        });

        let c_res = client.clone();
        on_host_event("core.result", move |data| {
            if c_res.inner.disposed.get() {
                return;
            }
            let mut normalized = data.clone();
            normalize_js_numbers(&mut normalized);
            if let Ok(res) = serde_json::from_value::<CoreResult>(normalized)
                && res.id == 0
                && !res.ok
            {
                c_res.push_error(
                    res.error
                        .unwrap_or_else(|| "Cannot read application state".to_owned()),
                );
            }
        });

        // Fallback init query when host didn't pre-push or param-seed.
        let c_fallback = client.clone();
        client.spawn_task(async move {
            if c_fallback.inner.disposed.get() || c_fallback.inner.init_applied.get() {
                return;
            }
            if let Ok(mut val) = host_call("core.init", Value::Null).await
                && !c_fallback.inner.disposed.get()
                && !c_fallback.inner.init_applied.get()
            {
                normalize_js_numbers(&mut val);
                if let Ok(parsed) = serde_json::from_value::<LaunchParams>(val) {
                    c_fallback.apply_launch_params(parsed);
                }
            }
        });

        let c_dispose = client.clone();
        cleanup(move || {
            c_dispose.dispose();
        });

        client
    }

    pub fn spawn_task<F: std::future::Future<Output = ()> + 'static>(&self, fut: F) {
        if self.inner.disposed.get() || !self.inner.owner.is_live() {
            return;
        }
        self.inner.owner.run(|| {
            spawn(fut);
        });
    }

    fn next_seq(&self) -> u64 {
        let next = self.inner.sequence.get() + 1;
        self.inner.sequence.set(next);
        next
    }

    pub fn next_import_intent(&self) -> u64 {
        let next = self.inner.import_sequence.get() + 1;
        self.inner.import_sequence.set(next);
        next
    }

    pub fn apply_launch_params(&self, params: LaunchParams) {
        self.inner.init_applied.set(true);
        batch(|| {
            if let Some(prefs) = params.preferences {
                self.inner.preferences.set(prefs);
            }
            if !params.initial_domains.is_empty() {
                self.inner.domains.seed(&params.initial_domains);
            }
        });
    }

    pub fn domains(&self) -> &DomainStore {
        &self.inner.domains
    }

    pub fn connect(&self) {
        self.inner.domains.connect();
    }

    pub fn preferences(&self) -> Preferences {
        self.inner.preferences.get()
    }

    pub fn set_preferences_local(&self, prefs: Preferences) {
        self.inner.preferences.set(prefs);
    }

    pub fn can_scan_qr(&self) -> bool {
        self.inner.can_scan_qr.get()
    }

    pub fn can_generate_qr(&self) -> bool {
        self.inner.can_generate_qr.get()
    }

    pub fn pending(&self) -> usize {
        self.inner.pending.get()
    }

    pub fn is_pending(&self, command: &str) -> bool {
        self.inner
            .pending_commands
            .with(|set| set.contains(command))
    }

    pub fn pending_requests(&self) -> Vec<(String, Value)> {
        let _ = self.inner.pending_revision.get();
        self.inner
            .waiting
            .borrow()
            .values()
            .filter(|e| !e.expired)
            .map(|e| (e.command.clone(), e.payload.clone()))
            .collect()
    }

    pub fn vpn_operation(&self) -> Option<VpnAction> {
        self.inner.vpn_operation.get()
    }

    pub fn vpn_unconfirmed(&self) -> Option<(u64, VpnAction)> {
        self.inner.vpn_unconfirmed.get()
    }

    pub fn preferences_signal(&self) -> Signal<Preferences> {
        self.inner.preferences
    }

    pub fn has_error(&self) -> bool {
        self.inner.error.with(|(_, s)| !s.is_empty())
    }

    pub fn error_text(&self) -> String {
        self.inner.error.with(|(_, s)| s.clone())
    }

    pub fn has_warning(&self) -> bool {
        self.inner.warning.with(|(_, s)| !s.is_empty())
    }

    pub fn warning_seq(&self) -> u64 {
        self.inner.warning.with_untracked(|(seq, _)| *seq)
    }

    pub fn state(&self) -> Option<UiState> {
        let cfg = self.config()?;
        let st = self.status()?;
        let traffic = self.traffic().unwrap_or_default();
        let profiles = self.profiles().map(|p| p.profiles).unwrap_or_default();
        let proxy_groups = self.proxies().map(|p| p.proxy_groups).unwrap_or_default();
        let rules = self.rules().map(|r| r.rules).unwrap_or_default();
        let providers = self.providers().map(|p| p.providers).unwrap_or_default();
        let geodata = self.geodata().map(|g| g.geodata).unwrap_or_default();
        let logs = self.logs().map(|l| l.logs).unwrap_or_default();
        let connections = self
            .connections()
            .map(|c| c.connections)
            .unwrap_or_default();
        let request_history = self
            .requests()
            .map(|r| r.request_history)
            .unwrap_or_default();
        let dns = self.dns().map(|d| d.dns).unwrap_or_default();
        let about = self.about().map(|a| a.about).unwrap_or_default();
        Some(UiState {
            revision: self.latest_revision(),
            config_revision: self.config_revision(),
            vpn_session_id: st.vpn_session_id,
            vpn_connected_at: st.vpn_connected_at,
            vpn_lifecycle: st.vpn_lifecycle,
            engine_loaded: st.engine_loaded,
            active_engine: st.active_engine,
            running: st.running,
            vpn_running: st.vpn_running,
            network_protected: st.network_protected,
            network_protect_error: st.network_protect_error,
            controller_running: st.controller_running,
            controller_addr: st.controller_addr,
            controller_diagnostics: traffic.controller_diagnostics,
            controller_access: cfg.controller_access,
            network_ports: cfg.network_ports,
            active_profile: cfg.active_profile,
            mode: cfg.mode,
            traffic: traffic.traffic,
            traffic_history: traffic.traffic_history,
            dns,
            vpn_options: cfg.vpn_options,
            exit_location: st.exit_location,
            proxy_groups,
            profiles,
            rules,
            providers,
            geodata,
            logs,
            connections,
            request_history,
            about,
        })
    }

    pub async fn run(&self, command: &str, payload: Value) -> Option<Value> {
        self.run_raw(command, payload, None).await
    }

    pub fn notice_signal(&self) -> Signal<(u64, String)> {
        self.inner.notice
    }

    pub fn warning_signal(&self) -> Signal<(u64, String)> {
        self.inner.warning
    }

    pub fn error_signal(&self) -> Signal<(u64, String)> {
        self.inner.error
    }

    pub fn clear_error(&self) {
        if self.inner.disposed.get() {
            return;
        }
        self.inner.error.update(|(_, msg)| msg.clear());
    }

    pub fn push_error(&self, message: impl AsRef<str>) {
        if self.inner.disposed.get() {
            return;
        }
        let msg = message.as_ref().trim().to_owned();
        if msg.is_empty() {
            self.clear_error();
            return;
        }
        let seq = self.inner.message_seq.get() + 1;
        self.inner.message_seq.set(seq);
        self.inner.error.set((seq, msg));
    }

    pub fn push_warning(&self, message: impl AsRef<str>) {
        let msg = message.as_ref().trim().to_owned();
        if msg.is_empty() || self.inner.disposed.get() {
            return;
        }
        let seq = self.inner.message_seq.get() + 1;
        self.inner.message_seq.set(seq);
        self.inner.warning.set((seq, msg));
    }

    pub fn push_notice(&self, message: impl AsRef<str>) {
        let msg = message.as_ref().trim().to_owned();
        if msg.is_empty() || self.inner.disposed.get() {
            return;
        }
        let seq = self.inner.message_seq.get() + 1;
        self.inner.message_seq.set(seq);
        self.inner.notice.set((seq, msg));
    }

    pub fn has_critical(&self) -> bool {
        self.inner
            .domains
            .has(&[DomainName::Config, DomainName::Status])
    }

    pub fn config(&self) -> Option<ConfigDomain> {
        self.inner.domains.config()
    }

    pub fn status(&self) -> Option<StatusDomain> {
        self.inner.domains.status()
    }

    pub fn summary(&self) -> Option<HomeSummary> {
        self.inner.domains.summary()
    }

    pub fn profiles(&self) -> Option<ProfilesDomain> {
        self.inner.domains.profiles()
    }

    pub fn profiles_live(&self) -> Vec<Profile> {
        crate::domain_store::profiles_list_with_live_usage(&self.inner.domains)
    }

    pub fn proxies(&self) -> Option<ProxiesDomain> {
        self.inner.domains.proxies()
    }

    pub fn proxies_group(&self, group_key: &str) -> Option<ProxiesDomain> {
        self.inner.domains.proxies_group(group_key)
    }

    pub fn rules(&self) -> Option<RulesDomain> {
        self.inner.domains.rules()
    }

    pub fn providers(&self) -> Option<ProvidersDomain> {
        self.inner.domains.providers()
    }

    pub fn geodata(&self) -> Option<GeodataDomain> {
        self.inner.domains.geodata()
    }

    pub fn traffic(&self) -> Option<TrafficDetail> {
        self.inner.domains.traffic()
    }

    pub fn connections(&self) -> Option<ConnectionsDomain> {
        self.inner.domains.connections()
    }

    pub fn requests(&self) -> Option<RequestsDomain> {
        self.inner.domains.requests()
    }

    pub fn logs(&self) -> Option<LogsDomain> {
        self.inner.domains.logs()
    }

    pub fn dns(&self) -> Option<DnsDomain> {
        self.inner.domains.dns()
    }

    pub fn about(&self) -> Option<AboutDomain> {
        self.inner.domains.about()
    }

    pub fn config_revision(&self) -> u64 {
        self.inner.domains.config_revision()
    }

    pub fn config_revision_untracked(&self) -> u64 {
        self.inner.domains.config_revision_untracked()
    }

    pub fn latest_revision(&self) -> u64 {
        self.inner.domains.latest_revision()
    }

    pub fn with_config<R>(&self, f: impl FnOnce(Option<&ConfigDomain>) -> R) -> R {
        self.inner.domains.with_config(f)
    }

    pub fn with_config_untracked<R>(&self, f: impl FnOnce(Option<&ConfigDomain>) -> R) -> R {
        self.inner.domains.with_config_untracked(f)
    }

    pub fn with_status<R>(&self, f: impl FnOnce(Option<&StatusDomain>) -> R) -> R {
        self.inner.domains.with_status(f)
    }

    pub fn with_status_untracked<R>(&self, f: impl FnOnce(Option<&StatusDomain>) -> R) -> R {
        self.inner.domains.with_status_untracked(f)
    }

    pub fn with_summary<R>(&self, f: impl FnOnce(Option<&HomeSummary>) -> R) -> R {
        self.inner.domains.with_summary(f)
    }

    pub fn with_summary_untracked<R>(&self, f: impl FnOnce(Option<&HomeSummary>) -> R) -> R {
        self.inner.domains.with_summary_untracked(f)
    }

    pub fn with_traffic<R>(&self, f: impl FnOnce(Option<&TrafficDetail>) -> R) -> R {
        self.inner.domains.with_traffic(f)
    }

    pub fn with_traffic_untracked<R>(&self, f: impl FnOnce(Option<&TrafficDetail>) -> R) -> R {
        self.inner.domains.with_traffic_untracked(f)
    }

    pub fn with_profiles<R>(&self, f: impl FnOnce(Option<&ProfilesDomain>) -> R) -> R {
        self.inner.domains.with_profiles(f)
    }

    pub fn with_profiles_untracked<R>(&self, f: impl FnOnce(Option<&ProfilesDomain>) -> R) -> R {
        self.inner.domains.with_profiles_untracked(f)
    }

    pub fn with_proxies<R>(&self, f: impl FnOnce(Option<&ProxiesDomain>) -> R) -> R {
        self.inner.domains.with_proxies(f)
    }

    pub fn with_proxies_untracked<R>(&self, f: impl FnOnce(Option<&ProxiesDomain>) -> R) -> R {
        self.inner.domains.with_proxies_untracked(f)
    }

    pub fn with_proxies_group<R>(
        &self,
        group_key: &str,
        f: impl FnOnce(Option<&ProxiesDomain>) -> R,
    ) -> R {
        self.inner.domains.with_proxies_group(group_key, f)
    }

    pub fn with_proxies_group_untracked<R>(
        &self,
        group_key: &str,
        f: impl FnOnce(Option<&ProxiesDomain>) -> R,
    ) -> R {
        self.inner
            .domains
            .with_proxies_group_untracked(group_key, f)
    }

    pub fn with_rules<R>(&self, f: impl FnOnce(Option<&RulesDomain>) -> R) -> R {
        self.inner.domains.with_rules(f)
    }

    pub fn with_rules_untracked<R>(&self, f: impl FnOnce(Option<&RulesDomain>) -> R) -> R {
        self.inner.domains.with_rules_untracked(f)
    }

    pub fn with_providers<R>(&self, f: impl FnOnce(Option<&ProvidersDomain>) -> R) -> R {
        self.inner.domains.with_providers(f)
    }

    pub fn with_providers_untracked<R>(&self, f: impl FnOnce(Option<&ProvidersDomain>) -> R) -> R {
        self.inner.domains.with_providers_untracked(f)
    }

    pub fn with_geodata<R>(&self, f: impl FnOnce(Option<&GeodataDomain>) -> R) -> R {
        self.inner.domains.with_geodata(f)
    }

    pub fn with_geodata_untracked<R>(&self, f: impl FnOnce(Option<&GeodataDomain>) -> R) -> R {
        self.inner.domains.with_geodata_untracked(f)
    }

    pub fn with_connections<R>(&self, f: impl FnOnce(Option<&ConnectionsDomain>) -> R) -> R {
        self.inner.domains.with_connections(f)
    }

    pub fn with_connections_untracked<R>(
        &self,
        f: impl FnOnce(Option<&ConnectionsDomain>) -> R,
    ) -> R {
        self.inner.domains.with_connections_untracked(f)
    }

    pub fn with_requests<R>(&self, f: impl FnOnce(Option<&RequestsDomain>) -> R) -> R {
        self.inner.domains.with_requests(f)
    }

    pub fn with_requests_untracked<R>(&self, f: impl FnOnce(Option<&RequestsDomain>) -> R) -> R {
        self.inner.domains.with_requests_untracked(f)
    }

    pub fn with_logs<R>(&self, f: impl FnOnce(Option<&LogsDomain>) -> R) -> R {
        self.inner.domains.with_logs(f)
    }

    pub fn with_logs_untracked<R>(&self, f: impl FnOnce(Option<&LogsDomain>) -> R) -> R {
        self.inner.domains.with_logs_untracked(f)
    }

    pub fn with_dns<R>(&self, f: impl FnOnce(Option<&DnsDomain>) -> R) -> R {
        self.inner.domains.with_dns(f)
    }

    pub fn with_dns_untracked<R>(&self, f: impl FnOnce(Option<&DnsDomain>) -> R) -> R {
        self.inner.domains.with_dns_untracked(f)
    }

    pub fn with_about<R>(&self, f: impl FnOnce(Option<&AboutDomain>) -> R) -> R {
        self.inner.domains.with_about(f)
    }

    pub fn with_about_untracked<R>(&self, f: impl FnOnce(Option<&AboutDomain>) -> R) -> R {
        self.inner.domains.with_about_untracked(f)
    }

    pub fn domain_error(&self, domains: &[DomainName]) -> String {
        let interests: Vec<DomainInterest> =
            domains.iter().copied().map(DomainInterest::from).collect();
        self.inner.domains.error_for(&interests)
    }

    pub fn domain_issues(&self, domains: &[DomainName]) -> String {
        let interests: Vec<DomainInterest> =
            domains.iter().copied().map(DomainInterest::from).collect();
        self.inner.domains.issues_for(&interests)
    }

    pub fn retry_domains(&self, domains: &[DomainName]) {
        let interests: Vec<DomainInterest> =
            domains.iter().copied().map(DomainInterest::from).collect();
        self.inner.domains.retry(Some(&interests));
    }

    pub fn retry_all(&self) {
        self.inner.domains.retry(None);
    }

    pub fn refresh_domains(&self, domains: &[DomainName]) {
        if domains.is_empty() {
            self.retry_all();
        } else {
            self.retry_domains(domains);
        }
    }

    fn update_pending(&self) {
        let waiting = self.inner.waiting.borrow();
        let mut cmds = BTreeSet::new();
        let mut count = 0usize;
        for entry in waiting.values() {
            if !entry.expired {
                cmds.insert(entry.command.clone());
                if !is_background_command(&entry.command) {
                    count += 1;
                }
            }
        }
        drop(waiting);
        batch(|| {
            self.inner.pending_commands.set(cmds);
            self.inner.pending.set(count);
            self.inner.pending_revision.update(|v| *v += 1);
        });
    }

    pub fn accept_operation(&self, ev: UiOperationEvent) {
        if self.inner.disposed.get() {
            return;
        }
        let Some(action) = VpnAction::from_wire(&ev.action) else {
            return;
        };
        let mut waiting = self.inner.waiting.borrow_mut();
        let Some(entry) = waiting.get_mut(&ev.request_id) else {
            return;
        };
        entry.action = Some(action);
        let expired = entry.expired;
        drop(waiting);
        if ev.request_id < self.inner.vpn_request_id.get() {
            return;
        }
        self.inner.vpn_request_id.set(ev.request_id);
        batch(|| {
            if expired {
                self.inner.vpn_operation.set(None);
                self.inner
                    .vpn_unconfirmed
                    .set(Some((ev.request_id, action)));
            } else {
                self.inner.vpn_unconfirmed.set(None);
                self.inner.vpn_operation.set(Some(action));
            }
        });
    }

    pub async fn send(&self, command: &str, mut payload: Value) -> Result<Value, String> {
        if self.inner.disposed.get() {
            return Err("View disposed".to_owned());
        }
        if self.inner.domains.observing() {
            let required = command_domains(command);
            if !self.inner.domains.ready_for_command(required) {
                return Err(
                    "Required state is loading or unavailable. Reload it before making changes."
                        .to_owned(),
                );
            }
            if matches!(command, "proxies.select" | "proxies.unfix") {
                let config_fresh = self
                    .inner
                    .domains
                    .fresh(&[DomainInterest::from(DomainName::Config)]);
                let proxies_fresh = self
                    .inner
                    .domains
                    .fresh(&[DomainInterest::from(DomainName::Proxies)]);
                let group_fresh =
                    payload
                        .get("group")
                        .and_then(Value::as_str)
                        .is_some_and(|group| {
                            self.inner.domains.fresh(&[DomainInterest {
                                domain: DomainName::Proxies,
                                group_key: Some(group.to_owned()),
                            }])
                        });
                if !config_fresh || !(proxies_fresh || group_fresh) {
                    return Err(
                        "Proxy group data is loading or unavailable. Reload it before changing selection."
                            .to_owned(),
                    );
                }
            }
            if matches!(command, "connections.close" | "connections.closeAll")
                && !self
                    .inner
                    .domains
                    .fresh(&[DomainInterest::from(DomainName::Connections)])
                && !self
                    .inner
                    .domains
                    .fresh(&[DomainInterest::from(DomainName::Requests)])
            {
                return Err(
                    "Connection data is loading or unavailable. Reload it before closing connections."
                        .to_owned(),
                );
            }
        }

        if matches!(command, "profiles.importUrl" | "profiles.importContent")
            && let Some(obj) = payload.as_object_mut()
            && !obj.contains_key("intentId")
        {
            obj.insert("intentId".to_owned(), json!(self.next_import_intent()));
        }

        let vpn_action = vpn_action_for_command(command);
        if let Some(action) = vpn_action {
            if action != VpnAction::Stop && self.inner.vpn_unconfirmed.get_untracked().is_some() {
                return Err(
                    "The previous VPN operation is unconfirmed. Confirm it or stop and resynchronize first."
                        .to_owned(),
                );
            }
            if let Some(active) = self.inner.vpn_operation.get_untracked()
                && (action != VpnAction::Stop || active == VpnAction::Stop)
            {
                return Err("VPN operation already in progress".to_owned());
            }
        }

        let id = self.next_seq();
        if let Some(action) = vpn_action {
            self.inner.vpn_request_id.set(id);
            self.inner.vpn_operation.set(Some(action));
        }

        let interactive_platform = matches!(
            command,
            "platform.importFile"
                | "platform.export"
                | "platform.exportQr"
                | "platform.scan"
                | "platform.qr"
        );
        let timeout_ms = if command.starts_with("state.") {
            self.inner.state_timeout_ms
        } else {
            self.inner.command_timeout_ms
        };

        let timer_client = self.clone();
        let timer = if self.inner.owner.is_live() && timeout_ms > 0 {
            Some(self.inner.owner.run(|| {
                set_timeout(Duration::from_millis(timeout_ms), move || {
                    let mut waiting = timer_client.inner.waiting.borrow_mut();
                    let Some(entry) = waiting.get_mut(&id) else {
                        return;
                    };
                    entry.expired = true;
                    let expired_action = entry.action;
                    drop(waiting);
                    batch(|| {
                        if let Some(act) = expired_action
                            && id == timer_client.inner.vpn_request_id.get()
                        {
                            timer_client.inner.vpn_operation.set(None);
                            timer_client.inner.vpn_unconfirmed.set(Some((id, act)));
                        }
                        timer_client.update_pending();
                    });
                })
            }))
        } else {
            None
        };

        self.inner.waiting.borrow_mut().insert(
            id,
            PendingEntry {
                command: command.to_owned(),
                payload: payload.clone(),
                action: vpn_action,
                expired: false,
                settled: false,
                timer,
            },
        );
        self.update_pending();

        let call_opts = if interactive_platform {
            HostCallOptions::default().timeout(Duration::ZERO)
        } else {
            HostCallOptions::default().timeout(Duration::from_millis(timeout_ms))
        };

        let response = host_call_with(
            "core.command",
            json!({ "id": id, "command": command, "payload": payload }),
            call_opts,
        )
        .await;

        let removed = self.inner.waiting.borrow_mut().remove(&id);
        let (was_expired, req_action) = match removed {
            Some(mut entry) => {
                if let Some(h) = entry.timer.take() {
                    h.cancel();
                }
                (entry.expired, entry.action)
            }
            None => (false, vpn_action),
        };
        let _ = is_stop_command(command);

        if self.inner.disposed.get() {
            return Err("View disposed".to_owned());
        }

        if was_expired {
            self.update_pending();
            return Err(if req_action.is_some() {
                "The VPN operation is unconfirmed. Confirm the original operation or stop and resynchronize."
                    .to_owned()
            } else {
                "The operation timed out without a confirmed final result.".to_owned()
            });
        }

        let result: CoreResult = match response {
            Ok(mut val) => {
                normalize_js_numbers(&mut val);
                match serde_json::from_value(val) {
                    Ok(parsed) => parsed,
                    Err(e) => {
                        batch(|| {
                            if id == self.inner.vpn_request_id.get() {
                                self.inner.vpn_operation.set(None);
                            }
                            self.update_pending();
                        });
                        return Err(format!("Invalid host response: {e}"));
                    }
                }
            }
            Err(err) => {
                batch(|| {
                    if id == self.inner.vpn_request_id.get() {
                        self.inner.vpn_operation.set(None);
                    }
                    self.update_pending();
                });
                return Err(err.to_string());
            }
        };

        self.process_result(id, command, &payload, &result).await
    }

    async fn process_result(
        &self,
        id: u64,
        command: &str,
        payload: &Value,
        result: &CoreResult,
    ) -> Result<Value, String> {
        let mut recovery_error = None::<String>;
        let confirmation = result
            .data
            .as_ref()
            .and_then(|v| serde_json::from_value::<VpnConfirmation>(v.clone()).ok());

        batch(|| {
            if id == self.inner.vpn_request_id.get() {
                self.inner.vpn_operation.set(None);
            }
            if let Some((unconfirmed_id, _)) = self.inner.vpn_unconfirmed.get_untracked()
                && id == unconfirmed_id
            {
                self.inner.vpn_unconfirmed.set(None);
            }

            if command == "vpn.confirm"
                && result.ok
                && let Some(ref conf) = confirmation
                && self
                    .inner
                    .vpn_unconfirmed
                    .get_untracked()
                    .is_some_and(|(uid, _)| uid == conf.request_id)
            {
                if conf.status == "succeeded" || conf.status == "failed" {
                    self.inner.vpn_unconfirmed.set(None);
                    if conf.status == "failed" {
                        recovery_error = Some(if conf.error.is_empty() {
                            "The VPN operation failed".to_owned()
                        } else {
                            conf.error.clone()
                        });
                    }
                } else if conf.status == "unavailable" {
                    recovery_error = Some(if conf.error.is_empty() {
                        "The original operation receipt is unavailable. Stop and resynchronize."
                            .to_owned()
                    } else {
                        conf.error.clone()
                    });
                }
            }

            let expected_id = payload.get("requestId").and_then(Value::as_u64);
            let recovered = command != "vpn.recover"
                || confirmation
                    .as_ref()
                    .is_some_and(|c| c.status == "succeeded" && Some(c.request_id) == expected_id);
            if id == self.inner.vpn_request_id.get() && result.ok && recovered {
                self.inner.vpn_unconfirmed.set(None);
            }
            if command == "vpn.recover" && result.ok && !recovered {
                recovery_error = Some(
                    confirmation
                        .as_ref()
                        .map(|c| c.error.clone())
                        .filter(|e| !e.is_empty())
                        .unwrap_or_else(|| {
                            "The stop operation is unconfirmed. Confirm it or retry recovery."
                                .to_owned()
                        }),
                );
            }
            self.update_pending();
        });

        if let Some(msg) = recovery_error {
            self.push_error(msg);
        }

        if !result.ok {
            return Err(result
                .error
                .clone()
                .unwrap_or_else(|| "The operation failed".to_owned()));
        }

        if let Some(ref refresh_err) = result.state_refresh_error {
            self.inner.domains.retry(None);
            self.push_warning(CommittedStateError::new(refresh_err).0);
            return Ok(result.data.clone().unwrap_or(Value::Null));
        }

        if let Some(ref barrier) = result.barrier
            && !command.starts_with("state.")
            && let Err(err) = self.await_barrier(barrier.clone()).await
        {
            self.push_warning(err.0);
        }

        Ok(result.data.clone().unwrap_or(Value::Null))
    }

    async fn await_barrier(
        &self,
        barrier: crate::model::StateBarrier,
    ) -> Result<(), CommittedStateError> {
        use std::task::{Context, Poll, Waker};

        struct BarrierState {
            done: bool,
            result: Option<Result<(), CommittedStateError>>,
            waker: Option<Waker>,
        }

        let state = Rc::new(RefCell::new(BarrierState {
            done: false,
            result: None,
            waker: None,
        }));
        let state_cb = state.clone();
        self.inner.domains.wait_for(barrier, move |res| {
            let mut st = state_cb.borrow_mut();
            st.done = true;
            st.result = Some(res);
            if let Some(w) = st.waker.take() {
                w.wake();
            }
        });

        struct BarrierFuture(Rc<RefCell<BarrierState>>);
        impl std::future::Future for BarrierFuture {
            type Output = Result<(), CommittedStateError>;
            fn poll(self: std::pin::Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
                let mut st = self.0.borrow_mut();
                if st.done {
                    Poll::Ready(st.result.take().unwrap_or(Ok(())))
                } else {
                    st.waker = Some(cx.waker().clone());
                    Poll::Pending
                }
            }
        }

        BarrierFuture(state).await
    }

    pub async fn run_raw(
        &self,
        command: &str,
        payload: Value,
        success: Option<String>,
    ) -> Option<Value> {
        let warn_before = self.warning_seq();
        match self.send(command, payload).await {
            Ok(data) => {
                if let Some(msg) = success
                    && !msg.is_empty()
                    && !self.inner.disposed.get()
                    && self.warning_seq() == warn_before
                {
                    self.push_notice(msg);
                }
                Some(data)
            }
            Err(err) => {
                if !self.inner.disposed.get() {
                    self.push_error(err);
                }
                None
            }
        }
    }

    pub async fn run_typed<T: DeserializeOwned>(
        &self,
        command: &str,
        payload: Value,
        success: Option<String>,
    ) -> Option<T> {
        let warn_before = self.warning_seq();
        let data = self.run_raw(command, payload, None).await?;
        match serde_json::from_value::<T>(data) {
            Ok(parsed) => {
                if let Some(msg) = success
                    && !msg.is_empty()
                    && !self.inner.disposed.get()
                    && self.warning_seq() == warn_before
                {
                    self.push_notice(msg);
                }
                Some(parsed)
            }
            Err(err) => {
                self.push_error(format!("Invalid response payload: {err}"));
                None
            }
        }
    }

    pub fn open_external_url(&self, url: &str) {
        let client = self.clone();
        let target = url.to_owned();
        self.spawn_task(async move {
            let _ = client
                .run_raw("platform.openUrl", json!({ "url": target }), None)
                .await;
        });
    }

    pub fn dispose(&self) {
        self.inner.disposed.set(true);
        self.inner.domains.dispose();
        let mut waiting = self.inner.waiting.borrow_mut();
        for (_, mut entry) in std::mem::take(&mut *waiting) {
            if let Some(h) = entry.timer.take() {
                h.cancel();
            }
            entry.settled = true;
        }
    }
}

pub fn domain_phase_is_loading(phase: DomainPhase) -> bool {
    phase == DomainPhase::Loading
}

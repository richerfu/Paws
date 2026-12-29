use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::{Number, Value};

/// `napi-ohos` converts any JavaScript integer `> u32::MAX` (e.g. Unix ms timestamps
/// like `vpnConnectedAt` or subscription quotas `> 4 GiB`) into a float `serde_json::Number`.
/// Recursively convert integral finite JS safe-integer floats back into integer `Number`s
/// so `serde_json::from_value` into `u64`/`i64` fields succeeds on HarmonyOS.
pub fn normalize_js_numbers(value: &mut Value) {
    const MAX_SAFE_INT: f64 = 9_007_199_254_740_991.0; // (1u64 << 53) - 1
    match value {
        Value::Number(n) => {
            if !n.is_i64()
                && !n.is_u64()
                && let Some(f) = n.as_f64()
                && f.is_finite()
                && f.fract() == 0.0
            {
                if (0.0..=MAX_SAFE_INT).contains(&f) {
                    *n = Number::from(f as u64);
                } else if (-MAX_SAFE_INT..0.0).contains(&f) {
                    *n = Number::from(f as i64);
                }
            }
        }
        Value::Array(items) => {
            for item in items {
                normalize_js_numbers(item);
            }
        }
        Value::Object(map) => {
            for (_, v) in map.iter_mut() {
                normalize_js_numbers(v);
            }
        }
        _ => {}
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Preferences {
    #[serde(default = "default_system")]
    pub language: String,
    #[serde(default = "default_system")]
    pub theme: String,
    #[serde(default)]
    pub advanced: bool,
    #[serde(default = "default_locale")]
    pub system_locale: String,
    #[serde(default)]
    pub system_color_mode: Option<i32>,
}

fn default_system() -> String {
    "system".to_owned()
}

fn default_locale() -> String {
    "zh-CN".to_owned()
}

impl Default for Preferences {
    fn default() -> Self {
        Self {
            language: default_system(),
            theme: default_system(),
            advanced: false,
            system_locale: default_locale(),
            system_color_mode: None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "camelCase")]
pub struct SubscriptionUserInfo {
    #[serde(default)]
    pub upload_bytes: u64,
    #[serde(default)]
    pub download_bytes: u64,
    #[serde(default)]
    pub total_bytes: Option<u64>,
    #[serde(default)]
    pub expire_at: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "camelCase")]
pub struct SubscriptionMetadata {
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub web_page_url: Option<String>,
    #[serde(default)]
    pub support_url: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "camelCase")]
pub struct Profile {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub source: String,
    #[serde(default)]
    pub active: bool,
    #[serde(default)]
    pub updated_at: Option<String>,
    #[serde(default)]
    pub last_refresh_at: Option<String>,
    #[serde(default)]
    pub last_refresh_error: Option<String>,
    #[serde(default)]
    pub subscription_url: Option<String>,
    #[serde(default)]
    pub rule_count: usize,
    #[serde(default)]
    pub has_backup: bool,
    #[serde(default)]
    pub upload_bytes: u64,
    #[serde(default)]
    pub download_bytes: u64,
    #[serde(default)]
    pub subscription_user_info: Option<SubscriptionUserInfo>,
    #[serde(default)]
    pub subscription_metadata: Option<SubscriptionMetadata>,
    #[serde(default)]
    pub next_refresh_at: Option<String>,
    #[serde(default)]
    pub refresh_due: bool,
    #[serde(default)]
    pub raw_yaml_path: Option<String>,
    #[serde(default)]
    pub runtime_yaml_path: Option<String>,
}

impl Profile {
    pub fn has_source(&self) -> bool {
        !self.source.trim().is_empty()
            || self
                .subscription_url
                .as_deref()
                .is_some_and(|u| !u.trim().is_empty())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ThemeMode {
    #[default]
    System,
    Light,
    Dark,
}

impl ThemeMode {
    pub fn from_pref(s: &str) -> Self {
        match s {
            "light" => Self::Light,
            "dark" => Self::Dark,
            _ => Self::System,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum VpnLifecycle {
    #[default]
    Stopped,
    EngineLoaded,
    Starting,
    Connected,
    ProtectFailed,
    Failed,
}

impl VpnLifecycle {
    pub fn from_status(s: &str) -> Self {
        match s {
            "engine-loaded" => Self::EngineLoaded,
            "starting" => Self::Starting,
            "connected" => Self::Connected,
            "protect-failed" => Self::ProtectFailed,
            "failed" => Self::Failed,
            _ => Self::Stopped,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "camelCase")]
pub struct Proxy {
    pub name: String,
    #[serde(default)]
    pub proxy_type: String,
    #[serde(default)]
    pub delay_ms: Option<u64>,
    #[serde(default)]
    pub selected: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "camelCase")]
pub struct ProxyGroup {
    pub name: String,
    #[serde(default)]
    pub group_type: String,
    #[serde(default)]
    pub selected: Option<String>,
    #[serde(default)]
    pub fixed: Option<String>,
    #[serde(default)]
    pub proxies: Vec<Proxy>,
    #[serde(default)]
    pub member_count: Option<usize>,
    #[serde(default)]
    pub effective_selected_node: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "camelCase")]
pub struct Rule {
    pub id: String,
    #[serde(default)]
    pub profile_id: String,
    pub line: String,
    #[serde(default)]
    pub enabled: bool,
    #[serde(default)]
    pub order: usize,
    #[serde(default)]
    pub source: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "camelCase")]
pub struct ProviderMember {
    pub name: String,
    #[serde(default)]
    pub proxy_type: String,
    #[serde(default)]
    pub alive: Option<bool>,
    #[serde(default)]
    pub delay_ms: Option<u64>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "camelCase")]
pub struct Provider {
    pub name: String,
    #[serde(default)]
    pub provider_type: String,
    #[serde(default)]
    pub path: Option<String>,
    #[serde(default)]
    pub url: Option<String>,
    #[serde(default)]
    pub cache_exists: bool,
    #[serde(default)]
    pub cache_bytes: Option<u64>,
    #[serde(default)]
    pub last_refresh_at: Option<String>,
    #[serde(default)]
    pub last_refresh_error: Option<String>,
    #[serde(default)]
    pub vehicle_type: Option<String>,
    #[serde(default)]
    pub interval_seconds: Option<u64>,
    #[serde(default)]
    pub filter: Option<String>,
    #[serde(default)]
    pub exclude_filter: Option<String>,
    #[serde(default)]
    pub behavior: Option<String>,
    #[serde(default)]
    pub format: Option<String>,
    #[serde(default)]
    pub health_check_enabled: Option<bool>,
    #[serde(default)]
    pub health_check_url: Option<String>,
    #[serde(default)]
    pub health_check_interval_seconds: Option<u64>,
    #[serde(default)]
    pub stale_cache_available: Option<bool>,
    #[serde(default)]
    pub members: Vec<ProviderMember>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "camelCase")]
pub struct Connection {
    pub id: String,
    #[serde(default)]
    pub host: String,
    #[serde(default)]
    pub domain: String,
    #[serde(default)]
    pub destination_ip: String,
    #[serde(default)]
    pub destination_port: u16,
    #[serde(default)]
    pub network: String,
    #[serde(default)]
    pub domain_source: Option<String>,
    #[serde(default)]
    pub rule: String,
    #[serde(default)]
    pub proxy: String,
    #[serde(default)]
    pub chains: Option<Vec<String>>,
    #[serde(default)]
    pub started_at: Option<String>,
    #[serde(default)]
    pub rule_payload: Option<String>,
    #[serde(default)]
    pub upload_bytes: u64,
    #[serde(default)]
    pub download_bytes: u64,
    #[serde(default)]
    pub active: Option<bool>,
    #[serde(default)]
    pub updated_at: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "camelCase")]
pub struct VpnOptions {
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub bypass_easy_tier: bool,
    #[serde(default)]
    pub engine: String,
    #[serde(default)]
    pub stack: String,
    #[serde(default)]
    pub mtu: u32,
    #[serde(default)]
    pub ipv6: bool,
    #[serde(default)]
    pub system_proxy: bool,
    #[serde(default)]
    pub dns_hijacking: bool,
    #[serde(default)]
    pub allow_bypass: bool,
    // The core defaults missing collections to empty, but rejects JSON null.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trusted_applications: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub blocked_applications: Option<Vec<String>>,
    #[serde(default)]
    pub addresses: Vec<String>,
    #[serde(default)]
    pub routes: Vec<String>,
    #[serde(default)]
    pub dns_addresses: Vec<String>,
    #[serde(default)]
    pub dns_servers: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dns_fallbacks: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dns_nameserver_policy: Option<BTreeMap<String, Vec<String>>>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "camelCase")]
pub struct NetworkPorts {
    #[serde(default)]
    pub mixed_port: u16,
    #[serde(default)]
    pub controller_port: u16,
    #[serde(default)]
    pub mixed_enabled: bool,
    #[serde(default)]
    pub controller_enabled: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "camelCase")]
pub struct ControllerAccess {
    #[serde(default)]
    pub allow_lan: bool,
    #[serde(default)]
    pub secret: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "camelCase")]
pub struct ControllerDiagnostics {
    #[serde(default)]
    pub memory_available: Option<bool>,
    #[serde(default)]
    pub memory_limit_available: Option<bool>,
    #[serde(default)]
    pub memory_scope: Option<String>,
    #[serde(default)]
    pub memory_error: Option<String>,
    #[serde(default)]
    pub memory_in_use_bytes: u64,
    #[serde(default)]
    pub memory_limit_bytes: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct TrafficSnapshot {
    #[serde(default)]
    pub upload_bytes: u64,
    #[serde(default)]
    pub download_bytes: u64,
    #[serde(default)]
    pub upload_speed: f64,
    #[serde(default)]
    pub download_speed: f64,
    #[serde(default)]
    pub tun_upload_bytes: u64,
    #[serde(default)]
    pub tun_download_bytes: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct TrafficPoint {
    #[serde(default)]
    pub download_speed: f64,
    #[serde(default)]
    pub upload_speed: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "camelCase")]
pub struct DnsRecentQuery {
    pub name: String,
    #[serde(default)]
    pub record_type: String,
    #[serde(default)]
    pub count: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "camelCase")]
pub struct DnsState {
    #[serde(default)]
    pub hijacking: Option<bool>,
    #[serde(default)]
    pub nameserver_policy: Option<BTreeMap<String, Vec<String>>>,
    #[serde(default)]
    pub tun_addresses: Option<Vec<String>>,
    #[serde(default)]
    pub model: String,
    #[serde(default)]
    pub listen: String,
    #[serde(default)]
    pub upstreams: Vec<String>,
    #[serde(default)]
    pub fallbacks: Vec<String>,
    #[serde(default)]
    pub statistics_available: bool,
    #[serde(default)]
    pub statistics_error: Option<String>,
    #[serde(default)]
    pub configuration_error: Option<String>,
    #[serde(default)]
    pub handled_packets: u64,
    #[serde(default)]
    pub cache_hits: u64,
    #[serde(default)]
    pub cache_misses: u64,
    #[serde(default)]
    pub recent_queries: Vec<DnsRecentQuery>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "camelCase")]
pub struct ExitLocation {
    #[serde(default)]
    pub ip: String,
    #[serde(default)]
    pub country: String,
    #[serde(default)]
    pub country_code: String,
    #[serde(default)]
    pub provider: Option<String>,
    #[serde(default)]
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "camelCase")]
pub struct GeodataFile {
    pub name: String,
    #[serde(default)]
    pub path: String,
    #[serde(default)]
    pub exists: bool,
    #[serde(default)]
    pub bytes: Option<u64>,
    #[serde(default)]
    pub updated_at: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "camelCase")]
pub struct LogEntry {
    pub level: String,
    pub message: String,
    #[serde(default)]
    pub timestamp: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "camelCase")]
pub struct ExitIpService {
    pub name: String,
    #[serde(default)]
    pub documentation_url: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "camelCase")]
pub struct AboutData {
    #[serde(default)]
    pub app_version: String,
    #[serde(default)]
    pub core_version: String,
    #[serde(default)]
    pub meow_rs_version: String,
    #[serde(default)]
    pub mihomo_version: String,
    #[serde(default)]
    pub sing_box_version: String,
    #[serde(default)]
    pub rust_version: String,
    #[serde(default)]
    pub ui_runtime: String,
    #[serde(default)]
    pub ui_runtime_version: String,
    #[serde(default)]
    pub privacy_summary: Vec<String>,
    #[serde(default)]
    pub exit_ip_services: Vec<ExitIpService>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "camelCase")]
pub struct HomeSummary {
    #[serde(default)]
    pub app_version: String,
    #[serde(default)]
    pub profile_count: usize,
    #[serde(default)]
    pub active_profile_name: Option<String>,
    #[serde(default)]
    pub global_node_count: usize,
    #[serde(default)]
    pub node_count: usize,
    #[serde(default)]
    pub group_count: usize,
    #[serde(default)]
    pub primary_selected_group: Option<String>,
    #[serde(default)]
    pub primary_selected_node: Option<String>,
    #[serde(default)]
    pub primary_selected_delay_ms: Option<u64>,
    #[serde(default)]
    pub global_selected_node: Option<String>,
    #[serde(default)]
    pub global_selected_delay_ms: Option<u64>,
    #[serde(default)]
    pub latest_rule_node: Option<String>,
    #[serde(default)]
    pub groups: Vec<ProxyGroup>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "camelCase")]
pub struct ActiveProfileUsage {
    #[serde(default)]
    pub upload_bytes: u64,
    #[serde(default)]
    pub download_bytes: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "camelCase")]
pub struct ConnectionSummary {
    #[serde(default)]
    pub count: usize,
    #[serde(default)]
    pub upload_bytes: u64,
    #[serde(default)]
    pub download_bytes: u64,
    #[serde(default)]
    pub recent: Vec<Connection>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct TrafficDetail {
    #[serde(default)]
    pub traffic: TrafficSnapshot,
    #[serde(default)]
    pub traffic_history: Vec<TrafficPoint>,
    #[serde(default)]
    pub controller_diagnostics: ControllerDiagnostics,
    #[serde(default)]
    pub active_profile_usage: Option<ActiveProfileUsage>,
    #[serde(default)]
    pub connection_summary_available: Option<bool>,
    #[serde(default)]
    pub connection_summary: ConnectionSummary,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "camelCase")]
pub struct ConfigDomain {
    #[serde(default)]
    pub active_profile: Option<String>,
    #[serde(default)]
    pub mode: String,
    #[serde(default)]
    pub vpn_options: VpnOptions,
    #[serde(default)]
    pub controller_access: ControllerAccess,
    #[serde(default)]
    pub network_ports: NetworkPorts,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "camelCase")]
pub struct StatusDomain {
    #[serde(default)]
    pub vpn_session_id: Option<String>,
    #[serde(default)]
    pub vpn_connected_at: Option<u64>,
    #[serde(default)]
    pub vpn_lifecycle: String,
    #[serde(default)]
    pub engine_loaded: bool,
    #[serde(default)]
    pub active_engine: Option<String>,
    #[serde(default)]
    pub running: bool,
    #[serde(default)]
    pub vpn_running: bool,
    #[serde(default)]
    pub network_protected: bool,
    #[serde(default)]
    pub network_protect_error: Option<String>,
    #[serde(default)]
    pub controller_running: bool,
    #[serde(default)]
    pub controller_addr: Option<String>,
    #[serde(default)]
    pub exit_location: ExitLocation,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "camelCase")]
pub struct ProfilesDomain {
    #[serde(default)]
    pub profiles: Vec<Profile>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "camelCase")]
pub struct ProxiesDomain {
    #[serde(default)]
    pub proxy_groups: Vec<ProxyGroup>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "camelCase")]
pub struct RuntimeRule {
    #[serde(default)]
    pub rule_type: String,
    #[serde(default)]
    pub payload: String,
    #[serde(default)]
    pub target: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "camelCase")]
pub struct RulesDomain {
    #[serde(default)]
    pub rules: Vec<Rule>,
    #[serde(default)]
    pub runtime_rules: Option<Vec<RuntimeRule>>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "camelCase")]
pub struct ProviderRuntimeAvailability {
    pub name: String,
    #[serde(default)]
    pub provider_type: String,
    #[serde(default)]
    pub available: bool,
    #[serde(default)]
    pub reason: Option<String>,
    #[serde(default)]
    pub rule_count: Option<usize>,
    #[serde(default)]
    pub updated_at: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "camelCase")]
pub struct ProvidersDomain {
    #[serde(default)]
    pub providers: Vec<Provider>,
    #[serde(default)]
    pub runtime_availability: Option<Vec<ProviderRuntimeAvailability>>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "camelCase")]
pub struct GeodataDomain {
    #[serde(default)]
    pub geodata: Vec<GeodataFile>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "camelCase")]
pub struct ConnectionsDomain {
    #[serde(default)]
    pub connections: Vec<Connection>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "camelCase")]
pub struct RequestsDomain {
    #[serde(default)]
    pub request_history: Vec<Connection>,
    #[serde(default)]
    pub sampled: Option<bool>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "camelCase")]
pub struct LogsDomain {
    #[serde(default)]
    pub logs: Vec<LogEntry>,
    #[serde(default)]
    pub recording_error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "camelCase")]
pub struct DnsDomain {
    #[serde(default)]
    pub dns: DnsState,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "camelCase")]
pub struct AboutDomain {
    #[serde(default)]
    pub about: AboutData,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[serde(rename_all = "camelCase")]
pub enum DomainName {
    Config,
    Status,
    Summary,
    Profiles,
    Proxies,
    Rules,
    Providers,
    Geodata,
    Traffic,
    Connections,
    Requests,
    Logs,
    Dns,
    About,
}

impl DomainName {
    pub const ALL: [Self; 14] = [
        Self::Config,
        Self::Status,
        Self::Summary,
        Self::Profiles,
        Self::Proxies,
        Self::Rules,
        Self::Providers,
        Self::Geodata,
        Self::Traffic,
        Self::Connections,
        Self::Requests,
        Self::Logs,
        Self::Dns,
        Self::About,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Config => "config",
            Self::Status => "status",
            Self::Summary => "summary",
            Self::Profiles => "profiles",
            Self::Proxies => "proxies",
            Self::Rules => "rules",
            Self::Providers => "providers",
            Self::Geodata => "geodata",
            Self::Traffic => "traffic",
            Self::Connections => "connections",
            Self::Requests => "requests",
            Self::Logs => "logs",
            Self::Dns => "dns",
            Self::About => "about",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[serde(rename_all = "camelCase")]
pub struct DomainInterest {
    pub domain: DomainName,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group_key: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct UiState {
    pub revision: u64,
    pub config_revision: u64,
    pub vpn_session_id: Option<String>,
    pub vpn_connected_at: Option<u64>,
    pub vpn_lifecycle: String,
    pub engine_loaded: bool,
    pub active_engine: Option<String>,
    pub running: bool,
    pub vpn_running: bool,
    pub network_protected: bool,
    pub network_protect_error: Option<String>,
    pub controller_running: bool,
    pub controller_addr: Option<String>,
    pub controller_diagnostics: ControllerDiagnostics,
    pub controller_access: ControllerAccess,
    pub network_ports: NetworkPorts,
    pub active_profile: Option<String>,
    pub mode: String,
    pub traffic: TrafficSnapshot,
    pub traffic_history: Vec<TrafficPoint>,
    pub dns: DnsState,
    pub vpn_options: VpnOptions,
    pub exit_location: ExitLocation,
    pub proxy_groups: Vec<ProxyGroup>,
    pub profiles: Vec<Profile>,
    pub rules: Vec<Rule>,
    pub providers: Vec<Provider>,
    pub geodata: Vec<GeodataFile>,
    pub logs: Vec<LogEntry>,
    pub connections: Vec<Connection>,
    pub request_history: Vec<Connection>,
    pub about: AboutData,
}

pub type DomainInput = DomainInterest;

impl From<DomainName> for DomainInterest {
    fn from(domain: DomainName) -> Self {
        Self {
            domain,
            group_key: None,
        }
    }
}

impl DomainInterest {
    pub fn key(&self) -> String {
        match self.group_key.as_deref() {
            Some(group) if !group.is_empty() => format!("{}:{group}", self.domain.as_str()),
            _ => self.domain.as_str().to_owned(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct DomainRevision {
    pub domain: DomainName,
    #[serde(default)]
    pub group_key: Option<String>,
    #[serde(default)]
    pub revision: u64,
}

impl DomainRevision {
    pub fn key(&self) -> String {
        match self.group_key.as_deref() {
            Some(group) if !group.is_empty() => format!("{}:{group}", self.domain.as_str()),
            _ => self.domain.as_str().to_owned(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "camelCase")]
pub struct StateChanged {
    #[serde(default)]
    pub generation: u64,
    #[serde(default)]
    pub revision: u64,
    #[serde(default)]
    pub changes: Vec<DomainRevision>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "camelCase")]
pub struct StateBarrier {
    #[serde(default)]
    pub generation: u64,
    #[serde(default)]
    pub required: Vec<DomainRevision>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "camelCase")]
pub struct ObservationIssue {
    pub field: String,
    pub reason: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "camelCase")]
pub struct ObservationMeta {
    #[serde(default)]
    pub engine: Option<String>,
    #[serde(default)]
    pub session: Option<String>,
    #[serde(default)]
    pub issues: Vec<ObservationIssue>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DomainProjection {
    pub domain: DomainName,
    #[serde(default)]
    pub group_key: Option<String>,
    #[serde(default)]
    pub generation: u64,
    #[serde(default)]
    pub revision: u64,
    #[serde(default)]
    pub config_revision: u64,
    pub data: Value,
    #[serde(default)]
    pub observation: Option<ObservationMeta>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CoreResult {
    #[serde(default)]
    pub id: u64,
    #[serde(default)]
    pub ok: bool,
    #[serde(default)]
    pub error: Option<String>,
    #[serde(default)]
    pub data: Option<Value>,
    #[serde(default)]
    pub barrier: Option<StateBarrier>,
    #[serde(default)]
    pub state_refresh_error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "camelCase")]
pub struct LogArchive {
    pub file_name: String,
    #[serde(default)]
    pub bytes: u64,
    #[serde(default)]
    pub date: Option<String>,
    #[serde(default)]
    pub active: Option<bool>,
    #[serde(default)]
    pub updated_at: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "camelCase")]
pub struct LogRecording {
    #[serde(default)]
    pub enabled: bool,
    #[serde(default)]
    pub archives: Option<Vec<LogArchive>>,
    #[serde(default)]
    pub last_error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "camelCase")]
pub struct VpnConfirmation {
    #[serde(default)]
    pub request_id: u64,
    #[serde(default)]
    pub status: String,
    #[serde(default)]
    pub result: bool,
    #[serde(default)]
    pub error: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct LaunchParams {
    #[serde(default)]
    pub preferences: Option<Preferences>,
    #[serde(default)]
    pub initial_domains: Vec<DomainProjection>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "camelCase")]
pub struct QrPayload {
    pub source: String,
    pub png_base64: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "camelCase")]
pub struct ImportedFile {
    pub name: String,
    pub content: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VpnAction {
    Start,
    Stop,
    Restart,
}

impl VpnAction {
    pub fn from_wire(s: &str) -> Option<Self> {
        match s {
            "start" => Some(Self::Start),
            "stop" => Some(Self::Stop),
            "restart" => Some(Self::Restart),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UiOperationEvent {
    pub request_id: u64,
    pub action: String,
}

//! Profile-local network overrides. The subscription file remains the provider's
//! source of truth. Only the profile index contains local settings and scripts.
use super::*;
use serde_json::{json, Value as Json};
use std::collections::VecDeque;

mod mesh;
mod script;
pub use mesh::MeshService;

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default, rename_all = "camelCase", deny_unknown_fields)]
pub struct ProfileOverrides {
    pub network: NetworkOverrides,
    pub dns: DnsOverrides,
    pub scripts: Vec<ConfigScript>,
    pub mesh: Vec<MeshService>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default, rename_all = "camelCase", deny_unknown_fields)]
pub struct NetworkOverrides {
    pub enabled: bool,
    pub ipv6: bool,
    pub addresses: String,
    pub routes: String,
    pub tcp_concurrent: bool,
    pub unified_delay: bool,
    pub hosts: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default, rename_all = "camelCase", deny_unknown_fields)]
pub struct DnsOverrides {
    pub enabled: bool,
    pub ipv6: bool,
    pub prefer_h3: bool,
    pub respect_rules: bool,
    pub mode: String,
    pub fake_ip_range: String,
    pub fake_ip_filter: String,
    pub bootstrap: String,
    pub proxy_servers: String,
    pub direct_servers: String,
    pub fallback_domains: String,
    pub fallback_cidrs: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default, rename_all = "camelCase", deny_unknown_fields)]
pub struct ConfigScript {
    pub name: String,
    pub enabled: bool,
    pub source: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct OverrideDraft {
    /// Display only. The active id and configuration revision bind the transaction.
    #[serde(default)]
    pub profile_name: String,
    pub options: ProfileOverrides,
    pub resolver: ResolverDraft,
    /// The same ordered rule collection used by the Rules workspace.
    pub rules: String,
}

/// The Network page and the override editor share one DNS overlay. Do not
/// serialize this draft into the profile or shadow the older settings API.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ResolverDraft {
    pub enabled: bool,
    pub upstreams: String,
    pub fallbacks: String,
    pub policy: String,
}

impl ResolverDraft {
    fn from_options(options: &VpnOptions, enabled: bool) -> Self {
        Self {
            enabled,
            upstreams: options.dns_servers.join("\n"),
            fallbacks: options.dns_fallbacks.join("\n"),
            policy: options
                .dns_nameserver_policy
                .iter()
                .map(|(key, list)| format!("{key}={}", list.join(",")))
                .collect::<Vec<_>>()
                .join("\n"),
        }
    }

    fn patch(&self) -> Result<Value, PawsError> {
        let upstreams = servers(&self.upstreams, false)?;
        if upstreams.is_empty() {
            return Err(error("Enter at least one upstream DNS server"));
        }
        let fallbacks = servers(&self.fallbacks, false)?;
        let mut policy = BTreeMap::new();
        for (index, line) in self.policy.lines().enumerate() {
            if line.trim().is_empty() {
                continue;
            }
            let (key, values) = line.split_once('=').unwrap_or_default();
            let servers = servers(values, false)?;
            if key.trim().is_empty()
                || servers.is_empty()
                || policy.insert(key.trim(), servers).is_some()
            {
                return Err(error(format!(
                    "Invalid or duplicate DNS policy at line {}",
                    index + 1
                )));
            }
        }
        serde_yaml::to_value(json!({
            "nameserver":upstreams,
            "fallback":(!fallbacks.is_empty()).then_some(fallbacks),
            "nameserver-policy":(!policy.is_empty()).then_some(policy)
        }))
        .map_err(|_| error("Invalid DNS policy"))
    }
}

fn error(message: impl Into<String>) -> PawsError {
    PawsError::Core(message.into())
}

fn lines(text: &str) -> Vec<String> {
    text.split(['\n', ','])
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .collect()
}

fn networks(text: &str, routes: bool) -> Result<Vec<String>, PawsError> {
    let values = lines(text);
    if values.len() > 256 {
        return Err(error("Too many network entries (max 256)"));
    }
    for (i, value) in values.iter().enumerate() {
        let net = value.parse::<IpNet>().map_err(|_| {
            error(format!(
                "Invalid {} CIDR at item {}",
                if routes { "route" } else { "address" },
                i + 1
            ))
        })?;
        if routes && net.addr() != net.network() {
            return Err(error(format!(
                "Route {} must start at its network address",
                i + 1
            )));
        }
    }
    Ok(values)
}

impl NetworkOverrides {
    pub(super) fn apply(&self, options: &mut VpnOptions) -> Result<(), PawsError> {
        if !self.enabled {
            return Ok(());
        }
        let mut addresses = networks(&self.addresses, false)?;
        let mut routes = networks(&self.routes, true)?;
        if !self.ipv6 && addresses.iter().chain(&routes).any(|s| s.contains(':')) {
            return Err(error("Enable IPv6 before adding IPv6 addresses or routes"));
        }
        if addresses.is_empty() {
            addresses.push(MEOW_V4_CLIENT.into());
        }
        if !addresses.iter().any(|s| !s.contains(':')) {
            return Err(error("A VPN IPv4 address is required"));
        }
        if self.ipv6 && !addresses.iter().any(|s| s.contains(':')) {
            addresses.push(MEOW_V6_CLIENT.into());
        }
        if routes.is_empty() {
            routes.push("0.0.0.0/0".into());
            if self.ipv6 {
                routes.push("::/0".into());
            }
        }
        options.ipv6 = self.ipv6;
        options.addresses = addresses;
        options.routes = routes;
        Ok(())
    }

    fn patch(&self, root: &mut Mapping) -> Result<(), PawsError> {
        if !self.enabled {
            return Ok(());
        }
        put_bool(root, "tcp-concurrent", self.tcp_concurrent);
        put_bool(root, "unified-delay", self.unified_delay);
        if !self.hosts.trim().is_empty() {
            let mut hosts = root
                .get("hosts")
                .and_then(Value::as_mapping)
                .cloned()
                .unwrap_or_default();
            let mut seen = HashSet::new();
            for (i, line) in self.hosts.lines().enumerate() {
                let line = line.trim();
                if line.is_empty() {
                    continue;
                }
                let (key, value) = line.split_once('=').unwrap_or_default();
                let key = key.trim().to_ascii_lowercase();
                let value = value.trim();
                if key.is_empty()
                    || key.contains([' ', '\t', '/'])
                    || !seen.insert(key.clone())
                    || value.parse::<IpAddr>().is_err()
                {
                    return Err(error(format!(
                        "Hosts line {} requires a unique domain = IP",
                        i + 1
                    )));
                }
                put_string(&mut hosts, &key, value);
            }
            root.insert(value_key("hosts"), Value::Mapping(hosts));
        }
        Ok(())
    }
}

fn servers(text: &str, bootstrap: bool) -> Result<Vec<String>, PawsError> {
    let list = lines(text);
    for (i, server) in list.iter().enumerate() {
        let ip = server.parse::<IpAddr>().is_ok();
        let endpoint = !bootstrap
            && (server.parse::<std::net::SocketAddr>().is_ok()
                || Url::parse(server).is_ok_and(|url| {
                    matches!(
                        url.scheme(),
                        "https" | "tls" | "quic" | "tcp" | "udp" | "h3"
                    ) && url.host().is_some()
                        && url.username().is_empty()
                        && url.password().is_none()
                }));
        if !ip && !endpoint {
            return Err(error(format!(
                "Invalid {}DNS server at item {}",
                if bootstrap { "bootstrap " } else { "" },
                i + 1
            )));
        }
    }
    Ok(list)
}

fn sequence(map: &mut Mapping, name: &str, values: Vec<String>) {
    if !values.is_empty() {
        map.insert(
            value_key(name),
            Value::Sequence(values.into_iter().map(Value::String).collect()),
        );
    }
}

impl DnsOverrides {
    fn patch(&self, root: &mut Mapping) -> Result<(), PawsError> {
        if !self.enabled {
            return Ok(());
        }
        let dns = root
            .get_mut("dns")
            .and_then(Value::as_mapping_mut)
            .ok_or_else(|| error("Missing DNS settings"))?;
        let mode = match self.mode.as_str() {
            "" | "redir-host" => "redir-host",
            "fake-ip" => "fake-ip",
            _ => return Err(error("Unsupported DNS mode")),
        };
        put_string(dns, "enhanced-mode", mode);
        put_bool(dns, "ipv6", self.ipv6);
        put_bool(dns, "prefer-h3", self.prefer_h3);
        put_bool(dns, "respect-rules", self.respect_rules);
        if mode == "fake-ip" {
            let range = self.fake_ip_range.trim();
            let range = if range.is_empty() {
                "198.18.0.1/16"
            } else {
                range
            };
            if range.parse::<ipnet::Ipv4Net>().is_err() {
                return Err(error("Invalid Fake IP IPv4 range"));
            }
            put_string(dns, "fake-ip-range", range);
            sequence(dns, "fake-ip-filter", lines(&self.fake_ip_filter));
        }
        sequence(dns, "default-nameserver", servers(&self.bootstrap, true)?);
        let proxy = servers(&self.proxy_servers, false)?;
        if self.respect_rules && proxy.is_empty() {
            return Err(error("Set proxy DNS servers before enabling DNS routing"));
        }
        sequence(dns, "proxy-server-nameserver", proxy);
        sequence(
            dns,
            "direct-nameserver",
            servers(&self.direct_servers, false)?,
        );
        let mut filter = Mapping::new();
        sequence(&mut filter, "domain", lines(&self.fallback_domains));
        sequence(&mut filter, "ipcidr", networks(&self.fallback_cidrs, true)?);
        if !filter.is_empty() {
            if dns
                .get("fallback")
                .and_then(Value::as_sequence)
                .is_none_or(Vec::is_empty)
            {
                return Err(error("Configure fallback DNS servers first"));
            }
            dns.insert(value_key("fallback-filter"), Value::Mapping(filter));
        }
        Ok(())
    }
}

impl ProfileOverrides {
    pub(crate) fn validate(&self) -> Result<(), PawsError> {
        if self.scripts.len() > 8
            || serde_json::to_vec(self)
                .map_err(|_| error("Invalid options"))?
                .len()
                > 256 * 1024
        {
            return Err(error("Limit overrides to 8 scripts and 256 KiB"));
        }
        let mut names = HashSet::new();
        for script in &self.scripts {
            if script.source.len() > 64 * 1024
                || script.name.trim().is_empty()
                || script.name.len() > 120
                || !names.insert(script.name.trim())
            {
                return Err(error(
                    "Scripts require unique names and at most 64 KiB each",
                ));
            }
            if script.enabled && script.source.trim().is_empty() {
                return Err(error("An enabled script cannot be empty"));
            }
        }
        let mut options = VpnOptions::default();
        self.network.apply(&mut options)?;
        mesh::validate(&self.mesh)
    }

    pub(super) fn apply(&self, root: &mut Mapping, name: &str) -> Result<(), PawsError> {
        self.network.patch(root)?;
        self.dns.patch(root)?;
        if self.scripts.iter().any(|s| s.enabled) {
            script::apply(&self.scripts, root, name)?;
        }
        mesh::inject(root, &self.mesh)
    }

    /// Match only the loopback outbounds injected for this subscription.
    pub fn is_mesh_outbound(&self, name: &str) -> bool {
        let Some(port) = name
            .strip_prefix(paws_model::MESH_PREFIX)
            .and_then(|s| s.parse::<u16>().ok())
        else {
            return false;
        };
        self.mesh
            .iter()
            .any(|s| s.enabled && s.port_number().ok() == Some(port))
    }

    pub fn mesh_enabled(&self) -> bool {
        self.mesh.iter().any(|s| s.enabled)
    }

    pub(super) fn configure_vpn(&self, options: &mut VpnOptions) -> Result<(), PawsError> {
        self.network.apply(options)?;
        options.bypass_easy_tier = self.mesh_enabled();
        if options.bypass_easy_tier {
            mesh::configure_routes(&self.mesh, options)?;
        }
        Ok(())
    }
}

impl ProfileStore {
    pub fn override_draft(&self, id: &str) -> Result<OverrideDraft, PawsError> {
        let options = self.profile(id)?.overrides.clone();
        let rules = self
            .rules_for_profile(id)
            .into_iter()
            .map(|r| {
                if r.enabled {
                    r.line
                } else {
                    format!("# {}", r.line)
                }
            })
            .collect::<Vec<_>>()
            .join("\n");
        let resolver = ResolverDraft::from_options(
            &self.vpn_options_for_profile(id)?,
            self.profile(id)?.user_overrides.contains_key("dns"),
        );
        Ok(OverrideDraft {
            profile_name: self.profile(id)?.name.clone(),
            options,
            rules,
            resolver,
        })
    }

    fn stage_overrides(&mut self, id: &str, draft: OverrideDraft) -> Result<(), PawsError> {
        draft.options.validate()?;
        if draft.rules.len() > 1024 * 1024 {
            return Err(error("Custom rules exceed 1 MiB"));
        }
        let current = self.override_draft(id)?;
        let profile = self
            .profiles
            .get_mut(id)
            .ok_or_else(|| PawsError::ProfileNotFound(id.into()))?;
        if current.resolver != draft.resolver {
            if draft.resolver.enabled {
                profile
                    .user_overrides
                    .insert("dns".into(), draft.resolver.patch()?);
            } else {
                profile.user_overrides.remove("dns");
            }
        }
        profile.overrides = draft.options;
        if current.rules == draft.rules {
            return Ok(());
        }
        let mut old: HashMap<String, VecDeque<_>> = HashMap::new();
        for rule in self.rules_for_profile(id) {
            old.entry(rule.line.clone())
                .or_default()
                .push_back((rule.id, rule.source));
        }
        self.rules.retain(|_, r| r.profile_id != id);
        let mut order = 0;
        for (index, line) in draft.rules.lines().enumerate() {
            let line = line.trim();
            if line.is_empty() {
                continue;
            }
            let (enabled, line) = match line.strip_prefix('#') {
                Some(disabled) => (false, disabled.trim()),
                None => (true, line),
            };
            let original = old.get_mut(line).and_then(VecDeque::pop_front);
            if original.is_none() {
                validate_rule(line, index)?;
            }
            let (key, source) =
                original.unwrap_or_else(|| (next_id("rule"), "manual:settings".into()));
            self.rules.insert(
                key.clone(),
                RuleDocument {
                    id: key,
                    profile_id: id.into(),
                    line: line.into(),
                    enabled,
                    order,
                    source,
                },
            );
            order += 1;
        }
        Ok(())
    }

    pub fn preview_overrides(&self, id: &str, draft: OverrideDraft) -> Result<Json, PawsError> {
        let mut staged = self.clone();
        staged.stage_overrides(id, draft)?;
        let vpn = staged.vpn_options_for_profile(id)?;
        let mut yaml: Value = serde_yaml::from_str(&staged.raw_yaml(id)?)
            .map_err(|_| error("Invalid profile YAML"))?;
        let root = yaml
            .as_mapping_mut()
            .ok_or_else(|| error("Invalid profile root"))?;
        upgrade_legacy_generated_subscription_rules(root);
        prune_unavailable_default_subscription_rules(root, &staged.root);
        patch_dns(root, &vpn);
        merge_rules(root, staged.enabled_rule_lines(id));
        let p = staged.profile(id)?;
        p.overrides.apply(root, &p.name)?;
        let rules = root.get("rules").and_then(Value::as_sequence);
        Ok(json!({
            "profileName":p.name,
            "mesh":p.overrides.mesh.iter().filter(|s|s.enabled).collect::<Vec<_>>(),
            "dnsCount":root["dns"].get("nameserver").and_then(Value::as_sequence).map_or(0,Vec::len),
            "dnsFallbackCount":root["dns"].get("fallback").and_then(Value::as_sequence).map_or(0,Vec::len),
            "hostCount":root.get("hosts").and_then(Value::as_mapping).map_or(0,Mapping::len),
            "tcpConcurrent":root.get("tcp-concurrent").and_then(Value::as_bool),
            "unifiedDelay":root.get("unified-delay").and_then(Value::as_bool),
            "addresses":vpn.addresses,"routes":vpn.routes,"ipv6":vpn.ipv6,
            "dnsMode":root["dns"].get("enhanced-mode").and_then(Value::as_str).unwrap_or("default"),
            "ruleCount":rules.map_or(0,Vec::len),
            "firstRules":rules.into_iter().flatten().take(5).filter_map(Value::as_str).map(|r|r.chars().take(180).collect::<String>()).collect::<Vec<_>>(),
            "scriptCount":p.overrides.scripts.iter().filter(|s|s.enabled).count()
        }))
    }

    pub fn save_overrides(&mut self, id: &str, draft: OverrideDraft) -> Result<(), PawsError> {
        let mut staged = self.clone();
        staged.stage_overrides(id, draft)?;
        self.commit_staged(staged)
    }
}

fn validate_rule(line: &str, i: usize) -> Result<(), PawsError> {
    let parts: Vec<_> = line.split(',').map(str::trim).collect();
    let invalid = || error(format!("Invalid custom rule at line {}", i + 1));
    let kind = parts[0];
    if line.len() > 4096
        || parts.iter().any(|p| p.is_empty())
        || !kind
            .chars()
            .all(|c| c.is_ascii_uppercase() || c == '-' || c.is_ascii_digit())
    {
        return Err(invalid());
    }
    if kind == "MATCH" {
        return if parts.len() == 2 {
            Ok(())
        } else {
            Err(invalid())
        };
    }
    if parts.len() < 3 {
        return Err(invalid());
    }
    match kind {
        "IP-CIDR" | "SRC-IP-CIDR" if parts[1].parse::<ipnet::Ipv4Net>().is_err() => Err(invalid()),
        "IP-CIDR6" if parts[1].parse::<ipnet::Ipv6Net>().is_err() => Err(invalid()),
        "DOMAIN" | "DOMAIN-SUFFIX" | "DOMAIN-KEYWORD" if parts[1].contains([' ', '/']) => {
            Err(invalid())
        }
        _ => Ok(()),
    }
}

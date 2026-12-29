//! A profile owns only loopback ports and destinations. Never merge an imported
//! document into a subscription, or expose mesh outbounds to JavaScript.
use super::*;
use ipnet::Ipv4Net;

use paws_model::MESH_PREFIX;
const EASYTIER: &str = "com.eazytier.eazytier";

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct MeshService {
    pub name: String,
    pub enabled: bool,
    #[serde(default)]
    pub packet_bridge: bool,
    pub port: String,
    pub cidrs: String,
}

fn invalid() -> PawsError {
    error(
        "Invalid EasyTier snippet. Copy Clash or sing-box rules with a 127.0.0.1 SOCKS5 listener.",
    )
}

impl MeshService {
    pub fn port_number(&self) -> Result<u16, PawsError> {
        self.port
            .trim()
            .parse::<u16>()
            .ok()
            .filter(|n| *n >= 1024)
            .ok_or_else(|| error("Mesh port must be between 1024 and 65535"))
    }

    pub fn networks(&self) -> Result<Vec<Ipv4Net>, PawsError> {
        let mut result = Vec::new();
        for line in lines(&self.cidrs) {
            let net = line
                .parse::<Ipv4Net>()
                .ok()
                .filter(|n| {
                    let a = n.network();
                    n.addr() == a
                        && (a.is_private() && n.broadcast().is_private()
                            || a.octets()[0] == 100
                                && (64..=127).contains(&a.octets()[1])
                                && n.prefix_len() >= 10)
                })
                .ok_or_else(|| {
                    error("Mesh requires private IPv4 network addresses in CIDR notation")
                })?;
            result.push(net);
        }
        if result.is_empty() || result.len() > 64 {
            return Err(error("Mesh requires 1 to 64 subnets per service"));
        }
        Ok(result)
    }

    pub fn from_snippet(text: &str) -> Result<Self, PawsError> {
        if text.is_empty() || text.len() > 32768 {
            return Err(invalid());
        }
        let doc: Json = serde_yaml::from_str(text).map_err(|_| invalid())?;
        let one = |v: &Json| v.as_array().is_some_and(|a| a.len() == 1);
        let mut ranges = Vec::new();
        let (name, port) = if one(&doc["proxies"]) {
            let p = &doc["proxies"][0];
            if p["type"] != "socks5" || p["server"] != "127.0.0.1" {
                return Err(invalid());
            }
            let name = p["name"].as_str().ok_or_else(invalid)?;
            for rule in doc["rules"].as_array().ok_or_else(invalid)? {
                let mut parts = rule.as_str().ok_or_else(invalid)?.split(',').map(str::trim);
                if parts.next() != Some("IP-CIDR") {
                    return Err(invalid());
                }
                ranges.push(parts.next().ok_or_else(invalid)?);
                if parts.next() != Some(name)
                    || parts.next() != Some("no-resolve")
                    || parts.next().is_some()
                {
                    return Err(invalid());
                }
            }
            (name, &p["port"])
        } else if one(&doc["outbounds"]) && one(&doc["route"]["rules"]) {
            let p = &doc["outbounds"][0];
            let r = &doc["route"]["rules"][0];
            if p["type"] != "socks"
                || p["server"] != "127.0.0.1"
                || p["version"] != "5"
                || r["outbound"] != p["tag"]
            {
                return Err(invalid());
            }
            for v in r["ip_cidr"].as_array().ok_or_else(invalid)? {
                ranges.push(v.as_str().ok_or_else(invalid)?);
            }
            (p["tag"].as_str().ok_or_else(invalid)?, &p["server_port"])
        } else {
            return Err(invalid());
        };
        let service = Self {
            name: name.to_owned(),
            enabled: true,
            packet_bridge: true,
            port: port.as_u64().ok_or_else(invalid)?.to_string(),
            cidrs: ranges.join("\n"),
        };
        validate(std::slice::from_ref(&service))?;
        Ok(service)
    }
}

pub(super) fn validate(services: &[MeshService]) -> Result<(), PawsError> {
    if services.len() > 8 {
        return Err(error("Mesh allows up to 8 services"));
    }
    let mut names = HashSet::new();
    let mut ports = HashSet::new();
    let mut nets: Vec<Ipv4Net> = Vec::new();
    for s in services {
        let name = s.name.trim();
        if name.is_empty()
            || name.len() > 120
            || name.chars().any(char::is_control)
            || !names.insert(name)
        {
            return Err(error("Mesh service names must be unique and nonempty"));
        }
        let port = s.port_number()?;
        let networks = s.networks()?;
        if !s.enabled {
            continue;
        }
        if !ports.insert(port) {
            return Err(error("Mesh port already in use"));
        }
        for n in networks {
            if nets.iter().any(|p| p.contains(&n) || n.contains(p)) {
                return Err(error("Mesh subnets overlap"));
            }
            nets.push(n);
        }
    }
    Ok(())
}

pub(super) fn configure_routes(
    services: &[MeshService],
    opts: &mut VpnOptions,
) -> Result<(), PawsError> {
    if opts.trusted_applications.iter().any(|app| app == EASYTIER) {
        return Err(error("Remove EasyTier from applications through VPN"));
    }
    // HarmonyOS PC may prefer the physical interface for private addresses
    // under a default VPN route. Pin the exact destinations, but only inside
    // the subscription's existing coverage. Never persist these derived routes.
    if opts.routes.is_empty() {
        opts.routes.push("0.0.0.0/0".into());
    }
    let routes = opts
        .routes
        .iter()
        .filter_map(|a| a.parse::<Ipv4Net>().ok())
        .collect::<Vec<_>>();
    let addresses = opts
        .addresses
        .iter()
        .filter_map(|a| a.parse::<Ipv4Net>().ok())
        .collect::<Vec<_>>();
    let mut explicit = Vec::new();
    for s in services.iter().filter(|s| s.enabled) {
        for n in s.networks()? {
            if addresses.iter().any(|a| n.contains(a) || a.contains(&n)) {
                return Err(error("Mesh conflicts with the VPN address"));
            }
            if !routes.iter().any(|a| a.contains(&n)) {
                return Err(error("Mesh subnet is outside VPN routes"));
            }
            if !routes.contains(&n) {
                explicit.push(n.to_string());
            }
        }
    }
    if explicit.len() + opts.routes.len() > 256 {
        return Err(error("VPN routes including mesh cannot exceed 256"));
    }
    opts.routes.splice(..0, explicit);
    Ok(())
}

pub(super) fn inject(root: &mut Mapping, services: &[MeshService]) -> Result<(), PawsError> {
    if !services.iter().any(|s| s.enabled) {
        return Ok(());
    }
    validate(services)?;
    let ports = network_ports_from_mapping(root)?;
    let mut rules = Vec::new();
    let mut proxies = Vec::new();
    let mut tags = vec![];
    for s in services.iter().filter(|s| s.enabled) {
        let port = s.port_number()?;
        if [ports.mixed_port, ports.controller_port].contains(&port) {
            return Err(error("Mesh port already in use"));
        }
        let tag = format!("{MESH_PREFIX}{port}");
        if ["proxies", "proxy-groups"]
            .into_iter()
            .flat_map(|k| {
                root.get(k)
                    .and_then(Value::as_sequence)
                    .into_iter()
                    .flatten()
            })
            .any(|p| {
                p.get("name").and_then(Value::as_str) == Some(&tag)
                    || p.get("proxies")
                        .and_then(Value::as_sequence)
                        .is_some_and(|ps| ps.iter().any(|v| v.as_str() == Some(&tag)))
            })
        {
            return Err(error("Mesh proxy name conflicts with subscription"));
        }
        for n in s.networks()? {
            // The VPN bridge handles mesh UDP before the engine. Never let
            // a mixed-port request or a legacy TCP-only service fall through.
            rules.push(format!(
                "AND,((NETWORK,UDP),(IP-CIDR,{n},no-resolve)),REJECT"
            ));
            rules.push(format!("IP-CIDR,{n},{tag},no-resolve"));
        }
        proxies.push(
            serde_yaml::to_value(
                json!({"name":tag,"type":"socks5","server":"127.0.0.1","port":port,"udp":false}),
            )
            .map_err(|_| invalid())?,
        );
        tags.push(tag);
    }
    let filter = format!("^({})$", tags.join("|"));
    for group in root
        .get_mut("proxy-groups")
        .and_then(Value::as_sequence_mut)
        .into_iter()
        .flatten()
    {
        if ["include-all", "include-all-proxies"]
            .iter()
            .any(|k| group.get(*k).and_then(Value::as_bool) == Some(true))
        {
            let prev = group
                .get("exclude-filter")
                .and_then(Value::as_str)
                .unwrap_or("");
            let next = if prev.is_empty() {
                filter.clone()
            } else {
                format!("{prev}|{filter}")
            };
            group["exclude-filter"] = Value::String(next);
        }
    }
    let entry = root
        .entry(value_key("proxies"))
        .or_insert_with(|| Value::Sequence(Vec::new()));
    if entry.is_null() {
        *entry = Value::Sequence(Vec::new());
    }
    entry
        .as_sequence_mut()
        .ok_or_else(|| error("Invalid proxies list"))?
        .extend(proxies);
    merge_rules(root, rules);
    Ok(())
}

//! An authorized network is an IP interface. It is never a proxy selector.
use super::*;
const EASYTIER: &str = "com.eazytier.eazytier";

fn destinations(s: &MeshService) -> Result<Vec<IpNet>, PawsError> {
    let mut out = Vec::new();
    for cidr in s.cidrs.iter().cloned().chain(lines(&s.exit_routes)) {
        let n: IpNet = cidr.parse().map_err(|_| error("Invalid mesh CIDR"))?;
        if n.addr() != n.network() || n.addr().is_loopback() || n.addr().is_multicast() {
            return Err(error("Invalid mesh network address"));
        }
        if !out.contains(&n) {
            out.push(n)
        }
    }
    if out.is_empty() || out.len() > 128 {
        return Err(error("Mesh requires 1 to 128 networks"));
    }
    Ok(out)
}

pub(super) fn validate(services: &[MeshService]) -> Result<(), PawsError> {
    if services.len() > 8 {
        return Err(error("Mesh allows up to 8 networks"));
    }
    let mut ids = HashSet::new();
    let mut reserved = HashSet::new();
    let mut broadcasts = false;
    for service in services {
        let id = &service.network_id;
        if id.len() != 32
            || !id.bytes().all(|c| c.is_ascii_hexdigit())
            || !ids.insert(id)
            || service.name.trim().is_empty()
            || service.name.len() > 192
            || service.name.chars().any(char::is_control)
        {
            return Err(error("Invalid or duplicate EasyTier network"));
        }
        if service.domains.len() > 64
            || service.domains.iter().any(|d| {
                d.len() > 253
                    || !d.contains('.')
                    || d.split('.').any(|s| {
                        s.is_empty()
                            || s.len() > 63
                            || !s.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-')
                    })
            })
        {
            return Err(error("Invalid mesh DNS zone"));
        }
        for n in destinations(service)? {
            if service.enabled && !reserved.insert(n) {
                return Err(error(
                    "Two networks claim the same destination. Disable one of them.",
                ));
            }
        }
        if service.enabled && service.broadcast {
            if broadcasts {
                return Err(error("Select only one network for LAN discovery"));
            }
            broadcasts = true;
        }
    }
    Ok(())
}

pub(super) fn configure_routes(
    services: &[MeshService],
    opts: &mut VpnOptions,
) -> Result<(), PawsError> {
    validate(services)?;
    if opts.trusted_applications.iter().any(|app| app == EASYTIER) {
        return Err(error("Remove EasyTier from applications through VPN"));
    }
    if opts.routes.is_empty() {
        opts.routes.push("0.0.0.0/0".into())
    }
    let routes: Vec<IpNet> = opts.routes.iter().filter_map(|r| r.parse().ok()).collect();
    let mut addresses: Vec<IpNet> = opts
        .addresses
        .iter()
        .filter_map(|r| r.parse().ok())
        .collect();
    let mut extra = Vec::new();
    for service in services.iter().filter(|s| s.enabled) {
        let mut targets = destinations(service)?;
        if service.broadcast {
            targets.extend(
                ["255.255.255.255/32", "224.0.0.251/32", "239.255.255.250/32"]
                    .map(|v| v.parse::<IpNet>().unwrap()),
            );
        }
        for net in targets {
            if net.addr().is_ipv6() && !addresses.iter().any(|a| a.addr().is_ipv6()) {
                let local = "fdff:7061:7773::1/126";
                opts.addresses.push(local.into());
                addresses.push(local.parse().unwrap());
                opts.ipv6 = true;
            }
            if addresses
                .iter()
                .any(|a| a.contains(&net) || net.contains(a))
                && net.prefix_len() > 0
            {
                return Err(error("Mesh conflicts with the VPN address"));
            }
            if !routes.iter().any(|a| a.contains(&net))
                && (net.addr().is_ipv4() || routes.iter().any(|r| r.addr().is_ipv6()))
            {
                return Err(error("Mesh subnet is outside VPN routes"));
            }
            if !routes.contains(&net) && !extra.contains(&net.to_string()) {
                extra.push(net.to_string());
            }
        }
    }
    if extra.len() + opts.routes.len() > 256 {
        return Err(error("VPN routes including mesh cannot exceed 256"));
    }
    opts.routes.splice(0..0, extra);
    Ok(())
}

// Prevent mixed-port traffic from leaking a private destination. Only the
// system VPN owns the authenticated interface, so engines get no mesh proxy.
pub(super) fn inject(root: &mut Mapping, services: &[MeshService]) -> Result<(), PawsError> {
    let mut rules = Vec::new();
    for net in services.iter().filter(|s| s.enabled).flat_map(|s| &s.cidrs) {
        let family = if net.contains(':') {
            "IP-CIDR6"
        } else {
            "IP-CIDR"
        };
        rules.push(format!("{family},{net},REJECT,no-resolve"));
    }
    if !rules.is_empty() {
        merge_rules(root, rules);
    }
    Ok(())
}

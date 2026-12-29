//! Answer only explicitly paired zones, using the latest authenticated snapshot.
use super::*;
use directory::domain;
use hickory_proto::{
    op::{Message, MessageType, OpCode, ResponseCode},
    rr::{
        rdata::{A, AAAA},
        RData, Record, RecordType,
    },
};

fn in_zone(name: &str, zone: &str) -> bool {
    name == zone || name.strip_suffix(zone).is_some_and(|s| s.ends_with('.'))
}
fn value(kind: &str, text: &str) -> Option<RData> {
    // Parse zone-file RDATA with the same DNS library that serializes it.
    RData::try_from_str(kind.parse().ok()?, text).ok()
}
fn search(route: &Route, name: &str, kind: RecordType, mut add: impl FnMut(RData, u32)) -> bool {
    let mut exists = false;
    let info = &route.info;
    let dns = &info["dns"];
    let suffix = domain(dns["domain"].as_str().unwrap_or("et.net"));
    for zone in ["et.net", &suffix] {
        let Some(host) = name.strip_suffix(zone).and_then(|h| h.strip_suffix('.')) else {
            continue;
        };
        let peers = info["peers"].as_array().into_iter().flatten();
        let nodes =
            std::iter::once((&info["host"], info)).chain(peers.map(|peer| (&peer["name"], peer)));
        for (label, node) in nodes {
            if !label.as_str().is_some_and(|s| s.eq_ignore_ascii_case(host)) {
                continue;
            }
            for k in ["v4", "v6"] {
                let Some(addr) =
                    ip(&node[k]).filter(|a| route.routes.iter().any(|n| n.contains(a)))
                else {
                    continue;
                };
                exists = true;
                let data = match addr {
                    IpAddr::V4(a) => RData::A(A(a)),
                    IpAddr::V6(a) => RData::AAAA(AAAA(a)),
                };
                if kind == RecordType::ANY || kind == data.record_type() {
                    add(data, 5)
                }
            }
        }
        if exists {
            break;
        }
    }
    for zone in dns["zones"].as_array().into_iter().flatten() {
        let origin = domain(zone["origin"].as_str().unwrap_or_default());
        if !in_zone(name, &origin) {
            continue;
        }
        for row in zone["records"].as_array().into_iter().flatten() {
            let raw = domain(row["name"].as_str().unwrap_or_default());
            let fqdn = if raw == "@" || raw.is_empty() {
                origin.clone()
            } else if in_zone(&raw, &origin) {
                raw
            } else {
                format!("{raw}.{origin}")
            };
            if fqdn != name && !(fqdn.starts_with("*.") && name.ends_with(&fqdn[1..])) {
                continue;
            }
            exists = true;
            let Some(record) = value(
                row["rr_type"].as_str().unwrap_or_default(),
                row["value"].as_str().unwrap_or_default(),
            ) else {
                continue;
            };
            if kind == RecordType::ANY
                || kind == record.record_type()
                || record.record_type() == RecordType::CNAME
            {
                add(
                    record,
                    row["ttl"]
                        .as_u64()
                        .or_else(|| zone["ttl"].as_u64())
                        .unwrap_or(30)
                        .min(300) as u32,
                )
            }
        }
    }
    exists
}

pub(super) fn answer(p: Packet, request: &[u8], routes: &[Route]) -> Option<Vec<u8>> {
    let t = p.transport;
    if p.protocol != 17
        || p.offset != 0
        || p.more
        || t + 8 > request.len()
        || request[t + 2..t + 4] != [0, 53]
    {
        return None;
    }
    let query = Message::from_vec(&request[t + 8..]).ok()?;
    if query.metadata.message_type != MessageType::Query
        || query.metadata.op_code != OpCode::Query
        || query.queries.len() != 1
    {
        return None;
    }
    let q = &query.queries[0];
    let name = domain(&q.name.to_ascii());
    let mut msg = Message::response(query.metadata.id, OpCode::Query);
    msg.metadata.recursion_desired = query.metadata.recursion_desired;
    msg.metadata.recursion_available = true;
    msg.add_query(q.clone());
    let mut active = false;
    let mut known = false;
    let mut claimed = false;
    for r in routes {
        if !r.policy.domains.iter().any(|zone| in_zone(&name, zone)) {
            continue;
        }
        claimed = true;
        if r.tx.is_none() {
            continue;
        }
        active = true;
        let mut records = Vec::new();
        let found = search(r, &name, q.query_type, |data, ttl| {
            if records.len() < 16 {
                records.push(Record::from_rdata(q.name.clone(), ttl, data));
            }
        });
        if found && known {
            msg.answers.clear();
            msg.metadata.response_code = ResponseCode::ServFail;
            break;
        }
        known |= found;
        for record in records {
            msg.add_answer(record);
        }
    }
    if !claimed {
        return None;
    }
    if !known {
        msg.metadata.response_code = if active {
            ResponseCode::NXDomain
        } else {
            ResponseCode::ServFail
        };
    }
    let mut body = msg.to_vec().ok()?;
    if body.len() > 1232 {
        msg.answers.clear();
        msg.metadata.truncation = true;
        body = msg.to_vec().ok()?;
    }
    packet::udp_answer(p, request, &body)
}

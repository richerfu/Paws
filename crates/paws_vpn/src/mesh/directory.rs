use super::*;
use serde_json::json;

fn grant_path(root: &Path, id: &str) -> io::Result<PathBuf> {
    if id.len() != 32 || !id.bytes().all(|c| c.is_ascii_hexdigit()) {
        return Err(bad());
    }
    Ok(root
        .parent()
        .ok_or_else(bad)?
        .join(format!("paws-link-{id}")))
}

pub async fn forget_mesh_network(root: &Path, id: &str) -> io::Result<()> {
    let path = grant_path(root, id)?;
    tokio::task::spawn_blocking(move || std::fs::remove_file(path)).await?
}

pub(super) fn grant(root: &Path, id: &str) -> io::Result<(u16, [u8; 32])> {
    let text = std::fs::read_to_string(grant_path(root, id)?)?;
    let (port, token) = text.split_once('.').ok_or_else(bad)?;
    if token.len() != 64 || !token.is_ascii() {
        return Err(bad());
    }
    let mut key = [0; 32];
    for (idx, v) in key.iter_mut().enumerate() {
        *v = u8::from_str_radix(&token[2 * idx..2 * idx + 2], 16).map_err(|_| bad())?;
    }
    Ok((
        port.parse().ok().filter(|p| *p >= 1024).ok_or_else(bad)?,
        key,
    ))
}
pub(super) fn bad() -> io::Error {
    io::ErrorKind::InvalidData.into()
}

pub(super) async fn connect(root: &Path, id: &str, data: bool) -> io::Result<Link> {
    let root = root.to_owned();
    let id = id.to_owned();
    let (port, key) = tokio::task::spawn_blocking(move || grant(&root, &id)).await??;
    let socket = tokio::net::TcpStream::connect((Ipv4Addr::LOCALHOST, port)).await?;
    Ok(Link::open(socket, &key, Some(data)).await?.0)
}
pub(super) fn valid_net(n: &IpNet) -> bool {
    match n {
        IpNet::V4(net) => {
            let ip = net.network();
            ip.is_private() && net.broadcast().is_private()
                || ip.octets()[0] == 100
                    && (64..128).contains(&ip.octets()[1])
                    && net.prefix_len() >= 10
        }
        IpNet::V6(net) => net.prefix_len() >= 7 && (net.network().segments()[0] & 0xfe00) == 0xfc00,
    }
}
pub(super) fn ip(s: &Value) -> Option<IpAddr> {
    s.as_str()?.split('/').next()?.parse().ok()
}
pub(super) fn networks(snapshot: &Value) -> Vec<IpNet> {
    let mut nets = Vec::new();
    for v in [&snapshot["v4"], &snapshot["v6"]]
        .into_iter()
        .chain(snapshot["nets"].as_array().into_iter().flatten())
    {
        if let Some(n) = v
            .as_str()
            .and_then(|n| n.parse::<IpNet>().ok())
            .map(|n| n.trunc())
            .filter(valid_net)
        {
            if !nets.contains(&n) {
                nets.push(n)
            }
        }
    }
    nets
}
pub(super) fn domain(s: &str) -> String {
    s.trim().trim_end_matches('.').to_ascii_lowercase()
}
pub(super) fn domains(snapshot: &Value) -> Vec<String> {
    let mut names = vec!["et.net".to_string()];
    let dns = &snapshot["dns"];
    for v in std::iter::once(&dns["domain"]).chain(
        dns["zones"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|zone| &zone["origin"]),
    ) {
        if let Some(name) = v
            .as_str()
            .map(domain)
            .filter(|s| s.contains('.') && !names.contains(s))
        {
            names.push(name)
        }
    }
    names
}

async fn inspect(root: &Path, id: &str) -> io::Result<Value> {
    let mut link = connect(root, id, false).await?;
    let mut buf = vec![0; 65535];
    let n = link.recv(&mut buf).await?;
    let v: Value = serde_json::from_slice(&buf[..n])?;
    if v["id"] != id {
        return Err(bad());
    }
    let nets = networks(&v);
    let service = MeshService {
        network_id: id.into(),
        name: v["name"].as_str().unwrap_or("EasyTier").to_owned(),
        enabled: true,
        cidrs: nets.iter().map(ToString::to_string).collect(),
        domains: domains(&v),
        ..Default::default()
    };
    Ok(
        json!({"id":id,"online":true,"service":service,"v4":v["v4"],"v6":v["v6"],"peers":v["peers"],"exit":v["exit"],"broadcast":v["broadcast"],"portal":v["portal"],"forwards":v["forwards"]}),
    )
}

pub async fn mesh_networks(root: &Path) -> Value {
    let Some(dir) = root.parent().map(Path::to_path_buf) else {
        return json!([]);
    };
    let mut ids = tokio::task::spawn_blocking(move || {
        std::fs::read_dir(dir)
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|entry| {
                entry
                    .file_name()
                    .to_str()?
                    .strip_prefix("paws-link-")
                    .filter(|s| s.len() == 32 && s.bytes().all(|b| b.is_ascii_hexdigit()))
                    .map(str::to_string)
            })
            .collect::<Vec<_>>()
    })
    .await
    .unwrap_or_default();
    ids.sort();
    let mut rows = Vec::with_capacity(ids.len());
    for chunk in ids.chunks(8) {
        let results = futures::future::join_all(chunk.iter().map(|id| async move {
            match tokio::time::timeout(Duration::from_secs(2), inspect(root, id)).await {
                Ok(Ok(row)) => row,
                _ => json!({"id":id,"online":false}),
            }
        }))
        .await;
        rows.extend(results);
    }
    Value::Array(rows)
}

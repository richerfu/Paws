use super::*;
use hickory_proto::{
    op::{Message, Query, ResponseCode},
    rr::{Name, RecordType},
};
use serde_json::json;

fn fixture() -> (Route, mpsc::Receiver<Vec<u8>>) {
    let mut r = Route::new(MeshService {
        enabled: true,
        network_id: "a".repeat(32),
        name: "Lab".into(),
        cidrs: vec!["10.42.0.0/24".into()],
        domains: vec!["et.net".into(), "home.test".into()],
        ..Default::default()
    });
    let state = json!({"v4":"10.42.0.2/24","v6":"fd42::2/64","host":"phone","peers":[{"name":"office","v4":"10.42.0.3/24","v6":"fd42::3/64"}],"dns":{"zones":[{"origin":"home.test","records":[{"name":"www","rr_type":"A","value":"10.42.0.3"}]}]}});
    let (tx, rx) = mpsc::channel(4);
    r.update(state, tx, &[]);
    (r, rx)
}
fn udp(src: [u8; 4], dst: [u8; 4]) -> Vec<u8> {
    build_udp_packet(
        u32::from_ne_bytes(src),
        42000,
        u32::from_ne_bytes(dst),
        8080,
        b"datagram",
    )
}
#[test]
fn changes_only_selected_routes_and_blocks_ambiguous_or_expired_destinations() {
    let (mut a, _) = fixture();
    let (b, _) = fixture();
    let data = udp([172, 19, 0, 1], [10, 42, 0, 3]);
    let p = packet::parse(&data).unwrap();
    assert_eq!(select(std::slice::from_ref(&a), p), Ok(Some((0, 2))));
    assert!(select(&[b, fixture().0], p).is_err());
    assert_eq!(
        select(
            std::slice::from_ref(&a),
            packet::parse(&udp([172, 19, 0, 1], [1, 1, 1, 1])).unwrap()
        ),
        Ok(None)
    );
    a.update(json!({"v4":"10.50.0.3/24"}), mpsc::channel(1).0, &[]);
    assert_eq!(a.rank(p), Some((1, 0)));
    assert!(a.outgoing(p, &mut data.clone(), 1).is_none());
}
#[test]
fn allow_only_solicited_traffic_and_explicit_inbound() {
    let (mut route, mut messages) = fixture();
    let local = ["172.19.0.1/30".parse().unwrap()];
    let mut data = udp([172, 19, 0, 1], [10, 42, 0, 3]);
    let mut back = build_udp_packet(
        u32::from_ne_bytes([10, 42, 0, 3]),
        8080,
        u32::from_ne_bytes([10, 42, 0, 2]),
        42000,
        b"reply",
    );
    assert!(route.incoming(&mut back, &local).is_none());
    route
        .outgoing(packet::parse(&data).unwrap(), &mut data, 2)
        .unwrap();
    assert_eq!(&messages.try_recv().unwrap()[12..16], &[10, 42, 0, 2]);
    let mut extra = back.clone();
    route.incoming(&mut back, &local).unwrap();
    assert_eq!(&back[16..20], &[172, 19, 0, 1]);
    assert_eq!(ip_checksum(&back[..20]), 0);
    extra[23] ^= 1;
    assert!(route.incoming(&mut extra, &local).is_none());
    route.policy.inbound = true;
    route.incoming(&mut extra, &local).unwrap();
}
#[test]
fn translates_ipv6_checksums_and_leaves_noninitial_fragments_intact() {
    let mut raw = vec![0; 56];
    raw[0] = 0x60;
    raw[5] = 16;
    raw[6] = 17;
    raw[8..24].copy_from_slice(&"fd33::1".parse::<std::net::Ipv6Addr>().unwrap().octets());
    raw[24..40].copy_from_slice(&"fd42::3".parse::<std::net::Ipv6Addr>().unwrap().octets());
    raw[45] = 16;
    raw[46] = 21;
    let original = raw.clone();
    let p = packet::parse(&raw).unwrap();
    p.translate(&mut raw, "fd42::2".parse().unwrap(), false)
        .unwrap();
    assert_ne!(raw[46..48], original[46..48]);
    packet::parse(&raw)
        .unwrap()
        .translate(&mut raw, p.src, false)
        .unwrap();
    assert_eq!(raw, original);
    let mut data = udp([172, 19, 0, 1], [10, 42, 0, 3]);
    data[7] = 1;
    let payload = data[20..].to_vec();
    packet::parse(&data)
        .unwrap()
        .translate(&mut data, "10.42.0.2".parse().unwrap(), false)
        .unwrap();
    assert_eq!(&data[20..], payload);
}
#[test]
fn custom_zones_ipv6_and_offline_names() {
    let (mut route, _) = fixture();
    let lookup = |route: &Route, name: &str, ty| {
        let mut q = Message::query();
        q.add_query(Query::query(Name::from_ascii(name).unwrap(), ty));
        let data = build_udp_packet(
            u32::from_ne_bytes([172, 19, 0, 1]),
            1234,
            u32::from_ne_bytes([172, 19, 0, 2]),
            53,
            &q.to_vec().unwrap(),
        );
        dns::answer(
            packet::parse(&data).unwrap(),
            &data,
            std::slice::from_ref(route),
        )
        .map(|p| Message::from_vec(&p[28..]).unwrap())
    };
    for (host, ty) in [
        ("Office.ET.NET", RecordType::AAAA),
        ("www.home.test", RecordType::A),
    ] {
        assert_eq!(lookup(&route, host, ty).unwrap().answers.len(), 1);
    }
    assert!(lookup(&route, "badet.net", RecordType::A).is_none());
    assert_eq!(
        lookup(&route, "missing.et.net", RecordType::A)
            .unwrap()
            .metadata
            .response_code,
        ResponseCode::NXDomain
    );
    route.tx = None;
    assert_eq!(
        lookup(&route, "office.et.net", RecordType::A)
            .unwrap()
            .metadata
            .response_code,
        ResponseCode::ServFail
    );
}
#[test]
fn explicit_exit_and_discovery_are_opt_in() {
    let (mut r, _) = fixture();
    let p = packet::parse(&udp([172, 19, 0, 1], [224, 0, 0, 251])).unwrap();
    assert_eq!(r.rank(p), None);
    r.policy.broadcast = true;
    r.info["broadcast"] = Value::Bool(true);
    assert_eq!(r.rank(p), Some((3, 32)));
    r.exits.push("0.0.0.0/0".parse().unwrap());
    let mut data = udp([172, 19, 0, 1], [8, 8, 8, 8]);
    let p = packet::parse(&data).unwrap();
    assert_eq!(r.rank(p), Some((0, 0)));
    assert!(r.outgoing(p, &mut data, 0).is_none());
}

#[tokio::test]
async fn forget_only_the_selected_private_grant() {
    let id = "a".repeat(32);
    let dir = std::env::temp_dir().join(format!("paws-mesh-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let root = dir.join("paws");
    let path = dir.join(format!("paws-link-{id}"));
    std::fs::write(&path, format!("41000.{}", "33".repeat(32))).unwrap();
    assert_eq!(directory::grant(&root, &id).unwrap(), (41000, [0x33; 32]));
    assert!(forget_mesh_network(&root, "../invalid").await.is_err());
    forget_mesh_network(&root, &id).await.unwrap();
    assert!(!path.exists());
    std::fs::remove_dir(dir).unwrap();
}

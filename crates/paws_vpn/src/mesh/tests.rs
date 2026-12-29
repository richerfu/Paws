use super::*;
use hickory_proto::{op::Query, rr::Name};

async fn fixture() -> (UnixDatagram, UnixDatagram, MeshBridge, UdpSocket) {
    let (tun, os) = UnixDatagram::pair().unwrap();
    let s = UdpSocket::bind("127.0.0.1:0").await.unwrap();
    let service = MeshRoute {
        port: s.local_addr().unwrap().port(),
        networks: vec!["10.88.0.0/16".parse().unwrap()],
    };
    let bridge = MeshBridge::start(tun.as_raw_fd(), vec![service]).unwrap();
    (os, tun, bridge, s)
}
async fn read(s: &UnixDatagram) -> Vec<u8> {
    let mut buf = vec![0; 2048];
    let n = tokio::time::timeout(Duration::from_secs(2), s.recv(&mut buf))
        .await
        .unwrap()
        .unwrap();
    buf.truncate(n);
    buf
}
async fn request(s: &UdpSocket, op: u8) -> (SocketAddr, Vec<u8>) {
    let mut buf = vec![0; 2048];
    let (n, from) = tokio::time::timeout(Duration::from_secs(2), s.recv_from(&mut buf))
        .await
        .unwrap()
        .unwrap();
    buf.truncate(n);
    assert_eq!(&buf[..3], b"PM1");
    assert_eq!(buf[3], op);
    (from, buf)
}
const SRC: u32 = u32::from_ne_bytes([198, 18, 0, 1]);
const DST: u32 = u32::from_ne_bytes([10, 88, 0, 7]);

#[tokio::test]
async fn unselected_traffic_stays_on_engine_and_duplicate_fd_is_released() {
    let (os, tun, bridge, _) = fixture().await;
    let plain = build_udp_packet(SRC, 5000, u32::from_ne_bytes([1, 1, 1, 1]), 443, b"public");
    os.send(&plain).await.unwrap();
    assert_eq!(read(&bridge.engine).await, plain);
    bridge.engine.send(&plain).await.unwrap();
    assert_eq!(read(&os).await, plain);
    drop(bridge);
    tokio::task::yield_now().await;
    os.send(&plain).await.unwrap();
    assert_eq!(read(&tun).await, plain);
}

#[tokio::test]
async fn udp_keeps_flow_rejects_forged_ids_and_never_falls_back() {
    let (os, _tun, bridge, s) = fixture().await;
    let packet = build_udp_packet(SRC, 5678, DST, 443, b"udp");
    os.send(&packet).await.unwrap();
    let (from, mut frame) = request(&s, b'U').await;
    assert_eq!(&frame[12..16], &DST.to_ne_bytes());
    assert_eq!(&frame[18..], b"udp");
    os.send(&packet).await.unwrap();
    assert_eq!(request(&s, b'U').await, (from, frame.clone()));
    frame[4] ^= 1;
    s.send_to(&frame, from).await.unwrap();
    frame[4] ^= 1;
    frame.push(1);
    s.send_to(&frame, from).await.unwrap();
    assert_eq!(
        read(&os).await,
        build_udp_packet(DST, 443, SRC, 5678, b"udp\x01")
    );
    drop(s);
    os.send(&packet).await.unwrap();
    assert!(
        tokio::time::timeout(Duration::from_millis(60), bridge.engine.recv(&mut [0; 128]))
            .await
            .is_err()
    );
}

fn dns(name: &str, ty: RecordType) -> Vec<u8> {
    let mut m = Message::query();
    m.add_query(Query::query(Name::from_ascii(name).unwrap(), ty));
    m.to_vec().unwrap()
}
#[tokio::test]
async fn magic_dns_is_scoped_to_the_zone_and_explicit_subnets() {
    let (os, _tun, bridge, s) = fixture().await;
    let server = u32::from_ne_bytes([198, 18, 0, 2]);
    let plain = build_udp_packet(
        SRC,
        15000,
        server,
        53,
        &dns("server.et.net.example", RecordType::A),
    );
    os.send(&plain).await.unwrap();
    assert_eq!(read(&bridge.engine).await, plain);
    for (ty, count) in [(RecordType::A, 1), (RecordType::AAAA, 0)] {
        os.send(&build_udp_packet(
            SRC,
            15000,
            server,
            53,
            &dns("Server.ET.NET", ty),
        ))
        .await
        .unwrap();
        let (from, mut frame) = request(&s, b'D').await;
        assert_eq!(&frame[18..], b"server");
        frame.truncate(18);
        frame.extend_from_slice(&[10, 88, 0, 7, 192, 168, 1, 1]);
        s.send_to(&frame, from).await.unwrap();
        let reply = read(&os).await;
        let msg = Message::from_vec(parse_udp_packet(&reply).unwrap().4).unwrap();
        assert_eq!(msg.answers.len(), count);
        assert_eq!(msg.metadata.response_code, ResponseCode::NoError);
    }
}

#[tokio::test]
async fn unknown_and_unreachable_magic_dns_never_use_the_engine_resolver() {
    let (os, _tun, bridge, s) = fixture().await;
    let query = build_udp_packet(
        SRC,
        5003,
        u32::from_ne_bytes([198, 18, 0, 2]),
        53,
        &dns("missing.et.net", RecordType::A),
    );
    os.send(&query).await.unwrap();
    let (from, frame) = request(&s, b'D').await;
    s.send_to(&frame[..18], from).await.unwrap();
    for code in [ResponseCode::NXDomain, ResponseCode::ServFail] {
        if code == ResponseCode::ServFail {
            os.send(&query).await.unwrap();
        }
        let packet = read(&os).await;
        let response = Message::from_vec(parse_udp_packet(&packet).unwrap().4).unwrap();
        assert_eq!(response.metadata.response_code, code);
        assert!(response.answers.is_empty());
        assert!(bridge.engine.try_recv(&mut [0; 128]).is_err());
    }
}

#[tokio::test]
async fn mesh_drops_fragments_and_other_icmp_without_affecting_public_traffic() {
    let (os, _tun, bridge, service) = fixture().await;
    let mut packet = build_udp_packet(SRC, 1234, DST, 9999, b"unexpected");
    packet[6] = 0x20;
    os.send(&packet).await.unwrap();
    packet[6] = 0;
    packet[9] = 1;
    packet[20] = 3;
    os.send(&packet).await.unwrap();
    packet[16..20].copy_from_slice(&[1, 1, 1, 1]);
    os.send(&packet).await.unwrap();
    assert_eq!(read(&bridge.engine).await, packet);
    assert!(service.try_recv(&mut [0; 128]).is_err());
}

#[tokio::test]
async fn ping_needs_a_matching_remote_echo() {
    let (os, _tun, bridge, s) = fixture().await;
    let mut packet = build_udp_packet(SRC, 0, DST, 0, b"ping!");
    packet[9] = 1;
    packet[20..28].copy_from_slice(&[8, 0, 0, 0, 0, 21, 0, 5]);
    let sum = ip_checksum(&packet[20..]);
    packet[22..24].copy_from_slice(&sum.to_be_bytes());
    os.send(&packet).await.unwrap();
    let (from, mut frame) = request(&s, b'I').await;
    assert!(os.try_recv(&mut [0; 64]).is_err());
    frame[18..22].fill(0);
    let sum = ip_checksum(&frame[18..]);
    frame[20..22].copy_from_slice(&sum.to_be_bytes());
    s.send_to(&frame, from).await.unwrap();
    let reply = read(&os).await;
    assert_eq!(&reply[20..], &frame[18..]);
    assert_eq!(&reply[12..16], &DST.to_ne_bytes());
    assert_eq!(ip_checksum(&reply[..20]), 0);
    assert!(bridge.engine.try_recv(&mut [0; 64]).is_err());
}

//! Exercise the real TUN pump with a pair of datagram sockets and a local peer.
//! The fixture requires neither elevated privileges nor a system VPN.
#![cfg(unix)]

#[path = "../src/mesh/link.rs"]
mod link;

use paws_model::{MeshService, VpnOptions};
use paws_vpn::MeshBridge;
use serde_json::json;
use std::{net::Ipv6Addr, os::fd::AsRawFd, time::Duration};
use tokio::{
    net::{TcpListener, UnixDatagram},
    time::timeout,
};

fn datagram(src: &str, dst: &str, source_port: u16, port: u16) -> Vec<u8> {
    let mut data = vec![0u8; 52];
    data[0] = 0x60;
    data[5] = 12;
    data[6] = 17;
    data[7] = 64;
    data[8..24].copy_from_slice(&src.parse::<Ipv6Addr>().unwrap().octets());
    data[24..40].copy_from_slice(&dst.parse::<Ipv6Addr>().unwrap().octets());
    data[40..42].copy_from_slice(&source_port.to_be_bytes());
    data[42..44].copy_from_slice(&port.to_be_bytes());
    data[45] = 12;
    data[48..].copy_from_slice(b"ping");
    let mut sum = 12u32 + 17;
    for pair in data[8..].as_chunks::<2>().0 {
        sum += u16::from_be_bytes(*pair) as u32;
    }
    while sum > 65535 {
        sum = (sum & 65535) + (sum >> 16)
    }
    data[46..48].copy_from_slice(&(!(sum as u16)).to_be_bytes());
    data
}

#[tokio::test]
async fn ipv6_lease_changes_keep_real_udp_checksums_and_filter_unrelated_replies() {
    let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let dir = std::env::temp_dir().join(format!("mesh-bridge-{}-{port}", std::process::id()));
    std::fs::create_dir(&dir).unwrap();
    let id = "b".repeat(32);
    let file = dir.join(format!("paws-link-{id}"));
    std::fs::write(&file, format!("{port}.{}", "55".repeat(32))).unwrap();
    let (tun, device) = UnixDatagram::pair().unwrap();
    let local = "fdff:7061:7773::1";
    let service = MeshService {
        enabled: true,
        network_id: id.clone(),
        cidrs: vec!["fd42::/64".into()],
        ..Default::default()
    };
    let options = VpnOptions {
        addresses: vec![format!("{local}/126")],
        ipv6: true,
        ..Default::default()
    };
    let bridge =
        MeshBridge::start(tun.as_raw_fd(), dir.join("paws"), vec![service], options).unwrap();
    timeout(Duration::from_secs(5), async {
        let (stream, _) = listener.accept().await.unwrap();
        let (mut link, data) = link::Link::open(stream, &[0x55; 32], None).await.unwrap();
        assert!(data);
        let remote = "fd42::3";
        let mut wire = [0; 1024];
        for lease in ["fd42::1", "fd42::2"] {
            let state = json!({"id":id,"v6":format!("{lease}/64")});
            link.send(state.to_string().as_bytes()).await.unwrap();
            // A packet queued before the snapshot can still use the old lease.
            loop {
                device
                    .send(&datagram(local, remote, 12000, 9000))
                    .await
                    .unwrap();
                if let Ok(n) = timeout(Duration::from_millis(50), link.recv(&mut wire)).await {
                    if wire[..n.unwrap()] == datagram(lease, remote, 12000, 9000) {
                        break;
                    }
                }
            }
            link.send(&datagram(remote, lease, 9000, 13000))
                .await
                .unwrap();
            link.send(&datagram(remote, lease, 9000, 12000))
                .await
                .unwrap();
            let n = device.recv(&mut wire).await.unwrap();
            assert_eq!(wire[..n], datagram(remote, local, 9000, 12000));
        }
    })
    .await
    .unwrap();
    drop(bridge);
    std::fs::remove_file(file).unwrap();
    std::fs::remove_dir(dir).unwrap();
}

#[tokio::test]
async fn bridge_survives_transient_relay_send_error_and_forwards_subsequent_packets() {
    let dir = std::env::temp_dir().join(format!("mesh-bridge-err-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir(&dir).unwrap();
    let (tun, device) = UnixDatagram::pair().unwrap();
    let service = MeshService {
        enabled: true,
        network_id: "d".repeat(32),
        cidrs: vec!["10.42.0.0/24".into()],
        ..Default::default()
    };
    let options = VpnOptions {
        addresses: vec!["172.19.0.1/30".into()],
        ..Default::default()
    };
    let bridge =
        MeshBridge::start(tun.as_raw_fd(), dir.join("paws"), vec![service], options).unwrap();
    let engine_fd = unsafe { libc::dup(bridge.engine_fd()) };
    assert!(engine_fd >= 0);
    let engine_std = unsafe {
        use std::os::fd::FromRawFd;
        std::os::unix::net::UnixDatagram::from_raw_fd(engine_fd)
    };
    engine_std.set_nonblocking(true).unwrap();
    let engine = UnixDatagram::from_std(engine_std).unwrap();

    // Send a datagram larger than typical UnixDatagram SO_SNDBUF on macOS/Linux
    // to trigger EMSGSIZE on relay.send(), then verify a normal packet still flows.
    let oversized = vec![0x45u8; 65500];
    let _ = device.send(&oversized).await;
    let normal = b"non-mesh-normal-packet";
    timeout(Duration::from_secs(2), async {
        device.send(normal).await.unwrap();
        let mut buf = [0u8; 1024];
        loop {
            let n = engine.recv(&mut buf).await.unwrap();
            if &buf[..n] == normal {
                break;
            }
        }
    })
    .await
    .unwrap();
    drop(bridge);
    std::fs::remove_dir_all(dir).unwrap();
}

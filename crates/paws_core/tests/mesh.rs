use paws_engine_go::config::{
    harden_runtime_dns_yaml, render_mihomo_runtime_yaml, render_sing_box_runtime_json,
};
use paws_model::RuntimeMode;
use paws_profile::{MeshService, ProfileStore};

const CLASH: &str = r#"# Clash / Mihomo / FlClash / Stash — EasyTier VPN Coexistence (No-TUN + SOCKS5)
proxies:
  - name: "EasyTier-Lab"
    type: socks5
    server: 127.0.0.1
    port: 10852
    udp: false
rules:
  - IP-CIDR,10.42.0.0/24,EasyTier-Lab,no-resolve
  - IP-CIDR,192.168.50.0/24,EasyTier-Lab,no-resolve
"#;
const BASE: &str = r#"proxies:
  - name: Orig
    type: socks5
    server: 192.0.2.10
    port: 1080
proxy-groups:
  - name: Auto
    type: select
    include-all: true
    exclude-filter: "LabOld"
rules:
  - IP-CIDR,10.0.0.0/8,DIRECT,no-resolve
  - MATCH,Orig
dns:
  nameserver: [1.1.1.1]
  fallback: []
  nameserver-policy: {}
"#;

#[test]
fn old_services_remain_tcp_only_until_explicitly_enabled() {
    let imported = MeshService::from_snippet(CLASH).unwrap();
    assert!(imported.packet_bridge);
    let mut saved = serde_json::to_value(&imported).unwrap();
    assert_eq!(
        saved.as_object_mut().unwrap().remove("packetBridge"),
        Some(true.into())
    );
    let mut old: MeshService = serde_json::from_value(saved).unwrap();
    assert!(!old.packet_bridge);
    old.packet_bridge = true;
    assert_eq!(old, imported);
}

#[test]
fn only_accept_local_socks_and_explicit_non_overlapping_destinations() {
    let a = MeshService::from_snippet(CLASH).unwrap();
    assert_eq!(a,MeshService::from_snippet(r#"{"outbounds":[{"type":"socks","tag":"EasyTier-Lab","server":"127.0.0.1","server_port":10852,"version":"5","network":"tcp"}],"route":{"rules":[{"ip_cidr":["10.42.0.0/24","192.168.50.0/24"],"outbound":"EasyTier-Lab"}]}}"#).unwrap());
    for (old, new) in [
        ("127.0.0.1", "0.0.0.0"),
        ("10852", "0"),
        ("10.42.0.0/24", "0.0.0.0/0"),
        ("10.42.0.0/24", "1.1.1.1/32"),
        ("10.42.0.0/24", "192.168.0.0/16"),
        ("Lab,no-resolve", "Other,no-resolve"),
    ] {
        assert!(MeshService::from_snippet(&CLASH.replace(old, new)).is_err());
    }
}

#[tokio::test]
async fn mesh_is_profile_local_and_routed_before_lan_on_all_three_engines() {
    let dir = tempfile::tempdir().unwrap();
    let mut store = ProfileStore::open(dir.path().to_owned()).unwrap();
    let id = store
        .import_profile_content("Office", "test", BASE, None)
        .unwrap();
    let other = store
        .import_profile_content("Home", "test", BASE, None)
        .unwrap();
    store.set_active(&id).unwrap();
    let original = store.raw_yaml(&id).unwrap();
    let mut d = store.override_draft(&id).unwrap();
    d.options
        .mesh
        .push(MeshService::from_snippet(CLASH).unwrap());
    d.options.scripts.push(paws_profile::ConfigScript {
        name: "test".into(),
        enabled: true,
        source: "function main(c) {c.rules.unshift('DOMAIN,test.example,DIRECT');return c;}".into(),
    });
    let mut conflict = d.clone();
    conflict.options.network.enabled = true;
    conflict.options.network.routes = "172.22.0.0/16".into();
    assert!(store.preview_overrides(&id, conflict).is_err());
    let mut duplicate = d.clone();
    duplicate.options.mesh.push(d.options.mesh[0].clone());
    assert!(store.preview_overrides(&id, duplicate).is_err());
    let preview = store.preview_overrides(&id, d.clone()).unwrap();
    assert_eq!(preview["mesh"][0]["port"], "10852");
    assert_eq!(preview["mesh"][0]["packetBridge"], true);
    store.save_overrides(&id, d.clone()).unwrap();
    drop(store);
    let mut store = ProfileStore::open(dir.path().to_owned()).unwrap();
    assert_eq!(store.raw_yaml(&id).unwrap(), original);
    assert!(
        !store
            .vpn_options_for_profile(&other)
            .unwrap()
            .bypass_easy_tier
    );
    let opts = store.vpn_options_for_profile(&id).unwrap();
    assert!(opts.bypass_easy_tier);
    assert_eq!(
        opts.routes,
        ["10.42.0.0/24", "192.168.50.0/24", "0.0.0.0/0"]
    );
    let mut exact = d.clone();
    exact.options.network.enabled = true;
    exact.options.network.routes = "10.42.0.0/24\n192.168.50.0/24".into();
    store.save_overrides(&id, exact).unwrap();
    assert_eq!(store.vpn_options_for_profile(&id).unwrap().routes.len(), 2);
    store.save_overrides(&id, d.clone()).unwrap();
    assert!(store
        .render_runtime_yaml(&id, RuntimeMode::Global, &opts)
        .is_err());
    let source = store
        .render_runtime_yaml(&id, RuntimeMode::Rule, &opts)
        .unwrap();
    let services = paws_engine::EngineNetworkServices::default();
    let m: serde_yaml::Value =
        serde_yaml::from_str(&render_mihomo_runtime_yaml(&source, &services).unwrap()).unwrap();
    let tag = "PAWS-MESH-10852";
    assert_eq!(
        m["rules"][1],
        "IP-CIDR,10.42.0.0/24,PAWS-MESH-10852,no-resolve"
    );
    assert_eq!(m["rules"][4], "DOMAIN,test.example,DIRECT");
    assert_eq!(m["rules"][6], "MATCH,Orig");
    assert!(m["proxy-groups"][0]["exclude-filter"]
        .as_str()
        .unwrap()
        .contains(tag));
    assert_eq!(m["proxies"][1]["udp"], false);
    let s = render_sing_box_runtime_json(
        &source,
        RuntimeMode::Rule,
        &Default::default(),
        &opts,
        &services,
    )
    .unwrap();
    let j: serde_json::Value = serde_json::from_str(&s.config_json).unwrap();
    assert_eq!(s.skipped_rule_count, 0);
    let global = j["outbounds"]
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["tag"] == "GLOBAL")
        .unwrap();
    assert_eq!(global["exclude_filter"], "^(PAWS-MESH-10852)$");
    assert!(d.options.is_mesh_outbound(tag));
    assert!(!d.options.is_mesh_outbound("PAWS-MESH-12345"));
    assert!(j["outbounds"]
        .as_array()
        .unwrap()
        .iter()
        .any(|p| p["tag"] == tag
            && p["server"] == "127.0.0.1"
            && p["server_port"] == 10852
            && p["network"] == "tcp"));
    for cidr in ["10.42.0.0/24", "192.168.50.0/24"] {
        assert!(j["route"]["rules"]
            .as_array()
            .unwrap()
            .iter()
            .any(|r| r["outbound"] == tag && r["ip_cidr"].to_string().contains(cidr)));
    }
    let normalized =
        harden_runtime_dns_yaml(&source, Some(RuntimeMode::Rule), &Default::default(), true)
            .unwrap();
    let raw = meow_config::parse_raw_yaml(&normalized).unwrap();
    let built = meow_config::build_config(raw, None).await.unwrap();
    assert!(built.proxies.contains_key(tag));
    assert_eq!(built.rules.len(), 7);
    d.options.mesh[0].enabled = false;
    store.save_overrides(&id, d).unwrap();
    let disabled = store.vpn_options_for_profile(&id).unwrap();
    assert!(!disabled.bypass_easy_tier);
    assert_eq!(disabled.routes, ["0.0.0.0/0"]);
    assert!(!store
        .render_runtime_yaml(&id, RuntimeMode::Global, &opts)
        .unwrap()
        .contains(tag));
}

#[tokio::test]
async fn tcp_uses_loopback_socks_and_disconnect_does_not_fall_through() {
    use meow_common::{Metadata, Network, RuleMatchHelper};
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let dir = tempfile::tempdir().unwrap();
    let mut store = ProfileStore::open(dir.path().to_owned()).unwrap();
    let id = store
        .import_profile_content("Lab", "test", BASE, None)
        .unwrap();
    let mut draft = store.override_draft(&id).unwrap();
    draft
        .options
        .mesh
        .push(MeshService::from_snippet(&CLASH.replace("10852", &port.to_string())).unwrap());
    store.save_overrides(&id, draft).unwrap();
    let vpn = store.vpn_options_for_profile(&id).unwrap();
    let source = store
        .render_runtime_yaml(&id, RuntimeMode::Rule, &vpn)
        .unwrap();
    let raw = meow_config::parse_raw_yaml(&source).unwrap();
    let config = meow_config::build_config(raw, None).await.unwrap();
    let mut dst = Metadata {
        dst_ip: Some("10.42.0.9".parse().unwrap()),
        dst_port: 8080,
        ..Default::default()
    };
    let target = |d: &Metadata| {
        config
            .rules
            .iter()
            .find(|r| r.match_metadata(d, &RuleMatchHelper))
            .unwrap()
            .adapter()
    };
    let tag = format!("PAWS-MESH-{port}");
    assert_eq!(target(&dst), tag);
    dst.network = Network::Udp;
    assert_eq!(target(&dst), "REJECT");
    dst.network = Network::Tcp;
    let outside = Metadata {
        dst_ip: Some("192.0.2.1".parse().unwrap()),
        ..Default::default()
    };
    assert_eq!(target(&outside), "Orig");
    let server = tokio::spawn(async move {
        let (mut tcp, _) = listener.accept().await.unwrap();
        let mut greeting = [0; 2];
        tcp.read_exact(&mut greeting).await.unwrap();
        assert_eq!(greeting[0], 5);
        let mut methods = vec![0; greeting[1] as usize];
        tcp.read_exact(&mut methods).await.unwrap();
        assert!(methods.contains(&0));
        tcp.write_all(&[5, 0]).await.unwrap();
        let mut request = [0; 10];
        tcp.read_exact(&mut request).await.unwrap();
        assert_eq!(request, [5, 1, 0, 1, 10, 42, 0, 9, 31, 144]);
        tcp.write_all(&[5, 0, 0, 1, 127, 0, 0, 1, 0, 0])
            .await
            .unwrap();
        let mut payload = [0; 4];
        tcp.read_exact(&mut payload).await.unwrap();
        assert_eq!(&payload, b"ping");
        tcp.write_all(b"pong").await.unwrap();
    });
    tokio::time::timeout(std::time::Duration::from_secs(5), async {
        let mut conn = config.proxies[target(&dst)].dial_tcp(&dst).await.unwrap();
        conn.write_all(b"ping").await.unwrap();
        let mut reply = [0; 4];
        conn.read_exact(&mut reply).await.unwrap();
        assert_eq!(&reply, b"pong");
        server.await.unwrap();
        assert_eq!(target(&dst), tag);
        assert!(config.proxies[target(&dst)].dial_tcp(&dst).await.is_err());
    })
    .await
    .unwrap();
}

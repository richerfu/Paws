use paws_engine_go::config::{render_mihomo_runtime_yaml, render_sing_box_runtime_json};
use paws_model::RuntimeMode;
use paws_profile::{MeshService, ProfileStore};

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

fn service() -> MeshService {
    MeshService {
        network_id: "a".repeat(32),
        name: "Lab".into(),
        enabled: true,
        cidrs: vec!["10.42.0.0/24".into(), "192.168.50.0/24".into()],
        domains: vec!["et.net".into()],
        ..Default::default()
    }
}

#[test]
fn profiles_cannot_carry_local_credentials() {
    let mut v = serde_json::to_value(service()).unwrap();
    v["secret"] = serde_json::json!("forbidden");
    assert!(serde_json::from_value::<MeshService>(v).is_err());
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
    d.options.mesh.push(service());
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
    assert_eq!(preview["mesh"][0]["name"], "Lab");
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
    assert_eq!(m["rules"][0], "IP-CIDR,10.42.0.0/24,REJECT,no-resolve");
    assert_eq!(m["rules"][2], "DOMAIN,test.example,DIRECT");
    assert_eq!(m["proxies"].as_sequence().unwrap().len(), 1);
    let s = render_sing_box_runtime_json(
        &source,
        RuntimeMode::Rule,
        &Default::default(),
        &opts,
        &services,
    )
    .unwrap();
    assert_eq!(s.skipped_rule_count, 0);
    assert!(!s.config_json.contains("PAWS-MESH-"));
    let mut v6 = d.clone();
    v6.options.mesh[0].cidrs.push("fd42::/64".into());
    store.save_overrides(&id, v6).unwrap();
    let opt = store.vpn_options_for_profile(&id).unwrap();
    assert!(opt.ipv6 && opt.routes.iter().any(|s| s == "fd42::/64"));
}

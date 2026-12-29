use super::*;
use base64::Engine;

struct RunningTestEngine(VpnEngine);
#[async_trait::async_trait]
impl paws_engine::EngineSession for RunningTestEngine {
    fn engine(&self) -> VpnEngine {
        self.0
    }
    fn capabilities(&self) -> paws_engine::EngineCapabilities {
        paws_engine::EngineCapabilities {
            engine: self.0,
            operations: vec![paws_engine::EngineCapability::Traffic],
        }
    }
    async fn start(&self, _: paws_engine::EngineStart) -> Result<u64, paws_engine::EngineError> {
        Ok(1)
    }
    async fn stop(&self) -> Result<(), paws_engine::EngineError> {
        Ok(())
    }
    fn is_running(&self) -> bool {
        true
    }
    fn traffic(&self) -> Result<paws_engine::EngineTraffic, paws_engine::EngineError> {
        Ok(Default::default())
    }
    fn version(&self) -> Result<String, paws_engine::EngineError> {
        Ok("test".into())
    }
}

static TEST_LOG_LOCK: Lazy<Mutex<()>> = Lazy::new(|| Mutex::new(()));
const PLATFORM_RECOVERY_OWNER_CHILD_MARKER: &str = "PAWS_PLATFORM_RECOVERY_OWNER_CHILD_MARKER";

/// Match the application bootstrap's installed public assets. Runtime loader
/// tests must not depend on downloading the default databases from the web.
pub(super) fn install_bundled_test_geodata(root: &Path) {
    let source = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../entry/src/main/resources/rawfile/geodata");
    for name in ["Country.mmdb", "GeoLite2-ASN.mmdb", "geosite.dat"] {
        let destination = root.join(paws_profile::RUNTIME_GEODATA_DIR).join(name);
        if destination.exists() {
            continue;
        }
        // The public assets are immutable; runtime updates atomically replace
        // their destination. Sharing these inodes keeps isolated tests small.
        if fs::hard_link(source.join(name), &destination).is_err() {
            fs::copy(source.join(name), &destination).unwrap();
        }
    }
}

/// These routing/protocol fixtures do not exercise GeoSite. Declare that
/// explicitly instead of relying on non-strict runtime loading to skip the
/// application's default policy when no database was installed by the test.
pub(super) fn without_test_geodata(core: &CoreHandle, profile: &str) {
    let mut state = core.lock_state().unwrap();
    let source = state.profiles.raw_yaml(profile).unwrap();
    state
        .profiles
        .update_profile_content(profile, &without_geodata_policy(&source))
        .unwrap();
}

fn without_geodata_policy(source: &str) -> String {
    let mut yaml: serde_yaml::Value = serde_yaml::from_str(source).unwrap();
    let root = yaml.as_mapping_mut().unwrap();
    let key = serde_yaml::Value::String("dns".into());
    let dns = root
        .entry(key)
        .or_insert_with(|| serde_yaml::Value::Mapping(Default::default()))
        .as_mapping_mut()
        .unwrap();
    dns.insert(
        serde_yaml::Value::String("nameserver-policy".into()),
        serde_yaml::Value::Mapping(Default::default()),
    );
    serde_yaml::to_string(&yaml).unwrap()
}

#[test]
fn active_engine_projection_uses_session_ownership_instead_of_next_connection_preference() {
    let root = std::env::temp_dir().join(format!("paws-active-engine-{}", now_unix_nanos()));
    let core = CoreHandle::new_with_profile_root(&root);
    {
        let mut state = core.lock_state().unwrap();
        state.vpn_options.engine = VpnEngine::Auto;
        state.platform_start_attempt_id = "active".to_owned();
        state.platform_start_outcome = PlatformStartOutcome::Connected;
        state.platform_extension_attached = true;
        state.platform_vpn_running = true;
        state.platform_vpn_engine = Some(VpnEngine::SingBox);
    }
    assert_eq!(
        core.runtime_status_projection().unwrap().active_engine,
        Some(VpnEngine::SingBox)
    );
    {
        let mut state = core.lock_state().unwrap();
        state.vpn_options.engine = VpnEngine::Mihomo;
    }
    assert_eq!(
        core.runtime_status_projection().unwrap().active_engine,
        Some(VpnEngine::SingBox)
    );
    {
        let mut state = core.lock_state().unwrap();
        let revision = state.status_revision;
        core.apply_platform_envelope_locked(
            &mut state,
            true,
            None,
            Some(PlatformVpnState {
                public_controller_addr: None,
                start_attempt_id: "active".to_owned(),
                start_outcome: PlatformStartOutcome::Connected,
                extension_attached: true,
                running: true,
                engine: Some(VpnEngine::Meow),
                updated_at: 1,
                ..PlatformVpnState::default()
            }),
        );
        assert!(
            state.status_revision > revision,
            "engine ownership changes must notify the UI"
        );
    }
    assert_eq!(
        core.runtime_status_projection().unwrap().active_engine,
        Some(VpnEngine::Meow)
    );
    core.lock_state().unwrap().platform_vpn_running = false;
    assert_eq!(
        core.runtime_status_projection().unwrap().active_engine,
        None
    );
    let _ = fs::remove_dir_all(root);
}

#[test]
fn mihomo_geodata_refresh_preserves_the_inode_seen_by_live_readers() {
    use std::io::{Read, Seek, SeekFrom};

    let root = std::env::temp_dir().join(format!("paws-mmdb-atomic-{}", now_unix_nanos()));
    let source = root.join("runtime/geodata/Country.mmdb");
    let destination = root.join("mihomo/Country.mmdb");
    fs::create_dir_all(source.parent().unwrap()).unwrap();
    fs::create_dir_all(destination.parent().unwrap()).unwrap();
    fs::write(&source, b"replacement-mmdb").unwrap();
    fs::write(&destination, b"live-mapped-mmdb").unwrap();

    let mut live_reader = fs::File::open(&destination).unwrap();
    install_mihomo_geodata(&root, &root.join("mihomo")).unwrap();

    let mut old_contents = Vec::new();
    live_reader.seek(SeekFrom::Start(0)).unwrap();
    live_reader.read_to_end(&mut old_contents).unwrap();
    assert_eq!(old_contents, b"live-mapped-mmdb");
    assert_eq!(fs::read(&destination).unwrap(), b"replacement-mmdb");
    assert!(fs::read_dir(destination.parent().unwrap())
        .unwrap()
        .all(|entry| !entry
            .unwrap()
            .file_name()
            .to_string_lossy()
            .contains("tmp-copy")));

    let _ = fs::remove_dir_all(root);
}

fn track_test_connection(tunnel: &Tunnel, host: &str) -> String {
    tunnel
        .statistics()
        .track_connection(
            Metadata {
                network: Network::Tcp,
                conn_type: ConnType::Inner,
                host: host.into(),
                dst_port: 443,
                ..Metadata::default()
            },
            "DOMAIN".into(),
            host.into(),
            std::iter::once(Arc::<str>::from("DIRECT")).collect(),
        )
        .to_string()
}

#[test]
fn vpn_speed_projection_is_small_and_has_no_configuration_or_logs() {
    let root = std::env::temp_dir().join(format!("paws-speed-projection-{}", now_unix_nanos()));
    let core = CoreHandle::new_with_profile_root(&root);
    {
        let mut state = core.lock_state().unwrap();
        state.traffic.upload_bytes = 4096;
        state.traffic.download_bytes = 8192;
        state.traffic.upload_speed = 1024;
        state.traffic.download_speed = 2048;
    }
    let text = core.vpn_speed_json().unwrap();
    let value: serde_json::Value = serde_json::from_str(&text).unwrap();
    assert_eq!(value.as_object().unwrap().len(), 1);
    assert_eq!(value["traffic"].as_object().unwrap().len(), 4);
    assert_eq!(value["traffic"]["uploadBytes"], 4096);
    assert_eq!(value["traffic"]["downloadBytes"], 8192);
    assert_eq!(value["traffic"]["uploadSpeed"], 1024);
    assert_eq!(value["traffic"]["downloadSpeed"], 2048);
    assert!(text.len() < 160);
    let _ = fs::remove_dir_all(root);
}

#[test]
fn core_snapshot_is_json() {
    let core = CoreHandle::new();
    let snapshot = core.snapshot().unwrap();
    assert!(snapshot.proxy_groups.is_empty());
    let json = to_json(&snapshot).unwrap();
    assert!(json.contains("proxyGroups"));
    assert!(json.contains("vpnLifecycle"));
    assert!(json.contains("networkProtected"));
    assert!(json.contains("networkPorts"));
    assert!(json.contains("trafficHistory"));
    assert!(json.contains("handledPackets"));
    assert!(json.contains("meowRsVersion"));
    assert!(json.contains("privacySummary"));
    assert!(json.contains("geodata"));
    assert_eq!(snapshot.dns.listen, "127.0.0.1:1053");
    assert!(snapshot.dns.hijacking);
    assert_eq!(snapshot.geodata.len(), 3);
    assert!(snapshot
        .geodata
        .iter()
        .any(|file| file.path.ends_with("geosite.dat")));
    assert_eq!(snapshot.about.app_version, APP_VERSION);
    assert_eq!(snapshot.about.meow_rs_version, MEOW_RS_VERSION);
    assert_eq!(snapshot.about.mihomo_version, MIHOMO_VERSION);
    assert_eq!(snapshot.about.sing_box_version, SING_BOX_VERSION);
    assert_eq!(
        from_json::<RuntimeSnapshot>(&json).unwrap().about,
        snapshot.about
    );
    assert_eq!(snapshot.about.ui_runtime, "nsh-platform-harmonyos");
    assert_eq!(snapshot.about.ui_runtime_version, UI_RUNTIME_VERSION);
    assert!(!snapshot.about.privacy_summary.is_empty());
    assert!(snapshot.about.privacy_summary.iter().any(|note| {
        note.contains("HTTPS 服务")
            && note.contains("出口 IP")
            && note.contains("不包含订阅、节点、规则")
    }));
    assert!(snapshot
        .about
        .privacy_summary
        .iter()
        .any(|note| note.contains("不接入广告、行为分析或远程遥测服务")));
    assert_eq!(snapshot.about.exit_ip_services.len(), 6);
    assert!(snapshot
        .about
        .exit_ip_services
        .iter()
        .any(|service| service.name == "IPWho.is"));
}

#[test]
fn notification_speed_snapshot_stays_small_with_large_rule_sets() {
    let root = std::env::temp_dir().join(format!("paws-speed-test-{}", now_unix_nanos()));
    let core = CoreHandle::new_with_profile_root(&root);
    {
        let mut state = core.lock_state().unwrap();
        state.traffic.upload_speed = 64;
        state.traffic.download_speed = 96;
        state.runtime_rules = (0..9263)
            .map(|i| paws_model::RuleSummary {
                id: i.to_string(),
                profile_id: "private-profile".to_owned(),
                line: format!("DOMAIN,private-{i}.example,DIRECT"),
                enabled: true,
                order: i,
                source: "profile".to_owned(),
            })
            .collect();
    }
    let payload = core.vpn_speed_json().unwrap();
    assert!(payload.len() < 120);
    assert!(payload.contains("\"uploadSpeed\":64"));
    assert!(payload.contains("\"downloadSpeed\":96"));
    assert!(!payload.contains("private"));
    drop(core);
    let _ = fs::remove_dir_all(root);
}

#[tokio::test]
async fn ui_ipc_initialization_keeps_the_users_log_recording_choice() {
    for enabled in [false, true] {
        let root =
            std::env::temp_dir().join(format!("paws-log-choice-{}-{enabled}", now_unix_nanos()));
        let core = Arc::new(CoreHandle::new_with_profile_root(&root));
        core.set_log_recording_enabled(enabled).unwrap();
        // On non-Harmony hosts ashmem may be unavailable. Even a failed IPC
        // initialization must preserve the explicit recording choice.
        let _ = core.initialize_platform_shared_memory();
        assert_eq!(core.log_recording_status().unwrap().enabled, enabled);
        drop(core);
        let _ = fs::remove_dir_all(root);
    }
}

#[test]
fn proxy_selection_refresh_preserves_the_existing_member_order() {
    let item = |name: &str, selected: bool| ProxyItem {
        name: name.to_owned(),
        proxy_type: "VLESS".to_owned(),
        delay_ms: None,
        selected,
    };
    let previous = vec![ProxyGroup {
        name: "GLOBAL".to_owned(),
        group_type: "Selector".to_owned(),
        selected: Some("Tokyo 04".to_owned()),
        fixed: None,
        proxies: vec![
            item("Tokyo 04", true),
            item("DIRECT", false),
            item("Tokyo 01", false),
            item("Tokyo 02", false),
        ],
    }];
    let mut refreshed = vec![ProxyGroup {
        name: "GLOBAL".to_owned(),
        group_type: "Selector".to_owned(),
        selected: Some("Tokyo 01".to_owned()),
        fixed: None,
        proxies: vec![
            item("Tokyo 01", true),
            item("DIRECT", false),
            item("Tokyo 02", false),
            item("Tokyo 04", false),
        ],
    }];

    preserve_proxy_group_member_order(&previous, &mut refreshed);

    assert_eq!(
        refreshed[0]
            .proxies
            .iter()
            .map(|proxy| proxy.name.as_str())
            .collect::<Vec<_>>(),
        vec!["Tokyo 04", "DIRECT", "Tokyo 01", "Tokyo 02"]
    );
    assert_eq!(refreshed[0].selected.as_deref(), Some("Tokyo 01"));
    assert!(refreshed[0].proxies[2].selected);
}

#[test]
fn traffic_history_is_bounded_and_exposed_in_snapshot() {
    let root = std::env::temp_dir().join(format!(
        "paws-core-traffic-history-test-{}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let core = CoreHandle::new_with_profile_root(root);
    {
        let mut state = core.lock_state().unwrap();
        for speed in 0..40 {
            state.traffic.download_speed = speed;
            state.traffic.upload_speed = speed * 2;
            record_traffic_history(&mut state);
        }
        state.traffic.download_speed = 99;
        state.traffic.upload_speed = 199;
    }

    let snapshot = core.snapshot().unwrap();

    assert_eq!(snapshot.traffic_history.len(), MAX_TRAFFIC_HISTORY);
    assert_eq!(snapshot.traffic_history[0].download_speed, 8);
    assert_eq!(snapshot.traffic_history[30].download_speed, 38);
    let latest = snapshot.traffic_history.last().unwrap();
    assert_eq!(latest.download_speed, 39);
    assert_eq!(latest.upload_speed, 78);
}

#[test]
fn external_traffic_updates_publish_history_and_survive_background_sampling() {
    for engine in [VpnEngine::Mihomo, VpnEngine::SingBox] {
        let root = std::env::temp_dir().join(format!(
            "paws-external-traffic-{}-{}",
            engine.as_str(),
            now_unix_nanos()
        ));
        let core = CoreHandle::new_with_profile_root(&root);
        {
            let mut state = core.lock_state().unwrap();
            state.platform_vpn_running = true;
            state.platform_vpn_engine = Some(engine);
        }
        let mut revisions = core.subscribe_runtime_revisions();
        let before = *revisions.borrow_and_update();
        for index in 1..=40 {
            core.update_external_vpn_traffic(index * 10, index * 20, index * 100, index * 200)
                .unwrap();
            assert!(revisions.has_changed().unwrap());
            let updated = core.telemetry_projection().unwrap();
            assert!(updated.revisions.telemetry_revision > before.telemetry_revision);
            assert_eq!(
                updated.traffic_history.last().unwrap(),
                &TrafficHistoryPoint {
                    upload_speed: index * 10,
                    download_speed: index * 20,
                }
            );
            // The UI and IPC both consume the same sampled history.
            let remote = platform_vpn_telemetry_projection(&core.lock_state().unwrap());
            assert_eq!(remote.traffic, updated.traffic);
            assert_eq!(remote.traffic_history, updated.traffic_history);
            core.refresh_telemetry().unwrap();
            let refreshed = core.telemetry_projection().unwrap();
            assert_eq!(refreshed.traffic, updated.traffic);
            assert_eq!(refreshed.traffic_history, updated.traffic_history);
            revisions.borrow_and_update();
        }
        assert_eq!(
            core.snapshot().unwrap().traffic_history.len(),
            MAX_TRAFFIC_HISTORY
        );
        core.update_external_vpn_traffic(0, 0, 4000, 8000).unwrap();
        let idle = core.snapshot().unwrap();
        assert_eq!(idle.traffic.upload_speed, 0);
        assert_eq!(idle.traffic.download_speed, 0);
        assert_eq!(idle.traffic.download_bytes, 8000);
        assert_eq!(idle.traffic_history.last().unwrap().download_speed, 0);

        core.update_external_vpn_traffic(10, 20, 4010, 8020)
            .unwrap();
        core.lock_state().unwrap().platform_vpn_running = false;
        core.refresh_telemetry().unwrap();
        let stopped = core.snapshot().unwrap();
        assert_eq!(stopped.traffic.upload_speed, 0);
        assert_eq!(stopped.traffic.download_speed, 0);
        assert_eq!(stopped.traffic_history.last().unwrap().download_speed, 0);
        let _ = std::fs::remove_dir_all(root);
    }
}

#[tokio::test]
async fn external_traffic_is_not_replaced_by_a_loaded_meow_tunnel() {
    for engine in [VpnEngine::Mihomo, VpnEngine::SingBox] {
        let root = std::env::temp_dir().join(format!(
            "paws-external-meow-traffic-{}-{}",
            engine.as_str(),
            now_unix_nanos()
        ));
        let core = CoreHandle::new_with_profile_root(&root);
        let profile_id = core
            .import_profile_from_content(
                "Direct",
                "test",
                &paws_profile::default_runtime_yaml(),
                None,
            )
            .await
            .unwrap();
        core.reload_config(&profile_id).await.unwrap();
        {
            let mut state = core.lock_state().unwrap();
            state.platform_vpn_running = true;
            state.platform_vpn_engine = Some(engine);
            let tunnel = state.tunnel.as_ref().unwrap();
            tunnel.statistics().add_upload(111);
            tunnel.statistics().add_download(222);
        }
        core.update_external_vpn_traffic(100, 200, 1000, 2000)
            .unwrap();
        core.refresh_telemetry().unwrap();
        let snapshot = core.snapshot().unwrap();
        assert_eq!(snapshot.traffic.upload_speed, 100);
        assert_eq!(snapshot.traffic.download_speed, 200);
        assert_eq!(snapshot.traffic.upload_bytes, 1000);
        assert_eq!(snapshot.traffic.download_bytes, 2000);
        assert_eq!(snapshot.traffic.meow_upload_bytes, 0);
        assert_eq!(snapshot.traffic.meow_download_bytes, 0);
        assert_eq!(snapshot.traffic_history.len(), 1);
        let usage = core
            .telemetry_projection()
            .unwrap()
            .active_profile_usage
            .unwrap();
        assert_eq!(usage.upload_bytes, 1000);
        assert_eq!(usage.download_bytes, 2000);

        // A replacement native session starts its totals at zero. The first
        // sample must count immediately, even below the previous session's total.
        {
            let mut state = core.lock_state().unwrap();
            state.platform_start_attempt_id = "external-restart".to_owned();
            state.platform_extension_attached = true;
            state.platform_start_outcome = PlatformStartOutcome::Pending;
        }
        let options = VpnOptions {
            engine,
            ..VpnOptions::default()
        };
        assert!(
            core.start_external_platform_vpn(&to_json(&options).unwrap(), "external-restart")
                .is_err(),
            "registration must not claim native startup succeeded"
        );
        let attempt = core.lock_state().unwrap().platform_start_attempt_id.clone();
        *core.active_engine.lock().unwrap() = Some(engine::ActiveEngineSession {
            mesh: None,
            attempt,
            session: Arc::new(RunningTestEngine(engine)),
        });
        core.start_external_platform_vpn(&to_json(&options).unwrap(), "external-restart")
            .unwrap();
        assert_eq!(core.snapshot().unwrap().traffic, TrafficSnapshot::default());
        core.update_external_vpn_traffic(7, 9, 7, 9).unwrap();
        let usage = core
            .telemetry_projection()
            .unwrap()
            .active_profile_usage
            .unwrap();
        assert_eq!(usage.upload_bytes, 1007);
        assert_eq!(usage.download_bytes, 2009);
        let _ = std::fs::remove_dir_all(root);
    }
}

#[test]
fn snapshot_reads_are_pure_and_keep_the_same_revision() {
    let root =
        std::env::temp_dir().join(format!("paws-core-pure-snapshot-test-{}", now_unix_nanos()));
    let core = CoreHandle::new_with_profile_root(&root);

    let first = core.snapshot().unwrap();
    let second = core.snapshot().unwrap();

    assert_eq!(first.revision, second.revision);
    assert_eq!(first.config_revision, second.config_revision);
    assert_eq!(first.observed_at_unix_nanos, second.observed_at_unix_nanos);
    assert_eq!(first.traffic_history, second.traffic_history);
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn explicit_telemetry_refresh_publishes_a_new_telemetry_revision() {
    let root = std::env::temp_dir().join(format!(
        "paws-core-telemetry-revision-test-{}",
        now_unix_nanos()
    ));
    let core = CoreHandle::new_with_profile_root(&root);
    let receiver = core.subscribe_runtime_revisions();
    let before = *receiver.borrow();

    let refreshed = core.refresh_telemetry().unwrap();

    assert!(refreshed.revision > before.revision);
    assert!(refreshed.telemetry_revision > before.telemetry_revision);
    assert_eq!(refreshed.config_revision, before.config_revision);
    assert_eq!(refreshed.resource_revision, before.resource_revision);
    assert_eq!(*receiver.borrow(), refreshed);
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn runtime_services_guard_allows_restart_after_task_drop() {
    let root = std::env::temp_dir().join(format!(
        "paws-core-runtime-service-guard-test-{}",
        now_unix_nanos()
    ));
    let core = Arc::new(CoreHandle::new_with_profile_root(&root));
    let first_runtime = tokio::runtime::Builder::new_current_thread()
        .enable_time()
        .build()
        .unwrap();
    first_runtime.block_on(async {
        core.ensure_runtime_services();
        tokio::task::yield_now().await;
        assert!(core.runtime_services_task_started.load(Ordering::Acquire));
    });
    drop(first_runtime);

    assert!(!core.runtime_services_task_started.load(Ordering::Acquire));

    let before = core.telemetry_projection().unwrap().revisions;
    let replacement_runtime = tokio::runtime::Builder::new_current_thread()
        .enable_time()
        .build()
        .unwrap();
    replacement_runtime.block_on(async {
        core.ensure_runtime_services();
        tokio::time::timeout(Duration::from_secs(1), async {
            loop {
                if core
                    .telemetry_projection()
                    .unwrap()
                    .revisions
                    .telemetry_revision
                    > before.telemetry_revision
                {
                    break;
                }
                tokio::task::yield_now().await;
            }
        })
        .await
        .expect("replacement runtime must restart telemetry services");
    });
    drop(replacement_runtime);

    let _ = std::fs::remove_dir_all(root);
}

#[tokio::test]
async fn a_blocked_runtime_service_does_not_stall_telemetry_sampling() {
    let root = std::env::temp_dir().join(format!(
        "paws-core-independent-runtime-services-test-{}",
        now_unix_nanos()
    ));
    let core = Arc::new(CoreHandle::new_with_profile_root(&root));
    let config_guard = core.config_reload_lock.lock().await;
    let before = core.telemetry_projection().unwrap().revisions;

    core.ensure_runtime_services();
    tokio::time::timeout(Duration::from_secs(3), async {
        loop {
            if core
                .telemetry_projection()
                .unwrap()
                .revisions
                .telemetry_revision
                > before.telemetry_revision
            {
                break;
            }
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
    })
    .await
    .expect("telemetry loop must advance while config synchronization is blocked");

    drop(config_guard);
    drop(core);
    let _ = std::fs::remove_dir_all(root);
}

#[tokio::test]
async fn disconnect_clears_exit_location_and_publishes_status_revision() {
    let root =
        std::env::temp_dir().join(format!("paws-core-exit-status-test-{}", now_unix_nanos()));
    let core = CoreHandle::new_with_profile_root(&root);
    let before = {
        let mut state = core.lock_state().unwrap();
        state.exit_location.ip = "203.0.113.7".to_owned();
        state.last_exit_location_check = Some(Instant::now());
        runtime_revisions(&state)
    };

    assert!(!core.refresh_exit_location_if_due().await.unwrap());

    let status = core.runtime_status_projection().unwrap();
    assert!(status.revisions.status_revision > before.status_revision);
    assert!(status.exit_location.ip.is_empty());
    let _ = std::fs::remove_dir_all(root);
}

#[tokio::test]
async fn checked_provider_refresh_rejects_a_stale_resource_revision() {
    let root = std::env::temp_dir().join(format!(
        "paws-core-stale-resource-test-{}",
        now_unix_nanos()
    ));
    let core = CoreHandle::new_with_profile_root(&root);
    let expected = {
        let mut state = core.lock_state().unwrap();
        state.providers.push(ProviderSummary {
            name: "Remote".to_owned(),
            provider_type: "proxy".to_owned(),
            path: None,
            url: Some("https://example.test/provider.yaml".to_owned()),
            vehicle_type: Some("http".to_owned()),
            interval_seconds: None,
            filter: None,
            exclude_filter: None,
            behavior: None,
            format: None,
            health_check_enabled: false,
            health_check_url: None,
            health_check_interval_seconds: None,
            expected_status: None,
            members: Vec::new(),
            cache_exists: false,
            cache_bytes: None,
            cache_updated_at: None,
            stale_cache_available: false,
            last_refresh_at: None,
            last_refresh_error: None,
        });
        let expected = state.resource_revision;
        core.publish_resource_change_locked(&mut state);
        expected
    };

    let error = core
        .refresh_provider_checked("proxy", "Remote", expected)
        .await
        .expect_err("stale resource action must not start");

    assert!(matches!(error, PawsError::StaleResourceRevision { .. }));
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn newer_resource_operation_supersedes_an_older_completion() {
    let root = std::env::temp_dir().join(format!(
        "paws-core-resource-operation-order-test-{}",
        now_unix_nanos()
    ));
    let core = CoreHandle::new_with_profile_root(&root);
    let mut state = core.lock_state().unwrap();
    let operation_key = "provider:proxy:Remote";

    let (first_sequence, config_revision) =
        CoreHandle::begin_resource_operation_locked(&mut state, operation_key, None).unwrap();
    let (second_sequence, second_config_revision) =
        CoreHandle::begin_resource_operation_locked(&mut state, operation_key, None).unwrap();

    let stale_error = CoreHandle::ensure_resource_operation_current_locked(
        &state,
        operation_key,
        first_sequence,
        config_revision,
    )
    .expect_err("the older asynchronous completion must be rejected");
    assert!(
        matches!(stale_error, PawsError::Core(message) if message.contains("stale resource operation"))
    );
    CoreHandle::ensure_resource_operation_current_locked(
        &state,
        operation_key,
        second_sequence,
        second_config_revision,
    )
    .unwrap();

    drop(state);
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn stale_proxy_selection_completion_is_rejected_before_persistence() {
    let root = std::env::temp_dir().join(format!(
        "paws-core-stale-proxy-selection-test-{}",
        now_unix_nanos()
    ));
    let core = CoreHandle::new_with_profile_root(&root);
    let expected = {
        let mut state = core.lock_state().unwrap();
        let expected = state.config_revision;
        core.publish_runtime_change_locked(&mut state, true, false);
        expected
    };

    let error = core
        .record_proxy_selection("GLOBAL", "DIRECT", expected)
        .expect_err("an old selector completion must not target newer configuration");

    assert!(matches!(error, PawsError::StaleConfigRevision { .. }));
    let _ = std::fs::remove_dir_all(root);
}

#[tokio::test]
async fn checked_profile_mutation_rejects_a_stale_revision_without_writing() {
    let root =
        std::env::temp_dir().join(format!("paws-core-stale-config-test-{}", now_unix_nanos()));
    let core = CoreHandle::new_with_profile_root(&root);
    let first_profile = core
        .import_profile_from_content("First", "test", &paws_profile::default_runtime_yaml(), None)
        .await
        .unwrap();
    let second_profile = core
        .import_profile_from_content(
            "Second",
            "test",
            &paws_profile::default_runtime_yaml(),
            None,
        )
        .await
        .unwrap();
    assert_ne!(first_profile, second_profile);
    let base_revision = core.snapshot().unwrap().config_revision;

    let receipt = core
        .set_profile_dns_config_checked(
            &second_profile,
            base_revision,
            vec!["9.9.9.9".to_owned()],
            Vec::new(),
            BTreeMap::new(),
        )
        .await
        .unwrap();
    let current_revision = core.snapshot().unwrap().config_revision;
    assert!(current_revision > base_revision);
    assert_eq!(receipt.revisions.config_revision, current_revision);
    assert_eq!(receipt, core.config_projection().unwrap());

    let error = core
        .set_profile_dns_config_checked(
            &second_profile,
            base_revision,
            vec!["1.1.1.1".to_owned()],
            Vec::new(),
            BTreeMap::new(),
        )
        .await
        .expect_err("old form completion must not overwrite newer data");
    assert!(error.to_string().contains("stale configuration revision"));
    let raw_yaml = core.profile_raw_yaml(&second_profile).unwrap();
    assert!(raw_yaml.contains("9.9.9.9"));
    assert!(!raw_yaml.contains("1.1.1.1"));
    assert_eq!(core.snapshot().unwrap().config_revision, current_revision);
    let _ = std::fs::remove_dir_all(root);
}

#[tokio::test]
async fn failed_activation_keeps_the_previous_profile_active() {
    let root = std::env::temp_dir().join(format!(
        "paws-core-activation-rollback-test-{}",
        now_unix_nanos()
    ));
    let core = CoreHandle::new_with_profile_root(&root);
    let first_profile = core
        .import_profile_from_content("First", "test", &paws_profile::default_runtime_yaml(), None)
        .await
        .unwrap();
    let second_profile = core
        .import_profile_from_content(
            "Second",
            "test",
            &paws_profile::default_runtime_yaml(),
            None,
        )
        .await
        .unwrap();
    let second_path = core
        .config_projection()
        .unwrap()
        .profiles
        .into_iter()
        .find(|profile| profile.id == second_profile)
        .unwrap()
        .raw_yaml_path;
    std::fs::write(second_path, "this: [is not valid YAML").unwrap();
    let before = core.config_projection().unwrap();

    core.activate_profile(&second_profile)
        .await
        .expect_err("invalid target must not become active");

    let after = core.config_projection().unwrap();
    assert_eq!(
        after.active_profile.as_deref(),
        Some(first_profile.as_str())
    );
    assert_eq!(
        after.revisions.config_revision,
        before.revisions.config_revision
    );
    let reopened = ProfileStore::open(root.clone()).unwrap();
    assert_eq!(reopened.active_profile(), Some(first_profile.as_str()));
    let _ = std::fs::remove_dir_all(root);
}

#[tokio::test]
async fn checked_profile_activation_rejects_a_stale_page_revision() {
    let root = std::env::temp_dir().join(format!(
        "paws-core-checked-activation-test-{}",
        now_unix_nanos()
    ));
    let core = CoreHandle::new_with_profile_root(&root);
    let first_profile = core
        .import_profile_from_content("First", "test", &paws_profile::default_runtime_yaml(), None)
        .await
        .unwrap();
    let second_profile = core
        .import_profile_from_content(
            "Second",
            "test",
            &paws_profile::default_runtime_yaml(),
            None,
        )
        .await
        .unwrap();
    let stale_revision = core.config_projection().unwrap().revisions.config_revision;
    core.set_mode(RuntimeMode::Direct).unwrap();

    let error = core
        .activate_profile_checked(&second_profile, stale_revision)
        .await
        .expect_err("stale activation must not replace the current profile");

    assert!(matches!(error, PawsError::StaleConfigRevision { .. }));
    assert_eq!(
        core.config_projection().unwrap().active_profile.as_deref(),
        Some(first_profile.as_str())
    );
    let _ = std::fs::remove_dir_all(root);
}

#[tokio::test]
async fn checked_profile_import_is_one_revision_and_rejects_stale_reuse() {
    let root = std::env::temp_dir().join(format!(
        "paws-core-checked-import-test-{}",
        now_unix_nanos()
    ));
    let core = CoreHandle::new_with_profile_root(&root);
    let initial = core.config_projection().unwrap();
    let source = without_geodata_policy(&paws_profile::default_runtime_yaml());

    let receipt = core
        .import_profile_from_content_and_activate_checked(
            "Imported",
            "test",
            &source,
            None,
            initial.revisions.config_revision,
        )
        .await
        .unwrap();

    assert_eq!(
        receipt.config.active_profile.as_deref(),
        Some(receipt.profile_id.as_str())
    );
    assert_eq!(
        receipt.config.revisions.config_revision,
        initial.revisions.config_revision + 1
    );
    let error = core
        .import_profile_from_content_and_activate_checked(
            "Late",
            "test",
            &paws_profile::default_runtime_yaml(),
            None,
            initial.revisions.config_revision,
        )
        .await
        .expect_err("an old async completion must not import or activate");
    assert!(matches!(error, PawsError::StaleConfigRevision { .. }));
    assert_eq!(core.config_projection().unwrap().profiles.len(), 1);
    let _ = std::fs::remove_dir_all(root);
}

#[tokio::test]
async fn profile_import_preparation_rejects_malformed_app_owned_fields_without_writing() {
    let root = std::env::temp_dir().join(format!(
        "paws-core-invalid-app-profile-test-{}",
        now_unix_nanos()
    ));
    let core = CoreHandle::new_with_profile_root(&root);
    let before = core.config_projection().unwrap();

    let error = core
        .prepare_profile_import_from_content(
            "Invalid app config",
            "test",
            "paws:\n  mixed-port: '17890'\nproxies: []\nproxy-groups: []\nrules: []\n",
            None,
        )
        .await
        .expect_err("a typed string port must not be laundered into the default port");

    assert!(error.to_string().contains("mixed-port"));
    assert_eq!(core.config_projection().unwrap(), before);
    assert_eq!(std::fs::read_dir(root.join("profiles")).unwrap().count(), 0);
    let _ = std::fs::remove_dir_all(root);
}

#[tokio::test]
async fn profile_update_reports_both_primary_and_secondary_rollback_failures() {
    let root = std::env::temp_dir().join(format!(
        "paws-core-secondary-rollback-failure-test-{}",
        now_unix_nanos()
    ));
    let core = CoreHandle::new_with_profile_root(&root);
    let profile_id = core
        .import_profile_from_content(
            "Profile",
            "test",
            &paws_profile::default_runtime_yaml(),
            None,
        )
        .await
        .unwrap();
    without_test_geodata(&core, &profile_id);
    core.reload_config(&profile_id).await.unwrap();
    let expected_revision = core.config_projection().unwrap().revisions.config_revision;
    core.fail_next_config_reload.store(true, Ordering::Release);
    core.fail_next_profile_rollback
        .store(true, Ordering::Release);

    let error = core
        .set_profile_dns_config_checked(
            &profile_id,
            expected_revision,
            vec!["9.9.9.9".to_owned()],
            Vec::new(),
            BTreeMap::new(),
        )
        .await
        .expect_err("an injected rollback failure must be reported alongside the primary error");

    let message = error.to_string();
    assert!(message.contains("injected configuration reload failure"));
    assert!(message.contains("rollback also failed"));
    assert!(message.contains("injected profile rollback failure"));
    assert!(!message.contains("was rolled back"));
    assert!(core.config_projection().unwrap().revisions.config_revision > expected_revision);
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn log_recording_creation_failure_is_projected_until_control_retry_succeeds() {
    let root = std::env::temp_dir().join(format!(
        "paws-core-log-recording-create-failure-test-{}",
        now_unix_nanos()
    ));
    let core = CoreHandle::new_with_profile_root(&root);
    core.set_log_recording_enabled(false).unwrap();
    std::fs::remove_dir_all(root.join("logs")).unwrap();
    std::fs::write(root.join("logs"), "not a directory").unwrap();

    let error = core
        .set_log_recording_enabled(true)
        .expect_err("an unreadable log directory must fail explicitly");
    assert!(error.to_string().contains("log storage operation failed"));
    let projection = core.telemetry_projection().unwrap();
    assert!(projection
        .log_recording_error
        .as_deref()
        .is_some_and(|message| message.contains("log storage operation failed")));

    core.clear_logs().unwrap();
    assert!(core
        .telemetry_projection()
        .unwrap()
        .log_recording_error
        .is_some());

    std::fs::remove_file(root.join("logs")).unwrap();
    let status = core.set_log_recording_enabled(true).unwrap();
    assert!(status.enabled);
    assert_eq!(status.last_error, None);
    assert_eq!(
        core.telemetry_projection().unwrap().log_recording_error,
        None
    );
    let _ = std::fs::remove_dir_all(root);
}

#[tokio::test]
async fn vpn_start_rejects_unsupported_legacy_capabilities() {
    let root = std::env::temp_dir().join(format!(
        "paws-core-vpn-start-capability-test-{}",
        now_unix_nanos()
    ));
    let core = CoreHandle::new_with_profile_root(&root);

    for (system_proxy, allow_bypass) in [(true, false), (false, true)] {
        let options = VpnOptions {
            system_proxy,
            allow_bypass,
            ..VpnOptions::default()
        };
        let error = core
            .start_vpn(-1, &to_json(&options).unwrap())
            .await
            .expect_err("unsupported VPN capabilities must be rejected before startup");
        assert!(error.to_string().contains("not supported"));
        assert!(!core.vpn.is_running());
    }
    let _ = std::fs::remove_dir_all(root);
}

#[tokio::test]
async fn failed_checked_profile_activation_removes_the_imported_profile() {
    let root = std::env::temp_dir().join(format!(
        "paws-core-import-activation-rollback-test-{}",
        now_unix_nanos()
    ));
    let core = CoreHandle::new_with_profile_root(&root);
    let before = core.config_projection().unwrap();
    core.fail_next_config_reload.store(true, Ordering::Release);

    let error = core
        .import_profile_from_content_and_activate_checked(
            "Cannot activate",
            "test",
            &paws_profile::default_runtime_yaml(),
            None,
            before.revisions.config_revision,
        )
        .await
        .expect_err("reload failure must roll back the imported profile");

    assert!(error.to_string().contains("was rolled back"));
    let after = core.config_projection().unwrap();
    assert!(after.profiles.is_empty());
    assert!(after.active_profile.is_none());
    assert_eq!(
        after.revisions.config_revision,
        before.revisions.config_revision
    );
    assert_eq!(std::fs::read_dir(root.join("profiles")).unwrap().count(), 0);
    let reopened = ProfileStore::open(root.clone()).unwrap();
    assert!(reopened.summaries().is_empty());
    let _ = std::fs::remove_dir_all(root);
}

#[tokio::test]
async fn checked_rule_import_rolls_back_persisted_rules_when_reload_fails() {
    let root = std::env::temp_dir().join(format!(
        "paws-core-rule-import-rollback-test-{}",
        now_unix_nanos()
    ));
    let core = CoreHandle::new_with_profile_root(&root);
    let profile_id = core
        .import_profile_from_content("Rules", "test", &paws_profile::default_runtime_yaml(), None)
        .await
        .unwrap();
    core.reload_config(&profile_id).await.unwrap();
    let before = core.config_projection().unwrap();
    core.fail_next_config_reload.store(true, Ordering::Release);

    let error = core
        .import_rules_from_content_checked(
            &profile_id,
            before.revisions.config_revision,
            "rules:injected-reload-failure",
            "DOMAIN,rollback.invalid,DIRECT",
        )
        .await
        .expect_err("reload failure must roll back imported rules");

    assert!(error.to_string().contains("rolled back"));
    let after = core.config_projection().unwrap();
    assert_eq!(after.rules, before.rules);
    assert_eq!(
        after.revisions.config_revision,
        before.revisions.config_revision
    );
    let reopened = ProfileStore::open(root.clone()).unwrap();
    assert_eq!(reopened.active_rules(), before.rules);
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn publishing_platform_telemetry_does_not_sample_or_append_history() {
    let root = std::env::temp_dir().join(format!(
        "paws-core-telemetry-publish-purity-test-{}",
        now_unix_nanos()
    ));
    let core = CoreHandle::new_with_profile_root(&root);
    let before = core.snapshot().unwrap();
    let projected = {
        let state = core.lock_state().unwrap();
        platform_vpn_telemetry_projection(&state)
    };

    assert_eq!(projected.active_profile, before.active_profile);
    assert_eq!(projected.traffic, before.traffic);
    assert_eq!(projected.traffic_history, before.traffic_history);
    let wire = serde_json::to_value(&projected).unwrap();
    for heavy in [
        "connections",
        "requestHistory",
        "logs",
        "dns",
        "rules",
        "proxyGroups",
        "providers",
    ] {
        assert!(
            wire.get(heavy).is_none(),
            "periodic IPC must not transport {heavy}"
        );
    }
    assert!(serde_json::to_vec(&projected).unwrap().len() < 8192);

    core.persist_vpn_telemetry().unwrap();

    let after = core.snapshot().unwrap();
    assert_eq!(after.revision, before.revision);
    assert_eq!(after.traffic_history, before.traffic_history);
    assert_eq!(after.traffic, before.traffic);
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn mode_changes_are_reflected() {
    let root = std::env::temp_dir().join(format!("paws-core-mode-test-{}", now_unix_nanos()));
    let core = CoreHandle::new_with_profile_root(&root);
    core.set_mode(RuntimeMode::Direct).unwrap();
    assert_eq!(core.snapshot().unwrap().mode, RuntimeMode::Direct);
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn global_mode_is_rejected_without_an_active_tunnel() {
    let root = std::env::temp_dir().join(format!("paws-global-empty-test-{}", now_unix_nanos()));
    let core = CoreHandle::new_with_profile_root(&root);

    let error = core.set_mode(RuntimeMode::Global).unwrap_err();

    assert!(error
        .to_string()
        .contains("Global mode requires an active profile"));
    assert_eq!(core.snapshot().unwrap().mode, RuntimeMode::Rule);
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn platform_vpn_control_accepts_legacy_mode_only_payloads() {
    let control: PlatformVpnControl =
        serde_json::from_str(r#"{"mode":"direct","updatedAt":1}"#).unwrap();
    assert_eq!(control.mode, RuntimeMode::Direct);
    assert!(control.global_proxy.is_none());
    assert!(control.active_profile.is_none());
    assert!(control.proxy_selections.is_empty());
}

#[tokio::test]
async fn routing_modes_have_proxy_rule_and_direct_semantics() {
    let root = std::env::temp_dir().join(format!("paws-routing-mode-test-{}", now_unix_nanos()));
    let core = CoreHandle::new_with_profile_root(&root);
    let profile_id = core
        .import_profile_from_content(
            "Routing modes",
            "test",
            r#"
proxies:
  - name: HTTP-MOCK
    type: http
    server: 127.0.0.1
    port: 18080
rules:
  - DOMAIN,rule-proxy.example,HTTP-MOCK
  - MATCH,DIRECT
"#,
            None,
        )
        .await
        .unwrap();
    without_test_geodata(&core, &profile_id);
    core.reload_config(&profile_id).await.unwrap();

    let tunnel = core.lock_state().unwrap().tunnel.clone().unwrap();
    assert_eq!(
        tunnel.proxy("GLOBAL").unwrap().current().as_deref(),
        Some("HTTP-MOCK"),
        "meow-rs auto-created GLOBAL defaults to the primary outbound"
    );
    core.select_proxy("GLOBAL", "HTTP-MOCK").await.unwrap();
    assert_eq!(
        tunnel.proxy("GLOBAL").unwrap().current().as_deref(),
        Some("HTTP-MOCK"),
        "the selected subscription node must be stored in the GLOBAL selector"
    );

    core.set_mode(RuntimeMode::Global).unwrap();
    let global = tunnel.proxy("GLOBAL").unwrap();
    assert_eq!(tunnel.mode(), TunnelMode::Global);
    assert_eq!(global.current().as_deref(), Some("HTTP-MOCK"));
    assert!(target_routes_through_proxy(
        &tunnel,
        global.current().as_deref().unwrap(),
        &mut BTreeSet::new()
    ));
    core.set_mode(RuntimeMode::Rule).unwrap();
    let proxy_metadata = Metadata {
        network: Network::Tcp,
        host: "rule-proxy.example".into(),
        dst_port: 443,
        ..Metadata::default()
    };
    let direct_metadata = Metadata {
        network: Network::Tcp,
        host: "rule-direct.example".into(),
        dst_port: 443,
        ..Metadata::default()
    };
    let rule_proxy = tunnel
        .inner()
        .resolve_proxy(&proxy_metadata)
        .await
        .unwrap()
        .adapter;
    let rule_direct = tunnel
        .inner()
        .resolve_proxy(&direct_metadata)
        .await
        .unwrap()
        .adapter;
    assert_eq!(rule_proxy.adapter_type(), AdapterType::Http);
    assert_eq!(rule_direct.adapter_type(), AdapterType::Direct);

    core.set_mode(RuntimeMode::Direct).unwrap();
    let direct = tunnel
        .inner()
        .resolve_proxy(&proxy_metadata)
        .await
        .unwrap()
        .adapter;
    assert_eq!(tunnel.mode(), TunnelMode::Direct);
    assert_eq!(direct.adapter_type(), AdapterType::Direct);

    let snapshot = core.snapshot().unwrap();
    assert_eq!(
        snapshot.profiles[0]
            .selected_proxies
            .get("GLOBAL")
            .map(String::as_str),
        Some("HTTP-MOCK")
    );
    let _ = std::fs::remove_dir_all(root);
}

#[tokio::test]
async fn rule_lookup_uses_compiled_rule_order_independently_of_runtime_mode() {
    let root = std::env::temp_dir().join(format!("paws-rule-lookup-test-{}", now_unix_nanos()));
    let core = CoreHandle::new_with_profile_root(&root);
    let profile_id = core
        .import_profile_from_content(
            "Rule lookup",
            "test",
            r#"
proxies:
  - name: HTTP-MOCK
    type: http
    server: 127.0.0.1
    port: 18080
proxy-groups:
  - name: Proxy
    type: select
    proxies: [HTTP-MOCK, DIRECT]
rules:
  - DOMAIN-SUFFIX,example.com,Proxy
  - IP-CIDR,203.0.113.0/24,DIRECT
  - MATCH,Proxy
"#,
            None,
        )
        .await
        .unwrap();
    without_test_geodata(&core, &profile_id);
    core.reload_config(&profile_id).await.unwrap();
    core.set_mode(RuntimeMode::Global).unwrap();
    let tunnel = core.lock_state().unwrap().tunnel.clone().unwrap();
    let rule_match_count_before = tunnel
        .statistics()
        .rule_match
        .snapshot()
        .into_iter()
        .map(|(_, count)| count)
        .sum::<u64>();

    let domain = core.lookup_rule(" API.Example.COM. ").await.unwrap();
    assert_eq!(domain.query, "api.example.com");
    assert_eq!(domain.input_kind, RuleLookupInputKind::Domain);
    assert!(domain.matched);
    assert_eq!(domain.rule_type.as_deref(), Some("DOMAIN-SUFFIX"));
    assert_eq!(domain.rule_payload.as_deref(), Some("example.com"));
    assert_eq!(domain.target, "Proxy");
    assert_eq!(
        domain.rule_line.as_deref(),
        Some("DOMAIN-SUFFIX,example.com,Proxy")
    );
    assert!(!domain.resolution_attempted);

    let ip = core.lookup_rule("203.0.113.42").await.unwrap();
    assert_eq!(ip.query, "203.0.113.42");
    assert_eq!(ip.input_kind, RuleLookupInputKind::Ip);
    assert!(ip.matched);
    assert_eq!(ip.rule_type.as_deref(), Some("IP-CIDR"));
    assert_eq!(ip.target, "DIRECT");
    assert_eq!(
        ip.rule_line.as_deref(),
        Some("IP-CIDR,203.0.113.0/24,DIRECT")
    );

    let error = core
        .lookup_rule("https://example.com/path")
        .await
        .unwrap_err();
    assert!(error
        .to_string()
        .contains("valid domain name or IP address"));
    let rule_match_count_after = tunnel
        .statistics()
        .rule_match
        .snapshot()
        .into_iter()
        .map(|(_, count)| count)
        .sum::<u64>();
    assert_eq!(rule_match_count_after, rule_match_count_before);
    let _ = std::fs::remove_dir_all(root);
}

#[tokio::test]
async fn rule_groups_keep_independent_selections_and_nested_edges() {
    let root = std::env::temp_dir().join(format!("paws-rule-groups-test-{}", now_unix_nanos()));
    let core = CoreHandle::new_with_profile_root(&root);
    let profile_id = core
        .import_profile_from_content(
            "Independent rule groups",
            "test",
            r#"
proxies:
  - name: HTTP-A
    type: http
    server: 127.0.0.1
    port: 18080
  - name: HTTP-B
    type: http
    server: 127.0.0.1
    port: 18081
proxy-groups:
  - name: Child
    type: select
    proxies: [HTTP-A, HTTP-B]
  - name: Parent
    type: select
    proxies: [DIRECT, Child]
  - name: Streaming
    type: select
    proxies: [HTTP-B, DIRECT]
rules:
  - DOMAIN,parent.example,Parent
  - DOMAIN,child.example,Child
  - DOMAIN,stream.example,Streaming
  - MATCH,DIRECT
"#,
            None,
        )
        .await
        .unwrap();
    without_test_geodata(&core, &profile_id);
    core.reload_config(&profile_id).await.unwrap();
    core.select_proxy("Child", "HTTP-B").await.unwrap();
    core.select_proxy("Parent", "Child").await.unwrap();
    core.select_proxy("Streaming", "DIRECT").await.unwrap();
    core.select_proxy("GLOBAL", "HTTP-A").await.unwrap();

    let snapshot = core.snapshot().unwrap();
    let child = snapshot
        .proxy_groups
        .iter()
        .find(|group| group.name == "Child")
        .expect("Child group");
    let parent = snapshot
        .proxy_groups
        .iter()
        .find(|group| group.name == "Parent")
        .expect("Parent group");
    let streaming = snapshot
        .proxy_groups
        .iter()
        .find(|group| group.name == "Streaming")
        .expect("Streaming group");
    assert_eq!(child.selected.as_deref(), Some("HTTP-B"));
    assert_eq!(parent.selected.as_deref(), Some("Child"));
    assert_eq!(streaming.selected.as_deref(), Some("DIRECT"));
    assert!(parent
        .proxies
        .iter()
        .any(|proxy| proxy.name == "Child" && proxy.proxy_type == "Selector"));

    let subscription_selections = |snapshot: &RuntimeSnapshot| {
        snapshot
            .proxy_groups
            .iter()
            .filter(|group| !group.name.eq_ignore_ascii_case("GLOBAL"))
            .map(|group| (group.name.clone(), group.selected.clone()))
            .collect::<BTreeMap<_, _>>()
    };
    let selections_before_mode_change = subscription_selections(&snapshot);
    core.set_mode(RuntimeMode::Global).unwrap();
    let global_snapshot = core.snapshot().unwrap();
    assert_eq!(
        subscription_selections(&global_snapshot),
        selections_before_mode_change
    );
    assert_eq!(
        global_snapshot
            .proxy_groups
            .iter()
            .find(|group| group.name == "GLOBAL")
            .and_then(|group| group.selected.as_deref()),
        Some("HTTP-A"),
        "Global mode follows the separately selected subscription node"
    );

    core.select_proxy("Streaming", "HTTP-B").await.unwrap();
    let changed_in_global_mode = core.snapshot().unwrap();
    assert_eq!(
        changed_in_global_mode
            .proxy_groups
            .iter()
            .find(|group| group.name == "GLOBAL")
            .and_then(|group| group.selected.as_deref()),
        Some("HTTP-A"),
        "changing a rule group must not rewrite the selected Global node"
    );
    let mut selections_after_group_change = selections_before_mode_change.clone();
    selections_after_group_change.insert("Streaming".to_owned(), Some("HTTP-B".to_owned()));
    assert_eq!(
        subscription_selections(&changed_in_global_mode),
        selections_after_group_change
    );
    for mode in [RuntimeMode::Direct, RuntimeMode::Global, RuntimeMode::Rule] {
        core.set_mode(mode).unwrap();
        assert_eq!(
            subscription_selections(&core.snapshot().unwrap()),
            selections_after_group_change,
            "switching to {mode:?} must preserve subscription group selections"
        );
    }

    for (domain, target) in [
        ("parent.example", "Parent"),
        ("child.example", "Child"),
        ("stream.example", "Streaming"),
    ] {
        let lookup = core.lookup_rule(domain).await.unwrap();
        assert_eq!(lookup.target, target);
    }

    let tunnel = core.lock_state().unwrap().tunnel.clone().unwrap();
    for (domain, expected_group) in [
        ("parent.example", "Parent"),
        ("child.example", "Child"),
        ("stream.example", "Streaming"),
    ] {
        let metadata = Metadata {
            network: Network::Tcp,
            host: domain.into(),
            dst_port: 443,
            ..Metadata::default()
        };
        let proxy = tunnel
            .inner()
            .resolve_proxy(&metadata)
            .await
            .unwrap()
            .adapter;
        assert_eq!(proxy.name(), expected_group);
    }
    let _ = std::fs::remove_dir_all(root);
}

#[tokio::test]
async fn global_mode_falls_back_to_direct_without_subscription_nodes() {
    let root = std::env::temp_dir().join(format!("paws-global-no-proxy-test-{}", now_unix_nanos()));
    let core = CoreHandle::new_with_profile_root(&root);
    let profile_id = core
        .import_profile_from_content("Direct only", "test", "rules:\n  - MATCH,DIRECT\n", None)
        .await
        .unwrap();
    // This routing-only fixture installs no GeoSite DB. Explicitly avoid the
    // default profile's GeoSite DNS policy without weakening strict validation.
    without_test_geodata(&core, &profile_id);
    core.reload_config(&profile_id).await.unwrap();

    // Community (meow/mihomo) semantics: an unselected GLOBAL falls back
    // to its built-in DIRECT outbound when the subscription exposes no
    // proxy nodes, so Global mode must switch without error.
    core.set_mode(RuntimeMode::Global).unwrap();
    let state = core.lock_state().unwrap();
    assert_eq!(state.mode, RuntimeMode::Global);
    assert_eq!(state.tunnel.as_ref().unwrap().mode(), TunnelMode::Global);
    let global = state.tunnel.as_ref().unwrap().proxy("GLOBAL").unwrap();
    assert_eq!(
        global.current().as_deref(),
        Some("DIRECT"),
        "the no-subscription GLOBAL selector defaults to DIRECT"
    );
    drop(state);
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn platform_vpn_status_is_reflected_in_snapshot() {
    let root = std::env::temp_dir().join(format!(
        "paws-platform-vpn-status-{}",
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let core = CoreHandle::new_with_profile_root(&root);
    let snapshot = core.snapshot().unwrap();
    assert!(!snapshot.engine_loaded);
    assert_eq!(snapshot.vpn_lifecycle, VpnLifecycle::Stopped);
    assert!(!snapshot.running);
    assert!(!snapshot.vpn_running);
    assert!(!snapshot.network_protected);
    core.set_platform_vpn_starting(true).unwrap();
    let snapshot = core.snapshot().unwrap();
    assert!(!snapshot.engine_loaded);
    assert_eq!(snapshot.vpn_lifecycle, VpnLifecycle::Starting);
    assert!(!snapshot.running);
    assert!(!snapshot.vpn_running);
    assert!(!snapshot.network_protected);
    core.set_platform_vpn_running(true).unwrap();
    core.set_platform_network_protected(true, None).unwrap();
    let snapshot = core.snapshot().unwrap();
    assert_eq!(snapshot.vpn_lifecycle, VpnLifecycle::Connected);
    assert!(snapshot.vpn_running);
    assert!(snapshot.network_protected);
    assert!(snapshot.network_protect_error.is_none());
    core.set_platform_vpn_running(false).unwrap();
    let snapshot = core.snapshot().unwrap();
    assert!(!snapshot.engine_loaded);
    assert_eq!(snapshot.vpn_lifecycle, VpnLifecycle::Stopped);
    assert!(!snapshot.running);
    assert!(!snapshot.vpn_running);
    assert!(!snapshot.network_protected);
    assert!(snapshot.network_protect_error.is_none());
    core.set_platform_network_protected(false, Some("denied".to_owned()))
        .unwrap();
    let snapshot = core.snapshot().unwrap();
    assert_eq!(snapshot.vpn_lifecycle, VpnLifecycle::Failed);
    assert!(!snapshot.network_protected);
    assert_eq!(snapshot.network_protect_error.as_deref(), Some("denied"));
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn platform_vpn_state_revision_is_strictly_monotonic() {
    let root =
        std::env::temp_dir().join(format!("paws-platform-vpn-revision-{}", now_unix_nanos()));
    let core = CoreHandle::new_with_profile_root(&root);
    let future_revision = now_unix_nanos().saturating_add(3_600_000_000_000);
    {
        let mut state = core.lock_state().unwrap();
        state.platform_vpn_state_updated_at = future_revision;
    }

    core.set_platform_vpn_starting(true).unwrap();

    let revision = core.lock_state().unwrap().platform_vpn_state_updated_at;
    assert_eq!(revision, future_revision + 1);
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn platform_vpn_state_accepts_legacy_frames_without_start_transaction() {
    let state: PlatformVpnState =
        serde_json::from_str(r#"{"starting":true,"running":false,"updatedAt":1}"#).unwrap();

    assert_eq!(state.start_outcome, PlatformStartOutcome::Idle);
    assert!(state.start_attempt_id.is_empty());
    assert!(!state.extension_attached);
    assert!(state.starting);
}

#[test]
fn app_home_requires_a_non_root_absolute_path() {
    assert!(validate_app_home_path(Path::new("")).is_err());
    assert!(validate_app_home_path(Path::new("relative/paws")).is_err());
    assert!(validate_app_home_path(Path::new("/")).is_err());
    assert!(
        validate_app_home_path(Path::new("/data/storage/el2/base/haps/entry/files/paws")).is_ok()
    );
}

#[test]
fn heartbeat_watchdog_uses_monotonic_wake_grace_and_resets_on_progress() {
    let root =
        std::env::temp_dir().join(format!("paws-platform-vpn-watchdog-{}", now_unix_nanos()));
    let core = CoreHandle::new_with_profile_root(&root);
    let mut state = core.lock_state().unwrap();
    state.platform_vpn_running = true;
    let now = Instant::now();
    state.platform_remote_state_seen_at =
        Some(now - PLATFORM_HEARTBEAT_STALE_AFTER - PLATFORM_HEARTBEAT_WAKE_GRACE);

    assert!(!platform_heartbeat_watchdog_expired(
        &mut state, now, true, true, true, false,
    ));
    state.platform_remote_stale_since = Some(now - PLATFORM_HEARTBEAT_WAKE_GRACE);
    assert!(platform_heartbeat_watchdog_expired(
        &mut state, now, true, true, true, false,
    ));
    assert!(!platform_heartbeat_watchdog_expired(
        &mut state, now, true, true, true, true,
    ));
    assert!(state.platform_remote_stale_since.is_none());
    drop(state);
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn remote_session_liveness_matches_watchdog_wake_grace() {
    let root = std::env::temp_dir().join(format!(
        "paws-platform-vpn-live-predicate-{}",
        now_unix_nanos()
    ));
    let core = CoreHandle::new_with_profile_root(&root);
    let mut state = core.lock_state().unwrap();
    state.platform_start_attempt_id = "live-owner".to_owned();
    state.platform_start_outcome = PlatformStartOutcome::Connected;
    state.platform_extension_attached = true;
    state.platform_vpn_running = true;
    state.platform_vpn_cleanup_complete = false;
    let now = Instant::now();
    state.platform_remote_state_seen_at = Some(now - Duration::from_secs(1));
    assert!(platform_remote_session_is_live(&state, now));

    state.platform_remote_state_seen_at = Some(now - PLATFORM_HEARTBEAT_STALE_AFTER);
    state.platform_remote_stale_since = Some(now - Duration::from_secs(1));
    assert!(platform_remote_session_is_live(&state, now));
    state.platform_remote_stale_since = Some(now - PLATFORM_HEARTBEAT_WAKE_GRACE);
    assert!(!platform_remote_session_is_live(&state, now));

    state.platform_remote_state_seen_at = Some(now);
    state.platform_vpn_running = false;
    assert!(!platform_remote_session_is_live(&state, now));
    drop(state);
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn owner_liveness_detects_killed_extension_without_waiting_for_heartbeat() {
    const CHILD_ROOT: &str = "PAWS_OWNER_LIVENESS_CHILD_ROOT";
    if let Some(root) = std::env::var_os(CHILD_ROOT) {
        let root = PathBuf::from(root);
        let journal_path = root.join("runtime/platform-vpn-owner.json");
        let JournalRead::Present(journal) = platform_owner::read(&journal_path).unwrap() else {
            panic!("pending owner journal missing");
        };
        let owner = current_process_identity().unwrap();
        let _lease = platform_owner::acquire_owner_lease_exact(
            &root.join("runtime/platform-vpn-owner.extension.lease"),
            platform_owner_lease_record(
                &journal.attempt_id,
                owner.clone(),
                PlatformVpnOwnerLeaseRole::Extension,
            ),
        )
        .unwrap();
        platform_owner::upgrade_attached_exact(
            &journal_path,
            &journal.attempt_id,
            journal.issuer,
            owner,
        )
        .unwrap();
        std::fs::write(root.join("extension-ready"), b"ready").unwrap();
        std::thread::sleep(Duration::from_secs(10));
        return;
    }

    let root = std::env::temp_dir().join(format!("paws-owner-liveness-{}", now_unix_nanos()));
    let core = CoreHandle::new_with_profile_root(&root);
    let attempt_id = core.begin_platform_vpn_start().unwrap();
    let mut child = std::process::Command::new(std::env::current_exe().unwrap())
        .arg("--exact")
        .arg("tests::owner_liveness_detects_killed_extension_without_waiting_for_heartbeat")
        .arg("--test-threads=1")
        .env(CHILD_ROOT, &root)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .unwrap();
    for _ in 0..200 {
        if root.join("extension-ready").exists() {
            break;
        }
        assert!(child.try_wait().unwrap().is_none());
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(root.join("extension-ready").exists());
    let JournalRead::Present(journal) =
        platform_owner::read(&root.join("runtime/platform-vpn-owner.json")).unwrap()
    else {
        panic!("attached owner journal missing");
    };
    let owner = journal.extension.unwrap();
    let mut remote = PlatformVpnState {
        start_attempt_id: attempt_id.clone(),
        start_outcome: PlatformStartOutcome::Connected,
        extension_attached: true,
        extension_owner_pid: owner.pid,
        extension_owner_start_time: owner.start_time,
        running: true,
        network_protected: true,
        updated_at: 1,
        ..PlatformVpnState::default()
    };
    {
        let mut state = core.lock_state().unwrap();
        core.apply_platform_envelope_locked(&mut state, true, None, Some(remote.clone()));
        core.refresh_platform_vpn_owner_liveness_locked(&mut state)
            .unwrap();
        assert!(
            state.platform_vpn_running,
            "a held lease must stay connected"
        );
    }
    let mut revisions = core.subscribe_runtime_revisions();
    let before = *revisions.borrow_and_update();
    child.kill().unwrap();
    assert!(!child.wait().unwrap().success());
    {
        let mut state = core.lock_state().unwrap();
        assert!(
            state.platform_remote_state_seen_at.unwrap().elapsed() < PLATFORM_HEARTBEAT_STALE_AFTER
        );
        core.refresh_platform_vpn_owner_liveness_locked(&mut state)
            .unwrap();
        assert!(
            !state.platform_vpn_cleanup_complete,
            "owner exit is not OS stop confirmation"
        );
        // Even a newer timestamp from the dead owner's last publication must
        // not revive this terminal session.
        remote.updated_at = 2;
        core.apply_platform_envelope_locked(&mut state, true, None, Some(remote));
    }
    assert!(revisions.has_changed().unwrap());
    assert!(revisions.borrow_and_update().status_revision > before.status_revision);
    let snapshot = core.snapshot().unwrap();
    assert_eq!(snapshot.vpn_lifecycle, VpnLifecycle::Failed);
    assert!(!snapshot.vpn_running);
    assert!(!snapshot.network_protected);
    assert!(snapshot
        .network_protect_error
        .unwrap()
        .contains("owner lease was released"));
    assert!(
        core.begin_platform_vpn_start().is_err(),
        "keep the exact cleanup barrier"
    );
    let after_failure = *revisions.borrow_and_update();
    core.refresh_platform_vpn_owner_liveness_locked(&mut core.lock_state().unwrap())
        .unwrap();
    assert_eq!(*revisions.borrow_and_update(), after_failure);
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn owner_liveness_ignores_cleanup_and_a_rebound_journal() {
    for replacement in [false, true] {
        let root =
            std::env::temp_dir().join(format!("paws-owner-liveness-journal-{}", now_unix_nanos()));
        let core = CoreHandle::new_with_profile_root(&root);
        let attempt_id = core.begin_platform_vpn_start().unwrap();
        core.bind_platform_vpn_start(&attempt_id).unwrap();
        core.set_platform_vpn_running(true).unwrap();
        let owner = current_process_identity().unwrap();
        let journal_path = root.join("runtime/platform-vpn-owner.json");
        let mut revisions = core.subscribe_runtime_revisions();
        let before = *revisions.borrow_and_update();
        let mut state = core.lock_state().unwrap();
        state.platform_vpn_extension_lease = None;
        if replacement {
            let JournalRead::Present(journal) = platform_owner::read(&journal_path).unwrap() else {
                panic!("attached journal missing");
            };
            platform_owner::rebind_attached_exact(
                &journal_path,
                &attempt_id,
                journal.issuer,
                owner.clone(),
                ProcessIdentity {
                    start_time: owner.start_time + 1,
                    ..owner
                },
            )
            .unwrap();
        } else {
            platform_owner::delete_exact(&journal_path, &attempt_id, Some(owner)).unwrap();
        }
        core.refresh_platform_vpn_owner_liveness_locked(&mut state)
            .unwrap();
        assert!(state.platform_vpn_running);
        assert!(!revisions.has_changed().unwrap());
        assert_eq!(*revisions.borrow_and_update(), before);
        drop(state);
        let _ = std::fs::remove_dir_all(root);
    }
}

#[test]
fn process_identity_requires_boot_and_process_filesystem_evidence() {
    let identity = ProcessIdentity {
        boot_id: "boot-a".to_owned(),
        pid: 42,
        start_time: 7,
    };
    assert_eq!(
        classify_process_identity(&identity, "boot-a", ProcessStartObservation::Found(7)),
        ProcessIdentityStatus::Alive
    );
    assert_eq!(
        classify_process_identity(&identity, "boot-a", ProcessStartObservation::Found(8)),
        ProcessIdentityStatus::Dead
    );
    assert_eq!(
        classify_process_identity(
            &identity,
            "boot-a",
            ProcessStartObservation::MissingWithProcessFsAvailable,
        ),
        ProcessIdentityStatus::Dead
    );
    assert_eq!(
        classify_process_identity(&identity, "boot-a", ProcessStartObservation::Unknown),
        ProcessIdentityStatus::Unknown
    );
    assert_eq!(
        classify_process_identity(&identity, "boot-b", ProcessStartObservation::Found(7)),
        ProcessIdentityStatus::Dead
    );
}

#[cfg(target_os = "macos")]
#[test]
fn macos_process_identity_uses_the_stable_boot_session_uuid() {
    let first = read_boot_id().unwrap();
    let second = read_boot_id().unwrap();
    assert_eq!(first, second);
    assert_eq!(first.len(), 36);
    assert!(first.bytes().enumerate().all(|(index, byte)| {
        if matches!(index, 8 | 13 | 18 | 23) {
            byte == b'-'
        } else {
            byte.is_ascii_hexdigit()
        }
    }));

    let identity = current_process_identity().unwrap();
    assert_eq!(identity.boot_id, first);
    assert_eq!(
        process_identity_status(&identity),
        ProcessIdentityStatus::Alive
    );
}

#[test]
fn vpn_intent_epoch_fences_queued_work_across_plugin_instances() {
    let root = std::env::temp_dir().join(format!(
        "paws-platform-vpn-intent-epoch-{}",
        now_unix_nanos()
    ));
    let core = CoreHandle::new_with_profile_root(&root);
    let stale_start = core.advance_platform_vpn_intent().unwrap();
    let current_start = core.advance_platform_vpn_intent().unwrap();
    assert!(core
        .begin_platform_vpn_start_for_intent(stale_start)
        .unwrap_err()
        .to_string()
        .contains("superseded"));
    let attempt_id = core
        .begin_platform_vpn_start_for_intent(current_start)
        .unwrap();
    let stop_intent = core.advance_platform_vpn_intent().unwrap();
    assert!(core
        .claim_current_platform_vpn_stop(current_start)
        .unwrap_err()
        .to_string()
        .contains("superseded"));
    assert_eq!(
        core.claim_current_platform_vpn_stop(stop_intent).unwrap(),
        attempt_id
    );
    let state = core.lock_state().unwrap();
    assert_eq!(
        state.platform_start_outcome,
        PlatformStartOutcome::Cancelled
    );
    assert!(state.platform_stop_requested);
    drop(state);
    let journal_path = root.join("runtime/platform-vpn-owner.json");
    assert!(matches!(
        platform_owner::read(&journal_path).unwrap(),
        JournalRead::Present(PlatformVpnOwnerJournal {
            phase: PlatformVpnOwnerPhase::Stopping,
            extension: None,
            ..
        })
    ));
    let late_want = core
        .validate_platform_owner_journal_for_want(&attempt_id)
        .unwrap_err()
        .to_string();
    assert!(late_want.contains("fenced by a stop intent"), "{late_want}");
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn os_stop_fence_survives_cleanup_ack_and_blocks_new_start_until_confirmation() {
    let root = std::env::temp_dir().join(format!(
        "paws-platform-vpn-os-stop-fence-{}",
        now_unix_nanos()
    ));
    let core = CoreHandle::new_with_profile_root(&root);
    let attempt_id = core.begin_platform_vpn_start().unwrap();
    core.bind_platform_vpn_start(&attempt_id).unwrap();

    let first_stop = core.advance_platform_vpn_intent().unwrap();
    assert_eq!(
        core.claim_current_platform_vpn_stop(first_stop).unwrap(),
        attempt_id
    );
    assert!(core.complete_platform_vpn_cleanup(&attempt_id).unwrap());
    assert!(matches!(
        platform_owner::read(&root.join("runtime/platform-vpn-owner.json")).unwrap(),
        JournalRead::Missing
    ));

    let replacement = core.advance_platform_vpn_intent().unwrap();
    let blocked = core
        .begin_platform_vpn_start_for_intent(replacement)
        .unwrap_err()
        .to_string();
    assert!(blocked.contains("OS stop"), "{blocked}");
    assert_eq!(
        core.claim_current_platform_vpn_stop(replacement).unwrap(),
        attempt_id
    );
    assert!(core
        .is_platform_vpn_stop_current(replacement, &attempt_id)
        .unwrap());
    assert!(core
        .begin_platform_vpn_os_stop(replacement, &attempt_id)
        .unwrap());

    let later_intent = core.advance_platform_vpn_intent().unwrap();
    assert!(core
        .claim_current_platform_vpn_stop(later_intent)
        .unwrap_err()
        .to_string()
        .contains("already in flight"));
    assert!(core
        .complete_platform_vpn_os_stop(replacement, &attempt_id)
        .unwrap());
    assert!(core
        .begin_platform_vpn_start_for_intent(later_intent)
        .is_ok());
    let _ = std::fs::remove_dir_all(root);
}

fn fail_next_platform_publish(core: &CoreHandle) {
    core.fail_next_platform_vpn_publish
        .store(true, Ordering::Release);
}

fn assert_replacement_start_rejects_late_want(core: &CoreHandle, old_attempt_id: &str) {
    let replacement_attempt_id = core.begin_platform_vpn_start().unwrap();
    assert_ne!(replacement_attempt_id, old_attempt_id);
    let error = core
        .validate_platform_owner_journal_for_want(old_attempt_id)
        .unwrap_err()
        .to_string();
    assert!(
        error.contains(&format!(
            "owner journal belongs to {replacement_attempt_id}"
        )),
        "{error}"
    );
}

#[test]
fn exact_cleanup_publish_failure_releases_leases_before_returning_error() {
    let root = std::env::temp_dir().join(format!(
        "paws-platform-vpn-cleanup-publish-failure-{}",
        now_unix_nanos()
    ));
    let core = CoreHandle::new_with_profile_root(&root);
    let attempt_id = core.begin_platform_vpn_start().unwrap();
    core.bind_platform_vpn_start(&attempt_id).unwrap();
    assert!(core
        .fail_platform_vpn_start(&attempt_id, "terminal before cleanup".to_owned())
        .unwrap());

    fail_next_platform_publish(&core);
    let error = core
        .complete_platform_vpn_cleanup(&attempt_id)
        .unwrap_err()
        .to_string();
    assert!(
        error.contains("injected platform publish failure"),
        "{error}"
    );
    let state = core.lock_state().unwrap();
    assert!(state.platform_vpn_cleanup_complete);
    assert!(state.platform_vpn_issuer_lease.is_none());
    assert!(state.platform_vpn_extension_lease.is_none());
    drop(state);
    assert!(core
        .validate_platform_owner_journal_for_want(&attempt_id)
        .unwrap_err()
        .to_string()
        .contains("journal is missing"));
    assert_replacement_start_rejects_late_want(&core, &attempt_id);
    drop(core);
    let _ = std::fs::remove_dir_all(root);
}

#[tokio::test]
async fn confirmed_recovery_publish_failure_releases_leases_before_returning_error() {
    let root = std::env::temp_dir().join(format!(
        "paws-platform-vpn-recovery-publish-failure-{}",
        now_unix_nanos()
    ));
    let core = CoreHandle::new_with_profile_root(&root);
    let attempt_id = core.begin_platform_vpn_start().unwrap();
    assert!(core.cancel_platform_vpn_start(&attempt_id).unwrap());
    let stop_intent = core.advance_platform_vpn_intent().unwrap();
    assert_eq!(
        core.claim_current_platform_vpn_stop(stop_intent).unwrap(),
        attempt_id
    );
    assert!(core
        .begin_platform_vpn_os_stop(stop_intent, &attempt_id)
        .unwrap());
    assert!(core
        .complete_platform_vpn_os_stop(stop_intent, &attempt_id)
        .unwrap());

    fail_next_platform_publish(&core);
    let error = core
        .recover_platform_vpn_cleanup_after_confirmed_stop(&attempt_id)
        .await
        .unwrap_err()
        .to_string();
    assert!(
        error.contains("injected platform publish failure"),
        "{error}"
    );
    let state = core.lock_state().unwrap();
    assert!(state.platform_vpn_cleanup_complete);
    assert!(state.platform_vpn_issuer_lease.is_none());
    assert!(state.platform_vpn_extension_lease.is_none());
    drop(state);
    assert!(core
        .validate_platform_owner_journal_for_want(&attempt_id)
        .unwrap_err()
        .to_string()
        .contains("journal is missing"));
    assert_replacement_start_rejects_late_want(&core, &attempt_id);
    drop(core);
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn unattached_failure_publish_error_releases_issuer_lease_and_fences_late_want() {
    let root = std::env::temp_dir().join(format!(
        "paws-platform-vpn-unattached-publish-failure-{}",
        now_unix_nanos()
    ));
    let core = CoreHandle::new_with_profile_root(&root);
    let attempt_id = core.begin_platform_vpn_start().unwrap();

    fail_next_platform_publish(&core);
    let error = core
        .fail_unattached_platform_vpn_start(&attempt_id, "system rejected".to_owned())
        .unwrap_err()
        .to_string();
    assert!(
        error.contains("injected platform publish failure"),
        "{error}"
    );
    let state = core.lock_state().unwrap();
    assert!(state.platform_vpn_cleanup_complete);
    assert!(state.platform_vpn_issuer_lease.is_none());
    assert!(state.platform_vpn_extension_lease.is_none());
    drop(state);
    assert!(core
        .validate_platform_owner_journal_for_want(&attempt_id)
        .unwrap_err()
        .to_string()
        .contains("journal is missing"));
    assert_replacement_start_rejects_late_want(&core, &attempt_id);
    drop(core);
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn attached_owner_winning_stop_fence_resyncs_terminal_before_binding_publish() {
    let root = std::env::temp_dir().join(format!(
        "paws-platform-vpn-attach-stop-race-{}",
        now_unix_nanos()
    ));
    let core = CoreHandle::new_with_profile_root(&root);
    let attempt_id = core.begin_platform_vpn_start().unwrap();
    let journal_path = root.join("runtime/platform-vpn-owner.json");
    let JournalRead::Present(journal) = platform_owner::read(&journal_path).unwrap() else {
        panic!("pending owner journal missing");
    };
    let owner = current_process_identity().unwrap();
    let extension_lease = platform_owner::acquire_owner_lease_exact(
        &root.join("runtime/platform-vpn-owner.extension.lease"),
        platform_owner_lease_record(
            &attempt_id,
            owner.clone(),
            PlatformVpnOwnerLeaseRole::Extension,
        ),
    )
    .unwrap();
    platform_owner::upgrade_attached_exact(
        &journal_path,
        &attempt_id,
        journal.issuer,
        owner.clone(),
    )
    .unwrap();

    let stop_intent = core.advance_platform_vpn_intent().unwrap();
    assert_eq!(
        core.claim_current_platform_vpn_stop(stop_intent).unwrap(),
        attempt_id
    );

    let mut state = core.lock_state().unwrap();
    state.platform_vpn_extension_lease = Some(extension_lease);
    core.publish_platform_vpn_binding_locked(&mut state, &attempt_id, &owner)
        .unwrap();
    assert_eq!(
        state.platform_start_outcome,
        PlatformStartOutcome::Cancelled
    );
    assert!(state.platform_stop_requested);
    assert!(state.platform_extension_attached);
    drop(state);
    assert_eq!(core.extension_tick(&attempt_id).unwrap(), "stopping");
    assert!(core.complete_platform_vpn_cleanup(&attempt_id).unwrap());

    let source = include_str!("lib.rs");
    let post_cas_publish = source
        .split_once("fn publish_platform_vpn_binding_locked")
        .unwrap()
        .1
        .split_once("pub async fn await_platform_vpn_start")
        .unwrap()
        .0;
    assert!(
        post_cas_publish
            .find("sync_platform_vpn_state_locked(state)")
            .unwrap()
            < post_cas_publish
                .find("state.platform_extension_owner_pid = owner_pid")
                .unwrap(),
        "the Attached winner must re-sync the Stop lane before publishing ownership"
    );
    let _ = std::fs::remove_dir_all(root);
}

#[tokio::test]
async fn watchdog_orphan_cleanup_requires_confirmed_stop_and_dead_exact_owner() {
    let root = std::env::temp_dir().join(format!(
        "paws-platform-vpn-watchdog-recovery-{}",
        now_unix_nanos()
    ));
    let core = CoreHandle::new_with_profile_root(&root);
    let attempt_id = "watchdog-owner".to_owned();
    let issuer = current_process_identity().unwrap();
    let dead_owner = ProcessIdentity {
        boot_id: read_boot_id().unwrap(),
        pid: u32::MAX,
        start_time: 1,
    };
    let journal_path = root.join("runtime/platform-vpn-owner.json");
    let issuer_lease = platform_owner::acquire_owner_lease_exact(
        &root.join("runtime/platform-vpn-owner.issuer.lease"),
        platform_owner_lease_record(
            &attempt_id,
            issuer.clone(),
            PlatformVpnOwnerLeaseRole::Issuer,
        ),
    )
    .unwrap();
    platform_owner::create_pending_exact(
        &journal_path,
        PlatformVpnOwnerJournal {
            attempt_id: attempt_id.clone(),
            issuer: issuer.clone(),
            extension: None,
            phase: PlatformVpnOwnerPhase::Pending,
        },
    )
    .unwrap();
    let extension_lease = platform_owner::acquire_owner_lease_exact(
        &root.join("runtime/platform-vpn-owner.extension.lease"),
        platform_owner_lease_record(
            &attempt_id,
            dead_owner.clone(),
            PlatformVpnOwnerLeaseRole::Extension,
        ),
    )
    .unwrap();
    platform_owner::upgrade_attached_exact(&journal_path, &attempt_id, issuer, dead_owner).unwrap();
    drop(extension_lease);
    drop(issuer_lease);
    {
        let mut state = core.lock_state().unwrap();
        state.platform_start_attempt_id = attempt_id.clone();
        state.platform_start_outcome = PlatformStartOutcome::Connected;
        state.platform_extension_attached = true;
        state.platform_extension_owner_pid = u32::MAX;
        state.platform_extension_owner_start_time = 1;
        state.platform_vpn_running = true;
        state.platform_vpn_cleanup_complete = false;
        state.platform_remote_state_updated_at = 7;
        let now = Instant::now();
        state.platform_remote_state_seen_at =
            Some(now - PLATFORM_HEARTBEAT_STALE_AFTER - PLATFORM_HEARTBEAT_WAKE_GRACE);
        state.platform_remote_stale_since = Some(now - PLATFORM_HEARTBEAT_WAKE_GRACE);
        core.apply_platform_envelope_locked(
            &mut state,
            true,
            None,
            Some(PlatformVpnState {
                public_controller_addr: None,
                start_attempt_id: attempt_id.clone(),
                start_outcome: PlatformStartOutcome::Connected,
                delivery_observed: true,
                extension_attached: true,
                stop_requested: false,
                extension_owner_pid: u32::MAX,
                extension_owner_start_time: 1,
                cleanup_complete: false,
                starting: false,
                running: true,
                network_protected: true,
                network_protect_error: None,
                engine: None,
                app_http_proxy: None,
                controller_endpoint: None,
                connected_at_ms: None,
                updated_at: 7,
            }),
        );
        assert_eq!(state.platform_start_outcome, PlatformStartOutcome::Failed);
        assert!(state.platform_watchdog_cleanup_recoverable);
    }

    assert!(core
        .recover_platform_vpn_cleanup_after_confirmed_stop(&attempt_id)
        .await
        .unwrap());
    let state = core.lock_state().unwrap();
    assert!(state.platform_vpn_cleanup_complete);
    assert!(!state.platform_extension_attached);
    assert!(!state.platform_watchdog_cleanup_recoverable);
    drop(state);
    assert!(core.begin_platform_vpn_start().is_ok());
    let _ = std::fs::remove_dir_all(root);
}

#[tokio::test]
async fn confirmed_os_stop_waits_for_a_hung_exact_owner_to_really_exit() {
    if let Some(marker) = std::env::var_os(PLATFORM_RECOVERY_OWNER_CHILD_MARKER) {
        std::fs::write(marker, b"owner-alive").unwrap();
        std::thread::sleep(Duration::from_secs(10));
        return;
    }

    let root = std::env::temp_dir().join(format!(
        "paws-platform-vpn-live-owner-stop-{}",
        now_unix_nanos()
    ));
    let marker = root.join("owner-alive");
    std::fs::create_dir_all(&root).unwrap();
    let mut child = std::process::Command::new(std::env::current_exe().unwrap())
        .arg("--exact")
        .arg("tests::confirmed_os_stop_waits_for_a_hung_exact_owner_to_really_exit")
        .arg("--test-threads=1")
        .env(PLATFORM_RECOVERY_OWNER_CHILD_MARKER, &marker)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .unwrap();
    for _ in 0..200 {
        if marker.exists() {
            break;
        }
        assert!(
            child.try_wait().unwrap().is_none(),
            "owner child exited before reaching its hold point"
        );
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert!(marker.exists(), "owner child did not reach its hold point");

    let owner = ProcessIdentity {
        boot_id: read_boot_id().unwrap(),
        pid: child.id(),
        start_time: read_process_start_time(child.id()).unwrap(),
    };
    assert_eq!(
        process_identity_status(&owner),
        ProcessIdentityStatus::Alive
    );
    assert_eq!(unsafe { libc::kill(child.id() as i32, libc::SIGSTOP) }, 0);

    let core = CoreHandle::new_with_profile_root(&root);
    let attempt_id = core.begin_platform_vpn_start().unwrap();
    let journal_path = root.join("runtime/platform-vpn-owner.json");
    let JournalRead::Present(journal) = platform_owner::read(&journal_path).unwrap() else {
        panic!("pending owner journal missing");
    };
    let extension_lease = platform_owner::acquire_owner_lease_exact(
        &root.join("runtime/platform-vpn-owner.extension.lease"),
        platform_owner_lease_record(
            &attempt_id,
            owner.clone(),
            PlatformVpnOwnerLeaseRole::Extension,
        ),
    )
    .unwrap();
    platform_owner::upgrade_attached_exact(
        &journal_path,
        &attempt_id,
        journal.issuer,
        owner.clone(),
    )
    .unwrap();
    {
        let mut state = core.lock_state().unwrap();
        state.platform_start_outcome = PlatformStartOutcome::Connected;
        state.platform_vpn_starting = false;
        state.platform_vpn_running = true;
        state.platform_extension_attached = true;
        state.platform_extension_owner_pid = owner.pid;
        state.platform_extension_owner_start_time = owner.start_time;
        state.platform_vpn_cleanup_complete = false;
    }
    let stop_intent = core.advance_platform_vpn_intent().unwrap();
    assert_eq!(
        core.claim_current_platform_vpn_stop(stop_intent).unwrap(),
        attempt_id
    );

    let killer = tokio::spawn(async move {
        tokio::time::sleep(Duration::from_millis(250)).await;
        child.kill().unwrap();
        let status = child.wait().unwrap();
        drop(extension_lease);
        status
    });
    let started = Instant::now();
    assert!(core
        .recover_platform_vpn_cleanup_after_confirmed_stop(&attempt_id)
        .await
        .unwrap());
    assert!(
        started.elapsed() >= Duration::from_millis(100),
        "recovery must observe exact ownership release, not treat OS stop acknowledgement as cleanup"
    );
    assert!(!killer.await.unwrap().success());
    assert_eq!(
        platform_owner::read(&journal_path).unwrap(),
        JournalRead::Missing
    );
    let state = core.lock_state().unwrap();
    assert!(state.platform_vpn_cleanup_complete);
    assert!(!state.platform_vpn_running);
    assert!(!state.platform_extension_attached);
    drop(state);
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn begin_persists_the_pending_issuer_before_returning() {
    let root = std::env::temp_dir().join(format!(
        "paws-platform-vpn-pending-journal-{}",
        now_unix_nanos()
    ));
    let core = CoreHandle::new_with_profile_root(&root);
    let attempt_id = core.begin_platform_vpn_start().unwrap();
    let JournalRead::Present(journal) =
        platform_owner::read(&root.join("runtime/platform-vpn-owner.json")).unwrap()
    else {
        panic!("pending owner journal missing");
    };
    assert_eq!(journal.attempt_id, attempt_id);
    assert_eq!(journal.phase, PlatformVpnOwnerPhase::Pending);
    assert!(journal.extension.is_none());
    assert_eq!(
        platform_owner::observe_owner_lease_exact(
            &root.join("runtime/platform-vpn-owner.issuer.lease"),
            &platform_owner_lease_record(
                &attempt_id,
                journal.issuer,
                PlatformVpnOwnerLeaseRole::Issuer,
            ),
        )
        .unwrap(),
        PlatformVpnOwnerLeaseObservation::HeldExact
    );
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn cold_begin_does_not_rewrite_a_released_issuer_lease_with_an_old_journal() {
    let root = std::env::temp_dir().join(format!(
        "paws-platform-vpn-cold-begin-owner-{}",
        now_unix_nanos()
    ));
    let journal_path = root.join("runtime/platform-vpn-owner.json");
    let issuer_lease_path = root.join("runtime/platform-vpn-owner.issuer.lease");
    let attempt_id = "old-pending-owner";
    let issuer = current_process_identity().unwrap();
    let issuer_lease = platform_owner::acquire_owner_lease_exact(
        &issuer_lease_path,
        platform_owner_lease_record(
            attempt_id,
            issuer.clone(),
            PlatformVpnOwnerLeaseRole::Issuer,
        ),
    )
    .unwrap();
    platform_owner::create_pending_exact(
        &journal_path,
        PlatformVpnOwnerJournal {
            attempt_id: attempt_id.to_owned(),
            issuer,
            extension: None,
            phase: PlatformVpnOwnerPhase::Pending,
        },
    )
    .unwrap();
    drop(issuer_lease);
    let lease_header_before = std::fs::read(&issuer_lease_path).unwrap();

    let cold = CoreHandle::new_with_profile_root(&root);
    let error = cold.begin_platform_vpn_start().unwrap_err().to_string();
    assert!(
        error.contains("owner journal") && error.contains(attempt_id),
        "{error}"
    );
    assert_eq!(
        std::fs::read(&issuer_lease_path).unwrap(),
        lease_header_before,
        "a new issuer must not hold and rewrite the fixed lease inode while the old journal is observable"
    );
    let _ = std::fs::remove_dir_all(root);
}

#[tokio::test]
async fn cold_ui_recovers_a_dead_pending_issuer_and_fences_its_late_want() {
    let root = std::env::temp_dir().join(format!(
        "paws-platform-vpn-cold-pending-{}",
        now_unix_nanos()
    ));
    let original = CoreHandle::new_with_profile_root(&root);
    let attempt_id = original.begin_platform_vpn_start().unwrap();
    let journal_path = root.join("runtime/platform-vpn-owner.json");
    let JournalRead::Present(journal) = platform_owner::read(&journal_path).unwrap() else {
        panic!("pending owner journal missing");
    };
    assert!(platform_owner::delete_exact(&journal_path, &attempt_id, None).unwrap());
    drop(original);
    let dead_issuer = ProcessIdentity {
        boot_id: journal.issuer.boot_id,
        pid: u32::MAX,
        start_time: 1,
    };
    let dead_issuer_lease = platform_owner::acquire_owner_lease_exact(
        &root.join("runtime/platform-vpn-owner.issuer.lease"),
        platform_owner_lease_record(
            &attempt_id,
            dead_issuer.clone(),
            PlatformVpnOwnerLeaseRole::Issuer,
        ),
    )
    .unwrap();
    platform_owner::create_pending_exact(
        &journal_path,
        PlatformVpnOwnerJournal {
            attempt_id: attempt_id.clone(),
            issuer: dead_issuer,
            extension: None,
            phase: PlatformVpnOwnerPhase::Pending,
        },
    )
    .unwrap();
    drop(dead_issuer_lease);
    let cold = CoreHandle::new_with_profile_root(&root);
    let rejected_before_bind = cold
        .validate_platform_owner_journal_for_want(&attempt_id)
        .unwrap_err()
        .to_string();
    assert!(
        rejected_before_bind.contains("issuer lease")
            && rejected_before_bind.contains("was released"),
        "{rejected_before_bind}"
    );

    let stop_intent = cold.advance_platform_vpn_intent().unwrap();
    assert_eq!(
        cold.claim_current_platform_vpn_stop(stop_intent).unwrap(),
        attempt_id
    );
    assert!(cold
        .recover_platform_vpn_cleanup_after_confirmed_stop(&attempt_id)
        .await
        .unwrap());
    assert_eq!(
        platform_owner::read(&journal_path).unwrap(),
        JournalRead::Missing
    );
    let late_want = cold
        .validate_platform_owner_journal_for_want(&attempt_id)
        .unwrap_err()
        .to_string();
    assert!(late_want.contains("journal is missing"), "{late_want}");
    let _ = std::fs::remove_dir_all(root);
}

#[tokio::test]
async fn cold_ui_recovers_only_the_exact_dead_attached_owner() {
    let root = std::env::temp_dir().join(format!(
        "paws-platform-vpn-cold-attached-{}",
        now_unix_nanos()
    ));
    let journal_path = root.join("runtime/platform-vpn-owner.json");
    let attempt_id = "cold-attached";
    let issuer = current_process_identity().unwrap();
    let dead_extension = ProcessIdentity {
        boot_id: issuer.boot_id.clone(),
        pid: u32::MAX,
        start_time: 1,
    };
    let issuer_lease = platform_owner::acquire_owner_lease_exact(
        &root.join("runtime/platform-vpn-owner.issuer.lease"),
        platform_owner_lease_record(
            attempt_id,
            issuer.clone(),
            PlatformVpnOwnerLeaseRole::Issuer,
        ),
    )
    .unwrap();
    platform_owner::create_pending_exact(
        &journal_path,
        PlatformVpnOwnerJournal {
            attempt_id: attempt_id.to_owned(),
            issuer: issuer.clone(),
            extension: None,
            phase: PlatformVpnOwnerPhase::Pending,
        },
    )
    .unwrap();
    let extension_lease = platform_owner::acquire_owner_lease_exact(
        &root.join("runtime/platform-vpn-owner.extension.lease"),
        platform_owner_lease_record(
            attempt_id,
            dead_extension.clone(),
            PlatformVpnOwnerLeaseRole::Extension,
        ),
    )
    .unwrap();
    platform_owner::upgrade_attached_exact(&journal_path, attempt_id, issuer, dead_extension)
        .unwrap();
    drop(extension_lease);
    drop(issuer_lease);

    let cold = CoreHandle::new_with_profile_root(&root);
    let stop_intent = cold.advance_platform_vpn_intent().unwrap();
    assert_eq!(
        cold.claim_current_platform_vpn_stop(stop_intent).unwrap(),
        attempt_id
    );
    assert!(cold
        .recover_platform_vpn_cleanup_after_confirmed_stop(attempt_id)
        .await
        .unwrap());
    assert_eq!(
        platform_owner::read(&journal_path).unwrap(),
        JournalRead::Missing
    );
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn ordinary_failure_keeps_cleanup_barrier_while_exact_owner_is_alive() {
    let root = std::env::temp_dir().join(format!(
        "paws-platform-vpn-no-watchdog-recovery-{}",
        now_unix_nanos()
    ));
    let core = CoreHandle::new_with_profile_root(&root);
    let attempt_id = core.begin_platform_vpn_start().unwrap();
    core.bind_platform_vpn_start(&attempt_id).unwrap();
    assert!(core
        .fail_platform_vpn_start(&attempt_id, "native failure".to_owned())
        .unwrap());

    let intent_epoch = core.lock_state().unwrap().platform_vpn_intent_epoch;
    assert_eq!(
        core.claim_current_platform_vpn_stop(intent_epoch).unwrap(),
        attempt_id
    );
    let journal_path = root.join("runtime/platform-vpn-owner.json");
    let JournalRead::Present(journal) = platform_owner::read(&journal_path).unwrap() else {
        panic!("attached owner journal missing");
    };
    assert_eq!(
        platform_owner::observe_owner_lease_exact(
            &root.join("runtime/platform-vpn-owner.extension.lease"),
            &platform_owner_lease_record(
                &attempt_id,
                journal.extension.unwrap(),
                PlatformVpnOwnerLeaseRole::Extension,
            ),
        )
        .unwrap(),
        PlatformVpnOwnerLeaseObservation::HeldExact
    );
    assert!(!core.lock_state().unwrap().platform_vpn_cleanup_complete);
    let _ = std::fs::remove_dir_all(root);
}

#[tokio::test]
async fn delivered_unattached_terminal_owner_recovers_only_after_confirmed_stop() {
    let root = std::env::temp_dir().join(format!(
        "paws-platform-vpn-delivered-recovery-{}",
        now_unix_nanos()
    ));
    let core = CoreHandle::new_with_profile_root(&root);
    let attempt_id = core.begin_platform_vpn_start().unwrap();
    assert!(core.cancel_platform_vpn_start(&attempt_id).unwrap());
    {
        let mut state = core.lock_state().unwrap();
        state.platform_start_delivery_observed = true;
        state.platform_extension_attached = false;
        state.platform_remote_state_updated_at = 23;
    }

    let intent_epoch = core.lock_state().unwrap().platform_vpn_intent_epoch;
    assert_eq!(
        core.claim_current_platform_vpn_stop(intent_epoch).unwrap(),
        attempt_id
    );
    assert!(core
        .begin_platform_vpn_os_stop(intent_epoch, &attempt_id)
        .unwrap());
    assert!(core.begin_platform_vpn_start().is_err());
    assert!(core
        .complete_platform_vpn_os_stop(intent_epoch, &attempt_id)
        .unwrap());
    assert!(core
        .recover_platform_vpn_cleanup_after_confirmed_stop(&attempt_id)
        .await
        .unwrap());
    let state = core.lock_state().unwrap();
    assert!(state.platform_vpn_cleanup_complete);
    assert_eq!(
        state.platform_start_outcome,
        PlatformStartOutcome::Cancelled
    );
    assert!(!state.platform_extension_attached);
    drop(state);
    assert!(core.begin_platform_vpn_start().is_ok());
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn delivered_terminal_owner_that_attached_still_requires_extension_cleanup() {
    let root = std::env::temp_dir().join(format!(
        "paws-platform-vpn-delivered-attached-cleanup-{}",
        now_unix_nanos()
    ));
    let core = CoreHandle::new_with_profile_root(&root);
    let attempt_id = core.begin_platform_vpn_start().unwrap();
    core.bind_platform_vpn_start(&attempt_id).unwrap();
    assert!(core.cancel_platform_vpn_start(&attempt_id).unwrap());

    let intent_epoch = core.lock_state().unwrap().platform_vpn_intent_epoch;
    assert_eq!(
        core.claim_current_platform_vpn_stop(intent_epoch).unwrap(),
        attempt_id
    );
    let journal_path = root.join("runtime/platform-vpn-owner.json");
    let JournalRead::Present(journal) = platform_owner::read(&journal_path).unwrap() else {
        panic!("attached owner journal missing");
    };
    assert_eq!(
        platform_owner::observe_owner_lease_exact(
            &root.join("runtime/platform-vpn-owner.extension.lease"),
            &platform_owner_lease_record(
                &attempt_id,
                journal.extension.unwrap(),
                PlatformVpnOwnerLeaseRole::Extension,
            ),
        )
        .unwrap(),
        PlatformVpnOwnerLeaseObservation::HeldExact
    );
    assert!(!core.lock_state().unwrap().platform_vpn_cleanup_complete);
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn cleanup_recovery_requires_exact_owner_death_not_heartbeat_silence() {
    let root = std::env::temp_dir().join(format!(
        "paws-platform-vpn-recovery-progress-{}",
        now_unix_nanos()
    ));
    let core = CoreHandle::new_with_profile_root(&root);
    let attempt_id = "watchdog-progress-owner".to_owned();
    {
        let mut state = core.lock_state().unwrap();
        state.platform_start_attempt_id = attempt_id.clone();
        state.platform_start_outcome = PlatformStartOutcome::Failed;
        state.platform_extension_attached = true;
        state.platform_vpn_cleanup_complete = false;
        state.platform_stop_requested = true;
        state.platform_extension_owner_pid = 42;
        state.platform_extension_owner_start_time = 7;
        state.platform_watchdog_cleanup_recoverable = true;
        assert_eq!(
            platform_cleanup_recovery_proof_with_owner_status(&state, ProcessIdentityStatus::Alive,),
            CleanupRecoveryProof::OwnerAlive
        );
        assert_eq!(
            platform_cleanup_recovery_proof_with_owner_status(
                &state,
                ProcessIdentityStatus::Unknown,
            ),
            CleanupRecoveryProof::OwnerLivenessUnknown
        );
        assert_eq!(
            platform_cleanup_recovery_proof_with_owner_status(&state, ProcessIdentityStatus::Dead,),
            CleanupRecoveryProof::Proven
        );
    }
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn older_platform_frame_does_not_refresh_remote_liveness() {
    let root =
        std::env::temp_dir().join(format!("paws-platform-vpn-old-frame-{}", now_unix_nanos()));
    let core = CoreHandle::new_with_profile_root(&root);
    let mut state = core.lock_state().unwrap();
    state.platform_start_attempt_id = "attempt-current".to_owned();
    state.platform_start_outcome = PlatformStartOutcome::Connected;
    state.platform_vpn_running = true;
    state.platform_remote_state_updated_at = 20;
    let last_seen = Instant::now();
    state.platform_remote_state_seen_at = Some(last_seen);

    core.apply_platform_envelope_locked(
        &mut state,
        true,
        None,
        Some(PlatformVpnState {
            public_controller_addr: None,
            start_attempt_id: "attempt-current".to_owned(),
            start_outcome: PlatformStartOutcome::Connected,
            delivery_observed: true,
            extension_attached: true,
            stop_requested: false,
            extension_owner_pid: 0,
            extension_owner_start_time: 0,
            cleanup_complete: false,
            starting: false,
            running: true,
            network_protected: false,
            network_protect_error: None,
            engine: None,
            app_http_proxy: None,
            controller_endpoint: None,
            connected_at_ms: None,
            updated_at: 19,
        }),
    );

    assert_eq!(state.platform_remote_state_updated_at, 20);
    assert_eq!(state.platform_remote_state_seen_at, Some(last_seen));
    assert!(state.platform_vpn_running);
    drop(state);
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn new_platform_attempt_resets_remote_liveness_revision() {
    let root = std::env::temp_dir().join(format!(
        "paws-platform-vpn-new-attempt-liveness-{}",
        now_unix_nanos()
    ));
    let core = CoreHandle::new_with_profile_root(&root);
    {
        let mut state = core.lock_state().unwrap();
        state.platform_start_attempt_id = "finished-attempt".to_owned();
        state.platform_start_outcome = PlatformStartOutcome::Failed;
        state.platform_vpn_cleanup_complete = true;
        state.platform_remote_state_updated_at = u128::MAX;
        state.platform_remote_state_seen_at = Some(Instant::now());
        state.platform_remote_stale_since = Some(Instant::now());
    }

    core.begin_platform_vpn_start().unwrap();

    let state = core.lock_state().unwrap();
    assert_eq!(state.platform_remote_state_updated_at, 0);
    assert!(state.platform_remote_state_seen_at.is_none());
    assert!(state.platform_remote_stale_since.is_none());
    drop(state);
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn live_platform_frame_cannot_ack_connection_cleanup() {
    let root = std::env::temp_dir().join(format!(
        "paws-platform-vpn-live-cleanup-{}",
        now_unix_nanos()
    ));
    let core = CoreHandle::new_with_profile_root(&root);
    let mut state = core.lock_state().unwrap();
    state.platform_start_attempt_id = "attempt-live".to_owned();
    state.platform_start_outcome = PlatformStartOutcome::Pending;
    state.platform_extension_attached = true;

    core.apply_platform_envelope_locked(
        &mut state,
        true,
        None,
        Some(PlatformVpnState {
            public_controller_addr: None,
            start_attempt_id: "attempt-live".to_owned(),
            start_outcome: PlatformStartOutcome::Connected,
            delivery_observed: true,
            extension_attached: true,
            stop_requested: false,
            extension_owner_pid: 0,
            extension_owner_start_time: 0,
            cleanup_complete: true,
            starting: false,
            running: true,
            network_protected: true,
            network_protect_error: None,
            engine: None,
            app_http_proxy: None,
            controller_endpoint: None,
            connected_at_ms: None,
            updated_at: 1,
        }),
    );

    assert_eq!(
        state.platform_start_outcome,
        PlatformStartOutcome::Connected
    );
    assert!(state.platform_vpn_running);
    assert!(!state.platform_vpn_cleanup_complete);
    drop(state);
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn platform_want_validation_rejects_idle_owner_frame() {
    let envelope = platform_ipc::PlatformEnvelope {
        state: Some(PlatformVpnState {
            public_controller_addr: None,
            start_attempt_id: "attempt-idle".to_owned(),
            start_outcome: PlatformStartOutcome::Idle,
            ..PlatformVpnState::default()
        }),
        ..platform_ipc::PlatformEnvelope::default()
    };

    assert!(validate_platform_start_envelope(&envelope, "attempt-idle").is_err());
    assert!(validate_platform_start_envelope(&envelope, "").is_err());
}

#[test]
fn terminal_platform_attempt_cannot_be_revived_by_a_late_running_frame() {
    let root =
        std::env::temp_dir().join(format!("paws-platform-vpn-terminal-{}", now_unix_nanos()));
    let core = CoreHandle::new_with_profile_root(&root);
    {
        let mut state = core.lock_state().unwrap();
        state.platform_start_attempt_id = "attempt-terminal".to_owned();
        state.platform_start_outcome = PlatformStartOutcome::Failed;
        state.platform_vpn_running = false;
        core.apply_platform_envelope_locked(
            &mut state,
            true,
            None,
            Some(PlatformVpnState {
                public_controller_addr: None,
                start_attempt_id: "attempt-terminal".to_owned(),
                start_outcome: PlatformStartOutcome::Connected,
                delivery_observed: true,
                extension_attached: true,
                stop_requested: false,
                extension_owner_pid: 0,
                extension_owner_start_time: 0,
                cleanup_complete: false,
                starting: false,
                running: true,
                network_protected: true,
                network_protect_error: None,
                engine: None,
                app_http_proxy: None,
                controller_endpoint: None,
                connected_at_ms: None,
                updated_at: 1,
            }),
        );
        assert_eq!(state.platform_start_outcome, PlatformStartOutcome::Failed);
        assert!(!state.platform_vpn_running);
        assert!(!state.platform_network_protected);
    }
    let _ = std::fs::remove_dir_all(root);
}

#[tokio::test]
async fn platform_start_completes_only_on_matching_connected_terminal() {
    let root =
        std::env::temp_dir().join(format!("paws-platform-vpn-connected-{}", now_unix_nanos()));
    let core = CoreHandle::new_with_profile_root(&root);
    let attempt_id = core.begin_platform_vpn_start().unwrap();

    assert!(!core
        .fail_platform_vpn_start("older-attempt", "late rejection".to_owned())
        .unwrap());
    core.set_platform_vpn_running(true).unwrap();

    assert_eq!(
        core.await_platform_vpn_start(&attempt_id).await.unwrap(),
        PlatformStartOutcome::Connected
    );
    assert!(!core
        .fail_platform_vpn_start(&attempt_id, "late rejection".to_owned())
        .unwrap());
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn terminal_delivery_acknowledges_only_the_exact_terminal_attempt() {
    let mut cancelled = PlatformVpnState {
        start_attempt_id: "attempt-a".to_owned(),
        start_outcome: PlatformStartOutcome::Cancelled,
        extension_attached: true,
        cleanup_complete: false,
        starting: true,
        running: true,
        network_protected: true,
        updated_at: 1,
        ..PlatformVpnState::default()
    };

    assert!(acknowledge_terminal_delivery_state(
        &mut cancelled,
        "attempt-a"
    ));
    assert_eq!(cancelled.start_attempt_id, "attempt-a");
    assert_eq!(cancelled.start_outcome, PlatformStartOutcome::Cancelled);
    assert!(cancelled.delivery_observed);
    assert!(!cancelled.extension_attached);
    assert!(!cancelled.cleanup_complete);
    assert!(!cancelled.starting);
    assert!(!cancelled.running);
    assert!(!cancelled.network_protected);

    let mut new_owner = PlatformVpnState {
        start_attempt_id: "attempt-b".to_owned(),
        start_outcome: PlatformStartOutcome::Pending,
        starting: true,
        updated_at: 9,
        ..PlatformVpnState::default()
    };
    let before = new_owner.clone();
    assert!(!acknowledge_terminal_delivery_state(
        &mut new_owner,
        "attempt-a"
    ));
    assert_eq!(new_owner.start_attempt_id, before.start_attempt_id);
    assert_eq!(new_owner.start_outcome, before.start_outcome);
    assert_eq!(new_owner.delivery_observed, before.delivery_observed);
    assert_eq!(new_owner.starting, before.starting);
    assert_eq!(new_owner.updated_at, before.updated_at);
}

#[tokio::test]
async fn platform_start_failure_is_exactly_once() {
    let root = std::env::temp_dir().join(format!("paws-platform-vpn-failed-{}", now_unix_nanos()));
    let core = CoreHandle::new_with_profile_root(&root);
    let attempt_id = core.begin_platform_vpn_start().unwrap();

    assert!(core
        .fail_platform_vpn_start(&attempt_id, "system rejected".to_owned())
        .unwrap());
    assert!(!core.cancel_platform_vpn_start(&attempt_id).unwrap());
    let error = core
        .await_platform_vpn_start(&attempt_id)
        .await
        .unwrap_err();
    assert!(error.to_string().contains("system rejected"));
    let _ = std::fs::remove_dir_all(root);
}

#[tokio::test]
async fn platform_stop_waits_for_exact_connection_cleanup_ack() {
    let root = std::env::temp_dir().join(format!("paws-platform-vpn-cleanup-{}", now_unix_nanos()));
    let core = Arc::new(CoreHandle::new_with_profile_root(&root));
    let attempt_id = core.begin_platform_vpn_start().unwrap();
    core.bind_platform_vpn_start(&attempt_id).unwrap();
    assert!(core.cancel_platform_vpn_start(&attempt_id).unwrap());

    let journal_path = root.join("runtime/platform-vpn-owner.json");
    let journal = match platform_owner::read(&journal_path).unwrap() {
        JournalRead::Present(journal) => journal,
        JournalRead::Missing => panic!("attached owner journal is missing"),
    };
    let current_owner = journal.extension.clone().unwrap();
    let mut foreign_boot_owner = current_owner.clone();
    foreign_boot_owner.boot_id.push_str("-foreign");
    platform_owner::rebind_attached_exact(
        &journal_path,
        &attempt_id,
        journal.issuer.clone(),
        current_owner.clone(),
        foreign_boot_owner.clone(),
    )
    .unwrap();
    assert!(core
        .complete_platform_vpn_cleanup(&attempt_id)
        .unwrap_err()
        .to_string()
        .contains("does not match the Extension acknowledging cleanup"));
    assert!(matches!(
        platform_owner::read(&journal_path).unwrap(),
        JournalRead::Present(PlatformVpnOwnerJournal {
            extension: Some(extension),
            ..
        }) if extension == foreign_boot_owner
    ));
    platform_owner::rebind_attached_exact(
        &journal_path,
        &attempt_id,
        journal.issuer,
        foreign_boot_owner,
        current_owner,
    )
    .unwrap();

    assert!(
        tokio::time::timeout(
            Duration::from_millis(20),
            core.await_platform_vpn_stop(&attempt_id),
        )
        .await
        .is_err(),
        "native terminal state must not stand in for VpnConnection.destroy"
    );
    assert!(core
        .begin_platform_vpn_start()
        .unwrap_err()
        .to_string()
        .contains("cleanup is still pending"));

    let wait_core = Arc::clone(&core);
    let wait_attempt = attempt_id.clone();
    let waiter =
        tokio::spawn(async move { wait_core.await_platform_vpn_stop(&wait_attempt).await });
    tokio::task::yield_now().await;
    assert!(core.complete_platform_vpn_cleanup(&attempt_id).unwrap());
    assert!(tokio::time::timeout(Duration::from_millis(100), waiter)
        .await
        .expect("cleanup acknowledgement did not wake the waiter")
        .unwrap()
        .unwrap());
    assert_eq!(
        platform_owner::read(&journal_path).unwrap(),
        JournalRead::Missing
    );
    assert!(core.begin_platform_vpn_start().is_ok());
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn attempt_scoped_callbacks_reject_stale_and_post_terminal_updates() {
    let root = std::env::temp_dir().join(format!(
        "paws-platform-vpn-attempt-callbacks-{}",
        now_unix_nanos()
    ));
    let core = CoreHandle::new_with_profile_root(&root);
    let attempt_id = core.begin_platform_vpn_start().unwrap();

    assert!(!core
        .set_platform_vpn_starting_for_attempt("stale-attempt", true)
        .unwrap());
    assert!(!core
        .set_platform_vpn_starting_for_attempt(&attempt_id, true)
        .unwrap());
    core.bind_platform_vpn_start(&attempt_id).unwrap();
    assert!(core
        .set_platform_vpn_failed_for_attempt(&attempt_id, "native failed".to_owned())
        .unwrap());
    assert!(!core
        .set_platform_vpn_starting_for_attempt(&attempt_id, true)
        .unwrap());
    assert!(!core
        .set_platform_network_protected_for_attempt(&attempt_id, true, None)
        .unwrap());

    let state = core.lock_state().unwrap();
    assert_eq!(state.platform_start_outcome, PlatformStartOutcome::Failed);
    assert!(!state.platform_vpn_running);
    assert_eq!(
        state.platform_network_protect_error.as_deref(),
        Some("native failed")
    );
    drop(state);
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn connected_attempt_cannot_regress_to_starting() {
    let root = std::env::temp_dir().join(format!(
        "paws-platform-vpn-connected-callback-{}",
        now_unix_nanos()
    ));
    let core = CoreHandle::new_with_profile_root(&root);
    let attempt_id = core.begin_platform_vpn_start().unwrap();
    core.bind_platform_vpn_start(&attempt_id).unwrap();
    core.set_platform_vpn_running(true).unwrap();

    assert!(!core
        .set_platform_vpn_starting_for_attempt(&attempt_id, true)
        .unwrap());
    let state = core.lock_state().unwrap();
    assert_eq!(
        state.platform_start_outcome,
        PlatformStartOutcome::Connected
    );
    assert!(state.platform_vpn_running);
    assert!(!state.platform_vpn_starting);
    drop(state);
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn bound_pending_attempt_reports_starting_before_the_native_worker_exists() {
    let root = std::env::temp_dir().join(format!(
        "paws-platform-vpn-bound-before-native-{}",
        now_unix_nanos()
    ));
    let core = CoreHandle::new_with_profile_root(&root);
    let attempt_id = core.begin_platform_vpn_start().unwrap();
    core.bind_platform_vpn_start(&attempt_id).unwrap();

    assert_eq!(core.vpn.lifecycle(), NativeVpnLifecycle::Stopped);
    assert_eq!(core.extension_tick(&attempt_id).unwrap(), "starting");
    let state = core.lock_state().unwrap();
    assert_eq!(state.platform_start_outcome, PlatformStartOutcome::Pending);
    assert!(state.platform_vpn_starting);
    assert!(!state.platform_vpn_running);
    drop(state);
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn fresh_extension_process_can_recover_the_same_connected_attempt() {
    let root = std::env::temp_dir().join(format!(
        "paws-platform-vpn-process-recovery-{}",
        now_unix_nanos()
    ));
    let core = CoreHandle::new_with_profile_root(&root);
    let attempt_id = core.begin_platform_vpn_start().unwrap();
    core.bind_platform_vpn_start(&attempt_id).unwrap();
    core.set_platform_vpn_running(true).unwrap();
    assert!(!core.vpn.is_running());

    core.bind_platform_vpn_start(&attempt_id).unwrap();

    let state = core.lock_state().unwrap();
    assert_eq!(state.platform_start_outcome, PlatformStartOutcome::Pending);
    assert!(state.platform_vpn_starting);
    assert!(!state.platform_vpn_running);
    assert!(!state.platform_vpn_cleanup_complete);
    drop(state);
    assert!(core
        .set_platform_vpn_starting_for_attempt(&attempt_id, true)
        .unwrap());
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn heartbeat_does_not_observe_a_transient_native_restart_state() {
    let root = std::env::temp_dir().join(format!(
        "paws-platform-vpn-heartbeat-operation-{}",
        now_unix_nanos()
    ));
    let core = CoreHandle::new_with_profile_root(&root);
    let attempt_id = core.begin_platform_vpn_start().unwrap();
    core.bind_platform_vpn_start(&attempt_id).unwrap();
    core.set_platform_vpn_running(true).unwrap();

    let _operation_guard = core.vpn_operation_lock.try_lock().unwrap();
    assert_eq!(core.extension_tick(&attempt_id).unwrap(), "connected");
    let state = core.lock_state().unwrap();
    assert_eq!(
        state.platform_start_outcome,
        PlatformStartOutcome::Connected
    );
    assert!(state.platform_vpn_running);
    drop(state);
    drop(_operation_guard);
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn system_rejection_only_fails_before_extension_attachment() {
    let root =
        std::env::temp_dir().join(format!("paws-platform-vpn-attachment-{}", now_unix_nanos()));
    let core = CoreHandle::new_with_profile_root(&root);
    let unattached = core.begin_platform_vpn_start().unwrap();
    assert!(core
        .fail_unattached_platform_vpn_start(&unattached, "system rejected".to_owned())
        .unwrap());

    let attached = core.begin_platform_vpn_start().unwrap();
    core.bind_platform_vpn_start(&attached).unwrap();
    assert!(!core
        .fail_unattached_platform_vpn_start(&attached, "late system rejection".to_owned())
        .unwrap());
    core.set_platform_vpn_running(true).unwrap();
    assert!(!core
        .fail_unattached_platform_vpn_start(&attached, "late timeout".to_owned())
        .unwrap());
    let _ = std::fs::remove_dir_all(root);
}

#[tokio::test]
async fn platform_start_deadline_produces_one_failed_terminal() {
    let root =
        std::env::temp_dir().join(format!("paws-platform-vpn-deadline-{}", now_unix_nanos()));
    let core = CoreHandle::new_with_profile_root(&root);
    let attempt_id = core.begin_platform_vpn_start().unwrap();

    let error = core
        .await_platform_vpn_start_with_deadline(&attempt_id, Duration::from_millis(10))
        .await
        .unwrap_err();
    assert!(error.to_string().contains("startup deadline"));
    assert!(!core
        .fail_platform_vpn_start(&attempt_id, "late failure".to_owned())
        .unwrap());
    assert!(!core.cancel_platform_vpn_start(&attempt_id).unwrap());
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn vpn_lifecycle_derives_service_state_from_engine_vpn_and_protect_status() {
    assert_eq!(
        vpn_lifecycle(false, false, false, false, false, None),
        VpnLifecycle::Stopped
    );
    assert_eq!(
        vpn_lifecycle(true, false, false, false, false, None),
        VpnLifecycle::EngineLoaded
    );
    assert_eq!(
        vpn_lifecycle(true, true, false, false, false, None),
        VpnLifecycle::Starting
    );
    assert_eq!(
        vpn_lifecycle(true, false, true, false, true, None),
        VpnLifecycle::Connected
    );
    assert_eq!(
        vpn_lifecycle(true, false, true, false, false, Some("denied")),
        VpnLifecycle::ProtectFailed
    );
    assert_eq!(
        vpn_lifecycle(true, false, false, false, false, Some("denied")),
        VpnLifecycle::Failed
    );
}

#[tokio::test]
async fn meow_crate_feature_matrix_loads_reference_client_protocols() {
    let yaml = r#"
mixed-port: 7890
external-controller: 127.0.0.1:0
proxies:
  - name: SS
    type: ss
    server: 127.0.0.1
    port: 8388
    cipher: aes-128-gcm
    password: test-password
  - name: Trojan
    type: trojan
    server: 127.0.0.1
    port: 443
    password: test-password
    skip-cert-verify: true
  - name: VLESS
    type: vless
    server: 127.0.0.1
    port: 443
    uuid: 00000000-0000-0000-0000-000000000001
  - name: VLESS H2Mux
    type: vless
    server: 127.0.0.1
    port: 443
    uuid: 00000000-0000-0000-0000-000000000002
    smux:
      enabled: true
      protocol: h2mux
  - name: VLESS Yamux
    type: vless
    server: 127.0.0.1
    port: 443
    uuid: 00000000-0000-0000-0000-000000000003
    smux:
      enabled: true
      protocol: yamux
  - name: VLESS MuxCool
    type: vless
    server: 127.0.0.1
    port: 443
    uuid: 00000000-0000-0000-0000-000000000004
    smux:
      enabled: true
      protocol: muxcool
  - name: AnyTLS
    type: anytls
    server: 127.0.0.1
    port: 443
    password: test-password
    skip-cert-verify: true
  - name: VMess
    type: vmess
    server: 127.0.0.1
    port: 443
    uuid: b831381d-6324-4d53-ad4f-8cda48b30811
    cipher: auto
  - name: Snell
    type: snell
    server: 127.0.0.1
    port: 8388
    psk: test-password
    version: 4
  - name: Hysteria2
    type: hysteria2
    server: 127.0.0.1
    port: 443
    password: test-password
    skip-cert-verify: true
  - name: HTTP
    type: http
    server: 127.0.0.1
    port: 8080
  - name: SOCKS5
    type: socks5
    server: 127.0.0.1
    port: 1080
proxy-groups:
  - name: Proxy
    type: select
    proxies: [SS, Trojan, VLESS, VLESS H2Mux, VLESS Yamux, VLESS MuxCool, AnyTLS, VMess, Snell, Hysteria2, HTTP, SOCKS5, DIRECT]
rules:
  - MATCH,Proxy
"#;
    let config = load_meow_config(yaml).await.unwrap();
    for proxy in [
        "SS",
        "Trojan",
        "VLESS",
        "VLESS H2Mux",
        "VLESS Yamux",
        "VLESS MuxCool",
        "AnyTLS",
        "VMess",
        "Snell",
        "Hysteria2",
        "HTTP",
        "SOCKS5",
    ] {
        assert!(
            config.proxies.contains_key(proxy),
            "meow config omitted enabled proxy type {proxy}"
        );
    }
}

#[test]
fn snapshot_includes_runtime_tracing_logs() {
    let _guard = TEST_LOG_LOCK.lock().unwrap();
    let root = std::env::temp_dir().join(format!("paws-runtime-log-test-{}", now_unix_nanos()));
    let core = CoreHandle::new_with_profile_root(&root);
    let message = format!(
        "paws runtime log test {}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    );

    tracing::warn!(target: "paws_core_test", "{}", message);

    core.refresh_telemetry().unwrap();
    let snapshot = core.snapshot().unwrap();
    assert!(snapshot
        .logs
        .iter()
        .any(|log| log.level == "warning" && log.message.contains(&message)));
    let _ = fs::remove_dir_all(root);
}

#[test]
fn runtime_log_page_excludes_ui_framework_targets() {
    let _guard = TEST_LOG_LOCK.lock().unwrap();
    let root = std::env::temp_dir().join(format!("paws-runtime-filter-test-{}", now_unix_nanos()));
    let core = CoreHandle::new_with_profile_root(&root);
    let message = format!("UI framework log {}", now_unix_nanos());

    tracing::warn!(target: "nsh::renderer", "{}", message);

    assert!(!core
        .snapshot()
        .unwrap()
        .logs
        .iter()
        .any(|log| log.message.contains(&message)));
    assert!(is_vpn_log_target("paws_vpn::tun"));
    assert!(is_vpn_log_target("meow_tunnel::dispatcher"));
    assert!(!is_vpn_log_target("nsh::renderer"));
    let _ = fs::remove_dir_all(root);
}

#[test]
fn clear_logs_removes_state_and_runtime_logs() {
    let _guard = TEST_LOG_LOCK.lock().unwrap();
    let root = std::env::temp_dir().join(format!("paws-clear-log-test-{}", now_unix_nanos()));
    let core = CoreHandle::new_with_profile_root(&root);
    {
        let mut state = core.lock_state().unwrap();
        state.logs.push(warning_log("state log to clear"));
    }
    tracing::warn!(target: "paws_core_test", "runtime log to clear");
    let before = core.telemetry_projection().unwrap();
    assert!(!before.logs.is_empty());

    core.clear_logs().unwrap();

    let after = core.telemetry_projection().unwrap();
    assert!(after.logs.is_empty());
    assert!(after.revisions.telemetry_revision > before.revisions.telemetry_revision);
    let _ = fs::remove_dir_all(root);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn reload_loads_engine_without_marking_vpn_connected() {
    let root = std::env::temp_dir().join(format!(
        "paws-core-reload-state-test-{}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let core = CoreHandle::new_with_profile_root(root);
    let profile_id = core
        .import_profile_from_content(
            "Direct",
            "test",
            &paws_profile::default_runtime_yaml(),
            None,
        )
        .await
        .unwrap();

    core.reload_config(&profile_id).await.unwrap();
    let snapshot = core.snapshot().unwrap();
    assert!(snapshot.engine_loaded);
    assert!(snapshot.running);
    assert!(!snapshot.vpn_running);
    assert!(!snapshot.rules.is_empty());
    assert!(snapshot
        .rules
        .iter()
        .any(|rule| rule.source == "profile-yaml" && rule.enabled));
    assert_eq!(snapshot.profiles[0].rule_count, snapshot.rules.len());
}

#[tokio::test]
async fn reloading_the_same_profile_does_not_advance_config_revision() {
    let root = std::env::temp_dir().join(format!(
        "paws-core-reload-domain-revision-test-{}",
        now_unix_nanos()
    ));
    let core = CoreHandle::new_with_profile_root(&root);
    let profile_id = core
        .import_profile_from_content(
            "Revision domains",
            "test",
            &paws_profile::default_runtime_yaml(),
            None,
        )
        .await
        .unwrap();
    let before = core.runtime_status_projection().unwrap().revisions;

    core.reload_config(&profile_id).await.unwrap();

    let after = core.runtime_status_projection().unwrap().revisions;
    assert_eq!(after.config_revision, before.config_revision);
    assert!(after.status_revision > before.status_revision);
    assert!(after.resource_revision > before.resource_revision);
    let _ = std::fs::remove_dir_all(root);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn manual_activity_rules_persist_and_hot_update_the_existing_tunnel() {
    let root =
        std::env::temp_dir().join(format!("paws-core-manual-rule-test-{}", now_unix_nanos()));
    let core = CoreHandle::new_with_profile_root(root.clone());
    let profile_id = core
        .import_profile_from_content(
            "Manual rule",
            "test",
            &paws_profile::default_runtime_yaml(),
            None,
        )
        .await
        .unwrap();
    core.reload_config(&profile_id).await.unwrap();
    let original_inner = {
        let state = core.lock_state().unwrap();
        Arc::clone(state.tunnel.as_ref().unwrap().inner())
    };

    let added = core
        .apply_manual_rule_checked(
            &profile_id,
            core.snapshot().unwrap().config_revision,
            &ManualRuleSpec {
                match_kind: paws_model::ManualRuleMatchKind::Domain,
                value: "API.Example.COM.".to_owned(),
                target: "Proxy".to_owned(),
            },
        )
        .await
        .unwrap();
    assert_eq!(
        added.mutation.kind,
        paws_model::ManualRuleMutationKind::Added
    );
    assert_eq!(added.mutation.line, "DOMAIN,api.example.com,Proxy");
    assert!(added.live_updated);
    assert!(added.rule_mode_active);

    let updated = core
        .apply_manual_rule_checked(
            &profile_id,
            core.snapshot().unwrap().config_revision,
            &ManualRuleSpec {
                match_kind: paws_model::ManualRuleMatchKind::Domain,
                value: "api.example.com".to_owned(),
                target: "DIRECT".to_owned(),
            },
        )
        .await
        .unwrap();
    assert_eq!(updated.mutation.rule_id, added.mutation.rule_id);
    assert_eq!(
        updated.mutation.kind,
        paws_model::ManualRuleMutationKind::Updated
    );

    let snapshot = core.snapshot().unwrap();
    let matching = snapshot
        .rules
        .iter()
        .filter(|rule| rule.line.starts_with("DOMAIN,api.example.com,"))
        .collect::<Vec<_>>();
    assert_eq!(matching.len(), 1);
    assert_eq!(matching[0].line, "DOMAIN,api.example.com,DIRECT");
    let current_inner = {
        let state = core.lock_state().unwrap();
        Arc::clone(state.tunnel.as_ref().unwrap().inner())
    };
    assert!(Arc::ptr_eq(&original_inner, &current_inner));

    let reopened = ProfileStore::open(&root).unwrap();
    assert!(reopened
        .rules_for_profile(&profile_id)
        .iter()
        .any(|rule| rule.line == "DOMAIN,api.example.com,DIRECT"));
    let _ = std::fs::remove_dir_all(root);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn vpn_prepare_reuses_an_already_loaded_tunnel() {
    let root = std::env::temp_dir().join(format!(
        "paws-core-vpn-prepare-test-{}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let core = Arc::new(CoreHandle::new_with_profile_root(root));
    core.import_profile_from_content(
        "Direct",
        "test",
        &paws_profile::default_runtime_yaml(),
        None,
    )
    .await
    .unwrap();

    let (first_prepare, second_prepare) =
        tokio::join!(core.prepare_active_vpn(), core.prepare_active_vpn(),);
    assert_ne!(first_prepare.unwrap(), second_prepare.unwrap());
    let reloads_after_cold_prepare = core
        .snapshot()
        .unwrap()
        .logs
        .iter()
        .filter(|log| log.message.starts_with("config reloaded from profile"))
        .count();

    assert!(!core.prepare_active_vpn().await.unwrap());
    let reloads_after_warm_prepare = core
        .snapshot()
        .unwrap()
        .logs
        .iter()
        .filter(|log| log.message.starts_with("config reloaded from profile"))
        .count();
    assert_eq!(reloads_after_warm_prepare, reloads_after_cold_prepare);
    assert_eq!(reloads_after_cold_prepare, 1);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn cold_vpn_config_failure_is_recorded_before_controller_start_and_can_retry() {
    let root = std::env::temp_dir().join(format!("paws-startup-error-test-{}", now_unix_nanos()));
    let good = without_geodata_policy(&paws_profile::default_runtime_yaml());
    let core = CoreHandle::new_with_profile_root(&root);
    let id = core
        .import_profile_from_content("Startup", "test", &good, None)
        .await
        .unwrap();
    // Simulate a persisted config becoming invalid between VPN sessions.
    core.lock_state()
        .unwrap()
        .profiles
        .update_profile_content(
            &id,
            r#"
strict: true
proxies:
  - name: Broken
    type: vless
    server: localhost
    port: 443
    uuid: invalid-private-uuid
rules: [MATCH,Broken]
"#
            .to_owned(),
        )
        .unwrap();
    drop(core);
    let core = CoreHandle::new_with_profile_root(&root);
    core.set_log_recording_enabled(true).unwrap();
    let error = core.prepare_active_vpn().await.unwrap_err().to_string();
    assert!(error.contains("meow config load failed"), "{error}");
    assert!(!error.contains("invalid-private-uuid"), "{error}");
    let snapshot = core.snapshot().unwrap();
    assert!(!snapshot.engine_loaded);
    assert!(!snapshot.controller_running);
    let entry = snapshot
        .logs
        .iter()
        .find(|log| log.level == "error" && log.message.contains("config reload failed"))
        .expect("startup error in app log");
    assert!(entry.message.contains(&id));
    assert!(entry.message.contains(&format!("meow {MEOW_RS_VERSION}")));
    assert!(entry.message.contains(&error));
    let status = core.log_recording_status().unwrap();
    assert!(status.archives.iter().any(|archive| core
        .read_log_archive(&archive.file_name)
        .unwrap()
        .contains(&entry.message)));
    core.lock_state()
        .unwrap()
        .profiles
        .update_profile_content(&id, good)
        .unwrap();
    assert!(core.prepare_active_vpn().await.unwrap());
    assert!(core.snapshot().unwrap().engine_loaded);
    drop(core);
    let _ = fs::remove_dir_all(root);
}

#[tokio::test]
async fn config_validation_failure_is_recorded_before_a_vpn_transaction() {
    let _guard = TEST_LOG_LOCK.lock().unwrap();
    let root =
        std::env::temp_dir().join(format!("paws-validation-error-test-{}", now_unix_nanos()));
    let core = CoreHandle::new_with_profile_root(&root);
    core.set_log_recording_enabled(true).unwrap();
    let invalid = "strict: true\nproxies:\n  - name: Invalid\n    type: vless\n    server: localhost\n    port: 443\n    uuid: private-invalid-uuid\nrules:\n  - MATCH,Invalid\n";
    let prepared = core
        .prepare_profile_import_from_content("Invalid", "test", invalid, None)
        .await
        .unwrap();
    assert_eq!(
        prepared.name, "Invalid",
        "common import only validates the shared schema"
    );
    let error = match load_meow_config(invalid).await {
        Ok(_) => panic!("actual Meow Runtime accepted an invalid UUID"),
        Err(error) => error,
    };
    core.refresh_telemetry().unwrap();
    let snapshot = core.snapshot().unwrap();
    assert!(!snapshot.vpn_running);
    assert!(!error.to_string().contains("private-invalid-uuid"));
    let entry = snapshot
        .logs
        .iter()
        .find(|entry| {
            entry.level == "error" && entry.message.contains("configuration load rejected")
        })
        .expect("validation error must reach application logs before any VPN transaction");
    assert!(entry.message.contains(&format!("meow {MEOW_RS_VERSION}")));
    assert!(entry.message.contains("invalid uuid"));
    assert!(!entry.message.contains("private-invalid-uuid"));
    assert!(core
        .log_recording_status()
        .unwrap()
        .archives
        .iter()
        .any(|archive| {
            core.read_log_archive(&archive.file_name)
                .unwrap()
                .contains(&entry.message)
        }));
    drop(core);
    let _ = fs::remove_dir_all(root);
}

#[test]
fn config_failure_diagnostics_keep_causes_and_redact_provider_credentials() {
    let yaml = r#"
secret: controller-private-token
proxies:
  - password: node-private-password
    uuid: node-private-uuid
proxy-providers:
  Remote:
    url: https://user:pass@subscription.example/private/path?token=subscription-private-token
"#;
    let message = "provider Remote: fetch https://user:pass@subscription.example/private/path?token=subscription-private-token failed: DNS timeout; password node-private-password; UUID node-private-uuid; secret controller-private-token";
    let safe = config_error_message(yaml, message);
    assert!(safe.contains("provider Remote"));
    assert!(safe.contains("DNS timeout"));
    assert!(safe.contains("https://subscription.example/[redacted]"));
    for secret in [
        "user:pass",
        "/private/path",
        "subscription-private-token",
        "node-private-password",
        "node-private-uuid",
        "controller-private-token",
    ] {
        assert!(!safe.contains(secret), "{safe}");
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn dialer_proxy_registry_survives_config_install_and_reload() {
    let root = std::env::temp_dir().join(format!("paws-dialer-registry-test-{}", now_unix_nanos()));
    let core = CoreHandle::new_with_profile_root(&root);
    let echo = spawn_tcp_echo_server().await;
    let front = spawn_http_connect_proxy(None).await;
    let chained = spawn_http_connect_proxy(None).await;
    let yaml = format!(
        r#"
proxies:
  - name: Front
    type: http
    server: 127.0.0.1
    port: {}
  - name: Chained
    type: http
    server: 127.0.0.1
    port: {}
    dialer-proxy: Front
rules: ['MATCH,Chained']
"#,
        front.port(),
        chained.port()
    );
    let id = core
        .import_profile_from_content("Chain", "test", &yaml, None)
        .await
        .unwrap();
    without_test_geodata(&core, &id);
    for _ in 0..2 {
        core.reload_config(&id).await.unwrap();
        assert_eq!(
            core.test_proxy_echo(
                "Chained",
                &format!("http://{echo}"),
                "chain-registry",
                Some(1000)
            )
            .await
            .unwrap(),
            "chain-registry"
        );
    }
    drop(core);
    let _ = fs::remove_dir_all(root);
}

#[tokio::test]
async fn rule_lookup_skips_pass_targets_like_engine_dispatch() {
    let root = std::env::temp_dir().join(format!("paws-rule-pass-test-{}", now_unix_nanos()));
    let core = CoreHandle::new_with_profile_root(&root);
    let id = core
        .import_profile_from_content(
            "Pass",
            "test",
            "rules:\n  - DOMAIN,pass.example,PASS\n  - MATCH,DIRECT\n",
            None,
        )
        .await
        .unwrap();
    core.reload_config(&id).await.unwrap();
    let matched = core.lookup_rule("pass.example").await.unwrap();
    assert!(matched.matched);
    assert_eq!(matched.target, "DIRECT");
    assert_eq!(matched.rule_type.as_deref(), Some("MATCH"));
    drop(core);
    let _ = fs::remove_dir_all(root);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn runtime_ui_cache_populates_cold_snapshot_before_reload() {
    let root = std::env::temp_dir().join(format!("paws-core-ui-cache-test-{}", now_unix_nanos()));
    let core = CoreHandle::new_with_profile_root(&root);
    let profile_id = core
        .import_profile_from_content(
            "Cached dashboard",
            "test",
            &paws_profile::default_runtime_yaml(),
            None,
        )
        .await
        .unwrap();
    core.reload_config(&profile_id).await.unwrap();
    let loaded = core.snapshot().unwrap();
    assert!(loaded.engine_loaded);
    assert!(!loaded.proxy_groups.is_empty());
    // The UI cache persist is best-effort on a background thread (see
    // persist_runtime_ui_cache_best_effort); wait a bounded window for it.
    let cache_file = root.join(RUNTIME_UI_CACHE_FILE);
    for _ in 0..100 {
        if cache_file.is_file() {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    assert!(cache_file.is_file());
    drop(core);

    let cold_core = CoreHandle::new_with_profile_root(&root);
    let cold = cold_core.snapshot().unwrap();
    assert!(!cold.engine_loaded);
    assert_eq!(cold.active_profile.as_deref(), Some(profile_id.as_str()));
    assert_eq!(cold.proxy_groups.len(), loaded.proxy_groups.len());
    assert_eq!(cold.proxy_groups[0].name, loaded.proxy_groups[0].name);

    cold_core.select_proxy("Proxy", "DIRECT").await.unwrap();
    let selected = cold_core.snapshot().unwrap();
    assert!(selected.engine_loaded);
    assert_eq!(
        selected
            .proxy_groups
            .iter()
            .find(|group| group.name == "Proxy")
            .and_then(|group| group.selected.as_deref()),
        Some("DIRECT")
    );
    assert!(!cold_core.prepare_active_vpn().await.unwrap());
    let _ = std::fs::remove_dir_all(root);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn runtime_ui_cache_writer_keeps_the_latest_selection() {
    let root = std::env::temp_dir().join(format!(
        "paws-core-ui-cache-writer-test-{}",
        now_unix_nanos()
    ));
    let core = CoreHandle::new_with_profile_root(&root);
    let profile_id = core
        .import_profile_from_content(
            "Cache writer",
            "test",
            &paws_profile::default_runtime_yaml(),
            None,
        )
        .await
        .unwrap();
    core.reload_config(&profile_id).await.unwrap();
    {
        let mut state = core.lock_state().unwrap();
        state
            .proxy_groups
            .iter_mut()
            .find(|group| group.name == "Proxy")
            .unwrap()
            .selected = Some("older".to_owned());
        persist_runtime_ui_cache_best_effort(&mut state);
        state
            .proxy_groups
            .iter_mut()
            .find(|group| group.name == "Proxy")
            .unwrap()
            .selected = Some("latest".to_owned());
        persist_runtime_ui_cache_best_effort(&mut state);
    }

    let cache_file = root.join(RUNTIME_UI_CACHE_FILE);
    let mut selected = None;
    for _ in 0..100 {
        selected = std::fs::read(&cache_file)
            .ok()
            .and_then(|content| serde_json::from_slice::<RuntimeUiCache>(&content).ok())
            .and_then(|cache| {
                cache
                    .proxy_groups
                    .into_iter()
                    .find(|group| group.name == "Proxy")
                    .and_then(|group| group.selected)
            });
        if selected.as_deref() == Some("latest") {
            break;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    assert_eq!(selected.as_deref(), Some("latest"));
    let _ = std::fs::remove_dir_all(root);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn vpn_process_role_does_not_write_the_ui_cache() {
    let root = std::env::temp_dir().join(format!(
        "paws-core-vpn-cache-writer-test-{}",
        now_unix_nanos()
    ));
    let core = CoreHandle::new_with_profile_root(&root);
    let profile_id = core
        .import_profile_from_content(
            "VPN cache isolation",
            "test",
            &paws_profile::default_runtime_yaml(),
            None,
        )
        .await
        .unwrap();
    core.lock_state().unwrap().runtime_ui_cache_writes_enabled = false;
    core.reload_config(&profile_id).await.unwrap();
    tokio::time::sleep(Duration::from_millis(100)).await;

    assert!(!root.join(RUNTIME_UI_CACHE_FILE).exists());
    let _ = std::fs::remove_dir_all(root);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn runtime_ui_cache_is_ignored_after_profile_content_changes() {
    let root = std::env::temp_dir().join(format!(
        "paws-core-ui-cache-revision-test-{}",
        now_unix_nanos()
    ));
    let core = CoreHandle::new_with_profile_root(&root);
    let profile_id = core
        .import_profile_from_content(
            "Changed dashboard",
            "test",
            &paws_profile::default_runtime_yaml(),
            None,
        )
        .await
        .unwrap();
    core.reload_config(&profile_id).await.unwrap();
    // The UI cache persist is best-effort on a background thread (see
    // persist_runtime_ui_cache_best_effort); wait a bounded window for it.
    let cache_file = root.join(RUNTIME_UI_CACHE_FILE);
    for _ in 0..100 {
        if cache_file.is_file() {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    assert!(cache_file.is_file());
    drop(core);

    let mut profiles = ProfileStore::open(&root).unwrap();
    let changed_yaml = format!(
        "{}\n# invalidate cached dashboard\n",
        paws_profile::default_runtime_yaml()
    );
    profiles
        .update_profile_content(&profile_id, changed_yaml)
        .unwrap();
    drop(profiles);

    let cold_core = CoreHandle::new_with_profile_root(&root);
    let cold = cold_core.snapshot().unwrap();
    assert!(!cold.engine_loaded);
    assert!(cold.proxy_groups.is_empty());
    let _ = std::fs::remove_dir_all(root);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn reload_ignores_subscription_geodata_auto_update_fields() {
    let root = std::env::temp_dir().join(format!(
        "paws-core-geodata-clean-test-{}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let core = CoreHandle::new_with_profile_root(root);
    let profile_id = core
        .import_profile_from_content(
            "Geodata Auto Update",
            "test",
            r#"
mixed-port: 7890
geodata:
  auto-update: true
  auto-update-interval: 0
  url:
    mmdb: https://example.invalid/Country.mmdb
proxies: []
proxy-groups:
  - name: Proxy
    type: select
    proxies:
      - DIRECT
rules:
  - MATCH,DIRECT
"#,
            None,
        )
        .await
        .unwrap();

    core.reload_config(&profile_id).await.unwrap();
    let snapshot = core.snapshot().unwrap();
    assert!(snapshot.engine_loaded);
    assert!(snapshot
        .profiles
        .iter()
        .find(|profile| profile.id == profile_id)
        .is_some_and(|profile| profile.runtime_yaml_path.ends_with(".yaml")));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn reload_ignores_app_managed_listener_and_dns_validation_fields() {
    let root = std::env::temp_dir().join(format!(
        "paws-core-managed-validation-test-{}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let core = CoreHandle::new_with_profile_root(root);
    let profile_id = core
        .import_profile_from_content(
            "Managed Fields",
            "test",
            r#"
port: 7890
mixed-port: 7890
external-controller: 0.0.0.0:9090
listeners:
  - name: duplicated
    type: mixed
    port: 7890
dns:
  enable: true
  listen: 0.0.0.0:53
  default-nameserver:
    - bad bootstrap
  nameserver:
    - 223.5.5.5
  enhanced-mode: fake-ip
  fake-ip-range: 198.18.0.1/16
  fallback-filter:
    geoip: true
  use-system-hosts: true
proxies: []
proxy-groups:
  - name: Proxy
    type: select
    proxies:
      - DIRECT
rules:
  - MATCH,DIRECT
"#,
            None,
        )
        .await
        .unwrap();

    core.reload_config(&profile_id).await.unwrap();
    let snapshot = core.snapshot().unwrap();
    assert!(snapshot.engine_loaded);
    assert_eq!(snapshot.dns.listen, "127.0.0.1:1053");
    assert_eq!(snapshot.vpn_options.dns_servers, vec!["223.5.5.5"]);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn vpn_lifecycle_reloads_tunnel_starts_and_stops() {
    let root = std::env::temp_dir().join(format!(
        "paws-core-vpn-test-{}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let core = CoreHandle::new_with_profile_root(root);
    let profile_id = core
        .import_profile_from_content(
            "Direct",
            "test",
            &paws_profile::default_runtime_yaml(),
            None,
        )
        .await
        .unwrap();
    core.reload_config(&profile_id).await.unwrap();

    let mut fds = [0_i32; 2];
    assert_eq!(unsafe { libc::pipe(fds.as_mut_ptr()) }, 0);
    let options_json = to_json(&VpnOptions::default()).unwrap();
    core.start_vpn(fds[0], &options_json).await.unwrap();
    unsafe {
        libc::close(fds[0]);
        libc::close(fds[1]);
    }

    let running = core.snapshot().unwrap();
    assert!(running.engine_loaded);
    assert!(running.running);
    assert!(running.vpn_running);
    assert_eq!(running.vpn_options.mtu, VpnOptions::default().mtu);

    core.stop_vpn().await.unwrap();
    let stopped = core.snapshot().unwrap();
    assert!(stopped.engine_loaded);
    assert!(stopped.running);
    assert!(!stopped.vpn_running);
    assert_eq!(stopped.traffic.upload_speed, 0);
    assert_eq!(stopped.traffic.download_speed, 0);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn dns_config_updates_reload_active_snapshot() {
    let root = std::env::temp_dir().join(format!(
        "paws-core-dns-test-{}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let core = CoreHandle::new_with_profile_root(root);
    let profile_id = core
        .import_profile_from_content("DNS", "test", &paws_profile::default_runtime_yaml(), None)
        .await
        .unwrap();
    core.reload_config(&profile_id).await.unwrap();

    core.set_profile_dns_config(
        &profile_id,
        vec!["223.5.5.5".to_owned()],
        vec!["1.1.1.1".to_owned()],
        BTreeMap::from([("geosite:cn".to_owned(), vec!["223.5.5.5".to_owned()])]),
    )
    .await
    .unwrap();

    let snapshot = core.snapshot().unwrap();
    assert_eq!(snapshot.vpn_options.dns_servers, vec!["223.5.5.5"]);
    assert_eq!(snapshot.dns.fallbacks, vec!["1.1.1.1"]);
    assert_eq!(
        snapshot
            .dns
            .nameserver_policy
            .get("geosite:cn")
            .cloned()
            .unwrap_or_default(),
        vec!["223.5.5.5"]
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn vpn_config_updates_reload_active_snapshot() {
    let root = std::env::temp_dir().join(format!(
        "paws-core-vpn-test-{}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let core = CoreHandle::new_with_profile_root(root);
    let profile_id = core
        .import_profile_from_content("VPN", "test", &paws_profile::default_runtime_yaml(), None)
        .await
        .unwrap();
    core.reload_config(&profile_id).await.unwrap();

    let base_options = core.snapshot().unwrap().vpn_options;
    let previous_revision = core.snapshot().unwrap().config_revision;
    let error = core
        .set_profile_vpn_config_checked(
            &profile_id,
            previous_revision,
            VpnOptions {
                system_proxy: true,
                dns_hijacking: false,
                allow_bypass: true,
                stack: "lwip".to_owned(),
                ..base_options.clone()
            },
        )
        .await
        .expect_err("unsupported application bypass must not be persisted");
    assert!(error.to_string().contains("not supported"));
    assert_eq!(core.snapshot().unwrap().config_revision, previous_revision);

    let error = core
        .set_profile_vpn_config_checked(
            &profile_id,
            previous_revision,
            VpnOptions {
                system_proxy: true,
                dns_hijacking: false,
                allow_bypass: false,
                stack: "lwip".to_owned(),
                ..base_options.clone()
            },
        )
        .await
        .expect_err("unsupported system proxy management must not be persisted");
    assert!(error.to_string().contains("not supported"));
    assert_eq!(core.snapshot().unwrap().config_revision, previous_revision);

    core.set_profile_vpn_config_checked(
        &profile_id,
        previous_revision,
        VpnOptions {
            system_proxy: false,
            dns_hijacking: false,
            allow_bypass: false,
            stack: "lwip".to_owned(),
            ..base_options
        },
    )
    .await
    .unwrap();

    let snapshot = core.snapshot().unwrap();
    assert!(!snapshot.vpn_options.system_proxy);
    assert!(!snapshot.vpn_options.dns_hijacking);
    assert!(!snapshot.vpn_options.allow_bypass);
    assert_eq!(snapshot.vpn_options.stack, "lwip");
    assert!(!snapshot.dns.hijacking);
}

#[test]
fn dns_snapshot_exposes_tun_cache_diagnostics() {
    let stats = TunStats {
        dns_packets: 7,
        dns_cache_hits: 3,
        dns_cache_misses: 4,
        ..TunStats::default()
    };
    let snapshot = dns_snapshot(&VpnOptions::default(), Some(&stats));

    assert_eq!(snapshot.handled_packets, 7);
    assert_eq!(snapshot.cache_hits, 3);
    assert_eq!(snapshot.cache_misses, 4);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn direct_proxy_delay_reaches_local_tcp_listener() {
    let root = std::env::temp_dir().join(format!(
        "paws-core-direct-test-{}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let core = CoreHandle::new_with_profile_root(root);
    let profile_id = core
        .import_profile_from_content(
            "Direct",
            "test",
            &paws_profile::default_runtime_yaml(),
            None,
        )
        .await
        .unwrap();
    core.reload_config(&profile_id).await.unwrap();

    let health_url = spawn_healthcheck_http_server().await;
    let delay = core
        .test_proxy_delay("DIRECT", Some(&health_url), Some(1000))
        .await
        .unwrap();
    assert!(delay < 1000);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn direct_proxy_echo_roundtrips_local_tcp_payload() {
    let root = std::env::temp_dir().join(format!(
        "paws-core-direct-echo-test-{}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let core = CoreHandle::new_with_profile_root(root);
    let profile_id = core
        .import_profile_from_content(
            "Direct",
            "test",
            &paws_profile::default_runtime_yaml(),
            None,
        )
        .await
        .unwrap();
    core.reload_config(&profile_id).await.unwrap();

    let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0))
        .await
        .unwrap();
    let addr = listener.local_addr().unwrap();
    let accept_handle = tokio::spawn(async move {
        let (mut stream, _) = listener.accept().await.unwrap();
        let mut payload = vec![0_u8; "paws-echo-payload".len()];
        stream.read_exact(&mut payload).await.unwrap();
        stream.write_all(&payload).await.unwrap();
    });

    let payload = "paws-echo-payload";
    let echoed = core
        .test_proxy_echo("DIRECT", &format!("http://{addr}"), payload, Some(1000))
        .await
        .unwrap();
    assert_eq!(echoed, payload);
    accept_handle.await.unwrap();
    let snapshot = core.snapshot().unwrap();
    assert!(snapshot.logs.iter().any(|log| {
        log.message
            .contains(&format!("DIRECT echo roundtrip: {} bytes", payload.len()))
    }));
}

#[test]
fn proxy_echo_metadata_uses_an_opaque_tcp_tunnel() {
    let metadata = proxy_test_metadata("http://127.0.0.1:8080", "paws-echo").unwrap();
    assert_eq!(metadata.conn_type, ConnType::Inner);
    assert_eq!(metadata.host.as_str(), "127.0.0.1");
    assert_eq!(metadata.dst_port, 8080);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn snapshot_uses_meow_tunnel_statistics_for_connections_and_traffic() {
    let root = std::env::temp_dir().join(format!(
        "paws-core-meow-stats-test-{}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let core = CoreHandle::new_with_profile_root(root);
    let profile_id = core
        .import_profile_from_content(
            "Direct",
            "test",
            &paws_profile::default_runtime_yaml(),
            None,
        )
        .await
        .unwrap();
    core.reload_config(&profile_id).await.unwrap();

    let tunnel = core
        .lock_state()
        .unwrap()
        .tunnel
        .clone()
        .expect("loaded tunnel");
    tunnel.statistics().add_upload(128);
    tunnel.statistics().add_download(256);
    core.refresh_telemetry().unwrap();
    let offline = core.snapshot().unwrap();
    assert_eq!(
        (offline.traffic.upload_bytes, offline.traffic.download_bytes),
        (128, 256)
    );
    assert!(
        offline.connections.is_empty(),
        "traffic sampling must not query the full connection list"
    );
    // Install the real packet/session owner before demand-reading connections.
    // Once a TUN exists, its packet counters own the primary traffic totals.
    let mut fds = [0; 2];
    assert_eq!(unsafe { libc::pipe(fds.as_mut_ptr()) }, 0);
    use std::os::fd::FromRawFd;
    let _tun = unsafe {
        (
            std::os::fd::OwnedFd::from_raw_fd(fds[0]),
            std::os::fd::OwnedFd::from_raw_fd(fds[1]),
        )
    };
    core.start_vpn(fds[0], &to_json(&VpnOptions::default()).unwrap())
        .await
        .unwrap();
    let connection_id = track_test_connection(&tunnel, "example.com");

    core.refresh_telemetry().unwrap();
    for domain in [RuntimeDomain::Connections, RuntimeDomain::Requests] {
        core.refresh_and_query_runtime_domain(RuntimeDomainKey {
            domain,
            group_key: None,
        })
        .await
        .unwrap();
    }
    let snapshot = core.snapshot().unwrap();
    assert_eq!(snapshot.traffic.meow_upload_bytes, 128);
    assert_eq!(snapshot.traffic.meow_download_bytes, 256);
    assert_eq!(
        snapshot.traffic.upload_bytes, 0,
        "actual TUN counters are the primary packet totals"
    );
    assert_eq!(snapshot.traffic.download_bytes, 0);
    assert_eq!(snapshot.connections.len(), 1);
    let connection = &snapshot.connections[0];
    assert_eq!(connection.id, connection_id);
    assert_eq!(connection.host, "example.com:443");
    assert_eq!(connection.network, "tcp");
    assert_eq!(connection.rule, "DOMAIN(example.com)");
    assert_eq!(connection.rule_payload, "example.com");
    assert_eq!(connection.proxy, "DIRECT");
    assert_eq!(connection.chains, vec!["DIRECT"]);
    assert!(!connection.started_at.is_empty());
    assert_eq!(connection.started_at.len(), 20);
    assert_eq!(connection.started_at.as_bytes().get(10), Some(&b'T'));
    assert!(connection.started_at.ends_with('Z'));
    assert_eq!(snapshot.request_history.len(), 1);
    let request = &snapshot.request_history[0];
    assert_eq!(request.id, connection_id);
    assert_eq!(request.host, "example.com:443");
    assert_eq!(request.network, "tcp");
    assert_eq!(request.rule, "DOMAIN(example.com)");
    assert_eq!(request.proxy, "DIRECT");
    assert!(request.active);

    core.close_connection_via_controller(&connection_id)
        .await
        .unwrap();
    for domain in [RuntimeDomain::Connections, RuntimeDomain::Requests] {
        core.refresh_and_query_runtime_domain(RuntimeDomainKey {
            domain,
            group_key: None,
        })
        .await
        .unwrap();
    }
    let snapshot = core.snapshot().unwrap();
    assert!(snapshot.connections.is_empty());
    assert_eq!(snapshot.request_history.len(), 1);
    assert_eq!(snapshot.request_history[0].id, connection_id);
    assert!(!snapshot.request_history[0].active);

    let before_clear_revision = snapshot.config_revision;
    let before_clear_runtime_revision = snapshot.revision;
    core.clear_runtime_history(false).await.unwrap();
    let cleared = core.snapshot().unwrap();
    assert!(cleared.request_history.is_empty());
    assert_eq!(cleared.config_revision, before_clear_revision);
    assert!(cleared.revision > before_clear_runtime_revision);

    let first = track_test_connection(&tunnel, "one.example");
    let second = track_test_connection(&tunnel, "two.example");
    core.refresh_telemetry().unwrap();
    for domain in [RuntimeDomain::Connections, RuntimeDomain::Requests] {
        core.refresh_and_query_runtime_domain(RuntimeDomainKey {
            domain,
            group_key: None,
        })
        .await
        .unwrap();
    }
    let snapshot = core.snapshot().unwrap();
    assert_eq!(snapshot.connections.len(), 2);
    assert!(snapshot.request_history.iter().any(|item| item.id == first));
    assert!(snapshot
        .request_history
        .iter()
        .any(|item| item.id == second));

    core.close_all_connections_via_controller().await.unwrap();
    for domain in [RuntimeDomain::Connections, RuntimeDomain::Requests] {
        core.refresh_and_query_runtime_domain(RuntimeDomainKey {
            domain,
            group_key: None,
        })
        .await
        .unwrap();
    }
    let snapshot = core.snapshot().unwrap();
    assert!(snapshot.connections.is_empty());
    assert_eq!(snapshot.request_history.len(), 2);
    assert!(snapshot.request_history.iter().all(|item| !item.active));
    assert!(snapshot
        .logs
        .iter()
        .any(|log| log.message == "all connections closed via active meow engine: 2"));
    core.stop_vpn().await.unwrap();
}

#[test]
fn tun_descriptor_rx_is_upload_and_tx_is_download() {
    let root =
        std::env::temp_dir().join(format!("paws-core-tun-direction-test-{}", now_unix_nanos()));
    let core = CoreHandle::new_with_profile_root(&root);
    {
        let mut state = core.lock_state().unwrap();
        apply_traffic_sample(
            &mut state,
            &TunStats {
                rx_bytes: 340,
                tx_bytes: 120,
                ..TunStats::default()
            },
        )
        .unwrap();
        assert_eq!(state.traffic.upload_bytes, 340);
        assert_eq!(state.traffic.download_bytes, 120);
        assert_eq!(state.traffic.tun_upload_bytes, 340);
        assert_eq!(state.traffic.tun_download_bytes, 120);
    }
    let _ = std::fs::remove_dir_all(root);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn profile_traffic_is_not_double_counted_after_vpn_stop_baseline() {
    let root = std::env::temp_dir().join(format!(
        "paws-core-traffic-stop-test-{}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let core = CoreHandle::new_with_profile_root(root);
    let profile_id = core
        .import_profile_from_content(
            "Direct",
            "test",
            &paws_profile::default_runtime_yaml(),
            None,
        )
        .await
        .unwrap();
    core.reload_config(&profile_id).await.unwrap();
    let tunnel = {
        let state = core.lock_state().unwrap();
        state.tunnel.clone().expect("loaded tunnel")
    };
    tunnel.statistics().add_upload(128);
    tunnel.statistics().add_download(256);

    {
        let mut state = core.lock_state().unwrap();
        apply_traffic_sample(
            &mut state,
            &TunStats {
                tx_bytes: 128,
                rx_bytes: 256,
                ..TunStats::default()
            },
        )
        .unwrap();
        baseline_meow_traffic_sample(&mut state);
    }

    core.refresh_telemetry().unwrap();
    let snapshot = core.snapshot().unwrap();
    let profile = snapshot
        .profiles
        .iter()
        .find(|profile| profile.id == profile_id)
        .expect("profile summary");
    assert_eq!(profile.upload_bytes, 256);
    assert_eq!(profile.download_bytes, 128);
    // With no live native TUN handle this snapshot intentionally falls
    // back to meow's already-semantic upload/download counters.
    assert_eq!(snapshot.traffic.upload_bytes, 128);
    assert_eq!(snapshot.traffic.download_bytes, 256);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn profile_switch_settles_tun_traffic_to_previous_profile() {
    let root = std::env::temp_dir().join(format!(
        "paws-core-profile-switch-tun-traffic-test-{}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let core = CoreHandle::new_with_profile_root(root);
    let first_id = core
        .import_profile_from_content("First", "test", &paws_profile::default_runtime_yaml(), None)
        .await
        .unwrap();
    let second_id = core
        .import_profile_from_content(
            "Second",
            "test",
            &paws_profile::default_runtime_yaml(),
            None,
        )
        .await
        .unwrap();

    {
        let mut state = core.lock_state().unwrap();
        state.profiles.set_active(&first_id).unwrap();
        apply_traffic_sample(
            &mut state,
            &TunStats {
                tx_bytes: 100,
                rx_bytes: 200,
                ..TunStats::default()
            },
        )
        .unwrap();
        settle_traffic_before_profile_switch(
            &mut state,
            Some(&TunStats {
                tx_bytes: 150,
                rx_bytes: 260,
                ..TunStats::default()
            }),
        )
        .unwrap();
        state.profiles.set_active(&second_id).unwrap();
        apply_traffic_sample(
            &mut state,
            &TunStats {
                tx_bytes: 180,
                rx_bytes: 300,
                ..TunStats::default()
            },
        )
        .unwrap();
    }

    let snapshot = core.snapshot().unwrap();
    let first = snapshot
        .profiles
        .iter()
        .find(|profile| profile.id == first_id)
        .expect("first profile");
    let second = snapshot
        .profiles
        .iter()
        .find(|profile| profile.id == second_id)
        .expect("second profile");
    assert_eq!(first.upload_bytes, 260);
    assert_eq!(first.download_bytes, 150);
    assert_eq!(second.upload_bytes, 40);
    assert_eq!(second.download_bytes, 30);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn profile_switch_settles_meow_traffic_when_native_stats_are_unavailable() {
    let root = std::env::temp_dir().join(format!(
        "paws-core-profile-switch-meow-traffic-test-{}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let core = CoreHandle::new_with_profile_root(root);
    let first_id = core
        .import_profile_from_content("First", "test", &paws_profile::default_runtime_yaml(), None)
        .await
        .unwrap();
    let second_id = core
        .import_profile_from_content(
            "Second",
            "test",
            &paws_profile::default_runtime_yaml(),
            None,
        )
        .await
        .unwrap();
    core.reload_config(&first_id).await.unwrap();
    let tunnel = {
        let state = core.lock_state().unwrap();
        state.tunnel.clone().expect("loaded tunnel")
    };
    tunnel.statistics().add_upload(320);
    tunnel.statistics().add_download(640);

    {
        let mut state = core.lock_state().unwrap();
        settle_traffic_before_profile_switch(&mut state, None).unwrap();
        state.profiles.set_active(&second_id).unwrap();
    }

    let snapshot = core.snapshot().unwrap();
    let first = snapshot
        .profiles
        .iter()
        .find(|profile| profile.id == first_id)
        .expect("first profile");
    let second = snapshot
        .profiles
        .iter()
        .find(|profile| profile.id == second_id)
        .expect("second profile");
    assert_eq!(first.upload_bytes, 320);
    assert_eq!(first.download_bytes, 640);
    assert_eq!(second.upload_bytes, 0);
    assert_eq!(second.download_bytes, 0);
    assert_eq!(snapshot.traffic.upload_speed, 0);
    assert_eq!(snapshot.traffic.download_speed, 0);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn deleting_active_profile_settles_traffic_baseline_before_next_profile() {
    let root = std::env::temp_dir().join(format!(
        "paws-core-profile-delete-traffic-test-{}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let core = CoreHandle::new_with_profile_root(root);
    let first_id = core
        .import_profile_from_content("First", "test", &paws_profile::default_runtime_yaml(), None)
        .await
        .unwrap();
    let second_id = core
        .import_profile_from_content(
            "Second",
            "test",
            &paws_profile::default_runtime_yaml(),
            None,
        )
        .await
        .unwrap();

    {
        let mut state = core.lock_state().unwrap();
        state.profiles.set_active(&first_id).unwrap();
        apply_traffic_sample(
            &mut state,
            &TunStats {
                tx_bytes: 100,
                rx_bytes: 200,
                ..TunStats::default()
            },
        )
        .unwrap();
        settle_traffic_before_profile_switch(
            &mut state,
            Some(&TunStats {
                tx_bytes: 150,
                rx_bytes: 260,
                ..TunStats::default()
            }),
        )
        .unwrap();
        state.profiles.delete_profile(&first_id).unwrap();
        state.profiles.set_active(&second_id).unwrap();
        apply_traffic_sample(
            &mut state,
            &TunStats {
                tx_bytes: 180,
                rx_bytes: 300,
                ..TunStats::default()
            },
        )
        .unwrap();
    }

    let snapshot = core.snapshot().unwrap();
    assert!(snapshot
        .profiles
        .iter()
        .all(|profile| profile.id != first_id));
    let second = snapshot
        .profiles
        .iter()
        .find(|profile| profile.id == second_id)
        .expect("second profile");
    assert_eq!(second.upload_bytes, 40);
    assert_eq!(second.download_bytes, 30);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn platform_stop_settles_meow_traffic_when_native_stats_are_unavailable() {
    let root = std::env::temp_dir().join(format!(
        "paws-core-platform-stop-traffic-test-{}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let core = CoreHandle::new_with_profile_root(root);
    let profile_id = core
        .import_profile_from_content(
            "Direct",
            "test",
            &paws_profile::default_runtime_yaml(),
            None,
        )
        .await
        .unwrap();
    core.reload_config(&profile_id).await.unwrap();
    core.set_platform_vpn_running(true).unwrap();
    let tunnel = {
        let state = core.lock_state().unwrap();
        state.tunnel.clone().expect("loaded tunnel")
    };
    tunnel.statistics().add_upload(320);
    tunnel.statistics().add_download(640);

    core.set_platform_vpn_running(false).unwrap();
    let snapshot = core.snapshot().unwrap();
    let profile = snapshot
        .profiles
        .iter()
        .find(|profile| profile.id == profile_id)
        .expect("profile summary");

    assert_eq!(profile.upload_bytes, 320);
    assert_eq!(profile.download_bytes, 640);
    assert_eq!(snapshot.traffic.upload_bytes, 320);
    assert_eq!(snapshot.traffic.download_bytes, 640);
    assert_eq!(snapshot.traffic.upload_speed, 0);
    assert_eq!(snapshot.traffic.download_speed, 0);
}

async fn start_meow_engine_for_test(
    core: &CoreHandle,
    profile_id: &str,
) -> (std::os::fd::OwnedFd, std::os::fd::OwnedFd) {
    without_test_geodata(core, profile_id);
    core.reload_config(profile_id).await.unwrap();
    let mut fds = [0; 2];
    assert_eq!(unsafe { libc::pipe(fds.as_mut_ptr()) }, 0);
    use std::os::fd::FromRawFd;
    let owned = unsafe {
        (
            std::os::fd::OwnedFd::from_raw_fd(fds[0]),
            std::os::fd::OwnedFd::from_raw_fd(fds[1]),
        )
    };
    core.start_vpn(fds[0], &to_json(&VpnOptions::default()).unwrap())
        .await
        .unwrap();
    owned
}

#[test]
fn cold_core_restores_active_profile_service_switches_without_binding() {
    let root = std::env::temp_dir().join(format!(
        "paws-core-cold-service-settings-{}",
        now_unix_nanos()
    ));
    let mut profiles = ProfileStore::open(&root).unwrap();
    let profile_id = profiles
        .import_profile_content(
            "Cold service settings",
            "test",
            "proxies: []\nproxy-groups: []\nrules: []\n",
            None,
        )
        .unwrap();
    profiles
        .set_profile_network_config(
            &profile_id,
            NetworkPortConfig {
                mixed_enabled: true,
                controller_enabled: true,
                ..NetworkPortConfig::default()
            },
            false,
        )
        .unwrap();
    profiles.set_active(&profile_id).unwrap();
    drop(profiles);

    let core = CoreHandle::new_with_profile_root(&root);
    let settings = core.config_projection().unwrap();
    assert_eq!(
        settings.active_profile.as_deref(),
        Some(profile_id.as_str())
    );
    assert!(settings.network_ports.mixed_enabled);
    assert!(settings.network_ports.controller_enabled);
    assert!(!core.snapshot().unwrap().controller_running);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn active_meow_engine_manages_proxies_delays_dns_and_connections() {
    let root = std::env::temp_dir().join(format!(
        "paws-core-controller-test-{}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let core = CoreHandle::new_with_profile_root(root);
    let yaml = r#"mixed-port: 7890
proxies:
  - name: HTTP-MOCK
    type: http
    server: 127.0.0.1
    port: 18080
proxy-groups:
  - name: Proxy
    type: select
    proxies:
      - DIRECT
      - HTTP-MOCK
  - name: Auto
    type: url-test
    proxies:
      - DIRECT
    url: https://www.gstatic.com/generate_204
    interval: 3600
rules:
  - MATCH,Proxy
"#;
    let profile_id = core
        .import_profile_from_content("Direct", "test", yaml, None)
        .await
        .unwrap();
    let _engine_tun = start_meow_engine_for_test(&core, &profile_id).await;

    core.select_proxy_via_controller("Proxy", "HTTP-MOCK")
        .await
        .unwrap();
    let snapshot = core.snapshot().unwrap();
    assert_eq!(
        snapshot.profiles[0]
            .selected_proxies
            .get("Proxy")
            .map(String::as_str),
        Some("HTTP-MOCK")
    );
    let proxy_group = snapshot
        .proxy_groups
        .iter()
        .find(|group| group.name == "Proxy")
        .unwrap();
    assert_eq!(proxy_group.selected.as_deref(), Some("HTTP-MOCK"));
    assert!(proxy_group
        .proxies
        .iter()
        .any(|proxy| proxy.name == "HTTP-MOCK" && proxy.selected));
    core.select_proxy_via_controller("Auto", "DIRECT")
        .await
        .unwrap();
    let auto_group = core
        .snapshot()
        .unwrap()
        .proxy_groups
        .into_iter()
        .find(|group| group.name == "Auto")
        .expect("URLTest group");
    assert_eq!(auto_group.fixed.as_deref(), Some("DIRECT"));
    core.unfix_proxy_via_controller("Auto").await.unwrap();
    let auto_group = core
        .snapshot()
        .unwrap()
        .proxy_groups
        .into_iter()
        .find(|group| group.name == "Auto")
        .expect("URLTest group");
    assert_eq!(auto_group.fixed.as_deref(), Some(""));
    let health_url = spawn_healthcheck_http_server().await;
    let delay = core
        .test_proxy_delay_via_controller("DIRECT", Some(&health_url), Some(1000))
        .await
        .unwrap();
    assert!(delay > 0);

    let group_health_url = spawn_healthcheck_http_server().await;
    let group_delays = core
        .test_proxy_group_via_controller("Auto", Some(&group_health_url), Some(1000))
        .await
        .unwrap();
    assert!(group_delays.get("DIRECT").is_some_and(|delay| *delay > 0));
    core.flush_dns_cache_via_controller().await.unwrap();
    core.flush_fake_ip_cache_via_controller().await.unwrap();

    let tunnel = {
        let state = core.lock_state().unwrap();
        state.tunnel.clone().expect("loaded tunnel")
    };
    let connection_id = track_test_connection(&tunnel, "api.example.test");
    core.close_connection_via_controller(&connection_id)
        .await
        .unwrap();
    assert!(tunnel.statistics().active_connections().is_empty());
    let first = track_test_connection(&tunnel, "first-api.example.test");
    let second = track_test_connection(&tunnel, "second-api.example.test");
    assert!(tunnel
        .statistics()
        .active_connections()
        .iter()
        .any(|connection| connection.id.to_string() == first));
    assert!(tunnel
        .statistics()
        .active_connections()
        .iter()
        .any(|connection| connection.id.to_string() == second));
    core.close_all_connections_via_controller().await.unwrap();
    assert!(tunnel.statistics().active_connections().is_empty());
    let snapshot = core.snapshot().unwrap();
    assert!(snapshot
        .logs
        .iter()
        .any(|log| log.message
            == format!("connection closed via active meow engine: {connection_id}")));
    assert!(snapshot
        .logs
        .iter()
        .any(|log| log.message == "all connections closed via active meow engine: 2"));

    core.set_profile_network_config(
        &profile_id,
        NetworkPortConfig {
            mixed_port: 17890,
            controller_port: 19190,
            mixed_enabled: false,
            controller_enabled: true,
        },
        true,
    )
    .await
    .unwrap();
    let snapshot = core.snapshot().unwrap();
    let secret = snapshot
        .controller_access
        .secret
        .clone()
        .expect("LAN controller secret");
    assert!(snapshot.controller_access.allow_lan);
    assert_eq!(
        snapshot.network_ports,
        NetworkPortConfig {
            mixed_port: 17890,
            controller_port: 19190,
            mixed_enabled: false,
            controller_enabled: true,
        }
    );
    assert_eq!(
        snapshot.controller_access.secret.as_deref(),
        Some(secret.as_str())
    );
    core.flush_dns_cache_via_controller().await.unwrap();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn active_meow_engine_manages_provider_refresh_and_healthchecks() {
    let root = std::env::temp_dir().join(format!(
        "paws-core-provider-controller-test-{}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&root).unwrap();
    let import_provider_path = root.join("import-provider.yaml");
    std::fs::write(&import_provider_path, provider_proxy_yaml()).unwrap();

    let core = CoreHandle::new_with_profile_root(root.clone());
    let profile_id = core
        .import_profile_from_content(
            "Provider",
            "test",
            &provider_profile_yaml(&import_provider_path),
            None,
        )
        .await
        .unwrap();
    let runtime_provider_dir = root.join("runtime/providers/proxy").join(&profile_id);
    std::fs::create_dir_all(&runtime_provider_dir).unwrap();
    std::fs::write(
        runtime_provider_dir.join("LocalProxyProvider.yaml"),
        provider_proxy_yaml(),
    )
    .unwrap();

    let _engine_tun = start_meow_engine_for_test(&core, &profile_id).await;

    core.refresh_provider("LocalProxyProvider").await.unwrap();
    {
        let state = core.lock_state().unwrap();
        assert!(state.logs.iter().any(|log| {
            log.level == "info"
                && log
                    .message
                    .contains("proxy provider refreshed via active engine: LocalProxyProvider")
        }));
    }
    let snapshot = core.snapshot().unwrap();
    let proxy_provider = snapshot
        .providers
        .iter()
        .find(|provider| provider.name == "LocalProxyProvider")
        .expect("LocalProxyProvider summary");
    assert_eq!(
        proxy_provider.path.as_deref(),
        Some(
            runtime_provider_dir
                .join("LocalProxyProvider.yaml")
                .to_string_lossy()
                .as_ref()
        )
    );
    assert!(proxy_provider.cache_exists);
    assert!(proxy_provider.cache_bytes.is_some_and(|bytes| bytes > 0));
    assert!(proxy_provider.cache_updated_at.is_some());
    assert!(proxy_provider.last_refresh_at.is_some());
    assert!(proxy_provider.last_refresh_error.is_none());
    assert_eq!(proxy_provider.members.len(), 1);
    assert_eq!(proxy_provider.members[0].name, "PROVIDER-HTTP");

    core.healthcheck_proxy_provider_via_controller("LocalProxyProvider")
        .await
        .unwrap();
    let health_url = spawn_healthcheck_http_server().await;
    let error = core
        .healthcheck_provider_proxy_via_controller(
            "LocalProxyProvider",
            "PROVIDER-HTTP",
            &health_url,
            Some(1000),
            None,
        )
        .await
        .unwrap_err();
    assert!(error.to_string().contains("provider health"), "{error}");
    let snapshot = core.snapshot().unwrap();
    let proxy_provider = snapshot
        .providers
        .iter()
        .find(|provider| provider.name == "LocalProxyProvider")
        .expect("LocalProxyProvider summary after health check");
    assert_eq!(proxy_provider.members[0].alive, Some(false));
    assert_eq!(proxy_provider.members[0].delay_ms, None);

    core.refresh_all_providers().await.unwrap();
    let snapshot = core.snapshot().unwrap();
    let proxy_provider = snapshot
        .providers
        .iter()
        .find(|provider| provider.name == "LocalProxyProvider")
        .expect("LocalProxyProvider summary after refresh all");
    let rule_provider = snapshot
        .providers
        .iter()
        .find(|provider| provider.name == "LocalRuleProvider")
        .expect("LocalRuleProvider summary after refresh all");
    assert!(proxy_provider.last_refresh_at.is_some());
    assert!(proxy_provider.last_refresh_error.is_none());
    assert!(rule_provider.last_refresh_at.is_none());
    assert!(rule_provider.last_refresh_error.is_none());
    let state = core.lock_state().unwrap();
    assert!(state.logs.iter().any(|log| {
        log.level == "info"
            && log
                .message
                .contains("provider refresh all finished: 1 succeeded, 0 failed")
    }));
    drop(state);

    {
        let mut state = core.lock_state().unwrap();
        state.providers.push(ProviderSummary {
            name: "BrokenProvider".to_owned(),
            provider_type: "broken".to_owned(),
            path: None,
            url: None,
            vehicle_type: None,
            interval_seconds: None,
            filter: None,
            exclude_filter: None,
            behavior: None,
            format: None,
            health_check_enabled: false,
            health_check_url: None,
            health_check_interval_seconds: None,
            expected_status: None,
            members: Vec::new(),
            cache_exists: false,
            cache_bytes: None,
            cache_updated_at: None,
            stale_cache_available: false,
            last_refresh_at: None,
            last_refresh_error: None,
        });
    }
    let err = core.refresh_provider("BrokenProvider").await.unwrap_err();
    assert!(err.to_string().contains("unknown provider"));
    let snapshot = core.snapshot().unwrap();
    let broken_provider = snapshot
        .providers
        .iter()
        .find(|provider| provider.name == "BrokenProvider")
        .expect("BrokenProvider summary");
    assert!(broken_provider.last_refresh_at.is_some());
    assert!(broken_provider
        .last_refresh_error
        .as_deref()
        .unwrap_or_default()
        .contains("unknown provider"));

    let err = core.refresh_provider("MissingProvider").await.unwrap_err();
    assert!(err.to_string().contains("provider not found"));
    let state = core.lock_state().unwrap();
    assert!(state.logs.iter().any(|log| {
        log.level == "warning"
            && log
                .message
                .contains("provider refresh failed: provider not found: MissingProvider")
    }));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn provider_refresh_disambiguates_same_name_by_type() {
    let root = std::env::temp_dir().join(format!(
        "paws-core-provider-duplicate-test-{}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&root).unwrap();
    let import_provider_path = root.join("import-provider.yaml");
    std::fs::write(&import_provider_path, provider_proxy_yaml()).unwrap();

    let core = CoreHandle::new_with_profile_root(root.clone());
    let profile_id = core
        .import_profile_from_content(
            "Duplicate Providers",
            "test",
            &duplicate_provider_profile_yaml(&import_provider_path),
            None,
        )
        .await
        .unwrap();
    let runtime_provider_dir = root.join("runtime/providers/proxy").join(&profile_id);
    std::fs::create_dir_all(&runtime_provider_dir).unwrap();
    std::fs::write(
        runtime_provider_dir.join("Shared.yaml"),
        provider_proxy_yaml(),
    )
    .unwrap();
    let _engine_tun = start_meow_engine_for_test(&core, &profile_id).await;

    let err = core
        .refresh_provider_of_type("rule", "Shared")
        .await
        .unwrap_err();
    assert!(err.to_string().contains("is inline"));
    let snapshot = core.snapshot().unwrap();
    let rule_provider = snapshot
        .providers
        .iter()
        .find(|provider| provider.name == "Shared" && provider.provider_type == "rule")
        .expect("rule provider");
    let proxy_provider = snapshot
        .providers
        .iter()
        .find(|provider| provider.name == "Shared" && provider.provider_type == "proxy")
        .expect("proxy provider");
    assert!(rule_provider.last_refresh_at.is_some());
    assert!(rule_provider
        .last_refresh_error
        .as_deref()
        .is_some_and(|error| error.contains("is inline")));
    assert!(proxy_provider.last_refresh_at.is_none());

    core.refresh_all_providers().await.unwrap();
    let snapshot = core.snapshot().unwrap();
    let rule_provider = snapshot
        .providers
        .iter()
        .find(|provider| provider.name == "Shared" && provider.provider_type == "rule")
        .expect("rule provider after refresh all");
    let proxy_provider = snapshot
        .providers
        .iter()
        .find(|provider| provider.name == "Shared" && provider.provider_type == "proxy")
        .expect("proxy provider after refresh all");
    assert!(rule_provider
        .last_refresh_error
        .as_deref()
        .is_some_and(|error| error.contains("is inline")));
    assert!(proxy_provider.last_refresh_at.is_some());
    assert!(proxy_provider.last_refresh_error.is_none());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn inline_rule_provider_runtime_cache_fields_do_not_break_reload() {
    let root = std::env::temp_dir().join(format!(
        "paws-core-inline-rule-provider-test-{}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let core = CoreHandle::new_with_profile_root(root);
    let profile_id = core
        .import_profile_from_content(
            "Inline Rule Provider",
            "test",
            r#"
mixed-port: 7890
mode: rule
rule-providers:
  InlineRules:
    type: inline
    behavior: classical
    interval: 3600
    path: ../../inline.yaml
    payload:
      - DOMAIN-SUFFIX,inline.example,DIRECT
proxies: []
proxy-groups:
  - name: Proxy
    type: select
    proxies:
      - DIRECT
rules:
  - RULE-SET,InlineRules,DIRECT
  - MATCH,DIRECT
"#,
            None,
        )
        .await
        .unwrap();

    core.reload_config(&profile_id).await.unwrap();
    let snapshot = core.snapshot().unwrap();
    assert!(snapshot.engine_loaded);
    let provider = snapshot
        .providers
        .iter()
        .find(|provider| provider.name == "InlineRules" && provider.provider_type == "rule")
        .expect("inline rule provider");
    assert!(provider.path.is_none());
    assert!(provider.interval_seconds.is_none());
    assert_eq!(provider.behavior.as_deref(), Some("classical"));
}

#[test]
fn provider_refresh_failure_marks_stale_cache_available() {
    let root = std::env::temp_dir().join(format!(
        "paws-core-provider-stale-cache-test-{}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&root).unwrap();
    let cache_path = root.join("providers/proxy/default/StaleProvider.yaml");
    std::fs::create_dir_all(cache_path.parent().unwrap()).unwrap();
    std::fs::write(&cache_path, provider_proxy_yaml()).unwrap();

    let core = CoreHandle::new_with_profile_root(root.join("store"));
    let mut state = core.lock_state().unwrap();
    state.providers.push(ProviderSummary {
        name: "StaleProvider".to_owned(),
        provider_type: "proxy".to_owned(),
        path: Some(cache_path.to_string_lossy().into_owned()),
        url: Some("http://127.0.0.1:9/provider.yaml".to_owned()),
        vehicle_type: Some("http".to_owned()),
        interval_seconds: None,
        filter: None,
        exclude_filter: None,
        behavior: None,
        format: None,
        health_check_enabled: false,
        health_check_url: None,
        health_check_interval_seconds: None,
        expected_status: None,
        members: Vec::new(),
        cache_exists: false,
        cache_bytes: None,
        cache_updated_at: None,
        stale_cache_available: false,
        last_refresh_at: None,
        last_refresh_error: None,
    });

    mark_provider_refresh(
        &mut state,
        "proxy",
        "StaleProvider",
        "12345".to_owned(),
        Some("refresh failed".to_owned()),
    );

    let provider = state.providers.first().expect("provider summary");
    assert!(provider.cache_exists);
    assert!(provider.cache_bytes.is_some_and(|bytes| bytes > 0));
    assert!(provider.cache_updated_at.is_some());
    assert!(provider.stale_cache_available);
    assert_eq!(provider.last_refresh_at.as_deref(), Some("12345"));
    assert_eq!(
        provider.last_refresh_error.as_deref(),
        Some("refresh failed")
    );
    assert_eq!(
        provider_refresh_failure_log_message("refresh failed", provider.stale_cache_available),
        "refresh failed; stale provider cache retained"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn refresh_all_providers_reports_empty_provider_set() {
    let root = std::env::temp_dir().join(format!(
        "paws-core-provider-empty-refresh-test-{}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let core = CoreHandle::new_with_profile_root(root);
    core.refresh_all_providers().await.unwrap();
    let snapshot = core.snapshot().unwrap();
    assert!(snapshot.logs.iter().any(|log| {
        log.level == "info" && log.message == "provider refresh skipped: no refreshable providers"
    }));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn refresh_all_providers_skips_inline_only_provider_set() {
    let root = std::env::temp_dir().join(format!(
        "paws-core-provider-inline-refresh-test-{}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let core = CoreHandle::new_with_profile_root(root);
    {
        let mut state = core.lock_state().unwrap();
        state.providers.push(ProviderSummary {
            name: "InlineRules".to_owned(),
            provider_type: "rule".to_owned(),
            path: None,
            url: None,
            vehicle_type: Some("inline".to_owned()),
            interval_seconds: None,
            filter: None,
            exclude_filter: None,
            behavior: Some("classical".to_owned()),
            format: None,
            health_check_enabled: false,
            health_check_url: None,
            health_check_interval_seconds: None,
            expected_status: None,
            members: Vec::new(),
            cache_exists: false,
            cache_bytes: None,
            cache_updated_at: None,
            stale_cache_available: false,
            last_refresh_at: None,
            last_refresh_error: None,
        });
    }

    core.refresh_all_providers().await.unwrap();
    let snapshot = core.snapshot().unwrap();
    let provider = snapshot
        .providers
        .iter()
        .find(|provider| provider.name == "InlineRules")
        .expect("inline provider");
    assert!(provider.last_refresh_at.is_none());
    assert!(provider.last_refresh_error.is_none());
    assert!(snapshot.logs.iter().any(|log| {
        log.level == "info" && log.message == "provider refresh skipped: no refreshable providers"
    }));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn selected_proxy_and_global_node_are_restored_after_reload() {
    let root = std::env::temp_dir().join(format!(
        "paws-core-selected-proxy-test-{}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let core = CoreHandle::new_with_profile_root(root);
    let id = core
        .import_profile_from_content("http", "local-file", &local_protocol_profile("http"), None)
        .await
        .unwrap();

    without_test_geodata(&core, &id);
    core.reload_config(&id).await.unwrap();
    let order_before_selection = core
        .snapshot()
        .unwrap()
        .proxy_groups
        .into_iter()
        .find(|group| group.name == "Proxy")
        .unwrap()
        .proxies
        .into_iter()
        .map(|proxy| proxy.name)
        .collect::<Vec<_>>();
    core.select_proxy("Proxy", "DIRECT").await.unwrap();
    core.select_proxy("GLOBAL", "HTTP-MOCK").await.unwrap();
    core.reload_config(&id).await.unwrap();

    let snapshot = core.snapshot().unwrap();
    let proxy_group = snapshot
        .proxy_groups
        .iter()
        .find(|group| group.name == "Proxy")
        .expect("Proxy group");
    assert_eq!(proxy_group.selected.as_deref(), Some("DIRECT"));
    assert_eq!(
        proxy_group
            .proxies
            .iter()
            .map(|proxy| proxy.name.as_str())
            .collect::<Vec<_>>(),
        order_before_selection
            .iter()
            .map(String::as_str)
            .collect::<Vec<_>>()
    );
    assert_eq!(
        snapshot.profiles[0]
            .selected_proxies
            .get("Proxy")
            .map(String::as_str),
        Some("DIRECT")
    );
    let global = snapshot
        .proxy_groups
        .iter()
        .find(|group| group.name == "GLOBAL")
        .expect("GLOBAL selector");
    assert_eq!(global.selected.as_deref(), Some("HTTP-MOCK"));
    assert_eq!(
        snapshot.profiles[0]
            .selected_proxies
            .get("GLOBAL")
            .map(String::as_str),
        Some("HTTP-MOCK")
    );

    core.set_mode(RuntimeMode::Global).unwrap();
    assert_eq!(
        core.snapshot()
            .unwrap()
            .proxy_groups
            .iter()
            .find(|group| group.name == "GLOBAL")
            .and_then(|group| group.selected.as_deref()),
        Some("HTTP-MOCK"),
        "Global mode must use the saved selected subscription node"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn automatic_group_pins_and_auto_mode_persist_across_reload() {
    let root = std::env::temp_dir().join(format!(
        "paws-core-automatic-group-test-{}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let core = CoreHandle::new_with_profile_root(root);
    let yaml = r#"
proxy-groups:
  - name: Auto
    type: url-test
    proxies: [DIRECT]
    url: https://www.gstatic.com/generate_204
    interval: 3600
  - name: Backup
    type: fallback
    proxies: [DIRECT]
    url: https://www.gstatic.com/generate_204
    interval: 3600
rules:
  - MATCH,Auto
"#;
    let profile_id = core
        .import_profile_from_content("Automatic", "test", yaml, None)
        .await
        .unwrap();
    core.reload_config(&profile_id).await.unwrap();

    for group_name in ["Auto", "Backup"] {
        core.select_proxy(group_name, "DIRECT").await.unwrap();
        let group = core
            .snapshot()
            .unwrap()
            .proxy_groups
            .into_iter()
            .find(|group| group.name == group_name)
            .expect("automatic group");
        assert_eq!(group.fixed.as_deref(), Some("DIRECT"));

        core.unfix_proxy_via_controller(group_name).await.unwrap();
        let snapshot = core.snapshot().unwrap();
        let group = snapshot
            .proxy_groups
            .iter()
            .find(|group| group.name == group_name)
            .expect("automatic group");
        assert_eq!(group.fixed.as_deref(), Some(""));
        assert_eq!(
            snapshot.profiles[0]
                .selected_proxies
                .get(group_name)
                .map(String::as_str),
            Some("")
        );
    }

    core.reload_config(&profile_id).await.unwrap();
    for group_name in ["Auto", "Backup"] {
        let group = core
            .snapshot()
            .unwrap()
            .proxy_groups
            .into_iter()
            .find(|group| group.name == group_name)
            .expect("restored automatic group");
        assert_eq!(group.fixed.as_deref(), Some(""));
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn reload_retains_sniffer_config_for_harmony_tun() {
    let root = std::env::temp_dir().join(format!(
        "paws-core-sniffer-test-{}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let core = CoreHandle::new_with_profile_root(root);
    let yaml = r#"
sniffer:
  enable: true
  timeout: 250
  parse-pure-ip: true
  override-destination: true
  sniff:
    TLS:
      ports: [443, 8443]
    HTTP:
      ports: [80, 8080]
proxy-groups:
  - name: Proxy
    type: select
    proxies: [DIRECT]
rules:
  - MATCH,Proxy
"#;
    let profile_id = core
        .import_profile_from_content("Sniffer", "test", yaml, None)
        .await
        .unwrap();
    core.reload_config(&profile_id).await.unwrap();

    let config = core.lock_state().unwrap().sniffer_config.clone();
    assert!(config.enable);
    assert_eq!(config.timeout, std::time::Duration::from_millis(250));
    assert!(config.override_destination);
    assert_eq!(config.tls_ports, vec![443, 8443]);
    assert_eq!(config.http_ports, vec![80, 8080]);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn profile_edit_and_backup_restore_reload_active_tunnel() {
    let root = std::env::temp_dir().join(format!(
        "paws-core-profile-edit-test-{}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let core = CoreHandle::new_with_profile_root(root);
    let id = core
        .import_profile_from_content("http", "local-file", &local_protocol_profile("http"), None)
        .await
        .unwrap();

    without_test_geodata(&core, &id);
    core.reload_config(&id).await.unwrap();
    let original_yaml = core.profile_raw_yaml(&id).unwrap();
    let invalid = core.update_profile_content(&id, "proxy-groups: [").await;
    assert!(invalid.is_err());
    assert_eq!(core.profile_raw_yaml(&id).unwrap(), original_yaml);
    assert!(core
        .validate_profile_content(&local_protocol_profile("direct"))
        .await
        .is_ok());
    assert!(core
        .validate_profile_content("proxy-groups: [")
        .await
        .is_err());

    core.update_profile_content(&id, &local_protocol_profile("direct"))
        .await
        .unwrap();
    let snapshot = core.snapshot().unwrap();
    let proxy_group = snapshot
        .proxy_groups
        .iter()
        .find(|group| group.name == "Proxy")
        .expect("Proxy group");
    assert!(proxy_group
        .proxies
        .iter()
        .any(|proxy| proxy.name == "DIRECT"));

    core.restore_profile_backup(&id).await.unwrap();
    let snapshot = core.snapshot().unwrap();
    let proxy_group = snapshot
        .proxy_groups
        .iter()
        .find(|group| group.name == "Proxy")
        .expect("Proxy group");
    assert!(proxy_group
        .proxies
        .iter()
        .any(|proxy| proxy.name == "HTTP-MOCK"));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn deleting_active_profile_reloads_next_or_clears_engine() {
    let root = std::env::temp_dir().join(format!(
        "paws-core-profile-delete-active-test-{}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let core = CoreHandle::new_with_profile_root(root);
    let direct_id = core
        .import_profile_from_content(
            "direct",
            "local-file",
            &local_protocol_profile("direct"),
            None,
        )
        .await
        .unwrap();
    let http_id = core
        .import_profile_from_content("http", "local-file", &local_protocol_profile("http"), None)
        .await
        .unwrap();

    core.reload_config(&direct_id).await.unwrap();
    assert_eq!(
        core.snapshot().unwrap().active_profile.as_deref(),
        Some(direct_id.as_str())
    );

    core.delete_profile(&direct_id).await.unwrap();
    let snapshot = core.snapshot().unwrap();
    assert_eq!(snapshot.active_profile.as_deref(), Some(http_id.as_str()));
    assert!(snapshot.engine_loaded);
    assert!(snapshot
        .proxy_groups
        .iter()
        .any(|group| group.proxies.iter().any(|proxy| proxy.name == "HTTP-MOCK")));

    core.delete_profile(&http_id).await.unwrap();
    let snapshot = core.snapshot().unwrap();
    assert!(snapshot.active_profile.is_none());
    assert!(!snapshot.engine_loaded);
    assert!(snapshot.proxy_groups.is_empty());
    assert!(snapshot.providers.is_empty());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn refresh_all_profiles_continues_after_single_failure() {
    let root = std::env::temp_dir().join(format!(
        "paws-core-refresh-all-test-{}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let core = CoreHandle::new_with_profile_root(root);
    let (good_url, bad_url) =
        spawn_profile_refresh_http_server(local_protocol_profile("direct")).await;
    let good_id = core
        .import_profile_from_content(
            "good",
            &good_url,
            &local_protocol_profile("http"),
            Some(good_url.clone()),
        )
        .await
        .unwrap();
    let bad_id = core
        .import_profile_from_content(
            "bad",
            &bad_url,
            &local_protocol_profile("http"),
            Some(bad_url.clone()),
        )
        .await
        .unwrap();

    without_test_geodata(&core, &good_id);
    core.reload_config(&good_id).await.unwrap();
    assert!(
        core.refresh_all_profiles()
            .await
            .unwrap()
            .active_config_changed
    );
    let tunnel = core.lock_state().unwrap().tunnel.clone().unwrap();
    assert!(
        !core
            .refresh_all_profiles()
            .await
            .unwrap()
            .active_config_changed
    );
    assert!(Arc::ptr_eq(
        tunnel.inner(),
        core.lock_state().unwrap().tunnel.as_ref().unwrap().inner()
    ));

    let good_yaml = core.profile_raw_yaml(&good_id).unwrap();
    let bad_yaml = core.profile_raw_yaml(&bad_id).unwrap();
    assert!(!good_yaml.contains("HTTP-MOCK"));
    assert!(good_yaml.contains("MATCH,DIRECT"));
    assert!(bad_yaml.contains("HTTP-MOCK"));

    let snapshot = core.snapshot().unwrap();
    let good_profile = snapshot
        .profiles
        .iter()
        .find(|profile| profile.id == good_id)
        .expect("good profile summary");
    assert!(good_profile.last_refresh_at.is_some());
    assert!(good_profile.last_refresh_error.is_none());
    let bad_profile = snapshot
        .profiles
        .iter()
        .find(|profile| profile.id == bad_id)
        .expect("bad profile summary");
    assert!(bad_profile.last_refresh_at.is_some());
    assert!(bad_profile
        .last_refresh_error
        .as_deref()
        .unwrap_or_default()
        .contains("profile refresh failed"));
    let proxy_group = snapshot
        .proxy_groups
        .iter()
        .find(|group| group.name == "Proxy")
        .expect("Proxy group");
    assert!(proxy_group
        .proxies
        .iter()
        .any(|proxy| proxy.name == "DIRECT"));
    assert!(snapshot.logs.iter().any(|log| {
        log.level == "warning" && log.message.contains("profile refresh failed: bad")
    }));
    assert!(snapshot.logs.iter().any(|log| {
        log.level == "info"
            && log
                .message
                .contains("profile refresh all finished: 1 succeeded, 1 failed")
    }));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn url_import_resolves_blank_names_before_committing_the_profile() {
    let root = tempfile::tempdir().unwrap();
    let core = CoreHandle::new_with_profile_root(root.path().to_owned());
    let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0))
        .await
        .unwrap();
    let address = listener.local_addr().unwrap();
    let cases = [
        (None, "with-title", "Remote Sub"),
        (Some(""), "with-title", "Remote Sub"),
        (Some(" \t "), "with-title", "Remote Sub"),
        (Some("  My subscription  "), "with-title", "My subscription"),
        (Some(""), "fallback.yaml", "fallback.yaml"),
        (Some(" \t "), "fallback.yaml", "fallback.yaml"),
    ];
    let server = tokio::spawn(async move {
        for _ in 0..cases.len() {
            let (mut stream, _) = listener.accept().await.unwrap();
            let mut request = Vec::new();
            while !request.ends_with(b"\r\n\r\n") {
                request.push(stream.read_u8().await.unwrap());
            }
            let title = if request.starts_with(b"GET /with-title ") {
                "profile-title: Remote%20Sub\r\n"
            } else {
                ""
            };
            let body = local_protocol_profile("direct");
            let response = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: text/yaml\r\n{title}Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len(),
            );
            stream.write_all(response.as_bytes()).await.unwrap();
        }
    });
    for (name, path, expected) in cases {
        let prepared = core
            .prepare_profile_import_from_url(
                &format!("http://{address}/{path}"),
                name.map(str::to_owned),
            )
            .await
            .unwrap();
        assert_eq!(prepared.name, expected, "name: {name:?}, path: {path}");
    }
    server.await.unwrap();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn subscription_userinfo_header_updates_profile_summary() {
    let root = std::env::temp_dir().join(format!(
        "paws-core-sub-userinfo-test-{}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let core = CoreHandle::new_with_profile_root(root);
    let url = spawn_subscription_userinfo_http_server(local_protocol_profile("direct")).await;

    let profile_id = core
        .import_profile_from_url_and_activate_checked(
            &url,
            None,
            core.snapshot().unwrap().config_revision,
        )
        .await
        .unwrap()
        .profile_id;
    let snapshot = core.snapshot().unwrap();
    let profile = snapshot
        .profiles
        .iter()
        .find(|profile| profile.id == profile_id)
        .expect("profile summary");
    assert_eq!(profile.name, "Remote Sub");
    let info = profile
        .subscription_user_info
        .as_ref()
        .expect("subscription userinfo");
    assert_eq!(info.upload_bytes, 100);
    assert_eq!(info.download_bytes, 200);
    assert_eq!(info.total_bytes, Some(1000));
    assert_eq!(info.expire_at.as_deref(), Some("1893456000"));
    let metadata = profile
        .subscription_metadata
        .as_ref()
        .expect("subscription metadata");
    assert_eq!(metadata.title.as_deref(), Some("Remote Sub"));
    assert_eq!(metadata.update_interval_hours, Some(12));
    assert_eq!(
        metadata.web_page_url.as_deref(),
        Some("https://example.test/portal")
    );
    assert_eq!(
        metadata.support_url.as_deref(),
        Some("https://example.test/support")
    );

    let tunnel = core.lock_state().unwrap().tunnel.clone().unwrap();
    let revision = core.command_context().unwrap().config_revision;
    assert!(
        !core
            .refresh_profile(&profile_id)
            .await
            .unwrap()
            .active_config_changed
    );
    assert!(Arc::ptr_eq(
        tunnel.inner(),
        core.lock_state().unwrap().tunnel.as_ref().unwrap().inner()
    ));
    assert!(
        core.command_context().unwrap().config_revision > revision,
        "metadata still invalidates stale editors and updates profile cards"
    );
    let snapshot = core.snapshot().unwrap();
    let profile = snapshot
        .profiles
        .iter()
        .find(|profile| profile.id == profile_id)
        .expect("profile summary after refresh");
    let info = profile
        .subscription_user_info
        .as_ref()
        .expect("subscription userinfo after refresh");
    assert_eq!(info.upload_bytes, 300);
    assert_eq!(info.download_bytes, 400);
    assert_eq!(info.total_bytes, Some(2000));
    assert_eq!(info.expire_at.as_deref(), Some("1896048000"));
    let metadata = profile
        .subscription_metadata
        .as_ref()
        .expect("subscription metadata after refresh");
    assert_eq!(metadata.title.as_deref(), Some("Remote Sub Updated"));
    assert_eq!(metadata.update_interval_hours, Some(24));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn subscription_metadata_comment_fills_missing_header_fields() {
    let root = std::env::temp_dir().join(format!(
        "paws-core-sub-comment-metadata-test-{}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let core = CoreHandle::new_with_profile_root(root);
    let body = format!(
            "{}\n{}",
            "# profile-title=Body%20Title; profile-update-interval=6; profile-web-page-url=https://example.test/body; support-url=https://example.test/help",
            local_protocol_profile("direct")
        );
    let url = spawn_subscription_metadata_comment_http_server(body).await;

    let profile_id = core
        .import_profile_from_url_and_activate_checked(
            &url,
            None,
            core.snapshot().unwrap().config_revision,
        )
        .await
        .unwrap()
        .profile_id;
    let snapshot = core.snapshot().unwrap();
    let profile = snapshot
        .profiles
        .iter()
        .find(|profile| profile.id == profile_id)
        .expect("profile summary");
    assert_eq!(profile.name, "Header Title");
    let metadata = profile
        .subscription_metadata
        .as_ref()
        .expect("subscription metadata");
    assert_eq!(metadata.title.as_deref(), Some("Header Title"));
    assert_eq!(metadata.update_interval_hours, Some(6));
    assert_eq!(
        metadata.web_page_url.as_deref(),
        Some("https://example.test/body")
    );
    assert_eq!(
        metadata.support_url.as_deref(),
        Some("https://example.test/help")
    );
}

#[test]
fn content_disposition_title_is_used_as_subscription_metadata_title() {
    let mut headers = reqwest::header::HeaderMap::new();
    headers.insert(
        "content-disposition",
        reqwest::header::HeaderValue::from_static(
            "attachment; filename*=UTF-8''%E8%BF%9C%E7%A8%8B.yaml",
        ),
    );
    headers.insert(
        "profile-update-interval",
        reqwest::header::HeaderValue::from_static("24"),
    );

    let metadata = subscription_metadata_from_headers(&headers).expect("metadata");
    assert_eq!(metadata.title.as_deref(), Some("远程.yaml"));
    assert_eq!(metadata.update_interval_hours, Some(24));
    assert_eq!(
        subscription_profile_name_from_headers(&headers).as_deref(),
        Some("远程.yaml")
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn feature_gated_proxy_types_are_loaded() {
    let root = std::env::temp_dir().join(format!(
        "paws-core-protocol-feature-test-{}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let core = CoreHandle::new_with_profile_root(root);
    let profile = r#"
mixed-port: 7890
mode: rule
log-level: info
dns:
  enable: true
  listen: 127.0.0.1:1053
  nameserver:
    - 1.1.1.1
proxies:
  - name: TROJAN-MOCK
    type: trojan
    server: 127.0.0.1
    port: 443
    password: test-trojan-password
    sni: localhost
    skip-cert-verify: true
    udp: false
  - name: VLESS-MOCK
    type: vless
    server: 127.0.0.1
    port: 443
    uuid: b831381d-6324-4d53-ad4f-8cda48b30811
    tls: false
    udp: false
proxy-groups:
  - name: Proxy
    type: select
    proxies:
      - TROJAN-MOCK
      - VLESS-MOCK
      - DIRECT
rules:
  - MATCH,Proxy
"#;
    let id = core
        .import_profile_from_content("feature-gated", "test", profile, None)
        .await
        .unwrap();

    without_test_geodata(&core, &id);
    core.reload_config(&id).await.unwrap();
    let snapshot = core.snapshot().unwrap();
    let proxy_group = snapshot
        .proxy_groups
        .iter()
        .find(|group| group.name == "Proxy")
        .expect("Proxy group");
    assert!(proxy_group
        .proxies
        .iter()
        .any(|proxy| proxy.name == "TROJAN-MOCK"));
    assert!(proxy_group
        .proxies
        .iter()
        .any(|proxy| proxy.name == "VLESS-MOCK"));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn share_link_subscription_imports_before_meow_validation() {
    let root = std::env::temp_dir().join(format!(
        "paws-core-share-subscription-test-{}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let core = CoreHandle::new_with_profile_root(root);
    let links = "\
vless://b831381d-6324-4d53-ad4f-8cda48b30811@127.0.0.1:443?type=tcp&security=none#VLESS-MOCK
trojan://test-trojan-password@127.0.0.1:443?sni=localhost&allowInsecure=1#TROJAN-MOCK
";
    let encoded = base64::engine::general_purpose::STANDARD.encode(links);
    let id = core
        .import_profile_from_content(
            "share-subscription",
            "https://example.test/sub",
            &encoded,
            Some("https://example.test/sub".to_owned()),
        )
        .await
        .unwrap();

    without_test_geodata(&core, &id);
    core.reload_config(&id).await.unwrap();
    let snapshot = core.snapshot().unwrap();
    let proxy_group = snapshot
        .proxy_groups
        .iter()
        .find(|group| group.name == "Proxy")
        .expect("Proxy group");
    assert!(proxy_group
        .proxies
        .iter()
        .any(|proxy| proxy.name == "VLESS-MOCK"));
    assert!(proxy_group
        .proxies
        .iter()
        .any(|proxy| proxy.name == "TROJAN-MOCK"));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn share_link_transport_options_reload_with_meow_config() {
    let root = std::env::temp_dir().join(format!(
        "paws-core-share-transport-test-{}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let core = CoreHandle::new_with_profile_root(root);
    let links = "\
vless://b831381d-6324-4d53-ad4f-8cda48b30811@127.0.0.1:443?type=ws&security=tls&sni=localhost&host=localhost&path=%2Fws&client-fingerprint=chrome&alpn=http%2F1.1&ed=2048&eh=Sec-WebSocket-Protocol&tfo=1#VLESS-WS
vless://b831381d-6324-4d53-ad4f-8cda48b30811@127.0.0.1:443?network=ws&security=tls&serverName=localhost&wsHost=localhost&wsPath=%2Falias-ws&fingerprint=chrome&allow-insecure=allow#VLESS-WS-ALIAS
vless://b831381d-6324-4d53-ad4f-8cda48b30811@127.0.0.1:443?type=h2&security=tls&sni=localhost&host=localhost,alt.localhost&path=%2Fh2#VLESS-H2
vless://b831381d-6324-4d53-ad4f-8cda48b30811@127.0.0.1:443?type=httpupgrade&security=tls&sni=localhost&host=localhost&path=%2Fupgrade#VLESS-HTTPUPGRADE
vless://b831381d-6324-4d53-ad4f-8cda48b30811@127.0.0.1:443?type=tcp&security=tls&sni=localhost&flow=xtls-rprx-vision&allowInsecure=1#VLESS-VISION
vless://b831381d-6324-4d53-ad4f-8cda48b30811@127.0.0.1:443?type=tcp&tls=true&sni=localhost#VLESS-TLS-QUERY
vless://b831381d-6324-4d53-ad4f-8cda48b30811@127.0.0.1:443?type=tcp&encryption=none#VLESS-ENCRYPTION-NONE
vless://b831381d-6324-4d53-ad4f-8cda48b30811@127.0.0.1:443?type=tcp&udp=false#VLESS-UDP-OFF
http://user:pass@127.0.0.1:8080?headers=User-Agent%3DPaws%3BProxy-Authorization%3DBearer%20token#HTTP-SHARE
socks5://sock:sockpass@127.0.0.1:1080?tls=true&skip-cert-verify=true&udp=true&fastOpen=true#SOCKS5-SHARE
ss://YWVzLTI1Ni1nY206cGFzc3dvcmQ@127.0.0.1:8388?plugin=obfs-local%3Bobfs%3Dhttp%3Bobfs-host%3Dlocalhost&TFO=true#SS-OBFS
ss://YWVzLTI1Ni1nY206cGFzc3dvcmQ@127.0.0.1:8389?plugin=v2ray-plugin%3Bmode%3Dwebsocket%3Bhost%3Dlocalhost%3Bpath%3D%2Fss-ws%3Btls#SS-V2RAY
ss://YWVzLTI1Ni1nY206cGFzc3dvcmQ@127.0.0.1:8390?plugin=Simple-Obfs%3Bobfs%3Dhttp%3Bobfs-host%3Dlocalhost#SS-OBFS-CASE
";
    let id = core
        .import_profile_from_content("share-transport", "clipboard", links, None)
        .await
        .unwrap();

    without_test_geodata(&core, &id);
    core.reload_config(&id).await.unwrap();
    let proxy_group = core
        .snapshot()
        .unwrap()
        .proxy_groups
        .into_iter()
        .find(|group| group.name == "Proxy")
        .expect("Proxy group");
    assert!(proxy_group
        .proxies
        .iter()
        .any(|proxy| proxy.name == "VLESS-WS"));
    assert!(proxy_group
        .proxies
        .iter()
        .any(|proxy| proxy.name == "VLESS-WS-ALIAS"));
    assert!(proxy_group
        .proxies
        .iter()
        .any(|proxy| proxy.name == "VLESS-H2"));
    assert!(proxy_group
        .proxies
        .iter()
        .any(|proxy| proxy.name == "VLESS-HTTPUPGRADE"));
    assert!(proxy_group
        .proxies
        .iter()
        .any(|proxy| proxy.name == "VLESS-VISION"));
    assert!(proxy_group
        .proxies
        .iter()
        .any(|proxy| proxy.name == "VLESS-TLS-QUERY"));
    assert!(proxy_group
        .proxies
        .iter()
        .any(|proxy| proxy.name == "VLESS-ENCRYPTION-NONE"));
    assert!(proxy_group
        .proxies
        .iter()
        .any(|proxy| proxy.name == "VLESS-UDP-OFF"));
    assert!(proxy_group
        .proxies
        .iter()
        .any(|proxy| proxy.name == "HTTP-SHARE"));
    assert!(proxy_group
        .proxies
        .iter()
        .any(|proxy| proxy.name == "SOCKS5-SHARE"));
    assert!(proxy_group
        .proxies
        .iter()
        .any(|proxy| proxy.name == "SS-OBFS"));
    assert!(proxy_group
        .proxies
        .iter()
        .any(|proxy| proxy.name == "SS-V2RAY"));
    assert!(proxy_group
        .proxies
        .iter()
        .any(|proxy| proxy.name == "SS-OBFS-CASE"));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn backend_neutral_import_preserves_transports_but_meow_runtime_rejects_them() {
    let root = std::env::temp_dir().join(format!(
        "paws-core-transport-contract-test-{}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let core = CoreHandle::new_with_profile_root(root);
    let trojan_grpc = "trojan://password@example.test:443?type=grpc&serviceName=svc&sni=edge.example.test#TROJAN-GRPC";
    let id = core
        .import_profile_from_content("unsupported", "clipboard", trojan_grpc, None)
        .await
        .unwrap();
    let raw = core.profile_raw_yaml(&id).unwrap();
    let error = load_meow_config(&raw)
        .await
        .err()
        .expect("Meow must not silently ignore Trojan grpc")
        .to_string();
    assert!(error.contains("Trojan network 'grpc' is not implemented"));

    let ws_h2 = r#"
proxies:
  - name: WS-H2
    type: vless
    server: edge.example.test
    port: 443
    uuid: b831381d-6324-4d53-ad4f-8cda48b30811
    tls: true
    network: ws
    alpn: [h2, http/1.1]
    ws-opts:
      headers:
        Host: cdn.example.test
proxy-groups:
  - name: Proxy
    type: select
    proxies: [WS-H2]
rules: [MATCH,Proxy]
"#;
    core.validate_profile_content(ws_h2).await.unwrap();
    let error = load_meow_config(ws_h2)
        .await
        .err()
        .expect("Meow must reject its unsupported ALPN")
        .to_string();
    assert!(error.contains("WebSocket ALPN must be exactly http/1.1"));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn generated_local_protocol_profiles_import_and_populate_proxy_groups() {
    let root = std::env::temp_dir().join(format!(
        "paws-core-generated-profiles-test-{}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let core = CoreHandle::new_with_profile_root(root);
    let cases = [
        ("direct", "DIRECT"),
        ("http", "HTTP-MOCK"),
        ("http-auth", "HTTP-AUTH-MOCK"),
        ("http-bad-auth", "HTTP-BAD-AUTH-MOCK"),
        ("http-down", "HTTP-DOWN-MOCK"),
        ("socks5", "SOCKS5-MOCK"),
        ("socks5-auth", "SOCKS5-AUTH-MOCK"),
        ("socks5-bad-auth", "SOCKS5-BAD-AUTH-MOCK"),
        ("ss", "SS-MOCK"),
        ("ss-bad-password", "SS-BAD-PASSWORD-MOCK"),
        ("trojan", "TROJAN-MOCK"),
        ("trojan-bad-password", "TROJAN-BAD-PASSWORD-MOCK"),
        ("vless", "VLESS-MOCK"),
        ("vless-bad-uuid", "VLESS-BAD-UUID-MOCK"),
    ];

    for (mode, expected_proxy) in cases {
        let profile = local_protocol_profile(mode);
        let id = core
            .import_profile_from_content(mode, "local-file", &profile, None)
            .await
            .unwrap_or_else(|err| panic!("{mode} profile should import: {err}"));

        core.reload_config(&id)
            .await
            .unwrap_or_else(|err| panic!("{mode} profile should reload: {err}"));
        let snapshot = core.snapshot().unwrap();
        assert_eq!(snapshot.active_profile.as_deref(), Some(id.as_str()));
        assert!(snapshot.profiles.iter().any(|profile| profile.id == id));
        let proxy_group = snapshot
            .proxy_groups
            .iter()
            .find(|group| group.name == "Proxy")
            .unwrap_or_else(|| panic!("{mode} profile should expose Proxy group"));
        assert!(
            proxy_group
                .proxies
                .iter()
                .any(|proxy| proxy.name == expected_proxy),
            "{mode} profile should expose {expected_proxy}"
        );
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn shadowsocks_proxy_echo_roundtrip_and_bad_password_fails() {
    let root = std::env::temp_dir().join(format!(
        "paws-core-ss-echo-test-{}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let core = CoreHandle::new_with_profile_root(root);
    let echo_addr = spawn_tcp_echo_server().await;
    let ss_addr = spawn_shadowsocks_proxy().await;
    let good_profile =
        local_protocol_profile_with_ports("ss", "127.0.0.1", echo_addr.port(), ss_addr.port());
    let good_id = core
        .import_profile_from_content("ss", "local-file", &good_profile, None)
        .await
        .unwrap();
    without_test_geodata(&core, &good_id);
    core.reload_config(&good_id).await.unwrap();

    let health_url = spawn_healthcheck_http_server().await;
    let delay = core
        .test_proxy_delay("SS-MOCK", Some(&health_url), Some(1000))
        .await
        .unwrap();
    assert!(delay < 1000);
    let echoed = core
        .test_proxy_echo(
            "SS-MOCK",
            &format!("http://{echo_addr}"),
            "paws-ss-echo",
            Some(1000),
        )
        .await
        .unwrap();
    assert_eq!(echoed, "paws-ss-echo");

    let bad_profile = local_protocol_profile_with_ports(
        "ss-bad-password",
        "127.0.0.1",
        echo_addr.port(),
        ss_addr.port(),
    );
    let bad_id = core
        .import_profile_from_content("ss-bad-password", "local-file", &bad_profile, None)
        .await
        .unwrap();
    core.reload_config(&bad_id).await.unwrap();

    let err = core
        .test_proxy_echo(
            "SS-BAD-PASSWORD-MOCK",
            &format!("http://{echo_addr}"),
            "paws-ss-echo",
            Some(300),
        )
        .await
        .unwrap_err();
    assert!(err.to_string().contains("echo test"));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn http_and_socks5_auth_echo_roundtrip_and_bad_credentials_fail() {
    let root = std::env::temp_dir().join(format!(
        "paws-core-http-socks-echo-test-{}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let core = CoreHandle::new_with_profile_root(root);
    let echo_addr = spawn_tcp_echo_server().await;

    let http_addr =
        spawn_http_connect_proxy(Some("Proxy-Authorization: Basic YWxpY2U6czNjcjN0")).await;
    let http_profile = local_protocol_profile_with_ports(
        "http-auth",
        "127.0.0.1",
        echo_addr.port(),
        http_addr.port(),
    );
    let http_id = core
        .import_profile_from_content("http-auth", "local-file", &http_profile, None)
        .await
        .unwrap();
    without_test_geodata(&core, &http_id);
    core.reload_config(&http_id).await.unwrap();
    let http_health_url = spawn_healthcheck_http_server().await;
    assert!(
        core.test_proxy_delay("HTTP-AUTH-MOCK", Some(&http_health_url), Some(1000))
            .await
            .unwrap()
            < 1000
    );
    assert_eq!(
        core.test_proxy_echo(
            "HTTP-AUTH-MOCK",
            &format!("http://{echo_addr}"),
            "paws-http-echo",
            Some(1000),
        )
        .await
        .unwrap(),
        "paws-http-echo"
    );

    let bad_http_profile = local_protocol_profile_with_ports(
        "http-bad-auth",
        "127.0.0.1",
        echo_addr.port(),
        http_addr.port(),
    );
    let bad_http_id = core
        .import_profile_from_content("http-bad-auth", "local-file", &bad_http_profile, None)
        .await
        .unwrap();
    core.reload_config(&bad_http_id).await.unwrap();
    let err = core
        .test_proxy_echo(
            "HTTP-BAD-AUTH-MOCK",
            &format!("http://{echo_addr}"),
            "paws-http-echo",
            Some(300),
        )
        .await
        .unwrap_err();
    assert!(err.to_string().contains("echo test"));

    let socks_addr = spawn_socks5_proxy(Some((b"bob", b"hunter2"))).await;
    let socks_profile = local_protocol_profile_with_ports(
        "socks5-auth",
        "127.0.0.1",
        echo_addr.port(),
        socks_addr.port(),
    );
    let socks_id = core
        .import_profile_from_content("socks5-auth", "local-file", &socks_profile, None)
        .await
        .unwrap();
    core.reload_config(&socks_id).await.unwrap();
    let socks_health_url = spawn_healthcheck_http_server().await;
    assert!(
        core.test_proxy_delay("SOCKS5-AUTH-MOCK", Some(&socks_health_url), Some(1000))
            .await
            .unwrap()
            < 1000
    );
    assert_eq!(
        core.test_proxy_echo(
            "SOCKS5-AUTH-MOCK",
            &format!("http://{echo_addr}"),
            "paws-socks-echo",
            Some(1000),
        )
        .await
        .unwrap(),
        "paws-socks-echo"
    );

    let bad_socks_profile = local_protocol_profile_with_ports(
        "socks5-bad-auth",
        "127.0.0.1",
        echo_addr.port(),
        socks_addr.port(),
    );
    let bad_socks_id = core
        .import_profile_from_content("socks5-bad-auth", "local-file", &bad_socks_profile, None)
        .await
        .unwrap();
    core.reload_config(&bad_socks_id).await.unwrap();
    let err = core
        .test_proxy_echo(
            "SOCKS5-BAD-AUTH-MOCK",
            &format!("http://{echo_addr}"),
            "paws-socks-echo",
            Some(300),
        )
        .await
        .unwrap_err();
    assert!(err.to_string().contains("echo test"));
}

fn local_protocol_profile(mode: &str) -> String {
    local_protocol_profile_with_ports(mode, "127.0.0.1", 58197, 58198)
}

fn local_protocol_profile_with_ports(
    mode: &str,
    host: &str,
    echo_port: u16,
    proxy_port: u16,
) -> String {
    let template_path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../local-protocol-tests/profiles")
        .join(format!("{mode}.yaml.in"));
    std::fs::read_to_string(template_path)
        .unwrap()
        .replace("dns:\n", "dns:\n  nameserver-policy: {}\n")
        .replace("{{HOST}}", host)
        .replace("{{ECHO_PORT}}", &echo_port.to_string())
        .replace("{{PROXY_PORT}}", &proxy_port.to_string())
}

async fn spawn_tcp_echo_server() -> SocketAddr {
    let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0))
        .await
        .unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        loop {
            let Ok((mut stream, _)) = listener.accept().await else {
                break;
            };
            tokio::spawn(async move {
                let mut buffer = [0_u8; 16 * 1024];
                loop {
                    let Ok(n) = stream.read(&mut buffer).await else {
                        break;
                    };
                    if n == 0 {
                        break;
                    }
                    if stream.write_all(&buffer[..n]).await.is_err() {
                        break;
                    }
                }
            });
        }
    });
    addr
}

async fn spawn_shadowsocks_proxy() -> SocketAddr {
    use shadowsocks::config::{ServerConfig, ServerType};
    use shadowsocks::context::Context;
    use shadowsocks::crypto::CipherKind;
    use shadowsocks::relay::socks5::Address;
    use shadowsocks::ProxyListener;

    let config = ServerConfig::new(
        "127.0.0.1:0".parse::<SocketAddr>().unwrap(),
        "test-shadowsocks-password",
        CipherKind::AES_128_GCM,
    )
    .unwrap();
    let listener = ProxyListener::bind(Context::new_shared(ServerType::Server), &config)
        .await
        .unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        loop {
            let Ok((mut inbound, _peer)) = listener.accept().await else {
                break;
            };
            tokio::spawn(async move {
                let target = match inbound.handshake().await {
                    Ok(Address::SocketAddress(addr)) => addr,
                    Ok(Address::DomainNameAddress(host, port)) => {
                        if host == "localhost" || host == "127.0.0.1" {
                            SocketAddr::from(([127, 0, 0, 1], port))
                        } else {
                            return;
                        }
                    }
                    Err(_) => return,
                };
                let Ok(mut outbound) = tokio::net::TcpStream::connect(target).await else {
                    return;
                };
                let _ = tokio::io::copy_bidirectional(&mut inbound, &mut outbound).await;
            });
        }
    });
    addr
}

async fn spawn_http_connect_proxy(required_auth_header: Option<&'static str>) -> SocketAddr {
    let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0))
        .await
        .unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        loop {
            let Ok((mut inbound, _)) = listener.accept().await else {
                break;
            };
            tokio::spawn(async move {
                let Ok(request) = read_http_proxy_request(&mut inbound).await else {
                    return;
                };
                let first_line = request.lines().next().unwrap_or_default();
                let mut parts = first_line.split_whitespace();
                if !parts.next().is_some_and(|method| method == "CONNECT") {
                    let _ = inbound
                        .write_all(b"HTTP/1.1 405 Method Not Allowed\r\n\r\n")
                        .await;
                    return;
                }
                let Some(authority) = parts.next() else {
                    return;
                };
                if let Some(required) = required_auth_header {
                    if !request.contains(required)
                        || !request.contains("X-Paws-Test: local-protocol")
                    {
                        let _ = inbound
                            .write_all(b"HTTP/1.1 407 Proxy Authentication Required\r\n\r\n")
                            .await;
                        return;
                    }
                }
                let Some(target) = parse_local_authority(authority) else {
                    return;
                };
                let Ok(mut outbound) = tokio::net::TcpStream::connect(target).await else {
                    return;
                };
                let _ = inbound
                    .write_all(b"HTTP/1.1 200 Connection established\r\n\r\n")
                    .await;
                let _ = tokio::io::copy_bidirectional(&mut inbound, &mut outbound).await;
            });
        }
    });
    addr
}

async fn read_http_proxy_request(
    stream: &mut tokio::net::TcpStream,
) -> Result<String, std::io::Error> {
    let mut bytes = Vec::with_capacity(1024);
    let mut one = [0_u8; 1];
    while bytes.len() < 16 * 1024 {
        let n = stream.read(&mut one).await?;
        if n == 0 {
            break;
        }
        bytes.push(one[0]);
        if bytes.ends_with(b"\r\n\r\n") {
            break;
        }
    }
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

async fn spawn_socks5_proxy(required_auth: Option<(&'static [u8], &'static [u8])>) -> SocketAddr {
    let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0))
        .await
        .unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        loop {
            let Ok((mut inbound, _)) = listener.accept().await else {
                break;
            };
            tokio::spawn(async move {
                let mut greeting = [0_u8; 2];
                if inbound.read_exact(&mut greeting).await.is_err() || greeting[0] != 0x05 {
                    return;
                }
                let mut methods = vec![0_u8; greeting[1] as usize];
                if inbound.read_exact(&mut methods).await.is_err() {
                    return;
                }
                let method = if required_auth.is_some() {
                    0x02
                } else if methods.contains(&0x00) {
                    0x00
                } else {
                    0xff
                };
                if inbound.write_all(&[0x05, method]).await.is_err() || method == 0xff {
                    return;
                }
                if let Some((expected_user, expected_pass)) = required_auth {
                    if !read_socks5_auth(&mut inbound, expected_user, expected_pass).await {
                        return;
                    }
                }
                let Some(target) = read_socks5_connect_target(&mut inbound).await else {
                    return;
                };
                let Ok(mut outbound) = tokio::net::TcpStream::connect(target).await else {
                    return;
                };
                let _ = inbound
                    .write_all(&[0x05, 0x00, 0x00, 0x01, 0, 0, 0, 0, 0, 0])
                    .await;
                let _ = tokio::io::copy_bidirectional(&mut inbound, &mut outbound).await;
            });
        }
    });
    addr
}

async fn read_socks5_auth(
    inbound: &mut tokio::net::TcpStream,
    expected_user: &[u8],
    expected_pass: &[u8],
) -> bool {
    let mut auth_hdr = [0_u8; 2];
    if inbound.read_exact(&mut auth_hdr).await.is_err() || auth_hdr[0] != 0x01 {
        return false;
    }
    let mut user = vec![0_u8; auth_hdr[1] as usize];
    if inbound.read_exact(&mut user).await.is_err() {
        return false;
    }
    let mut pass_len = [0_u8; 1];
    if inbound.read_exact(&mut pass_len).await.is_err() {
        return false;
    }
    let mut pass = vec![0_u8; pass_len[0] as usize];
    if inbound.read_exact(&mut pass).await.is_err() {
        return false;
    }
    let ok = user == expected_user && pass == expected_pass;
    let _ = inbound
        .write_all(&[0x01, if ok { 0x00 } else { 0x01 }])
        .await;
    ok
}

async fn read_socks5_connect_target(inbound: &mut tokio::net::TcpStream) -> Option<SocketAddr> {
    let mut header = [0_u8; 4];
    if inbound.read_exact(&mut header).await.is_err() || header[0] != 0x05 || header[1] != 0x01 {
        return None;
    }
    match header[3] {
        0x01 => {
            let mut octets = [0_u8; 4];
            inbound.read_exact(&mut octets).await.ok()?;
            let port = read_u16(inbound).await?;
            Some(SocketAddr::from((octets, port)))
        }
        0x03 => {
            let mut len = [0_u8; 1];
            inbound.read_exact(&mut len).await.ok()?;
            let mut host = vec![0_u8; len[0] as usize];
            inbound.read_exact(&mut host).await.ok()?;
            let port = read_u16(inbound).await?;
            let host = String::from_utf8_lossy(&host);
            parse_local_authority(&format!("{host}:{port}"))
        }
        _ => None,
    }
}

async fn read_u16(inbound: &mut tokio::net::TcpStream) -> Option<u16> {
    let mut port = [0_u8; 2];
    inbound.read_exact(&mut port).await.ok()?;
    Some(u16::from_be_bytes(port))
}

fn parse_local_authority(authority: &str) -> Option<SocketAddr> {
    let (host, port) = authority.rsplit_once(':')?;
    let port = port.parse::<u16>().ok()?;
    match host.trim_matches(['[', ']']) {
        "localhost" | "127.0.0.1" => Some(SocketAddr::from(([127, 0, 0, 1], port))),
        "::1" => Some(SocketAddr::from(([0, 0, 0, 0, 0, 0, 0, 1], port))),
        _ => None,
    }
}

fn provider_proxy_yaml() -> &'static str {
    r#"
proxies:
  - name: PROVIDER-HTTP
    type: http
    server: 127.0.0.1
    port: 9
"#
}

fn provider_profile_yaml(import_provider_path: &std::path::Path) -> String {
    format!(
        r#"
mixed-port: 7890
mode: rule
log-level: info
external-controller: 127.0.0.1:9090
dns:
  enable: true
  listen: 127.0.0.1:1053
  nameserver:
    - 1.1.1.1
proxy-providers:
  LocalProxyProvider:
    type: file
    path: "{}"
rule-providers:
  LocalRuleProvider:
    type: inline
    behavior: classical
    payload:
      - DOMAIN-SUFFIX,provider.example,DIRECT
proxies: []
proxy-groups:
  - name: Proxy
    type: select
    use:
      - LocalProxyProvider
    proxies:
      - DIRECT
rules:
  - RULE-SET,LocalRuleProvider,DIRECT
  - MATCH,DIRECT
"#,
        import_provider_path.to_string_lossy()
    )
}

fn duplicate_provider_profile_yaml(import_provider_path: &std::path::Path) -> String {
    format!(
        r#"
mixed-port: 7890
mode: rule
log-level: info
external-controller: 127.0.0.1:9090
dns:
  enable: true
  listen: 127.0.0.1:1053
  nameserver:
    - 1.1.1.1
proxy-providers:
  Shared:
    type: file
    path: "{}"
rule-providers:
  Shared:
    type: inline
    behavior: classical
    payload:
      - DOMAIN-SUFFIX,provider.example,DIRECT
proxies: []
proxy-groups:
  - name: Proxy
    type: select
    use:
      - Shared
    proxies:
      - DIRECT
rules:
  - RULE-SET,Shared,DIRECT
  - MATCH,DIRECT
"#,
        import_provider_path.to_string_lossy()
    )
}

async fn spawn_healthcheck_http_server() -> String {
    let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0))
        .await
        .unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        if let Ok((mut stream, _)) = listener.accept().await {
            use tokio::io::{AsyncReadExt, AsyncWriteExt};
            let mut buffer = [0_u8; 1024];
            let _ = stream.read(&mut buffer).await;
            let _ = stream
                .write_all(b"HTTP/1.1 204 No Content\r\nContent-Length: 0\r\n\r\n")
                .await;
        }
    });
    format!("http://{addr}/generate_204")
}

async fn spawn_profile_refresh_http_server(good_body: String) -> (String, String) {
    let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0))
        .await
        .unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        for _ in 0..4 {
            let Ok((mut stream, _)) = listener.accept().await else {
                break;
            };
            use tokio::io::{AsyncReadExt, AsyncWriteExt};
            let mut buffer = [0_u8; 1024];
            let read = stream.read(&mut buffer).await.unwrap_or(0);
            let request = String::from_utf8_lossy(&buffer[..read]);
            if request.starts_with("GET /good ") {
                let response = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: text/yaml\r\nContent-Length: {}\r\n\r\n{}",
                    good_body.len(),
                    good_body
                );
                let _ = stream.write_all(response.as_bytes()).await;
            } else {
                let _ = stream
                    .write_all(b"HTTP/1.1 500 Internal Server Error\r\nContent-Length: 0\r\n\r\n")
                    .await;
            }
        }
    });
    (format!("http://{addr}/good"), format!("http://{addr}/bad"))
}

async fn spawn_subscription_userinfo_http_server(body: String) -> String {
    let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0))
        .await
        .unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        let headers = [
            (
                "upload=100; download=200; total=1000; expire=1893456000",
                "Remote%20Sub",
                "12",
            ),
            (
                "upload=300; download=400; total=2000; expire=1896048000",
                "Remote%20Sub%20Updated",
                "24",
            ),
        ];
        for (userinfo, title, interval) in headers {
            let Ok((mut stream, _)) = listener.accept().await else {
                break;
            };
            use tokio::io::{AsyncReadExt, AsyncWriteExt};
            let mut buffer = [0_u8; 1024];
            let _ = stream.read(&mut buffer).await;
            let response = format!(
                concat!(
                    "HTTP/1.1 200 OK\r\n",
                    "Content-Type: text/yaml\r\n",
                    "Subscription-Userinfo: {}\r\n",
                    "Profile-Title: {}\r\n",
                    "Profile-Update-Interval: {}\r\n",
                    "Profile-Web-Page-Url: https://example.test/portal\r\n",
                    "Support-Url: https://example.test/support\r\n",
                    "Content-Length: {}\r\n\r\n{}"
                ),
                userinfo,
                title,
                interval,
                body.len(),
                body
            );
            let _ = stream.write_all(response.as_bytes()).await;
        }
    });
    format!("http://{addr}/sub.yaml")
}

async fn spawn_subscription_metadata_comment_http_server(body: String) -> String {
    let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0))
        .await
        .unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        let Ok((mut stream, _)) = listener.accept().await else {
            return;
        };
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let mut buffer = [0_u8; 1024];
        let _ = stream.read(&mut buffer).await;
        let response = format!(
            concat!(
                "HTTP/1.1 200 OK\r\n",
                "Content-Type: text/yaml\r\n",
                "Profile-Title: Header%20Title\r\n",
                "Content-Length: {}\r\n\r\n{}"
            ),
            body.len(),
            body
        );
        let _ = stream.write_all(response.as_bytes()).await;
    });
    format!("http://{addr}/sub.yaml")
}

#[tokio::test]
async fn route_switch_cancels_existing_connections_but_same_mode_preserves_them() {
    let root = std::env::temp_dir().join(format!("paws-route-switch-{}", now_unix_nanos()));
    let core = CoreHandle::new_with_profile_root(root);
    let profile_id = core
        .import_profile_from_content(
            "Direct",
            "test",
            &paws_profile::default_runtime_yaml()
                .replace("      - DIRECT", "      - DIRECT\n      - REJECT"),
            None,
        )
        .await
        .unwrap();
    core.reload_config(&profile_id).await.unwrap();
    let tunnel = core.lock_state().unwrap().tunnel.clone().unwrap();
    track_test_connection(&tunnel, "old.example");
    core.set_mode(RuntimeMode::Direct).unwrap();
    assert_eq!(tunnel.statistics().active_connection_count(), 0);
    track_test_connection(&tunnel, "new.example");
    core.set_mode(RuntimeMode::Direct).unwrap();
    assert_eq!(tunnel.statistics().active_connection_count(), 1);
    core.select_proxy("Proxy", "REJECT").await.unwrap();
    assert_eq!(tunnel.statistics().active_connection_count(), 0);
    track_test_connection(&tunnel, "platform.example");
    {
        let mut state = core.lock_state().unwrap();
        core.sync_platform_vpn_control_locked(
            &mut state,
            PlatformVpnControl {
                mode: RuntimeMode::Rule,
                global_proxy: None,
                active_profile: Some(profile_id),
                proxy_selections: BTreeMap::new(),
                updated_at: now_unix_nanos(),
            },
        );
    }
    assert_eq!(tunnel.statistics().active_connection_count(), 0);
}

#[tokio::test]
async fn tinypaws_diagnostic_excludes_credentials_and_backup_restores_copies() {
    let root = std::env::temp_dir().join(format!("tinypaws-delivery-{}", now_unix_nanos()));
    let mut store = ProfileStore::open(&root).unwrap();
    let id = store
        .import_profile_content(
            "Tiny test",
            "local",
            "proxies: []\nproxy-groups: []\nrules: []\nsecret: PRIVATE_TEST_MARKER\n",
            Some("https://example.com/sub?token=PRIVATE_TEST_MARKER".into()),
        )
        .unwrap();
    store.set_active(&id).unwrap();
    let core = CoreHandle::new_with_profile_root(&root);
    log_recording::set_recording_enabled(&root, true).unwrap();
    {
        let mut state = core.lock_state().unwrap();
        state.mode = RuntimeMode::Global;
        state.observed_at_unix_nanos = 123;
        state.platform_vpn_running = true;
        state.platform_start_outcome = PlatformStartOutcome::Connected;
        state.platform_start_attempt_id = "diagnostic-owner".into();
        state.platform_network_protected = true;
        state.dns.handled_packets = 7;
        state.dns.cache_hits = 2;
        state.dns.cache_misses = 5;
        state.request_history = (0..83)
            .map(|index| {
                serde_json::from_value(serde_json::json!({
                    "id":format!("diag-{index:02}"), "host":"fixture.invalid",
                    "domain":"fixture.invalid", "domainSource":"dns",
                    "destinationIp":"192.0.2.1", "destinationPort":443,
                    "network":"tcp", "rule":"MATCH", "proxy":"DIRECT",
                    "uploadBytes":9, "downloadBytes":if index == 0 { 4 } else { 0 },
                    "active":index == 3, "updatedAt":"1"
                }))
                .unwrap()
            })
            .collect();
        for message in [
            "diag-00 BrokenPipe proxy-to-client write PRIVATE_TEST_MARKER",
            "diag-01 UnexpectedEof PRIVATE_TEST_MARKER",
            "diag-02 BrokenPipe PRIVATE_TEST_MARKER",
            "unmapped flow recovered PRIVATE_TEST_MARKER",
        ] {
            state.logs.push(warning_log(message));
        }
    }
    for (name, value) in [
        (
            "lifecycle.json",
            serde_json::json!({"phase":"fixture-phase"}),
        ),
        (
            "engine-session.json",
            serde_json::json!({"pid":42,"engine":"sing-box","password":"PRIVATE_TEST_MARKER"}),
        ),
        (
            "system-exits.json",
            serde_json::json!([{"event":"APP_KILLED","pid":42,"password":"PRIVATE_TEST_MARKER"}]),
        ),
        (
            "system-exits-vpn.json",
            serde_json::json!([{"event":"APP_KILLED","pid":43,"rawLog":"PRIVATE_TEST_MARKER"}]),
        ),
        (
            "vpn-process-evidence.json",
            serde_json::json!([{"capturedAtMs":1000,"pid":42,"rssKb":1024}]),
        ),
    ] {
        fs::write(root.join(name), serde_json::to_vec(&value).unwrap()).unwrap();
    }
    let expected = core.snapshot().unwrap();
    let report = core.diagnostic_report().unwrap();
    assert!(!report.contains("PRIVATE_TEST_MARKER"));
    assert!(!report.contains("example.com/sub"));
    let value: serde_json::Value = serde_json::from_str(&report).unwrap();
    let expected_keys: BTreeSet<_> = [
        "product",
        "version",
        "observedAtUnixNanos",
        "session",
        "vpnLifecycle",
        "vpnEstablished",
        "networkProtected",
        "mode",
        "dns",
        "physicalNetwork",
        "engineDecision",
        "engineEvidence",
        "preflight",
        "recentConnections",
        "logCounts",
        "lifecycle",
        "systemExitEvidence",
        "vpnProcessSummary",
        "vpnProcessEvidence",
        "limits",
        "privacy",
    ]
    .into_iter()
    .collect();
    assert_eq!(
        value
            .as_object()
            .unwrap()
            .keys()
            .map(String::as_str)
            .collect::<BTreeSet<_>>(),
        expected_keys
    );
    assert_eq!(value["product"], "Paws");
    assert_eq!(value["version"], APP_VERSION);
    assert_eq!(
        value["observedAtUnixNanos"],
        expected.observed_at_unix_nanos.to_string()
    );
    assert_eq!(value["session"], serde_json::json!(expected.vpn_session_id));
    assert_eq!(
        value["vpnLifecycle"],
        serde_json::json!(expected.vpn_lifecycle)
    );
    assert_eq!(value["vpnEstablished"], expected.vpn_running);
    assert_eq!(value["networkProtected"], expected.network_protected);
    assert_eq!(value["mode"], serde_json::json!(expected.mode));
    assert_eq!(value["dns"]["handledPackets"], 7);
    assert_eq!(value["dns"]["cacheHits"], 2);
    assert_eq!(value["dns"]["cacheMisses"], 5);
    let recent = value["recentConnections"].as_array().unwrap();
    assert_eq!(recent.len(), 80);
    assert_eq!(recent[0]["id"], "diag-00");
    assert_eq!(recent[79]["id"], "diag-79");
    assert_eq!(recent[0]["domain"], "fixture.invalid");
    assert_eq!(recent[0]["domainSource"], "dns");
    assert_eq!(recent[0]["destinationIp"], "192.0.2.1");
    assert_eq!(recent[0]["port"], 443);
    assert_eq!(recent[0]["uploadBytes"], 9);
    assert_eq!(recent[0]["downloadBytes"], 4);
    assert_eq!(recent[0]["endReason"], "client-side-write-broken-pipe");
    assert_eq!(recent[1]["endReason"], "unexpected-eof-see-local-log");
    assert_eq!(recent[2]["endReason"], "broken-pipe-direction-unconfirmed");
    assert_eq!(recent[3]["endReason"], "active");
    assert_eq!(recent[4]["endReason"], "ended-cause-not-recorded");
    assert_eq!(recent[0]["observation"], "return-traffic-observed");
    assert_eq!(
        recent[1]["observation"],
        "no-return-observed-not-proof-of-failure"
    );
    // Other tests can emit runtime logs concurrently; the seeded classifications
    // must be present without assuming the global bounded window is otherwise empty.
    assert!(value["logCounts"]["unexpectedEof"].as_u64().unwrap() >= 1);
    assert!(value["logCounts"]["brokenPipe"].as_u64().unwrap() >= 2);
    assert!(value["logCounts"]["domainRecovered"].as_u64().unwrap() >= 1);
    assert_eq!(value["lifecycle"]["phase"], "fixture-phase");
    assert_eq!(value["engineEvidence"]["session"]["pid"], 42);
    assert_eq!(value["systemExitEvidence"]["ui"][0]["pid"], 42);
    assert_eq!(value["systemExitEvidence"]["vpn"][0]["pid"], 43);
    assert_eq!(value["vpnProcessSummary"]["sampleCount"], 1);
    assert_eq!(value["vpnProcessEvidence"][0]["rssKb"], 1024);
    assert_eq!(value["preflight"]["status"], "app-fields-valid");
    assert!(value["physicalNetwork"].is_object());
    assert!(value["engineDecision"].is_object());
    assert_eq!(value["limits"].as_array().unwrap().len(), 3);
    assert!(value["privacy"]
        .as_str()
        .unwrap()
        .contains("raw logs excluded"));
    let backup = core.export_portable_backup().unwrap();
    assert!(backup.contains("PRIVATE_TEST_MARKER"));
    assert_eq!(core.restore_portable_backup(&backup).await.unwrap(), 1);
    let projection = core.config_projection().unwrap();
    assert_eq!(projection.profiles.len(), 2);
    assert_eq!(projection.active_profile.as_deref(), Some(id.as_str()));
    assert!(core
        .restore_portable_backup("{\"format\":\"bad\",\"profiles\":[]}")
        .await
        .is_err());
    assert_eq!(core.config_projection().unwrap().profiles.len(), 2);
    let _ = std::fs::remove_dir_all(root);
}

#[tokio::test]
async fn automatic_engine_keeps_production_baseline_without_inline_plugins() {
    let root = std::env::temp_dir().join(format!("paws-auto-engine-baseline-{}", now_unix_nanos()));
    let core = CoreHandle::new_with_profile_root(&root);
    core.import_profile_from_content(
        "standard",
        "local",
        &paws_profile::default_runtime_yaml(),
        None,
    )
    .await
    .unwrap();
    let mut options = VpnOptions::default();
    options.engine = VpnEngine::Auto;
    assert_eq!(
        core.resolve_vpn_engine(&to_json(&options).unwrap())
            .unwrap(),
        "mihomo"
    );
    let _ = std::fs::remove_dir_all(root);
}

#[tokio::test]
async fn manual_candidate_engines_use_the_actual_supported_compiler() {
    let root = std::env::temp_dir().join(format!(
        "paws-candidate-engine-capability-fallback-{}",
        now_unix_nanos()
    ));
    let core = CoreHandle::new_with_profile_root(&root);
    let profile = r#"
proxies:
  - name: obfs
    type: ss
    server: 127.0.0.1
    port: 443
    cipher: aes-128-gcm
    password: test
    plugin: obfs
    plugin-opts: { mode: http, host: example.test }
proxy-groups:
  - name: GLOBAL
    type: select
    proxies: [obfs]
rules: ['MATCH,GLOBAL']
"#;
    let id = core
        .import_profile_from_content("obfs", "local", profile, None)
        .await
        .unwrap();
    core.lock_state().unwrap().profiles.set_active(&id).unwrap();
    for engine in [VpnEngine::Meow, VpnEngine::SingBox] {
        let mut options = VpnOptions::default();
        options.engine = engine;
        let options = to_json(&options).unwrap();
        assert_eq!(
            core.resolve_vpn_engine(&options).unwrap(),
            engine.as_str(),
            "{}",
            core.engine_decision(&options).unwrap()
        );
    }
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn mihomo_runtime_disables_internal_tun_and_uses_loopback_controller() {
    let rendered = render_mihomo_runtime_yaml(
        "tun:\n  enable: true\n  stack: netstack-smoltcp\nexternal-controller: 127.0.0.1:9090\nsecret: hidden\npaws:\n  engine: auto\ngeodata:\n  mmdb-path: private\ngeo-auto-update: true\ngeo-update-interval: 1\ndns:\n  nameserver-policy:\n    +.x.com: [TAGSS, https://1.1.1.1/dns-query]\nproxies: []\nproxy-groups:\n  - name: 🙂 TAGSS\n    type: select\n    proxies: [DIRECT]\n",
        &paws_engine::EngineNetworkServices::default(),
    )
    .unwrap();
    let yaml: serde_yaml::Value = serde_yaml::from_str(&rendered).unwrap();
    let root = yaml.as_mapping().unwrap();
    let key = |name: &str| serde_yaml::Value::String(name.to_owned());
    assert_eq!(
        root.get(key("geo-auto-update"))
            .and_then(serde_yaml::Value::as_bool),
        Some(false)
    );
    assert!(!root.contains_key(key("geo-update-interval")));
    assert_eq!(
        root.get(key("tun"))
            .and_then(serde_yaml::Value::as_mapping)
            .and_then(|tun| tun.get(key("enable")))
            .and_then(serde_yaml::Value::as_bool),
        Some(false)
    );
    assert_eq!(
        root.get(key("external-controller"))
            .and_then(serde_yaml::Value::as_str),
        Some("127.0.0.1:19090")
    );
    assert!(!root.contains_key(key("secret")));
    assert!(!root.contains_key(key("paws")));
    assert!(!root.contains_key(key("geodata")));
    assert_eq!(
        root.get(key("dns"))
            .and_then(serde_yaml::Value::as_mapping)
            .and_then(|dns| dns.get(key("nameserver-policy")))
            .and_then(serde_yaml::Value::as_mapping)
            .and_then(|policy| policy.get(key("+.x.com")))
            .and_then(serde_yaml::Value::as_sequence)
            .and_then(|servers| servers.first())
            .and_then(serde_yaml::Value::as_str),
        Some("https://1.1.1.1/dns-query#🙂 TAGSS")
    );
    assert_eq!(
        root.get(key("dns"))
            .and_then(serde_yaml::Value::as_mapping)
            .and_then(|dns| dns.get(key("respect-rules")))
            .and_then(serde_yaml::Value::as_bool),
        None,
        "the renderer does not invent respect-rules when the source omits it"
    );
}

#[test]
fn sing_box_runtime_translates_obfs_groups_and_rules() {
    let profile = r#"
proxies:
  - name: node-a
    type: ss
    server: example.test
    port: 443
    cipher: aes-128-gcm
    password: test
    plugin: obfs
    plugin-opts:
      mode: http
      host: cdn.example.test
proxy-groups:
  - name: main
    type: select
    proxies: [node-a, DIRECT]
rules:
  - DOMAIN-SUFFIX,x.com,main
  - IP-CIDR,10.0.0.0/8,DIRECT,no-resolve
  - PROCESS-NAME,unsupported.exe,main
  - MATCH,main
"#;
    let selections = BTreeMap::from([("main".to_owned(), "node-a".to_owned())]);
    let rendered = render_sing_box_runtime_json(
        profile,
        RuntimeMode::Rule,
        &selections,
        &VpnOptions::default(),
        &paws_engine::EngineNetworkServices {
            ports: NetworkPortConfig {
                mixed_enabled: true,
                ..NetworkPortConfig::default()
            },
            ..paws_engine::EngineNetworkServices::default()
        },
    )
    .unwrap();
    assert_eq!(rendered.proxy_count, 1);
    assert_eq!(rendered.group_count, 1);
    assert_eq!(rendered.rule_count, 4);
    assert_eq!(rendered.skipped_rule_count, 0);
    let value: serde_json::Value = serde_json::from_str(&rendered.config_json).unwrap();
    assert_eq!(value["inbounds"][0]["stack"], "mixed");
    assert_eq!(value["inbounds"][1]["type"], "mixed");
    assert_eq!(value["inbounds"][1]["listen"], "127.0.0.1");
    assert_eq!(value["inbounds"][1]["listen_port"], 7890);
    assert_eq!(value["route"]["auto_detect_interface"], true);
    assert_eq!(value["route"]["rules"][1]["port"], 53);
    assert_eq!(value["route"]["rules"][1]["action"], "hijack-dns");
    assert_eq!(value["route"]["final"], "main");
    assert!(
        value["route"]["rules"]
            .as_array()
            .unwrap()
            .iter()
            .any(
                |rule| rule["process_path_regex"]
                    == serde_json::json!([r"(?i)(?:\A|/)unsupported\.exe\z"])
                    && rule.get("process_name").is_none()
                    && rule["outbound"] == "main"
            ),
        "a process rule keeps case-insensitive basename boundaries instead of a case-sensitive native name"
    );
    assert_eq!(value["dns"]["final"], "dns-paws");
    assert_eq!(value["route"]["default_domain_resolver"], "dns-proxy");
    assert_eq!(value["outbounds"][0]["domain_resolver"], "dns-proxy");
    assert_eq!(value["outbounds"][0]["plugin"], "obfs-local");
    assert_eq!(
        value["outbounds"][0]["plugin_opts"],
        "obfs=http;obfs-host=cdn.example.test"
    );
}

#[test]
#[ignore = "requires PAWS_LIVE_PROFILE and PAWS_SING_BOX_OUTPUT"]
fn render_live_sing_box_profile() {
    let profile_path = std::env::var("PAWS_LIVE_PROFILE").expect("PAWS_LIVE_PROFILE");
    let output_path = std::env::var("PAWS_SING_BOX_OUTPUT").expect("PAWS_SING_BOX_OUTPUT");
    let profile = std::fs::read_to_string(profile_path).expect("read live profile");
    let mut selections = BTreeMap::new();
    if let Ok(global) = std::env::var("PAWS_LIVE_PROXY") {
        selections.insert("GLOBAL".to_owned(), global);
    }
    if let (Ok(group), Ok(proxy)) = (
        std::env::var("PAWS_LIVE_GROUP"),
        std::env::var("PAWS_LIVE_GROUP_PROXY"),
    ) {
        selections.insert(group, proxy);
    }
    let mode = if std::env::var("PAWS_LIVE_MODE").as_deref() == Ok("global") {
        RuntimeMode::Global
    } else {
        RuntimeMode::Rule
    };
    let rendered = render_sing_box_runtime_json(
        &profile,
        mode,
        &selections,
        &VpnOptions::default(),
        &paws_engine::EngineNetworkServices::default(),
    )
    .expect("render sing-box config");
    std::fs::write(output_path, rendered.config_json).expect("write sing-box config");
    assert_eq!(rendered.proxy_count, 226);
    assert!(rendered.group_count >= 10);
    assert!(rendered.rule_count >= 4000);
}

/// Manual compatibility probe for a real subscription node.
///
/// The profile path and proxy name are supplied at runtime so credentials are
/// never committed to the repository. Keep this ignored in normal test runs.
#[tokio::test]
#[ignore = "requires PAWS_LIVE_PROFILE and PAWS_LIVE_PROXY"]
async fn live_proxy_compatibility_probe() {
    let profile_path = std::env::var("PAWS_LIVE_PROFILE").expect("PAWS_LIVE_PROFILE");
    let proxy_name = std::env::var("PAWS_LIVE_PROXY").expect("PAWS_LIVE_PROXY");
    let target = std::env::var("PAWS_LIVE_TARGET")
        .unwrap_or_else(|_| "https://www.gstatic.com/generate_204".to_owned());
    let raw_yaml = std::fs::read_to_string(profile_path).expect("read live profile");
    let root = std::env::temp_dir().join(format!("paws-live-probe-{}", now_unix_nanos()));
    let core = CoreHandle::new_with_profile_root(&root);
    let profile_id = core
        .import_profile_from_content("Live probe", "local", &raw_yaml, None)
        .await
        .expect("import live profile");
    core.reload_config(&profile_id)
        .await
        .expect("load live profile");
    let delay = core
        .test_proxy_delay(&proxy_name, Some(&target), Some(10_000))
        .await
        .expect("live proxy probe");
    assert!(delay > 0);
    let _ = std::fs::remove_dir_all(root);
}

#[tokio::test]
async fn auto_recovery_claims_unexpectedly_killed_connected_session_and_skips_user_stops() {
    let root = std::env::temp_dir().join(format!("paws-auto-recovery-{}", now_unix_nanos()));
    let core = CoreHandle::new_with_profile_root(&root);
    let profile_id = core
        .import_profile_from_content(
            "Auto recovery",
            "local",
            "mixed-port: 7890\nrules:\n  - MATCH,DIRECT\n",
            None,
        )
        .await
        .expect("import profile");
    core.reload_config(&profile_id).await.expect("load profile");

    let attempt_id = core.begin_platform_vpn_start().expect("begin start");
    core.bind_platform_vpn_start(&attempt_id)
        .expect("bind start");
    core.set_platform_vpn_running(true).expect("set running");
    {
        let mut state = core.lock_state().expect("lock state");
        state.platform_vpn_extension_lease = None;
        core.refresh_platform_vpn_owner_liveness_locked(&mut state)
            .expect("refresh liveness");
    }
    assert!(
        !core
            .request_platform_vpn_stop(&attempt_id)
            .expect("dead extension skips cooperative stop wait"),
        "a failed/dead extension must not block recovery on cooperative stop"
    );
    let claimed = core
        .claim_platform_vpn_auto_recovery()
        .expect("claim auto recovery");
    assert!(claimed.is_some(), "expected auto-recovery options JSON");
    assert!(
        core.claim_platform_vpn_auto_recovery()
            .expect("second claim without rearm")
            .is_none(),
        "same attempt must not be claimed twice without explicit rearm"
    );

    let _ = std::fs::remove_dir_all(root);
}

#[tokio::test]
async fn manual_rule_checked_rejects_stale_revision_before_mutating_the_store() {
    let root = std::env::temp_dir().join(format!("paws-rule-revision-{}", now_unix_nanos()));
    let core = CoreHandle::new_with_profile_root(root.clone());
    let revision = core.snapshot().unwrap().config_revision;
    let result = core
        .apply_manual_rule_checked(
            "missing",
            revision + 1,
            &ManualRuleSpec {
                match_kind: paws_model::ManualRuleMatchKind::Domain,
                value: "example.com".into(),
                target: "DIRECT".into(),
            },
        )
        .await;
    assert!(
        matches!(result, Err(PawsError::StaleConfigRevision { expected, current }) if expected == revision + 1 && current == revision)
    );
    assert_eq!(core.snapshot().unwrap().config_revision, revision);
    let _ = fs::remove_dir_all(root);
}

#[tokio::test]
async fn checked_vpn_settings_roll_back_mtu_engine_and_apps_after_reload_failure() {
    let root = std::env::temp_dir().join(format!("paws-core-vpn-atomic-{}", now_unix_nanos()));
    let core = CoreHandle::new_with_profile_root(&root);
    let id = core
        .import_profile_from_content("MTU", "test", &paws_profile::default_runtime_yaml(), None)
        .await
        .unwrap();
    core.activate_profile(&id).await.unwrap();
    let before = core.command_context().unwrap();
    let raw = core.profile_raw_yaml(&id).unwrap();
    let index = std::fs::read(root.join("profiles.json")).unwrap();
    let mut options = before.vpn_options.clone();
    options.mtu = 2816;
    options.engine = VpnEngine::SingBox;
    options.blocked_applications = vec!["com.example.synthetic".into()];
    core.fail_next_config_reload.store(true, Ordering::Release);
    let error = core
        .set_profile_vpn_config_checked(&id, before.config_revision, options)
        .await
        .unwrap_err();
    assert!(error.to_string().contains("rolled back"));
    let after = core.command_context().unwrap();
    assert_eq!(after.vpn_options, before.vpn_options);
    assert_eq!(after.config_revision, before.config_revision);
    assert_eq!(core.profile_raw_yaml(&id).unwrap(), raw);
    assert_eq!(std::fs::read(root.join("profiles.json")).unwrap(), index);
    let _ = std::fs::remove_dir_all(root);
}

#[tokio::test]
async fn checked_vpn_settings_recheck_readonly_fields_inside_the_transaction() {
    let root = std::env::temp_dir().join(format!("paws-core-vpn-readonly-{}", now_unix_nanos()));
    let core = CoreHandle::new_with_profile_root(&root);
    let id = core
        .import_profile_from_content("MTU", "test", &paws_profile::default_runtime_yaml(), None)
        .await
        .unwrap();
    core.activate_profile(&id).await.unwrap();
    let before = core.command_context().unwrap();
    let index = std::fs::read(root.join("profiles.json")).unwrap();
    for mtu in [0, 576, 1279] {
        let options = VpnOptions {
            mtu,
            ..before.vpn_options.clone()
        };
        let error = core
            .set_profile_vpn_config_checked(&id, before.config_revision, options)
            .await
            .unwrap_err();
        assert!(error.to_string().contains("1280 and 65535"));
        assert_eq!(std::fs::read(root.join("profiles.json")).unwrap(), index);
        assert_eq!(
            core.command_context().unwrap().config_revision,
            before.config_revision
        );
    }
    let mut options = before.vpn_options.clone();
    options.ipv6 = !options.ipv6;
    options.mtu = 2816;
    assert!(core
        .set_profile_vpn_config_checked(&id, before.config_revision, options)
        .await
        .unwrap_err()
        .to_string()
        .contains("profile YAML"));
    assert_eq!(
        core.command_context().unwrap().config_revision,
        before.config_revision
    );
    assert_eq!(std::fs::read(root.join("profiles.json")).unwrap(), index);
    let _ = std::fs::remove_dir_all(root);
}

async fn spawn_counting_socks5_relay() -> (
    u16,
    Arc<std::sync::atomic::AtomicUsize>,
    tokio::task::JoinHandle<()>,
) {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let listener = tokio::net::TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, 0))
        .await
        .unwrap();
    let port = listener.local_addr().unwrap().port();
    let hits = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let hits_clone = Arc::clone(&hits);
    let handle = tokio::spawn(async move {
        while let Ok((mut client, _)) = listener.accept().await {
            hits_clone.fetch_add(1, Ordering::SeqCst);
            tokio::spawn(async move {
                let mut header = [0_u8; 2];
                if client.read_exact(&mut header).await.is_err() || header[0] != 0x05 {
                    return;
                }
                let mut methods = vec![0_u8; usize::from(header[1])];
                if client.read_exact(&mut methods).await.is_err() {
                    return;
                }
                if client.write_all(&[0x05, 0x00]).await.is_err() {
                    return;
                }
                let mut req = [0_u8; 4];
                if client.read_exact(&mut req).await.is_err() || req[1] != 0x01 {
                    return;
                }
                let target = match req[3] {
                    0x01 => {
                        let mut ip = [0_u8; 4];
                        let mut port = [0_u8; 2];
                        if client.read_exact(&mut ip).await.is_err()
                            || client.read_exact(&mut port).await.is_err()
                        {
                            return;
                        }
                        std::net::SocketAddr::from((ip, u16::from_be_bytes(port)))
                    }
                    0x03 => {
                        let mut len = [0_u8; 1];
                        if client.read_exact(&mut len).await.is_err() {
                            return;
                        }
                        let mut host = vec![0_u8; usize::from(len[0])];
                        let mut port = [0_u8; 2];
                        if client.read_exact(&mut host).await.is_err()
                            || client.read_exact(&mut port).await.is_err()
                        {
                            return;
                        }
                        let Ok(host_str) = std::str::from_utf8(&host) else {
                            return;
                        };
                        let Ok(ip) = host_str.parse::<std::net::IpAddr>() else {
                            return;
                        };
                        std::net::SocketAddr::new(ip, u16::from_be_bytes(port))
                    }
                    _ => return,
                };
                let Ok(mut upstream) = tokio::net::TcpStream::connect(target).await else {
                    return;
                };
                if client
                    .write_all(&[0x05, 0x00, 0x00, 0x01, 127, 0, 0, 1, 0, 0])
                    .await
                    .is_err()
                {
                    return;
                }
                let _ = tokio::io::copy_bidirectional(&mut client, &mut upstream).await;
            });
        }
    });
    (port, hits, handle)
}

async fn spawn_local_tcp_dns_server(answer_ip: [u8; 4]) -> (u16, tokio::task::JoinHandle<()>) {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let listener = tokio::net::TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, 0))
        .await
        .unwrap();
    let port = listener.local_addr().unwrap().port();
    let handle = tokio::spawn(async move {
        while let Ok((mut stream, _)) = listener.accept().await {
            tokio::spawn(async move {
                loop {
                    let mut len_buf = [0_u8; 2];
                    if stream.read_exact(&mut len_buf).await.is_err() {
                        break;
                    }
                    let msg_len = usize::from(u16::from_be_bytes(len_buf));
                    let mut query = vec![0_u8; msg_len];
                    if stream.read_exact(&mut query).await.is_err() || query.len() < 12 {
                        break;
                    }
                    let mut pos = 12;
                    while pos < query.len() && query[pos] != 0 {
                        pos += 1 + usize::from(query[pos]);
                    }
                    let question_end = (pos + 5).min(query.len());
                    let mut resp = query[..question_end].to_vec();
                    resp[2] = 0x81;
                    resp[3] = 0x80;
                    resp[6..8].copy_from_slice(&1_u16.to_be_bytes());
                    resp[8..12].copy_from_slice(&[0, 0, 0, 0]);
                    resp.extend_from_slice(&[
                        0xc0, 0x0c, 0x00, 0x01, 0x00, 0x01, 0x00, 0x00, 0x00, 0x3c, 0x00, 0x04,
                    ]);
                    resp.extend_from_slice(&answer_ip);
                    let out_len = (resp.len() as u16).to_be_bytes();
                    if stream.write_all(&out_len).await.is_err()
                        || stream.write_all(&resp).await.is_err()
                    {
                        break;
                    }
                }
            });
        }
    });
    (port, handle)
}

#[tokio::test]
async fn rule_mode_dns_detour_tracks_runtime_proxy_group_selection_in_meow() {
    let root = std::env::temp_dir().join(format!("paws-core-dns-detour-{}", now_unix_nanos()));
    let (port_a, hits_a, relay_a) = spawn_counting_socks5_relay().await;
    let (port_b, hits_b, relay_b) = spawn_counting_socks5_relay().await;
    let (dns_port, dns_server) = spawn_local_tcp_dns_server([93, 184, 216, 34]).await;

    // Keep the fixture on its local TCP resolver. The app's default
    // GeoSite policies and public fallbacks can otherwise answer first.
    let yaml = format!(
        "proxies:\n  - {{name: node-a, type: socks5, server: 127.0.0.1, port: {port_a}}}\n  - {{name: node-b, type: socks5, server: 127.0.0.1, port: {port_b}}}\nproxy-groups:\n  - name: Proxy\n    type: select\n    proxies: [node-a, node-b]\ndns:\n  enable: true\n  ipv6: false\n  nameserver:\n    - tcp://127.0.0.1:{dns_port}#Proxy\n  fallback: []\n  nameserver-policy: {{}}\nrules:\n  - MATCH,Proxy\n"
    );
    let core = CoreHandle::new_with_profile_root(&root);
    let id = core
        .import_profile_from_content("DNSDetour", "test", &yaml, None)
        .await
        .unwrap();
    core.activate_profile(&id).await.unwrap();
    core.reload_config_for_purpose(&id, controller::MeowLoadPurpose::Runtime)
        .await
        .unwrap();

    let tunnel = core.lock_state().unwrap().tunnel.clone().unwrap();
    let first_ip = tunnel
        .resolver()
        .resolve_ip_real("one.example.test")
        .await
        .expect("first detoured DNS lookup");
    assert_eq!(first_ip.to_string(), "93.184.216.34");
    assert!(hits_a.load(Ordering::SeqCst) >= 1);
    assert_eq!(hits_b.load(Ordering::SeqCst), 0);

    core.select_proxy("Proxy", "node-b").await.unwrap();
    let second_ip = tunnel
        .resolver()
        .resolve_ip_real("two.example.test")
        .await
        .expect("second detoured DNS lookup after node switch");
    assert_eq!(second_ip.to_string(), "93.184.216.34");
    assert!(
        hits_b.load(Ordering::SeqCst) >= 1,
        "Rule-mode DNS #Proxy detour must dial through newly selected node-b"
    );

    relay_a.abort();
    relay_b.abort();
    dns_server.abort();
    let _ = std::fs::remove_dir_all(root);
}

#[tokio::test]
async fn extension_reload_and_traffic_accounting_preserve_rule_mode_proxy_selection() {
    let root = std::env::temp_dir().join(format!("paws-core-ext-selection-{}", now_unix_nanos()));
    let yaml = "proxies:\n  - {name: node-a, type: socks5, server: 127.0.0.1, port: 1080}\n  - {name: node-b, type: socks5, server: 127.0.0.1, port: 1081}\nproxy-groups:\n  - name: Proxy\n    type: select\n    proxies: [node-a, node-b]\nrules:\n  - MATCH,Proxy\n";
    let ui_core = CoreHandle::new_with_profile_root(&root);
    let id = ui_core
        .import_profile_from_content("ExtSync", "test", yaml, None)
        .await
        .unwrap();
    ui_core.activate_profile(&id).await.unwrap();

    let mut unsynced_ext_store = ProfileStore::open(&root).unwrap();
    let ext_core = CoreHandle::new_with_profile_root(&root);
    ext_core
        .reload_config_for_purpose(&id, controller::MeowLoadPurpose::Runtime)
        .await
        .unwrap();

    ui_core.select_proxy("Proxy", "node-b").await.unwrap();

    // Even if Extension traffic polling fires before platform control sync,
    // disk `selected_proxies` written by UI must not be clobbered.
    unsynced_ext_store
        .add_profile_traffic(&id, 512, 1024)
        .unwrap();

    let udp_watch = ext_core
        .lock_state()
        .unwrap()
        .tunnel
        .as_ref()
        .unwrap()
        .inner()
        .udp_flush_watch();
    assert!(!udp_watch.is_flushed());

    {
        let mut ext_state = ext_core.lock_state().unwrap();
        ext_core.sync_platform_vpn_control_locked(
            &mut ext_state,
            PlatformVpnControl {
                mode: RuntimeMode::Rule,
                global_proxy: None,
                active_profile: Some(id.clone()),
                proxy_selections: BTreeMap::from([("Proxy".to_owned(), "node-b".to_owned())]),
                updated_at: now_unix_nanos(),
            },
        );
        let current = ext_state
            .tunnel
            .as_ref()
            .unwrap()
            .proxy("Proxy")
            .unwrap()
            .current();
        assert_eq!(current.as_deref(), Some("node-b"));
        assert!(
            udp_watch.is_flushed(),
            "platform proxy synchronization must flush active UDP sessions"
        );
        ext_state
            .profiles
            .add_profile_traffic(&id, 1024, 2048)
            .unwrap();
    }

    let reopened = ProfileStore::open(&root).unwrap();
    assert_eq!(
        reopened
            .selected_proxies(&id)
            .unwrap()
            .get("Proxy")
            .map(String::as_str),
        Some("node-b"),
        "Extension traffic accounting must not overwrite UI proxy selection on disk"
    );
    assert_eq!(reopened.profile(&id).unwrap().upload_bytes, 1536);

    ext_core
        .reload_config_for_purpose(&id, controller::MeowLoadPurpose::Runtime)
        .await
        .unwrap();
    let after_reload = ext_core
        .lock_state()
        .unwrap()
        .tunnel
        .as_ref()
        .unwrap()
        .proxy("Proxy")
        .unwrap()
        .current();
    assert_eq!(
        after_reload.as_deref(),
        Some("node-b"),
        "Extension Meow runtime reload must preserve Rule-mode proxy selection"
    );

    let _ = std::fs::remove_dir_all(root);
}

#[tokio::test]
async fn profile_overrides_reject_old_revisions_and_restore_rules_on_reload_failure() {
    let root = std::env::temp_dir().join(format!("paws-overrides-atomic-{}", now_unix_nanos()));
    let core = CoreHandle::new_with_profile_root(&root);
    let id = core
        .import_profile_from_content(
            "Network",
            "test",
            &paws_profile::default_runtime_yaml(),
            None,
        )
        .await
        .unwrap();
    core.activate_profile(&id).await.unwrap();
    let revision = core.command_context().unwrap().config_revision;
    let mut draft = core.profile_override_draft(&id, revision).unwrap();
    draft.options.network.enabled = true;
    draft.options.network.ipv6 = true;
    draft.rules = "DOMAIN,example.org,DIRECT".into();
    let before = std::fs::read(root.join("profiles.json")).unwrap();
    let preview = core
        .preview_profile_overrides(&id, revision, draft.clone())
        .await
        .unwrap();
    assert_eq!(preview["ipv6"], true);
    assert_eq!(std::fs::read(root.join("profiles.json")).unwrap(), before);
    core.fail_next_config_reload.store(true, Ordering::Release);
    let err = core
        .set_profile_overrides_checked(&id, revision, draft.clone())
        .await
        .unwrap_err();
    assert!(err.to_string().contains("rolled back"), "{err}");
    assert_eq!(std::fs::read(root.join("profiles.json")).unwrap(), before);
    let current = core.command_context().unwrap().config_revision;
    let saved = core
        .set_profile_overrides_checked(&id, current, draft.clone())
        .await
        .unwrap();
    assert!(saved.vpn_options.ipv6);
    assert_eq!(saved.rules[0].line, "DOMAIN,example.org,DIRECT");
    assert!(matches!(
        core.set_profile_overrides_checked(&id, current, draft)
            .await,
        Err(PawsError::StaleConfigRevision { .. })
    ));
    std::fs::remove_dir_all(root).unwrap();
}

#[tokio::test]
async fn profile_overrides_are_isolated_and_reach_all_three_engine_configs() {
    let root = std::env::temp_dir().join(format!("paws-overrides-scope-{}", now_unix_nanos()));
    let mut store = paws_profile::ProfileStore::open(root.clone()).unwrap();
    install_bundled_test_geodata(&root);
    let raw = "proxies: []\ndns:\n  nameserver: [1.1.1.1]\nrules:\n  - MATCH,DIRECT\n";
    let a = store
        .import_profile_content("Office", "test", raw, None)
        .unwrap();
    let b = store
        .import_profile_content("Home", "test", raw, None)
        .unwrap();
    store.set_active(&a).unwrap();
    let source_path = root.join(&store.profile(&a).unwrap().raw_yaml_path);
    let imported = std::fs::read(&source_path).unwrap();
    let mut draft = store.override_draft(&a).unwrap();
    draft.options.network.enabled = true;
    draft.options.network.routes = "192.0.2.0/24".into();
    draft.options.network.unified_delay = true;
    draft.options.dns.enabled = true;
    draft.options.dns.mode = "fake-ip".into();
    draft.resolver.enabled = true;
    draft.resolver.upstreams = "9.9.9.9".into();
    draft.resolver.policy.clear();
    draft.resolver.fallbacks.clear();
    draft.rules = "DOMAIN,manual.example.test,DIRECT".into();
    draft.options.scripts.push(paws_profile::ConfigScript {
        name: "Local".into(),
        enabled: true,
        source: "function main(c, n) { if (n !== 'Office') throw Error(); c.rules.unshift('DOMAIN,script.example.test,REJECT'); return c; }".into(),
    });
    store.save_overrides(&a, draft).unwrap();
    store.set_active(&b).unwrap();
    let other = store.override_draft(&b).unwrap();
    assert_eq!(other.profile_name, "Home");
    assert!(other.rules.is_empty() && !other.resolver.enabled);
    assert_eq!(other.options, paws_profile::ProfileOverrides::default());
    assert_eq!(store.active_vpn_options().unwrap().dns_servers, ["1.1.1.1"]);
    drop(store);
    let mut store = paws_profile::ProfileStore::open(root.clone()).unwrap();
    store.set_active(&a).unwrap();
    let opts = store.active_vpn_options().unwrap();
    assert_eq!(opts.routes, ["192.0.2.0/24"]);
    assert_eq!(opts.dns_servers, ["9.9.9.9"]);
    let source = store
        .render_runtime_yaml(&a, RuntimeMode::Rule, &opts)
        .unwrap();
    let services = paws_engine::EngineNetworkServices::default();
    let mihomo = render_mihomo_runtime_yaml(&source, &services).unwrap();
    let sing = render_sing_box_runtime_json(
        &source,
        RuntimeMode::Rule,
        &BTreeMap::new(),
        &opts,
        &services,
    )
    .unwrap();
    assert_eq!(sing.skipped_rule_count, 0);
    for output in [&mihomo, &sing.config_json] {
        for marker in ["script.example.test", "manual.example.test", "9.9.9.9"] {
            assert!(output.contains(marker), "missing {marker}");
        }
    }
    let path = store.runtime_yaml_path(&a);
    let meow = load_meow_config_from_path(&source, &path, MeowLoadPurpose::Capability)
        .await
        .unwrap();
    let rules = meow.raw.rules.unwrap();
    assert_eq!(rules[0], "DOMAIN,script.example.test,REJECT");
    assert_eq!(rules[1], "DOMAIN,manual.example.test,DIRECT");
    assert_eq!(meow.raw.unified_delay, Some(true));
    assert!(!meow.general.tcp_concurrent);
    let runtime = load_meow_config_from_path(&source, &path, MeowLoadPurpose::Runtime)
        .await
        .unwrap();
    assert_eq!(runtime.general.tcp_concurrent, meow.general.tcp_concurrent);
    assert_eq!(runtime.raw.rules.as_ref().unwrap(), &rules);
    assert_eq!(std::fs::read(source_path).unwrap(), imported);
    std::fs::remove_dir_all(root).unwrap();
}

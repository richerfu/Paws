use std::cell::RefCell;
use std::rc::Rc;
use std::sync::{Arc, Mutex};

use nsh_base::editor::{EditorHighlighter, EditorTextEdit, EditorToken};
use nsh_core::element::{Component, IntoElement, NoEvent, ParentElement, Root, Scope, view};
use nsh_engine::EngineConfig;
use nsh_testing::Headless;
use paws_nsh::about::ABOUT_LINKS;
use paws_nsh::client::CoreClient;
use paws_nsh::connection_state::{ConnectionState, PendingOperation, connection_state};
use paws_nsh::converter_draft::ConverterDraft;
use paws_nsh::converter_options::{CLIENT_TYPES, REMOTE_CONFIGS};
use paws_nsh::domain_store::{DomainStore, domain_key};
use paws_nsh::draft::{DraftDecision, DraftEdits, draft_decision};
use paws_nsh::layout::workspace_layout;
use paws_nsh::locale::{bytes, bytes_u64, format_rate, includes, is_chinese, timestamp};
use paws_nsh::model::{
    Connection, DomainInterest, DomainName, DomainProjection, DomainRevision, GeodataFile,
    LogEntry, Preferences, Profile, ProfilesDomain, Provider, Proxy, ProxyGroup, Rule,
    StateBarrier, StateChanged, StatusDomain, VpnAction, normalize_js_numbers,
};
use paws_nsh::proxy_groups::{
    GroupSelectionMode, effective_group_leaf, group_members, group_selection_mode,
    is_manual_selector, primary_selected_group, primary_selected_group_leaf, proxy_group_summary,
    selectable_group, selected_member,
};
use paws_nsh::query::{
    matches_connection, matches_geodata, matches_log, matches_profile, matches_provider,
    matches_rule,
};
use paws_nsh::yaml_highlight::{YAML_LANGUAGE, YamlHighlighter, tokenize_yaml};
use paws_nsh::yaml_summary::{YamlSummary, summarize_yaml};
use serde_json::json;

#[test]
fn yaml_highlighter_tokenizes_keys_scalars_comments_and_block_scalars() {
    let _lang = &YAML_LANGUAGE;

    let doc = "\
# Profile header
---
mixed-port: 7890 # http+socks
allow-lan: true
ipv6: false
mode: \"rule\"
anchor: &node_default !custom
  alias: *node_default
notes: |
  line one inside block
  line two inside block
rules:
  - DOMAIN-SUFFIX,example.com,Proxy
";
    let lines = tokenize_yaml(doc);
    assert_eq!(lines.len(), 13);

    // Line 0: full comment
    assert_eq!(lines[0], vec![(0..16, EditorToken::Comment)]);

    // Line 1: --- marker
    assert_eq!(lines[1], vec![(0..3, EditorToken::Keyword)]);

    // Line 2: mixed-port (Attr), 7890 (Number), # http+socks (Comment)
    assert!(lines[2].contains(&(0..10, EditorToken::Attr)));
    assert!(lines[2].contains(&(12..16, EditorToken::Number)));
    assert!(lines[2].iter().any(|(_, t)| *t == EditorToken::Comment));

    // Line 3 & 4: booleans
    assert!(lines[3].contains(&(11..15, EditorToken::Keyword)));
    assert!(lines[4].contains(&(6..11, EditorToken::Keyword)));

    // Line 5: quoted string
    assert!(lines[5].contains(&(6..12, EditorToken::String)));

    // Line 6 & 7: anchor/tag/alias as Built
    assert!(lines[6].iter().any(|(r, t)| *t == EditorToken::Built
        && &doc.lines().nth(6).unwrap()[r.clone()] == "&node_default"));
    assert!(lines[7].iter().any(|(r, t)| *t == EditorToken::Built
        && &doc.lines().nth(7).unwrap()[r.clone()] == "*node_default"));

    // Line 9 & 10: indented lines inside block scalar are String tokens
    assert_eq!(lines[9], vec![(2..23, EditorToken::String)]);
    assert_eq!(lines[10], vec![(2..23, EditorToken::String)]);

    // Line 12: sequence item `- ` Keyword
    assert!(lines[12].contains(&(2..3, EditorToken::Keyword)));

    // Incremental edit resets frontier cleanly
    let mut hl = YamlHighlighter::new();
    assert_eq!(hl.frontier(), 0);
    hl.edited(&EditorTextEdit::lines(3, 1, 2));
    assert_eq!(hl.frontier(), 0);
}

#[test]
fn yaml_summary_handles_empty_trailing_and_multibyte_content() {
    assert_eq!(
        summarize_yaml(""),
        YamlSummary {
            lines: 0,
            characters: 0
        }
    );
    assert_eq!(
        summarize_yaml("port: 7890\nmode: rule"),
        YamlSummary {
            lines: 2,
            characters: 21
        }
    );
    assert_eq!(
        summarize_yaml("line1\n"),
        YamlSummary {
            lines: 1,
            characters: 6
        }
    );
    assert_eq!(
        summarize_yaml("名称: 中文"),
        YamlSummary {
            lines: 1,
            characters: 6
        }
    );
}

#[test]
fn converter_options_and_draft_defaults() {
    assert!(!CLIENT_TYPES.is_empty());
    assert!(CLIENT_TYPES.iter().any(|c| c.value == "clash"));
    assert!(!REMOTE_CONFIGS.is_empty());

    let parsed: ConverterDraft = serde_json::from_value(json!({
        "source_sub_url": "https://sub.example.com",
        "client_type": "clash"
    }))
    .unwrap();
    assert_eq!(parsed.source_sub_url, "https://sub.example.com");
    assert_eq!(parsed.client_type, "clash");
    assert!(!parsed.advanced);
    assert!(parsed.custom_params.is_empty());
}

#[test]
fn connection_state_transitions_and_vpn_action_conversion() {
    assert_eq!(
        PendingOperation::from(VpnAction::Start),
        PendingOperation::Start
    );
    assert_eq!(
        PendingOperation::from(VpnAction::Stop),
        PendingOperation::Stop
    );
    assert_eq!(
        PendingOperation::from(VpnAction::Restart),
        PendingOperation::Restart
    );

    assert_eq!(
        connection_state("connected", true, true, Some(PendingOperation::Stop)),
        ConnectionState::Stopping
    );
    assert_eq!(
        connection_state("starting", false, false, None),
        ConnectionState::Connecting
    );
    assert_eq!(
        connection_state("connected", false, false, Some(PendingOperation::Restart)),
        ConnectionState::Connecting
    );
    assert_eq!(
        connection_state("failed", false, false, None),
        ConnectionState::Failed
    );
    assert_eq!(
        connection_state("protect-failed", true, false, None),
        ConnectionState::Failed
    );
    assert_eq!(
        connection_state("connected", true, true, None),
        ConnectionState::Protected
    );
    assert_eq!(
        connection_state("connected", true, false, None),
        ConnectionState::Unprotected
    );
    assert_eq!(
        connection_state("stopped", false, false, None),
        ConnectionState::Idle
    );
}

#[test]
fn proxy_group_resolution_and_summary() {
    let hk = Proxy {
        name: "HK 01".into(),
        proxy_type: "ss".into(),
        delay_ms: Some(35),
        selected: true,
    };
    let jp = Proxy {
        name: "JP 01".into(),
        proxy_type: "vmess".into(),
        delay_ms: Some(80),
        selected: false,
    };
    let auto_group = ProxyGroup {
        name: "Auto".into(),
        group_type: "URLTest".into(),
        selected: Some("JP 01".into()),
        fixed: None,
        proxies: vec![jp.clone()],
        member_count: Some(1),
        effective_selected_node: Some("JP 01".into()),
    };
    let proxy_group = ProxyGroup {
        name: "Proxy".into(),
        group_type: "Selector".into(),
        selected: Some("Auto".into()),
        fixed: None,
        proxies: vec![
            Proxy {
                name: "Auto".into(),
                proxy_type: "URLTest".into(),
                delay_ms: None,
                selected: true,
            },
            hk.clone(),
        ],
        member_count: Some(2),
        effective_selected_node: Some("JP 01".into()),
    };
    let global_group = ProxyGroup {
        name: "GLOBAL".into(),
        group_type: "Selector".into(),
        selected: Some("Proxy".into()),
        fixed: None,
        proxies: vec![hk.clone()],
        member_count: Some(1),
        effective_selected_node: Some("HK 01".into()),
    };
    let groups = vec![proxy_group.clone(), auto_group.clone(), global_group];

    assert_eq!(selected_member(&groups[0]), Some("Auto"));
    assert_eq!(effective_group_leaf(&groups, "Proxy"), Some("JP 01"));
    assert!(is_manual_selector(&groups[0]));
    assert!(!is_manual_selector(&groups[1]));
    assert!(selectable_group(&groups[1]));
    assert_eq!(primary_selected_group(&groups).unwrap().name, "Proxy");
    assert_eq!(primary_selected_group_leaf(&groups), Some("JP 01"));
    assert_eq!(group_members(&groups, &groups[0]).len(), 2);

    let summary = proxy_group_summary(&groups);
    assert_eq!(summary.global, 1);
    assert_eq!(summary.groups, 2);
    assert_eq!(summary.members, 3);

    assert_eq!(group_selection_mode(&groups[0]), GroupSelectionMode::Manual);
    assert_eq!(
        group_selection_mode(&groups[1]),
        GroupSelectionMode::Automatic
    );
}

#[test]
fn query_matching_and_locale_helpers() {
    let mut prefs = Preferences {
        language: "system".into(),
        system_locale: "zh-Hans-CN".into(),
        ..Default::default()
    };
    assert!(is_chinese(&prefs));
    prefs.language = "en".into();
    assert!(!is_chinese(&prefs));

    assert_eq!(bytes(0.0), "0 B");
    assert_eq!(bytes(2048.0), "2.0 KB");
    assert_eq!(bytes_u64(1_048_576), "1.0 MB");
    assert_eq!(format_rate(1536.0), "1.5 KB/s");
    assert!(includes("hK", &[Some("HK 01 Gateway"), None]));
    assert!(!includes("tokyo", &[Some("HK 01 Gateway")]));
    assert!(!timestamp(Some("1700000000")).is_empty());

    let profile = Profile {
        id: "p1".into(),
        name: "Alpha Sub".into(),
        source: "https://example.com/sub.yaml".into(),
        ..Default::default()
    };
    assert!(matches_profile(&profile, "alpha"));
    assert!(!matches_profile(&profile, "beta"));

    let conn = Connection {
        id: "c1".into(),
        host: "api.github.com".into(),
        domain: "api.github.com".into(),
        destination_ip: "140.82.121.6".into(),
        destination_port: 443,
        network: "tcp".into(),
        rule: "DOMAIN-SUFFIX".into(),
        proxy: "HK 01".into(),
        ..Default::default()
    };
    assert!(matches_connection(&conn, "github"));

    let rule = Rule {
        id: "r1".into(),
        line: "DOMAIN,example.com,DIRECT".into(),
        ..Default::default()
    };
    assert!(matches_rule(&rule, "example.com"));

    let provider = Provider {
        name: "Airport".into(),
        provider_type: "proxy".into(),
        ..Default::default()
    };
    assert!(matches_provider(&provider, "airport"));

    let geo = GeodataFile {
        name: "geoip.metadb".into(),
        path: "geoip.metadb".into(),
        ..Default::default()
    };
    assert!(matches_geodata(&geo, "geoip"));

    let log = LogEntry {
        level: "warn".into(),
        message: "UDP timeout".into(),
        timestamp: "12:00:00".into(),
    };
    assert!(matches_log(&log, "udp", "warn"));
    assert!(!matches_log(&log, "udp", "error"));
}

#[test]
fn layout_breakpoints_and_draft_state_machine() {
    assert!(workspace_layout(840.0, false, Some(false), 1.0, 1120.0).master_detail);
    assert_eq!(
        workspace_layout(840.0, false, Some(true), 1.0, 1120.0).usable,
        568.0
    );
    assert!(workspace_layout(840.0, false, Some(true), 1.0, 1120.0).master_detail);
    assert!(!workspace_layout(840.0, false, Some(true), 1.3, 1120.0).master_detail);
    assert!(workspace_layout(1024.0, false, Some(true), 1.3, 1120.0).master_detail);
    assert!(!workspace_layout(1024.0, false, Some(true), 1.6, 1120.0).master_detail);
    assert!(!workspace_layout(1440.0, true, Some(true), 1.6, 960.0).overview);

    for scale in [1.0_f32, 1.3, 1.6] {
        for width in [
            320.0, 360.0, 390.0, 430.0, 600.0, 640.0, 800.0, 840.0, 1024.0, 1100.0, 1280.0, 1440.0,
        ] {
            for desktop in [false, true] {
                let l = workspace_layout(width, desktop, Some(true), scale, 1120.0);
                if l.master_detail {
                    assert!(l.collection >= l.collection_min);
                    assert!(l.usable - l.collection - l.gap >= l.detail_min);
                }
            }
        }
    }

    assert_eq!(draft_decision(1, 1, false), DraftDecision::Unchanged);
    assert_eq!(draft_decision(1, 2, false), DraftDecision::Reload);
    assert_eq!(draft_decision(1, 2, true), DraftDecision::Conflict);

    let mut edits = DraftEdits::new();
    let t0 = edits.ticket();
    assert!(edits.unchanged_since(t0));
    edits.edit();
    assert!(!edits.unchanged_since(t0));
}

#[test]
fn about_links_are_https_and_unique() {
    assert_eq!(ABOUT_LINKS.len(), 10);
    let mut urls = std::collections::BTreeSet::new();
    for link in ABOUT_LINKS {
        assert!(!link.name.trim().is_empty());
        assert!(
            link.url.starts_with("https://"),
            "non-https url: {}",
            link.url
        );
        assert!(urls.insert(link.url), "duplicate url: {}", link.url);
    }
}

#[test]
fn domain_store_seed_lease_and_barrier_work() {
    static RESULT: Mutex<Option<Result<(), String>>> = Mutex::new(None);
    *RESULT.lock().unwrap() = None;

    struct DomainStoreProbe;
    impl Component for DomainStoreProbe {
        type Props = ();
        type Event = NoEvent;

        fn view(_: (), _: Scope<Self::Event>) -> impl IntoElement {
            let errs: Rc<RefCell<Vec<String>>> = Rc::new(RefCell::new(Vec::new()));
            let errs_c = errs.clone();
            let store = DomainStore::new(
                nsh_core::prelude::Owner::current(),
                move |msg| errs_c.borrow_mut().push(msg),
                5_000,
            );

            let key = domain_key(&DomainInterest {
                domain: DomainName::Proxies,
                group_key: Some("Proxy".into()),
            });
            if key != "proxies:Proxy" {
                *RESULT.lock().unwrap() = Some(Err(format!("bad key: {key}")));
                return view();
            }

            store.seed(&[
                DomainProjection {
                    domain: DomainName::Config,
                    group_key: None,
                    generation: 0,
                    revision: 3,
                    config_revision: 3,
                    data: json!({
                        "activeProfile": "p1",
                        "mode": "rule",
                        "vpnOptions": {},
                        "controllerAccess": {},
                        "networkPorts": {}
                    }),
                    observation: None,
                },
                DomainProjection {
                    domain: DomainName::Traffic,
                    group_key: None,
                    generation: 0,
                    revision: 3,
                    config_revision: 3,
                    data: json!({
                        "traffic": { "uploadBytes": 10, "downloadBytes": 20, "uploadSpeed": 0.0, "downloadSpeed": 0.0, "tunUploadBytes": 0, "tunDownloadBytes": 0 },
                        "trafficHistory": [],
                        "controllerDiagnostics": {},
                        "activeProfileUsage": { "uploadBytes": 55, "downloadBytes": 99 },
                        "connectionSummary": { "count": 0, "uploadBytes": 0, "downloadBytes": 0, "recent": [] }
                    }),
                    observation: None,
                },
                DomainProjection {
                    domain: DomainName::Profiles,
                    group_key: None,
                    generation: 0,
                    revision: 3,
                    config_revision: 3,
                    data: json!({
                        "profiles": [
                            { "id": "p1", "name": "Alpha", "source": "https://example.com", "active": true, "uploadBytes": 12, "downloadBytes": 34 }
                        ]
                    }),
                    observation: None,
                },
            ]);

            if !store.has(&[
                DomainName::Config,
                DomainName::Traffic,
                DomainName::Profiles,
            ]) {
                *RESULT.lock().unwrap() = Some(Err("store.has returned false".into()));
                return view();
            }
            if store.profile_usage("p1") != (12, 34) {
                *RESULT.lock().unwrap() = Some(Err("profile_usage mismatch".into()));
                return view();
            }
            let listed = paws_nsh::domain_store::profiles_list_with_live_usage(&store);
            if listed.len() != 1 || listed[0].upload_bytes != 12 || listed[0].download_bytes != 34 {
                *RESULT.lock().unwrap() =
                    Some(Err("profiles_list_with_live_usage mismatch".into()));
                return view();
            }

            let _lease = store.acquire_lease(vec![DomainInterest::from(DomainName::Status)]);

            let done = Rc::new(RefCell::new(None));
            let done_c = done.clone();
            store.wait_for(
                StateBarrier {
                    generation: 0,
                    required: vec![DomainRevision {
                        domain: DomainName::Config,
                        group_key: None,
                        revision: 3,
                    }],
                },
                move |res| *done_c.borrow_mut() = Some(res.is_ok()),
            );
            if *done.borrow() != Some(true) {
                *RESULT.lock().unwrap() = Some(Err("barrier did not settle immediately".into()));
                return view();
            }

            store.changed(StateChanged {
                generation: 0,
                revision: 4,
                changes: vec![],
            });
            store.dispose();
            let err_list = errs.borrow();
            *RESULT.lock().unwrap() = Some(if err_list.is_empty() {
                Ok(())
            } else {
                Err(format!("unexpected errors: {:?}", *err_list))
            });
            view()
        }
    }

    let mut app = Headless::start(EngineConfig::new(Root::of::<DomainStoreProbe>()))
        .expect("start domain store probe");
    app.wait_until(
        "domain store probe",
        std::time::Duration::from_secs(2),
        |_| RESULT.lock().unwrap().is_some(),
    )
    .expect("probe should run");
    let res = RESULT.lock().unwrap().take().unwrap();
    let _: Arc<()> = Arc::new(());
    res.unwrap();
}

#[test]
fn domain_store_reports_only_cached_background_errors_with_dedup() {
    static RESULT: Mutex<Option<Result<(), String>>> = Mutex::new(None);
    *RESULT.lock().unwrap() = None;

    struct ErrorReportingProbe;
    impl Component for ErrorReportingProbe {
        type Props = ();
        type Event = NoEvent;

        fn view(_: (), _: Scope<Self::Event>) -> impl IntoElement {
            let errs: Rc<RefCell<Vec<String>>> = Rc::new(RefCell::new(Vec::new()));
            let errs_c = errs.clone();
            let store = DomainStore::new(
                nsh_core::prelude::Owner::current(),
                move |msg| errs_c.borrow_mut().push(msg),
                5_000,
            );

            // Seed Config (cached) while leaving Rules uncached.
            store.seed(&[DomainProjection {
                domain: DomainName::Config,
                group_key: None,
                generation: 0,
                revision: 1,
                config_revision: 1,
                data: json!({
                    "activeProfile": "p1",
                    "mode": "rule",
                    "vpnOptions": {},
                    "controllerAccess": {},
                    "networkPorts": {}
                }),
                observation: None,
            }]);

            let errs_after = errs.clone();
            store.set_sender(move |cmd, payload, cb| {
                let gen_id = payload
                    .get("generation")
                    .and_then(|v| v.as_u64())
                    .unwrap_or(1);
                if cmd == "state.subscribe" {
                    cb(Ok(json!({
                        "generation": gen_id,
                        "revision": 2,
                        "changes": [
                            { "domain": "config", "revision": 2 },
                            { "domain": "rules", "revision": 2 }
                        ]
                    })));
                } else {
                    let dom = payload.get("domain").and_then(|v| v.as_str()).unwrap_or("");
                    if dom == "rules" {
                        cb(Err("uncached rules failed".to_owned()));
                    } else if dom == "config" {
                        cb(Err("cached refresh failed".to_owned()));
                    } else {
                        cb(Err("ignored".to_owned()));
                    }
                }
            });

            store.set_page_domains(&[DomainName::Rules]);
            store.connect();

            let done = nsh_core::prelude::signal(false);
            let store_check = store.clone();
            let _h =
                nsh_core::prelude::set_timeout(std::time::Duration::from_millis(20), move || {
                    // Retry the same failing cached domain in the same generation -> must deduplicate.
                    store_check.retry_domains(&[DomainName::Config]);
                    let list = errs_after.borrow().clone();
                    let rules_err = store_check.error_domains(&[DomainName::Rules]);
                    store_check.dispose();
                    *RESULT.lock().unwrap() = Some(if rules_err != "uncached rules failed" {
                        Err(format!("expected rules domain error, got: {rules_err:?}"))
                    } else if list != vec!["cached refresh failed".to_owned()] {
                        Err(format!(
                            "expected single deduplicated background error, got: {list:?}"
                        ))
                    } else {
                        Ok(())
                    });
                    done.set(true);
                });

            view().child(nsh_core::prelude::when(
                move || done.get(),
                || nsh_core::prelude::text("probe-done"),
            ))
        }
    }

    let mut app = Headless::start(EngineConfig::new(Root::of::<ErrorReportingProbe>()))
        .expect("start error reporting probe");
    app.wait_for("probe-done").expect("probe should finish");
    RESULT.lock().unwrap().take().unwrap().unwrap();
}

#[test]
fn warning_seq_does_not_stay_poisoned_after_earlier_warning() {
    static RESULT: Mutex<Option<Result<(), String>>> = Mutex::new(None);
    *RESULT.lock().unwrap() = None;

    struct WarningSeqProbe;
    impl Component for WarningSeqProbe {
        type Props = ();
        type Event = NoEvent;

        fn view(_: (), _: Scope<Self::Event>) -> impl IntoElement {
            let client = CoreClient::new();
            let done = nsh_core::prelude::signal(false);

            // Emit an earlier warning so `has_warning()` stays true.
            client.push_warning("Earlier transient warning");
            let seq_after_first = client.warning_seq();

            let c_task = client.clone();
            client.spawn_task(async move {
                let res = c_task
                    .run_raw("test.ok", json!({}), Some("Saved successfully".to_owned()))
                    .await;
                let cancelled: Option<Option<paws_nsh::model::ImportedFile>> = c_task
                    .run_typed("platform.importFile", json!({}), None)
                    .await;

                let notice = c_task.notice_signal().get_untracked().1;
                let err = c_task.error_text();
                let still_has_warning = c_task.has_warning();
                let seq_after_run = c_task.warning_seq();

                *RESULT.lock().unwrap() = Some(if !still_has_warning || seq_after_first == 0 {
                    Err("expected earlier warning to remain recorded".to_owned())
                } else if seq_after_run != seq_after_first {
                    Err(format!(
                        "unexpected warning_seq bump: {seq_after_first} -> {seq_after_run}"
                    ))
                } else if res.is_none() {
                    Err(format!("expected test.ok run_raw to succeed, err={err:?}"))
                } else if notice != "Saved successfully" {
                    Err(format!(
                        "expected notice after prior warning, got: {notice:?}"
                    ))
                } else if cancelled != Some(None) {
                    Err(format!(
                        "expected null importFile to decode as Some(None), got: {cancelled:?}"
                    ))
                } else if !err.is_empty() {
                    Err(format!(
                        "expected zero error after cancelled importFile, got: {err:?}"
                    ))
                } else {
                    Ok(())
                });
                done.set(true);
            });

            view().child(nsh_core::prelude::when(
                move || done.get(),
                || nsh_core::prelude::text("warning-seq-done"),
            ))
        }
    }

    let channel = nsh_engine::HostChannel::new();
    channel.handle("core.init", |call| {
        call.resolve(json!({ "preferences": null, "initialDomains": [] }));
    });
    channel.handle("core.command", |call| {
        let req_id = call.data().get("id").and_then(|v| v.as_u64()).unwrap_or(1);
        call.resolve(json!({
            "id": req_id,
            "ok": true,
            "data": null,
            "barrier": null
        }));
    });

    let mut cfg = EngineConfig::new(
        Root::of::<WarningSeqProbe>().capabilities_json(paws_nsh::CAPABILITIES_JSON),
    );
    cfg.host = channel;
    let mut app = Headless::start(cfg).expect("start warning seq probe");
    app.wait_for("warning-seq-done")
        .expect("warning seq probe should finish");
    RESULT.lock().unwrap().take().unwrap().unwrap();
}

#[test]
fn normalize_js_numbers_and_domain_store_strict_typed_deserialization() {
    // 1. Direct unit check: napi-ohos encodes JS ints > u32::MAX as f64 JSON numbers.
    let mut status_val = json!({
        "vpnRunning": true,
        "vpnLifecycle": "connected",
        "vpnConnectedAt": serde_json::Number::from_f64(1_798_516_325_231.0).unwrap(),
        "networkProtected": true,
        "engineLoaded": true,
        "activeEngine": "mihomo"
    });
    assert!(
        serde_json::from_value::<StatusDomain>(status_val.clone()).is_err(),
        "raw float vpnConnectedAt should fail strict u64 deserialization before normalization"
    );
    normalize_js_numbers(&mut status_val);
    let parsed_status: StatusDomain =
        serde_json::from_value(status_val).expect("normalized StatusDomain should deserialize");
    assert_eq!(parsed_status.vpn_lifecycle, "connected");
    assert_eq!(parsed_status.vpn_connected_at, Some(1_798_516_325_231));

    let mut profiles_val = json!({
        "profiles": [
            {
                "id": "p1",
                "name": "Large Quota",
                "source": "https://example.com/sub",
                "active": true,
                "uploadBytes": serde_json::Number::from_f64(5_368_709_120.0).unwrap(),
                "downloadBytes": serde_json::Number::from_f64(10_737_418_240.0).unwrap(),
                "subscriptionUserInfo": {
                    "uploadBytes": serde_json::Number::from_f64(5_368_709_120.0).unwrap(),
                    "downloadBytes": serde_json::Number::from_f64(10_737_418_240.0).unwrap(),
                    "totalBytes": serde_json::Number::from_f64(214_748_364_800.0).unwrap()
                }
            }
        ]
    });
    assert!(
        serde_json::from_value::<ProfilesDomain>(profiles_val.clone()).is_err(),
        "raw float totalBytes should fail strict u64 deserialization before normalization"
    );
    normalize_js_numbers(&mut profiles_val);
    let parsed_profiles: ProfilesDomain =
        serde_json::from_value(profiles_val).expect("normalized ProfilesDomain should deserialize");
    assert_eq!(parsed_profiles.profiles[0].upload_bytes, 5_368_709_120);
    assert_eq!(
        parsed_profiles.profiles[0]
            .subscription_user_info
            .as_ref()
            .and_then(|u| u.total_bytes),
        Some(214_748_364_800)
    );

    // Non-integral floats stay floating-point, while negative safe-int floats normalize to i64.
    let mut mixed = json!({
        "rate": serde_json::Number::from_f64(12.5).unwrap(),
        "neg": serde_json::Number::from_f64(-9_007_199_254_740_991.0).unwrap()
    });
    normalize_js_numbers(&mut mixed);
    assert_eq!(mixed["rate"].as_f64(), Some(12.5));
    assert_eq!(mixed["neg"].as_i64(), Some(-9_007_199_254_740_991));

    // 2. DomainStore::seed normalizes float JS numbers and query_entry fails cleanly on invalid typed payloads.
    static RESULT: Mutex<Option<Result<(), String>>> = Mutex::new(None);
    *RESULT.lock().unwrap() = None;

    struct StrictDecodeProbe;
    impl Component for StrictDecodeProbe {
        type Props = ();
        type Event = NoEvent;

        fn view(_: (), _: Scope<Self::Event>) -> impl IntoElement {
            let store = DomainStore::new(nsh_core::prelude::Owner::current(), |_| {}, 5_000);
            store.seed(&[DomainProjection {
                domain: DomainName::Profiles,
                group_key: None,
                generation: 0,
                revision: 1,
                config_revision: 1,
                data: json!({
                    "profiles": [{
                        "id": "p-big",
                        "name": "Big",
                        "source": "https://example.com",
                        "active": true,
                        "subscriptionUserInfo": {
                            "totalBytes": serde_json::Number::from_f64(214_748_364_800.0).unwrap()
                        }
                    }]
                }),
                observation: None,
            }]);

            let seeded_ok = store
                .profiles()
                .and_then(|d| d.profiles.into_iter().next())
                .and_then(|p| p.subscription_user_info)
                .and_then(|u| u.total_bytes)
                == Some(214_748_364_800);

            store.set_sender(move |cmd, payload, cb| {
                let gen_id = payload
                    .get("generation")
                    .and_then(|v| v.as_u64())
                    .unwrap_or(1);
                if cmd == "state.subscribe" {
                    cb(Ok(json!({
                        "generation": gen_id,
                        "revision": 2,
                        "changes": [
                            { "domain": "status", "revision": 2 }
                        ]
                    })));
                } else {
                    cb(Ok(json!({
                        "domain": "status",
                        "groupKey": null,
                        "generation": gen_id,
                        "revision": 2,
                        "configRevision": 1,
                        "data": {
                            "vpnSessionId": "s-1",
                            "vpnLifecycle": "connected",
                            "engineLoaded": true,
                            "activeEngine": "mihomo",
                            "running": true,
                            "vpnRunning": true,
                            "networkProtected": true,
                            "networkProtectError": null,
                            "controllerRunning": true,
                            "controllerAddr": "127.0.0.1:9090",
                            "exitLocation": { "ip": 12345 }
                        },
                        "observation": null
                    })));
                }
            });
            store.set_page_domains(&[DomainName::Status]);
            store.connect();

            let done = nsh_core::prelude::signal(false);
            let store_chk = store.clone();
            let _h =
                nsh_core::prelude::set_timeout(std::time::Duration::from_millis(20), move || {
                    let has_status = store_chk.has_untracked(&[DomainName::Status]);
                    let status_err = store_chk.error_domains(&[DomainName::Status]);
                    store_chk.dispose();
                    *RESULT.lock().unwrap() = Some(if !seeded_ok {
                        Err("DomainStore::seed failed to normalize float totalBytes".to_owned())
                    } else if has_status {
                        Err(
                            "DomainStore should not mark invalid typed Status payload as has_data"
                                .to_owned(),
                        )
                    } else if !status_err.contains("Invalid status query payload") {
                        Err(format!(
                            "expected strict typed decode error for status, got: {status_err:?}"
                        ))
                    } else {
                        Ok(())
                    });
                    done.set(true);
                });

            view().child(nsh_core::prelude::when(
                move || done.get(),
                || nsh_core::prelude::text("strict-decode-done"),
            ))
        }
    }

    let mut app = Headless::start(EngineConfig::new(Root::of::<StrictDecodeProbe>()))
        .expect("start strict decode probe");
    app.wait_for("strict-decode-done")
        .expect("strict decode probe should finish");
    RESULT.lock().unwrap().take().unwrap().unwrap();
}

#[test]
fn vpn_wire_collections_default_to_absent_not_null() {
    // Both engines.decision and settings.vpn are decoded by the core as
    // Vec / BTreeMap with serde defaults. Null bypasses those defaults.
    let mut opts = paws_nsh::model::VpnOptions::default();
    let minimal = serde_json::to_value(&opts).unwrap();
    for key in [
        "trustedApplications",
        "blockedApplications",
        "dnsFallbacks",
        "dnsNameserverPolicy",
    ] {
        assert!(minimal.get(key).is_none(), "{key}");
    }
    opts.trusted_applications = Some(Vec::new());
    opts.blocked_applications = Some(vec!["example.app".to_owned()]);
    let explicit = serde_json::to_value(&opts).unwrap();
    assert_eq!(explicit["trustedApplications"], serde_json::json!([]));
    assert_eq!(
        explicit["blockedApplications"],
        serde_json::json!(["example.app"])
    );
}

#[test]
fn appearance_radio_group_handles_tab_and_arrows() {
    struct ThemePicker;
    impl Component for ThemePicker {
        type Props = ();
        type Event = NoEvent;
        fn view(_: (), _: Scope<Self::Event>) -> impl IntoElement {
            use paws_nsh::ui::controls::{ChoiceOption, radio_group};
            let theme = nsh_core::prelude::signal("system".to_owned());
            radio_group(
                "Theme".to_owned(),
                vec![
                    ChoiceOption::simple("system", "System"),
                    ChoiceOption::simple("dark", "Dark"),
                ],
                move || theme.get(),
                move |v| theme.set(v),
                true,
                Some("theme"),
            )
        }
    }
    let mut cfg = EngineConfig::new(nsh_testing::windowed_root::<ThemePicker>());
    cfg.environment.os = nsh_core::platform::Os::Linux;
    cfg.environment.idiom = nsh_core::platform::Idiom::Desktop;
    let mut app = Headless::start(cfg).unwrap();
    app.wait_for("id:theme-system").unwrap();
    app.press_key("tab").unwrap();
    for (key, id) in [("down", "id:theme-dark"), ("up", "id:theme-system")] {
        app.press_key(key).unwrap();
        assert_eq!(
            app.screen().accessibility_state(id).unwrap().checked,
            Some(nsh_core::Checked::True)
        );
    }
}

#[test]
fn busy_controls_retain_geometry_and_use_native_motion_unless_reduced() {
    use nsh_core::{MountItem, transition};
    use paws_nsh::ui::controls::{
        ActionKind, ActionProps, IconBtnProps, action_button, icon_button,
    };
    use paws_nsh::ui::icons::IconName;

    struct Actions;
    impl Component for Actions {
        type Props = ();
        type Event = NoEvent;
        fn view(_: (), _: Scope<Self::Event>) -> impl IntoElement {
            use nsh_core::prelude::*;
            let mut root = view().items_start();
            for loading in [false, true] {
                let state = if loading { "busy" } else { "ready" };
                root = root
                    .child(action_button(ActionProps {
                        id: Some(format!("save-{state}")),
                        label: "Save".into(),
                        icon: Some(IconName::Save),
                        kind: ActionKind::Primary,
                        loading,
                        ..Default::default()
                    }))
                    .child(icon_button(IconBtnProps {
                        id: Some(format!("refresh-{state}")),
                        icon: IconName::RefreshCw,
                        label: "Refresh".into(),
                        large: false,
                        loading,
                        disabled: false,
                        on_press: Rc::new(|| {}),
                    }));
            }
            root
        }
    }
    for reduced in [false, true] {
        let mut cfg = EngineConfig::new(Root::of::<Actions>());
        cfg.environment.reduce_motion = reduced;
        let mut app = Headless::start(cfg).unwrap();
        let mut spins = Vec::new();
        while let Some(batch) = app.next_batch(std::time::Duration::from_secs(1)) {
            for item in batch.items {
                if let MountItem::ViewStyle { style, .. } = item
                    && style.animation.is_some()
                {
                    spins.push(style);
                }
            }
            if app.screen().matches("id:refresh-busy").unwrap() {
                break;
            }
        }
        for action in ["save", "refresh"] {
            let ready = format!("id:{action}-ready");
            let busy = format!("id:{action}-busy");
            let size = |id: &str| app.screen().layout(id).unwrap().unwrap().bounds.size;
            assert_eq!(size(&ready), size(&busy));
            let state = app.screen().accessibility_state(&busy).unwrap();
            assert!(state.disabled && state.busy);
            assert_eq!(
                app.screen().view_style(&busy).unwrap().unwrap().opacity,
                1.0
            );
        }
        assert_eq!(spins.len(), if reduced { 0 } else { 2 });
        for mut style in spins {
            let mut live = transition::Live::default();
            live.restyle(transition::restyle(&Default::default(), &mut style, false).unwrap());
            let mut frame = Default::default();
            for (ms, degrees) in [(0., 0.), (200., 90.), (400., 180.), (1000., 90.)] {
                live.step(ms, &mut frame, &mut style);
                let angle = live.extra().unwrap_or_default().rotate.0.to_degrees();
                assert!((angle - degrees).abs() < 1., "time={ms}, angle={angle}");
            }
        }
    }
}

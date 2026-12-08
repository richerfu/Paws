use std::cell::RefCell;
use std::rc::Rc;
use std::sync::{Arc, Mutex};

use nsh_base::editor::{EditorHighlighter, EditorTextEdit, EditorToken};
use nsh_core::element::{Component, IntoElement, NoEvent, Root, Scope, view};
use nsh_engine::EngineConfig;
use nsh_testing::Headless;
use paws_nsh::about::ABOUT_LINKS;
use paws_nsh::connection_state::{ConnectionState, PendingOperation, connection_state};
use paws_nsh::converter_draft::ConverterDraft;
use paws_nsh::converter_options::{CLIENT_TYPES, REMOTE_CONFIGS};
use paws_nsh::domain_store::{DomainStore, domain_key};
use paws_nsh::draft::{DraftDecision, DraftEdits, draft_decision};
use paws_nsh::layout::workspace_layout;
use paws_nsh::locale::{bytes, bytes_u64, format_rate, includes, is_chinese, timestamp};
use paws_nsh::model::{
    Connection, DomainInterest, DomainName, DomainProjection, DomainRevision, GeodataFile,
    LogEntry, Preferences, Profile, Provider, Proxy, ProxyGroup, Rule, StateBarrier, StateChanged,
    VpnAction,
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
    let mut prefs = Preferences::default();
    prefs.language = "system".into();
    prefs.system_locale = "zh-Hans-CN".into();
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

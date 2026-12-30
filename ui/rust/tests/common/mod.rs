#![allow(dead_code)]

use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex};

use nsh_core::geometry::{Points, Size};
use nsh_core::platform::{Idiom, Locale, Os};
use nsh_engine::{EngineConfig, HostChannel};
use nsh_testing::Headless;
use serde_json::{Value, json};

#[derive(Debug, Clone)]
pub struct RecordedCommand {
    pub command: String,
    pub payload: Value,
}

#[derive(Debug)]
pub struct MockHostState {
    pub generation: u64,
    pub revision: u64,
    pub config_revision: u64,
    pub commands: Vec<RecordedCommand>,
    pub failing_queries: BTreeSet<String>,
    pub failing_commands: BTreeMap<String, String>,
    pub preferences: Value,
    pub config: Value,
    pub status: Value,
    pub summary: Value,
    pub traffic: Value,
    pub profiles: Value,
    pub proxies: Value,
    pub rules: Value,
    pub providers: Value,
    pub geodata: Value,
    pub connections: Value,
    pub requests: Value,
    pub logs: Value,
    pub dns: Value,
    pub about: Value,
    pub profile_yaml: String,
    pub log_recording_enabled: bool,
    pub log_archives: Vec<Value>,
}

impl Default for MockHostState {
    fn default() -> Self {
        Self {
            generation: 1,
            revision: 1,
            config_revision: 1,
            commands: Vec::new(),
            failing_queries: BTreeSet::new(),
            failing_commands: BTreeMap::new(),
            preferences: json!({
                "language": "zh_cn",
                "theme": "system",
                "advanced": true,
                "systemLocale": "zh-CN",
                "systemColorMode": 1
            }),
            config: json!({
                "activeProfile": "p1",
                "mode": "rule",
                "vpnOptions": {
                    "engine": "auto",
                    "stack": "system",
                    "mtu": 1500,
                    "ipv6": false,
                    "systemProxy": false,
                    "dnsHijacking": true,
                    "allowBypass": true,
                    "addresses": ["198.18.0.1/16"],
                    "routes": ["0.0.0.0/0"],
                    "dnsAddresses": ["198.18.0.2"],
                    "dnsServers": ["223.5.5.5"]
                },
                "controllerAccess": {
                    "allowLan": false,
                    "secret": null
                },
                "networkPorts": {
                    "mixedPort": 7890,
                    "controllerPort": 9090,
                    "mixedEnabled": true,
                    "controllerEnabled": true
                }
            }),
            status: json!({
                "vpnSessionId": "sess-1",
                "vpnConnectedAt": 1700000000,
                "vpnLifecycle": "connected",
                "engineLoaded": true,
                "activeEngine": "mihomo",
                "running": true,
                "vpnRunning": true,
                "networkProtected": true,
                "networkProtectError": null,
                "controllerRunning": true,
                "controllerAddr": "127.0.0.1:9090",
                "exitLocation": {
                    "ip": "198.51.100.2",
                    "country": "Singapore",
                    "countryCode": "SG",
                    "provider": "ipapi.co",
                    "error": null
                }
            }),
            summary: json!({
                "appVersion": "2.1.0",
                "profileCount": 2,
                "activeProfileName": "Alpha Sub",
                "globalNodeCount": 3,
                "nodeCount": 3,
                "groupCount": 2,
                "primarySelectedGroup": "Proxy",
                "primarySelectedNode": "HK 01",
                "primarySelectedDelayMs": 42,
                "globalSelectedNode": "HK 01",
                "globalSelectedDelayMs": 42,
                "latestRuleNode": "HK 01",
                "groups": [
                    {
                        "name": "Proxy",
                        "groupType": "Selector",
                        "selected": "HK 01",
                        "fixed": null,
                        "memberCount": 2,
                        "effectiveSelectedNode": "HK 01",
                        "proxies": [
                            { "name": "HK 01", "proxyType": "ss", "delayMs": 42, "selected": true },
                            { "name": "JP 01", "proxyType": "vmess", "delayMs": 65, "selected": false }
                        ]
                    },
                    {
                        "name": "GLOBAL",
                        "groupType": "Selector",
                        "selected": "HK 01",
                        "fixed": null,
                        "memberCount": 2,
                        "effectiveSelectedNode": "HK 01",
                        "proxies": [
                            { "name": "HK 01", "proxyType": "ss", "delayMs": 42, "selected": true },
                            { "name": "DIRECT", "proxyType": "direct", "delayMs": null, "selected": false }
                        ]
                    }
                ]
            }),
            traffic: json!({
                "traffic": {
                    "uploadBytes": 1024,
                    "downloadBytes": 4096,
                    "uploadSpeed": 120.0,
                    "downloadSpeed": 480.0,
                    "tunUploadBytes": 1024,
                    "tunDownloadBytes": 4096
                },
                "trafficHistory": [
                    { "uploadSpeed": 100.0, "downloadSpeed": 400.0 },
                    { "uploadSpeed": 120.0, "downloadSpeed": 480.0 }
                ],
                "controllerDiagnostics": {
                    "memoryAvailable": true,
                    "memoryLimitAvailable": true,
                    "memoryInUseBytes": 16777216,
                    "memoryLimitBytes": 134217728
                },
                "activeProfileUsage": {
                    "uploadBytes": 1024,
                    "downloadBytes": 4096
                },
                "connectionSummaryAvailable": true,
                "connectionSummary": {
                    "count": 1,
                    "uploadBytes": 512,
                    "downloadBytes": 2048,
                    "recent": []
                }
            }),
            profiles: json!({
                "profiles": [
                    {
                        "id": "p1",
                        "name": "Alpha Sub",
                        "source": "https://example.com/sub.yaml",
                        "active": true,
                        "subscriptionUrl": "https://example.com/sub.yaml",
                        "ruleCount": 12,
                        "hasBackup": true,
                        "uploadBytes": 1024,
                        "downloadBytes": 4096
                    },
                    {
                        "id": "p2",
                        "name": "Backup Local",
                        "source": "local.yaml",
                        "active": false,
                        "ruleCount": 4,
                        "hasBackup": false
                    }
                ]
            }),
            proxies: json!({
                "proxyGroups": [
                    {
                        "name": "Proxy",
                        "groupType": "Selector",
                        "selected": "HK 01",
                        "fixed": null,
                        "memberCount": 2,
                        "effectiveSelectedNode": "HK 01",
                        "proxies": [
                            { "name": "HK 01", "proxyType": "ss", "delayMs": 42, "selected": true },
                            { "name": "JP 01", "proxyType": "vmess", "delayMs": 65, "selected": false }
                        ]
                    },
                    {
                        "name": "GLOBAL",
                        "groupType": "Selector",
                        "selected": "HK 01",
                        "fixed": null,
                        "memberCount": 2,
                        "effectiveSelectedNode": "HK 01",
                        "proxies": [
                            { "name": "HK 01", "proxyType": "ss", "delayMs": 42, "selected": true },
                            { "name": "DIRECT", "proxyType": "direct", "delayMs": null, "selected": false }
                        ]
                    }
                ]
            }),
            rules: json!({
                "rules": [
                    {
                        "id": "r1",
                        "profileId": "p1",
                        "line": "DOMAIN-SUFFIX,example.com,Proxy",
                        "enabled": true,
                        "order": 0,
                        "source": "custom"
                    }
                ],
                "runtimeRules": [
                    {
                        "ruleType": "DOMAIN-SUFFIX",
                        "payload": "example.com",
                        "target": "Proxy"
                    }
                ]
            }),
            providers: json!({
                "providers": [
                    {
                        "name": "AirportA",
                        "providerType": "proxy",
                        "vehicleType": "HTTP",
                        "cacheExists": true,
                        "members": [
                            { "name": "Edge-1", "proxyType": "ss", "alive": true, "delayMs": 38 }
                        ]
                    }
                ],
                "runtimeAvailability": []
            }),
            geodata: json!({
                "geodata": [
                    {
                        "name": "geoip.metadb",
                        "path": "geoip.metadb",
                        "exists": true,
                        "bytes": 102400
                    }
                ]
            }),
            connections: json!({
                "connections": [
                    {
                        "id": "conn-1",
                        "host": "api.example.com",
                        "domain": "api.example.com",
                        "destinationIp": "93.184.216.34",
                        "destinationPort": 443,
                        "network": "tcp",
                        "rule": "MATCH",
                        "proxy": "HK 01",
                        "chains": ["Proxy", "HK 01"],
                        "uploadBytes": 512,
                        "downloadBytes": 2048,
                        "active": true
                    }
                ]
            }),
            requests: json!({
                "requestHistory": [
                    {
                        "id": "conn-1",
                        "host": "api.example.com",
                        "domain": "api.example.com",
                        "destinationIp": "93.184.216.34",
                        "destinationPort": 443,
                        "network": "tcp",
                        "rule": "MATCH",
                        "proxy": "HK 01",
                        "chains": ["Proxy", "HK 01"],
                        "uploadBytes": 512,
                        "downloadBytes": 2048,
                        "active": true
                    }
                ],
                "sampled": false
            }),
            logs: json!({
                "logs": [
                    { "level": "info", "message": "Core tunnel started cleanly", "timestamp": "12:00:01" },
                    { "level": "warn", "message": "UDP fallback retry queued", "timestamp": "12:00:02" }
                ],
                "recordingError": null
            }),
            dns: json!({
                "dns": {
                    "model": "fake-ip",
                    "listen": "127.0.0.1:1053",
                    "upstreams": ["https://dns.alidns.com/dns-query"],
                    "fallbacks": ["1.1.1.1"],
                    "statisticsAvailable": true,
                    "handledPackets": 42,
                    "cacheHits": 30,
                    "cacheMisses": 12,
                    "recentQueries": []
                }
            }),
            about: json!({
                "about": {
                    "appVersion": "2.1.0",
                    "coreVersion": "2.1.0",
                    "meowRsVersion": "0.1.0",
                    "mihomoVersion": "1.10.0",
                    "singBoxVersion": "1.13.21",
                    "rustVersion": "1.90.0",
                    "uiRuntime": "nsh-platform-harmonyos",
                    "uiRuntimeVersion": "nsh-platform-harmonyos-0.11.0",
                    "privacySummary": ["Paws stores configurations locally only."],
                    "exitIpServices": [
                        { "name": "ipapi.co", "documentationUrl": "https://ipapi.co/" }
                    ]
                }
            }),
            profile_yaml: "mixed-port: 7890\nmode: rule\nproxies: []\nproxy-groups: []\nrules:\n  - MATCH,DIRECT\n".to_owned(),
            log_recording_enabled: true,
            log_archives: vec![json!({
                "fileName": "paws-2026-12-06.log",
                "bytes": 4096,
                "date": "2026-12-06",
                "active": false
            })],
        }
    }
}

impl MockHostState {
    fn projection(&self, domain: &str, group_key: Option<&str>) -> Value {
        let data = match domain {
            "config" => self.config.clone(),
            "status" => self.status.clone(),
            "summary" => self.summary.clone(),
            "traffic" => self.traffic.clone(),
            "profiles" => self.profiles.clone(),
            "proxies" => self.proxies.clone(),
            "rules" => self.rules.clone(),
            "providers" => self.providers.clone(),
            "geodata" => self.geodata.clone(),
            "connections" => self.connections.clone(),
            "requests" => self.requests.clone(),
            "logs" => self.logs.clone(),
            "dns" => self.dns.clone(),
            "about" => self.about.clone(),
            _ => Value::Null,
        };
        json!({
            "domain": domain,
            "groupKey": group_key,
            "generation": self.generation,
            "revision": self.revision,
            "configRevision": self.config_revision,
            "data": data,
        })
    }

    pub fn launch_params(&self) -> Value {
        json!({
            "preferences": self.preferences,
            "initialDomains": [
                self.projection("config", None),
                self.projection("status", None),
                self.projection("summary", None),
                self.projection("traffic", None),
            ]
        })
    }
}

pub struct MockHost {
    pub channel: HostChannel,
    pub state: Arc<Mutex<MockHostState>>,
}

impl MockHost {
    pub fn new() -> Self {
        Self::with_language("zh_cn")
    }

    pub fn with_language(language: &str) -> Self {
        let mut fixture = MockHostState::default();
        fixture.preferences["language"] = json!(language);
        let state = Arc::new(Mutex::new(fixture));
        let channel = HostChannel::new();

        {
            let guard = state.lock().unwrap();
            channel
                .send("core.init", guard.launch_params())
                .expect("send core.init");
        }

        {
            let st = state.clone();
            channel.handle("core.init", move |call| {
                let payload = st.lock().unwrap().launch_params();
                call.resolve(payload);
            });
        }

        {
            let st = state.clone();
            channel.handle("core.subscribe", move |call| {
                let req_id = call.data().get("id").and_then(|v| v.as_u64()).unwrap_or(1);
                let payload = call.data().get("payload").cloned().unwrap_or(Value::Null);
                let gen_id = payload
                    .get("generation")
                    .and_then(|v| v.as_u64())
                    .unwrap_or(1);
                let domains = payload
                    .get("domains")
                    .and_then(|v| v.as_array())
                    .cloned()
                    .unwrap_or_default();
                let mut guard = st.lock().unwrap();
                guard.generation = gen_id;
                let rev = guard.revision;
                let changes: Vec<Value> = domains
                    .iter()
                    .map(|item| {
                        let domain = item
                            .get("domain")
                            .and_then(|v| v.as_str())
                            .unwrap_or("status");
                        let group_key = item.get("groupKey").cloned().unwrap_or(Value::Null);
                        json!({
                            "domain": domain,
                            "groupKey": group_key,
                            "revision": rev,
                        })
                    })
                    .collect();
                call.resolve(json!({
                    "id": req_id,
                    "ok": true,
                    "data": {
                        "generation": gen_id,
                        "revision": rev,
                        "changes": changes,
                    }
                }));
            });
        }

        {
            let st = state.clone();
            channel.handle("core.query", move |call| {
                let req_id = call.data().get("id").and_then(|v| v.as_u64()).unwrap_or(1);
                let payload = call.data().get("payload").cloned().unwrap_or(Value::Null);
                let domain = payload
                    .get("domain")
                    .and_then(|v| v.as_str())
                    .unwrap_or("status")
                    .to_owned();
                let group_key = payload
                    .get("groupKey")
                    .and_then(|v| v.as_str())
                    .map(str::to_owned);
                let guard = st.lock().unwrap();
                if guard.failing_queries.contains(&domain) {
                    call.resolve(json!({
                        "id": req_id,
                        "ok": false,
                        "error": format!("Simulated query failure for {domain}")
                    }));
                    return;
                }
                let proj = guard.projection(&domain, group_key.as_deref());
                call.resolve(json!({
                    "id": req_id,
                    "ok": true,
                    "data": proj
                }));
            });
        }

        {
            let st = state.clone();
            let ch = channel.clone();
            channel.handle("core.command", move |call| {
                let req_id = call.data().get("id").and_then(|v| v.as_u64()).unwrap_or(1);
                let command = call
                    .data()
                    .get("command")
                    .and_then(|v| v.as_str())
                    .unwrap_or_default()
                    .to_owned();
                let payload = call.data().get("payload").cloned().unwrap_or(Value::Null);

                let (reply, changed_push, prefs_push) = {
                    let mut guard = st.lock().unwrap();
                    guard.commands.push(RecordedCommand {
                        command: command.clone(),
                        payload: payload.clone(),
                    });
                    if let Some(err_msg) = guard.failing_commands.get(&command).cloned() {
                        let reply = json!({
                            "id": req_id,
                            "ok": false,
                            "error": err_msg,
                        });
                        (reply, None, None)
                    } else {
                    let mut changed: Vec<&str> = Vec::new();
                    let mut prefs_out: Option<Value> = None;

                    let data = match command.as_str() {
                        "mode.set" => {
                            if let Some(m) = payload.get("mode").and_then(|v| v.as_str()) {
                                guard.config["mode"] = json!(m);
                                guard.revision += 1;
                                guard.config_revision += 1;
                                changed.push("config");
                            }
                            Value::Null
                        }
                        "vpn.start" => {
                            guard.status["vpnRunning"] = json!(true);
                            guard.status["running"] = json!(true);
                            guard.status["vpnLifecycle"] = json!("connected");
                            guard.status["networkProtected"] = json!(true);
                            guard.revision += 1;
                            changed.push("status");
                            Value::Null
                        }
                        "vpn.stop" => {
                            guard.status["vpnRunning"] = json!(false);
                            guard.status["running"] = json!(false);
                            guard.status["vpnLifecycle"] = json!("stopped");
                            guard.status["networkProtected"] = json!(false);
                            guard.revision += 1;
                            changed.push("status");
                            Value::Null
                        }
                        "proxies.select" => {
                            let group_name = payload
                                .get("group")
                                .and_then(|v| v.as_str())
                                .unwrap_or_default()
                                .to_owned();
                            let node_name = payload
                                .get("name")
                                .and_then(|v| v.as_str())
                                .unwrap_or_default()
                                .to_owned();
                            if let Some(arr) = guard.proxies["proxyGroups"].as_array_mut() {
                                for g in arr {
                                    if g.get("name").and_then(|v| v.as_str()) == Some(&group_name) {
                                        g["selected"] = json!(node_name);
                                        g["effectiveSelectedNode"] = json!(node_name);
                                        if let Some(members) = g["proxies"].as_array_mut() {
                                            for m in members {
                                                let match_n =
                                                    m.get("name").and_then(|v| v.as_str())
                                                        == Some(&node_name);
                                                m["selected"] = json!(match_n);
                                            }
                                        }
                                    }
                                }
                            }
                            guard.revision += 1;
                            changed.push("proxies");
                            changed.push("summary");
                            Value::Null
                        }
                        "profiles.import" | "profiles.importUrl" | "profiles.importContent" => {
                            let name = payload
                                .get("name")
                                .and_then(|v| v.as_str())
                                .filter(|s| !s.is_empty())
                                .unwrap_or("Imported Profile")
                                .to_owned();
                            let source = payload
                                .get("url")
                                .or_else(|| payload.get("input"))
                                .and_then(|v| v.as_str())
                                .unwrap_or("https://example.com/imported.yaml")
                                .to_owned();
                            if let Some(arr) = guard.profiles["profiles"].as_array_mut() {
                                arr.push(json!({
                                    "id": "p3",
                                    "name": name,
                                    "source": source,
                                    "active": false,
                                    "ruleCount": 1
                                }));
                            }
                            guard.revision += 1;
                            guard.config_revision += 1;
                            changed.push("profiles");
                            changed.push("config");
                            json!({ "id": "p3" })
                        }
                        "profiles.read" => json!(guard.profile_yaml),
                        "profiles.validate" => json!({ "ok": true }),
                        "profiles.save" => {
                            if let Some(content) = payload.get("content").and_then(|v| v.as_str()) {
                                guard.profile_yaml = content.to_owned();
                            }
                            guard.revision += 1;
                            guard.config_revision += 1;
                            changed.push("profiles");
                            changed.push("config");
                            Value::Null
                        }
                        "profiles.refreshAll" => {
                            guard.revision += 1;
                            changed.push("profiles");
                            Value::Null
                        }
                        "converter.loadDraft" => json!({
                            "advanced": false,
                            "source_sub_url": "",
                            "client_type": "clash",
                            "backend": "https://api.v1.mk/sub?",
                            "remote_config": "",
                            "exclude_remarks": "",
                            "include_remarks": "",
                            "filename": "",
                            "emoji": true,
                            "node_list": false,
                            "sort": false,
                            "udp": false,
                            "need_udp": false,
                            "tfo": false,
                            "scv": false,
                            "fdn": false,
                            "expand": true,
                            "append_type": false,
                            "insert": true,
                            "new_name": true,
                            "surge_doh": false,
                            "clash_doh": false,
                            "custom_params": [],
                            "short_url_api": "",
                            "config_upload_api": ""
                        }),
                        "converter.buildUrl" => {
                            json!(
                                "https://api.v1.mk/sub?target=clash&url=https%3A%2F%2Fexample.com"
                            )
                        }
                        "connections.close" => {
                            let id = payload
                                .get("id")
                                .and_then(|v| v.as_str())
                                .unwrap_or_default()
                                .to_owned();
                            if let Some(arr) = guard.connections["connections"].as_array_mut() {
                                arr.retain(|c| c.get("id").and_then(|v| v.as_str()) != Some(&id));
                            }
                            guard.revision += 1;
                            changed.push("connections");
                            Value::Null
                        }
                        "logs.recordingStatus" => json!({
                            "enabled": guard.log_recording_enabled,
                            "archives": guard.log_archives,
                            "lastError": null
                        }),
                        "logs.setRecording" => {
                            let enabled = payload
                                .get("enabled")
                                .and_then(|v| v.as_bool())
                                .unwrap_or(false);
                            guard.log_recording_enabled = enabled;
                            guard.revision += 1;
                            changed.push("logs");
                            json!({
                                "enabled": enabled,
                                "archives": guard.log_archives,
                                "lastError": null
                            })
                        }
                        "engines.decision" => {
                            let engine = payload
                                .pointer("/options/engine")
                                .and_then(|v| v.as_str())
                                .unwrap_or("auto");
                            if engine == "meow" {
                                json!({
                                    "selected": "mihomo",
                                    "reasons": ["Current rules require mihomo fallback"]
                                })
                            } else {
                                json!({
                                    "selected": if engine == "auto" { "mihomo" } else { engine },
                                    "reasons": []
                                })
                            }
                        }
                        "settings.meshNetworks" => json!([{"id":"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa","online":true,
                         "v4":"10.42.0.2/24","peers":[{"name":"office","v4":"10.42.0.3/24","hops":1,"latency":7}],
                         "service":{"networkId":"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa","name":"Lab","cidrs":["10.42.0.0/24"],"domains":["et.net"],"enabled":true,"inbound":false,"broadcast":false,"exitRoutes":""}},{"id":"bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb","online":false}]),
                        "settings.overrides" => json!({
                            "profileName":"Office QA",
                            "options":{
                                "network":{"enabled":false,"ipv6":false,"routes":"","addresses":"","tcpConcurrent":false,"unifiedDelay":false,"hosts":""},
                                "dns":{"enabled":false,"mode":"","fakeIpRange":"","fakeIpFilter":"","bootstrap":"","proxyServers":"","directServers":"","ipv6":false,"preferH3":false,"respectRules":false,"fallbackDomains":"","fallbackCidrs":""},
                                "scripts":[],"mesh":[]
                            },
                            "resolver":{"enabled":false,"upstreams":"1.1.1.1","fallbacks":"","policy":""},
                            "rules":"DOMAIN,local.test,DIRECT"
                        }),
                        "settings.previewOverrides"=>json!({"addresses":["172.19.0.1/30"],"routes":["0.0.0.0/0"],"ruleCount":2,"scriptCount":1,"firstRules":["DOMAIN,example.org,DIRECT"],"dnsMode":"fake-ip"}),
                        "settings.applyOverrides"=>{
                            guard.revision+=1;
                            guard.config_revision+=1;
                            changed.push("config");
                            json!({"revision":guard.config_revision.to_string()})
                        }
                        "settings.vpn" => {
                            if let Some(opts) = payload.get("options").and_then(|v| v.as_object()) {
                                for (k, v) in opts {
                                    guard.config["vpnOptions"][k] = v.clone();
                                }
                            }
                            guard.revision += 1;
                            guard.config_revision += 1;
                            changed.push("config");
                            Value::Null
                        }
                        "preferences.set" => {
                            if let Some(obj) = payload.as_object() {
                                for (k, v) in obj {
                                    guard.preferences[k] = v.clone();
                                }
                            }
                            guard.revision += 1;
                            changed.push("config");
                            prefs_out = Some(guard.preferences.clone());
                            Value::Null
                        }
                        "diagnostics.watchGet" => json!({
                            "enabled": false,
                            "group": "",
                            "url": "https://www.gstatic.com/generate_204"
                        }),
                        "diagnostics.healthGet" => json!({
                            "session": "sess-1",
                            "engine": "mihomo",
                            "checks": []
                        }),
                        "diagnostics.probe" => json!({
                            "delay": 88,
                            "sessionId": "sess-1"
                        }),
                        _ => Value::Null,
                    };

                    let gen_id = guard.generation;
                    let rev = guard.revision;
                    let required: Vec<Value> = changed
                        .iter()
                        .map(|d| json!({ "domain": d, "revision": rev }))
                        .collect();
                    let barrier = if required.is_empty() {
                        Value::Null
                    } else {
                        json!({ "generation": gen_id, "required": required })
                    };
                    let reply = json!({
                        "id": req_id,
                        "ok": true,
                        "data": data,
                        "barrier": barrier,
                    });
                    let chg_ev = if required.is_empty() {
                        None
                    } else {
                        Some(json!({
                            "generation": gen_id,
                            "revision": rev,
                            "changes": required,
                        }))
                    };
                    (reply, chg_ev, prefs_out)
                    }
                };

                if let Some(prefs) = prefs_push {
                    let _ = ch.send("core.preferences", prefs);
                }
                if let Some(chg) = changed_push {
                    let _ = ch.send("core.changed", chg);
                }
                call.resolve(reply);
            });
        }

        Self { channel, state }
    }

    pub fn commands(&self) -> Vec<RecordedCommand> {
        self.state.lock().unwrap().commands.clone()
    }

    pub fn set_subscription_usage(&self, upload: u64, download: u64, total: Option<u64>) {
        self.state.lock().unwrap().profiles["profiles"][0]["subscriptionUserInfo"] = json!({
            "uploadBytes": upload, "downloadBytes": download, "totalBytes": total
        });
    }

    pub fn set_failing_query(&self, domain: &str, fail: bool) {
        let mut guard = self.state.lock().unwrap();
        if fail {
            guard.failing_queries.insert(domain.to_owned());
        } else {
            guard.failing_queries.remove(domain);
        }
    }

    pub fn set_failing_command(&self, command: &str, error: Option<&str>) {
        let mut guard = self.state.lock().unwrap();
        match error {
            Some(msg) => {
                guard
                    .failing_commands
                    .insert(command.to_owned(), msg.to_owned());
            }
            None => {
                guard.failing_commands.remove(command);
            }
        }
    }

    pub fn push_domain_changed(&self, domain: &str) {
        let payload = {
            let mut guard = self.state.lock().unwrap();
            guard.revision += 1;
            json!({
                "generation": guard.generation,
                "revision": guard.revision,
                "changes": [{ "domain": domain, "revision": guard.revision }],
            })
        };
        let _ = self.channel.send("core.changed", payload);
    }
}

pub fn start_phone(host: &MockHost, locale: &str) -> Headless {
    let mut cfg = EngineConfig::new(paws_nsh::root());
    cfg.host = host.channel.clone();
    cfg.viewport = Size {
        width: Points(390.0),
        height: Points(844.0),
    };
    cfg.environment.os = Os::Android;
    cfg.environment.idiom = Idiom::Phone;
    cfg.environment.locale = Locale::parse(locale).unwrap_or(Locale::EN_US);
    Headless::start(cfg).expect("start phone headless app")
}

pub fn start_tablet(host: &MockHost, locale: &str) -> Headless {
    let mut cfg = EngineConfig::new(paws_nsh::root());
    cfg.host = host.channel.clone();
    cfg.viewport = Size {
        width: Points(1024.0),
        height: Points(768.0),
    };
    cfg.environment.os = Os::Android;
    cfg.environment.idiom = Idiom::Pad;
    cfg.environment.locale = Locale::parse(locale).unwrap_or(Locale::EN_US);
    Headless::start(cfg).expect("start tablet headless app")
}

pub fn start_desktop(host: &MockHost, locale: &str) -> Headless {
    let mut cfg = EngineConfig::new(paws_nsh::root());
    cfg.host = host.channel.clone();
    cfg.viewport = Size {
        width: Points(1280.0),
        height: Points(900.0),
    };
    cfg.environment.os = Os::Linux;
    cfg.environment.idiom = Idiom::Desktop;
    cfg.environment.locale = Locale::parse(locale).unwrap_or(Locale::EN_US);
    Headless::start(cfg).expect("start desktop headless app")
}

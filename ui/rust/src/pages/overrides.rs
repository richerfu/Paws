//! One profile-scoped edit session. Only the selected pane is mounted. Fields
//! maintain their own input signals so typing never rebuilds another control.
use crate::model::{DomainName, ImportedFile};
use crate::ui::context::{
    AppContext, ConfirmationOptions, Page, ask_confirmation, confirm_action, use_app,
    use_draft_guard, use_layout, use_lifetime,
};
use crate::ui::controls::{
    ActionKind, ActionProps, ChoiceOption, ChoiceRow, FieldProps, SegmentWidth, TabOption,
    action_button, action_row, keyboard_inset, segmented_tabs, select_menu, text_field,
    toggle_switch,
};
use crate::ui::icons::IconName;
use crate::ui::surface::{card, detail_row, empty_state, hint_text, loading_view, separator};
use crate::ui::tokens::{Palette, font_note, radius_control, spacing};
use nsh_base::editor::editor;
use nsh_core::prelude::*;
use serde_json::{Value, json};
use std::cell::Cell;
use std::rc::Rc;

mod mesh;

const READ: &str = "settings.overrides";
const PREVIEW: &str = "settings.previewOverrides";
const APPLY: &str = "settings.applyOverrides";
const TEMPLATE: &str = "function main(config, profileName) {\n  config.rules.unshift('DOMAIN,example.org,DIRECT');\n  return config;\n}";

#[derive(Clone, Copy)]
struct Edit {
    profile: Signal<String>,
    name: Signal<String>,
    revision: Signal<u64>,
    data: Signal<Value>,
    section: Signal<String>,
    script: Signal<usize>,
    service: Signal<usize>,
    discovered: Signal<Value>,
    scanning: Signal<bool>,
    update: Signal<u64>,
    dirty: Signal<bool>,
    busy: Signal<&'static str>,
    error: Signal<String>,
    preview: Signal<Option<Value>>,
}

impl Edit {
    fn changed(self) {
        self.dirty.set(true);
        self.preview.set(None);
        self.error.set(String::new());
    }
    fn rebuild(self) {
        self.update.update(|n| *n += 1);
    }
    fn write(self, path: &str, next: Value) {
        if !self.busy.get_untracked().is_empty() {
            return;
        }
        batch(|| {
            self.data.update(|data| {
                if let Some(v) = data.pointer_mut(path) {
                    *v = next;
                }
            });
            self.changed();
        });
    }
    fn edit_scripts(self, change: impl FnOnce(&mut Vec<Value>) -> usize) {
        if !self.busy.get_untracked().is_empty() {
            return;
        }
        batch(|| {
            self.data.update(|d| {
                if let Some(list) = d["options"]["scripts"].as_array_mut() {
                    self.script
                        .set(change(list).min(list.len().saturating_sub(1)));
                }
            });
            self.changed();
            self.rebuild();
        });
    }
    fn submit(self, ui: AppContext, live: Rc<Cell<bool>>, command: &'static str) {
        if !self.busy.get_untracked().is_empty() {
            return;
        }
        let Some(active) = ui
            .client
            .with_config_untracked(|c| c.and_then(|c| c.active_profile.clone()))
        else {
            self.error
                .set(ui.tr("请先启用订阅。", "Activate a profile first."));
            return;
        };
        let revision = ui.client.config_revision_untracked();
        if command != READ
            && (self.profile.get_untracked() != active || self.revision.get_untracked() != revision)
        {
            self.error.set(ui.tr(
                "配置已变更。请重新载入后再编辑。",
                "The profile changed. Reload before editing.",
            ));
            return;
        }
        let mut request = json!({"profileId":active,"expectedRevision":revision.to_string()});
        if command != READ {
            request["draft"] = self.data.get_untracked();
        }
        self.busy.set(command);
        self.error.set(String::new());
        let client = ui.client.clone();
        client.spawn_task(async move {
            if command == APPLY
                && !ask_confirmation(
                    &ui,
                    ui.tr("应用当前订阅的覆写？", "Apply overrides to this profile?"),
                    ConfirmationOptions {
                        action_label: ui.tr("应用", "Apply"),
                        cancel_label: None,
                        description: Some(ui.tr(
                            "保存本订阅的所有覆写。已连接时 VPN 将重新配置。",
                            "Save all overrides for this profile. An active VPN will be reconfigured.",
                        )),
                        destructive: false,
                    },
                )
                .await
            {
                if live.get() {
                    self.busy.set("");
                }
                return;
            }
            if !live.get() {
                return;
            }
            // Navigation can replace the observation generation between
            // mounting the page and polling this future. Let the effect below
            // restart this initial read with the current profile and revision.
            if command == READ
                && self.data.with_untracked(Value::is_null)
                && (!config_ready(&ui)
                    || ui.client.config_revision_untracked() != revision
                    || ui.client.with_config_untracked(|c| {
                        c.and_then(|v| v.active_profile.as_ref()) != Some(&active)
                    }))
            {
                self.busy.set("");
                return;
            }
            let result = ui.client.send(command, request).await;
            if !live.get() {
                return;
            }
            batch(|| {
                self.busy.set("");
                match result {
                    Ok(data) if command == READ => {
                        if !data["resolver"].is_object()
                            || !data["rules"].is_string()
                            || !data["options"]["network"].is_object()
                            || !data["options"]["dns"].is_object()
                            || !data["options"]["scripts"].is_array()
                        {
                            self.error.set(ui.tr(
                                "读取配置失败。请重试。",
                                "Invalid profile data. Reload to try again.",
                            ));
                            return;
                        }
                        // Keep the old draft bound to its original profile if a reload fails.
                        self.name
                            .set(data["profileName"].as_str().unwrap_or_default().to_owned());
                        self.profile.set(active);
                        self.revision.set(revision);
                        self.data.set(data);
                        self.dirty.set(false);
                        self.script.set(0);
                        self.service.set(0);

                        self.preview.set(None);
                        self.rebuild();
                    }
                    Ok(data) if command == PREVIEW => self.preview.set(Some(data)),
                    Ok(data) => {
                        if let Some(rev) = data["revision"].as_str().and_then(|s| s.parse().ok()) {
                            self.revision.set(rev);
                        }
                        self.dirty.set(false);
                        self.preview.set(None);
                        ui.client
                            .push_notice(ui.tr("配置覆写已保存", "Overrides saved"));
                    }
                    Err(message) => self.error.set(message),
                }
            });
        });
    }

    fn input(
        self,
        id: &str,
        path: &str,
        title: &str,
        placeholder: &str,
        lines: usize,
    ) -> AnyElement {
        let value = signal(self.data.with_untracked(|d| {
            d.pointer(path)
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned()
        }));
        let mut f = FieldProps::with_signal(title.to_string(), value);
        f.id = Some(id.into());
        f.multiline = lines > 1;
        f.mono = lines > 4;
        if lines > 4 {
            f.editor_height = Some(if crate::ui::tokens::pointer() {
                280.0
            } else {
                224.0
            });
        }
        f.placeholder = Some(placeholder.into());
        let path = path.to_string();
        f.on_change = Rc::new(move |v| {
            if !self.busy.get_untracked().is_empty() {
                return;
            }
            value.set(v.clone());
            self.write(&path, Value::String(v));
        });
        text_field(f)
    }

    fn toggle(self, id: &str, path: &str, title: &str, caption: Option<&str>) -> AnyElement {
        let path = path.to_owned();
        let set = path.clone();
        let checked = computed(move || {
            self.data
                .with(|v| v.pointer(&path).and_then(Value::as_bool).unwrap_or(false))
        });
        toggle_switch(
            Some(id),
            title.to_owned(),
            caption,
            move || checked.get(),
            false,
            ChoiceRow::Plain,
            move |v| self.write(&set, Value::Bool(v)),
        )
    }

    fn network(self, u: &AppContext) -> AnyElement {
        let t = |zh, en| u.t(zh, en);
        let enabled = computed(move || {
            self.data
                .with(|d| d["options"]["network"]["enabled"] == true)
        });
        let mut col = view().gap(px(spacing::SECTION)).child(card(
            Some(t("网络与路由", "Network & routes")),
            None,
            None,
            false,
            vec![self.toggle(
                "override-network",
                "/options/network/enabled",
                t("覆写网络设置", "Override network settings"),
                Some(t(
                    "关闭后跟随订阅，保留本页填写的内容。",
                    "Turn off to inherit the profile and keep these values.",
                )),
            )],
        ));
        if enabled.get() {
            col=col.child(card(Some(t("VPN 地址与路由","VPN addressing")),Some(t("每行一个 CIDR。留空使用默认地址和全局路由。仅填写部分网段时，其他流量不经过 VPN。","One CIDR per line. Blank uses defaults and all routes. Traffic outside custom routes skips the VPN.")),None,false,vec![
                self.toggle("override-ipv6","/options/network/ipv6","IPv6",None),
                self.input("override-addresses","/options/network/addresses",t("接口地址","Interface addresses"),"172.19.0.1/30",3),
                self.input("override-routes","/options/network/routes",t("包含路由","Included routes"),"0.0.0.0/0",3),
            ])).child(card(Some(t("连接与解析","Connection options")),Some(t("TCP 并发和统一延迟适用于 Mihomo 和 meow-rs。","Concurrent TCP and unified delay apply to Mihomo and meow-rs.")),None,false,vec![
                self.toggle("override-concurrent","/options/network/tcpConcurrent",t("TCP 并发连接","Concurrent TCP"),None),
                separator(),
                self.toggle("override-unified","/options/network/unifiedDelay",t("统一延迟测试","Unified delay"),None),
                self.input("override-hosts","/options/network/hosts",t("静态 Hosts","Static hosts"),"router.lan = 192.168.1.1",3),
            ]));
        }
        col.into_element()
    }

    fn dns(self, u: &AppContext) -> AnyElement {
        let t = |zh, en| u.t(zh, en);
        let custom = computed(move || self.data.with(|d| d["resolver"]["enabled"] == true));
        let mut common = vec![self.toggle(
            "override-resolver",
            "/resolver/enabled",
            t("自定义服务器", "Custom resolvers"),
            Some(t(
                "与网络页同步。关闭并应用后恢复订阅的 DNS。",
                "Shared with Network. Apply with this off to restore profile DNS.",
            )),
        )];
        if custom.get() {
            common.extend([
                self.input(
                    "override-upstreams",
                    "/resolver/upstreams",
                    t("主服务器", "Upstreams"),
                    "1.1.1.1",
                    3,
                ),
                self.input(
                    "override-fallbacks",
                    "/resolver/fallbacks",
                    t("回退服务器", "Fallbacks"),
                    "https://dns.example.org/dns-query",
                    3,
                ),
                self.input(
                    "override-policy",
                    "/resolver/policy",
                    t("域名策略 · 每行一条", "Domain policy · one per line"),
                    "+.example.org=1.1.1.1,8.8.8.8",
                    3,
                ),
            ]);
        }
        let mut col = view()
            .gap(px(spacing::SECTION))
            .child(card(
                Some(t("自定义 DNS", "Custom DNS")),
                None,
                None,
                false,
                common,
            ))
            .child(card(
                None,
                None,
                None,
                false,
                vec![self.toggle(
                    "override-dns",
                    "/options/dns/enabled",
                    t("启用高级 DNS", "Advanced DNS"),
                    Some(t(
                        "高级选项中的空白列表沿用原配置。",
                        "Empty advanced lists inherit existing values.",
                    )),
                )],
            ));
        let active = computed(move || self.data.with(|v| v["options"]["dns"]["enabled"] == true));
        if active.get() {
            let mode = computed(move || {
                self.data.with(|v| {
                    if v["options"]["dns"]["mode"] == "fake-ip" {
                        "fake-ip"
                    } else {
                        "redir-host"
                    }
                })
            });
            let mut options = vec![
                select_menu(
                    Some("override-mode"),
                    t("解析模式", "Resolution mode"),
                    move || mode.get().into(),
                    vec![
                        ChoiceOption::simple("redir-host", "Redir-Host"),
                        ChoiceOption::simple("fake-ip", "Fake IP"),
                    ],
                    false,
                    move |v| self.write("/options/dns/mode", Value::String(v)),
                ),
                self.toggle(
                    "override-dns-ipv6",
                    "/options/dns/ipv6",
                    t("解析 IPv6 地址", "Resolve IPv6 addresses"),
                    None,
                ),
                separator(),
                self.toggle(
                    "override-h3",
                    "/options/dns/preferH3",
                    t("优先 HTTP/3", "Prefer HTTP/3"),
                    Some("Mihomo · meow-rs"),
                ),
                separator(),
                self.toggle(
                    "override-respect",
                    "/options/dns/respectRules",
                    t("DNS 遵循分流规则", "Route DNS by rules"),
                    Some(t(
                        "仅 Mihomo。需设置节点域名解析服务器。",
                        "Mihomo only. Requires a separate proxy resolver.",
                    )),
                ),
            ];
            if mode.get() == "fake-ip" {
                options.push(self.input(
                    "override-fake-range",
                    "/options/dns/fakeIpRange",
                    t("Fake IP 地址池", "Fake IP range"),
                    "198.18.0.1/16",
                    1,
                ));
                options.push(self.input(
                    "override-fake-filter",
                    "/options/dns/fakeIpFilter",
                    t("返回真实 IP 的域名", "Domains using real IPs"),
                    "*.lan\nlocalhost",
                    3,
                ));
            }
            col=col.child(card(Some(t("解析方式","Resolver behavior")),None,None,false,options))
            .child(card(Some(t("专用服务器","DNS servers")),Some(t("每行一个。引导服务器仅填写 IP，其他服务器支持 IP、DoH、DoT 与 DoQ。","One per line. Use IPs for bootstrap. Other lists support IP, DoH, DoT and DoQ.")),None,false,vec![
                self.input("override-bootstrap","/options/dns/bootstrap",t("引导解析","Bootstrap"),"1.1.1.1",3),
                self.input("override-proxy-dns","/options/dns/proxyServers",t("节点域名解析","Proxy hostnames"),"tls://dns.example.org",3),
                self.input("override-direct-dns","/options/dns/directServers",t("直连域名解析 · Mihomo / meow-rs","Direct DNS · Mihomo / meow-rs"),"https://dns.example.org/dns-query",3)
            ])).child(card(Some(t("回退条件","Fallback filters")),Some(t("适用于 Mihomo 和 meow-rs。需先配置回退 DNS。","Mihomo and meow-rs. Configure fallback servers first.")),None,false,vec![
                self.input("override-fallback-domains","/options/dns/fallbackDomains",t("域名","Domains"),"+.example.org",3),
                self.input("override-fallback-cidrs","/options/dns/fallbackCidrs",t("IP 网段","IP ranges"),"192.0.2.0/24",3)
            ]));
        }
        col.into_element()
    }

    fn rules(self, u: &AppContext) -> AnyElement {
        let t = |zh, en| u.t(zh, en);
        let mut actions = Vec::new();
        for (id, label, line) in [
            ("domain", t("域名", "Domain"), "DOMAIN,example.org,DIRECT"),
            (
                "suffix",
                t("后缀", "Suffix"),
                "DOMAIN-SUFFIX,example.org,REJECT",
            ),
            ("cidr", "CIDR", "IP-CIDR,192.0.2.0/24,DIRECT,no-resolve"),
            ("port", t("端口", "Port"), "DST-PORT,443,DIRECT"),
        ] {
            actions.push(action_button(ActionProps {
                id: Some(format!("override-insert-{id}")),
                label: label.into(),
                small: true,
                icon: Some(IconName::Plus),
                on_press: Rc::new(move || {
                    let mut rules = self
                        .data
                        .with_untracked(|d| d["rules"].as_str().unwrap_or_default().to_owned());
                    if !rules.is_empty() && !rules.ends_with('\n') {
                        rules.push('\n');
                    }
                    rules.push_str(line);
                    self.write("/rules", Value::String(rules));
                    self.rebuild();
                }),
                ..Default::default()
            }));
        }
        view().gap(px(spacing::SECTION)).child(card(Some(t("自定义规则","Custom rules")),Some(t("与规则页同步，按行从上到下匹配，优先于订阅规则。行首加 # 可停用，移动整行可调整顺序。","Shared with Rules. Match top to bottom before profile rules. Prefix with # to disable or move a line to reorder.")),None,false,vec![
            action_row(actions),
            self.input("override-rules","/rules",t("规则内容","Rules"),"DOMAIN,example.org,DIRECT\n# DOMAIN-SUFFIX,example.org,REJECT",10),
            hint_text(t("目标可用 DIRECT、REJECT 或当前策略组名称。清空后应用将移除本订阅的全部自定义规则。","Targets include DIRECT, REJECT and current group names. Applying an empty list removes all custom rules from this profile.").to_owned(),false)
        ])).into_element()
    }

    fn script_editor(self, u: &AppContext, path: String) -> AnyElement {
        let code = signal(self.data.with_untracked(|d| {
            d.pointer(&path)
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned()
        }));
        // NSH owns highlighting, the caret, selection and undo. Keep this
        // control mounted while typing, even when the draft becomes dirty.
        editor()
            .test_id("override-script-code")
            .accessibility_label(u.tr("JavaScript 脚本编辑器", "JavaScript editor"))
            .language(Some("javascript".into()))
            .value(move || Some(code.get().into()))
            .soft_wrap(true)
            .tab_size(Some(2))
            .read_only(move || !self.busy.get().is_empty())
            .on_change(move |value: &SharedString| {
                if self.busy.get_untracked().is_empty() {
                    batch(|| {
                        code.set(value.to_string());
                        self.write(&path, Value::String(value.to_string()));
                    });
                }
            })
            .min_w_0()
            .h(px(if crate::ui::tokens::pointer() {
                300.0
            } else {
                240.0
            }))
            .rounded(px(radius_control()))
            .border_curve(BorderCurve::Continuous)
            .border_1()
            .border_color(Palette::BORDER)
            .bg(Palette::PANEL)
            .into_element()
    }

    fn scripts(self, u: &AppContext, live: Rc<Cell<bool>>) -> AnyElement {
        let t = |zh, en| u.t(zh, en);
        let names = self.data.with_untracked(|d| {
            d["options"]["scripts"]
                .as_array()
                .unwrap()
                .iter()
                .map(|s| s["name"].as_str().unwrap_or_default().to_owned())
                .collect::<Vec<_>>()
        });
        let count = names.len();
        let index = self.script.get().min(count.saturating_sub(1));
        let u_import = u.clone();
        let zh = u.chinese.get();
        let actions = action_row(vec![
            action_button(ActionProps {
                id: Some("override-script-add".into()),
                label: u.tr("新建脚本", "New script"),
                icon: Some(IconName::Plus),
                disabled: count >= 8,
                on_press: Rc::new(move || {
                    self.edit_scripts(|list| {
                        let prefix = if zh { "脚本" } else { "Script" };
                        let name = (1..)
                            .map(|n| format!("{prefix} {n}"))
                            .find(|s| list.iter().all(|item| item["name"] != **s))
                            .unwrap();
                        list.push(json!({"name":name,"enabled":false,"source":TEMPLATE}));
                        list.len() - 1
                    })
                }),
                ..Default::default()
            }),
            action_button(ActionProps {
                id: Some("override-script-import".into()),
                label: u.tr("导入文件", "Import file"),
                icon: Some(IconName::FileUp),
                disabled: count >= 8,
                on_press: Rc::new(move || {
                    if !self.busy.get_untracked().is_empty() {
                        return;
                    }
                    let import = u_import.clone();
                    let alive = live.clone();
                    self.busy.set("import");
                    u_import.client.spawn_task(async move {
                        let f: Option<Option<ImportedFile>> = import
                            .client
                            .run_typed("platform.importFile", json!({}), None)
                            .await;
                        if !alive.get() {
                            return;
                        }
                        self.busy.set("");
                        if let Some(Some(file)) = f {
                            if file.content.len() > 64 * 1024 || file.content.trim().is_empty() {
                                self.error.set(import.tr(
                                    "请使用不超过 64 KiB 的 JavaScript 文件。",
                                    "Choose a nonempty JavaScript file up to 64 KiB.",
                                ));
                                return;
                            }
                            self.edit_scripts(|list| {
                                list.push(
                                    json!({"name":file.name,"source":file.content,"enabled":false}),
                                );
                                list.len() - 1
                            });
                        }
                    });
                }),
                ..Default::default()
            }),
        ]);
        let mut col=view().gap(px(spacing::SECTION)).child(card(Some(t("配置脚本","Configuration scripts")),Some(t("最多 8 个，每个 64 KiB。按列表顺序执行，只启用你已审阅的脚本。","Up to 8 scripts, 64 KiB each, in list order. Only enable scripts you have reviewed.")),None,false,vec![actions]));
        if count == 0 {
            return col.child(hint_text(u.tr("新建脚本可从示例开始。导入的脚本默认停用。","Start with an example or import a script. Imported scripts are off by default."),false)).into_element();
        }
        let opts = names
            .into_iter()
            .enumerate()
            .map(|(i, n)| ChoiceOption::simple(i.to_string(), format!("{}. {n}", i + 1)))
            .collect();
        let mut commands = Vec::new();
        for (key, icon, label, disabled, other) in [
            (
                "up",
                IconName::ArrowUp,
                t("上移", "Up"),
                index == 0,
                index.saturating_sub(1),
            ),
            (
                "down",
                IconName::ArrowDown,
                t("下移", "Down"),
                index + 1 >= count,
                index + 1,
            ),
        ] {
            commands.push(action_button(ActionProps {
                id: Some(format!("override-script-{key}")),
                small: true,
                label: label.into(),
                icon: Some(icon),
                disabled,
                on_press: Rc::new(move || {
                    self.edit_scripts(|list| {
                        list.swap(index, other);
                        other
                    })
                }),
                ..Default::default()
            }));
        }
        let del = u.clone();
        commands.push(action_button(ActionProps {
            id: Some("override-script-delete".into()),
            label: u.tr("删除", "Delete"),
            icon: Some(IconName::Trash2),
            small: true,
            on_press: Rc::new(move || {
                confirm_action(
                    del.clone(),
                    del.tr("从草稿中移除此脚本？", "Remove this script from the draft?"),
                    ConfirmationOptions {
                        action_label: del.tr("删除", "Delete"),
                        cancel_label: None,
                        description: None,
                        destructive: true,
                    },
                    move || {
                        self.edit_scripts(|list| {
                            list.remove(index);
                            index
                        })
                    },
                )
            }),
            ..Default::default()
        }));
        let base = format!("/options/scripts/{index}");
        col=col.child(card(None,None,None,false,vec![
            select_menu(Some("override-script-picker"),t("执行顺序","Execution order"),move ||index.to_string(),opts,false,move |s|self.script.set(s.parse().unwrap_or_default())),
            action_row(commands),
            self.toggle("override-script-enabled",&format!("{base}/enabled"),t("启用此脚本","Enable script"),None),
            self.input("override-script-name",&format!("{base}/name"),t("名称","Name"),"Script 1",1),
            hint_text(u.tr("JavaScript · QuickJS 本地执行", "JavaScript · Runs locally in QuickJS"),false),
            self.script_editor(u,format!("{base}/source")),
            hint_text(u.tr("main(config, profileName) 需返回配置对象。可修改 rules、hosts、DNS 和连接选项，无文件、网络或系统命令接口。","Return the configuration from main(config, profileName). Edit rules, hosts, DNS and connection options. No filesystem, network or shell APIs."),false)
        ]));
        col.into_element()
    }

    fn summary(self, u: &AppContext, v: Value) -> AnyElement {
        let list = |key: &str| {
            v[key]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
                .collect::<Vec<_>>()
                .join("\n")
        };
        let mut rows = vec![
            detail_row(
                None,
                u.tr("订阅", "Profile"),
                v["profileName"].as_str().unwrap_or_default().to_owned(),
                None,
                false,
                false,
            ),
            detail_row(
                None,
                u.tr("VPN 地址", "VPN addresses"),
                list("addresses"),
                None,
                true,
                false,
            ),
            detail_row(
                None,
                u.tr("路由", "Routes"),
                list("routes"),
                None,
                true,
                false,
            ),
            detail_row(
                None,
                u.tr("DNS 模式", "DNS mode"),
                v["dnsMode"].as_str().unwrap_or_default().to_owned(),
                None,
                false,
                false,
            ),
            detail_row(
                None,
                u.tr("主 DNS / 回退", "DNS / fallback"),
                format!("{} / {}", v["dnsCount"], v["dnsFallbackCount"]),
                None,
                false,
                false,
            ),
            detail_row(
                None,
                u.tr("静态映射", "Static hosts"),
                v["hostCount"].to_string(),
                None,
                false,
                false,
            ),
            detail_row(
                None,
                u.tr("已执行脚本", "Scripts executed"),
                v["scriptCount"].to_string(),
                None,
                false,
                false,
            ),
            detail_row(
                None,
                u.tr("规则总数", "Total rules"),
                v["ruleCount"].to_string(),
                None,
                false,
                false,
            ),
        ];
        for service in v["mesh"].as_array().into_iter().flatten() {
            rows.push(detail_row(
                None,
                format!(
                    "{} · {}",
                    u.t("组网", "Mesh"),
                    service["name"].as_str().unwrap_or_default()
                ),
                format!(
                    "{}\n{}\n{}",
                    mesh::list(&service["cidrs"]),
                    mesh::list(&service["domains"]),
                    mesh::access(u, service)
                ),
                None,
                true,
                true,
            ));
        }
        for (name, key) in [
            (u.tr("TCP 并发", "Concurrent TCP"), "tcpConcurrent"),
            (u.tr("统一延迟", "Unified delay"), "unifiedDelay"),
        ] {
            if let Some(on) = v[key].as_bool() {
                rows.push(detail_row(
                    None,
                    name,
                    if on {
                        u.tr("开启", "On")
                    } else {
                        u.tr("关闭", "Off")
                    },
                    None,
                    false,
                    false,
                ));
            }
        }
        if v["mesh"].as_array().is_some_and(|a| !a.is_empty()) {
            rows.push(hint_text(u.tr("组网流量通过系统 VPN 进入 EasyTier。拒绝规则用于阻止混合代理端口回退。","The VPN delivers mesh traffic to EasyTier. Reject rules prevent fallback on the mixed port."),false));
        }
        let rules = list("firstRules");
        if !rules.is_empty() {
            rows.push(detail_row(
                None,
                u.tr("合并后的前五条规则", "First five rules"),
                rules,
                None,
                true,
                true,
            ));
        }
        view()
            .test_id("override-preview-result")
            .child(card(
                Some(u.t("应用预览", "Preview")),
                Some(u.t(
                    "尚未保存。脚本在加载前运行，规则和高级 DNS 由所选内核解析。",
                    "Unsaved. Scripts run before the chosen engine parses rules and advanced DNS.",
                )),
                None,
                false,
                rows,
            ))
            .into_element()
    }
}

fn config_ready(ui: &AppContext) -> bool {
    let domains = ui.client.domains();
    !domains.observing() || domains.ready_for_command(&[DomainName::Config])
}

pub fn overrides_page(mesh_only: bool) -> AnyElement {
    let u = use_app();
    let layout = use_layout();
    let live = use_lifetime();
    let edit = Edit {
        profile: signal(String::new()),
        name: signal(String::new()),
        revision: signal(0),
        data: signal(Value::Null),
        section: signal(if mesh_only {
            "mesh".into()
        } else {
            "network".into()
        }),
        script: signal(0),
        service: signal(0),
        discovered: signal(Value::Null),
        scanning: signal(false),
        update: signal(0),
        dirty: signal(false),
        busy: signal(""),
        error: signal(String::new()),
        preview: signal(None),
    };
    use_draft_guard(
        move || edit.dirty.get(),
        move || edit.dirty.set(false),
        move || !edit.busy.get().is_empty(),
    );
    let is_empty = computed(move || edit.data.with(Value::is_null));
    let active = computed({
        let c = u.client.clone();
        move || c.with_config(|c| c.and_then(|c| c.active_profile.clone()))
    });
    let ready = computed({
        let ui = u.clone();
        move || config_ready(&ui)
    });
    let init = u.clone();
    let lifetime = live.clone();
    effect(move || {
        if is_empty.get()
            && ready.get()
            && active.get().is_some()
            && edit.busy.get().is_empty()
            && edit.error.with(String::is_empty)
        {
            untracked(|| edit.submit(init.clone(), lifetime.clone(), READ));
        }
    });
    let discovery = u.clone();
    let alive = live.clone();
    effect(move || {
        if edit.section.with(|s| s == "mesh")
            && !is_empty.get()
            && edit.discovered.with(Value::is_null)
        {
            untracked(|| edit.discover(discovery.clone(), alive.clone()));
        }
    });
    let header = u.clone();
    let tabs = dynamic(move || {
        let u = header.clone();
        if is_empty.get() || edit.preview.with(Option::is_some) {
            return view().into_element();
        }
        let name = edit.name.get();
        let scope = if name.is_empty() {
            u.tr("仅对当前订阅生效", "Only applies to the current profile")
        } else {
            format!(
                "{} · {name}",
                u.t("仅对该订阅生效", "Only for this profile")
            )
        };
        view()
            .px(move || px(layout.get().inset))
            .pt(px(spacing::SM))
            .gap(px(spacing::SM))
            .child(
                text(scope)
                    .test_id("override-scope")
                    .text_size(px(font_note()))
                    .text_color(Palette::MUTED)
                    .number_of_lines(1),
            )
            .child(if mesh_only {
                view().into_element()
            } else {
                segmented_tabs(
                    vec![
                        TabOption::simple("network", u.tr("路由", "Routes")),
                        TabOption::simple("dns", "DNS"),
                        TabOption::simple("rules", u.tr("规则", "Rules")),
                        TabOption::simple("scripts", u.tr("脚本", "Scripts")),
                        TabOption::simple("mesh", u.tr("组网", "Mesh")),
                    ],
                    move || edit.section.get(),
                    move |s| edit.section.set(s),
                    Some("override-tab"),
                    false,
                    SegmentWidth::Full,
                    false,
                )
            })
            .into_element()
    });
    let body_ui = u.clone();
    let content_live = live.clone();
    let content = dynamic(move || {
        let ui = body_ui.clone();
        let _ = edit.update.get();
        if is_empty.get() {
            if !ready.get() {
                if !ui.client.domain_error(&[DomainName::Config]).is_empty() {
                    let retry = ui.client.clone();
                    return empty_state(
                        IconName::RotateCcw,
                        ui.tr("读取配置失败", "Could not load profile"),
                        None,
                        Some(action_button(ActionProps {
                            id: Some("override-retry-config".into()),
                            label: ui.tr("重试", "Retry"),
                            on_press: Rc::new(move || retry.retry_domains(&[DomainName::Config])),
                            ..Default::default()
                        })),
                    );
                }
                return loading_view(ui.tr("读取配置…", "Loading profile…"));
            }
            if active.get().is_none() {
                let go = ui.clone();
                return empty_state(
                    IconName::Rss,
                    ui.tr("还没有启用订阅", "No active profile"),
                    Some(ui.t(
                        "启用一个订阅后即可单独设置覆写。",
                        "Activate a profile to customize it.",
                    )),
                    Some(action_button(ActionProps {
                        id: Some("overrides-choose-profile".into()),
                        label: ui.tr("选择订阅", "Choose profile"),
                        icon: Some(IconName::Rss),
                        kind: ActionKind::Primary,
                        on_press: Rc::new(move || go.navigate(Page::Profiles, None)),
                        ..Default::default()
                    })),
                );
            }
            if edit.busy.get() == READ {
                return loading_view(ui.tr("读取配置…", "Loading profile…"));
            }
            return view().into_element();
        }
        let child = if let Some(v) = edit.preview.get() {
            edit.summary(&ui, v)
        } else {
            match edit.section.get().as_str() {
                "dns" => edit.dns(&ui),
                "rules" => edit.rules(&ui),
                "mesh" => edit.mesh(&ui, content_live.clone(), layout.get().content >= 760.),
                "scripts" => edit.scripts(&ui, content_live.clone()),
                _ => edit.network(&ui),
            }
        };
        scroll()
            .test_id("overrides-scroll")
            .min_h_0()
            .flex_1()
            .child(
                view()
                    .min_w_0()
                    .p(move || px(layout.get().inset))
                    .child(child),
            )
            .into_element()
    });
    let footer = dynamic(move || {
        let ui = u.clone();
        let viewing = edit.preview.with(Option::is_some);
        let busy = edit.busy.get();
        let dirty = edit.dirty.get();

        let mut actions = vec![];
        if !is_empty.get() || (ready.get() && active.get().is_some()) {
            let read = ui.clone();
            let alive = live.clone();
            actions.push(action_button(ActionProps {
                id: Some("override-reload".into()),
                label: if viewing {
                    ui.tr("编辑", "Edit")
                } else {
                    ui.tr("重载", "Reload")
                },
                icon: Some(if viewing {
                    IconName::FilePenLine
                } else {
                    IconName::RotateCcw
                }),
                disabled: !busy.is_empty() || (!viewing && !ready.get()),
                loading: busy == READ,
                on_press: Rc::new(move || {
                    if viewing {
                        edit.preview.set(None);
                        return;
                    }
                    let read = read.clone();
                    let alive = alive.clone();
                    if dirty {
                        confirm_action(
                            read.clone(),
                            read.tr("放弃草稿并重新载入？", "Discard edits and reload?"),
                            ConfirmationOptions {
                                action_label: read.tr("重载", "Reload"),
                                cancel_label: None,
                                description: None,
                                destructive: true,
                            },
                            move || edit.submit(read, alive, READ),
                        );
                    } else {
                        edit.submit(read, alive, READ);
                    }
                }),
                ..Default::default()
            }));
        }
        if !is_empty.get() {
            let command = if viewing { APPLY } else { PREVIEW };
            let send = ui.clone();
            let alive = live.clone();
            actions.push(action_button(ActionProps {
                id: Some(
                    if viewing {
                        "override-apply"
                    } else {
                        "override-preview"
                    }
                    .into(),
                ),
                label: if viewing {
                    ui.tr("保存并应用", "Apply")
                } else {
                    ui.tr("预览", "Preview")
                },
                icon: Some(if viewing {
                    IconName::Save
                } else {
                    IconName::Eye
                }),
                kind: ActionKind::Primary,
                loading: busy == command,
                disabled: !busy.is_empty() || !ready.get() || (viewing && !dirty),
                on_press: Rc::new(move || edit.submit(send.clone(), alive.clone(), command)),
                ..Default::default()
            }));
        }
        let mut bar = view()
            .test_id("override-footer")
            .px(move || px(layout.get().inset))
            .py(px(spacing::SM))
            .gap(px(spacing::SM));
        let err = edit.error.get();
        if !err.is_empty() {
            let err = local_error(&ui, &err);
            bar = bar.child(view().test_id("override-error").child(hint_text(err, true)));
        }
        if !actions.is_empty() {
            bar = bar.child(
                view()
                    .flex_row()
                    .items_center()
                    .gap(px(spacing::SM))
                    .child(view().flex_1().min_w_0().child(hint_text(
                        if dirty {
                            ui.tr("未保存", "Unsaved")
                        } else {
                            String::new()
                        },
                        false,
                    )))
                    .child(action_row(actions)),
            );
        }
        bar.into_element()
    });
    view()
        .test_id("overrides-page")
        .flex_1()
        .min_h_0()
        .mb(keyboard_inset)
        .child(tabs)
        .child(content)
        .child(separator())
        .child(footer)
        .into_element()
}

fn local_error(u: &AppContext, message: &str) -> String {
    if u.chinese.get() {
        for (reason, help) in [
            (
                "Required state is loading",
                "正在更新订阅配置，请稍后重试。",
            ),
            (
                "Invalid EasyTier",
                "请粘贴 EasyTier 导出的规则，并确认 SOCKS5 监听地址为 127.0.0.1。",
            ),
            ("Mesh requires rule", "请切换到规则模式后再启用组网。"),
            ("Mesh allows", "每份订阅最多添加 8 个组网服务。"),
            ("Mesh requires 1", "每个网络需包含 1 到 128 个网段。"),
            ("Invalid mesh", "网段或域名格式有误，请检查网络配置。"),
            (
                "Invalid or duplicate EasyTier",
                "网络无效或已添加，请重新授权或移除重复项。",
            ),
            (
                "Two networks claim",
                "多个网络使用同一网段，请停用其中一个。",
            ),
            ("Select only one network", "只能为一个网络开启局域网发现。"),
            (
                "VPN routes including mesh",
                "加上组网网段后，VPN 路由不能超过 256 条。",
            ),
            ("Mesh conflicts", "组网网段与 VPN 地址重叠。"),
            ("Mesh subnet is", "VPN 路由未包含组网网段，请检查「路由」。"),
            (
                "Remove EasyTier",
                "请从「通过 VPN 的应用」中移除 EasyTier。",
            ),
            ("script timed out", "脚本执行超时，请检查循环。"),
            (
                "expected valid JavaScript",
                "请检查脚本语法，并定义 main(config, profileName)。",
            ),
            ("main() threw", "脚本运行失败，请检查 main 函数。"),
            ("Script ", "脚本返回值无效，请检查修改的字段并返回 config。"),
            ("Scripts require", "脚本名称须唯一，每个脚本最多 64 KiB。"),
            ("A VPN IPv4", "请至少填写一个 IPv4 接口地址。"),
            ("Enable IPv6", "使用 IPv6 地址或路由前，请开启 IPv6。"),
            ("Route ", "请将路由填写为网络地址，例如 10.0.0.0/8。"),
            ("Invalid route CIDR", "路由格式有误，请按 CIDR 格式填写。"),
            (
                "Invalid address CIDR",
                "VPN 地址格式有误，请按 CIDR 格式填写。",
            ),
            (
                "Invalid Fake IP",
                "请填写有效的 Fake IP 地址池，例如 198.18.0.1/16。",
            ),
            ("Hosts line", "每行填写域名 = IP，域名不可重复。"),
            (
                "Set proxy DNS",
                "启用 DNS 分流前，请设置节点域名解析服务器。",
            ),
            ("Configure fallback", "请先设置回退 DNS 服务器。"),
            ("bootstrap DNS", "引导解析服务器只支持 IP 地址。"),
            (
                "Invalid DNS server",
                "DNS 服务器地址无效，请检查填写的 IP 或加密 DNS 地址。",
            ),
            ("at least one upstream", "请至少填写一个主 DNS 服务器。"),
            (
                "Invalid or duplicate DNS policy",
                "请填写匹配项=服务器，且匹配项不能重复。",
            ),
            (
                "Invalid custom rule at line ",
                "请检查自定义规则的类型、匹配内容和目标。",
            ),
        ] {
            if message.contains(reason) {
                if let Some(i) = message
                    .rsplit_once("line ")
                    .and_then(|(_, s)| s.parse::<usize>().ok())
                {
                    return format!("第 {i} 行 · {help}");
                }
                return help.to_owned();
            }
        }
    }
    message.chars().take(200).collect()
}

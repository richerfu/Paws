use super::*;

pub(super) fn list(value: &Value) -> String {
    value
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .collect::<Vec<_>>()
        .join("\n")
}
pub(super) fn access(u: &AppContext, service: &Value) -> String {
    let mut tags = vec![u.t("双向连接", "Two-way access")];
    if service["inbound"] != true {
        tags[0] = u.t("仅主动访问", "Outbound only")
    }
    if service["broadcast"] == true {
        tags.push(u.t("局域网发现", "LAN discovery"))
    }
    let mut summary = tags.join(" · ");
    if let Some(exit) = service["exitRoutes"]
        .as_str()
        .filter(|s| !s.trim().is_empty())
    {
        summary.push_str(&format!(
            "\n{}\n{}",
            u.t("出口范围", "Exit destinations"),
            exit
        ));
    }
    summary
}

impl Edit {
    pub(super) fn discover(self, ui: AppContext, live: Rc<Cell<bool>>) {
        if self.scanning.get_untracked() {
            return;
        }
        self.scanning.set(true);
        let client = ui.client.clone();
        client.spawn_task(async move {
            let result = ui.client.send("settings.meshNetworks", json!({})).await;
            if !live.get() {
                return;
            }
            batch(|| {
                self.scanning.set(false);
                match result {
                    Ok(v) if v.is_array() => self.discovered.set(v),
                    _ => {
                        self.discovered.set(json!([]));
                        ui.client.push_notice(ui.tr(
                            "无法读取组网状态，请重试",
                            "Could not read network status. Try again.",
                        ));
                    }
                }
            });
        });
    }
    fn change_services(self, edit: impl FnOnce(&mut Vec<Value>) -> usize) {
        if !self.busy.get_untracked().is_empty() {
            return;
        }
        batch(|| {
            self.data.update(|d| {
                if let Some(list) = d["options"]["mesh"].as_array_mut() {
                    self.service
                        .set(edit(list).min(list.len().saturating_sub(1)));
                }
            });
            self.changed();
            self.rebuild();
        });
    }
    pub(super) fn mesh(self, u: &AppContext, live: Rc<Cell<bool>>, wide: bool) -> AnyElement {
        let t = |a, b| u.t(a, b);
        let saved = self
            .data
            .with_untracked(|d| d["options"]["mesh"].as_array().cloned().unwrap_or_default());
        let scanned = self.discovered.get();
        let rows = scanned.as_array().map(Vec::as_slice).unwrap_or_default();
        let loading = self.scanning.get();
        let refresh = u.clone();
        let refresh_live = live.clone();
        let mut networks = vec![action_row(vec![
            action_button(ActionProps {
                id: Some("mesh-open".into()),
                label: u.tr("打开 EasyTier", "Open EasyTier"),
                on_press: Rc::new(|| drop(open_url("paws://open-easytier"))),
                ..Default::default()
            }),
            action_button(ActionProps {
                id: Some("mesh-refresh".into()),
                icon: Some(IconName::RotateCcw),
                label: u.tr("刷新", "Refresh"),
                loading,
                disabled: loading,
                on_press: Rc::new(move || self.discover(refresh.clone(), refresh_live.clone())),
                ..Default::default()
            }),
        ])];
        if rows.is_empty() && !loading {
            networks.push(hint_text(u.tr("在 EasyTier 中启用 VPN 共存，连接网络后打开「连接详情」，点击「授权给 Paws」。返回后刷新列表。","Connect in EasyTier with VPN coexistence enabled. Open connection details, pair with Paws and refresh this list."),false));
        }
        for (index, row) in rows
            .iter()
            .enumerate()
            .filter(|(_, row)| row["online"] != true)
        {
            let Some(id) = row["id"]
                .as_str()
                .filter(|id| id.len() == 32 && id.is_ascii())
            else {
                continue;
            };
            let name = saved
                .iter()
                .find(|s| s["networkId"] == id)
                .and_then(|s| s["name"].as_str())
                .unwrap_or(&id[..8]);
            let ui = u.clone();
            let alive = live.clone();
            let id = id.to_owned();
            networks.push(action_button(ActionProps {
                id: Some(format!("mesh-forget-{index}")),
                label: format!("{} · {name}", u.t("忘记离线授权", "Forget offline pairing")),
                disabled: loading,
                on_press: Rc::new(move || {
                    let ui = ui.clone();
                    let alive = alive.clone();
                    let id = id.clone();
                    let title = ui.tr("忘记此网络的本机授权？", "Forget this pairing?");
                    let options = ConfirmationOptions {
                        destructive: true,
                        cancel_label: None,
                        action_label: ui.tr("忘记", "Forget"),
                        description: Some(ui.tr(
                            "所有订阅都需要在 EasyTier 重新授权才能使用此网络。已保存的分流设置会保留。",
                            "All profiles will need a new grant from EasyTier. Saved routing policies will remain in place.",
                        )),
                    };
                    confirm_action(ui.clone(), title, options, move || {
                        ui.client.clone().spawn_task(async move {
                            let result = ui.client.send(
                                "settings.forgetMeshNetwork",
                                json!({"networkId": id}),
                            ).await;
                            if !alive.get() {
                                return;
                            }
                            if result.is_err() {
                                ui.client.push_notice(ui.tr(
                                    "未能清除授权，请重试",
                                    "Could not forget pairing. Try again.",
                                ));
                            }
                            self.discover(ui, alive);
                        });
                    });
                }),
                ..Default::default()
            }));
        }
        let mut found = 0;
        for row in rows {
            if saved.iter().any(|s| s["networkId"] == row["id"]) {
                continue;
            }
            if row["online"] != true {
                continue;
            }
            let item = row["service"].clone();
            let ready = item["cidrs"].as_array().is_some_and(|a| !a.is_empty());
            let addr = list(&item["cidrs"]);
            networks.push(detail_row(
                None,
                item["name"].as_str().unwrap_or("EasyTier").to_string(),
                if ready {
                    addr
                } else {
                    u.tr("等待虚拟地址", "Waiting for an address")
                },
                None,
                true,
                true,
            ));
            networks.push(action_button(ActionProps {
                id: Some(format!("mesh-add-{found}")),
                label: u.tr("用于此订阅", "Add to profile"),
                kind: ActionKind::Primary,
                disabled: !ready || saved.len() >= 8,
                on_press: Rc::new(move || {
                    self.change_services(|items| {
                        if let Some(idx) = items
                            .iter()
                            .position(|s| s["networkId"] == item["networkId"])
                        {
                            return idx;
                        }
                        items.push(item.clone());
                        items.len() - 1
                    })
                }),
                ..Default::default()
            }));
            found += 1;
        }
        if !loading && found == 0 && saved.is_empty() && !rows.is_empty() {
            networks.push(hint_text(
                u.tr(
                    "已授权的网络没有响应，请检查连接或重新授权。",
                    "Paired networks are offline. Check the connection or pair again.",
                ),
                false,
            ));
        }
        let i = self.service.get().min(saved.len().saturating_sub(1));
        if saved.len() > 1 {
            let choices = saved
                .iter()
                .enumerate()
                .map(|(index, s)| {
                    ChoiceOption::simple(
                        index.to_string(),
                        format!("{}. {}", index + 1, s["name"].as_str().unwrap_or("")),
                    )
                })
                .collect();
            networks.push(select_menu(
                Some("mesh-service"),
                t("已选网络", "Linked networks"),
                move || i.to_string(),
                choices,
                false,
                move |v| self.service.set(v.parse().unwrap_or_default()),
            ));
        }
        let left = card(
            Some(t("EasyTier 网络", "EasyTier networks")),
            Some(t(
                "使用规则模式。网络断开时，组网请求不会转到普通代理。",
                "Requires rule mode. Mesh destinations have no proxy fallback.",
            )),
            None,
            false,
            networks,
        );
        let Some(service) = saved.get(i) else {
            return left;
        };
        let state = rows
            .iter()
            .find(|s| s["id"] == service["networkId"])
            .unwrap_or(&Value::Null);
        let online = state["online"] == true;
        let base = format!("/options/mesh/{i}");
        let mut fields = vec![
            self.toggle(
                "mesh-enabled",
                &format!("{base}/enabled"),
                t("启用此网络", "Enable network"),
                None,
            ),
            detail_row(
                None,
                u.tr("连接状态", "Connection"),
                if online {
                    u.tr("已连接", "Connected")
                } else {
                    u.tr("离线或授权失效", "Offline or unpaired")
                },
                None,
                false,
                false,
            ),
        ];
        if online {
            let addr = ["v4", "v6"]
                .iter()
                .filter_map(|k| state[*k].as_str())
                .collect::<Vec<_>>()
                .join("\n");
            fields.push(detail_row(
                None,
                u.tr("虚拟地址", "Virtual addresses"),
                addr,
                None,
                true,
                true,
            ));
            let fresh = state["service"].clone();
            if state["portal"] == true || state["forwards"].as_u64().unwrap_or(0) > 0 {
                let mut features = vec![];
                if state["portal"] == true {
                    features.push("WireGuard".to_string());
                }
                if let Some(count) = state["forwards"].as_u64().filter(|n| *n > 0) {
                    features.push(format!("{} × {count}", t("端口转发", "Port forwards")));
                }
                fields.push(detail_row(
                    None,
                    u.tr("由 EasyTier 管理", "Managed by EasyTier"),
                    features.join(" · "),
                    None,
                    true,
                    true,
                ));
            }
            if fresh["cidrs"].as_array().is_none_or(Vec::is_empty) {
                fields.push(hint_text(
                    u.tr(
                        "正在等待可用网段，请稍后刷新。",
                        "Waiting for a usable network. Refresh shortly.",
                    ),
                    false,
                ));
            } else if fresh["cidrs"] != service["cidrs"]
                || fresh["domains"] != service["domains"]
                || fresh["name"] != service["name"]
            {
                fields.push(hint_text(u.tr("网段或域名有变化。同步并应用后，系统 VPN 路由及离线保护范围将一起更新。","Routes or zones changed. Sync and apply to update system routes and offline protection."),false));
                fields.push(action_button(ActionProps {
                    id: Some("mesh-sync".into()),
                    label: u.tr("同步网络配置", "Sync network"),
                    on_press: Rc::new(move || {
                        self.change_services(|items| {
                            for k in ["name", "cidrs", "domains"] {
                                items[i][k] = fresh[k].clone();
                            }
                            i
                        })
                    }),
                    ..Default::default()
                }));
            }
        }
        fields.push(detail_row(
            None,
            u.tr("组网网段", "Subnets"),
            list(&service["cidrs"]),
            None,
            true,
            true,
        ));
        fields.push(detail_row(
            None,
            u.tr("域名区域", "DNS zones"),
            list(&service["domains"]),
            None,
            true,
            true,
        ));
        fields.push(self.toggle("mesh-inbound",&format!("{base}/inbound"),t("允许节点访问本机","Allow incoming connections"),Some(t("允许组网节点主动访问本机监听的服务。仅对可信网络开启。","Allow peers to initiate connections to local services. Use only on trusted networks."))));
        if state["broadcast"] == true || service["broadcast"] == true {
            fields.push(self.toggle(
                "mesh-broadcast",
                &format!("{base}/broadcast"),
                t("局域网发现", "LAN discovery"),
                Some(t(
                    "转发广播、mDNS 和 SSDP。仅可选择一个网络。",
                    "Relay broadcast, mDNS and SSDP on one network.",
                )),
            ));
        }
        if state["exit"] == true
            || service["exitRoutes"]
                .as_str()
                .is_some_and(|s| !s.is_empty())
        {
            fields.push(self.input(
                "mesh-exits",
                &format!("{base}/exitRoutes"),
                t("出口节点目标网段", "Exit destinations"),
                t(
                    "每行一个 CIDR，留空不分流",
                    "One CIDR per line. Leave blank to disable.",
                ),
                3,
            ));
            fields.push(hint_text(u.tr("指定网段将优先使用 EasyTier 出口，覆盖订阅规则。0.0.0.0/0 包含全部 IPv4 目的地址。","Exit destinations take priority over profile rules. 0.0.0.0/0 includes all IPv4 destinations."),false));
        }
        let del = u.clone();
        fields.push(action_button(ActionProps {
            id: Some("mesh-remove".into()),
            label: u.tr("从订阅移除", "Remove from profile"),
            icon: Some(IconName::Trash2),
            on_press: Rc::new(move || {
                confirm_action(
                    del.clone(),
                    del.tr(
                        "从本订阅移除组网？",
                        "Remove this network from the profile?",
                    ),
                    ConfirmationOptions {
                        action_label: del.tr("移除", "Remove"),
                        cancel_label: None,
                        description: None,
                        destructive: true,
                    },
                    move || {
                        self.change_services(|items| {
                            items.remove(i);
                            i
                        })
                    },
                );
            }),
            ..Default::default()
        }));
        let right = card(
            Some(service["name"].as_str().unwrap_or("EasyTier")),
            None,
            None,
            false,
            fields,
        );
        let mut details = view().gap(px(spacing::SECTION)).child(right);
        if online {
            let mut peers = vec![];
            for peer in state["peers"].as_array().into_iter().flatten() {
                let kind = if peer["hops"] == 1 {
                    t("直连", "Direct")
                } else {
                    t("中继", "Relay")
                };
                let desc = format!(
                    "{} · {} ms\n{}\n↑ {} KB  ↓ {} KB",
                    kind,
                    peer["latency"].as_u64().unwrap_or_default(),
                    ["v4", "v6"]
                        .iter()
                        .filter_map(|k| peer[*k].as_str())
                        .collect::<Vec<_>>()
                        .join("\n"),
                    peer["tx"].as_u64().unwrap_or_default() / 1024,
                    peer["rx"].as_u64().unwrap_or_default() / 1024
                );
                peers.push(detail_row(
                    None,
                    peer["name"].as_str().unwrap_or("—").to_string(),
                    desc,
                    None,
                    true,
                    true,
                ));
            }
            if peers.is_empty() {
                peers.push(hint_text(
                    u.tr("暂无其他在线节点", "No other peers online"),
                    false,
                ));
            }
            details = details.child(card(
                Some(t("在线节点", "Online peers")),
                Some(t(
                    "延迟和累计流量来自 EasyTier，刷新可更新。",
                    "Refresh for the latest EasyTier latency and traffic totals.",
                )),
                None,
                false,
                peers,
            ));
        }
        if wide {
            view()
                .flex_row()
                .gap(px(spacing::SECTION))
                .child(view().min_w_0().flex_1().child(left))
                .child(details.min_w_0().flex_1())
                .into_element()
        } else {
            view()
                .gap(px(spacing::SECTION))
                .child(left)
                .child(details)
                .into_element()
        }
    }
}

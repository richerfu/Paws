use super::*;

impl Edit {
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

    fn mesh_task(self, ui: AppContext, live: Rc<Cell<bool>>, test: Option<usize>) {
        if !self.busy.get_untracked().is_empty() {
            return;
        }
        self.error.set(String::new());
        let (command, request) = if let Some(i) = test {
            (
                "settings.testMesh",
                self.data
                    .with_untracked(|d| d["options"]["mesh"][i].clone()),
            )
        } else {
            (
                "settings.importMesh",
                json!({"text":self.snippet.get_untracked()}),
            )
        };
        self.busy.set(command);
        let client = ui.client.clone();
        client.spawn_task(async move {
            let result = ui.client.send(command, request).await;
            if !live.get() {
                return;
            }
            batch(|| {
                self.busy.set("");
                match result {
                    Ok(v) if test.is_some() => {
                        if v["available"] == true && v["packets"] == false {
                            self.error.set(ui.tr("TCP 已连接。UDP 服务未响应，请检查 EasyTier 版本及本机端口。", "TCP is ready. Check the EasyTier version and port for UDP support."));
                        } else if v["packets"] == true && v["available"] == true {
                            ui.client.push_notice(ui.tr("本机 TCP 和 UDP 服务正常，尚未检测远端设备", "Local TCP and UDP are ready. Remote peers were not tested."));
                        } else if v["available"] == true {
                            ui.client.push_notice(ui.tr(
                                "本机 SOCKS5 握手成功，尚未检测远端设备",
                                "SOCKS5 responded locally. Remote devices were not tested.",
                            ));
                        } else {
                            self.error.set(ui.tr(
                                "本机 SOCKS5 未响应，请检查 EasyTier 连接和端口。",
                                "Check the EasyTier connection and local SOCKS5 port.",
                            ));
                        }
                    }
                    Ok(v) if v["port"].is_string() && v["cidrs"].is_string() => {
                        self.change_services(move |list| {
                            list.push(v);
                            list.len() - 1
                        });
                        self.snippet.set(String::new());
                        self.importing.set(false);
                        ui.client.push_notice(ui.tr(
                            "已加入草稿，请核对网段后预览",
                            "Added to draft. Review the subnets before applying.",
                        ));
                    }
                    Ok(_) => self
                        .error
                        .set(ui.tr("无法识别组网服务", "Invalid mesh service")),
                    Err(err) => self.error.set(err),
                }
            });
        });
    }

    pub(super) fn mesh(self, u: &AppContext, live: Rc<Cell<bool>>, wide: bool) -> AnyElement {
        let t = |a, b| u.t(a, b);
        let names = self.data.with_untracked(|d| {
            d["options"]["mesh"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|v| v["name"].as_str().unwrap_or_default().to_owned())
                .collect::<Vec<_>>()
        });
        let count = names.len();
        let i = self.service.get().min(count.saturating_sub(1));
        if self.importing.get() {
            let mut f = FieldProps::with_signal(u.tr("分流配置", "Routing snippet"), self.snippet);
            f.id = Some("mesh-snippet".into());
            f.multiline = true;
            f.mono = true;
            f.editor_height = Some(164.);
            f.placeholder = Some(u.tr(
                "在此粘贴 Clash YAML 或 sing-box JSON",
                "Paste Clash YAML or sing-box JSON",
            ));
            f.on_change = Rc::new(move |v| self.snippet.set(v));
            let import = u.clone();
            return card(
                Some(t("从 EasyTier 导入", "Import from EasyTier")),
                Some(t(
                    "在 EasyTier 开启 VPN 共存模式，连接后复制 Clash 或 sing-box 规则。只导入本机端口、名称和网段。",
                    "Enable VPN coexistence in EasyTier. Connect and copy Clash or sing-box rules. Only the name, local port and subnets are imported.",
                )),
                None,
                false,
                vec![
                    text_field(f),
                    action_row(vec![
                        action_button(ActionProps {
                            id: Some("mesh-cancel".into()),
                            label: u.tr("取消", "Cancel"),
                            on_press: Rc::new(move || {
                                self.importing.set(false);
                                self.snippet.set(String::new());
                                self.error.set(String::new());
                            }),
                            ..Default::default()
                        }),
                        action_button(ActionProps {
                            id: Some("mesh-parse".into()),
                            label: u.tr("识别配置", "Read snippet"),
                            kind: ActionKind::Primary,
                            on_press: Rc::new(move || {
                                self.mesh_task(import.clone(), live.clone(), None)
                            }),
                            ..Default::default()
                        }),
                    ]),
                ],
            );
        }
        let alive = live.clone();
        let clipboard_client = u.client.clone();
        let mut list = vec![action_row(vec![
            action_button(ActionProps {
                id: Some("mesh-import".into()),
                label: u.tr("从 EasyTier 导入", "Import from EasyTier"),
                disabled: count >= 8,
                on_press: Rc::new(move || {
                    if !self.busy.get_untracked().is_empty() {
                        return;
                    }
                    self.importing.set(true);
                    let alive = alive.clone();
                    let text = clipboard_text();
                    let snippet = self.snippet;
                    let importing = self.importing;
                    clipboard_client.spawn_task(async move {
                        let value = text.await;
                        if alive.get()
                            && importing.get_untracked()
                            && snippet.with_untracked(String::is_empty)
                            && value.len() <= 32768
                            && (value.contains("proxies:") || value.contains("\"outbounds\""))
                        {
                            snippet.set(value);
                        }
                    });
                }),
                ..Default::default()
            }),
            action_button(ActionProps {
                id: Some("mesh-add".into()),
                label: u.tr("手动添加", "Add manually"),
                disabled: count >= 8,
                on_press: Rc::new(move || {
                    self.change_services(|items| {
                        let port = (10852..)
                            .find(|p| {
                                items.iter().all(|s| {
                                    s["port"]
                                        .as_str()
                                        .and_then(|v| v.trim().parse::<u16>().ok())
                                        != Some(*p)
                                })
                            })
                            .unwrap();
                        let name = (1..)
                            .map(|n| {
                                if n == 1 {
                                    "EasyTier".to_string()
                                } else {
                                    format!("EasyTier {n}")
                                }
                            })
                            .find(|name| items.iter().all(|s| s["name"] != **name))
                            .unwrap();
                        items.push(
                            json!({"name":name,"port":port.to_string(),"enabled":true,"packetBridge":true,"cidrs":""}),
                        );
                        items.len() - 1
                    })
                }),
                ..Default::default()
            }),
        ])];
        if count > 0 {
            let opts = names
                .into_iter()
                .enumerate()
                .map(|(idx, n)| ChoiceOption::simple(idx.to_string(), format!("{}. {n}", idx + 1)))
                .collect();
            list.push(select_menu(
                Some("mesh-service"),
                t("当前服务", "Service"),
                move || i.to_string(),
                opts,
                false,
                move |key| self.service.set(key.parse().unwrap_or_default()),
            ));
        }
        list.push(hint_text(u.tr("仅在规则模式下使用。Paws 会让 EasyTier 自身绕过 VPN。组网断开后，目标流量不会切换到普通代理。","Requires rule mode. EasyTier bypasses the VPN. Mesh traffic has no fallback when disconnected."),false));
        let left = card(
            Some(t("组网共存", "Mesh networking")),
            Some(t(
                "让 Paws 管理 VPN，使用 EasyTier 访问指定内网。",
                "Use EasyTier for selected subnets while Paws manages the VPN.",
            )),
            None,
            false,
            list,
        );
        if count == 0 {
            return left;
        }
        let base = format!("/options/mesh/{i}");
        let test = u.clone();
        let del = u.clone();
        let test_button = action_button(ActionProps {
            id: Some("mesh-test".into()),
            label: u.tr("检测本机服务", "Test listener"),
            on_press: Rc::new(move || self.mesh_task(test.clone(), live.clone(), Some(i))),
            ..Default::default()
        });
        let remove_button = action_button(ActionProps {
            id: Some("mesh-remove".into()),
            label: u.tr("移除", "Remove"),
            icon: Some(IconName::Trash2),
            on_press: Rc::new(move || {
                confirm_action(
                    del.clone(),
                    del.tr(
                        "从本订阅移除组网服务？",
                        "Remove this service from the profile?",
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
                )
            }),
            ..Default::default()
        });
        let fields = vec![
            self.toggle("mesh-enabled", &format!("{base}/enabled"), t("启用此服务", "Enable service"), None),
            self.toggle("mesh-packets", &format!("{base}/packetBridge"), t("UDP、Ping 与 Magic DNS", "UDP, ping and Magic DNS"), Some(t("需要新版鸿蒙 EasyTier。通过系统 VPN 访问节点名.et.net，旧版请关闭此项。", "Requires the latest HarmonyOS EasyTier. Use node.et.net over the system VPN. Turn off for older versions."))),
            self.input("mesh-name", &format!("{base}/name"), t("名称", "Name"), "EasyTier", 1),
            self.input("mesh-port", &format!("{base}/port"), t("本机端口 · 127.0.0.1", "Port · 127.0.0.1"), "10852", 1),
            self.input("mesh-cidrs", &format!("{base}/cidrs"), t("组网网段 · 每行一个", "Subnets · one per line"), "10.42.0.0/24", 3),
            hint_text(u.tr(
                "仅填写需要访问的私有 IPv4 网段。与当前局域网重叠时，组网优先。",
                "Enter only required private IPv4 subnets. Mesh rules take precedence over LAN routes.",
            ), false),
            action_row(vec![test_button, remove_button]),
        ];
        let right = card(
            Some(t("本机服务", "Local service")),
            None,
            None,
            false,
            fields,
        );
        if wide {
            view()
                .flex_row()
                .gap(px(spacing::SECTION))
                .child(view().min_w_0().flex_1().child(left))
                .child(view().min_w_0().flex_1().child(right))
                .into_element()
        } else {
            view()
                .gap(px(spacing::SECTION))
                .child(left)
                .child(right)
                .into_element()
        }
    }
}

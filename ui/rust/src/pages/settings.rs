use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;

use nsh_core::prelude::*;
use serde::Deserialize;
use serde_json::json;

use crate::draft::{DraftDecision, DraftEdits, draft_decision};
use crate::model::{ControllerAccess, DomainName, NetworkPorts, VpnOptions};
use crate::ui::context::{
    ConfirmationOptions, Page, ask_confirmation, copy_text, current_route_owner, use_app,
    use_lifetime,
};
use crate::ui::controls::{
    ActionKind, ActionProps, ChoiceOption, FieldProps, IconBtnProps, action_button, action_row,
    icon_button, radio_group, select_menu, text_field, toggle_switch,
};
use crate::ui::icons::IconName;
use crate::ui::page_error::page_error;
use crate::ui::surface::{
    alert_banner, card, detail_row, empty_state, form_footer, hint_text, list_surface,
    section_header, separator,
};
use crate::ui::tokens::{
    Palette, StatusTone, control_icon, font_xs, radius_card, spacing, status_colors,
};

pub use super::tools::backups_page;

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Section {
    Vpn,
    Dns,
    Network,
}

fn split_lines(text_val: &str) -> Vec<String> {
    text_val
        .split(['\n', ','])
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToOwned::to_owned)
        .collect()
}

fn format_policy(policy: Option<&BTreeMap<String, Vec<String>>>) -> String {
    let Some(map) = policy else {
        return String::new();
    };
    map.iter()
        .map(|(k, vals)| format!("{k}={}", vals.join(",")))
        .collect::<Vec<_>>()
        .join("\n")
}

fn parse_policy(text_val: &str) -> Result<BTreeMap<String, Vec<String>>, String> {
    let mut map = BTreeMap::new();
    for line in text_val.split('\n') {
        if line.trim().is_empty() {
            continue;
        }
        let Some(sep) = line.find('=') else {
            return Err("DNS policy requires matcher=server1,server2 on each line".to_owned());
        };
        if sep < 1 {
            return Err("DNS policy requires matcher=server1,server2 on each line".to_owned());
        }
        let key = line[..sep].trim().to_owned();
        let vals = split_lines(&line[sep + 1..]);
        map.insert(key, vals);
    }
    Ok(map)
}

fn valid_mtu_str(val: &str) -> bool {
    val.trim()
        .parse::<u32>()
        .is_ok_and(|n| (1280..=65535).contains(&n))
}

fn valid_port_str(val: &str) -> bool {
    val.trim()
        .parse::<u16>()
        .is_ok_and(|n| (1024..=65535).contains(&n))
}

fn normalize_engine(engine: &str) -> &str {
    if engine == "sing-box" {
        "singbox"
    } else {
        engine
    }
}

pub fn settings_page() -> AnyElement {
    let ui = use_app();
    let alive = use_lifetime();
    let owner = current_route_owner();

    let init_cfg = ui
        .client
        .with_config_untracked(|c| c.cloned())
        .unwrap_or_default();
    let baseline = signal(ui.client.config_revision_untracked());
    let profile_sig = signal(init_cfg.active_profile.clone());
    let vpn = signal(init_cfg.vpn_options.clone());
    let ports = signal(init_cfg.network_ports.clone());
    let controller = signal(init_cfg.controller_access.clone());
    let dns_servers = signal(init_cfg.vpn_options.dns_servers.join("\n"));
    let fallbacks = signal(
        init_cfg
            .vpn_options
            .dns_fallbacks
            .as_ref()
            .map(|v| v.join("\n"))
            .unwrap_or_default(),
    );
    let policy = signal(format_policy(
        init_cfg.vpn_options.dns_nameserver_policy.as_ref(),
    ));
    let mtu = signal(init_cfg.vpn_options.mtu.to_string());
    let trusted_sig = signal(
        init_cfg
            .vpn_options
            .trusted_applications
            .as_ref()
            .map(|v| v.join(", "))
            .unwrap_or_default(),
    );
    let blocked_sig = signal(
        init_cfg
            .vpn_options
            .blocked_applications
            .as_ref()
            .map(|v| v.join(", "))
            .unwrap_or_default(),
    );
    let mixed_port = signal(init_cfg.network_ports.mixed_port.to_string());
    let controller_port = signal(init_cfg.network_ports.controller_port.to_string());
    let dirty: Signal<BTreeSet<Section>> = signal(BTreeSet::new());
    let conflict = signal(false);

    let edit_vpn = Rc::new(RefCell::new(DraftEdits::new()));
    let edit_dns = Rc::new(RefCell::new(DraftEdits::new()));
    let edit_net = Rc::new(RefCell::new(DraftEdits::new()));

    let mark_section = {
        let ev = edit_vpn.clone();
        let ed = edit_dns.clone();
        let en = edit_net.clone();
        move |sec: Section| {
            match sec {
                Section::Vpn => ev.borrow_mut().edit(),
                Section::Dns => ed.borrow_mut().edit(),
                Section::Network => en.borrow_mut().edit(),
            }
            dirty.update(|set| {
                set.insert(sec);
            });
        }
    };

    let reset_all: Rc<dyn Fn()> = {
        let u = ui.clone();
        Rc::new(move || {
            let Some(cfg) = u.client.with_config_untracked(|c| c.cloned()) else {
                return;
            };
            let rev = u.client.config_revision_untracked();
            batch(|| {
                baseline.set(rev);
                profile_sig.set(cfg.active_profile);
                vpn.set(cfg.vpn_options.clone());
                ports.set(cfg.network_ports.clone());
                controller.set(cfg.controller_access);
                dns_servers.set(cfg.vpn_options.dns_servers.join("\n"));
                fallbacks.set(
                    cfg.vpn_options
                        .dns_fallbacks
                        .as_ref()
                        .map(|v| v.join("\n"))
                        .unwrap_or_default(),
                );
                policy.set(format_policy(
                    cfg.vpn_options.dns_nameserver_policy.as_ref(),
                ));
                mtu.set(cfg.vpn_options.mtu.to_string());
                trusted_sig.set(
                    cfg.vpn_options
                        .trusted_applications
                        .as_ref()
                        .map(|v| v.join(", "))
                        .unwrap_or_default(),
                );
                blocked_sig.set(
                    cfg.vpn_options
                        .blocked_applications
                        .as_ref()
                        .map(|v| v.join(", "))
                        .unwrap_or_default(),
                );
                mixed_port.set(cfg.network_ports.mixed_port.to_string());
                controller_port.set(cfg.network_ports.controller_port.to_string());
                dirty.set(BTreeSet::new());
                conflict.set(false);
            });
        })
    };

    // Unsaved draft navigation guard
    let leave_reg = {
        let u_g = ui.clone();
        let rst = reset_all.clone();
        ui.before_leave_async(
            owner.clone(),
            Rc::new(move || {
                let u_inner = u_g.clone();
                let rst_inner = rst.clone();
                Box::pin(async move {
                    if ["settings.vpn", "settings.dns", "settings.network"]
                        .iter()
                        .any(|c| u_inner.client.is_pending(c))
                    {
                        return false;
                    }
                    if dirty.with_untracked(|s| s.is_empty()) {
                        return true;
                    }
                    let accepted = ask_confirmation(
                        &u_inner,
                        u_inner.tr("丢弃未保存的网络设置？", "Discard unsaved network settings?"),
                        ConfirmationOptions {
                            action_label: u_inner.tr("丢弃草稿", "Discard draft"),
                            cancel_label: Some(u_inner.tr("继续编辑", "Keep editing")),
                            description: Some(u_inner.tr(
                                "只放弃本页尚未保存的分区。已经保存的 VPN、DNS 或网络设置不会回退。",
                                "Discard only unsaved sections on this page. Saved VPN, DNS and network settings are kept.",
                            )),
                            destructive: true,
                        },
                    )
                    .await;
                    if accepted {
                        rst_inner();
                    }
                    accepted
                })
            }),
        )
    };
    cleanup(move || leave_reg.unregister());

    // Track remote config_revision changes (tracks ONLY Config domain, never Traffic)
    {
        let u_rev = ui.clone();
        let rst_rev = reset_all.clone();
        effect(move || {
            if !u_rev.client.domains().has(&[DomainName::Config]) {
                return;
            }
            let rev = u_rev.client.config_revision();
            let rst_u = rst_rev.clone();
            untracked(|| {
                let decision = draft_decision(
                    baseline.get_untracked(),
                    rev,
                    !dirty.with_untracked(|s| s.is_empty()),
                );
                match decision {
                    DraftDecision::Conflict => conflict.set(true),
                    DraftDecision::Reload => rst_u(),
                    DraftDecision::Unchanged => {}
                }
            });
        });
    }

    // Engine decision preview effect (tracks ONLY engine choice + Config revision/profile)
    let engine_preview = signal(String::new());
    let preview_reasons = signal(String::new());
    let preview_busy = signal(false);
    let preview_failed = signal(false);
    let preview_gen: Rc<Cell<u64>> = Rc::new(Cell::new(0));
    let settled_key: Rc<RefCell<String>> = Rc::new(RefCell::new(String::new()));
    let selected_engine_memo = computed(move || vpn.with(|v| v.engine.clone()));
    {
        let u_prev = ui.clone();
        let ow = owner;
        let al = alive.clone();
        let pg = preview_gen.clone();
        let sk = settled_key;
        effect(move || {
            if u_prev.route() != ow {
                pg.set(pg.get() + 1);
                preview_busy.set(false);
                return;
            }
            let engine = selected_engine_memo.get();
            let revision = u_prev.client.config_revision();
            let active = u_prev
                .client
                .with_config(|c| c.and_then(|x| x.active_profile.clone()));
            let key = format!("{engine}\0{revision}\0{}", active.as_deref().unwrap_or(""));

            let u_cmd = u_prev.clone();
            let al_cmd = al.clone();
            let pg_cmd = pg.clone();
            let sk_cmd = sk.clone();
            untracked(|| {
                let vpn_opts = vpn.get_untracked();
                let Some(act_id) = active else {
                    *sk_cmd.borrow_mut() = String::new();
                    pg_cmd.set(pg_cmd.get() + 1);
                    batch(|| {
                        preview_busy.set(false);
                        engine_preview.set(String::new());
                        preview_reasons.set(String::new());
                        preview_failed.set(false);
                    });
                    return;
                };
                if *sk_cmd.borrow() == key && !preview_failed.get_untracked() {
                    preview_busy.set(false);
                    return;
                }
                let gen_id = pg_cmd.get() + 1;
                pg_cmd.set(gen_id);
                preview_busy.set(true);
                u_prev.client.spawn_task(async move {
                    #[derive(Deserialize)]
                    struct DecisionRes {
                        selected: String,
                        #[serde(default)]
                        reasons: Vec<String>,
                    }
                    let res = u_cmd
                        .client
                        .send("engines.decision", json!({ "options": vpn_opts }))
                        .await;
                    let still_matches = al_cmd.get()
                        && pg_cmd.get() == gen_id
                        && vpn.with_untracked(|v| v.engine == engine)
                        && u_cmd.client.config_revision_untracked() == revision
                        && u_cmd.client.with_config_untracked(|c| {
                            c.is_some_and(|x| x.active_profile.as_deref() == Some(act_id.as_str()))
                        });
                    if still_matches {
                        match res {
                            Ok(val) => {
                                if let Ok(parsed) = serde_json::from_value::<DecisionRes>(val) {
                                    *sk_cmd.borrow_mut() = key;
                                    batch(|| {
                                        engine_preview.set(parsed.selected);
                                        preview_failed.set(false);
                                        preview_reasons.set(parsed.reasons.join("\n"));
                                    });
                                }
                            }
                            Err(err) => {
                                *sk_cmd.borrow_mut() = String::new();
                                batch(|| {
                                    engine_preview.set(String::new());
                                    preview_failed.set(true);
                                    preview_reasons.set(err);
                                });
                            }
                        }
                    }
                    if al_cmd.get() && pg_cmd.get() == gen_id {
                        preview_busy.set(false);
                    }
                });
            });
        });
    }

    let save_section: Rc<dyn Fn(Section)> = {
        let u = ui.clone();
        let al = alive;
        let ev = edit_vpn.clone();
        let ed = edit_dns.clone();
        let en = edit_net.clone();
        Rc::new(move |sec| {
            let ticket = match sec {
                Section::Vpn => ev.borrow().ticket(),
                Section::Dns => ed.borrow().ticket(),
                Section::Network => en.borrow().ticket(),
            };
            let prof = match profile_sig.get_untracked() {
                Some(p) if !p.is_empty() => p,
                _ => return,
            };
            let base_rev = baseline.get_untracked();
            let (cmd_name, payload) = match sec {
                Section::Vpn => {
                    let mut opts = vpn.get_untracked();
                    opts.mtu = mtu
                        .get_untracked()
                        .trim()
                        .parse::<u32>()
                        .unwrap_or(opts.mtu);
                    (
                        "settings.vpn",
                        json!({
                            "profileId": prof,
                            "expectedRevision": base_rev,
                            "options": opts,
                        }),
                    )
                }
                Section::Dns => {
                    let parsed_policy = match parse_policy(&policy.get_untracked()) {
                        Ok(p) => p,
                        Err(e) => {
                            u.client.push_error(e);
                            return;
                        }
                    };
                    (
                        "settings.dns",
                        json!({
                            "profileId": prof,
                            "expectedRevision": base_rev,
                            "servers": split_lines(&dns_servers.get_untracked()),
                            "fallbacks": split_lines(&fallbacks.get_untracked()),
                            "policy": parsed_policy,
                        }),
                    )
                }
                Section::Network => {
                    let mut p_opts = ports.get_untracked();
                    p_opts.mixed_port = mixed_port
                        .get_untracked()
                        .trim()
                        .parse::<u16>()
                        .unwrap_or(p_opts.mixed_port);
                    p_opts.controller_port = controller_port
                        .get_untracked()
                        .trim()
                        .parse::<u16>()
                        .unwrap_or(p_opts.controller_port);
                    (
                        "settings.network",
                        json!({
                            "profileId": prof,
                            "expectedRevision": base_rev,
                            "ports": p_opts,
                            "controller": controller.get_untracked(),
                        }),
                    )
                }
            };

            let u_r = u.clone();
            let al_r = al.clone();
            let ev_r = ev.clone();
            let ed_r = ed.clone();
            let en_r = en.clone();
            let msg = u_r.tr("设置已保存", "Settings saved");
            u.client.spawn_task(async move {
                let res = u_r.client.run_raw(cmd_name, payload, Some(msg)).await;
                if al_r.get()
                    && res.is_some()
                    && u_r.client.domains().fresh_domains(&[DomainName::Config])
                {
                    let unchanged = match sec {
                        Section::Vpn => ev_r.borrow().unchanged_since(ticket),
                        Section::Dns => ed_r.borrow().unchanged_since(ticket),
                        Section::Network => en_r.borrow().unchanged_since(ticket),
                    };
                    let new_rev = u_r.client.config_revision_untracked();
                    batch(|| {
                        if unchanged {
                            dirty.update(|set| {
                                set.remove(&sec);
                            });
                        }
                        baseline.set(new_rev);
                        conflict.set(false);
                    });
                }
            });
        })
    };

    let change_vpn: Rc<dyn Fn(Rc<dyn Fn(&mut VpnOptions)>)> = {
        let mk = mark_section.clone();
        Rc::new(move |f: Rc<dyn Fn(&mut VpnOptions)>| {
            batch(|| {
                vpn.update(|v| f(v));
                mk(Section::Vpn);
            });
        })
    };
    let change_ports: Rc<dyn Fn(Rc<dyn Fn(&mut NetworkPorts)>)> = {
        let mk = mark_section.clone();
        Rc::new(move |f: Rc<dyn Fn(&mut NetworkPorts)>| {
            batch(|| {
                ports.update(|p| f(p));
                mk(Section::Network);
            });
        })
    };
    let change_controller: Rc<dyn Fn(Rc<dyn Fn(&mut ControllerAccess)>)> = {
        let mk = mark_section.clone();
        Rc::new(move |f: Rc<dyn Fn(&mut ControllerAccess)>| {
            batch(|| {
                controller.update(|c| f(c));
                mk(Section::Network);
            });
        })
    };

    let prev_info_open = signal(false);
    let body_structure = computed({
        let u = ui.clone();
        move || {
            let has_cfg = u.client.domains().has(&[DomainName::Config]);
            let has_prof = profile_sig.with(Option::is_some);
            let cfg_lock =
                u.client.pending() > 0 || !u.client.domains().fresh_domains(&[DomainName::Config]);
            let blocked = conflict.get() || cfg_lock;
            (
                has_cfg,
                has_prof,
                blocked,
                cfg_lock,
                u.chinese.get(),
                dark(),
            )
        }
    });

    // Keep all Settings TextInputs persistently mounted across keystrokes and 1Hz Traffic ticks.
    let ui_body = ui.clone();
    let rst_body = reset_all.clone();
    let body_el = scroll()
        .flex_1()
        .child(dynamic(move || {
            let (has_cfg, has_prof, blocked, cfg_lock, _zh, _is_dark) = body_structure.get();
            untracked(|| {
                let u = ui_body.clone();
                if !has_cfg {
                    return view().into_element();
                }
                if !has_prof {
                    let u_empty = u.clone();
                    return dynamic(move || {
                        let prof_count = u_empty
                            .client
                            .with_summary(|s| s.map_or(0, |x| x.profile_count));
                        let u_go = u_empty.clone();
                        let empty_card = view()
                            .min_h(px(248.0))
                            .p(px(24.0))
                            .border_1()
                            .border_color(Palette::BORDER)
                            .rounded(px(radius_card()))
                            .border_curve(BorderCurve::Continuous)
                            .items_center()
                            .justify_center()
                            .child(empty_state(
                                IconName::Rss,
                                if prof_count > 0 {
                                    u_empty.tr("选择一个配置", "Choose a profile")
                                } else {
                                    u_empty.tr("还没有配置", "No profiles yet")
                                },
                                Some(if prof_count > 0 {
                                    u_empty.t(
                                        "你已有配置。在订阅中启用一个后，即可调整它的网络设置。",
                                        "Activate an existing profile in Subscriptions to adjust its network settings.",
                                    )
                                } else {
                                    u_empty.t(
                                        "导入订阅链接或本地配置文件，即可设置 VPN、DNS 和本地服务。",
                                        "Import a subscription URL or local configuration file to configure VPN, DNS and local services.",
                                    )
                                }),
                                Some(action_button(ActionProps {
                                    label: if prof_count > 0 {
                                        u_empty.tr("选择配置", "Choose a profile")
                                    } else {
                                        u_empty.tr("导入配置", "Import profile")
                                    },
                                    kind: ActionKind::Secondary,
                                    on_press: Rc::new(move || {
                                        u_go.navigate(Page::Profiles, None);
                                        if prof_count == 0 {
                                            u_go.import_intent.update(|v| *v += 1);
                                        }
                                    }),
                                    ..Default::default()
                                })),
                            ));
                        view().p(px(spacing::LG)).child(empty_card).into_element()
                    })
                    .into_element();
                }

                let mut page_col = view().p(px(spacing::LG)).gap(px(spacing::SECTION));

                let rst_c = rst_body.clone();
                let u_conf = u.clone();
                page_col = page_col.child(when(
                    move || conflict.get(),
                    move || {
                        view().gap(px(spacing::SM)).child(alert_banner(
                            StatusTone::Warning,
                            Some(u_conf.t("配置已变更", "Configuration changed")),
                            u_conf.tr(
                                "保留了当前草稿。重新载入最新配置后再保存。",
                                "Your draft is preserved. Reload the latest configuration before saving.",
                            ),
                            vec![action_button(ActionProps {
                                label: u_conf.tr("丢弃草稿并重新载入", "Discard draft and reload"),
                                kind: ActionKind::Secondary,
                                on_press: rst_c.clone(),
                                ..Default::default()
                            })],
                        ))
                    },
                ));

                // VPN card
                let ch_hij = change_vpn.clone();
                let u_prev_ui = u.clone();
                let engine_preview_section = dynamic(move || {
                    let p_busy = preview_busy.get();
                    let p_failed = preview_failed.get();
                    let eng_prev = engine_preview.get();
                    let prev_reasons = preview_reasons.get();
                    let cur_eng = selected_engine_memo.get();
                    let preview_fallback = !p_busy
                        && !p_failed
                        && !eng_prev.is_empty()
                        && cur_eng != "auto"
                        && normalize_engine(&eng_prev) != normalize_engine(&cur_eng);
                    let preview_status = if p_busy {
                        u_prev_ui.tr("正在检查内核…", "Checking engine…")
                    } else if p_failed {
                        u_prev_ui.tr("内核检查失败", "Engine check failed")
                    } else if !eng_prev.is_empty() {
                        format!(
                            "{}{}",
                            u_prev_ui.t("下次连接：", "Next connection: "),
                            eng_prev
                        )
                    } else {
                        u_prev_ui.tr("尚未检查", "Not checked")
                    };
                    let prev_summary_txt = [preview_status.clone(), prev_reasons]
                        .into_iter()
                        .filter(|s| !s.is_empty())
                        .collect::<Vec<_>>()
                        .join("\n");

                    let mut preview_box = view()
                        .test_id("engine-preview-status")
                        .min_h(px(control_icon()))
                        .flex_row()
                        .items_center()
                        .gap(px(4.0));
                    if !p_busy && (p_failed || preview_fallback) {
                        preview_box = preview_box.child(
                            text(if p_failed {
                                u_prev_ui.tr("检查失败", "Check failed")
                            } else {
                                format!("{}{}", u_prev_ui.t("下次：", "Next: "), eng_prev)
                            })
                            .test_id("engine-preview-warning")
                            .number_of_lines(1)
                            .max_w(px(128.0))
                            .text_size(px(font_xs()))
                            .line_height(px(20.0))
                            .text_color(status_colors(StatusTone::Warning).text),
                        );
                    }
                    preview_box = preview_box.child(icon_button(IconBtnProps {
                        id: Some("engine-preview-details".to_owned()),
                        icon: if p_failed || preview_fallback {
                            IconName::TriangleAlert
                        } else {
                            IconName::Info
                        },
                        label: format!(
                            "{preview_status}，{}",
                            u_prev_ui.t("查看详情", "View details")
                        ),
                        large: false,
                        loading: false,
                        disabled: p_busy,
                        on_press: Rc::new(move || prev_info_open.update(|v| *v = !*v)),
                    }));

                    view()
                        .gap(px(spacing::XS))
                        .child(
                            view()
                                .flex_row()
                                .items_center()
                                .justify_between()
                                .child(hint_text(u_prev_ui.tr("VPN 内核", "VPN engine"), false))
                                .child(preview_box),
                        )
                        .child(when(
                            {
                                let pst_w = prev_summary_txt.clone();
                                move || prev_info_open.get() && !pst_w.is_empty()
                            },
                            {
                                let pst = prev_summary_txt;
                                move || {
                                    page_error(Some("engine-preview-info"), pst.clone(), p_failed)
                                }
                            },
                        ))
                        .into_element()
                });

                let ch_eng = change_vpn.clone();
                let ch_stk = change_vpn.clone();

                let mut mtu_fp = FieldProps::with_signal("MTU", mtu);
                mtu_fp.id = Some("vpn-mtu".to_owned());
                mtu_fp.placeholder = Some("1500".to_owned());
                mtu_fp.keyboard_type = KeyboardType::Number;
                mtu_fp.disabled = blocked;
                let mk_mtu = mark_section.clone();
                mtu_fp.on_change = Rc::new(move |val| {
                    if val == mtu.get_untracked() {
                        return;
                    }
                    mtu.set(val);
                    mk_mtu(Section::Vpn);
                });

                let mut tr_fp = FieldProps::with_signal(
                    u.tr("通过 VPN 的应用", "Applications through VPN"),
                    trusted_sig,
                );
                tr_fp.placeholder = Some("com.easy.hmos.abroad".to_owned());
                let ch_tr = change_vpn.clone();
                tr_fp.on_change = Rc::new(move |t| {
                    trusted_sig.set(t.clone());
                    let list = split_lines(&t);
                    ch_tr(Rc::new(move |opts| {
                        opts.trusted_applications = Some(list.clone());
                    }));
                });

                let mut bl_fp = FieldProps::with_signal(
                    u.tr("绕过 VPN 的应用", "Applications bypassing VPN"),
                    blocked_sig,
                );
                bl_fp.placeholder = Some("com.huawei.hmos.browser".to_owned());
                let ch_bl = change_vpn.clone();
                bl_fp.on_change = Rc::new(move |t| {
                    blocked_sig.set(t.clone());
                    let list = split_lines(&t);
                    ch_bl(Rc::new(move |opts| {
                        opts.blocked_applications = Some(list.clone());
                    }));
                });

                let app_list_flags = computed(move || {
                    vpn.with(|v| {
                        (
                            v.trusted_applications
                                .as_ref()
                                .is_some_and(|list| !list.is_empty()),
                            v.blocked_applications
                                .as_ref()
                                .is_some_and(|list| !list.is_empty()),
                        )
                    })
                });
                let ch_ab = change_vpn.clone();
                let ch_clr = change_vpn.clone();
                let u_apps = u.clone();
                let app_preset_row = dynamic(move || {
                    let (has_tr, has_bl) = app_list_flags.get();
                    let ch_ab = ch_ab.clone();
                    let ch_clr = ch_clr.clone();
                    action_row(vec![
                        action_button(ActionProps {
                            label: u_apps.tr("选择出境易容器", "Select the Abroad Easy container"),
                            kind: ActionKind::Secondary,
                            disabled: cfg_lock,
                            on_press: Rc::new(move || {
                                trusted_sig.set("com.easy.hmos.abroad".to_owned());
                                blocked_sig.set(String::new());
                                ch_ab(Rc::new(|opts| {
                                    opts.trusted_applications =
                                        Some(vec!["com.easy.hmos.abroad".to_owned()]);
                                    opts.blocked_applications = Some(Vec::new());
                                }));
                            }),
                            ..Default::default()
                        }),
                        action_button(ActionProps {
                            label: u_apps.tr("清除应用限制", "Clear application restrictions"),
                            kind: ActionKind::Secondary,
                            disabled: cfg_lock || (!has_tr && !has_bl),
                            on_press: Rc::new(move || {
                                trusted_sig.set(String::new());
                                blocked_sig.set(String::new());
                                ch_clr(Rc::new(|opts| {
                                    opts.trusted_applications = Some(Vec::new());
                                    opts.blocked_applications = Some(Vec::new());
                                }));
                            }),
                            ..Default::default()
                        }),
                    ])
                })
                .into_element();

                let sv_vpn = save_section.clone();
                let u_vpn_act = u.clone();
                let vpn_save_row = dynamic(move || {
                    let dirty_now = dirty.with(|s| s.contains(&Section::Vpn));
                    let valid_mtu = valid_mtu_str(&mtu.get());
                    let (has_tr, has_bl) = app_list_flags.get();
                    let u_pend = u_vpn_act.client.pending();
                    let mut vpn_foot_btns = Vec::new();
                    if dirty_now {
                        let c_rst = u_vpn_act.client.clone();
                        vpn_foot_btns.push(action_button(ActionProps {
                            label: u_vpn_act.tr("重置", "Reset"),
                            kind: ActionKind::Secondary,
                            small: true,
                            disabled: u_pend > 0,
                            on_press: Rc::new(move || {
                                let o = c_rst
                                    .with_config_untracked(|c| c.map(|x| x.vpn_options.clone()))
                                    .unwrap_or_default();
                                batch(|| {
                                    vpn.set(o.clone());
                                    mtu.set(o.mtu.to_string());
                                    trusted_sig.set(
                                        o.trusted_applications
                                            .as_ref()
                                            .map(|v| v.join(", "))
                                            .unwrap_or_default(),
                                    );
                                    blocked_sig.set(
                                        o.blocked_applications
                                            .as_ref()
                                            .map(|v| v.join(", "))
                                            .unwrap_or_default(),
                                    );
                                    dirty.update(|set| {
                                        set.remove(&Section::Vpn);
                                    });
                                });
                            }),
                            ..Default::default()
                        }));
                    }
                    let sv = sv_vpn.clone();
                    vpn_foot_btns.push(action_button(ActionProps {
                        id: Some("save-vpn".to_owned()),
                        label: u_vpn_act.tr("保存 VPN 设置", "Save VPN settings"),
                        kind: ActionKind::Primary,
                        loading: u_vpn_act.client.is_pending("settings.vpn"),
                        disabled: blocked || !dirty_now || !valid_mtu || (has_tr && has_bl),
                        on_press: Rc::new(move || sv(Section::Vpn)),
                        ..Default::default()
                    }));
                    action_row(vpn_foot_btns)
                })
                .into_element();

                let vpn_items = vec![
                    toggle_switch(
                        None,
                        u.tr("DNS 劫持", "DNS hijacking"),
                        None,
                        move || vpn.with(|v| v.dns_hijacking),
                        cfg_lock,
                        false,
                        true,
                        move |val| {
                            ch_hij(Rc::new(move |opts| opts.dns_hijacking = val));
                        },
                    ),
                    view()
                        .gap(px(spacing::XS))
                        .child(engine_preview_section)
                        .child(select_menu(
                            Some("vpn-engine"),
                            u.tr("VPN 内核", "VPN engine"),
                            move || normalize_engine(&selected_engine_memo.get()).to_owned(),
                            vec![
                                ChoiceOption::simple("auto", u.tr("自动选择", "Automatic")),
                                ChoiceOption::simple("mihomo", "mihomo"),
                                ChoiceOption::simple("singbox", "sing-box"),
                                ChoiceOption::simple("meow", "meow-rs"),
                            ],
                            cfg_lock,
                            move |eng| ch_eng(Rc::new(move |opts| opts.engine = eng.clone())),
                        ))
                        .into_element(),
                    select_menu(
                        Some("vpn-stack"),
                        u.tr("网络栈", "Network stack"),
                        move || vpn.with(|v| v.stack.clone()),
                        vec![
                            ChoiceOption::simple("netstack-smoltcp", "smoltcp"),
                            ChoiceOption::simple("lwip", "lwIP"),
                        ],
                        cfg_lock,
                        move |stk| ch_stk(Rc::new(move |opts| opts.stack = stk.clone())),
                    ),
                    text_field(mtu_fp),
                    when(
                        move || {
                            dirty.with(|s| s.contains(&Section::Vpn)) && !valid_mtu_str(&mtu.get())
                        },
                        {
                            let u_err = u.clone();
                            move || {
                                hint_text(
                                    u_err.tr(
                                        "MTU 必须是 1280–65535 的整数。",
                                        "MTU must be an integer from 1280 to 65535.",
                                    ),
                                    true,
                                )
                            }
                        },
                    )
                    .into_element(),
                    separator(),
                    when(
                        move || vpn.with(|v| v.system_proxy),
                        {
                            let u_sp = u.clone();
                            let ch_sp = change_vpn.clone();
                            move || {
                                let ch_sp = ch_sp.clone();
                                view()
                                    .gap(px(spacing::SM))
                                    .child(hint_text(
                                        u_sp.tr(
                                            "当前平台不支持系统 HTTP 代理。",
                                            "System HTTP proxy is unsupported on this platform.",
                                        ),
                                        true,
                                    ))
                                    .child(action_button(ActionProps {
                                        label: u_sp.tr(
                                            "移除不支持的系统代理设置",
                                            "Remove unsupported system proxy setting",
                                        ),
                                        kind: ActionKind::Secondary,
                                        on_press: Rc::new(move || {
                                            ch_sp(Rc::new(|opts| opts.system_proxy = false))
                                        }),
                                        ..Default::default()
                                    }))
                            }
                        },
                    )
                    .into_element(),
                    when(
                        move || vpn.with(|v| v.allow_bypass),
                        {
                            let u_bp = u.clone();
                            let ch_bp = change_vpn.clone();
                            move || {
                                let ch_bp = ch_bp.clone();
                                view()
                                    .gap(px(spacing::SM))
                                    .child(hint_text(
                                        u_bp.tr(
                                            "当前平台不支持绕过 VPN。",
                                            "VPN bypass is unsupported on this platform.",
                                        ),
                                        true,
                                    ))
                                    .child(action_button(ActionProps {
                                        label: u_bp.tr(
                                            "移除不支持的绕过设置",
                                            "Remove unsupported bypass setting",
                                        ),
                                        kind: ActionKind::Secondary,
                                        on_press: Rc::new(move || {
                                            ch_bp(Rc::new(|opts| opts.allow_bypass = false))
                                        }),
                                        ..Default::default()
                                    }))
                            }
                        },
                    )
                    .into_element(),
                    text_field(tr_fp),
                    text_field(bl_fp),
                    hint_text(
                        u.tr(
                            "白名单与绕过名单二选一，逗号分隔",
                            "Use either allow or bypass list, comma-separated",
                        ),
                        false,
                    ),
                    app_preset_row,
                    separator(),
                    vpn_save_row,
                ];

                page_col = page_col.child(card(
                    Some(u.t("VPN 基础", "VPN basics")),
                    None,
                    None,
                    false,
                    vpn_items,
                ));

                // Network card
                let mut mixed_fp =
                    FieldProps::with_signal(u.tr("混合代理端口", "Mixed proxy port"), mixed_port);
                mixed_fp.placeholder = Some("7890".to_owned());
                mixed_fp.keyboard_type = KeyboardType::Number;
                let mk_mp = mark_section.clone();
                mixed_fp.on_change = Rc::new(move |v| {
                    mixed_port.set(v);
                    mk_mp(Section::Network);
                });

                let mut ctrl_fp = FieldProps::with_signal(
                    u.tr("控制器端口", "Controller port"),
                    controller_port,
                );
                ctrl_fp.placeholder = Some("9090".to_owned());
                ctrl_fp.keyboard_type = KeyboardType::Number;
                let mk_cp = mark_section.clone();
                ctrl_fp.on_change = Rc::new(move |v| {
                    controller_port.set(v);
                    mk_cp(Section::Network);
                });

                let ch_pm = change_ports.clone();
                let ch_pc = change_ports.clone();
                let ch_cl = change_controller.clone();
                let u_cp_row = u.clone();

                let allow_lan_details = when(
                    move || controller.with(|c| c.allow_lan),
                    {
                        let u_lan = u.clone();
                        move || {
                            let u_sec = u_lan.clone();
                            dynamic(move || {
                                let sec_val = controller
                                    .with(|c| c.secret.clone().unwrap_or_default());
                                let has_sec = !sec_val.is_empty();
                                let ui_sec = u_sec.clone();
                                let sec_msg = u_sec.tr("已复制访问密钥", "Access secret copied");
                                let u_row = u_sec.clone();
                                view()
                                    .gap(px(spacing::SM))
                                    .child(dynamic(move || {
                                        detail_row(
                                            None,
                                            u_row.t("局域网访问", "LAN access"),
                                            &format!(
                                                "{}:{}",
                                                u_row.t(
                                                    "使用设备局域网 IP",
                                                    "Use the device LAN IP"
                                                ),
                                                controller_port.get()
                                            ),
                                            None,
                                            false,
                                            false,
                                        )
                                    }))
                                    .child(hint_text("Authorization: Bearer <secret>", false))
                                    .child(detail_row(
                                        None,
                                        u_sec.t("访问密钥", "Access secret"),
                                        if has_sec { "••••••••" } else { "—" },
                                        None,
                                        false,
                                        false,
                                    ))
                                    .child(action_button(ActionProps {
                                        label: u_sec.tr("复制", "Copy"),
                                        kind: ActionKind::Secondary,
                                        small: true,
                                        disabled: !has_sec,
                                        on_press: Rc::new(move || {
                                            copy_text(&ui_sec, &sec_val, &sec_msg)
                                        }),
                                        ..Default::default()
                                    }))
                            })
                        }
                    },
                )
                .into_element();

                let sv_net = save_section.clone();
                let u_net_act = u.clone();
                let net_items = vec![
                    toggle_switch(
                        None,
                        u.tr("启用混合代理服务", "Enable mixed proxy service"),
                        None,
                        move || ports.with(|p| p.mixed_enabled),
                        false,
                        false,
                        true,
                        move |val| ch_pm(Rc::new(move |p| p.mixed_enabled = val)),
                    ),
                    text_field(mixed_fp),
                    when(
                        move || {
                            dirty.with(|s| s.contains(&Section::Network))
                                && !valid_port_str(&mixed_port.get())
                        },
                        {
                            let u_e = u.clone();
                            move || {
                                hint_text(
                                    u_e.tr(
                                        "端口必须是 1024–65535 的整数。",
                                        "Port must be an integer from 1024 to 65535.",
                                    ),
                                    true,
                                )
                            }
                        },
                    )
                    .into_element(),
                    separator(),
                    toggle_switch(
                        None,
                        u.tr("启用 Controller 服务", "Enable controller service"),
                        None,
                        move || ports.with(|p| p.controller_enabled),
                        false,
                        false,
                        true,
                        move |val| ch_pc(Rc::new(move |p| p.controller_enabled = val)),
                    ),
                    text_field(ctrl_fp),
                    when(
                        move || {
                            dirty.with(|s| s.contains(&Section::Network))
                                && (!valid_port_str(&controller_port.get())
                                    || mixed_port.get().trim() == controller_port.get().trim())
                        },
                        {
                            let u_e = u.clone();
                            move || {
                                hint_text(
                                    if !valid_port_str(&controller_port.get()) {
                                        u_e.tr(
                                            "端口必须是 1024–65535 的整数。",
                                            "Port must be an integer from 1024 to 65535.",
                                        )
                                    } else {
                                        u_e.tr(
                                            "控制器端口不能与混合代理端口相同。",
                                            "Controller port must differ from mixed proxy port.",
                                        )
                                    },
                                    true,
                                )
                            }
                        },
                    )
                    .into_element(),
                    separator(),
                    toggle_switch(
                        None,
                        u.tr("允许局域网访问", "Allow LAN access"),
                        None,
                        move || controller.with(|c| c.allow_lan),
                        false,
                        false,
                        true,
                        move |val| ch_cl(Rc::new(move |c| c.allow_lan = val)),
                    ),
                    dynamic(move || {
                        detail_row(
                            None,
                            u_cp_row.t("应用内部地址", "Internal address"),
                            &format!("127.0.0.1:{}", controller_port.get()),
                            None,
                            false,
                            false,
                        )
                    })
                    .into_element(),
                    allow_lan_details,
                    separator(),
                    dynamic(move || {
                        let dirty_net = dirty.with(|s| s.contains(&Section::Network));
                        let mp_s = mixed_port.get();
                        let cp_s = controller_port.get();
                        let valid_network = valid_port_str(&mp_s)
                            && valid_port_str(&cp_s)
                            && mp_s.trim() != cp_s.trim();
                        let sv = sv_net.clone();
                        action_row(vec![action_button(ActionProps {
                            id: Some("save-network".to_owned()),
                            label: u_net_act.tr("保存网络设置", "Save network settings"),
                            kind: ActionKind::Primary,
                            loading: u_net_act.client.is_pending("settings.network"),
                            disabled: blocked || !dirty_net || !valid_network,
                            on_press: Rc::new(move || sv(Section::Network)),
                            ..Default::default()
                        })])
                    })
                    .into_element(),
                ];

                page_col = page_col.child(card(
                    Some(u.t("网络端口与控制器", "Network ports and controller")),
                    None,
                    None,
                    false,
                    net_items,
                ));

                // DNS card
                let mut ds_fp =
                    FieldProps::with_signal(u.tr("上游 DNS", "Upstream DNS"), dns_servers);
                ds_fp.multiline = true;
                let mk_ds = mark_section.clone();
                ds_fp.on_change = Rc::new(move |v| {
                    dns_servers.set(v);
                    mk_ds(Section::Dns);
                });

                let mut fb_fp =
                    FieldProps::with_signal(u.tr("备用 DNS", "Fallback DNS"), fallbacks);
                fb_fp.multiline = true;
                let mk_fb = mark_section.clone();
                fb_fp.on_change = Rc::new(move |v| {
                    fallbacks.set(v);
                    mk_fb(Section::Dns);
                });

                let mut pl_fp = FieldProps::with_signal(
                    u.tr("分流策略（匹配项=服务器）", "Policy, matcher=servers"),
                    policy,
                );
                pl_fp.multiline = true;
                pl_fp.placeholder = Some("geosite:cn=223.5.5.5,119.29.29.29".to_owned());
                let mk_pl = mark_section.clone();
                pl_fp.on_change = Rc::new(move |v| {
                    policy.set(v);
                    mk_pl(Section::Dns);
                });

                let sv_dns = save_section.clone();
                let u_dns_act = u.clone();
                page_col = page_col.child(card(
                    Some("DNS"),
                    None,
                    None,
                    false,
                    vec![
                        text_field(ds_fp),
                        text_field(fb_fp),
                        text_field(pl_fp),
                        separator(),
                        dynamic(move || {
                            let dirty_dns = dirty.with(|s| s.contains(&Section::Dns));
                            let dns_ok = !dns_servers.with(|s| s.trim().is_empty());
                            let sv = sv_dns.clone();
                            action_row(vec![action_button(ActionProps {
                                id: Some("save-dns".to_owned()),
                                label: u_dns_act.tr("保存 DNS 设置", "Save DNS settings"),
                                kind: ActionKind::Primary,
                                loading: u_dns_act.client.is_pending("settings.dns"),
                                disabled: blocked || !dirty_dns || !dns_ok,
                                on_press: Rc::new(move || sv(Section::Dns)),
                                ..Default::default()
                            })])
                        })
                        .into_element(),
                    ],
                ));

                page_col.into_element()
            })
        }));

    let ui_foot = ui;
    let footer_el = when(
        move || profile_sig.get().is_some() && !dirty.with(|s| s.is_empty()),
        move || {
            let u = ui_foot.clone();
            let rst = reset_all.clone();
            form_footer(vec![
                hint_text(u.tr("有未保存变更", "Unsaved changes"), false),
                action_row(vec![action_button(ActionProps {
                    label: u.tr("放弃全部未保存草稿", "Discard all unsaved drafts"),
                    kind: ActionKind::Secondary,
                    small: true,
                    disabled: u.client.pending() > 0,
                    on_press: rst,
                    ..Default::default()
                })]),
            ])
        },
    );

    view()
        .flex_1()
        .min_h_0()
        .child(body_el)
        .child(footer_el)
        .into_element()
}

pub fn appearance_page() -> AnyElement {
    let ui = use_app();

    let u_dyn = ui;
    scroll()
        .flex_1()
        .child(dynamic(move || {
            let u = u_dyn.clone();
            let u_lang = u.clone();
            let u_thm = u.clone();

            view()
                .p(px(spacing::LG))
                .gap(px(spacing::SECTION))
                .child(
                    view()
                        .gap(px(spacing::SM))
                        .child(section_header(u.tr("语言", "Language"), None, None))
                        .child(list_surface(
                            None,
                            vec![radio_group(
                                vec![
                                    ChoiceOption::simple("system", u.tr("跟随系统", "System")),
                                    ChoiceOption::simple("zh_cn", "简体中文"),
                                    ChoiceOption::simple("en", "English"),
                                ],
                                {
                                    let uc = u.clone();
                                    move || uc.prefs().language
                                },
                                move |lang| {
                                    let c = u_lang.client.clone();
                                    let c_s = u_lang.client.clone();
                                    c_s.spawn_task(async move {
                                        let _ = c
                                            .run("preferences.set", json!({ "language": lang }))
                                            .await;
                                    });
                                },
                                true,
                                Some("appearance-lang"),
                            )],
                        )),
                )
                .child(
                    view()
                        .gap(px(spacing::SM))
                        .child(section_header(u.tr("主题", "Theme"), None, None))
                        .child(list_surface(
                            None,
                            vec![radio_group(
                                vec![
                                    ChoiceOption::simple("system", u.tr("跟随系统", "System")),
                                    ChoiceOption::simple("light", u.tr("浅色", "Light")),
                                    ChoiceOption::simple("dark", u.tr("深色", "Dark")),
                                ],
                                {
                                    let uc = u.clone();
                                    move || uc.prefs().theme
                                },
                                move |theme| {
                                    let c = u_thm.client.clone();
                                    let c_s = u_thm.client.clone();
                                    c_s.spawn_task(async move {
                                        let _ = c
                                            .run("preferences.set", json!({ "theme": theme }))
                                            .await;
                                    });
                                },
                                true,
                                Some("appearance-theme"),
                            )],
                        )),
                )
                .into_element()
        }))
        .into_element()
}

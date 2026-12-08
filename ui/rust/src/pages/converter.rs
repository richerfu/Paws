use std::cell::Cell;
use std::rc::Rc;

use nsh_core::prelude::*;
use serde_json::json;

use crate::converter_draft::{ConverterDraft, ConverterDraftState};
use crate::converter_options::{CLIENT_TYPES, REMOTE_CONFIGS};
use crate::ui::context::{current_route_owner, use_app, use_layout, use_lifetime};
use crate::ui::controls::{
    ActionKind, ActionProps, ChoiceOption, FieldProps, TabOption, action_button, action_row,
    check_box, segmented_tabs, select_menu, text_field,
};
use crate::ui::icons::IconName;
use crate::ui::page_error::page_error;
use crate::ui::surface::{alert_banner, card, hint_text, list_surface, section_header};
use crate::ui::tokens::{StatusTone, spacing};

fn encode_uri_component(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.as_bytes() {
        let ch = *b as char;
        if ch.is_ascii_alphanumeric()
            || matches!(ch, '-' | '_' | '.' | '!' | '~' | '*' | '\'' | '(' | ')')
        {
            out.push(ch);
        } else {
            out.push_str(&format!("%{:02X}", b));
        }
    }
    out
}

pub fn converter_page() -> AnyElement {
    let ui = use_app();
    let layout = use_layout();
    let alive = use_lifetime();
    let owner_handle = Owner::current();
    let draft_state = ConverterDraftState::new(ui.client.clone());

    let long_url = signal(String::new());
    let generated_from: Signal<Option<ConverterDraft>> = signal(None);
    let short_url = signal(String::new());
    let parse_url = signal(String::new());
    let upload_text = signal(String::new());
    let version = signal(String::new());
    let operation = signal(String::new());
    let upload_edits = Rc::new(Cell::new(0u64));

    let source_sub_sig = signal(String::new());
    let backend_sig = signal(String::new());
    let remote_config_sig = signal(String::new());
    let filename_sig = signal(String::new());
    let custom_params_sig = signal(String::new());
    let include_remarks_sig = signal(String::new());
    let exclude_remarks_sig = signal(String::new());
    let short_url_api_sig = signal(String::new());
    let config_upload_api_sig = signal(String::new());

    // Keep field text signals synchronized when draft reloads or parses
    let d_sync = draft_state.clone();
    effect(move || {
        if let Some(d) = d_sync.draft.get() {
            if source_sub_sig.get_untracked() != d.source_sub_url {
                source_sub_sig.set(d.source_sub_url);
            }
            if backend_sig.get_untracked() != d.backend {
                backend_sig.set(d.backend);
            }
            if remote_config_sig.get_untracked() != d.remote_config {
                remote_config_sig.set(d.remote_config);
            }
            if filename_sig.get_untracked() != d.filename {
                filename_sig.set(d.filename);
            }
            let cp_str = d
                .custom_params
                .iter()
                .map(|p| format!("{}={}", p.name, p.value))
                .collect::<Vec<_>>()
                .join("\n");
            if custom_params_sig.get_untracked() != cp_str {
                custom_params_sig.set(cp_str);
            }
            if include_remarks_sig.get_untracked() != d.include_remarks {
                include_remarks_sig.set(d.include_remarks);
            }
            if exclude_remarks_sig.get_untracked() != d.exclude_remarks {
                exclude_remarks_sig.set(d.exclude_remarks);
            }
            if short_url_api_sig.get_untracked() != d.short_url_api {
                short_url_api_sig.set(d.short_url_api);
            }
            if config_upload_api_sig.get_untracked() != d.config_upload_api {
                config_upload_api_sig.set(d.config_upload_api);
            }
        }
    });

    // Trigger initial load
    {
        let ds = draft_state.clone();
        let ow = owner_handle;
        ui.client.spawn_task(async move {
            ds.load(ow).await;
        });
    }

    // Flush dirty draft on unmount
    {
        let ds_clean = draft_state.clone();
        let client_clean = ui.client.clone();
        cleanup(move || {
            if let Some(d) = ds_clean.draft.get_untracked()
                && ds_clean.dirty.get_untracked()
            {
                let c = client_clean.clone();
                let c_s = client_clean.clone();
                c_s.spawn_task(async move {
                    let _ = c.run("converter.saveDraft", json!({ "draft": d })).await;
                });
            }
        });
    }

    // Flush auto-saved draft on route leave
    {
        let route_owner = current_route_owner();
        let ds_leave = draft_state.clone();
        let ui_leave = ui.clone();
        let ow = owner_handle;
        let reg = ui.before_leave_async(
            route_owner,
            Rc::new(move || {
                let ds = ds_leave.clone();
                let notice = ui_leave.tr("转换设置已保存", "Converter settings saved");
                Box::pin(async move {
                    if !operation.get_untracked().is_empty() {
                        return false;
                    }
                    if ds.dirty.get_untracked() {
                        ds.save(ow, notice).await;
                    }
                    !ds.dirty.get_untracked()
                })
            }),
        );
        cleanup(move || reg.unregister());
    }

    let stale = computed(move || {
        !long_url.get().is_empty() && generated_from.get() != draft_state.draft.get()
    });

    let build_fn: Rc<dyn Fn()> = {
        let ds = draft_state.clone();
        let ui_b = ui.clone();
        let al = alive.clone();
        let ow = owner_handle;
        Rc::new(move || {
            if !operation.get_untracked().is_empty() {
                return;
            }
            let Some(submitted) = ds.draft.get_untracked() else {
                return;
            };
            operation.set("build".to_owned());
            let ds_r = ds.clone();
            let ui_r = ui_b.clone();
            let al_r = al.clone();
            ui_b.client.spawn_task(async move {
                let res: Option<String> = ui_r
                    .client
                    .run_typed("converter.buildUrl", json!({ "draft": submitted }), None)
                    .await;
                if al_r.get()
                    && let Some(url) = res
                {
                    if ds_r.draft.get_untracked().as_ref() != Some(&submitted) {
                        ui_r.client.push_error(ui_r.tr(
                            "生成期间设置已修改，请重新生成。",
                            "Settings changed during generation. Generate the link again.",
                        ));
                    } else {
                        batch(|| {
                            long_url.set(url.clone());
                            generated_from.set(Some(submitted));
                            short_url.set(String::new());
                        });
                        ds_r.save(ow, ui_r.tr("转换设置已保存", "Converter settings saved"))
                            .await;
                        if al_r.get() {
                            let _ = set_clipboard(url);
                            ui_r.client.push_notice(ui_r.tr(
                                "转换链接已生成并复制",
                                "Conversion URL generated and copied",
                            ));
                        }
                    }
                }
                if al_r.get() {
                    operation.set(String::new());
                }
            });
        })
    };

    let shorten_fn: Rc<dyn Fn()> = {
        let ds = draft_state.clone();
        let ui_s = ui.clone();
        let al = alive.clone();
        Rc::new(move || {
            if !operation.get_untracked().is_empty() {
                return;
            }
            let Some(d) = ds.draft.get_untracked() else {
                return;
            };
            let submitted = long_url.get_untracked();
            operation.set("short".to_owned());
            let ui_r = ui_s.clone();
            let al_r = al.clone();
            ui_s.client.spawn_task(async move {
                let res: Option<String> = ui_r
                    .client
                    .run_typed(
                        "converter.shortUrl",
                        json!({ "api": d.short_url_api, "longUrl": submitted }),
                        None,
                    )
                    .await;
                if al_r.get() {
                    if let Some(url) = res
                        && !stale.get_untracked()
                        && long_url.get_untracked() == submitted
                    {
                        short_url.set(url.clone());
                        let _ = set_clipboard(url);
                        ui_r.client.push_notice(
                            ui_r.tr("短链接已生成并复制", "Short URL generated and copied"),
                        );
                    }
                    operation.set(String::new());
                }
            });
        })
    };

    let parse_fn: Rc<dyn Fn()> = {
        let ds = draft_state.clone();
        let ui_p = ui.clone();
        let al = alive.clone();
        let ow = owner_handle;
        Rc::new(move || {
            if !operation.get_untracked().is_empty() {
                return;
            }
            let input_val = parse_url.get_untracked();
            operation.set("parse".to_owned());
            let ds_r = ds.clone();
            let ui_r = ui_p.clone();
            let al_r = al.clone();
            ui_p.client.spawn_task(async move {
                let previous = ds_r.draft.get_untracked();
                let changed_msg = ui_r.tr(
                    "解析期间转换设置已修改。已保留当前编辑，请重新解析。",
                    "The settings changed while parsing. Your edits were preserved; parse the link again.",
                );
                ds_r.parse(ow, &input_val, changed_msg).await;
                if al_r.get() {
                    if ds_r.draft.get_untracked() != previous {
                        batch(|| {
                            long_url.set(String::new());
                            short_url.set(String::new());
                        });
                        ds_r.save(ow, ui_r.tr("转换设置已保存", "Converter settings saved"))
                            .await;
                    }
                    if al_r.get() {
                        operation.set(String::new());
                    }
                }
            });
        })
    };

    let upload_fn: Rc<dyn Fn()> = {
        let ds = draft_state.clone();
        let ui_u = ui.clone();
        let al = alive.clone();
        let ue = upload_edits.clone();
        let ow = owner_handle;
        Rc::new(move || {
            if !operation.get_untracked().is_empty() {
                return;
            }
            let Some(submitted) = ds.draft.get_untracked() else {
                return;
            };
            let gen_edit = ue.get();
            let content = upload_text.get_untracked();
            operation.set("upload".to_owned());
            let ds_r = ds.clone();
            let ui_r = ui_u.clone();
            let al_r = al.clone();
            let ue_r = ue.clone();
            ui_u.client.spawn_task(async move {
                let res: Option<String> = ui_r
                    .client
                    .run_typed(
                        "converter.uploadConfig",
                        json!({
                            "api": submitted.config_upload_api,
                            "content": content,
                        }),
                        None,
                    )
                    .await;
                if al_r.get()
                    && let Some(url) = res
                {
                    if ds_r.draft.get_untracked().as_ref() != Some(&submitted)
                        || ue_r.get() != gen_edit
                    {
                        ui_r.client.push_error(ui_r.tr(
                            "上传期间内容已修改。已保留当前编辑。",
                            "Content changed during upload. Your edits were preserved.",
                        ));
                    } else {
                        let url_clone = url.clone();
                        ds_r.update(|d| d.remote_config = url_clone);
                        upload_text.set(String::new());
                        ds_r.save(ow, ui_r.tr("转换设置已保存", "Converter settings saved"))
                            .await;
                        if al_r.get() {
                            let _ = set_clipboard(url);
                            ui_r.client.push_notice(ui_r.tr(
                                "配置已上传，地址已填入并复制",
                                "Configuration uploaded; URL filled and copied",
                            ));
                        }
                    }
                }
                if al_r.get() {
                    operation.set(String::new());
                }
            });
        })
    };

    let check_ver_fn: Rc<dyn Fn()> = {
        let ds = draft_state.clone();
        let ui_v = ui.clone();
        let al = alive.clone();
        Rc::new(move || {
            if !operation.get_untracked().is_empty() {
                return;
            }
            let Some(d) = ds.draft.get_untracked() else {
                return;
            };
            let backend = d.backend;
            operation.set("version".to_owned());
            let ds_r = ds.clone();
            let ui_r = ui_v.clone();
            let al_r = al.clone();
            ui_v.client.spawn_task(async move {
                let res: Option<String> = ui_r
                    .client
                    .run_typed(
                        "converter.backendVersion",
                        json!({ "backend": backend }),
                        None,
                    )
                    .await;
                if al_r.get() {
                    if let Some(val) = res
                        && ds_r
                            .draft
                            .get_untracked()
                            .is_some_and(|cur| cur.backend == backend)
                    {
                        version.set(val);
                    }
                    operation.set(String::new());
                }
            });
        })
    };

    let long_url_ro = signal(String::new());
    let short_url_ro = signal(String::new());
    effect(move || {
        long_url_ro.set(long_url.get());
        short_url_ro.set(short_url.get());
    });

    scroll()
        .flex_1()
        .child(dynamic(move || {
            let l = layout.get();
            let u = ui.clone();
            let ds = draft_state.clone();
            let is_busy = !operation.get().is_empty();
            let is_loading = ds.loading.get();
            let err = u.client.error_text();

            let mut body = view()
                .w_full()
                .px(px(l.inset))
                .pt(px(l.inset))
                .pb(px(spacing::XXL))
                .gap(px(spacing::SECTION));

            if !ds.initialized.get() {
                let err_view: AnyElement = if err.is_empty() {
                    hint_text(u.tr("正在读取转换设置…", "Loading conversion settings…"), false)
                } else {
                    page_error(Some("converter-load-error"), err, true)
                };
                let ds_ret = ds.clone();
                let u_ret = u.clone();
                body = body.child(card(
                    Some(u.t("转换规则", "Conversion rules")),
                    None,
                    None,
                    false,
                    vec![
                        err_view,
                        action_button(ActionProps {
                            id: None,
                            label: u.tr("重新读取", "Retry"),
                            kind: ActionKind::Secondary,
                            loading: is_loading,
                            disabled: is_loading,
                            on_press: Rc::new(move || {
                                let d = ds_ret.clone();
                                let ow = owner_handle;
                                u_ret.client.spawn_task(async move {
                                    d.load(ow).await;
                                });
                            }),
                            ..Default::default()
                        }),
                    ],
                ));
                return body;
            };
            let _d = ds.draft.with_untracked(|x| x.clone()).unwrap_or_default();
            let is_advanced = ds.draft.with(|x| x.as_ref().is_some_and(|v| v.advanced));

            let ds_mode = ds.clone();
            let mode_tabs = segmented_tabs(
                vec![
                    TabOption::simple("basic", u.tr("基础模式", "Basic")),
                    TabOption::simple("advanced", u.tr("进阶模式", "Advanced")),
                ],
                move || {
                    if ds_mode
                        .draft
                        .get()
                        .is_some_and(|x| x.advanced)
                    {
                        "advanced".to_owned()
                    } else {
                        "basic".to_owned()
                    }
                },
                {
                    let ds_m = ds.clone();
                    move |val| {
                        ds_m.update(|x| x.advanced = val == "advanced");
                    }
                },
                Some("converter-mode"),
                false,
                None,
                false,
                false,
            );

            let mut src_fp = FieldProps::with_signal(
                u.tr("订阅或节点链接", "Subscription or node links"),
                source_sub_sig,
            );
            src_fp.id = Some("converter-source".to_owned());
            src_fp.placeholder = Some(u.tr(
                "每行一个订阅或节点链接",
                "One subscription or node link per line",
            ));
            src_fp.multiline = true;
            src_fp.disabled = is_busy;
            {
                let ds_c = ds.clone();
                src_fp.on_change = Rc::new(move |val| {
                    source_sub_sig.set(val.clone());
                    ds_c.update(|x| x.source_sub_url = val);
                });
            }

            let client_opts: Vec<ChoiceOption> = CLIENT_TYPES
                .iter()
                .map(|c| ChoiceOption::simple(c.value, c.label))
                .collect();
            let ds_cl = ds.clone();
            let ds_cl_v = ds.clone();
            let client_sel = select_menu(
                None,
                u.tr("目标客户端", "Target client"),
                move || {
                    ds_cl_v
                        .draft
                        .get()
                        .map(|x| x.client_type)
                        .unwrap_or_default()
                },
                client_opts,
                is_busy,
                move |val| ds_cl.update(|x| x.client_type = val),
            );

            let mut conv_items = vec![text_field(src_fp), client_sel];
            if l.overview {
                let u_b = u.clone();
                let b_fn = build_fn.clone();
                conv_items.push(
                    dynamic(move || {
                        let empty_src = source_sub_sig.get().trim().is_empty();
                        let op_now = operation.get();
                        action_button(ActionProps {
                            id: Some("converter-build".to_owned()),
                            label: u_b.tr("生成订阅链接", "Generate subscription URL"),
                            icon: Some(IconName::RefreshCw),
                            kind: ActionKind::Primary,
                            loading: op_now == "build",
                            disabled: !op_now.is_empty() || empty_src,
                            on_press: b_fn.clone(),
                            ..Default::default()
                        })
                    })
                    .into_element(),
                );
            }

            let mut left_col = view()
                .min_w_0()
                .gap(px(spacing::SECTION))
                .child(mode_tabs)
                .child(card(
                    Some(u.t("转换规则", "Conversion rules")),
                    None,
                    None,
                    false,
                    conv_items,
                ));
            if l.overview {
                left_col = left_col.flex_grow(1.08);
            } else {
                left_col = left_col.w_full();
            }

            if is_advanced {
                let mut back_fp = FieldProps::with_signal(
                    u.tr("转换后端", "Conversion backend"),
                    backend_sig,
                );
                back_fp.placeholder = Some("http://127.0.0.1:25500/sub?".to_owned());
                back_fp.keyboard_type = KeyboardType::Url;
                back_fp.disabled = is_busy;
                {
                    let ds_c = ds.clone();
                    back_fp.on_change = Rc::new(move |val| {
                        version.set(String::new());
                        backend_sig.set(val.clone());
                        ds_c.update(|x| x.backend = val);
                    });
                }

                let ver_text = version.get();
                let backend_actions = action_row(vec![
                    hint_text(
                        if ver_text.is_empty() {
                            u.tr("尚未检测后端", "Backend not checked")
                        } else {
                            ver_text
                        },
                        false,
                    ),
                    action_button(ActionProps {
                        id: None,
                        label: u.tr("检测", "Check"),
                        icon: Some(IconName::Network),
                        kind: ActionKind::Secondary,
                        small: true,
                        loading: operation.get() == "version",
                        disabled: is_busy,
                        on_press: check_ver_fn.clone(),
                        ..Default::default()
                    }),
                ]);

                let rc_opts: Vec<ChoiceOption> = REMOTE_CONFIGS
                    .iter()
                    .map(|r| {
                        ChoiceOption::simple(
                            r.value,
                            if r.label.is_empty() {
                                u.tr("自定义", "Custom")
                            } else {
                                r.label.to_owned()
                            },
                        )
                    })
                    .collect();
                let ds_rc1 = ds.clone();
                let ds_rc2 = ds.clone();
                let remote_sel = select_menu(
                    None,
                    u.tr("远程配置预设", "Remote config preset"),
                    move || {
                        let cur = ds_rc1
                            .draft
                            .get()
                            .map(|x| x.remote_config)
                            .unwrap_or_default();
                        if REMOTE_CONFIGS.iter().any(|r| r.value == cur) {
                            cur
                        } else {
                            String::new()
                        }
                    },
                    rc_opts,
                    is_busy,
                    move |val| ds_rc2.update(|x| x.remote_config = val),
                );

                let mut rc_fp = FieldProps::with_signal(
                    u.tr("远程配置地址", "Remote config URL"),
                    remote_config_sig,
                );
                rc_fp.placeholder = Some(u.tr(
                    "可选择预设，也可直接输入 URL",
                    "Choose a preset or enter a URL",
                ));
                rc_fp.keyboard_type = KeyboardType::Url;
                rc_fp.disabled = is_busy;
                {
                    let ds_c = ds.clone();
                    rc_fp.on_change = Rc::new(move |val| {
                        remote_config_sig.set(val.clone());
                        ds_c.update(|x| x.remote_config = val);
                    });
                }

                let mut fn_fp =
                    FieldProps::with_signal(u.tr("输出文件名", "Output filename"), filename_sig);
                fn_fp.placeholder =
                    Some(u.tr("返回的订阅文件名", "Output subscription filename"));
                fn_fp.disabled = is_busy;
                {
                    let ds_c = ds.clone();
                    fn_fp.on_change = Rc::new(move |val| {
                        filename_sig.set(val.clone());
                        ds_c.update(|x| x.filename = val);
                    });
                }

                let mut cp_fp = FieldProps::with_signal(
                    u.tr("自定义参数", "Custom parameters"),
                    custom_params_sig,
                );
                cp_fp.placeholder = Some("name=value".to_owned());
                cp_fp.multiline = true;
                cp_fp.disabled = is_busy;
                {
                    let ds_c = ds.clone();
                    cp_fp.on_change = Rc::new(move |text_val| {
                        custom_params_sig.set(text_val.clone());
                        let parsed = text_val
                            .split('\n')
                            .filter_map(|line| {
                                let idx = line.find('=')?;
                                Some(crate::converter_draft::CustomParam {
                                    name: line[..idx].trim().to_owned(),
                                    value: line[idx + 1..].trim().to_owned(),
                                })
                            })
                            .collect();
                        ds_c.update(|x| x.custom_params = parsed);
                    });
                }

                let mut inc_fp = FieldProps::with_signal(
                    u.tr("包含节点", "Include nodes"),
                    include_remarks_sig,
                );
                inc_fp.placeholder = Some(u.tr(
                    "节点名必须包含，支持正则",
                    "Include node names matching a regex",
                ));
                inc_fp.disabled = is_busy;
                {
                    let ds_c = ds.clone();
                    inc_fp.on_change = Rc::new(move |val| {
                        include_remarks_sig.set(val.clone());
                        ds_c.update(|x| x.include_remarks = val);
                    });
                }

                let mut exc_fp = FieldProps::with_signal(
                    u.tr("排除节点", "Exclude nodes"),
                    exclude_remarks_sig,
                );
                exc_fp.placeholder = Some(u.tr(
                    "排除匹配的节点名，支持正则",
                    "Exclude node names matching a regex",
                ));
                exc_fp.disabled = is_busy;
                {
                    let ds_c = ds.clone();
                    exc_fp.on_change = Rc::new(move |val| {
                        exclude_remarks_sig.set(val.clone());
                        ds_c.update(|x| x.exclude_remarks = val);
                    });
                }

                type FlagEntry = (
                    &'static str,
                    &'static str,
                    &'static str,
                    &'static str,
                    &'static str,
                );
                let flag_groups: &[(&str, &str, &[FlagEntry])] = &[
                    (
                        "节点与传输协议",
                        "Nodes and transport",
                        &[
                            (
                                "node_list",
                                "输出为 Node List",
                                "Output as Node List",
                                "只返回节点列表",
                                "Return nodes only",
                            ),
                            (
                                "emoji",
                                "Emoji",
                                "Emoji",
                                "为节点名添加地区 Emoji",
                                "Add region emoji to node names",
                            ),
                            ("append_type", "附加节点类型", "Append node type", "", ""),
                            (
                                "scv",
                                "跳过证书验证",
                                "Skip certificate verification",
                                "",
                                "",
                            ),
                            ("udp", "启用 UDP", "Enable UDP", "", ""),
                            ("tfo", "TCP Fast Open", "TCP Fast Open", "", ""),
                        ],
                    ),
                    (
                        "筛选、排序与规则",
                        "Filtering, sorting and rules",
                        &[
                            ("sort", "排序节点", "Sort nodes", "", ""),
                            ("fdn", "过滤非法节点", "Filter invalid nodes", "", ""),
                            ("expand", "展开规则", "Expand rules", "", ""),
                            ("insert", "插入默认节点", "Insert default nodes", "", ""),
                        ],
                    ),
                    (
                        "客户端兼容字段",
                        "Client compatibility",
                        &[
                            ("surge_doh", "Surge DoH", "Surge DoH", "", ""),
                            ("clash_doh", "Clash DoH", "Clash DoH", "", ""),
                            ("new_name", "Clash 新字段", "New Clash field names", "", ""),
                        ],
                    ),
                ];

                let mut flag_sections = Vec::new();
                for (gzh, group_en, opts) in flag_groups {
                    let mut rows = Vec::with_capacity(opts.len());
                    for (idx, (key, zh, en, dzh, den)) in opts.iter().enumerate() {
                        let key_str = *key;
                        let ds_get = ds.clone();
                        let ds_set = ds.clone();
                        let sub_str = if !dzh.is_empty() {
                            Some(u.t(dzh, den))
                        } else {
                            None
                        };
                        rows.push(check_box(
                            None,
                            u.tr(zh, en),
                            sub_str,
                            move || {
                                ds_get.draft.get().is_some_and(|cur| match key_str {
                                    "node_list" => cur.node_list,
                                    "emoji" => cur.emoji,
                                    "append_type" => cur.append_type,
                                    "scv" => cur.scv,
                                    "udp" => cur.udp,
                                    "tfo" => cur.tfo,
                                    "sort" => cur.sort,
                                    "fdn" => cur.fdn,
                                    "expand" => cur.expand,
                                    "insert" => cur.insert,
                                    "surge_doh" => cur.surge_doh,
                                    "clash_doh" => cur.clash_doh,
                                    "new_name" => cur.new_name,
                                    _ => false,
                                })
                            },
                            is_busy,
                            true,
                            idx + 1 < opts.len(),
                            move |val| {
                                ds_set.update(|cur| match key_str {
                                    "node_list" => cur.node_list = val,
                                    "emoji" => cur.emoji = val,
                                    "append_type" => cur.append_type = val,
                                    "scv" => cur.scv = val,
                                    "udp" => {
                                        cur.udp = val;
                                        cur.need_udp = true;
                                    }
                                    "tfo" => cur.tfo = val,
                                    "sort" => cur.sort = val,
                                    "fdn" => cur.fdn = val,
                                    "expand" => cur.expand = val,
                                    "insert" => cur.insert = val,
                                    "surge_doh" => cur.surge_doh = val,
                                    "clash_doh" => cur.clash_doh = val,
                                    "new_name" => cur.new_name = val,
                                    _ => {}
                                });
                            },
                        ));
                    }
                    flag_sections.push(
                        view()
                            .gap(px(spacing::XS))
                            .child(hint_text(u.tr(gzh, group_en), false))
                            .child(list_surface(None, rows))
                            .into_element(),
                    );
                }

                left_col = left_col
                    .child(card(
                        Some(u.t("后端与远程配置", "Backend and remote configuration")),
                        Some(u.t(
                            "转换请求由目标服务处理，请只使用信任的后端。",
                            "Conversion requests are handled by the selected service. Use a trusted backend.",
                        )),
                        None,
                        false,
                        vec![
                            text_field(back_fp),
                            backend_actions,
                            remote_sel,
                            text_field(rc_fp),
                            text_field(fn_fp),
                            text_field(cp_fp),
                        ],
                    ))
                    .child(card(
                        Some(u.t("过滤", "Filter")),
                        None,
                        None,
                        false,
                        vec![text_field(inc_fp), text_field(exc_fp)],
                    ))
                    .child(
                        view()
                            .gap(px(spacing::SM))
                            .child(section_header(
                                u.tr("输出与定制选项", "Output and customization"),
                                None,
                                None,
                            ))
                            .child(view().gap(px(spacing::MD)).children(flag_sections)),
                    );
            }

            // Right / Result column
            let is_stale = stale.get();
            let lu_now = long_url.get();
            let su_now = short_url.get();
            let mut result_items = Vec::new();
            if is_stale {
                result_items.push(alert_banner(
                    StatusTone::Warning,
                    Some(u.t("参数已变更", "Inputs changed")),
                    u.tr(
                        "输入或选项已改变，以下结果已失效。重新生成后才能复制或导入。",
                        "Inputs or options changed. This result is outdated. Generate again before copying or importing.",
                    ),
                    vec![],
                ));
            }
            if !l.overview {
                let u_b = u.clone();
                let b_fn = build_fn.clone();
                result_items.push(
                    dynamic(move || {
                        let empty_src = source_sub_sig.get().trim().is_empty();
                        let op_now = operation.get();
                        action_button(ActionProps {
                            id: Some("converter-build".to_owned()),
                            label: u_b.tr("生成订阅链接", "Generate subscription URL"),
                            icon: Some(IconName::RefreshCw),
                            kind: ActionKind::Primary,
                            loading: op_now == "build",
                            disabled: !op_now.is_empty() || empty_src,
                            on_press: b_fn.clone(),
                            ..Default::default()
                        })
                    })
                    .into_element(),
                );
            }

            let mut long_fp =
                FieldProps::with_signal(u.tr("定制订阅", "Customized subscription"), long_url_ro);
            long_fp.placeholder = Some(u.tr("生成后显示长链接", "Generated long URL"));
            long_fp.multiline = true;
            long_fp.disabled = true;
            long_fp.on_change = Rc::new(|_| {});

            let u_cl1 = u.clone();
            let lu_copy = lu_now.clone();
            let copy_long_btn = action_button(ActionProps {
                id: None,
                label: u.tr("复制长链", "Copy long URL"),
                icon: Some(IconName::Copy),
                kind: ActionKind::Secondary,
                small: true,
                disabled: lu_now.is_empty() || is_stale,
                on_press: Rc::new(move || {
                    let _ = set_clipboard(lu_copy.clone());
                    u_cl1
                        .client
                        .push_notice(u_cl1.tr("长链接已复制", "Long URL copied"));
                }),
                ..Default::default()
            });

            let short_btn = action_button(ActionProps {
                id: None,
                label: u.tr("生成短链", "Generate short URL"),
                icon: Some(IconName::Link),
                kind: ActionKind::Secondary,
                small: true,
                loading: operation.get() == "short",
                disabled: is_busy || lu_now.is_empty() || is_stale,
                on_press: shorten_fn.clone(),
                ..Default::default()
            });

            let mut short_fp = FieldProps::with_signal(u.tr("订阅短链", "Short URL"), short_url_ro);
            short_fp.placeholder = Some(u.tr("生成后显示短链接", "Generated short URL"));
            short_fp.disabled = true;
            short_fp.on_change = Rc::new(|_| {});

            result_items.push(text_field(long_fp));
            result_items.push(action_row(vec![copy_long_btn, short_btn]));
            result_items.push(text_field(short_fp));

            if !su_now.is_empty() {
                let u_cl2 = u.clone();
                let su_copy = su_now.clone();
                result_items.push(action_button(ActionProps {
                    id: None,
                    label: u.tr("复制短链接", "Copy short URL"),
                    icon: Some(IconName::Copy),
                    kind: ActionKind::Secondary,
                    disabled: is_stale,
                    on_press: Rc::new(move || {
                        let _ = set_clipboard(su_copy.clone());
                        u_cl2
                            .client
                            .push_notice(u_cl2.tr("短链接已复制", "Short URL copied"));
                    }),
                    ..Default::default()
                }));
            }

            let c_clash = u.client.clone();
            let clash_target = if !su_now.is_empty() {
                su_now
            } else {
                lu_now.clone()
            };
            result_items.push(action_button(ActionProps {
                id: None,
                label: u.tr("一键导入 Clash", "Import into Clash"),
                icon: Some(IconName::ExternalLink),
                kind: ActionKind::Secondary,
                disabled: is_busy || lu_now.is_empty() || is_stale,
                on_press: Rc::new(move || {
                    c_clash.open_external_url(&format!(
                        "clash://install-config?url={}",
                        encode_uri_component(&clash_target)
                    ));
                }),
                ..Default::default()
            }));

            let mut parse_fp = FieldProps::with_signal(u.tr("转换地址", "Conversion URL"), parse_url);
            parse_fp.placeholder = Some("https://…/sub?target=clash&url=…".to_owned());
            parse_fp.multiline = true;
            parse_fp.disabled = is_busy;

            let mut sapi_fp = FieldProps::with_signal(
                u.tr("短链服务", "Short URL service"),
                short_url_api_sig,
            );
            sapi_fp.keyboard_type = KeyboardType::Url;
            sapi_fp.disabled = is_busy;
            {
                let ds_c = ds.clone();
                sapi_fp.on_change = Rc::new(move |val| {
                    short_url_api_sig.set(val.clone());
                    ds_c.update(|x| x.short_url_api = val);
                });
            }

            let mut capi_fp = FieldProps::with_signal(
                u.tr("配置上传服务", "Config upload service"),
                config_upload_api_sig,
            );
            capi_fp.keyboard_type = KeyboardType::Url;
            capi_fp.disabled = is_busy;
            {
                let ds_c = ds.clone();
                capi_fp.on_change = Rc::new(move |val| {
                    config_upload_api_sig.set(val.clone());
                    ds_c.update(|x| x.config_upload_api = val);
                });
            }

            let mut up_fp =
                FieldProps::with_signal(u.tr("远程配置内容", "Remote config content"), upload_text);
            up_fp.placeholder = Some(u.tr(
                "粘贴 subconverter INI 配置",
                "Paste a subconverter INI configuration",
            ));
            up_fp.multiline = true;
            up_fp.disabled = is_busy;
            {
                let ue = upload_edits.clone();
                up_fp.on_change = Rc::new(move |val| {
                    ue.set(ue.get() + 1);
                    upload_text.set(val);
                });
            }

            let mut right_col = view()
                .min_w_0()
                .gap(px(spacing::SECTION))
                .child(card(
                    Some(u.t("生成结果", "Generated result")),
                    Some(u.t(
                        "访问时会将订阅地址发送给转换服务",
                        "Opening the link sends subscription URLs to the conversion service",
                    )),
                    None,
                    false,
                    result_items,
                ))
                .child(card(
                    Some(u.t("从长链或短链解析", "Parse a long or short URL")),
                    None,
                    None,
                    false,
                    vec![
                        text_field(parse_fp),
                        action_button(ActionProps {
                            id: None,
                            label: u.tr("解析并载入", "Parse and load"),
                            icon: Some(IconName::Download),
                            kind: ActionKind::Secondary,
                            loading: operation.get() == "parse",
                            disabled: is_busy || parse_url.get().trim().is_empty(),
                            on_press: parse_fn.clone(),
                            ..Default::default()
                        }),
                    ],
                ))
                .child(card(
                    Some(u.t("辅助服务", "Supporting services")),
                    Some(u.t(
                        "配置与短链内容会发送至所填写的服务，请谨慎选择。",
                        "Content is sent to the configured upload and short URL services. Choose them carefully.",
                    )),
                    None,
                    false,
                    vec![
                        text_field(sapi_fp),
                        text_field(capi_fp),
                        text_field(up_fp),
                        action_button(ActionProps {
                            id: None,
                            label: u.tr("上传并使用配置", "Upload and use configuration"),
                            icon: Some(IconName::FileUp),
                            kind: ActionKind::Secondary,
                            loading: operation.get() == "upload",
                            disabled: is_busy || upload_text.get().trim().is_empty(),
                            on_press: upload_fn.clone(),
                            ..Default::default()
                        }),
                    ],
                ));
            if l.overview {
                right_col = right_col.flex_grow(0.92);
            } else {
                right_col = right_col.w_full();
            }

            let mut grid = view().w_full().items_start();
            if l.overview {
                grid = grid.flex_row().gap(px(l.gap));
            } else {
                grid = grid.flex_col().gap(px(spacing::SECTION));
            }
            body.child(grid.child(left_col).child(right_col))
        }))
        .into_element()
}

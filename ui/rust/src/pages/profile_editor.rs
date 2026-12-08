use std::cell::Cell;
use std::rc::Rc;

use nsh_base::editor::{
    Editor, EditorApi, EditorCommand, EditorSearch, EditorSearchResult, editor,
};
use nsh_core::prelude::*;
use serde_json::json;

use crate::draft::DraftEdits;
use crate::ui::context::{
    ConfirmationOptions, ask_confirmation, current_route_owner, use_app, use_layout, use_lifetime,
};
use crate::ui::controls::{
    ActionKind, ActionProps, FieldProps, IconBtnProps, action_button, action_row, icon_button,
    text_field,
};
use crate::ui::icons::IconName;
use crate::ui::page_error::page_error;
use crate::ui::surface::{FinishKind, alert_banner, apply_finish, badge, hint_text, spinner_view};
use crate::ui::tokens::{Palette, StatusTone, font_xs, radius_card, spacing};
use crate::yaml_summary::summarize_yaml;

pub fn profile_editor_page() -> AnyElement {
    let ui = use_app();
    let _layout = use_layout();
    let profile_id = ui.query();
    let alive = use_lifetime();
    let edits = Rc::new(std::cell::RefCell::new(DraftEdits::new()));

    let text_sig = signal(String::new());
    let original = signal(String::new());
    let baseline = signal(0u64);
    let loaded = signal(false);
    let operation = signal(String::new());
    let error = signal(String::new());
    let wrap = signal(true);
    let finding = signal(false);
    let query = signal(String::new());
    let matches = signal(EditorSearchResult::default());
    let ed_ref = component_ref::<Editor>();
    let load_gen = Rc::new(Cell::new(0u64));

    let dirty = computed(move || loaded.get() && text_sig.get() != original.get());

    // Register unsaved guard on route owner.
    let owner = current_route_owner();
    let ui_guard = ui.clone();
    let guard_reg = ui.before_leave_async(
        owner.clone(),
        Rc::new(move || {
            let ug = ui_guard.clone();
            Box::pin(async move {
                let op = operation.get();
                if !op.is_empty() && op != "load" {
                    return false;
                }
                if !dirty.get() {
                    return true;
                }
                let accepted = ask_confirmation(
                    &ug,
                    ug.tr("丢弃未保存的修改？", "Discard unsaved changes?"),
                    ConfirmationOptions {
                        action_label: ug.tr("丢弃修改", "Discard changes"),
                        cancel_label: Some(ug.tr("继续编辑", "Keep editing")),
                        description: None,
                        destructive: true,
                    },
                )
                .await;
                if accepted {
                    text_sig.set(original.get());
                }
                accepted
            })
        }),
    );
    cleanup(move || guard_reg.unregister());

    let load_fn: Rc<dyn Fn()> = {
        let ui_l = ui.clone();
        let pid = profile_id.clone();
        let al = alive.clone();
        let ed = edits.clone();
        let lg = load_gen.clone();
        Rc::new(move || {
            if !operation.get_untracked().is_empty() {
                return;
            }
            let Some(st) = ui_l.client.state() else {
                return;
            };
            let generation = lg.get() + 1;
            lg.set(generation);
            let rev = st.config_revision;
            batch(|| {
                operation.set("load".to_owned());
                error.set(String::new());
            });
            let ui_run = ui_l.clone();
            let pid_run = pid.clone();
            let al_run = al.clone();
            let ed_run = ed.clone();
            let lg_run = lg.clone();
            ui_l.client.spawn_task(async move {
                let value: Option<String> = ui_run
                    .client
                    .run_typed("profiles.read", json!({ "profileId": pid_run }), None)
                    .await;
                if !al_run.get() || lg_run.get() != generation {
                    return;
                }
                let Some(raw) = value else {
                    batch(|| {
                        operation.set(String::new());
                        let err = ui_run.client.error_text();
                        error.set(if err.is_empty() {
                            ui_run.tr(
                                "读取配置失败，请重试。",
                                "Unable to read the profile. Retry.",
                            )
                        } else {
                            err
                        });
                    });
                    return;
                };
                let normalized = raw.replace("\r\n", "\n").replace('\r', "\n");
                ed_run.borrow_mut().edit();
                batch(|| {
                    operation.set(String::new());
                    text_sig.set(normalized.clone());
                    original.set(normalized);
                    baseline.set(rev);
                    loaded.set(true);
                });
            });
        })
    };

    let save_fn: Rc<dyn Fn()> = {
        let ui_s = ui.clone();
        let pid = profile_id.clone();
        let al = alive.clone();
        let ed = edits.clone();
        Rc::new(move || {
            let content = text_sig.get_untracked();
            let base_rev = baseline.get_untracked();
            let has_conflict = loaded.get_untracked()
                && ui_s
                    .client
                    .state()
                    .is_some_and(|s| base_rev != s.config_revision);
            if !operation.get_untracked().is_empty()
                || !loaded.get_untracked()
                || has_conflict
                || content.trim().is_empty()
            {
                return;
            }
            batch(|| {
                operation.set("save".to_owned());
                error.set(String::new());
            });
            let ticket = ed.borrow().ticket();
            let ui_run = ui_s.clone();
            let pid_run = pid.clone();
            let al_run = al.clone();
            let ed_run = ed.clone();
            ui_s.client.spawn_task(async move {
                let res = ui_run
                    .client
                    .run_raw(
                        "profiles.save",
                        json!({
                            "profileId": pid_run,
                            "content": content,
                            "expectedRevision": base_rev,
                        }),
                        Some(ui_run.tr("配置已保存", "Profile saved")),
                    )
                    .await;
                if !al_run.get() {
                    return;
                }
                if res.is_none() {
                    batch(|| {
                        operation.set(String::new());
                        let err = ui_run.client.error_text();
                        error.set(if err.is_empty() {
                            ui_run.tr("保存失败，请重试。", "Unable to save the profile. Retry.")
                        } else {
                            err
                        });
                    });
                    return;
                }
                let unchanged = ed_run.borrow().unchanged_since(ticket);
                batch(|| {
                    operation.set(String::new());
                    if unchanged {
                        original.set(content);
                        if let Some(st) = ui_run.client.state() {
                            baseline.set(st.config_revision);
                        }
                    }
                });
                if unchanged && !ui_run.client.has_warning() {
                    ui_run.back();
                }
            });
        })
    };

    let validate_fn: Rc<dyn Fn()> = {
        let ui_v = ui.clone();
        let al = alive.clone();
        Rc::new(move || {
            let content = text_sig.get_untracked();
            if !operation.get_untracked().is_empty()
                || !loaded.get_untracked()
                || content.trim().is_empty()
            {
                return;
            }
            batch(|| {
                operation.set("validate".to_owned());
                error.set(String::new());
            });
            let ui_run = ui_v.clone();
            let al_run = al.clone();
            ui_v.client.spawn_task(async move {
                let res = ui_run
                    .client
                    .run_raw(
                        "profiles.validate",
                        json!({ "content": content }),
                        Some(ui_run.tr("配置校验通过", "Configuration is valid")),
                    )
                    .await;
                if !al_run.get() {
                    return;
                }
                batch(|| {
                    operation.set(String::new());
                    if res.is_none() {
                        error.set(ui_run.client.error_text());
                    }
                });
            });
        })
    };

    let reload_fn: Rc<dyn Fn()> = {
        let ui_r = ui.clone();
        let al = alive.clone();
        let lf = load_fn.clone();
        Rc::new(move || {
            if !operation.get_untracked().is_empty() {
                return;
            }
            if !dirty.get_untracked() {
                lf();
                return;
            }
            let ug = ui_r.clone();
            let al_r = al.clone();
            let lf_r = lf.clone();
            ui_r.client.spawn_task(async move {
                let ok = ask_confirmation(
                    &ug,
                    ug.tr("重新载入配置？", "Reload the profile?"),
                    ConfirmationOptions {
                        action_label: ug.tr("丢弃并载入", "Discard and reload"),
                        cancel_label: None,
                        description: Some(ug.tr(
                            "当前未保存的修改会被替换。",
                            "This replaces your unsaved changes.",
                        )),
                        destructive: true,
                    },
                )
                .await;
                if ok && al_r.get() {
                    lf_r();
                }
            });
        })
    };

    let toggle_find: Rc<dyn Fn()> = Rc::new(move || {
        finding.update(|v| *v = !*v);
    });

    // Shortcuts scoped to this route owner when active
    {
        let sf = save_fn.clone();
        let tf = toggle_find.clone();
        let rf = reload_fn.clone();
        let ui_k = ui.clone();
        let r_owner = owner.clone();
        on_key("mod+s", move |_| {
            if ui_k.route() == r_owner {
                sf();
            }
        });
        let ui_k2 = ui.clone();
        let r_owner2 = owner.clone();
        on_key("mod+f", move |_| {
            if ui_k2.route() == r_owner2 && loaded.get_untracked() {
                tf();
            }
        });
        let ui_k3 = ui.clone();
        let r_owner3 = owner;
        on_key("mod+shift+r", move |_| {
            if ui_k3.route() == r_owner3 {
                rf();
            }
        });
    }

    // Trigger initial read
    load_fn();

    let pid_err = profile_id.clone();
    let pid_name = profile_id.clone();
    let pid_foot = profile_id;
    let load_mid = load_fn.clone();
    let edits_hdr = edits.clone();
    let ui_hdr = ui.clone();
    let ui_mid = ui.clone();
    let ui_foot = ui.clone();

    view()
        .test_id("profile-editor-page")
        .flex_1()
        .min_h_0()
        .child(dynamic(move || {
            let u = ui_hdr.clone();
            let is_busy = !operation.get().is_empty();
            let is_loaded = loaded.get();
            let is_dirty = dirty.get();
            let is_wrap = wrap.get();
            let is_finding = finding.get();
            let text_now = text_sig.get();
            let err_now = error.get();
            let m_now = matches.get();
            let name = u
                .client
                .state()
                .and_then(|s| s.profiles.into_iter().find(|p| p.id == pid_name))
                .map(|p| p.name)
                .unwrap_or_default();
            let conflict = is_loaded
                && u.client
                    .state()
                    .is_some_and(|s| baseline.get() != s.config_revision);

            let top_row = view()
                .flex_row()
                .items_center()
                .gap(px(12.0))
                .child(
                    text(name)
                        .selectable(true)
                        .number_of_lines(2)
                        .flex_1()
                        .min_w_0()
                        .text_size(px(16.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(Palette::TEXT),
                )
                .child(badge(
                    None,
                    if is_dirty {
                        u.tr("未保存", "Unsaved")
                    } else {
                        "YAML".to_owned()
                    },
                    Some(if is_dirty {
                        StatusTone::Warning
                    } else {
                        StatusTone::Neutral
                    }),
                    false,
                    false,
                ));

            let ed_reset = edits_hdr.clone();
            let tf_btn = toggle_find.clone();
            let val_btn = validate_fn.clone();
            let save_btn = save_fn.clone();

            let toolbar = view()
                .flex_row()
                .flex_wrap()
                .items_center()
                .justify_between()
                .gap(px(8.0))
                .child(action_row(vec![
                    icon_button(IconBtnProps {
                        id: Some("editor-find".to_owned()),
                        icon: IconName::Search,
                        label: u.tr("查找", "Find"),
                        large: false,
                        loading: false,
                        disabled: !is_loaded,
                        on_press: tf_btn,
                    }),
                    action_button(ActionProps {
                        id: Some("editor-wrap".to_owned()),
                        label: u.tr("自动换行", "Wrap lines"),
                        kind: ActionKind::Secondary,
                        small: true,
                        on_press: Rc::new(move || wrap.update(|w| *w = !*w)),
                        ..Default::default()
                    }),
                    action_button(ActionProps {
                        id: Some("reset-profile".to_owned()),
                        label: u.tr("还原", "Reset"),
                        kind: ActionKind::Ghost,
                        small: true,
                        disabled: is_busy || !is_dirty,
                        on_press: Rc::new(move || {
                            ed_reset.borrow_mut().edit();
                            batch(|| {
                                text_sig.set(original.get_untracked());
                                error.set(String::new());
                            });
                        }),
                        ..Default::default()
                    }),
                ]))
                .child(action_row(vec![
                    action_button(ActionProps {
                        id: Some("validate-profile".to_owned()),
                        label: u.tr("校验", "Validate"),
                        icon: Some(IconName::Check),
                        kind: ActionKind::Secondary,
                        small: true,
                        loading: operation.get() == "validate",
                        disabled: !is_loaded || is_busy || text_now.trim().is_empty(),
                        on_press: val_btn,
                        ..Default::default()
                    }),
                    action_button(ActionProps {
                        id: Some("save-profile".to_owned()),
                        label: u.tr("保存", "Save"),
                        icon: Some(IconName::Save),
                        kind: ActionKind::Primary,
                        small: true,
                        loading: operation.get() == "save",
                        disabled: !is_loaded || is_busy || conflict || text_now.trim().is_empty(),
                        on_press: save_btn,
                        ..Default::default()
                    }),
                ]));

            let mut hdr = view()
                .p(px(16.0))
                .gap(px(12.0))
                .child(top_row)
                .child(toolbar);

            if is_finding {
                let mut fp =
                    FieldProps::with_signal(u.tr("查找配置内容", "Find in profile"), query);
                fp.id = Some("editor-search".to_owned());
                fp.auto_focus = true;
                fp.leading_icon = Some(IconName::Search);
                fp.clearable = true;
                fp.return_key_type = ReturnKeyType::Search;
                let ed_next_sub = ed_ref;
                fp.on_submit = Some(Rc::new(move || {
                    if !query.get_untracked().is_empty()
                        && let Some(api) = ed_next_sub.api::<EditorApi>()
                    {
                        api.run(EditorCommand::FindNext);
                    }
                }));

                let ed_prev = ed_ref;
                let ed_next = ed_ref;
                let tf_close = toggle_find.clone();
                let no_matches = query.get().is_empty() || m_now.count == 0;
                hdr = hdr.child(text_field(fp)).child(action_row(vec![
                    action_button(ActionProps {
                        id: Some("editor-find-previous".to_owned()),
                        label: u.tr("上一个", "Previous"),
                        kind: ActionKind::Secondary,
                        small: true,
                        disabled: no_matches,
                        on_press: Rc::new(move || {
                            if let Some(api) = ed_prev.api::<EditorApi>() {
                                api.run(EditorCommand::FindPrevious);
                            }
                        }),
                        ..Default::default()
                    }),
                    action_button(ActionProps {
                        id: Some("editor-find-next".to_owned()),
                        label: u.tr("下一个", "Next"),
                        kind: ActionKind::Secondary,
                        small: true,
                        disabled: no_matches,
                        on_press: Rc::new(move || {
                            if let Some(api) = ed_next.api::<EditorApi>() {
                                api.run(EditorCommand::FindNext);
                            }
                        }),
                        ..Default::default()
                    }),
                    text(format!("{} {}", m_now.count, u.tr("处匹配", "matches")))
                        .text_size(px(13.0))
                        .line_height(px(20.0))
                        .tabular_nums()
                        .text_color(Palette::MUTED)
                        .into_element(),
                    icon_button(IconBtnProps {
                        id: None,
                        icon: IconName::X,
                        label: u.tr("关闭查找", "Close find"),
                        large: false,
                        loading: false,
                        disabled: false,
                        on_press: tf_close,
                    }),
                ]));
            }

            if conflict {
                let rel = reload_fn.clone();
                hdr = hdr
                    .child(alert_banner(
                        StatusTone::Warning,
                        Some(u.t("配置已变更", "Configuration changed")),
                        u.tr(
                            "配置已在其他操作中变更，请重新载入后保存。",
                            "Configuration changed elsewhere. Reload before saving.",
                        ),
                        vec![],
                    ))
                    .child(action_row(vec![action_button(ActionProps {
                        id: Some("reload-profile".to_owned()),
                        label: u.tr("重新载入", "Reload"),
                        kind: ActionKind::Secondary,
                        small: true,
                        disabled: is_busy,
                        on_press: rel,
                        ..Default::default()
                    })]));
            }

            if !err_now.is_empty() {
                hdr = hdr.child(scroll().max_h(px(104.0)).child(page_error(
                    Some(&format!("profile-editor-error-{pid_err}")),
                    err_now,
                    true,
                )));
            }

            let _ = is_wrap;
            hdr
        }))
        .child(dynamic(move || {
            let u = ui_mid.clone();
            if !loaded.get() {
                let mut empty_box = view()
                    .flex_1()
                    .items_center()
                    .justify_center()
                    .gap(px(16.0));
                if operation.get() == "load" {
                    empty_box = empty_box
                        .child(spinner_view(24.0, Palette::ACCENT))
                        .child(hint_text(u.tr("正在读取配置…", "Reading profile…"), false));
                } else {
                    let lf = load_mid.clone();
                    empty_box = empty_box.child(action_button(ActionProps {
                        id: Some("retry-profile-read".to_owned()),
                        label: u.tr("重新读取", "Retry reading"),
                        kind: ActionKind::Secondary,
                        on_press: lf,
                        ..Default::default()
                    }));
                }
                return empty_box.into_element();
            }

            let ed_chg = edits.clone();
            let mut ed_el = editor()
                .test_id("profile-yaml-editor")
                .component_ref(&ed_ref)
                .accessibility_label(u.tr("YAML 配置编辑器", "YAML profile editor"))
                .value(move || Some(text_sig.get().into()))
                .language(Some("yaml".into()))
                .tab_size(Some(2))
                .soft_wrap(move || wrap.get())
                .read_only(move || !operation.get().is_empty())
                .search(move || {
                    let q = query.get();
                    if finding.get() && !q.is_empty() {
                        Some(EditorSearch::new(q))
                    } else {
                        None
                    }
                })
                .on_change(move |val: &SharedString| {
                    ed_chg.borrow_mut().edit();
                    batch(|| {
                        text_sig.set(val.to_string());
                        error.set(String::new());
                    });
                })
                .on_search_change(move |res: &EditorSearchResult| {
                    matches.set(res.clone());
                })
                .flex_1()
                .min_h_0()
                .mx(px(16.0))
                .rounded(px(radius_card()))
                .border_curve(BorderCurve::Continuous)
                .border_1()
                .border_color(Palette::BORDER)
                .bg(Palette::PANEL);
            ed_el = apply_finish(ed_el, FinishKind::Card);
            ed_el.into_element()
        }))
        .child(dynamic(move || {
            let u = ui_foot.clone();
            let st_txt = text_sig.get();
            let stats = summarize_yaml(&st_txt);
            let name = u
                .client
                .state()
                .and_then(|s| s.profiles.into_iter().find(|p| p.id == pid_foot))
                .map(|p| p.name)
                .unwrap_or_default();
            let file_label = if name.is_empty() {
                "config.yaml · UTF-8".to_owned()
            } else {
                format!("{name}.yaml · UTF-8")
            };
            view()
                .mt(px(8.0))
                .px(px(16.0))
                .py(px(8.0))
                .border_t_1()
                .border_color(Palette::LINE)
                .bg(Palette::INSET)
                .flex_row()
                .items_center()
                .justify_between()
                .gap(px(spacing::SM))
                .child(
                    text(file_label)
                        .text_size(px(font_xs()))
                        .line_height(px(18.0))
                        .text_color(Palette::MUTED),
                )
                .child(
                    text(format!(
                        "{} {} · {} {} · YAML",
                        stats.lines,
                        u.tr("行", "lines"),
                        stats.characters,
                        u.tr("字符", "characters")
                    ))
                    .text_size(px(font_xs()))
                    .line_height(px(18.0))
                    .tabular_nums()
                    .text_color(Palette::MUTED),
                )
        }))
        .into_element()
}

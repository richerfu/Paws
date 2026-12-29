use std::cell::Cell;
use std::rc::Rc;

use nsh_base::editor::{
    Editor, EditorApi, EditorCommand, EditorSearch, EditorSearchResult, editor,
};
use nsh_core::prelude::*;
use serde_json::json;

use crate::draft::DraftEdits;
use crate::model::DomainName;
use crate::ui::context::{
    ConfirmationOptions, ask_confirmation, current_route_owner, use_app, use_lifetime,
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
            if !ui_l.client.domains().has_untracked(&[DomainName::Config]) {
                return;
            }
            let generation = lg.get() + 1;
            lg.set(generation);
            let rev = ui_l.client.config_revision_untracked();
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
                let res = ui_run
                    .client
                    .send("profiles.read", json!({ "profileId": pid_run }))
                    .await;
                if !al_run.get() || lg_run.get() != generation {
                    return;
                }
                let raw = match res {
                    Ok(val) => match serde_json::from_value::<String>(val) {
                        Ok(s) => s,
                        Err(e) => {
                            batch(|| {
                                operation.set(String::new());
                                error.set(format!("Invalid response payload: {e}"));
                            });
                            return;
                        }
                    },
                    Err(err) => {
                        batch(|| {
                            operation.set(String::new());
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
                    }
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
                && ui_s.client.domains().has_untracked(&[DomainName::Config])
                && base_rev != ui_s.client.config_revision_untracked();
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
                let warn_before = ui_run.client.warning_seq();
                let res = ui_run
                    .client
                    .send(
                        "profiles.save",
                        json!({
                            "profileId": pid_run,
                            "content": content,
                            "expectedRevision": base_rev,
                        }),
                    )
                    .await;
                if !al_run.get() {
                    return;
                }
                if let Err(err) = res {
                    batch(|| {
                        operation.set(String::new());
                        error.set(if err.is_empty() {
                            ui_run.tr("保存失败，请重试。", "Unable to save the profile. Retry.")
                        } else {
                            err
                        });
                    });
                    return;
                }
                let warn_unchanged = ui_run.client.warning_seq() == warn_before;
                if warn_unchanged {
                    ui_run
                        .client
                        .push_notice(ui_run.tr("配置已保存", "Profile saved"));
                }
                let unchanged = ed_run.borrow().unchanged_since(ticket);
                batch(|| {
                    operation.set(String::new());
                    if unchanged {
                        original.set(content);
                        if ui_run.client.domains().has_untracked(&[DomainName::Config]) {
                            baseline.set(ui_run.client.config_revision_untracked());
                        }
                    }
                });
                if unchanged && warn_unchanged {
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
                    .send("profiles.validate", json!({ "content": content }))
                    .await;
                if !al_run.get() {
                    return;
                }
                batch(|| {
                    operation.set(String::new());
                    match res {
                        Ok(_) => {
                            ui_run
                                .client
                                .push_notice(ui_run.tr("配置校验通过", "Configuration is valid"));
                        }
                        Err(err) => {
                            error.set(err);
                        }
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

    let is_empty_text = computed(move || text_sig.with(|t| t.trim().is_empty()));
    let pid_name = profile_id.clone();
    let profile_name_memo = computed({
        let c = ui.client.clone();
        move || {
            c.with_profiles(|p| {
                p.and_then(|d| {
                    d.profiles
                        .iter()
                        .find(|x| x.id == pid_name)
                        .map(|x| x.name.clone())
                })
                .unwrap_or_default()
            })
        }
    });
    let conflict_memo = computed({
        let c = ui.client.clone();
        move || {
            loaded.get()
                && c.domains().has(&[DomainName::Config])
                && baseline.get() != c.config_revision()
        }
    });

    let pid_err = profile_id;
    let load_mid = load_fn.clone();
    let edits_hdr = edits.clone();
    let ui_hdr = ui.clone();
    let ui_find = ui.clone();
    let ui_mid = ui.clone();
    let ui_foot = ui.clone();

    let tf_find = toggle_find.clone();
    let find_bar = when(
        move || finding.get(),
        move || {
            let u = ui_find.clone();
            let mut fp = FieldProps::with_signal(u.tr("查找配置内容", "Find in profile"), query);
            fp.id = Some("editor-search".to_owned());
            fp.auto_focus = true;
            fp.leading_icon = Some(IconName::Search);
            fp.clearable = true;
            fp.return_key_type = ReturnKeyType::Search;
            let ed_next_sub = ed_ref;
            fp.on_submit = Some(Rc::new(move || {
                if !query.with_untracked(String::is_empty)
                    && let Some(api) = ed_next_sub.api::<EditorApi>()
                {
                    api.run(EditorCommand::FindNext);
                }
            }));

            let u_acts = u.clone();
            let tf_close = tf_find.clone();
            let match_bar = dynamic(move || {
                let m_now = matches.get();
                let no_matches = query.with(String::is_empty) || m_now.count == 0;
                let ed_prev = ed_ref;
                let ed_next = ed_ref;
                action_row(vec![
                    action_button(ActionProps {
                        id: Some("editor-find-previous".to_owned()),
                        label: u_acts.tr("上一个", "Previous"),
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
                        label: u_acts.tr("下一个", "Next"),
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
                    text(format!(
                        "{} {}",
                        m_now.count,
                        u_acts.tr("处匹配", "matches")
                    ))
                    .text_size(px(13.0))
                    .line_height(px(20.0))
                    .tabular_nums()
                    .text_color(Palette::MUTED)
                    .into_element(),
                    icon_button(IconBtnProps {
                        id: None,
                        icon: IconName::X,
                        label: u_acts.tr("关闭查找", "Close find"),
                        large: false,
                        loading: false,
                        disabled: false,
                        on_press: tf_close.clone(),
                    }),
                ])
            });

            view()
                .px(px(16.0))
                .pb(px(12.0))
                .gap(px(10.0))
                .child(text_field(fp))
                .child(match_bar)
        },
    );

    let header_bar = dynamic(move || {
        let u = ui_hdr.clone();
        let op_now = operation.get();
        let is_busy = !op_now.is_empty();
        let is_loaded = loaded.get();
        let is_dirty = dirty.get();
        let is_empty = is_empty_text.get();
        let err_now = error.get();
        let name = profile_name_memo.get();
        let conflict = conflict_memo.get();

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
                    icon: wrap.get().then_some(IconName::Check),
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
                    loading: op_now == "validate",
                    disabled: !is_loaded || is_busy || is_empty,
                    on_press: val_btn,
                    ..Default::default()
                }),
                action_button(ActionProps {
                    id: Some("save-profile".to_owned()),
                    label: u.tr("保存", "Save"),
                    icon: Some(IconName::Save),
                    kind: ActionKind::Primary,
                    small: true,
                    loading: op_now == "save",
                    disabled: !is_loaded || is_busy || conflict || is_empty,
                    on_press: save_btn,
                    ..Default::default()
                }),
            ]));

        let editing = keyboard_height().0 > 0.0;
        let mut hdr = view()
            .px(px(16.0))
            .pt(px(if editing { spacing::XS } else { spacing::LG }))
            .pb(px(if editing { spacing::SM } else { spacing::MD }))
            .gap(px(spacing::MD))
            .children((!editing).then_some(top_row))
            .children((!editing || !finding.get()).then_some(toolbar));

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

        hdr
    });

    let footer_bar = view()
        .test_id("editor-status")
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
            text(move || {
                let name = profile_name_memo.get();
                if name.is_empty() {
                    "config.yaml · UTF-8".to_owned()
                } else {
                    format!("{name}.yaml · UTF-8")
                }
            })
            .min_w_0()
            .flex_shrink(1.0)
            .number_of_lines(1)
            .text_size(px(font_xs()))
            .line_height(px(18.0))
            .text_color(Palette::MUTED),
        )
        .child(
            text(move || {
                text_sig.with(|st_txt| {
                    let stats = summarize_yaml(st_txt);
                    format!(
                        "{} {} · {} {} · YAML",
                        stats.lines,
                        ui_foot.tr("行", "lines"),
                        stats.characters,
                        ui_foot.tr("字符", "characters")
                    )
                })
            })
            .text_size(px(font_xs()))
            .line_height(px(18.0))
            .tabular_nums()
            .text_color(Palette::MUTED),
        );

    view()
        .test_id("profile-editor-page")
        .flex_1()
        .min_h_0()
        .pb(move || px((keyboard_height().0 - safe_area().bottom.0).max(0.0)))
        .child(scroll().max_h(percentage(0.40)).child(header_bar))
        .child(find_bar)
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
        .child(footer_bar)
        .into_element()
}

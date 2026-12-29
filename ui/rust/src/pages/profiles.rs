use std::cell::Cell;
use std::rc::Rc;
use std::time::{SystemTime, UNIX_EPOCH};

use nsh_core::element::Reactive;
use nsh_core::prelude::*;
use serde_json::{Value, json};

use crate::locale::{bytes_u64, timestamp};
use crate::model::{DomainName, ImportedFile, Profile, QrPayload, SubscriptionUserInfo};
use crate::query::matches_profile;
use crate::ui::context::{
    AppContext, ConfirmationOptions, Page, ask_confirmation, confirm_action, copy_text,
    current_route_owner, use_app, use_draft_guard, use_layout, use_lifetime, use_view_state,
};
use crate::ui::controls::{
    ActionKind, ActionProps, DialogProps, FieldProps, IconBtnProps, ObjectCommand, action_button,
    action_row, choice_tile, dialog_modal, icon_button, item_menu_state, object_menu, search_field,
    sheet_with_footer, text_field,
};
use crate::ui::icons::{IconName, icon};
use crate::ui::page_error::page_error;
use crate::ui::surface::{
    FinishKind, apply_finish, badge, detail_row, empty_state, focus_ring, form_footer, hint_text,
    list_surface, meter_bar, or_rule, section_header, separator, spinner_view,
};
use crate::ui::tokens::{
    Palette, StatusTone, control_row, font_note, font_sm, radius_card, radius_lg, spacing,
};

#[derive(Clone, PartialEq)]
struct EditingProfile {
    id: String,
    revision: u64,
}

struct ProfilesViewState {
    query: Signal<String>,
    selected: Signal<String>,
}

fn now_ms() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs_f64() * 1000.0)
        .unwrap_or(0.0)
}

fn parse_expiry_ms(raw: &str) -> Option<f64> {
    let trimmed = raw.trim();
    if let Ok(num) = trimmed.parse::<f64>()
        && num.is_finite()
    {
        return Some(if num > 1e14 {
            num / 1e3
        } else if num > 1e11 {
            num
        } else {
            num * 1000.0
        });
    }
    if trimmed.len() >= 10 {
        let bytes = trimmed.as_bytes();
        if bytes.get(4) == Some(&b'-') && bytes.get(7) == Some(&b'-') {
            let year: i64 = trimmed[0..4].parse().ok()?;
            let month: i64 = trimmed[5..7].parse().ok()?;
            let day: i64 = trimmed[8..10].parse().ok()?;
            let (hour, min, sec) = if trimmed.len() >= 19
                && matches!(bytes.get(10), Some(b'T' | b' '))
                && bytes.get(13) == Some(&b':')
                && bytes.get(16) == Some(&b':')
            {
                (
                    trimmed[11..13].parse::<i64>().unwrap_or(0),
                    trimmed[14..16].parse::<i64>().unwrap_or(0),
                    trimmed[17..19].parse::<i64>().unwrap_or(0),
                )
            } else {
                (0, 0, 0)
            };
            let mut y = year;
            let m = if month <= 2 {
                y -= 1;
                month + 9
            } else {
                month - 3
            };
            let era = y.div_euclid(400);
            let yoe = y - era * 400;
            let doy = (153 * m + 2) / 5 + day - 1;
            let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
            let days = era * 146_097 + doe - 719_468;
            let secs = days * 86_400 + hour * 3_600 + min * 60 + sec;
            return Some((secs as f64) * 1000.0);
        }
    }
    None
}

fn remaining_days_label(expire_at: Option<&str>, ui: &AppContext) -> String {
    let Some(raw) = expire_at else {
        return String::new();
    };
    let Some(ms) = parse_expiry_ms(raw) else {
        return String::new();
    };
    let diff_days = ((ms - now_ms()) / 86_400_000.0).ceil() as i64;
    if diff_days <= 0 {
        ui.tr("已过期", "Expired")
    } else {
        ui.tr(
            &format!("剩余 {diff_days} 天"),
            &format!("{diff_days}d left"),
        )
    }
}

fn format_expiry(expire_at: &str, ui: &AppContext) -> String {
    let full = timestamp(Some(expire_at));
    let date_only = if full.len() >= 10 {
        full[..10].to_owned()
    } else {
        full
    };
    let remain = remaining_days_label(Some(expire_at), ui);
    if remain.is_empty() {
        date_only
    } else {
        format!("{date_only} · {remain}")
    }
}

fn subscription_usage(
    ui: &AppContext,
    info: &SubscriptionUserInfo,
    id: &str,
) -> (String, Option<AnyElement>) {
    let used = info.upload_bytes.saturating_add(info.download_bytes);
    let Some(total) = info.total_bytes.filter(|&limit| limit > 0) else {
        // Providers may omit the quota or report zero for an unmetered plan.
        return (bytes_u64(used), None);
    };
    let pct = 100.0 * used as f64 / total as f64;
    let usage = format!("{} / {}", bytes_u64(used), bytes_u64(total));
    let label = format!("{} {usage}", ui.t("已用流量", "Data used"));
    (usage, Some(meter_bar(id, label, pct.min(100.0) as f32)))
}

fn is_profile_refreshing(pending: &[(String, Value)], profile: &Profile) -> bool {
    pending.iter().any(|(cmd, payload)| {
        (cmd == "profiles.refresh"
            && payload.get("profileId").and_then(Value::as_str) == Some(profile.id.as_str()))
            || (cmd == "profiles.refreshAll" && profile.subscription_url.is_some())
    })
}

fn feature_action_card(
    id: Option<&str>,
    ic: IconName,
    title: impl Into<String>,
    subtitle: impl Into<String>,
    disabled: bool,
    on_press: Rc<dyn Fn()>,
) -> AnyElement {
    let t_str = title.into();
    let s_str = subtitle.into();
    let desktop = is_desktop();
    let box_sz = if desktop { 36.0 } else { 44.0 };
    let ic_sz = if desktop { 18.0 } else { 22.0 };

    let mut row = nsh_base::button()
        .focus_visible(focus_ring)
        .accessibility_label(t_str.clone())
        .disabled(disabled)
        .flex_row()
        .items_center()
        .gap(px(spacing::MD))
        .px(px(spacing::LG))
        .py(px(14.0))
        .rounded(px(radius_card()))
        .border_curve(BorderCurve::Continuous)
        .border_1()
        .border_color(Palette::BORDER)
        .bg(Palette::PANEL)
        .opacity(if disabled { 0.45 } else { 1.0 })
        .on_press(move || {
            if !disabled {
                on_press();
            }
        })
        .child(
            view()
                .w(px(box_sz))
                .h(px(box_sz))
                .rounded(px(radius_lg()))
                .border_curve(BorderCurve::Continuous)
                .border_1()
                .border_color(Palette::LINE)
                .bg(Palette::INSET)
                .items_center()
                .justify_center()
                .flex_shrink_0()
                .child(icon(ic, ic_sz, Palette::TEXT)),
        )
        .child(
            view()
                .flex_1()
                .min_w_0()
                .gap(px(2.0))
                .child(
                    text(t_str)
                        .number_of_lines(1)
                        .text_size(px(font_sm()))
                        .line_height(px(20.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(Palette::TEXT),
                )
                .child(
                    text(s_str)
                        .number_of_lines(2)
                        .text_size(px(font_note()))
                        .line_height(px(18.0))
                        .text_color(Palette::MUTED),
                ),
        )
        .child(icon(IconName::ChevronRight, 16.0, Palette::FAINT));
    if !disabled {
        row = row
            .hover(|s| s.bg(Palette::hover()))
            .active(|s| s.bg(Palette::SOFT));
    }
    if let Some(tid) = id {
        row = row.test_id(tid);
    }
    apply_finish(row, FinishKind::Card).into_element()
}

fn export_choice(
    id: Option<&str>,
    ic: IconName,
    label: impl Into<String>,
    disabled: bool,
    last: bool,
    on_press: Rc<dyn Fn()>,
) -> AnyElement {
    let lbl = label.into();
    let mut row = nsh_base::button()
        .focus_visible(focus_ring)
        .accessibility_label(lbl.clone())
        .disabled(disabled)
        .min_h(px(control_row()))
        .py(px(spacing::SM))
        .px(px(spacing::MD))
        .flex_row()
        .items_center()
        .gap(px(10.0))
        .bg(Palette::PANEL)
        .opacity(if disabled { 0.5 } else { 1.0 })
        .on_press(move || {
            if !disabled {
                on_press();
            }
        })
        .child(icon(ic, 16.0, Palette::TEXT))
        .child(
            text(lbl)
                .text_size(px(14.0))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(Palette::TEXT),
        );
    if !disabled {
        row = row
            .hover(|s| s.bg(Palette::SOFT))
            .active(|s| s.bg(Palette::SOFT));
    }
    if let Some(tid) = id {
        row = row.test_id(tid);
    }
    if last {
        row.into_element()
    } else {
        view().child(row).child(separator()).into_element()
    }
}

#[allow(clippy::too_many_arguments)]
fn profile_row_view(
    menu_open: Signal<bool>,
    ui: &AppContext,
    profile: Profile,
    ready: bool,
    refreshing: bool,
    selected: bool,
    compact: bool,
    detail: bool,
    on_details: Rc<dyn Fn()>,
    on_action: Rc<dyn Fn(&'static str, String)>,
    on_edit: Rc<dyn Fn(Profile)>,
    on_export: Rc<dyn Fn(Profile)>,
    on_error: Rc<dyn Fn(String)>,
) -> AnyElement {
    let highlighted = !detail && if compact { selected } else { profile.active };
    let has_err = profile
        .last_refresh_error
        .as_deref()
        .is_some_and(|e| !e.is_empty());

    let updated = {
        let base = if refreshing {
            ui.tr("正在更新", "Updating")
        } else if has_err {
            ui.tr("更新失败", "Update failed")
        } else if profile.last_refresh_at.is_some() || profile.updated_at.is_some() {
            timestamp(
                profile
                    .last_refresh_at
                    .as_deref()
                    .or(profile.updated_at.as_deref()),
            )
        } else {
            ui.tr("尚未更新", "Not updated")
        };
        if refreshing || has_err {
            base
        } else {
            let remain = remaining_days_label(
                profile
                    .subscription_user_info
                    .as_ref()
                    .and_then(|u| u.expire_at.as_deref()),
                ui,
            );
            if remain.is_empty() {
                base
            } else {
                format!("{base} · {remain}")
            }
        }
    };

    let id_prefix = if detail { "detail-" } else { "" };
    let locked = !ready;
    let mut cmds = Vec::new();

    if let Some(ref err_str) = profile.last_refresh_error
        && !err_str.is_empty()
    {
        let err_c = err_str.clone();
        let oe = on_error;
        cmds.push(ObjectCommand {
            id: "profile-refresh-error".to_owned(),
            label: ui.tr("更新错误…", "Update error…"),
            icon: Some(IconName::TriangleAlert),
            danger: false,
            disabled: Reactive::Static(locked),
            run: Rc::new(move || oe(err_c.clone())),
        });
    }
    if !profile.active {
        let oa = on_action.clone();
        let pid = profile.id.clone();
        cmds.push(ObjectCommand {
            id: format!("profile-activate-{id_prefix}{}", profile.id),
            label: ui.tr("设为当前订阅", "Use this subscription"),
            icon: Some(IconName::CircleCheck),
            danger: false,
            disabled: Reactive::Static(locked),
            run: Rc::new(move || oa("profiles.activate", pid.clone())),
        });
    }
    if profile.subscription_url.is_some() {
        let oe = on_edit;
        let p_c = profile.clone();
        cmds.push(ObjectCommand {
            id: format!("edit-subscription-{id_prefix}{}", profile.id),
            label: ui.tr("编辑订阅…", "Edit subscription…"),
            icon: Some(IconName::FilePenLine),
            danger: false,
            disabled: Reactive::Static(locked),
            run: Rc::new(move || oe(p_c.clone())),
        });
    }
    {
        let ue = ui.clone();
        let pid = profile.id.clone();
        cmds.push(ObjectCommand {
            id: format!("edit-yaml-{id_prefix}{}", profile.id),
            label: ui.tr("编辑 YAML…", "Edit YAML…"),
            icon: Some(IconName::FilePenLine),
            danger: false,
            disabled: Reactive::Static(locked),
            run: Rc::new(move || ue.edit_profile(&pid)),
        });
    }
    {
        let oex = on_export;
        let p_c = profile.clone();
        cmds.push(ObjectCommand {
            id: format!("profile-export-{id_prefix}{}", profile.id),
            label: ui.tr("导出…", "Export…"),
            icon: Some(IconName::Download),
            danger: false,
            disabled: Reactive::Static(locked),
            run: Rc::new(move || oex(p_c.clone())),
        });
    }
    if profile.subscription_url.is_some() {
        let oa = on_action.clone();
        let pid = profile.id.clone();
        cmds.push(ObjectCommand {
            id: format!("refresh-profile-{id_prefix}{}", profile.id),
            label: ui.tr("更新订阅", "Update subscription"),
            icon: Some(IconName::RefreshCw),
            danger: false,
            disabled: Reactive::Static(locked || ui.client.pending() > 0 || refreshing),
            run: Rc::new(move || oa("profiles.refresh", pid.clone())),
        });
    }
    if profile.has_backup {
        let uc = ui.clone();
        let oa = on_action.clone();
        let pid = profile.id.clone();
        let pname = profile.name.clone();
        let is_act = profile.active;
        cmds.push(ObjectCommand {
            id: format!("restore-profile-{id_prefix}{}", profile.id),
            label: ui.tr("恢复上次备份…", "Restore previous backup…"),
            icon: Some(IconName::History),
            danger: false,
            disabled: Reactive::Static(locked),
            run: Rc::new(move || {
                let oa_r = oa.clone();
                let pid_r = pid.clone();
                let desc = uc.tr(
                    &format!(
                        "仅替换“{pname}”。{}",
                        if is_act {
                            "这是当前订阅，可能重新连接 VPN。"
                        } else {
                            "不影响当前连接。"
                        }
                    ),
                    &format!(
                        "Replace only “{pname}”. {}",
                        if is_act {
                            "This is the active subscription; VPN may reconnect."
                        } else {
                            "The active connection is unaffected."
                        }
                    ),
                );
                confirm_action(
                    uc.clone(),
                    uc.tr(
                        &format!("恢复“{pname}”的备份？"),
                        &format!("Restore “{pname}”?"),
                    ),
                    ConfirmationOptions {
                        action_label: uc.tr("恢复并覆盖", "Restore and replace"),
                        cancel_label: None,
                        description: Some(desc),
                        destructive: false,
                    },
                    move || oa_r("profiles.restore", pid_r.clone()),
                );
            }),
        });
    }
    {
        let uc = ui.clone();
        let oa = on_action;
        let pid = profile.id.clone();
        let pname = profile.name.clone();
        let is_act = profile.active;
        cmds.push(ObjectCommand {
            id: format!("delete-profile-{id_prefix}{}", profile.id),
            label: ui.tr("删除…", "Delete…"),
            icon: Some(IconName::Trash2),
            danger: true,
            disabled: Reactive::Static(locked),
            run: Rc::new(move || {
                let oa_d = oa.clone();
                let pid_d = pid.clone();
                let desc = if is_act {
                    uc.tr(
                        "删除当前订阅会影响正在使用它的连接；不会删除其他订阅。",
                        "Deleting the active subscription affects its connection. Other subscriptions are kept.",
                    )
                } else {
                    uc.tr(
                        "仅删除此订阅及其本地副本，其他订阅保持不变。",
                        "Delete only this subscription and its local copies. Other subscriptions are kept.",
                    )
                };
                confirm_action(
                    uc.clone(),
                    uc.tr(&format!("删除“{pname}”？"), &format!("Delete “{pname}”?")),
                    ConfirmationOptions {
                        action_label: uc.tr("删除订阅", "Delete subscription"),
                        cancel_label: None,
                        description: Some(desc),
                        destructive: true,
                    },
                    move || oa_d("profiles.delete", pid_d.clone()),
                );
            }),
        });
    }

    let box_sz = if is_desktop() { 32.0 } else { 38.0 };
    let icon_sz = if is_desktop() { 16.0 } else { 18.0 };
    let line_h = if is_desktop() { 16.0 } else { 18.0 };

    let mut title_row = view()
        .flex_row()
        .gap(px(spacing::SM))
        .items_center()
        .min_w_0()
        .child(
            text(profile.name.clone())
                .flex_shrink(1.0)
                .min_w_0()
                .number_of_lines(1)
                .text_size(px(font_sm()))
                .line_height(px(20.0))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(Palette::TEXT),
        );
    if profile.active {
        title_row = title_row.child(badge(
            None,
            ui.tr("当前", "Current"),
            Some(StatusTone::Brand),
            false,
            false,
        ));
    }

    let mut meta_col = view()
        .flex_1()
        .min_w_0()
        .gap(px(4.0))
        .child(title_row)
        .child(
            text(updated)
                .number_of_lines(1)
                .text_size(px(font_note()))
                .line_height(px(line_h))
                .tabular_nums()
                .text_color(if has_err {
                    Palette::DANGER
                } else {
                    Palette::MUTED
                }),
        );

    if !detail && let Some(info) = &profile.subscription_user_info {
        let (usage, meter) = subscription_usage(ui, info, &format!("profile-usage-{}", profile.id));
        let label = if meter.is_some() {
            usage
        } else {
            format!("{} {usage}", ui.t("已用", "Used"))
        };
        meta_col = meta_col.children(meter).child(
            text(label)
                .number_of_lines(2)
                .text_size(px(font_note()))
                .line_height(px(line_h))
                .tabular_nums()
                .text_color(Palette::MUTED),
        );
    }

    let icon_box = view()
        .w(px(box_sz))
        .h(px(box_sz))
        .rounded(px(radius_lg()))
        .border_curve(BorderCurve::Continuous)
        .border_1()
        .border_color(Palette::LINE)
        .bg(if highlighted {
            Palette::PANEL
        } else {
            Palette::INSET
        })
        .items_center()
        .justify_center()
        .flex_shrink_0()
        .self_start()
        .mt(px(2.0))
        .child(if refreshing {
            spinner_view(18.0, Palette::MUTED)
        } else {
            icon(
                if profile.active {
                    IconName::Check
                } else {
                    IconName::Rss
                },
                icon_sz,
                if profile.active {
                    Palette::ACCENT
                } else {
                    Palette::MUTED
                },
            )
        });

    let left_body = if detail {
        view()
            .test_id(&format!("profile-summary-{id_prefix}{}", profile.id))
            .flex_1()
            .min_w_0()
            .px(px(if compact { spacing::SM } else { spacing::LG }))
            .py(px(14.0))
            .flex_row()
            .items_center()
            .gap(px(if compact { spacing::SM } else { spacing::MD }))
            .child(icon_box)
            .child(meta_col)
            .into_element()
    } else {
        nsh_base::button()
            .focus_visible(focus_ring)
            .selected(highlighted)
            .test_id(&format!("open-profile-{id_prefix}{}", profile.id))
            .accessibility_label(profile.name.clone())
            .flex_1()
            .min_w_0()
            .px(px(if compact { spacing::SM } else { spacing::LG }))
            .py(px(14.0))
            .flex_row()
            .items_center()
            .gap(px(if compact { spacing::SM } else { spacing::MD }))
            .hover(move |s| {
                s.bg(if highlighted {
                    Palette::accent_fill()
                } else {
                    Palette::hover()
                })
            })
            .active(|s| s.bg(Palette::SOFT))
            .on_press(move || on_details())
            .child(icon_box)
            .child(meta_col)
            .into_element()
    };

    let menu_btn = object_menu(
        Some(&format!("profile-menu-{id_prefix}{}", profile.id)),
        ui.tr("订阅操作", "Subscription actions"),
        cmds,
        false,
        menu_open,
    );

    let mut card_box = view()
        .flex_row()
        .items_center()
        .pr(px(spacing::SM))
        .rounded(px(radius_card()))
        .border_curve(BorderCurve::Continuous)
        .border_1()
        .border_color(Palette::BORDER)
        .overflow_hidden()
        .bg(if highlighted {
            Palette::accent_fill()
        } else {
            Palette::PANEL
        })
        .child(left_body)
        .child(menu_btn);
    if !detail {
        card_box = card_box.mb(px(spacing::MD));
    }
    apply_finish(card_box, FinishKind::Card).into_element()
}

pub fn profiles_page() -> AnyElement {
    profiles_view(None)
}

pub fn profile_detail_page() -> AnyElement {
    let q = use_app().query();
    profiles_view(if q.is_empty() { None } else { Some(q) })
}

fn profiles_view(profile_id_arg: Option<String>) -> AnyElement {
    let ui = use_app();
    let layout = use_layout();
    let alive = use_lifetime();
    let owner = current_route_owner();

    let saved = use_view_state(&ui, "profiles.collection", || ProfilesViewState {
        query: signal(String::new()),
        selected: signal(String::new()),
    });
    if let Some(ref pid) = profile_id_arg {
        saved.selected.set(pid.clone());
    }
    let query = saved.query;

    let name_sig = signal(String::new());
    let input_sig = signal(String::new());
    let open = signal(false);
    let busy = signal(false);
    let import_op = signal(String::new());
    let import_error = signal(String::new());
    let editing: Signal<Option<EditingProfile>> = signal(None);
    let edit_name = signal(String::new());
    let edit_url = signal(String::new());
    let initial_edit = signal((String::new(), String::new()));
    let exporting: Signal<Option<Profile>> = signal(None);
    let qr: Signal<Option<QrPayload>> = signal(None);
    let refresh_error = signal(String::new());

    let active_intent: Rc<Cell<Option<u64>>> = Rc::new(Cell::new(None));
    let dialog_gen: Rc<Cell<u64>> = Rc::new(Cell::new(0));

    let cancel_import: Rc<dyn Fn()> = {
        let u = ui.clone();
        let ai = active_intent.clone();
        Rc::new(move || {
            if let Some(cur) = ai.take() {
                let c = u.client.clone();
                let c_s = u.client.clone();
                c_s.spawn_task(async move {
                    let _ = c
                        .run("profiles.cancelImport", json!({ "intentId": cur }))
                        .await;
                });
            }
            batch(|| {
                busy.set(false);
                import_op.set(String::new());
            });
        })
    };
    {
        let ci = cancel_import.clone();
        cleanup(move || ci());
    }

    let import_dirty = move || {
        open.get_untracked()
            && (!name_sig.get_untracked().is_empty() || !input_sig.get_untracked().is_empty())
    };
    let import_discard = move || {
        batch(|| {
            name_sig.set(String::new());
            input_sig.set(String::new());
            import_error.set(String::new());
        });
    };
    use_draft_guard(import_dirty, import_discard, || false);

    let close_import: Rc<dyn Fn()> = {
        let u_ci = ui.clone();
        let dg = dialog_gen.clone();
        let ci = cancel_import;
        Rc::new(move || {
            let u_r = u_ci.clone();
            let dg_r = dg.clone();
            let ci_r = ci.clone();
            u_ci.client.spawn_task(async move {
                if import_dirty() {
                    let ok = ask_confirmation(
                        &u_r,
                        u_r.tr("放弃未保存的修改？", "Discard unsaved changes?"),
                        ConfirmationOptions {
                            action_label: u_r.tr("放弃修改", "Discard changes"),
                            cancel_label: Some(u_r.tr("继续编辑", "Keep editing")),
                            description: None,
                            destructive: true,
                        },
                    )
                    .await;
                    if !ok {
                        return;
                    }
                    import_discard();
                }
                dg_r.set(dg_r.get() + 1);
                batch(|| {
                    open.set(false);
                    import_error.set(String::new());
                });
                ci_r();
            });
        })
    };

    let edit_dirty = move || {
        if editing.get_untracked().is_none() {
            return false;
        }
        let (in_n, in_u) = initial_edit.get_untracked();
        edit_name.get_untracked() != in_n || edit_url.get_untracked() != in_u
    };
    let edit_discard = move || editing.set(None);
    let c_edit_busy = ui.client.clone();
    use_draft_guard(edit_dirty, edit_discard, move || {
        c_edit_busy.is_pending("profiles.subscription")
    });

    let close_edit: Rc<dyn Fn()> = {
        let u_ce = ui.clone();
        Rc::new(move || {
            let u_r = u_ce.clone();
            u_ce.client.spawn_task(async move {
                if u_r.client.is_pending("profiles.subscription") {
                    return;
                }
                if edit_dirty() {
                    let ok = ask_confirmation(
                        &u_r,
                        u_r.tr("放弃未保存的修改？", "Discard unsaved changes?"),
                        ConfirmationOptions {
                            action_label: u_r.tr("放弃修改", "Discard changes"),
                            cancel_label: Some(u_r.tr("继续编辑", "Keep editing")),
                            description: None,
                            destructive: true,
                        },
                    )
                    .await;
                    if !ok {
                        return;
                    }
                }
                editing.set(None);
            });
        })
    };

    // Respond to header add button intent
    {
        let u_eff = ui.clone();
        let ow = owner;
        effect(move || {
            let id = u_eff.import_intent.get();
            if u_eff.route() != ow {
                return;
            }
            untracked(|| {
                if u_eff.consume_import_intent(id) {
                    batch(|| {
                        import_error.set(String::new());
                        open.set(true);
                    });
                }
            });
        });
    }

    let profile_action: Rc<dyn Fn(&'static str, String)> = {
        let u = ui.clone();
        Rc::new(move |cmd, profile_id| {
            if cmd == "profiles.refresh"
                && (u.client.pending() > 0
                    || !u
                        .client
                        .domains()
                        .ready_for_command(&[DomainName::Config, DomainName::Profiles]))
            {
                return;
            }
            let pname = u
                .client
                .profiles_live()
                .into_iter()
                .find(|p| p.id == profile_id)
                .map(|p| p.name)
                .unwrap_or_else(|| profile_id.clone());
            let msg = match cmd {
                "profiles.activate" => u.tr(
                    &format!("配置 {pname} 已启用"),
                    &format!("Profile {pname} activated"),
                ),
                "profiles.refresh" => u.tr(
                    &format!("订阅 {pname} 已刷新"),
                    &format!("Subscription {pname} refreshed"),
                ),
                "profiles.delete" => u.tr(
                    &format!("配置 {pname} 已删除"),
                    &format!("Profile {pname} deleted"),
                ),
                _ => u.tr(
                    &format!("配置 {pname} 已恢复备份"),
                    &format!("Profile {pname} backup restored"),
                ),
            };
            let c = u.client.clone();
            u.client.spawn_task(async move {
                let _ = c
                    .run_raw(cmd, json!({ "profileId": profile_id }), Some(msg))
                    .await;
            });
        })
    };

    let perform_import: Rc<dyn Fn(&'static str, Value)> = {
        let u = ui.clone();
        let al = alive.clone();
        let ai = active_intent.clone();
        Rc::new(move |cmd, mut payload| {
            let token = u.client.next_import_intent();
            ai.set(Some(token));
            if let Some(obj) = payload.as_object_mut() {
                obj.insert("intentId".to_owned(), json!(token));
            }
            batch(|| {
                busy.set(true);
                import_error.set(String::new());
            });
            let u_run = u.clone();
            let al_run = al.clone();
            let ai_run = ai.clone();
            u.client.spawn_task(async move {
                let res = u_run.client.send(cmd, payload).await;
                if al_run.get() && ai_run.get() == Some(token) {
                    match res {
                        Ok(_) => {
                            let ok_msg =
                                u_run.tr("订阅已导入并启用", "Subscription imported and activated");
                            batch(|| {
                                open.set(false);
                                name_sig.set(String::new());
                                input_sig.set(String::new());
                                import_error.set(String::new());
                                u_run.client.push_notice(ok_msg);
                            });
                        }
                        Err(e) => import_error.set(e),
                    }
                    ai_run.set(None);
                    batch(|| {
                        busy.set(false);
                        import_op.set(String::new());
                    });
                }
            });
        })
    };

    let import_content: Rc<dyn Fn()> = {
        let pi = perform_import.clone();
        Rc::new(move || {
            let url_trim = input_sig.get_untracked().trim().to_owned();
            if busy.get_untracked() || url_trim.is_empty() {
                return;
            }
            import_op.set("url".to_owned());
            let name_trim = name_sig.get_untracked().trim().to_owned();
            let payload = if name_trim.is_empty() {
                json!({ "url": url_trim })
            } else {
                json!({ "name": name_trim, "url": url_trim })
            };
            pi("profiles.importUrl", payload);
        })
    };

    let pick_file: Rc<dyn Fn()> = {
        let u = ui.clone();
        let al = alive.clone();
        let dg = dialog_gen.clone();
        let pi = perform_import.clone();
        Rc::new(move || {
            let gen_id = dg.get();
            batch(|| {
                busy.set(true);
                import_op.set("file".to_owned());
                import_error.set(String::new());
            });
            let u_r = u.clone();
            let al_r = al.clone();
            let dg_r = dg.clone();
            let pi_r = pi.clone();
            u.client.spawn_task(async move {
                let res = u_r.client.send("platform.importFile", json!({})).await;
                if !al_r.get() || !open.get_untracked() || dg_r.get() != gen_id {
                    return;
                }
                match res {
                    Ok(val) if val.is_null() => {
                        batch(|| {
                            busy.set(false);
                            import_op.set(String::new());
                        });
                    }
                    Ok(val) => match serde_json::from_value::<ImportedFile>(val) {
                        Ok(f) => {
                            busy.set(false);
                            pi_r(
                                "profiles.importContent",
                                json!({ "name": f.name, "content": f.content }),
                            );
                        }
                        Err(e) => {
                            batch(|| {
                                busy.set(false);
                                import_op.set(String::new());
                                import_error.set(format!("Invalid response payload: {e}"));
                            });
                        }
                    },
                    Err(e) => {
                        batch(|| {
                            busy.set(false);
                            import_op.set(String::new());
                            import_error.set(e);
                        });
                    }
                }
            });
        })
    };

    let scan_qr: Rc<dyn Fn()> = {
        let u = ui.clone();
        let al = alive.clone();
        let dg = dialog_gen;
        let pi = perform_import;
        Rc::new(move || {
            let gen_id = dg.get();
            batch(|| {
                busy.set(true);
                import_op.set("scan".to_owned());
                import_error.set(String::new());
            });
            let u_r = u.clone();
            let al_r = al.clone();
            let dg_r = dg.clone();
            let pi_r = pi.clone();
            u.client.spawn_task(async move {
                let raw_res = u_r.client.send("platform.scan", json!({})).await;
                if !al_r.get() || !open.get_untracked() || dg_r.get() != gen_id {
                    return;
                }
                let payload = match raw_res {
                    Ok(val) if val.is_null() => {
                        batch(|| {
                            busy.set(false);
                            import_op.set(String::new());
                        });
                        return;
                    }
                    Ok(val) => match serde_json::from_value::<String>(val) {
                        Ok(s) if !s.is_empty() => s,
                        Ok(_) => {
                            batch(|| {
                                busy.set(false);
                                import_op.set(String::new());
                            });
                            return;
                        }
                        Err(e) => {
                            batch(|| {
                                busy.set(false);
                                import_op.set(String::new());
                                import_error.set(format!("Invalid response payload: {e}"));
                            });
                            return;
                        }
                    },
                    Err(e) => {
                        batch(|| {
                            busy.set(false);
                            import_op.set(String::new());
                            import_error.set(e);
                        });
                        return;
                    }
                };
                #[derive(serde::Deserialize)]
                struct ParsedScan {
                    url: String,
                    name: Option<String>,
                }
                let parsed_res = u_r
                    .client
                    .send("profiles.parseScan", json!({ "payload": payload }))
                    .await;
                if !al_r.get() || !open.get_untracked() || dg_r.get() != gen_id {
                    return;
                }
                match parsed_res {
                    Ok(val) => match serde_json::from_value::<ParsedScan>(val) {
                        Ok(p) => {
                            busy.set(false);
                            let final_name = p.name.filter(|s| !s.is_empty()).or_else(|| {
                                let t = name_sig.get_untracked().trim().to_owned();
                                (!t.is_empty()).then_some(t)
                            });
                            let body = match final_name {
                                Some(n) => json!({ "url": p.url, "name": n }),
                                None => json!({ "url": p.url }),
                            };
                            pi_r("profiles.importUrl", body);
                        }
                        Err(e) => {
                            batch(|| {
                                busy.set(false);
                                import_op.set(String::new());
                                import_error.set(format!("Invalid response payload: {e}"));
                            });
                        }
                    },
                    Err(e) => {
                        batch(|| {
                            busy.set(false);
                            import_op.set(String::new());
                            import_error.set(e);
                        });
                    }
                }
            });
        })
    };

    let open_edit: Rc<dyn Fn(Profile)> = {
        let u = ui.clone();
        Rc::new(move |p| {
            let rev = u.client.config_revision_untracked();
            let url = p.subscription_url.unwrap_or_default();
            batch(|| {
                editing.set(Some(EditingProfile {
                    id: p.id,
                    revision: rev,
                }));
                edit_name.set(p.name.clone());
                edit_url.set(url.clone());
                initial_edit.set((p.name, url));
            });
        })
    };

    let save_subscription: Rc<dyn Fn()> = {
        let u = ui.clone();
        let al = alive.clone();
        Rc::new(move || {
            let Some(target) = editing.get_untracked() else {
                return;
            };
            let cur_rev = u.client.config_revision_untracked();
            let ready = !edit_name.get_untracked().trim().is_empty()
                && u.client.pending() == 0
                && u.client
                    .domains()
                    .ready_for_command(&[DomainName::Config, DomainName::Profiles])
                && target.revision == cur_rev;
            if !ready {
                return;
            }
            let u_r = u.clone();
            let al_r = al.clone();
            let payload = json!({
                "profileId": target.id,
                "name": edit_name.get_untracked(),
                "url": edit_url.get_untracked(),
                "expectedRevision": target.revision,
            });
            let msg = u_r.tr("订阅信息已保存", "Subscription details saved");
            u.client.spawn_task(async move {
                let res = u_r
                    .client
                    .run_raw("profiles.subscription", payload, Some(msg))
                    .await;
                if al_r.get() && editing.get_untracked() == Some(target) && res.is_some() {
                    editing.set(None);
                }
            });
        })
    };

    let export_yaml: Rc<dyn Fn()> = {
        let u = ui.clone();
        let al = alive.clone();
        Rc::new(move || {
            let Some(target) = exporting.get_untracked() else {
                return;
            };
            let u_r = u.clone();
            let al_r = al.clone();
            let pid = target.id.clone();
            let pname = target.name.clone();
            u.client.spawn_task(async move {
                let content: Option<String> = u_r
                    .client
                    .run_typed("profiles.read", json!({ "profileId": pid }), None)
                    .await;
                if al_r.get()
                    && exporting.get_untracked().is_some_and(|e| e.id == pid)
                    && let Some(c) = content
                {
                    let msg = u_r.tr(&format!("{pname} 已导出"), &format!("{pname} exported"));
                    let _ = u_r
                        .client
                        .run_raw(
                            "platform.export",
                            json!({ "name": format!("{pname}.yaml"), "content": c }),
                            Some(msg),
                        )
                        .await;
                }
            });
        })
    };

    let generate_qr: Rc<dyn Fn()> = {
        let u = ui.clone();
        let al = alive;
        Rc::new(move || {
            let Some(target) = exporting.get_untracked() else {
                return;
            };
            let u_r = u.clone();
            let al_r = al.clone();
            let pid = target.id.clone();
            let sub_url = target.subscription_url.clone().filter(|s| !s.is_empty());
            u.client.spawn_task(async move {
                let qr_text = match sub_url {
                    Some(url) => Some(url),
                    None => {
                        u_r.client
                            .run_typed::<String>("profiles.read", json!({ "profileId": pid }), None)
                            .await
                    }
                };
                let Some(t) = qr_text.filter(|s| !s.is_empty()) else {
                    return;
                };
                if !al_r.get() || exporting.get_untracked().is_none_or(|e| e.id != pid) {
                    return;
                }
                let res: Option<QrPayload> = u_r
                    .client
                    .run_typed("platform.qr", json!({ "text": t }), None)
                    .await;
                if al_r.get() && exporting.get_untracked().is_some_and(|e| e.id == pid) {
                    qr.set(res);
                }
            });
        })
    };

    let profiles_memo = computed({
        let c = ui.client.clone();
        move || c.with_profiles(|d| d.map(|x| x.profiles.clone()).unwrap_or_default())
    });
    let filtered_profiles_memo = computed(move || {
        let q = query.get();
        profiles_memo.with(|all| {
            all.iter()
                .filter(|p| matches_profile(p, &q))
                .cloned()
                .collect::<Vec<_>>()
        })
    });
    let commands_ready = computed({
        let c = ui.client.clone();
        move || {
            c.domains()
                .ready_for_command(&[DomainName::Config, DomainName::Profiles])
        }
    });
    let pending = computed({
        let c = ui.client.clone();
        move || c.pending_requests()
    });
    let selection = saved.selected;
    let selected_id = computed(move || {
        let id = selection.get();
        if !id.is_empty() || !layout.get().master_detail {
            return id;
        }
        profiles_memo.with(|all| {
            all.iter()
                .find(|p| p.active)
                .or_else(|| all.first())
                .map(|p| p.id.clone())
                .unwrap_or_default()
        })
    });
    let has_id_arg = profile_id_arg.is_some();
    let ws_structure = computed({
        let u = ui.clone();
        move || {
            let l = layout.get();
            let split =
                l.master_detail && (has_id_arg || profiles_memo.with(|all| !all.is_empty()));
            (
                split,
                l.inset.to_bits(),
                l.collection.to_bits(),
                l.gap.to_bits(),
                u.chinese.get(),
                dark(),
            )
        }
    });

    // Keep profiles-search persistently mounted while profile cards and details update independently.
    let main_view = {
        let ui_main = ui.clone();
        let act_fn = profile_action;
        let edit_fn = open_edit;
        let sel_state = saved;
        dynamic(move || {
            let (master_detail, inset_bits, collection_bits, gap_bits, _zh, _is_dark) =
                ws_structure.get();
            let inset = f32::from_bits(inset_bits);
            let collection_w = f32::from_bits(collection_bits);
            let gap = f32::from_bits(gap_bits);

            untracked(|| {
                let u = ui_main.clone();
                let mut ws = view()
                    .flex_1()
                    .min_h_0()
                    .flex_row()
                    .gap(px(if master_detail { gap } else { 0.0 }));

                let show_collection = !(has_id_arg && !master_detail);
                if show_collection {
                    let mut col_box = view().test_id("profiles-collection").min_w_0().min_h_0();
                    if master_detail {
                        col_box = col_box.w(px(collection_w + inset));
                    } else {
                        col_box = col_box.flex_1();
                    }

                    let search_box = view()
                        .pl(px(inset))
                        .pr(px(if master_detail { 0.0 } else { inset }))
                        .pt(px(spacing::LG))
                        .pb(px(spacing::MD))
                        .child(search_field(
                            Some("profiles-search"),
                            Some(u.t("搜索订阅", "Search subscriptions")),
                            query,
                            u.tr("名称、地址、当前或备份", "Name, URL, current or backup"),
                            false,
                            None,
                        ));

                    let u_list = u.clone();
                    let sel_list = sel_state.clone();
                    let act_list = act_fn.clone();
                    let edit_list = edit_fn.clone();
                    // Empty state and quick actions share the list's scroll owner.
                    // Only mounted cells subscribe to row data, never the entire collection.
                    let keys = computed(move || {
                        let mut keys = filtered_profiles_memo.with(|all| {
                            all.iter()
                                .map(|p| format!("profile:{}", p.id))
                                .collect::<Vec<_>>()
                        });
                        if keys.is_empty() {
                            keys.push("empty".to_owned());
                        } else if !master_detail && query.with(String::is_empty) {
                            keys.push("actions".to_owned());
                        }
                        keys
                    });
                    let list_scroll = list(
                        move || keys.with(Vec::len),
                        move |pos| {
                            let u = u_list.clone();
                            let sel_list = sel_list.clone();
                            let act_list = act_list.clone();
                            let edit_list = edit_list.clone();
                            let row = computed(move || {
                                filtered_profiles_memo.with(|all| all.get(pos.index()).cloned())
                            });
                            let menu_open = item_menu_state(move || {
                                row.with(|p| p.as_ref().map(|x| x.id.clone()))
                            });
                            let is_selected = computed(move || {
                                master_detail
                                    && row.with(|p| {
                                        p.as_ref()
                                            .is_some_and(|x| selected_id.with(|id| id == &x.id))
                                    })
                            });
                            dynamic(move || {
                                let mut scroll_inner = view()
                                    .w_full()
                                    .pl(px(inset))
                                    .pr(px(if master_detail { 0.0 } else { inset }));
                                if let Some(ref p) = row.get() {
                                    let sel_s = sel_list.clone();
                                    let pid_sel = p.id.clone();
                                    let u_sel = u.clone();
                                    return scroll_inner
                                        .child(profile_row_view(
                                            menu_open,
                                            &u,
                                            p.clone(),
                                            commands_ready.get(),
                                            pending.with(|reqs| is_profile_refreshing(reqs, p)),
                                            is_selected.get(),
                                            master_detail,
                                            false,
                                            Rc::new(move || {
                                                sel_s.selected.set(pid_sel.clone());
                                                if !has_id_arg && !master_detail {
                                                    u_sel.navigate(
                                                        Page::ProfileDetail,
                                                        Some(&pid_sel),
                                                    );
                                                }
                                            }),
                                            act_list.clone(),
                                            edit_list.clone(),
                                            Rc::new(move |prof| {
                                                batch(|| {
                                                    exporting.set(Some(prof));
                                                    qr.set(None);
                                                });
                                            }),
                                            Rc::new(move |err| refresh_error.set(err)),
                                        ))
                                        .into_element();
                                }
                                let q_empty = query.with(String::is_empty);
                                if filtered_profiles_memo.with(Vec::is_empty) {
                                    let action_btn = if q_empty {
                                        action_button(ActionProps {
                                            label: u.tr("添加订阅", "Add subscription"),
                                            icon: Some(IconName::Plus),
                                            kind: ActionKind::Primary,
                                            on_press: Rc::new(move || {
                                                batch(|| {
                                                    import_error.set(String::new());
                                                    open.set(true);
                                                });
                                            }),
                                            ..Default::default()
                                        })
                                    } else {
                                        action_button(ActionProps {
                                            label: u.tr("清除搜索", "Clear search"),
                                            kind: ActionKind::Secondary,
                                            on_press: Rc::new(move || query.set(String::new())),
                                            ..Default::default()
                                        })
                                    };
                                    let es = empty_state(
                                        if q_empty {
                                            IconName::Rss
                                        } else {
                                            IconName::Search
                                        },
                                        if q_empty {
                                            u.tr("暂无配置", "No profiles")
                                        } else {
                                            u.tr("没有匹配的配置", "No matching profiles")
                                        },
                                        Some(if q_empty {
                                            u.t(
                                                "添加订阅以获取代理节点与规则",
                                                "Add a subscription to get proxy nodes and rules",
                                            )
                                        } else {
                                            u.t(
                                                "尝试其他名称或订阅地址",
                                                "Try another name or subscription URL",
                                            )
                                        }),
                                        Some(action_btn),
                                    );
                                    scroll_inner = scroll_inner.child(list_surface(None, vec![es]));
                                } else {
                                    if !master_detail && q_empty {
                                        let mut quick = view()
                                            .test_id("profiles-quick-actions")
                                            .pt(px(spacing::XS))
                                            .gap(px(spacing::MD))
                                            .child(feature_action_card(
                                                Some("profiles-quick-import"),
                                                IconName::ScanQrCode,
                                                u.tr(
                                                    "扫码或粘贴链接导入",
                                                    "Scan QR or paste subscription URL",
                                                ),
                                                u.tr(
                                                    "支持订阅地址、YAML 文件与二维码",
                                                    "Subscription URL, YAML file or QR code",
                                                ),
                                                false,
                                                Rc::new(move || {
                                                    batch(|| {
                                                        import_error.set(String::new());
                                                        open.set(true);
                                                    });
                                                }),
                                            ));
                                        if let Some(act_id) = u.client.with_config(|c| {
                                            c.and_then(|x| x.active_profile.clone())
                                        }) {
                                            let u_ed = u.clone();
                                            let aid = act_id;
                                            quick = quick.child(feature_action_card(
                                                Some("profiles-quick-yaml"),
                                                IconName::FilePenLine,
                                                u.tr(
                                                    "编辑当前配置 YAML",
                                                    "Edit active profile YAML",
                                                ),
                                                u.tr(
                                                    "语法高亮、查找替换与保存前校验",
                                                    "Syntax highlight, search and validation",
                                                ),
                                                false,
                                                Rc::new(move || u_ed.edit_profile(&aid)),
                                            ));
                                        }
                                        scroll_inner = scroll_inner.child(quick);
                                    }
                                }
                                scroll_inner.into_element()
                            })
                        },
                    )
                    .test_id("profiles-list")
                    .keys(move || keys.get())
                    .estimated_item_size(px(96.0))
                    .content_padding_bottom(px(spacing::SECTION))
                    .flex_1()
                    .min_h_0();
                    col_box = col_box.child(search_box).child(list_scroll);
                    ws = ws.child(col_box);
                }

                if has_id_arg || master_detail {
                    let u_det = u.clone();
                    let sel_det = sel_state.clone();
                    let act_det = act_fn.clone();
                    let edit_det = edit_fn.clone();
                    let menu_open = item_menu_state(move || Some(selected_id.get()));
                    let detail_body = dynamic(move || {
                        let u = u_det.clone();
                        let cur_selected_id = selected_id.get();
                        let selected_profile = profiles_memo
                            .with(|all| all.iter().find(|p| p.id == cur_selected_id).cloned());

                        let engine_meta = u.client.with_config(|c| {
                            match c.map(|x| x.vpn_options.engine.as_str()) {
                                Some("auto") => u.tr("自动选择", "Auto"),
                                Some("mihomo") => "Mihomo".to_owned(),
                                Some("meow") => "Meow".to_owned(),
                                _ => "sing-box".to_owned(),
                            }
                        });

                        if let Some(sel) = selected_profile {
                            let mut body_col = view()
                                .p(px(inset))
                                .pl(px(if master_detail { 0.0 } else { inset }))
                                .gap(px(spacing::SECTION));
                            if !filtered_profiles_memo
                                .with(|all| all.iter().any(|p| p.id == sel.id))
                            {
                                body_col = body_col.child(hint_text(
                                    u.tr(
                                        "当前订阅不在筛选结果中。已保留详情。",
                                        "This subscription is outside the filter. Its details are retained.",
                                    ),
                                    false,
                                ));
                            }
                            let sel_s = sel_det.clone();
                            let pid_sel = sel.id.clone();
                            let u_sel = u.clone();
                            let cmd_ready = commands_ready.get();
                            let ref_now = pending.with(|reqs| is_profile_refreshing(reqs, &sel));
                            body_col = body_col.child(profile_row_view(
                                menu_open,
                                &u,
                                sel.clone(),
                                cmd_ready,
                                ref_now,
                                cur_selected_id == sel.id,
                                master_detail,
                                true,
                                Rc::new(move || {
                                    sel_s.selected.set(pid_sel.clone());
                                    if !has_id_arg {
                                        u_sel.navigate(Page::ProfileDetail, Some(&pid_sel));
                                    }
                                }),
                                act_det.clone(),
                                edit_det.clone(),
                                Rc::new(move |prof| {
                                    batch(|| {
                                        exporting.set(Some(prof));
                                        qr.set(None);
                                    });
                                }),
                                Rc::new(move |err| refresh_error.set(err)),
                            ));

                            let src_str = sel
                                .subscription_url
                                .clone()
                                .filter(|s| !s.is_empty())
                                .unwrap_or_else(|| sel.source.clone());
                            let ui_cp = u.clone();
                            let src_cp = src_str.clone();
                            let src_msg = u.tr("来源已复制", "Source copied");

                            let src_row = view()
                                .px(px(spacing::LG))
                                .py(px(12.0))
                                .border_b_1()
                                .border_color(Palette::LINE)
                                .flex_row()
                                .items_start()
                                .gap(px(spacing::SM))
                                .child(view().flex_1().min_w_0().child(detail_row(
                                    None,
                                    u.t("来源", "Source"),
                                    &src_str,
                                    None,
                                    false,
                                    true,
                                )))
                                .child(icon_button(IconBtnProps {
                                    id: Some("profile-copy-source".to_owned()),
                                    icon: IconName::Copy,
                                    label: u.tr("复制完整来源", "Copy source"),
                                    large: false,
                                    loading: false,
                                    disabled: false,
                                    on_press: Rc::new(move || copy_text(&ui_cp, &src_cp, &src_msg)),
                                }));

                            let mut info_rows = vec![
                                src_row.into_element(),
                                view()
                                    .px(px(spacing::LG))
                                    .py(px(12.0))
                                    .border_b_1()
                                    .border_color(Palette::LINE)
                                    .child(detail_row(
                                        None,
                                        u.t("更新时间", "Updated"),
                                        timestamp(
                                            sel.last_refresh_at
                                                .as_deref()
                                                .or(sel.updated_at.as_deref()),
                                        ),
                                        None,
                                        false,
                                        false,
                                    ))
                                    .into_element(),
                                view()
                                    .px(px(spacing::LG))
                                    .py(px(12.0))
                                    .border_b_1()
                                    .border_color(if sel.subscription_user_info.is_some() {
                                        Palette::LINE
                                    } else {
                                        AdaptiveColor::new(
                                            hsla(0.0, 0.0, 0.0, 0.0),
                                            hsla(0.0, 0.0, 0.0, 0.0),
                                        )
                                    })
                                    .child(detail_row(
                                        None,
                                        u.t("本地备份", "Local backup"),
                                        if sel.has_backup {
                                            u.t("有上次备份", "Previous backup available")
                                        } else {
                                            u.t("无备份", "No backup")
                                        },
                                        None,
                                        false,
                                        false,
                                    ))
                                    .into_element(),
                            ];

                            if let Some(ref info) = sel.subscription_user_info {
                                if let Some(ref exp) = info.expire_at
                                    && !exp.is_empty()
                                {
                                    info_rows.push(
                                        view()
                                            .px(px(spacing::LG))
                                            .py(px(12.0))
                                            .border_b_1()
                                            .border_color(Palette::LINE)
                                            .child(detail_row(
                                                None,
                                                u.t("到期时间", "Expires"),
                                                format_expiry(exp, &u),
                                                None,
                                                false,
                                                false,
                                            ))
                                            .into_element(),
                                    );
                                }
                                let (usage, meter) = subscription_usage(
                                    &u,
                                    info,
                                    &format!("profile-detail-usage-{}", sel.id),
                                );
                                let usage_col = view()
                                    .px(px(spacing::LG))
                                    .py(px(spacing::MD))
                                    .gap(px(spacing::XS))
                                    .child(detail_row(
                                        None,
                                        u.t("已用流量", "Usage"),
                                        usage,
                                        None,
                                        false,
                                        false,
                                    ))
                                    .children(meter);
                                info_rows.push(usage_col.into_element());
                            }

                            body_col = body_col.child(
                                view()
                                    .gap(px(spacing::SM))
                                    .child(section_header(u.tr("信息", "Details"), None, None))
                                    .child(list_surface(None, info_rows)),
                            );

                            if let Some(ref err_txt) = sel.last_refresh_error
                                && !err_txt.is_empty()
                            {
                                body_col = body_col.child(page_error(
                                    Some("profile-detail-error"),
                                    err_txt.clone(),
                                    true,
                                ));
                            }

                            if master_detail {
                                let mut acts = Vec::new();
                                if !sel.active {
                                    let af = act_det.clone();
                                    let pid = sel.id.clone();
                                    acts.push(action_button(ActionProps {
                                        id: Some("profile-activate".to_owned()),
                                        label: u.tr("启用此订阅", "Use this subscription"),
                                        kind: ActionKind::Primary,
                                        disabled: u.client.pending() > 0 || !cmd_ready,
                                        on_press: Rc::new(move || {
                                            af("profiles.activate", pid.clone())
                                        }),
                                        ..Default::default()
                                    }));
                                }
                                if sel.subscription_url.is_some() && sel.active {
                                    let af = act_det.clone();
                                    let pid = sel.id.clone();
                                    acts.push(action_button(ActionProps {
                                        label: if sel.last_refresh_error.is_some() {
                                            u.tr("重试更新", "Retry update")
                                        } else {
                                            u.tr("更新订阅", "Update subscription")
                                        },
                                        icon: Some(IconName::RefreshCw),
                                        kind: ActionKind::Primary,
                                        loading: ref_now,
                                        disabled: u.client.pending() > 0,
                                        on_press: Rc::new(move || {
                                            af("profiles.refresh", pid.clone())
                                        }),
                                        ..Default::default()
                                    }));
                                }
                                if sel.active {
                                    let u_p = u.clone();
                                    acts.push(action_button(ActionProps {
                                        id: Some("profile-proxies".to_owned()),
                                        label: u.tr("查看代理节点", "View proxy nodes"),
                                        kind: ActionKind::Secondary,
                                        on_press: Rc::new(move || {
                                            u_p.navigate(Page::Proxies, None)
                                        }),
                                        ..Default::default()
                                    }));
                                }
                                let ef = edit_det.clone();
                                let s_e = sel.clone();
                                acts.push(action_button(ActionProps {
                                    id: Some("profile-edit-detail".to_owned()),
                                    label: u.tr("编辑订阅…", "Edit subscription…"),
                                    kind: ActionKind::Secondary,
                                    on_press: Rc::new(move || ef(s_e.clone())),
                                    ..Default::default()
                                }));
                                let u_ey = u.clone();
                                let pid_y = sel.id.clone();
                                acts.push(action_button(ActionProps {
                                    id: Some("profile-edit-yaml-detail".to_owned()),
                                    label: u.tr("编辑 YAML", "Edit YAML"),
                                    icon: Some(IconName::FilePenLine),
                                    kind: ActionKind::Secondary,
                                    disabled: !cmd_ready,
                                    on_press: Rc::new(move || u_ey.edit_profile(&pid_y)),
                                    ..Default::default()
                                }));
                                let s_ex = sel.clone();
                                acts.push(action_button(ActionProps {
                                    id: Some("profile-export-detail".to_owned()),
                                    label: u.tr("导出…", "Export…"),
                                    icon: Some(IconName::Download),
                                    kind: ActionKind::Secondary,
                                    disabled: !cmd_ready,
                                    on_press: Rc::new(move || {
                                        batch(|| {
                                            exporting.set(Some(s_ex.clone()));
                                            qr.set(None);
                                        });
                                    }),
                                    ..Default::default()
                                }));
                                body_col = body_col.child(action_row(acts));
                            } else {
                                let mut cards = view().gap(px(spacing::MD));
                                if !sel.active {
                                    let af = act_det.clone();
                                    let pid = sel.id.clone();
                                    cards = cards.child(action_button(ActionProps {
                                        id: Some("profile-activate".to_owned()),
                                        label: u.tr("启用此订阅", "Use this subscription"),
                                        icon: Some(IconName::CircleCheck),
                                        kind: ActionKind::Primary,
                                        fill: true,
                                        disabled: u.client.pending() > 0 || !cmd_ready,
                                        on_press: Rc::new(move || {
                                            af("profiles.activate", pid.clone())
                                        }),
                                        ..Default::default()
                                    }));
                                }
                                if sel.subscription_url.is_some() && sel.active {
                                    let af = act_det.clone();
                                    let pid = sel.id.clone();
                                    cards = cards.child(action_button(ActionProps {
                                        label: if sel.last_refresh_error.is_some() {
                                            u.tr("重试更新", "Retry update")
                                        } else {
                                            u.tr("更新订阅", "Update subscription")
                                        },
                                        icon: Some(IconName::RefreshCw),
                                        kind: ActionKind::Primary,
                                        fill: true,
                                        loading: ref_now,
                                        disabled: u.client.pending() > 0,
                                        on_press: Rc::new(move || {
                                            af("profiles.refresh", pid.clone())
                                        }),
                                        ..Default::default()
                                    }));
                                }
                                if sel.active {
                                    let u_p = u.clone();
                                    cards = cards.child(feature_action_card(
                                        Some("profile-proxies"),
                                        IconName::GitBranch,
                                        u.tr("查看代理节点", "View proxy nodes"),
                                        u.tr(
                                            "切换策略组节点与测试延迟",
                                            "Switch policy group nodes and test latency",
                                        ),
                                        false,
                                        Rc::new(move || u_p.navigate(Page::Proxies, None)),
                                    ));
                                }
                                let ef = edit_det.clone();
                                let s_e = sel.clone();
                                cards = cards.child(feature_action_card(
                                    Some("profile-edit-detail"),
                                    IconName::Link,
                                    u.tr("编辑订阅…", "Edit subscription…"),
                                    u.tr(
                                        "修改订阅名称与更新地址",
                                        "Edit profile name and subscription URL",
                                    ),
                                    false,
                                    Rc::new(move || ef(s_e.clone())),
                                ));
                                let u_ey = u.clone();
                                let pid_y = sel.id.clone();
                                cards = cards.child(feature_action_card(
                                    Some("profile-edit-yaml-detail"),
                                    IconName::FilePenLine,
                                    u.tr("编辑 YAML", "Edit YAML"),
                                    u.tr(
                                        "语法高亮、查找替换与保存前校验",
                                        "Syntax highlight, search and validation",
                                    ),
                                    !cmd_ready,
                                    Rc::new(move || u_ey.edit_profile(&pid_y)),
                                ));
                                let s_ex = sel.clone();
                                cards = cards.child(feature_action_card(
                                    Some("profile-export-detail"),
                                    IconName::Download,
                                    u.tr("导出…", "Export…"),
                                    u.tr(
                                        "导出 YAML 配置文件或生成二维码",
                                        "Export YAML file or generate QR code",
                                    ),
                                    !cmd_ready,
                                    Rc::new(move || {
                                        batch(|| {
                                            exporting.set(Some(s_ex.clone()));
                                            qr.set(None);
                                        });
                                    }),
                                ));
                                body_col = body_col.child(cards);
                            }

                            let u_eng = u.clone();
                            body_col = body_col.child(
                                view()
                                    .gap(px(spacing::SM))
                                    .child(section_header(
                                        u.tr("运行内核", "Engine"),
                                        Some(&engine_meta),
                                        None,
                                    ))
                                    .child(feature_action_card(
                                        Some("profile-engine-settings"),
                                        IconName::SlidersHorizontal,
                                        u.tr("三内核自由切换", "Multi-engine runtime"),
                                        u.tr(
                                            "支持 Mihomo、sing-box 与 Meow，点击前往网络设置调整",
                                            "Supports Mihomo, sing-box and Meow; open Network settings to configure",
                                        ),
                                        false,
                                        Rc::new(move || u_eng.navigate(Page::Settings, None)),
                                    )),
                            );

                            body_col.into_element()
                        } else {
                            view()
                                .p(px(inset))
                                .child(empty_state(
                                    IconName::Rss,
                                    if cur_selected_id.is_empty() {
                                        u.tr(
                                            "选择订阅查看详情",
                                            "Select a subscription to view details",
                                        )
                                    } else {
                                        u.tr(
                                            "此订阅已移除。返回列表选择其他订阅。",
                                            "This subscription was removed. Return to the list.",
                                        )
                                    },
                                    None,
                                    None,
                                ))
                                .into_element()
                        }
                    });

                    let detail_pane = view()
                        .test_id("profile-detail-panel")
                        .flex_1()
                        .min_w_0()
                        .min_h_0()
                        .child(scroll().flex_1().child(detail_body));
                    ws = ws.child(detail_pane);
                }

                ws.into_element()
            })
        })
    };

    // Modals: Import, Refresh failure, Edit subscription, Export — split independently so
    // keystrokes and unrelated state changes never remount TextInputs.
    let import_dialog_key = computed({
        let zh_sig = ui.chinese;
        move || {
            let l = layout.get();
            let use_dialog = l.sidebar || is_desktop() || idiom() == nsh_core::platform::Idiom::Pad;
            (open.get(), use_dialog, zh_sig.get())
        }
    });
    let import_overlay = {
        let ui_imp = ui.clone();
        dynamic(move || {
            let (is_open, use_dialog, _zh) = import_dialog_key.get();
            if !is_open {
                return view().into_element();
            }
            let u = ui_imp.clone();
            untracked(|| {
                let pf = pick_file.clone();
                let sq = scan_qr.clone();
                let u_tiles = u.clone();
                let tiles_el = dynamic(move || {
                    let op_now = import_op.get();
                    let is_busy = busy.get();
                    let pf_c = pf.clone();
                    let sq_c = sq.clone();
                    view()
                        .flex_row()
                        .gap(px(10.0))
                        .child(choice_tile(
                            Some("import-local-file"),
                            u_tiles.tr("从本地导入", "Local file"),
                            u_tiles.tr("YAML 配置", "YAML file"),
                            IconName::FileUp,
                            op_now == "file",
                            is_busy,
                            move || pf_c(),
                        ))
                        .child(choice_tile(
                            Some("import-scan-qr"),
                            u_tiles.tr("扫码导入", "Scan QR"),
                            u_tiles.tr("订阅二维码", "Subscription QR"),
                            IconName::ScanQrCode,
                            op_now == "scan",
                            is_busy,
                            move || sq_c(),
                        ))
                })
                .into_element();

                // Inputs rebuild only when `busy` toggles, never on keystrokes.
                let u_fields = u.clone();
                let ic_fields = import_content.clone();
                let fields_el = dynamic(move || {
                    let is_busy = busy.get();
                    let mut url_fp = FieldProps::with_signal(
                        u_fields.tr("订阅地址", "Subscription URL"),
                        input_sig,
                    );
                    url_fp.id = Some("profile-input".to_owned());
                    url_fp.placeholder = Some("https://example.com/sub?token=…".to_owned());
                    url_fp.keyboard_type = KeyboardType::Url;
                    url_fp.disabled = is_busy;
                    url_fp.on_change = Rc::new(move |val| {
                        batch(|| {
                            input_sig.set(val);
                            import_error.set(String::new());
                        });
                    });
                    url_fp.on_submit = Some(ic_fields.clone());

                    let mut name_fp = FieldProps::with_signal(
                        u_fields.tr("名称（可选）", "Name (optional)"),
                        name_sig,
                    );
                    name_fp.id = Some("profile-import-name".to_owned());
                    name_fp.placeholder = Some(
                        u_fields.tr("留空时自动使用配置名称", "Leave blank to use profile name"),
                    );
                    name_fp.disabled = is_busy;
                    name_fp.on_change = Rc::new(move |val| {
                        batch(|| {
                            name_sig.set(val);
                            import_error.set(String::new());
                        });
                    });

                    view()
                        .gap(px(12.0))
                        .child(text_field(url_fp))
                        .child(text_field(name_fp))
                })
                .into_element();

                let err_el = when(
                    move || !import_error.with(String::is_empty),
                    move || {
                        dynamic(move || {
                            page_error(Some("profile-import-error"), import_error.get(), true)
                        })
                        .into_element()
                    },
                )
                .into_element();

                let import_body = vec![
                    tiles_el,
                    or_rule(u.tr("或粘贴订阅链接", "Or paste subscription URL")),
                    fields_el,
                    err_el,
                ];

                let import_title = u.tr("添加订阅", "Add subscription");
                let cancel_btn = action_button(ActionProps {
                    label: u.tr("取消", "Cancel"),
                    kind: ActionKind::Secondary,
                    fill: !use_dialog,
                    on_press: close_import.clone(),
                    ..Default::default()
                });
                let u_sub = u.clone();
                let ic_sub = import_content.clone();
                let submit_btn = dynamic(move || {
                    let empty_in = input_sig.with(|s| s.trim().is_empty());
                    let cur_busy = busy.get();
                    let op_url = import_op.with(|op| op == "url");
                    action_button(ActionProps {
                        id: Some("submit-import".to_owned()),
                        label: u_sub.tr("导入订阅", "Import subscription"),
                        icon: Some(IconName::Download),
                        kind: ActionKind::Primary,
                        fill: !use_dialog,
                        loading: op_url,
                        disabled: cur_busy || empty_in,
                        on_press: ic_sub.clone(),
                        ..Default::default()
                    })
                })
                .into_element();

                if use_dialog {
                    dialog_modal(DialogProps {
                        title: import_title,
                        subtitle: None,
                        on_close: close_import.clone(),
                        footer: Some(form_footer(vec![cancel_btn, submit_btn])),
                        content: import_body,
                    })
                } else {
                    sheet_with_footer(DialogProps {
                        title: import_title,
                        subtitle: None,
                        on_close: close_import.clone(),
                        footer: Some(
                            view()
                                .flex_row()
                                .gap(px(spacing::SM))
                                .child(cancel_btn)
                                .child(submit_btn)
                                .into_element(),
                        ),
                        content: import_body,
                    })
                }
            })
        })
    };

    let refresh_err_overlay = {
        let ui_re = ui.clone();
        dynamic(move || {
            let r_err = refresh_error.get();
            if r_err.is_empty() {
                return view().into_element();
            }
            let u = ui_re.clone();
            let ui_cp = u.clone();
            let err_cp = r_err.clone();
            let err_note = u.tr("错误信息已复制", "Error copied");
            dialog_modal(DialogProps {
                title: u.tr("刷新失败", "Refresh failed"),
                subtitle: None,
                on_close: Rc::new(move || refresh_error.set(String::new())),
                footer: Some(action_row(vec![
                    action_button(ActionProps {
                        label: u.tr("关闭", "Close"),
                        kind: ActionKind::Secondary,
                        on_press: Rc::new(move || refresh_error.set(String::new())),
                        ..Default::default()
                    }),
                    action_button(ActionProps {
                        label: u.tr("复制错误信息", "Copy error"),
                        kind: ActionKind::Secondary,
                        on_press: Rc::new(move || copy_text(&ui_cp, &err_cp, &err_note)),
                        ..Default::default()
                    }),
                ])),
                content: vec![
                    scroll()
                        .max_h(px(280.0))
                        .child(page_error(Some("profile-refresh-failure"), r_err, true))
                        .into_element(),
                ],
            })
        })
    };

    let edit_dialog_key = computed({
        let zh_sig = ui.chinese;
        move || (editing.with(Option::is_some), zh_sig.get())
    });
    let edit_overlay = {
        let ui_ed = ui.clone();
        dynamic(move || {
            let (is_editing, _zh) = edit_dialog_key.get();
            if !is_editing {
                return view().into_element();
            }
            let u = ui_ed.clone();
            untracked(|| {
                let saving_edit = computed({
                    let c = u.client.clone();
                    move || c.is_pending("profiles.subscription")
                });
                let rev_stale_memo = computed({
                    let c = u.client.clone();
                    move || {
                        editing.with(|ed| {
                            ed.as_ref()
                                .is_some_and(|e| e.revision != c.config_revision())
                        })
                    }
                });

                // Inputs rebuild only when `saving_edit` toggles (locking fields while saving),
                // never on keystrokes.
                let u_ef = u.clone();
                let save_ef = save_subscription.clone();
                let ed_fields = dynamic(move || {
                    let is_saving = saving_edit.get();
                    let mut n_fp = FieldProps::with_signal(u_ef.tr("名称", "Name"), edit_name);
                    n_fp.placeholder = Some(u_ef.tr("配置名称", "Profile name"));
                    n_fp.disabled = is_saving;
                    n_fp.on_submit = Some(save_ef.clone());

                    let mut u_fp =
                        FieldProps::with_signal(u_ef.tr("订阅地址", "Subscription URL"), edit_url);
                    u_fp.placeholder = Some("https://".to_owned());
                    u_fp.keyboard_type = KeyboardType::Url;
                    u_fp.disabled = is_saving;
                    u_fp.on_submit = Some(save_ef.clone());

                    view()
                        .gap(px(12.0))
                        .child(text_field(n_fp))
                        .child(text_field(u_fp))
                })
                .into_element();

                let u_stale = u.clone();
                let stale_hint = when(
                    move || rev_stale_memo.get(),
                    move || {
                        hint_text(
                            u_stale.tr(
                                "配置已变更，请关闭并重新打开此编辑器。",
                                "Configuration changed. Close and reopen this editor.",
                            ),
                            true,
                        )
                    },
                )
                .into_element();

                let u_foot = u.clone();
                let ce_foot = close_edit.clone();
                let save_foot = save_subscription.clone();
                let footer = dynamic(move || {
                    let is_saving = saving_edit.get();
                    let rev_stale = rev_stale_memo.get();
                    let can_save = !edit_name.with(|s| s.trim().is_empty())
                        && u_foot.client.pending() == 0
                        && u_foot
                            .client
                            .domains()
                            .ready_for_command(&[DomainName::Config, DomainName::Profiles])
                        && !rev_stale;
                    action_row(vec![
                        action_button(ActionProps {
                            label: u_foot.tr("取消", "Cancel"),
                            kind: ActionKind::Secondary,
                            disabled: is_saving,
                            on_press: ce_foot.clone(),
                            ..Default::default()
                        }),
                        action_button(ActionProps {
                            id: Some("save-subscription".to_owned()),
                            label: u_foot.tr("保存修改", "Save changes"),
                            kind: ActionKind::Primary,
                            loading: is_saving,
                            disabled: !can_save,
                            on_press: save_foot.clone(),
                            ..Default::default()
                        }),
                    ])
                })
                .into_element();

                let ce_close = close_edit.clone();
                dialog_modal(DialogProps {
                    title: u.tr("编辑订阅", "Edit subscription"),
                    subtitle: None,
                    on_close: Rc::new(move || {
                        if !saving_edit.get_untracked() {
                            ce_close();
                        }
                    }),
                    footer: Some(footer),
                    content: vec![ed_fields, stale_hint],
                })
            })
        })
    };

    let export_overlay = {
        let ui_ex = ui;
        dynamic(move || {
            let Some(exp) = exporting.get() else {
                return view().into_element();
            };
            let u = ui_ex.clone();
            let exp_body = if let Some(qr_data) = qr.get() {
                let sz = (window().width.0 - 104.0).clamp(140.0, 220.0);
                let c_save = u.client.clone();
                let q_name = exp.name.clone();
                let q_b64 = qr_data.png_base64.clone();
                let q_msg = u.tr("二维码图片已保存", "QR image saved");

                vec![
                    view()
                        .gap(px(16.0))
                        .items_center()
                        .child(
                            view()
                                .p(px(12.0))
                                .rounded(px(radius_lg()))
                                .border_curve(BorderCurve::Continuous)
                                .bg(Palette::QR_CANVAS)
                                .border_1()
                                .border_color(Palette::BORDER)
                                .child(image(qr_data.source).w(px(sz)).h(px(sz))),
                        )
                        .child(action_row(vec![
                            action_button(ActionProps {
                                label: u.tr("返回", "Back"),
                                kind: ActionKind::Secondary,
                                on_press: Rc::new(move || qr.set(None)),
                                ..Default::default()
                            }),
                            action_button(ActionProps {
                                id: Some("export-profile-qr".to_owned()),
                                label: u.tr("保存二维码图片", "Save QR image"),
                                kind: ActionKind::Primary,
                                on_press: Rc::new(move || {
                                    let c = c_save.clone();
                                    let n = q_name.clone();
                                    let b = q_b64.clone();
                                    let m = q_msg.clone();
                                    let c_s = c_save.clone();
                                    c_s.spawn_task(async move {
                                        let _ = c
                                            .run_raw(
                                                "platform.exportQr",
                                                json!({ "name": n, "pngBase64": b }),
                                                Some(m),
                                            )
                                            .await;
                                    });
                                }),
                                ..Default::default()
                            }),
                        ]))
                        .into_element(),
                ]
            } else {
                let cmd_ready = u
                    .client
                    .domains()
                    .ready_for_command(&[DomainName::Config, DomainName::Profiles]);
                vec![list_surface(
                    None,
                    vec![
                        export_choice(
                            None,
                            IconName::Download,
                            u.tr("导出 YAML 文件", "Export YAML file"),
                            !cmd_ready,
                            false,
                            export_yaml.clone(),
                        ),
                        export_choice(
                            Some(&format!("profile-qr-{}", exp.id)),
                            IconName::QrCode,
                            u.tr("导出为二维码", "Export as QR code"),
                            !cmd_ready,
                            true,
                            generate_qr.clone(),
                        ),
                    ],
                )]
            };

            dialog_modal(DialogProps {
                title: u.tr("导出配置", "Export profile"),
                subtitle: Some(exp.name),
                on_close: Rc::new(move || {
                    batch(|| {
                        exporting.set(None);
                        qr.set(None);
                    });
                }),
                footer: None,
                content: exp_body,
            })
        })
    };

    view()
        .flex_1()
        .min_h_0()
        .child(main_view)
        .child(import_overlay)
        .child(refresh_err_overlay)
        .child(edit_overlay)
        .child(export_overlay)
        .into_element()
}

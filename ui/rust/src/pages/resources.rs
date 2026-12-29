use crate::ui::surface::focus_ring;
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;

use nsh_core::element::Reactive;
use nsh_core::prelude::*;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::locale::{bytes, timestamp};
use crate::model::{
    DomainName, GeodataFile, ImportedFile, Provider, ProviderRuntimeAvailability, Rule,
};
use crate::query::{matches_geodata, matches_provider, matches_rule};
use crate::ui::context::{
    AppContext, ConfirmationOptions, ResourceIntentKind, confirm_action, copy_text,
    current_route_owner, use_app, use_draft_guard, use_layout, use_lifetime,
};
use crate::ui::controls::{
    ActionKind, ActionProps, DialogProps, FieldProps, IconBtnProps, ObjectCommand, SegmentWidth,
    TabOption, action_button, action_row, dialog_modal, icon_button, item_menu_state, object_menu,
    search_field, segmented_tabs, text_field,
};
use crate::ui::icons::{IconName, icon};
use crate::ui::manual_rule::{ManualRuleContext, manual_rule_dialog};
use crate::ui::page_error::page_error;
use crate::ui::surface::{
    FinishKind, apply_finish, badge, card, code_block, detail_row, empty_state, hint_text,
    icon_tile, icon_tile_with, spinner_view,
};
use crate::ui::tokens::{
    Palette, StatusTone, control_height, font_note, font_section, font_sm, font_xs, radius_card,
    radius_lg, radius_sm,
};

#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
struct LookupResult {
    query: String,
    input_kind: String,
    #[serde(default)]
    resolved_ip: Option<String>,
    resolution_attempted: bool,
    matched: bool,
    target: String,
    #[serde(default)]
    rule_line: Option<String>,
}

#[derive(Clone, PartialEq)]
struct SelectedProviderKey {
    name: String,
    provider_type: String,
}

#[derive(Clone, PartialEq)]
struct OrderDraft {
    ids: Vec<String>,
    revision: u64,
}

fn provider_details_view(
    ui: &AppContext,
    provider: &Provider,
    runtime: Option<&ProviderRuntimeAvailability>,
    refreshing: bool,
) -> AnyElement {
    let mut rows = Vec::new();
    if let Some(rt) = runtime {
        rows.push(detail_row(
            None,
            ui.t("内核资源", "Engine resource"),
            if rt.available {
                ui.t("已接入", "Available")
            } else {
                ui.t("当前不可用", "Unavailable")
            },
            Some(if rt.available {
                StatusTone::Success
            } else {
                StatusTone::Warning
            }),
            false,
            false,
        ));
        if let Some(ref reason) = rt.reason
            && !reason.is_empty()
        {
            rows.push(page_error(
                Some(&format!(
                    "provider-runtime-{}-{}",
                    provider.provider_type, provider.name
                )),
                reason.clone(),
                false,
            ));
        }
        if let Some(cnt) = rt.rule_count {
            rows.push(detail_row(
                None,
                ui.t("运行规则数", "Runtime rule count"),
                cnt.to_string(),
                None,
                false,
                false,
            ));
        }
        if let Some(ref ua) = rt.updated_at
            && !ua.is_empty()
        {
            rows.push(detail_row(
                None,
                ui.t("内核更新时间", "Engine update time"),
                timestamp(Some(ua)),
                None,
                false,
                false,
            ));
        }
    }

    let has_err = provider
        .last_refresh_error
        .as_deref()
        .is_some_and(|e| !e.is_empty());
    let status_tone = if refreshing {
        StatusTone::Warning
    } else if has_err {
        StatusTone::Danger
    } else if provider.cache_exists {
        StatusTone::Success
    } else {
        StatusTone::Warning
    };
    let status_val = if refreshing {
        ui.tr("正在刷新…", "Refreshing…")
    } else if has_err {
        ui.tr("刷新失败", "Refresh failed")
    } else if provider.cache_exists {
        ui.tr("缓存已加载", "Cache loaded")
    } else {
        ui.tr("等待缓存", "Waiting for cache")
    };
    rows.push(detail_row(
        None,
        ui.t("状态", "Status"),
        &status_val,
        Some(status_tone),
        false,
        false,
    ));

    let cache_txt = if provider.cache_exists {
        provider
            .cache_bytes
            .map(|b| bytes(b as f64))
            .unwrap_or_else(|| "0 B".to_owned())
    } else {
        ui.tr("无", "None")
    };
    rows.push(detail_row(
        None,
        ui.t("缓存", "Cache"),
        &cache_txt,
        None,
        false,
        false,
    ));
    if let Some(ref p) = provider.path
        && !p.is_empty()
    {
        rows.push(detail_row(None, ui.t("路径", "Path"), p, None, false, true));
    }
    if let Some(ref url) = provider.url
        && !url.is_empty()
    {
        rows.push(detail_row(None, "URL", url, None, false, true));
    }
    if let Some(sec) = provider.interval_seconds
        && sec > 0
    {
        rows.push(detail_row(
            None,
            ui.t("刷新间隔", "Refresh interval"),
            format!("{sec} s"),
            None,
            false,
            false,
        ));
    }
    if let Some(ref f) = provider.filter
        && !f.is_empty()
    {
        rows.push(detail_row(
            None,
            ui.t("过滤", "Filter"),
            f,
            None,
            false,
            false,
        ));
    }
    if let Some(ref ef) = provider.exclude_filter
        && !ef.is_empty()
    {
        rows.push(detail_row(
            None,
            ui.t("排除过滤", "Exclude filter"),
            ef,
            None,
            false,
            false,
        ));
    }
    if let Some(ref b) = provider.behavior
        && !b.is_empty()
    {
        rows.push(detail_row(
            None,
            ui.t("行为", "Behavior"),
            b,
            None,
            false,
            false,
        ));
    }
    if let Some(ref fmt) = provider.format
        && !fmt.is_empty()
    {
        rows.push(detail_row(
            None,
            ui.t("格式", "Format"),
            fmt,
            None,
            false,
            false,
        ));
    }
    if provider.provider_type == "proxy" {
        let avail_c = provider
            .members
            .iter()
            .filter(|m| m.alive == Some(true))
            .count();
        let unavail_c = provider
            .members
            .iter()
            .filter(|m| m.alive == Some(false))
            .count();
        let untested_c = provider
            .members
            .iter()
            .filter(|m| m.alive.is_none())
            .count();
        rows.push(detail_row(
            None,
            ui.t("成员健康", "Member health"),
            format!(
                "{} {avail_c} · {} {unavail_c} · {} {untested_c}",
                ui.t("可用", "Available"),
                ui.t("不可用", "Unavailable"),
                ui.t("未测试", "Not tested"),
            ),
            None,
            false,
            false,
        ));
    }
    if let Some(ref err) = provider.last_refresh_error
        && !err.is_empty()
    {
        rows.push(page_error(
            Some(&format!(
                "provider-error-{}-{}",
                provider.provider_type, provider.name
            )),
            err.clone(),
            true,
        ));
    }

    view().gap(px(12.0)).children(rows).into_element()
}

fn rule_row_view(
    menu_open: Signal<bool>,
    ui: &AppContext,
    rule: &Rule,
    total_rules: usize,
    busy: bool,
    on_move: Rc<dyn Fn(String, isize)>,
    on_details: Rc<dyn Fn(Rule)>,
) -> AnyElement {
    let config_rev = ui.client.config_revision();
    let readonly = rule.source == "profile-yaml";
    let ui_cp = ui.clone();
    let line_cp = rule.line.clone();
    let copy_msg = ui.tr("已复制规则", "Rule copied");
    let mv_up = on_move.clone();
    let id_up = rule.id.clone();
    let mv_dn = on_move;
    let id_dn = rule.id.clone();

    let u_en = ui.clone();
    let id_en = rule.id.clone();
    let en_next = !rule.enabled;
    let en_msg = ui.tr("规则设置已保存", "Rule settings saved");

    let u_del = ui.clone();
    let id_del = rule.id.clone();
    let line_del = rule.line.clone();

    let r_det = rule.clone();
    let od_cmd = on_details.clone();
    let od_tap = on_details;
    let r_det2 = rule.clone();

    let cmds = vec![
        ObjectCommand {
            id: format!("rule-det-cmd-{}", rule.id),
            label: ui.tr("规则详情…", "Rule details…"),
            icon: Some(IconName::Info),
            danger: false,
            disabled: Reactive::Static(false),
            run: Rc::new(move || od_cmd(r_det.clone())),
        },
        ObjectCommand {
            id: format!("rule-copy-{}", rule.id),
            label: ui.tr("复制完整规则", "Copy full rule"),
            icon: Some(IconName::FileText),
            danger: false,
            disabled: Reactive::Static(false),
            run: Rc::new(move || copy_text(&ui_cp, &line_cp, &copy_msg)),
        },
        ObjectCommand {
            id: format!("rule-up-{}", rule.id),
            label: ui.tr("上移", "Move up"),
            icon: Some(IconName::ArrowUp),
            danger: false,
            disabled: Reactive::Static(readonly || busy || rule.order == 0),
            run: Rc::new(move || mv_up(id_up.clone(), -1)),
        },
        ObjectCommand {
            id: format!("rule-down-{}", rule.id),
            label: ui.tr("下移", "Move down"),
            icon: Some(IconName::ArrowDown),
            danger: false,
            disabled: Reactive::Static(readonly || busy || rule.order + 1 >= total_rules),
            run: Rc::new(move || mv_dn(id_dn.clone(), 1)),
        },
        ObjectCommand {
            id: format!("rule-enabled-{}", rule.id),
            label: if rule.enabled {
                ui.tr("停用", "Disable")
            } else {
                ui.tr("启用", "Enable")
            },
            icon: Some(IconName::CircleCheck),
            danger: false,
            disabled: Reactive::Static(readonly || busy),
            run: Rc::new(move || {
                let c = u_en.client.clone();
                let rid = id_en.clone();
                let m = en_msg.clone();
                u_en.client.spawn_task(async move {
                    let _ = c
                        .run_raw(
                            "rules.enabled",
                            json!({
                                "id": rid,
                                "enabled": en_next,
                                "expectedRevision": config_rev,
                            }),
                            Some(m),
                        )
                        .await;
                });
            }),
        },
        ObjectCommand {
            id: format!("rule-del-{}", rule.id),
            label: ui.tr("删除…", "Delete…"),
            icon: Some(IconName::Trash2),
            danger: true,
            disabled: Reactive::Static(readonly || busy),
            run: Rc::new(move || {
                let u_d = u_del.clone();
                let rid = id_del.clone();
                let l_txt = line_del.clone();
                confirm_action(
                    u_del.clone(),
                    u_del.tr("删除此规则？", "Delete this rule?"),
                    ConfirmationOptions {
                        action_label: u_del.tr("删除规则", "Delete rule"),
                        cancel_label: None,
                        description: Some(l_txt),
                        destructive: false,
                    },
                    move || {
                        let c = u_d.client.clone();
                        let rid_c = rid.clone();
                        let m = u_d.tr("规则设置已保存", "Rule settings saved");
                        u_d.client.spawn_task(async move {
                            let _ = c
                                .run_raw(
                                    "rules.delete",
                                    json!({ "id": rid_c, "expectedRevision": config_rev }),
                                    Some(m),
                                )
                                .await;
                        });
                    },
                );
            }),
        },
    ];

    let menu_btn = object_menu(
        Some(&format!("rule-menu-{}", rule.id)),
        ui.tr(
            &format!("规则 {}", rule.order + 1),
            &format!("Rule {}", rule.order + 1),
        ),
        cmds,
        false,
        menu_open,
    );

    let main_btn = nsh_base::button()
        .focus_visible(focus_ring)
        .test_id(&format!("rule-details-{}", rule.id))
        .accessibility_label(ui.tr("查看完整规则", "View complete rule"))
        .flex_1()
        .min_w_0()
        .min_h(px(control_height()))
        .justify_center()
        .gap(px(4.0))
        .rounded(px(radius_sm()))
        .border_curve(BorderCurve::Continuous)
        .hover(|s| s.bg(Palette::hover()))
        .active(|s| s.bg(Palette::SOFT))
        .on_press(move || od_tap(r_det2.clone()))
        .child(code_block(&rule.line, Some(2)))
        .child(
            text(format!(
                "{} · {}",
                if rule.enabled {
                    ui.t("已启用", "Enabled")
                } else {
                    ui.t("已停用", "Disabled")
                },
                if readonly {
                    ui.t("订阅 YAML", "Subscription YAML")
                } else {
                    rule.source.as_str()
                }
            ))
            .text_size(px(font_xs()))
            .line_height(px(18.0))
            .text_color(Palette::MUTED),
        );

    let box_el = view()
        .min_h(px(68.0))
        .p(px(12.0))
        .gap(px(8.0))
        .border_1()
        .border_color(Palette::BORDER)
        .rounded(px(radius_card()))
        .border_curve(BorderCurve::Continuous)
        .bg(Palette::PANEL)
        .opacity(if rule.enabled { 1.0 } else { 0.65 })
        .flex_row()
        .items_center()
        .child(
            text(format!("{}", rule.order + 1))
                .w(px(28.0))
                .tabular_nums()
                .text_size(px(font_xs()))
                .text_color(if rule.enabled {
                    Palette::TEXT
                } else {
                    Palette::MUTED
                }),
        )
        .child(main_btn)
        .child(menu_btn);
    apply_finish(box_el, FinishKind::Card).into_element()
}

fn provider_card_view(
    menu_open: Signal<bool>,
    ui: &AppContext,
    provider: &Provider,
    pending_reqs: &[(String, Value)],
    busy: bool,
    on_details: Rc<dyn Fn()>,
) -> AnyElement {
    let refreshing = pending_reqs.iter().any(|(cmd, payload)| {
        cmd == "providers.refresh"
            && payload.get("name").and_then(Value::as_str) == Some(provider.name.as_str())
            && payload.get("providerType").and_then(Value::as_str)
                == Some(provider.provider_type.as_str())
    });
    let checking = pending_reqs.iter().any(|(cmd, payload)| {
        cmd == "providers.healthcheck"
            && payload.get("name").and_then(Value::as_str) == Some(provider.name.as_str())
    });

    let u_ref = ui.clone();
    let pn_ref = provider.name.clone();
    let pt_ref = provider.provider_type.clone();
    let ref_msg = ui.tr(
        &format!("资源 {} 已刷新", provider.name),
        &format!("Resource {} refreshed", provider.name),
    );

    let u_hc = ui.clone();
    let pn_hc = provider.name.clone();
    let is_proxy = provider.provider_type == "proxy";

    let cmds = vec![
        ObjectCommand {
            id: format!("provider-details-{}", provider.name),
            label: ui.tr("资源详情…", "Resource details…"),
            icon: Some(IconName::Info),
            danger: false,
            disabled: Reactive::Static(false),
            run: on_details.clone(),
        },
        ObjectCommand {
            id: format!(
                "refresh-provider-{}-{}",
                provider.provider_type, provider.name
            ),
            label: ui.tr("刷新资源", "Refresh resource"),
            icon: Some(IconName::RefreshCw),
            danger: false,
            disabled: Reactive::Static(busy),
            run: Rc::new(move || {
                let c = u_ref.client.clone();
                let pn = pn_ref.clone();
                let pt = pt_ref.clone();
                let m = ref_msg.clone();
                u_ref.client.spawn_task(async move {
                    let _ = c
                        .run_raw(
                            "providers.refresh",
                            json!({ "name": pn, "providerType": pt }),
                            Some(m),
                        )
                        .await;
                });
            }),
        },
        ObjectCommand {
            id: format!("healthcheck-provider-{}", provider.name),
            label: ui.tr("检查节点健康", "Check node health"),
            icon: Some(IconName::Zap),
            danger: false,
            disabled: Reactive::Static(busy || !is_proxy),
            run: Rc::new(move || {
                let c = u_hc.client.clone();
                let pn = pn_hc.clone();
                u_hc.client.spawn_task(async move {
                    let _ = c.run("providers.healthcheck", json!({ "name": pn })).await;
                });
            }),
        },
    ];

    let has_err = provider
        .last_refresh_error
        .as_deref()
        .is_some_and(|e| !e.is_empty());
    let state_txt = if refreshing {
        ui.tr("正在刷新", "Refreshing")
    } else if checking {
        ui.tr("正在检查", "Checking")
    } else if has_err {
        ui.tr("刷新失败", "Refresh failed")
    } else if provider.cache_exists {
        bytes(provider.cache_bytes.unwrap_or(0) as f64)
    } else {
        ui.tr("等待缓存", "Waiting for cache")
    };

    let row_el = view()
        .test_id(&format!(
            "provider-row-{}-{}",
            provider.provider_type, provider.name
        ))
        .min_h(px(68.0))
        .p(px(12.0))
        .gap(px(12.0))
        .flex_row()
        .items_center()
        .border_1()
        .border_color(Palette::BORDER)
        .rounded(px(radius_card()))
        .border_curve(BorderCurve::Continuous)
        .bg(Palette::PANEL)
        .child(if refreshing || checking {
            icon_tile_with(|size| spinner_view(size, Palette::MUTED))
        } else {
            icon_tile(IconName::Layers, false, Some(Palette::MUTED))
        })
        .child(
            nsh_base::button()
                .focus_visible(focus_ring)
                .accessibility_label(provider.name.clone())
                .flex_1()
                .min_w_0()
                .min_h(px(control_height()))
                .justify_center()
                .gap(px(4.0))
                .rounded(px(radius_sm()))
                .border_curve(BorderCurve::Continuous)
                .hover(|s| s.bg(Palette::hover()))
                .active(|s| s.bg(Palette::SOFT))
                .on_press(move || on_details())
                .child(
                    text(provider.name.clone())
                        .text_size(px(14.0))
                        .line_height(px(20.0))
                        .number_of_lines(1)
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(Palette::TEXT),
                )
                .child(
                    text(format!(
                        "{} · {} · {}",
                        provider.provider_type,
                        provider.vehicle_type.as_deref().unwrap_or("—"),
                        state_txt
                    ))
                    .text_size(px(font_xs()))
                    .line_height(px(18.0))
                    .number_of_lines(1)
                    .text_color(if has_err {
                        Palette::DANGER
                    } else {
                        Palette::MUTED
                    }),
                ),
        )
        .child(object_menu(
            Some(&format!(
                "provider-menu-{}-{}",
                provider.provider_type, provider.name
            )),
            provider.name.clone(),
            cmds,
            false,
            menu_open,
        ));
    apply_finish(row_el, FinishKind::Card).into_element()
}

#[derive(Clone, PartialEq)]
enum ResourceVirtualRow {
    SummaryCard {
        engine_loaded: bool,
        mode: String,
        summary_name: String,
        rules_enabled: usize,
        rules_total: usize,
        runtime_rules_count: Option<usize>,
        providers_total: usize,
        geo_available: usize,
        geo_total: usize,
    },
    GeoHeader {
        available: usize,
        total: usize,
    },
    GeoRow(GeodataFile),
    ProviderHeader {
        count: usize,
    },
    ProviderEmpty,
    ProviderRow(Rc<Provider>),
    RulesHeader {
        count: usize,
        has_active: bool,
    },
    RulesEmpty,
    RuleRow {
        rule: Rule,
        total: usize,
    },
}

impl ResourceVirtualRow {
    fn key(&self) -> String {
        match self {
            Self::SummaryCard { .. } => "summary-card".to_owned(),
            Self::GeoHeader { .. } => "geo-header".to_owned(),
            Self::GeoRow(f) => format!("geo:{}", f.name),
            Self::ProviderHeader { .. } => "provider-header".to_owned(),
            Self::ProviderEmpty => "provider-empty".to_owned(),
            Self::ProviderRow(p) => format!("provider:{}:{}", p.provider_type, p.name),
            Self::RulesHeader { .. } => "rules-header".to_owned(),
            Self::RulesEmpty => "rules-empty".to_owned(),
            Self::RuleRow { rule, .. } => format!("rule:{}", rule.id),
        }
    }
}

pub fn resources_page() -> AnyElement {
    let ui = use_app();
    let layout = use_layout();
    let alive = use_lifetime();
    let owner = current_route_owner();

    let query = signal(String::new());
    let lookup = signal(String::new());
    let lookup_open = signal(false);
    let lookup_result: Signal<Option<LookupResult>> = signal(None);
    let lookup_error = signal(String::new());
    let lookup_busy = signal(false);
    let manual: Signal<Option<ManualRuleContext>> = signal(None);
    let provider_key: Signal<Option<SelectedProviderKey>> = signal(None);
    let geodata_sel: Signal<Option<GeodataFile>> = signal(None);
    let selected_rule: Signal<Option<Rule>> = signal(None);
    let runtime_rules_open = signal(false);
    let order_draft: Signal<Option<OrderDraft>> = signal(None);
    let section = signal("rules".to_owned());

    let lookup_gen: Rc<Cell<u64>> = Rc::new(Cell::new(0));
    let after_lookup: Rc<RefCell<Option<ManualRuleContext>>> = Rc::new(RefCell::new(None));

    let c_reorder = ui.client.clone();
    use_draft_guard(
        move || order_draft.get_untracked().is_some(),
        move || order_draft.set(None),
        move || c_reorder.is_pending("rules.reorder"),
    );

    let close_lookup: Rc<dyn Fn()> = {
        let lg = lookup_gen.clone();
        Rc::new(move || {
            lg.set(lg.get() + 1);
            batch(|| {
                lookup_open.set(false);
                lookup_busy.set(false);
                lookup_error.set(String::new());
            });
        })
    };

    // Watch resource_intent
    {
        let u_eff = ui.clone();
        let ow = owner;
        effect(move || {
            if let Some(intent) = u_eff.resource_intent.get() {
                if u_eff.route() != ow {
                    return;
                }
                untracked(|| {
                    if !u_eff.consume_resource_intent(intent.id) {
                        return;
                    }
                    if intent.kind == ResourceIntentKind::Lookup {
                        batch(|| {
                            lookup_result.set(None);
                            lookup_error.set(String::new());
                            lookup_open.set(true);
                        });
                    } else {
                        manual.set(Some(ManualRuleContext {
                            domain: None,
                            destination_ip: None,
                            proxy: None,
                            connection_id: None,
                        }));
                    }
                });
            }
        });
    }

    let is_busy_fn = {
        let u = ui.clone();
        Rc::new(move || {
            u.client.pending() > 0
                || !u.client.domains().fresh_domains(&[
                    DomainName::Config,
                    DomainName::Rules,
                    DomainName::Providers,
                    DomainName::Geodata,
                ])
        })
    };

    let move_rule: Rc<dyn Fn(String, isize)> = {
        let u = ui.clone();
        let bfn = is_busy_fn.clone();
        Rc::new(move |id, delta| {
            if !u.client.domains().has_untracked(&[DomainName::Config]) {
                return;
            }
            let cur_rev = u.client.config_revision_untracked();
            let draft_cur = order_draft.get_untracked();
            if draft_cur.as_ref().is_some_and(|d| d.revision != cur_rev) || bfn() {
                return;
            }
            let mut ids = draft_cur
                .as_ref()
                .map(|d| d.ids.clone())
                .unwrap_or_else(|| {
                    u.client.with_rules_untracked(|rd| {
                        rd.map(|d| d.rules.iter().map(|r| r.id.clone()).collect())
                            .unwrap_or_default()
                    })
                });
            let Some(from) = ids.iter().position(|r| r == &id) else {
                return;
            };
            let to_i = from as isize + delta;
            if to_i < 0 || (to_i as usize) >= ids.len() {
                return;
            }
            ids.swap(from, to_i as usize);
            let rev = draft_cur.map(|d| d.revision).unwrap_or(cur_rev);
            order_draft.set(Some(OrderDraft { ids, revision: rev }));
        })
    };

    let save_order: Rc<dyn Fn()> = {
        let u = ui.clone();
        let al = alive.clone();
        let bfn = is_busy_fn.clone();
        Rc::new(move || {
            let Some(sub) = order_draft.get_untracked() else {
                return;
            };
            if !u.client.domains().has_untracked(&[DomainName::Config]) {
                return;
            }
            if sub.revision != u.client.config_revision_untracked() || bfn() {
                return;
            }
            let u_r = u.clone();
            let al_r = al.clone();
            let sub_cmp = sub.clone();
            let msg = u_r.tr("规则设置已保存", "Rule settings saved");
            u.client.spawn_task(async move {
                let res = u_r
                    .client
                    .run_raw(
                        "rules.reorder",
                        json!({ "ids": sub.ids, "expectedRevision": sub.revision }),
                        Some(msg),
                    )
                    .await;
                if al_r.get() && res.is_some() && order_draft.get_untracked() == Some(sub_cmp) {
                    order_draft.set(None);
                }
            });
        })
    };

    let run_lookup: Rc<dyn Fn()> = {
        let u = ui.clone();
        let al = alive.clone();
        let lg = lookup_gen.clone();
        Rc::new(move || {
            let l_q = lookup.get_untracked();
            let has_prof = u
                .client
                .with_config_untracked(|c| c.is_some_and(|x| x.active_profile.is_some()));
            if lookup_busy.get_untracked() || l_q.trim().is_empty() || !has_prof {
                return;
            }
            let ticket = lg.get() + 1;
            lg.set(ticket);
            batch(|| {
                lookup_busy.set(true);
                lookup_error.set(String::new());
            });
            let u_r = u.clone();
            let al_r = al.clone();
            let lg_r = lg.clone();
            u.client.spawn_task(async move {
                let res = u_r
                    .client
                    .send("rules.lookup", json!({ "query": l_q }))
                    .await;
                if al_r.get() && lookup_open.get_untracked() && lg_r.get() == ticket {
                    batch(|| {
                        lookup_busy.set(false);
                        match res {
                            Ok(val) => match serde_json::from_value::<LookupResult>(val) {
                                Ok(parsed) => {
                                    lookup_result.set(Some(parsed));
                                    lookup_error.set(String::new());
                                }
                                Err(e) => {
                                    lookup_result.set(None);
                                    lookup_error.set(format!("Invalid response payload: {e}"));
                                }
                            },
                            Err(err) => {
                                lookup_result.set(None);
                                lookup_error.set(err);
                            }
                        }
                    });
                }
            });
        })
    };

    let import_rules: Rc<dyn Fn()> = {
        let u = ui.clone();
        let al = alive;
        Rc::new(move || {
            let rev = u.client.config_revision_untracked();
            let u_r = u.clone();
            let al_r = al.clone();
            u.client.spawn_task(async move {
                let file: Option<Option<ImportedFile>> = u_r
                    .client
                    .run_typed("platform.importFile", json!({}), None)
                    .await;
                if al_r.get()
                    && let Some(Some(f)) = file
                {
                    let msg = u_r.tr("规则已导入", "Rules imported");
                    let _ = u_r
                        .client
                        .run_raw(
                            "rules.import",
                            json!({ "content": f.content, "expectedRevision": rev }),
                            Some(msg),
                        )
                        .await;
                }
            });
        })
    };

    let busy_memo = computed({
        let bfn = is_busy_fn.clone();
        move || bfn()
    });
    let section_counts = computed({
        let c = ui.client.clone();
        move || {
            let rules_len = c.with_rules(|r| r.map_or(0, |d| d.rules.len()));
            let prov_len = c.with_providers(|p| p.map_or(0, |d| d.providers.len()));
            let geo_len = c.with_geodata(|g| g.map_or(0, |d| d.geodata.len()));
            (rules_len, prov_len + geo_len)
        }
    });

    // Build flat virtualized list items with O(N) rule indexing (zero client.state()).
    let rows_memo = computed({
        let u = ui.clone();
        move || {
            let wide = layout.get().sidebar;
            let show_resources = !wide || section.with(|s| s == "resources");
            let show_rules = !wide || section.with(|s| s == "rules");
            let q = query.get();
            let draft_now = order_draft.get();

            let (has_active, mode) = u.client.with_config(|c| {
                c.map(|x| (x.active_profile.is_some(), x.mode.clone()))
                    .unwrap_or((false, String::new()))
            });
            let engine_loaded = u.client.with_status(|s| s.is_some_and(|x| x.engine_loaded));
            let summary_name = u
                .client
                .with_summary(|s| s.and_then(|x| x.active_profile_name.clone()))
                .unwrap_or_else(|| u.tr("未选择", "Not selected"));

            let (rules_total, rules_enabled, runtime_rules_count, ordered_rules) =
                u.client.with_rules(|rd| {
                    let Some(rd) = rd else {
                        return (0usize, 0usize, None, Vec::new());
                    };
                    let total = rd.rules.len();
                    let enabled = rd.rules.iter().filter(|r| r.enabled).count();
                    let rt_count = rd.runtime_rules.as_ref().map(Vec::len);
                    let list = if !show_rules {
                        Vec::new()
                    } else if let Some(ref d) = draft_now {
                        let by_id: HashMap<&str, &Rule> =
                            rd.rules.iter().map(|r| (r.id.as_str(), r)).collect();
                        d.ids
                            .iter()
                            .enumerate()
                            .filter_map(|(ord, id)| {
                                let r = *by_id.get(id.as_str())?;
                                let mut c = r.clone();
                                c.order = ord;
                                matches_rule(&c, &q).then_some(c)
                            })
                            .collect()
                    } else {
                        rd.rules
                            .iter()
                            .filter(|r| matches_rule(r, &q))
                            .cloned()
                            .collect()
                    };
                    (total, enabled, rt_count, list)
                });

            let (providers_total, filtered_providers) = u.client.with_providers(|pd| {
                let Some(pd) = pd else {
                    return (0usize, Vec::new());
                };
                let total = pd.providers.len();
                let list = if show_resources {
                    pd.providers
                        .iter()
                        .filter(|p| matches_provider(p, &q))
                        .cloned()
                        .collect()
                } else {
                    Vec::new()
                };
                (total, list)
            });

            let (geo_total, geo_available, filtered_geo) = u.client.with_geodata(|gd| {
                let Some(gd) = gd else {
                    return (0usize, 0usize, Vec::new());
                };
                let total = gd.geodata.len();
                let avail = gd.geodata.iter().filter(|f| f.exists).count();
                let list = if show_resources {
                    gd.geodata
                        .iter()
                        .filter(|f| matches_geodata(f, &q))
                        .cloned()
                        .collect()
                } else {
                    Vec::new()
                };
                (total, avail, list)
            });

            let mut items = Vec::with_capacity(
                1 + filtered_geo.len() + filtered_providers.len() + ordered_rules.len() + 6,
            );
            items.push(ResourceVirtualRow::SummaryCard {
                engine_loaded,
                mode,
                summary_name,
                rules_enabled,
                rules_total,
                runtime_rules_count,
                providers_total,
                geo_available,
                geo_total,
            });

            if show_resources {
                items.push(ResourceVirtualRow::GeoHeader {
                    available: geo_available,
                    total: geo_total,
                });
                for file in filtered_geo {
                    items.push(ResourceVirtualRow::GeoRow(file));
                }
                items.push(ResourceVirtualRow::ProviderHeader {
                    count: filtered_providers.len(),
                });
                if filtered_providers.is_empty() {
                    items.push(ResourceVirtualRow::ProviderEmpty);
                } else {
                    for prov in filtered_providers {
                        items.push(ResourceVirtualRow::ProviderRow(Rc::new(prov)));
                    }
                }
            }

            if show_rules {
                items.push(ResourceVirtualRow::RulesHeader {
                    count: rules_total,
                    has_active,
                });
                if ordered_rules.is_empty() {
                    items.push(ResourceVirtualRow::RulesEmpty);
                } else {
                    for rule in ordered_rules {
                        items.push(ResourceVirtualRow::RuleRow {
                            rule,
                            total: rules_total,
                        });
                    }
                }
            }
            items
        }
    });

    let top_structure = computed({
        let u = ui.clone();
        move || {
            let l = layout.get();
            (l.sidebar, l.inset.to_bits(), u.chinese.get(), dark())
        }
    });

    // Keep top search/tabs and virtual list persistently mounted across keystrokes and rule updates.
    let main_view = {
        let ui_main = ui.clone();
        let mv_fn = move_rule;
        let sv_ord = save_order;
        let imp_fn = import_rules;
        dynamic(move || {
            let (wide, inset_bits, _zh, _is_dark) = top_structure.get();
            let inset_h = f32::from_bits(inset_bits);

            untracked(|| {
                let u = ui_main.clone();
                let mut page_col = view().flex_1().min_h_0().px(px(inset_h)).pt(px(inset_h));

                if wide {
                    let u_tabs = u.clone();
                    let sec_tabs = dynamic(move || {
                        let (r_cnt, res_cnt) = section_counts.get();
                        segmented_tabs(
                            vec![
                                TabOption::with_count(
                                    "rules",
                                    u_tabs.tr("配置规则", "Profile rules"),
                                    r_cnt,
                                ),
                                TabOption::with_count("resources", "Provider / GeoData", res_cnt),
                            ],
                            move || section.get(),
                            move |val| section.set(val),
                            Some("resources-section"),
                            false,
                            SegmentWidth::inline_if(
                                layout.get().usable >= 440.0 * font_scale().max(1.0),
                            ),
                            false,
                        )
                    });
                    page_col = page_col.child(view().mb(px(12.0)).child(sec_tabs));
                }

                page_col = page_col.child(view().mb(px(12.0)).child(search_field(
                    Some("resources-search"),
                    Some(u.t("搜索资源", "Search resources")),
                    query,
                    u.tr(
                        "输入资源名、规则、路径、类型或状态",
                        "Search resource, rule, path, type or status",
                    ),
                    false,
                    None,
                )));

                let ui_cell_outer = u.clone();
                let mv_outer = mv_fn.clone();
                let imp_outer = imp_fn.clone();
                let virtual_list = list(
                    move || rows_memo.with(Vec::len),
                    move |pos| {
                        let u_cell = ui_cell_outer.clone();
                        let mv_cell = mv_outer.clone();
                        let imp_cell = imp_outer.clone();
                        // Row-level memo skips rebuilding unchanged visible rows via PartialEq.
                        let row_memo =
                            computed(move || rows_memo.with(|r| r.get(pos.index()).cloned()));
                        let menu_open = item_menu_state(move || {
                            row_memo.with(|r| r.as_ref().map(ResourceVirtualRow::key))
                        });
                        dynamic(move || {
                            let Some(item) = row_memo.get() else {
                                return view().into_element();
                            };
                            let u = u_cell.clone();
                            let inner: AnyElement = match item {
                                ResourceVirtualRow::SummaryCard {
                                    engine_loaded,
                                    mode,
                                    summary_name,
                                    rules_enabled,
                                    rules_total,
                                    runtime_rules_count,
                                    providers_total,
                                    geo_available,
                                    geo_total,
                                } => {
                                    let mut sum_items = vec![
                                        detail_row(
                                            None,
                                            u.t("引擎配置", "Engine configuration"),
                                            if engine_loaded {
                                                u.t("已加载", "Loaded")
                                            } else {
                                                u.t("未加载", "Not loaded")
                                            },
                                            Some(if engine_loaded {
                                                StatusTone::Success
                                            } else {
                                                StatusTone::Neutral
                                            }),
                                            false,
                                            false,
                                        ),
                                        detail_row(
                                            None,
                                            u.t("当前模式", "Current mode"),
                                            match mode.as_str() {
                                                "rule" => u.t("规则", "Rule"),
                                                "global" => u.t("全局", "Global"),
                                                _ => u.t("直连", "Direct"),
                                            },
                                            Some(StatusTone::Neutral),
                                            false,
                                            false,
                                        ),
                                        detail_row(
                                            None,
                                            u.t("配置规则", "Profile rules"),
                                            format!("{rules_enabled}/{rules_total}"),
                                            None,
                                            false,
                                            false,
                                        ),
                                    ];
                                    if let Some(rt_len) = runtime_rules_count {
                                        sum_items.push(detail_row(
                                            None,
                                            u.t("内核运行规则", "Engine runtime rules"),
                                            rt_len.to_string(),
                                            None,
                                            false,
                                            false,
                                        ));
                                        sum_items.push(action_button(ActionProps {
                                            id: Some("runtime-rule-details".to_owned()),
                                            label: u.tr("查看内核规则", "View engine rules"),
                                            kind: ActionKind::Secondary,
                                            small: true,
                                            on_press: Rc::new(move || runtime_rules_open.set(true)),
                                            ..Default::default()
                                        }));
                                    }
                                    sum_items.push(detail_row(
                                        None,
                                        "Provider",
                                        providers_total.to_string(),
                                        None,
                                        false,
                                        false,
                                    ));
                                    sum_items.push(detail_row(
                                        None,
                                        "GeoData",
                                        format!("{geo_available}/{geo_total}"),
                                        None,
                                        false,
                                        false,
                                    ));
                                    card(
                                        Some(u.t("规则运行状态", "Rule runtime status")),
                                        Some(&summary_name),
                                        None,
                                        false,
                                        sum_items,
                                    )
                                }
                                ResourceVirtualRow::GeoHeader { available, total } => view()
                                    .min_h(px(40.0))
                                    .mt(px(12.0))
                                    .px(px(4.0))
                                    .flex_row()
                                    .items_center()
                                    .child(
                                        text("GeoData")
                                            .role(AccessibilityRole::Header)
                                            .flex_1()
                                            .text_size(px(font_section()))
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(Palette::TEXT),
                                    )
                                    .child(hint_text(
                                        format!("{available}/{total} {}", u.t("可用", "available")),
                                        false,
                                    ))
                                    .into_element(),
                                ResourceVirtualRow::GeoRow(file) => {
                                    let f_tap = file.clone();
                                    let mut f_card = nsh_base::button()
                                        .focus_visible(focus_ring)
                                        .accessibility_label(file.name.clone())
                                        .min_h(px(68.0))
                                        .pl(px(14.0))
                                        .pr(px(12.0))
                                        .flex_row()
                                        .items_center()
                                        .gap(px(11.0))
                                        .border_1()
                                        .border_color(Palette::BORDER)
                                        .rounded(px(radius_card()))
                                        .border_curve(BorderCurve::Continuous)
                                        .bg(Palette::PANEL)
                                        .hover(|s| s.bg(Palette::hover()))
                                        .active(|s| s.bg(Palette::SOFT))
                                        .on_press(move || geodata_sel.set(Some(f_tap.clone())))
                                        .child(icon_tile(
                                            IconName::FileText,
                                            false,
                                            Some(if file.exists {
                                                Palette::SUCCESS
                                            } else {
                                                Palette::DANGER
                                            }),
                                        ))
                                        .child(
                                            view()
                                                .flex_1()
                                                .min_w_0()
                                                .gap(px(3.0))
                                                .child(
                                                    text(file.name)
                                                        .number_of_lines(1)
                                                        .text_size(px(font_sm()))
                                                        .font_weight(FontWeight::SEMIBOLD)
                                                        .text_color(Palette::TEXT),
                                                )
                                                .child(
                                                    view()
                                                        .flex_row()
                                                        .items_center()
                                                        .gap(px(8.0))
                                                        .child(badge(
                                                            None,
                                                            if file.exists {
                                                                u.tr("可用", "Available")
                                                            } else {
                                                                u.tr("缺失", "Missing")
                                                            },
                                                            Some(if file.exists {
                                                                StatusTone::Success
                                                            } else {
                                                                StatusTone::Danger
                                                            }),
                                                            false,
                                                            false,
                                                        ))
                                                        .child(hint_text(
                                                            bytes(file.bytes.unwrap_or(0) as f64),
                                                            false,
                                                        )),
                                                ),
                                        )
                                        .child(icon(IconName::ChevronRight, 15.0, Palette::MUTED));
                                    f_card = apply_finish(f_card, FinishKind::Card);
                                    f_card.into_element()
                                }
                                ResourceVirtualRow::ProviderHeader { count } => view()
                                    .min_h(px(40.0))
                                    .mt(px(12.0))
                                    .px(px(4.0))
                                    .flex_row()
                                    .items_center()
                                    .child(
                                        text("Provider")
                                            .role(AccessibilityRole::Header)
                                            .flex_1()
                                            .text_size(px(font_section()))
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(Palette::TEXT),
                                    )
                                    .child(hint_text(count.to_string(), false))
                                    .into_element(),
                                ResourceVirtualRow::ProviderEmpty => empty_state(
                                    IconName::Database,
                                    u.tr(
                                        "当前订阅没有 Provider",
                                        "This subscription has no providers",
                                    ),
                                    None,
                                    None,
                                ),
                                ResourceVirtualRow::ProviderRow(prov) => {
                                    let pending_reqs = u.client.pending_requests();
                                    let busy_now = busy_memo.get();
                                    let pname = prov.name.clone();
                                    let ptype = prov.provider_type.clone();
                                    provider_card_view(
                                        menu_open,
                                        &u,
                                        &prov,
                                        &pending_reqs,
                                        busy_now,
                                        Rc::new(move || {
                                            provider_key.set(Some(SelectedProviderKey {
                                                name: pname.clone(),
                                                provider_type: ptype.clone(),
                                            }));
                                        }),
                                    )
                                }
                                ResourceVirtualRow::RulesHeader { count, has_active } => {
                                    let busy_now = busy_memo.get();
                                    let imp_click = imp_cell.clone();
                                    view()
                                        .min_h(px(control_height() + 16.0))
                                        .mt(px(12.0))
                                        .px(px(4.0))
                                        .flex_wrap()
                                        .flex_row()
                                        .items_center()
                                        .gap(px(8.0))
                                        .child(
                                            text(u.tr("配置规则", "Profile rules"))
                                                .role(AccessibilityRole::Header)
                                                .flex_1()
                                                .text_size(px(font_section()))
                                                .font_weight(FontWeight::SEMIBOLD)
                                                .text_color(Palette::TEXT),
                                        )
                                        .child(
                                            text(format!("{count} {}", u.t("条", "rules")))
                                                .text_size(px(font_note()))
                                                .tabular_nums()
                                                .text_color(Palette::MUTED),
                                        )
                                        .child(action_button(ActionProps {
                                            label: u.tr("导入规则", "Import rules"),
                                            kind: ActionKind::Secondary,
                                            small: true,
                                            disabled: busy_now || !has_active,
                                            on_press: Rc::new(move || imp_click()),
                                            ..Default::default()
                                        }))
                                        .child(action_button(ActionProps {
                                            label: u.tr("添加", "Add"),
                                            icon: Some(IconName::Plus),
                                            kind: ActionKind::Secondary,
                                            small: true,
                                            disabled: !has_active,
                                            on_press: Rc::new(move || {
                                                manual.set(Some(ManualRuleContext {
                                                    domain: None,
                                                    destination_ip: None,
                                                    proxy: None,
                                                    connection_id: None,
                                                }));
                                            }),
                                            ..Default::default()
                                        }))
                                        .into_element()
                                }
                                ResourceVirtualRow::RulesEmpty => empty_state(
                                    IconName::Database,
                                    u.tr(
                                        "当前配置没有可编辑规则",
                                        "This profile has no editable rules",
                                    ),
                                    None,
                                    None,
                                ),
                                ResourceVirtualRow::RuleRow { rule, total } => {
                                    let busy_now = busy_memo.get();
                                    rule_row_view(
                                        menu_open,
                                        &u,
                                        &rule,
                                        total,
                                        busy_now,
                                        mv_cell.clone(),
                                        Rc::new(move |rule_c| selected_rule.set(Some(rule_c))),
                                    )
                                }
                            };
                            view().w_full().pb(px(8.0)).child(inner).into_element()
                        })
                    },
                )
                .test_id("resources-list")
                .keys(move || {
                    rows_memo
                        .with(|list| list.iter().map(ResourceVirtualRow::key).collect::<Vec<_>>())
                })
                .estimated_item_size(px(68.0))
                .content_padding_bottom(px(16.0))
                .flex_1()
                .min_h_0();

                page_col = page_col.child(virtual_list);

                let u_ord = u.clone();
                let save_o_outer = sv_ord.clone();
                let draft_bar = when(
                    move || order_draft.with(Option::is_some),
                    move || {
                        let u_d = u_ord.clone();
                        let save_o = save_o_outer.clone();
                        dynamic(move || {
                            let Some(d) = order_draft.get() else {
                                return view().into_element();
                            };
                            let order_conflict = d.revision != u_d.client.config_revision();
                            let busy_now = busy_memo.get();
                            view()
                                .py(px(12.0))
                                .gap(px(8.0))
                                .border_t_1()
                                .border_color(Palette::BORDER)
                                .child(hint_text(
                                    if order_conflict {
                                        u_d.tr(
                                            "配置已变化，无法提交旧顺序。放弃预览后重新排列。",
                                            "Configuration changed. Discard this preview and reorder the current rules.",
                                        )
                                    } else {
                                        u_d.tr(
                                            "规则顺序预览，尚未保存。",
                                            "Rule order preview; not saved yet.",
                                        )
                                    },
                                    order_conflict,
                                ))
                                .child(action_row(vec![
                                    action_button(ActionProps {
                                        id: Some("discard-rule-order".to_owned()),
                                        label: u_d.tr("放弃排序", "Discard order"),
                                        kind: ActionKind::Secondary,
                                        on_press: Rc::new(move || order_draft.set(None)),
                                        ..Default::default()
                                    }),
                                    action_button(ActionProps {
                                        id: Some("save-rule-order".to_owned()),
                                        label: u_d.tr("保存顺序", "Save order"),
                                        kind: ActionKind::Primary,
                                        icon: Some(IconName::Save),
                                        loading: u_d.client.is_pending("rules.reorder"),
                                        disabled: order_conflict || busy_now,
                                        on_press: save_o.clone(),
                                        ..Default::default()
                                    }),
                                ]))
                                .into_element()
                        })
                    },
                );

                page_col.child(draft_bar).into_element()
            })
        })
    };

    // Modals: Runtime rules, Selected rule detail, Lookup, Selected provider, Geodata detail
    let ui_modals = ui;
    let overlay_el = dynamic(move || {
        let u = ui_modals.clone();
        let mut stack = view();

        if runtime_rules_open.get() {
            let rrules = u
                .client
                .domains()
                .rules()
                .and_then(|r| r.runtime_rules)
                .unwrap_or_default();
            let items: Vec<AnyElement> = rrules
                .into_iter()
                .map(|r| {
                    let line = [r.rule_type, r.payload, r.target]
                        .into_iter()
                        .filter(|s| !s.is_empty())
                        .collect::<Vec<_>>()
                        .join(",");
                    let ui_cp = u.clone();
                    let ln_cp = line.clone();
                    let cp_msg = u.tr("已复制规则", "Rule copied");
                    view()
                        .min_h(px(64.0))
                        .py(px(8.0))
                        .flex_row()
                        .items_center()
                        .gap(px(8.0))
                        .child(view().flex_1().min_w_0().child(code_block(&line, Some(2))))
                        .child(action_button(ActionProps {
                            label: u.tr("复制", "Copy"),
                            kind: ActionKind::Ghost,
                            small: true,
                            on_press: Rc::new(move || copy_text(&ui_cp, &ln_cp, &cp_msg)),
                            ..Default::default()
                        }))
                        .into_element()
                })
                .collect();
            stack = stack.child(dialog_modal(DialogProps {
                title: u.tr("内核运行规则", "Engine runtime rules"),
                subtitle: None,
                on_close: Rc::new(move || runtime_rules_open.set(false)),
                footer: None,
                content: vec![
                    scroll()
                        .max_h(px(360.0))
                        .child(view().children(items))
                        .into_element(),
                ],
            }));
        }

        if let Some(sr) = selected_rule.get() {
            let ui_cp = u.clone();
            let ln_cp = sr.line.clone();
            let cp_msg = u.tr("已复制规则", "Rule copied");
            stack = stack.child(dialog_modal(DialogProps {
                title: u.tr("规则详情", "Rule details"),
                subtitle: None,
                on_close: Rc::new(move || selected_rule.set(None)),
                footer: Some(action_row(vec![
                    action_button(ActionProps {
                        label: u.tr("关闭", "Close"),
                        kind: ActionKind::Secondary,
                        on_press: Rc::new(move || selected_rule.set(None)),
                        ..Default::default()
                    }),
                    action_button(ActionProps {
                        label: u.tr("复制完整规则", "Copy full rule"),
                        kind: ActionKind::Secondary,
                        on_press: Rc::new(move || copy_text(&ui_cp, &ln_cp, &cp_msg)),
                        ..Default::default()
                    }),
                ])),
                content: vec![
                    detail_row(
                        None,
                        u.t("状态", "Status"),
                        if sr.enabled {
                            u.t("启用", "Enabled")
                        } else {
                            u.t("停用", "Disabled")
                        },
                        Some(if sr.enabled {
                            StatusTone::Success
                        } else {
                            StatusTone::Neutral
                        }),
                        false,
                        false,
                    ),
                    scroll()
                        .max_h(px(280.0))
                        .child(code_block(&sr.line, None))
                        .into_element(),
                ],
            }));
        }

        if lookup_open.get() {
            let (has_prof, mode_str) = u.client.with_config(|c| {
                c.map(|x| (x.active_profile.is_some(), x.mode.clone()))
                    .unwrap_or((false, String::new()))
            });
            let lg = lookup_gen.clone();

            let mut fp = FieldProps::with_signal(u.tr("域名或 IP", "Domain or IP"), lookup);
            fp.id = Some("rule-lookup-query".to_owned());
            fp.placeholder = Some("example.com / 203.0.113.1".to_owned());
            fp.clearable = true;
            fp.return_key_type = ReturnKeyType::Search;
            fp.disabled = lookup_busy.get();
            fp.on_submit = Some(run_lookup.clone());
            fp.on_change = Rc::new(move |val| {
                lg.set(lg.get() + 1);
                batch(|| {
                    lookup.set(val);
                    lookup_result.set(None);
                    lookup_error.set(String::new());
                });
            });

            let u_res = u.clone();
            let cl_lkp = close_lookup.clone();
            let al_ref = after_lookup.clone();
            let res_and_err = dynamic(move || {
                let mut col = view().gap(px(8.0));
                if let Some(res) = lookup_result.get() {
                    let mut res_box = view()
                        .p(px(12.0))
                        .gap(px(8.0))
                        .border_1()
                        .border_color(if res.matched {
                            Palette::SUCCESS
                        } else {
                            Palette::BORDER
                        })
                        .bg(Palette::SOFT)
                        .rounded(px(radius_lg()))
                        .border_curve(BorderCurve::Continuous)
                        .child(hint_text(
                            if res.matched {
                                u_res.tr("匹配到规则", "Rule matched")
                            } else {
                                u_res.tr("未匹配规则", "No rule matched")
                            },
                            false,
                        ))
                        .child(code_block(res.rule_line.as_deref().unwrap_or("—"), None))
                        .child(detail_row(
                            None,
                            u_res.t("输入类型", "Input type"),
                            &res.input_kind,
                            None,
                            false,
                            false,
                        ));
                    if res.resolution_attempted {
                        res_box = res_box.child(detail_row(
                            None,
                            u_res.t("解析 IP", "Resolved IP"),
                            res.resolved_ip
                                .as_deref()
                                .unwrap_or_else(|| u_res.t("未能解析", "Unresolved")),
                            None,
                            false,
                            false,
                        ));
                    }
                    let cl_c = cl_lkp.clone();
                    let al_c = al_ref.clone();
                    let r_c = res.clone();
                    res_box = res_box
                        .child(detail_row(
                            None,
                            u_res.t("目标", "Target"),
                            &res.target,
                            None,
                            false,
                            false,
                        ))
                        .child(action_button(ActionProps {
                            label: u_res.tr("添加针对此地址的规则", "Add a rule for this address"),
                            kind: ActionKind::Secondary,
                            on_press: Rc::new(move || {
                                let ctx = if r_c.input_kind == "domain" {
                                    ManualRuleContext {
                                        domain: Some(r_c.query.clone()),
                                        destination_ip: r_c.resolved_ip.clone(),
                                        proxy: None,
                                        connection_id: None,
                                    }
                                } else {
                                    ManualRuleContext {
                                        domain: None,
                                        destination_ip: Some(r_c.query.clone()),
                                        proxy: None,
                                        connection_id: None,
                                    }
                                };
                                *al_c.borrow_mut() = Some(ctx);
                                cl_c();
                                if let Some(ctx_open) = al_c.borrow_mut().take() {
                                    manual.set(Some(ctx_open));
                                }
                            }),
                            ..Default::default()
                        }));
                    col = col.child(res_box);
                }
                let err_now = lookup_error.get();
                if !err_now.is_empty() {
                    col = col.child(page_error(Some("rule-lookup-error"), err_now, true));
                }
                col.into_element()
            });

            let mut l_content = vec![text_field(fp)];
            if mode_str != "rule" {
                l_content.push(hint_text(
                    u.tr(
                        "当前不是规则模式，查询结果不会改变实际连接路径。",
                        "The current mode is not Rule. Lookup does not change the actual route.",
                    ),
                    false,
                ));
            }
            l_content.push(res_and_err.into_element());

            let u_lbtn = u.clone();
            let rl_fn = run_lookup.clone();
            let lookup_footer = dynamic(move || {
                let l_busy = lookup_busy.get();
                let empty = lookup.with(|s| s.trim().is_empty());
                action_button(ActionProps {
                    label: u_lbtn.tr("查询", "Look up"),
                    kind: ActionKind::Primary,
                    icon: Some(IconName::Search),
                    loading: l_busy,
                    disabled: l_busy || empty || !has_prof,
                    on_press: rl_fn.clone(),
                    ..Default::default()
                })
            })
            .into_element();

            stack = stack.child(dialog_modal(DialogProps {
                title: u.tr("规则查询", "Rule lookup"),
                subtitle: Some(u.tr(
                    "预览当前配置的规则匹配结果",
                    "Preview rule matching for the active profile",
                )),
                on_close: close_lookup.clone(),
                footer: Some(lookup_footer),
                content: l_content,
            }));
        }

        if let Some(pk) = provider_key.get()
            && let Some(prov) = u.client.with_providers(|pd| {
                pd.and_then(|d| {
                    d.providers
                        .iter()
                        .find(|p| p.name == pk.name && p.provider_type == pk.provider_type)
                        .cloned()
                })
            })
        {
            let rt_avail = u.client.domains().providers().and_then(|d| {
                d.runtime_availability.and_then(|list| {
                    list.into_iter().find(|item| {
                        item.name == prov.name && item.provider_type == prov.provider_type
                    })
                })
            });
            let pending_reqs = u.client.pending_requests();
            let busy_now = is_busy_fn();
            let refreshing = pending_reqs.iter().any(|(cmd, payload)| {
                cmd == "providers.refresh"
                    && payload.get("name").and_then(Value::as_str) == Some(prov.name.as_str())
                    && payload.get("providerType").and_then(Value::as_str)
                        == Some(prov.provider_type.as_str())
            });

            let mut p_content = vec![provider_details_view(
                &u,
                &prov,
                rt_avail.as_ref(),
                refreshing,
            )];
            if rt_avail.as_ref().is_some_and(|r| !r.available) {
                p_content.push(page_error(
                    Some(&format!(
                        "provider-detail-runtime-{}-{}",
                        prov.provider_type, prov.name
                    )),
                    rt_avail
                        .as_ref()
                        .and_then(|r| r.reason.clone())
                        .unwrap_or_else(|| {
                            u.tr("当前内核资源不可用", "The engine resource is unavailable")
                        }),
                    false,
                ));
            }
            if prov.provider_type == "proxy" && rt_avail.as_ref().is_none_or(|r| r.available) {
                let mut m_list = Vec::new();
                for mem in &prov.members {
                    let is_testing = pending_reqs.iter().any(|(cmd, payload)| {
                        cmd == "providers.testProxy"
                            && payload.get("provider").and_then(Value::as_str)
                                == Some(prov.name.as_str())
                            && payload.get("name").and_then(Value::as_str)
                                == Some(mem.name.as_str())
                    });
                    let mut m_sub = view().flex_row().items_center().gap(px(4.0)).child(badge(
                        None,
                        match mem.alive {
                            None => u.tr("未测试", "Not tested"),
                            Some(true) => u.tr("可用", "Available"),
                            Some(false) => u.tr("不可用", "Unavailable"),
                        },
                        Some(match mem.alive {
                            None => StatusTone::Neutral,
                            Some(true) => StatusTone::Success,
                            Some(false) => StatusTone::Danger,
                        }),
                        false,
                        false,
                    ));
                    if mem.alive == Some(true) {
                        let d_txt = mem
                            .delay_ms
                            .map(|d| format!("{d} ms"))
                            .unwrap_or_else(|| "— ms".to_owned());
                        m_sub = m_sub.child(hint_text(d_txt, false));
                    }
                    let c_tp = u.client.clone();
                    let pv_n = prov.name.clone();
                    let mb_n = mem.name.clone();
                    m_list.push(
                        view()
                            .min_h(px(50.0))
                            .pl(px(10.0))
                            .pr(px(8.0))
                            .flex_row()
                            .items_center()
                            .gap(px(8.0))
                            .child(
                                view()
                                    .flex_1()
                                    .min_w_0()
                                    .child(
                                        text(mem.name.clone())
                                            .number_of_lines(1)
                                            .text_size(px(font_xs()))
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(Palette::TEXT),
                                    )
                                    .child(m_sub),
                            )
                            .child(icon_button(IconBtnProps {
                                id: Some(format!("test-provider-{}-{}", prov.name, mem.name)),
                                icon: IconName::Zap,
                                label: u.tr("测速", "Test latency"),
                                large: false,
                                loading: is_testing,
                                disabled: busy_now,
                                on_press: Rc::new(move || {
                                    if !busy_now {
                                        let c = c_tp.clone();
                                        let p = pv_n.clone();
                                        let m = mb_n.clone();
                                        c_tp.spawn_task(async move {
                                            let _ = c
                                                .run(
                                                    "providers.testProxy",
                                                    json!({ "provider": p, "name": m }),
                                                )
                                                .await;
                                        });
                                    }
                                }),
                            }))
                            .into_element(),
                    );
                }
                p_content.push(
                    scroll()
                        .max_h(px(320.0))
                        .child(view().children(m_list))
                        .into_element(),
                );
            }

            stack = stack.child(dialog_modal(DialogProps {
                title: prov.name.clone(),
                subtitle: Some(format!(
                    "{} · {}",
                    prov.provider_type,
                    prov.vehicle_type.as_deref().unwrap_or("")
                )),
                on_close: Rc::new(move || provider_key.set(None)),
                footer: None,
                content: p_content,
            }));
        }

        if let Some(gf) = geodata_sel.get() {
            stack = stack.child(dialog_modal(DialogProps {
                title: gf.name,
                subtitle: Some(if gf.exists {
                    u.tr("文件可用", "File available")
                } else {
                    u.tr("文件缺失", "File missing")
                }),
                on_close: Rc::new(move || geodata_sel.set(None)),
                footer: None,
                content: vec![
                    detail_row(
                        None,
                        u.t("状态", "Status"),
                        if gf.exists {
                            u.t("已安装", "Installed")
                        } else {
                            u.t("缺失", "Missing")
                        },
                        Some(if gf.exists {
                            StatusTone::Success
                        } else {
                            StatusTone::Danger
                        }),
                        false,
                        false,
                    ),
                    detail_row(
                        None,
                        u.t("大小", "Size"),
                        bytes(gf.bytes.unwrap_or(0) as f64),
                        None,
                        false,
                        false,
                    ),
                    detail_row(
                        None,
                        u.t("更新时间", "Updated"),
                        timestamp(gf.updated_at.as_deref()),
                        None,
                        false,
                        false,
                    ),
                    hint_text(u.tr("文件路径", "File path"), false),
                    code_block(&gf.path, None),
                ],
            }));
        }

        stack.into_element()
    });

    view()
        .flex_1()
        .min_h_0()
        .child(main_view)
        .child(overlay_el)
        .child(when(
            move || manual.get().is_some(),
            move || manual_rule_dialog(manual.get(), Rc::new(move || manual.set(None))),
        ))
        .into_element()
}

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use std::rc::Rc;

use nsh_core::prelude::*;
use serde_json::json;

use crate::model::{DomainInterest, DomainName, ProxyGroup, Rule};

use super::context::{use_app, use_domain_interests, use_lifetime};
use super::controls::{
    ActionKind, ActionProps, ChoiceOption, ChoiceRow, DialogProps, FieldProps, SegmentWidth,
    TabOption, action_button, action_row, check_box, dialog_modal, segmented_tabs, select_menu,
    text_field,
};
use super::icons::IconName;
use super::page_error::page_error;
use super::surface::{code_block, hint_text, loading_view};
use super::tokens::{Palette, radius_lg, spacing};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ManualRuleContext {
    pub domain: Option<String>,
    pub destination_ip: Option<String>,
    pub proxy: Option<String>,
    pub connection_id: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum RuleKind {
    Domain,
    DomainSuffix,
    IpCidr,
}

impl RuleKind {
    fn as_str(self) -> &'static str {
        match self {
            Self::Domain => "domain",
            Self::DomainSuffix => "domain-suffix",
            Self::IpCidr => "ip-cidr",
        }
    }

    fn from_str(s: &str) -> Self {
        match s {
            "domain-suffix" => Self::DomainSuffix,
            "ip-cidr" => Self::IpCidr,
            _ => Self::Domain,
        }
    }

    fn line_prefix(self) -> &'static str {
        match self {
            Self::Domain => "DOMAIN",
            Self::DomainSuffix => "DOMAIN-SUFFIX",
            Self::IpCidr => "IP-CIDR",
        }
    }
}

fn first_usable_target(groups: &[ProxyGroup]) -> String {
    groups
        .iter()
        .find(|g| !g.name.eq_ignore_ascii_case("GLOBAL"))
        .map(|g| g.name.clone())
        .unwrap_or_else(|| "DIRECT".to_owned())
}

fn normalize_ip_cidr(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    let (ip, prefix) = if let Some((ip_part, prefix_part)) = trimmed.split_once('/') {
        let ip = ip_part.trim().parse::<IpAddr>().ok()?;
        let prefix = prefix_part.trim().parse::<u8>().ok()?;
        let max_prefix = if ip.is_ipv4() { 32 } else { 128 };
        if prefix > max_prefix {
            return None;
        }
        (ip, prefix)
    } else {
        let ip = trimmed.parse::<IpAddr>().ok()?;
        let prefix = if ip.is_ipv4() { 32 } else { 128 };
        (ip, prefix)
    };
    let net = match ip {
        IpAddr::V4(v4) => {
            let mask = if prefix == 0 {
                0u32
            } else {
                !0u32 << (32 - prefix)
            };
            IpAddr::V4(Ipv4Addr::from(u32::from(v4) & mask))
        }
        IpAddr::V6(v6) => {
            let mask = if prefix == 0 {
                0u128
            } else {
                !0u128 << (128 - prefix)
            };
            IpAddr::V6(Ipv6Addr::from(u128::from(v6) & mask))
        }
    };
    Some(format!("{net}/{prefix}"))
}

fn normalize_selector_value(kind: RuleKind, raw: &str) -> Option<String> {
    match kind {
        RuleKind::Domain => {
            let v = raw.trim().trim_end_matches('.');
            if v.is_empty() || v.contains(['/', ',', '\n', '\r']) || v.parse::<IpAddr>().is_ok() {
                return None;
            }
            Some(v.to_ascii_lowercase())
        }
        RuleKind::DomainSuffix => {
            let v = raw.trim().trim_end_matches('.').trim_start_matches('.');
            if v.is_empty() || v.contains(['/', ',', '\n', '\r']) || v.parse::<IpAddr>().is_ok() {
                return None;
            }
            Some(v.to_ascii_lowercase())
        }
        RuleKind::IpCidr => normalize_ip_cidr(raw),
    }
}

fn rule_line_selector(line: &str) -> Option<(RuleKind, String)> {
    let mut parts = line.split(',').map(str::trim);
    let kind = match parts.next()?.to_ascii_uppercase().as_str() {
        "DOMAIN" => RuleKind::Domain,
        "DOMAIN-SUFFIX" => RuleKind::DomainSuffix,
        "IP-CIDR" | "IP-CIDR6" => RuleKind::IpCidr,
        _ => return None,
    };
    let value = normalize_selector_value(kind, parts.next()?)?;
    Some((kind, value))
}

fn find_conflict(rules: &[Rule], kind: RuleKind, raw_value: &str) -> Option<Rule> {
    let normalized = normalize_selector_value(kind, raw_value)?;
    rules
        .iter()
        .find(|r| rule_line_selector(&r.line) == Some((kind, normalized.clone())))
        .cloned()
}

pub fn manual_rule_dialog(
    context: Option<ManualRuleContext>,
    on_close: Rc<dyn Fn()>,
) -> AnyElement {
    let ui = use_app();
    let alive = use_lifetime();
    let domain_hint = context.as_ref().and_then(|c| c.domain.clone());
    let ip_hint = context.as_ref().and_then(|c| c.destination_ip.clone());
    let conn_id = context.as_ref().and_then(|c| c.connection_id.clone());

    let initial_kind = if domain_hint.is_some() {
        RuleKind::Domain
    } else if ip_hint.is_some() {
        RuleKind::IpCidr
    } else {
        RuleKind::Domain
    };
    let initial_val = domain_hint
        .clone()
        .or_else(|| ip_hint.clone())
        .unwrap_or_default();

    let baseline = ui.client.config_revision();

    let kind = signal(initial_kind);
    let value = signal(initial_val);
    let target = signal(String::new());
    let disconnect = signal(true);
    let submitting = signal(false);
    let save_error = signal(String::new());

    use_domain_interests(|| {
        vec![
            DomainInterest::from(DomainName::Rules),
            DomainInterest::from(DomainName::Summary),
        ]
    });

    let ui_tgt = ui.clone();
    effect(move || {
        if !target.get().is_empty() {
            return;
        }
        let Some(summary) = ui_tgt.client.domains().summary() else {
            return;
        };
        let proxy_pref = context
            .as_ref()
            .and_then(|c| c.proxy.as_deref())
            .filter(|p| *p == "DIRECT" || summary.groups.iter().any(|g| g.name == *p));
        target.set(
            proxy_pref
                .map(ToOwned::to_owned)
                .unwrap_or_else(|| first_usable_target(&summary.groups)),
        );
    });

    let preview = computed(move || {
        format!(
            "{},{},{}",
            kind.get().line_prefix(),
            value.get().trim(),
            target.get()
        )
    });

    let ui_ready = ui.clone();
    let ready = computed(move || {
        ui_ready
            .client
            .domains()
            .has(&[DomainName::Rules, DomainName::Summary])
    });

    let ui_conf = ui.clone();
    let conflict = computed(move || {
        let r = ui_conf.client.domains().rules()?;
        find_conflict(&r.rules, kind.get(), &value.get())
    });

    let ui_save_check = ui.clone();
    let can_save = computed(move || {
        ready.get()
            && ui_save_check.client.domains().has(&[DomainName::Config])
            && !submitting.get()
            && ui_save_check.client.pending() == 0
            && ui_save_check.client.config_revision() == baseline
            && !value.get().trim().is_empty()
            && !target.get().trim().is_empty()
    });

    let guarded_close: Rc<dyn Fn()> = {
        let ui_close = ui.clone();
        let inner_close = on_close.clone();
        Rc::new(move || {
            if submitting.get_untracked() || ui_close.client.is_pending("rules.add") {
                return;
            }
            inner_close();
        })
    };

    let save_action: Rc<dyn Fn()> = {
        let ui_save = ui.clone();
        let on_close_save = on_close.clone();
        let conn_for_save = conn_id.clone();
        let al_save = alive.clone();
        Rc::new(move || {
            if !can_save.get() || submitting.get() {
                return;
            }
            batch(|| {
                submitting.set(true);
                save_error.set(String::new());
            });
            let ui_run = ui_save.clone();
            let close_cb = on_close_save.clone();
            let cid = conn_for_save.clone();
            let al_run = al_save.clone();
            let base_rev = baseline;
            let k = kind.get();
            let match_val = value.get().trim().to_owned();
            let tgt = target.get();
            let is_conflict = conflict.get_untracked().is_some();
            let should_close = cid.is_some() && disconnect.get_untracked();
            ui_save.client.spawn_task(async move {
                let warn_before = ui_run.client.warning_seq();
                let res = ui_run
                    .client
                    .send(
                        "rules.add",
                        json!({
                            "matchKind": k.as_str(),
                            "value": match_val,
                            "target": tgt,
                            "expectedRevision": base_rev,
                            "connectionId": if should_close { cid } else { None },
                            "disconnectAfterSave": should_close,
                        }),
                    )
                    .await;
                if !al_run.get() {
                    return;
                }
                submitting.set(false);
                match res {
                    Ok(val) => {
                        let close_err = val
                            .get("connectionCloseError")
                            .and_then(|v| v.as_str())
                            .map(str::trim)
                            .filter(|s| !s.is_empty());
                        if let Some(err_msg) = close_err {
                            ui_run.client.push_warning(err_msg);
                        } else if ui_run.client.warning_seq() == warn_before {
                            let mutation_kind = val
                                .pointer("/applied/mutation/kind")
                                .and_then(|v| v.as_str());
                            let updated = match mutation_kind {
                                Some("updated" | "reenabled" | "unchanged") => true,
                                Some("added") => false,
                                _ => is_conflict,
                            };
                            ui_run.client.push_notice(if updated {
                                ui_run.tr("已更新规则目标", "Updated existing rule target")
                            } else {
                                ui_run.tr("已保存手写规则", "Saved manual rule")
                            });
                        }
                        close_cb();
                    }
                    Err(err) => {
                        save_error.set(err);
                    }
                }
            });
        })
    };

    let ui_cancel = ui.clone();
    let close_cancel = guarded_close.clone();
    let ui_f = ui.clone();
    let save_btn_cb = save_action.clone();
    let footer = action_row(vec![
        dynamic(move || {
            let busy = submitting.get() || ui_cancel.client.is_pending("rules.add");
            action_button(ActionProps {
                id: None,
                label: ui_cancel.tr("取消", "Cancel"),
                kind: ActionKind::Secondary,
                disabled: busy,
                on_press: close_cancel.clone(),
                ..Default::default()
            })
        })
        .into_element(),
        dynamic(move || {
            let enabled = can_save.get();
            let busy = submitting.get() || ui_f.client.is_pending("rules.add");
            let scb = save_btn_cb.clone();
            action_button(ActionProps {
                id: None,
                label: if conflict.get().is_some() {
                    ui_f.tr("更新规则", "Update rule")
                } else {
                    ui_f.tr("保存规则", "Save rule")
                },
                kind: ActionKind::Primary,
                icon: Some(IconName::Save),
                loading: busy,
                disabled: !enabled || busy,
                on_press: scb,
                ..Default::default()
            })
        })
        .into_element(),
    ]);

    let ui_body = ui.clone();
    let domain_h2 = domain_hint.clone();
    let ip_h2 = ip_hint.clone();
    let conn_2 = conn_id.clone();
    let save_submit = save_action.clone();

    let body = dynamic(move || {
        if !ready.get() {
            let err = ui_body
                .client
                .domains()
                .error_domains(&[DomainName::Rules, DomainName::Summary]);
            let mut col = view().w_full().gap(px(spacing::SM));
            if err.is_empty() {
                col = col.child(loading_view(
                    ui_body.tr("正在读取规则与策略组…", "Loading rules and policy groups…"),
                ));
            } else {
                let ui_r = ui_body.clone();
                col = col
                    .child(page_error(Some("manual-rule-read-error"), err, true))
                    .child(action_button(ActionProps {
                        id: None,
                        label: ui_body.tr("重试", "Retry"),
                        kind: ActionKind::Secondary,
                        on_press: Rc::new(move || {
                            ui_r.client
                                .domains()
                                .retry_domains(&[DomainName::Rules, DomainName::Summary]);
                        }),
                        ..Default::default()
                    }));
            }
            return col.into_element();
        }

        let summary = ui_body.client.domains().summary().unwrap_or_default();
        let mut tgt_opts = vec![ChoiceOption::simple("DIRECT", "DIRECT")];
        for g in &summary.groups {
            if !g.name.eq_ignore_ascii_case("GLOBAL") {
                tgt_opts.push(ChoiceOption::simple(g.name.clone(), g.name.clone()));
            }
        }

        let d_h = domain_h2.clone();
        let i_h = ip_h2.clone();
        let tabs_el = segmented_tabs(
            vec![
                TabOption::simple("domain", ui_body.tr("精确域名", "Exact domain")),
                TabOption::simple("domain-suffix", ui_body.tr("域名后缀", "Domain suffix")),
                TabOption::simple("ip-cidr", "IP/CIDR"),
            ],
            move || kind.get().as_str().to_owned(),
            move |next| {
                let k = RuleKind::from_str(&next);
                batch(|| {
                    kind.set(k);
                    save_error.set(String::new());
                    if k == RuleKind::IpCidr
                        && let Some(ref ip) = i_h
                    {
                        value.set(ip.clone());
                    } else if k != RuleKind::IpCidr
                        && let Some(ref d) = d_h
                    {
                        value.set(d.clone());
                    }
                });
            },
            None,
            submitting.get(),
            SegmentWidth::Full,
            false,
        );

        let mut fp = FieldProps::with_signal(ui_body.tr("匹配内容", "Match value"), value);
        fp.id = Some("manual-rule-value".to_owned());
        fp.disabled = submitting.get();
        fp.return_key_type = ReturnKeyType::Done;
        fp.placeholder = Some(if kind.get() == RuleKind::IpCidr {
            "203.0.113.1/32".to_owned()
        } else {
            "example.com".to_owned()
        });
        fp.on_change = Rc::new(move |next| {
            batch(|| {
                value.set(next);
                save_error.set(String::new());
            });
        });
        let ss = save_submit.clone();
        fp.on_submit = Some(Rc::new(move || {
            if can_save.get() {
                ss();
            }
        }));
        let field_el = text_field(fp);

        let select_el = select_menu(
            None,
            ui_body.tr("目标策略", "Target"),
            move || target.get(),
            tgt_opts,
            submitting.get(),
            move |next| {
                batch(|| {
                    target.set(next);
                    save_error.set(String::new());
                });
            },
        );

        let preview_card = view()
            .p(px(spacing::SM))
            .gap(px(spacing::XXS))
            .border_1()
            .border_color(Palette::BORDER)
            .rounded(px(radius_lg()))
            .border_curve(BorderCurve::Continuous)
            .bg(Palette::SOFT)
            .child(hint_text(ui_body.tr("规则预览", "Rule preview"), false))
            .child(dynamic(move || code_block(preview.get(), None)));

        let ui_c = ui_body.clone();
        let conflict_hint = when(
            move || conflict.get().is_some(),
            move || {
                let c_entry = conflict.get().unwrap();
                let same_tgt = c_entry
                    .line
                    .split(',')
                    .nth(2)
                    .map(|s| s.trim().eq_ignore_ascii_case(&target.get()))
                    .unwrap_or(false);
                let msg = if same_tgt {
                    ui_c.tr(
                        "已有相同匹配和目标，将保留或重新启用现有规则。",
                        "An equivalent rule already exists; it will be retained or re-enabled.",
                    )
                } else {
                    format!(
                        "{} {}",
                        ui_c.tr(
                            "已有相同匹配规则，保存会更新该规则的目标。",
                            "A rule already matches this value. Saving updates its target."
                        ),
                        c_entry.line
                    )
                };
                hint_text(msg, false)
            },
        );

        let non_rule_hint = when(
            {
                let u = ui_body.clone();
                move || u.client.config().is_some_and(|c| c.mode != "rule")
            },
            {
                let u = ui_body.clone();
                move || {
                    hint_text(
                        u.tr(
                            "当前不是规则模式，保存后切换到规则模式才会按此规则路由。",
                            "Switch to Rule mode for this rule to affect routing.",
                        ),
                        false,
                    )
                }
            },
        );

        let mut col = view()
            .w_full()
            .gap(px(spacing::MD))
            .child(tabs_el)
            .child(field_el)
            .child(select_el)
            .child(preview_card)
            .child(conflict_hint)
            .child(non_rule_hint);

        if conn_2.is_some() {
            col = col.child(check_box(
                None,
                ui_body.tr(
                    "保存后断开此连接",
                    "Disconnect this connection after saving",
                ),
                None,
                move || disconnect.get(),
                submitting.get(),
                ChoiceRow::Plain,
                move |next| disconnect.set(next),
            ));
        }

        let ui_rev = ui_body.clone();
        col = col.child(when(
            move || {
                ui_rev.client.domains().has(&[DomainName::Config])
                    && ui_rev.client.config_revision() != baseline
            },
            {
                let u = ui_body.clone();
                move || {
                    hint_text(
                        u.tr(
                            "配置已变更，请关闭并重新打开规则编辑器。",
                            "Configuration changed. Close and reopen the rule editor.",
                        ),
                        true,
                    )
                }
            },
        ));

        col = col.child(when(
            move || !save_error.get().is_empty(),
            move || page_error(Some("manual-rule-save-error"), save_error.get(), true),
        ));

        col.into_element()
    });

    dialog_modal(DialogProps {
        title: ui.tr("添加手写规则", "Add manual rule"),
        subtitle: Some(ui.tr(
            "规则保存在配置中，优先于订阅规则匹配。",
            "Saved in configuration and evaluated before subscription rules.",
        )),
        on_close: guarded_close,
        footer: Some(footer),
        content: vec![body.into_element()],
    })
}

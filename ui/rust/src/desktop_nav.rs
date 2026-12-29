use std::rc::Rc;

use nsh_base::{button, tab, tabs, title_bar, tooltip};
use nsh_core::prelude::*;

use crate::layout::WorkspaceLayout;
use crate::ui::context::Page;
use crate::ui::icons::{IconName, icon_with_stroke};
use crate::ui::surface::focus_ring;
use crate::ui::tokens::{Palette, chrome, font_xs, radius, radius_control, radius_sm, spacing};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Destination {
    pub page: Page,
    pub zh: &'static str,
    pub en: &'static str,
    pub icon: IconName,
    pub keybinding: &'static str,
    pub test_id: &'static str,
}

pub const DESKTOP_PRIMARY: [Destination; 4] = [
    Destination {
        page: Page::Dashboard,
        zh: "概览",
        en: "Overview",
        icon: IconName::LayoutDashboard,
        keybinding: "mod+1",
        test_id: "nav-dashboard",
    },
    Destination {
        page: Page::Profiles,
        zh: "订阅",
        en: "Subscriptions",
        icon: IconName::Rss,
        keybinding: "mod+2",
        test_id: "nav-profiles",
    },
    Destination {
        page: Page::Proxies,
        zh: "节点",
        en: "Proxies",
        icon: IconName::GitBranch,
        keybinding: "mod+3",
        test_id: "nav-proxies",
    },
    Destination {
        page: Page::Traffic,
        zh: "流量",
        en: "Traffic",
        icon: IconName::Activity,
        keybinding: "mod+4",
        test_id: "nav-traffic",
    },
];

pub const DESKTOP_NETWORK: [Destination; 4] = [
    Destination {
        page: Page::Connections,
        zh: "连接",
        en: "Connections",
        icon: IconName::ListFilter,
        keybinding: "mod+5",
        test_id: "desktop-nav-connections",
    },
    Destination {
        page: Page::Resources,
        zh: "规则",
        en: "Rules",
        icon: IconName::Layers,
        keybinding: "mod+6",
        test_id: "desktop-nav-resources",
    },
    Destination {
        page: Page::Logs,
        zh: "日志",
        en: "Logs",
        icon: IconName::FileText,
        keybinding: "mod+7",
        test_id: "desktop-nav-logs",
    },
    Destination {
        page: Page::Diagnostics,
        zh: "诊断",
        en: "Diagnostics",
        icon: IconName::ShieldCheck,
        keybinding: "mod+8",
        test_id: "desktop-nav-diagnostics",
    },
];

pub const DESKTOP_SETTINGS: Destination = Destination {
    page: Page::Settings,
    zh: "设置",
    en: "Settings",
    icon: IconName::Settings,
    keybinding: "mod+,",
    test_id: "desktop-nav-settings",
};

pub fn desktop_shortcuts() -> Vec<(&'static str, Page)> {
    let mut out: Vec<(&'static str, Page)> = DESKTOP_PRIMARY
        .iter()
        .chain(DESKTOP_NETWORK.iter())
        .map(|d| (d.keybinding, d.page))
        .collect();
    out.push((DESKTOP_SETTINGS.keybinding, DESKTOP_SETTINGS.page));
    out
}

pub fn normalize_desktop_destination(page: Page) -> Page {
    match page {
        Page::Requests | Page::ActivityDetail => Page::Connections,
        Page::Tools => Page::Settings,
        Page::Editor | Page::ProfileDetail | Page::Converter => Page::Profiles,
        Page::ProxyGroup => Page::Proxies,
        Page::DnsDiagnostics => Page::Traffic,
        Page::AdvancedDiagnostics => Page::Diagnostics,
        p if p.is_settings_section()
            || matches!(p, Page::Privacy | Page::Mesh | Page::Overrides) =>
        {
            Page::Settings
        }
        other => other,
    }
}

pub fn desktop_group_title(page: Page) -> Option<(&'static str, &'static str)> {
    let normalized = normalize_desktop_destination(page);
    if DESKTOP_NETWORK.iter().any(|d| d.page == normalized) {
        Some(("网络", "Network"))
    } else {
        None
    }
}

pub fn desktop_root_pages() -> Vec<Page> {
    let mut out: Vec<Page> = DESKTOP_PRIMARY
        .iter()
        .chain(DESKTOP_NETWORK.iter())
        .map(|d| d.page)
        .collect();
    out.push(DESKTOP_SETTINGS.page);
    out.push(Page::Requests);
    out
}

fn nav_tooltip(label: &str, keybinding: &str) -> AnyElement {
    let mut bubble = view()
        .max_w(px(260.0))
        .px(px(spacing::SM))
        .py(px(4.0))
        .rounded(px(radius_sm()))
        .border_curve(BorderCurve::Continuous)
        .bg(Palette::POPOVER)
        .border_1()
        .border_color(Palette::BORDER)
        .flex_row()
        .items_center()
        .gap(px(spacing::SM))
        .child(
            text(label.to_owned())
                .text_size(px(font_xs()))
                .text_color(Palette::TEXT),
        );
    if is_desktop() {
        bubble = bubble.child(
            text(key_label(keybinding))
                .text_size(px(font_xs()))
                .tabular_nums()
                .text_color(Palette::MUTED),
        );
    }
    tooltip().child(bubble).into_element()
}

pub fn desktop_navigation(
    page: impl Fn() -> Page + 'static,
    layout: Memo<WorkspaceLayout>,
    is_zh: impl Fn() -> bool + 'static,
    version: impl Fn() -> String + 'static,
    connection: impl Fn() -> (&'static str, bool) + 'static,
    navigate: Rc<dyn Fn(Page)>,
    on_toggle: Rc<dyn Fn()>,
) -> AnyElement {
    let desktop = is_desktop();
    let geometry = computed(move || {
        let l = layout.get();
        (l.expanded, l.can_expand, l.sidebar_width)
    });

    // Telemetry only changes the footer. Keep tabs and keyboard focus mounted.
    let version = computed(version);
    let connection = computed(connection);
    dynamic(move || {
        let (exp, can_expand, width_val) = geometry.get();
        let zh = is_zh();
        let cur_page = page();

        let render_dest = |d: Destination| -> AnyElement {
            let nav = navigate.clone();
            let title_str = if zh { d.zh } else { d.en }.to_owned();
            let active = normalize_desktop_destination(cur_page) == d.page;
            let min_h = if desktop {
                if exp {
                    28.0_f32.max(18.0 * font_scale().max(1.0) + 10.0)
                } else {
                    36.0
                }
            } else if exp {
                44.0_f32.max(20.0 * font_scale().max(1.0) + 12.0)
            } else {
                44.0
            };

            let mut item = tab()
                .test_id(d.test_id)
                .accessibility_label(title_str.clone())
                .selected(active)
                .focus_visible(focus_ring)
                .on_press(move || nav(d.page))
                .min_h(px(min_h))
                .px(px(if exp {
                    if desktop { 8.0 } else { spacing::MD }
                } else {
                    0.0
                }))
                .flex_row()
                .items_center()
                .gap(px(if desktop { 9.0 } else { 10.0 }))
                .rounded(px(if desktop {
                    if exp { 6.0 } else { 8.0 }
                } else if exp {
                    9.0
                } else {
                    10.0
                }))
                .border_curve(BorderCurve::Continuous)
                .border_1()
                .border_color(if active {
                    Palette::BORDER
                } else {
                    AdaptiveColor::TRANSPARENT
                })
                .bg(if active {
                    Palette::SIDEBAR_ACCENT
                } else {
                    AdaptiveColor::TRANSPARENT
                });
            if exp {
                item = item.justify_start();
            } else {
                item = item
                    .justify_center()
                    .tooltip(nav_tooltip(&title_str, d.keybinding));
            }
            if !active {
                item = item.hover(|s| s.bg(Palette::hover()));
            }
            item = item.active(|s| s.bg(Palette::SOFT));
            item = item.child(icon_with_stroke(
                d.icon,
                if desktop && exp { 16.0 } else { 18.0 },
                if active {
                    Palette::TEXT
                } else {
                    Palette::MUTED
                },
                if active { 2.1 } else { 1.85 },
            ));
            if exp {
                item = item.child(
                    view().flex_1().min_w_0().child(
                        text(title_str)
                            .number_of_lines(1)
                            .text_color(if active {
                                Palette::TEXT
                            } else {
                                Palette::MUTED
                            })
                            .text_size(px(if desktop { 13.0 } else { 14.0 }))
                            .line_height(px(if desktop { 18.0 } else { 20.0 }))
                            .font_weight(if active {
                                if desktop {
                                    FontWeight::MEDIUM
                                } else {
                                    FontWeight::SEMIBOLD
                                }
                            } else if desktop {
                                FontWeight::NORMAL
                            } else {
                                FontWeight::MEDIUM
                            }),
                    ),
                );
            }
            item.into_element()
        };

        let tog_btn_cb = on_toggle.clone();
        let toggle_lbl = if exp {
            if zh {
                "收起导航栏"
            } else {
                "Collapse sidebar"
            }
        } else if zh {
            "展开导航栏"
        } else {
            "Expand sidebar"
        };
        let mut toggle_btn = button()
            .test_id("desktop-toggle-sidebar")
            .accessibility_label(toggle_lbl)
            .w(px(if desktop { 30.0 } else { 44.0 }))
            .h(px(if desktop { 30.0 } else { 44.0 }))
            .items_center()
            .justify_center()
            .rounded(px(radius_control()))
            .border_curve(BorderCurve::Continuous)
            .focus_visible(focus_ring)
            .hover(|s| s.bg(Palette::hover()))
            .active(|s| s.bg(Palette::SOFT))
            .on_press(move || tog_btn_cb())
            .child(icon_with_stroke(
                IconName::PanelLeft,
                18.0,
                Palette::MUTED,
                if exp { 2.0 } else { 1.85 },
            ));
        if !exp {
            toggle_btn = toggle_btn.tooltip(nav_tooltip(
                if zh {
                    "展开导航栏"
                } else {
                    "Expand sidebar"
                },
                "mod+b",
            ));
        }

        let top_bar_inner = view()
            .w_full()
            .flex_row()
            .items_center()
            .h(px(chrome::HEADER))
            .pl(px(if exp { 8.0 } else { 0.0 }))
            .pr(px(if exp { 8.0 } else { 0.0 }))
            .justify_center()
            .children(can_expand.then(|| {
                view()
                    .window_drag(false)
                    .w(px(if desktop { 30.0 } else { 44.0 }))
                    .child(toggle_btn)
            }))
            .children(exp.then(|| view().flex_1()));

        let top_bar = if desktop {
            title_bar().child(top_bar_inner).into_element()
        } else {
            top_bar_inner.into_element()
        };

        let net_header: AnyElement = if exp {
            text(if zh { "网络" } else { "Network" })
                .role(AccessibilityRole::Header)
                .pl(px(9.0))
                .pt(px(4.0))
                .pb(px(3.0))
                .text_size(px(font_xs()))
                .line_height(px(16.0))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(Palette::MUTED)
                .into_element()
        } else {
            view()
                .h(px(1.0))
                .mx(px(8.0))
                .my(px(2.0))
                .bg(Palette::SIDEBAR_BORDER)
                .into_element()
        };

        let nav_list = tabs()
            .accessibility_label(if zh { "导航" } else { "Navigation" })
            .flex_grow(1.0)
            .gap(px(if desktop { 10.0 } else { spacing::MD }))
            .child(
                view()
                    .gap(px(2.0))
                    .children(DESKTOP_PRIMARY.into_iter().map(render_dest)),
            )
            .child(
                view()
                    .gap(px(2.0))
                    .child(net_header)
                    .children(DESKTOP_NETWORK.into_iter().map(render_dest)),
            )
            .child(view().flex_1().min_h(px(8.0)))
            .child(
                view()
                    .gap(px(6.0))
                    .child(
                        view()
                            .h(px(1.0))
                            .mx(px(if exp { 4.0 } else { 8.0 }))
                            .bg(Palette::SIDEBAR_BORDER),
                    )
                    .child(render_dest(DESKTOP_SETTINGS)),
            );

        let mut sidebar = view()
            .test_id("desktop-sidebar")
            .w(px(width_val))
            .flex_shrink_0()
            .bg(Palette::SIDEBAR)
            .border_r_1()
            .border_color(Palette::SIDEBAR_BORDER)
            .child(top_bar)
            .child(
                scroll().flex_1().child(
                    view()
                        .flex_grow(1.0)
                        .px(px(8.0))
                        .pt(px(6.0))
                        .pb(px(10.0))
                        .child(nav_list),
                ),
            );

        if exp {
            sidebar = sidebar.child(dynamic(move || {
                let (st_lbl, is_conn) = connection.get();
                let ver = version.get();
                if st_lbl.is_empty() && ver.is_empty() {
                    return view().into_element();
                }
                let ver_text = if ver.is_empty() {
                    None
                } else {
                    let formatted = if ver.starts_with('v') {
                        ver
                    } else {
                        format!("v{ver}")
                    };
                    Some(
                        text(formatted)
                            .flex_shrink(1.0)
                            .min_w_0()
                            .max_w(px(88.0))
                            .number_of_lines(1)
                            .text_size(px(font_xs()))
                            .line_height(px(16.0))
                            .tabular_nums()
                            .text_color(Palette::MUTED)
                            .into_element(),
                    )
                };

                let footer = view()
                    .px(px(14.0))
                    .py(px(10.0))
                    .border_t_1()
                    .border_color(Palette::SIDEBAR_BORDER)
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .gap(px(8.0))
                    .child(
                        view()
                            .flex_1()
                            .min_w_0()
                            .flex_row()
                            .items_center()
                            .gap(px(6.0))
                            .child(view().w(px(7.0)).h(px(7.0)).rounded(px(radius::FULL)).bg(
                                if is_conn {
                                    Palette::SUCCESS
                                } else {
                                    Palette::FAINT
                                },
                            ))
                            .child(
                                text(st_lbl)
                                    .flex_shrink(1.0)
                                    .min_w_0()
                                    .number_of_lines(1)
                                    .text_size(px(font_xs()))
                                    .line_height(px(16.0))
                                    .text_color(Palette::MUTED),
                            ),
                    )
                    .children(ver_text);
                footer.into_element()
            }));
        }

        sidebar
    })
    .into_element()
}

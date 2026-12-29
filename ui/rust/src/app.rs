use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::rc::Rc;
use std::time::Duration;

use nsh_base::{button, nav_page, nav_stack, tab, tabs, title_bar};
use nsh_core::element::Reactive;
use nsh_core::prelude::*;
use serde_json::json;

use crate::client::CoreClient;
use crate::desktop_nav::{
    desktop_group_title, desktop_navigation, desktop_root_pages, desktop_shortcuts,
};
use crate::layout::{WorkspaceLayout, workspace_layout};
use crate::model::{DomainName, ThemeMode, VpnLifecycle};
use crate::page_data::page_domains;
use crate::pages;
use crate::ui::context::{
    AppContext, ConfirmationOptions, LeaveGuardFn, LeaveRegistration, PRIMARY_TABS, Page,
    ResourceIntent, ResourceIntentKind, Route, SETTINGS_SECTIONS, ScopedLayout, ScopedRoute,
    chinese_memo, confirm_action, page_measure, parent_page, provide_app_context, use_lifetime,
};
use crate::ui::controls::{
    ActionKind, ActionProps, IconBtnProps, ObjectCommand, SegmentWidth, TabOption, action_button,
    action_row, icon_button, object_menu, segmented_tabs,
};
use crate::ui::icons::{IconName, icon, icon_with_stroke};
use crate::ui::notifications::{
    NotificationCenter, NotificationTone, notification_viewport, provide_notifications,
};
use crate::ui::page_error::page_error;
use crate::ui::surface::{FinishKind, alert_banner, apply_finish, focus_ring, loading_view};
use crate::ui::tokens::{
    Palette, StatusTone, chrome, font_xs, radius_card, radius_control, spacing,
};
use crate::yaml_highlight::register_yaml_language;

#[derive(Clone, PartialEq)]
struct WorkspaceStack {
    key: String,
    routes: Signal<Vec<Route>>,
}

struct Workspaces {
    owner: Owner,
    stacks: RefCell<HashMap<String, WorkspaceStack>>,
    active: Signal<String>,
}

impl Workspaces {
    fn new(key: &str, root: Route) -> Self {
        let owner = Owner::current();
        let initial = WorkspaceStack {
            key: key.to_owned(),
            routes: signal(vec![root]),
        };
        let mut map = HashMap::new();
        map.insert(key.to_owned(), initial);
        Self {
            owner,
            stacks: RefCell::new(map),
            active: signal(key.to_owned()),
        }
    }

    fn current_stack(&self) -> WorkspaceStack {
        let key = self.active.get();
        self.stacks
            .borrow()
            .get(&key)
            .cloned()
            .expect("active workspace exists")
    }

    fn depth(&self) -> usize {
        self.current_stack().routes.with(|r| r.len())
    }

    fn route(&self) -> Route {
        self.current_stack().routes.with(|r| {
            r.last()
                .cloned()
                .unwrap_or_else(|| Route::new(Page::Dashboard))
        })
    }

    fn previous_route(&self) -> Option<Route> {
        self.current_stack()
            .routes
            .with(|r| (r.len() >= 2).then(|| r[r.len() - 2].clone()))
    }

    fn switch(&self, key: &str, make: impl FnOnce() -> Route) {
        if self.stacks.borrow().contains_key(key) {
            if self.active.get() != key {
                self.active.set(key.to_owned());
            }
            return;
        }
        let created = WorkspaceStack {
            key: key.to_owned(),
            routes: self.owner.run(|| signal(vec![make()])),
        };
        self.stacks.borrow_mut().insert(key.to_owned(), created);
        self.active.set(key.to_owned());
    }

    fn select_tab(&self, page: Page) {
        let key = page.as_str();
        if self.active.get() == key && self.depth() > 1 {
            // A task opened in a narrow window may be covering this tab when
            // the sidebar appears. Pressing its root must still get there.
            self.current_stack()
                .routes
                .update(|routes| routes.truncate(1));
        } else {
            self.switch(key, || Route::new(page));
        }
    }

    fn push(&self, route: Route) {
        let stack = self.current_stack();
        stack.routes.update(|list| list.push(route));
    }

    fn replace(&self, route: Route) {
        let stack = self.current_stack();
        stack.routes.update(|list| {
            if let Some(last) = list.last_mut() {
                *last = route;
            } else {
                list.push(route);
            }
        });
    }

    fn back(&self) {
        let stack = self.current_stack();
        stack.routes.update(|list| {
            if list.len() > 1 {
                list.pop();
            }
        });
    }
}

#[derive(Debug, Clone, PartialEq, Props)]
pub struct PawsAppProps {
    #[prop(default)]
    pub embedded_gateway: Prop<bool>,
}

#[component]
pub fn PawsApp(_props: PawsAppProps, _cx: Scope<NoEvent>) -> impl IntoElement {
    register_yaml_language();
    let client = CoreClient::new();
    paws_app_with_client(client)
}

fn window_layout(expanded: Option<bool>, page_max: f32) -> WorkspaceLayout {
    let sa = safe_area();
    let mut width = (window().width.0 - sa.left.0 - sa.right.0).max(0.0);
    // Landscape phones keep their tab bar and the same single-column page cap.
    if !is_desktop() && idiom() == nsh_core::platform::Idiom::Phone {
        width = width.min(page_measure(Page::Dashboard, false));
    }
    workspace_layout(width, is_desktop(), expanded, font_scale(), page_max)
}

pub fn paws_app_with_client(client: CoreClient) -> AnyElement {
    let root_owner = Owner::current();
    let notifications = NotificationCenter::new();
    provide_notifications(notifications.clone());

    let n_err = notifications.clone();
    let c_err = client.clone();
    let seen_err = Cell::new(0u64);
    effect(move || {
        let (seq, msg) = c_err.error_signal().get();
        if seq == 0 || seq == seen_err.get() || msg.is_empty() {
            return;
        }
        seen_err.set(seq);
        untracked(|| {
            n_err.publish(msg.clone(), NotificationTone::Danger);
            announce_for_accessibility(&msg);
        });
    });

    let n_warn = notifications.clone();
    let c_warn = client.clone();
    let seen_warn = Cell::new(0u64);
    effect(move || {
        let (seq, msg) = c_warn.warning_signal().get();
        if seq == 0 || seq == seen_warn.get() || msg.is_empty() {
            return;
        }
        seen_warn.set(seq);
        untracked(|| {
            n_warn.publish(msg.clone(), NotificationTone::Warning);
            announce_for_accessibility(&msg);
        });
    });

    let n_note = notifications.clone();
    let c_note = client.clone();
    let seen_note = Cell::new(0u64);
    effect(move || {
        let (seq, msg) = c_note.notice_signal().get();
        if seq == 0 || seq == seen_note.get() || msg.is_empty() {
            return;
        }
        seen_note.set(seq);
        untracked(|| {
            n_note.publish(msg, NotificationTone::Success);
        });
    });

    let n_cleanup = notifications.clone();
    cleanup(move || n_cleanup.dispose());

    let workspaces = Rc::new(Workspaces::new("dashboard", Route::new(Page::Dashboard)));
    let sidebar_expanded: Signal<Option<bool>> = signal(None);
    let layout = computed(move || window_layout(sidebar_expanded.get(), f32::INFINITY));

    let overlays = signal(0usize);
    let alive = use_lifetime();
    let import_intent = signal(0u64);
    let import_consumed = Rc::new(Cell::new(0u64));
    let resource_intent: Signal<Option<ResourceIntent>> = signal(None);
    let resource_consumed = Rc::new(Cell::new(0u64));
    let resource_sequence = Rc::new(Cell::new(0u64));
    let proxy_delay_loading = signal(false);
    let log_recording = signal(false);
    let log_recording_intent = signal(0u64);

    let leave_guards: Rc<RefCell<BTreeMap<String, Vec<LeaveGuardFn>>>> =
        Rc::new(RefCell::new(BTreeMap::new()));
    let leaving = Rc::new(Cell::new(false));

    let current_route = computed({
        let ws = workspaces.clone();
        move || ws.route()
    });

    let run_navigation = {
        let lg = leave_guards.clone();
        let lv = leaving.clone();
        let al = alive.clone();
        let ov = overlays;
        let c_nav = client.clone();
        move |action: Rc<dyn Fn()>| {
            if ov.get() > 0 || lv.get() {
                return;
            }
            let r = current_route.get();
            let key = format!("{}:{}", r.name.as_str(), r.query);
            let guards = lg.borrow().get(&key).cloned().unwrap_or_default();
            if guards.is_empty() {
                action();
                return;
            }
            lv.set(true);
            let lv_done = lv.clone();
            let al_check = al.clone();
            c_nav.spawn_task(async move {
                for guard in guards {
                    if !guard().await {
                        lv_done.set(false);
                        return;
                    }
                }
                lv_done.set(false);
                if al_check.get() {
                    action();
                }
            });
        }
    };

    let navigate_fn: Rc<dyn Fn(Page, Option<String>)> = {
        let ws = workspaces.clone();
        let req = run_navigation.clone();
        Rc::new(move |next: Page, query: Option<String>| {
            let q = query.unwrap_or_default();
            let cur = ws.route();
            if cur.name == next && cur.query == q {
                return;
            }
            let wide_nav = layout.get_untracked().sidebar;
            let ws_go = ws.clone();
            req(Rc::new(move || {
                if next.is_primary_tab() && q.is_empty() {
                    ws_go.switch(next.as_str(), || Route::new(next));
                    return;
                }
                let desktop_roots = desktop_root_pages();
                if wide_nav && desktop_roots.contains(&next) && q.is_empty() && ws_go.depth() == 1 {
                    ws_go.switch(next.as_str(), || Route::new(next));
                    return;
                }
                ws_go.push(Route::with_query(next, q.clone()));
            }));
        })
    };

    let switch_workspace_fn: Rc<dyn Fn(Page)> = {
        let ws = workspaces.clone();
        let req = run_navigation.clone();
        Rc::new(move |next: Page| {
            let cur = ws.route();
            if cur.name == next && cur.query.is_empty() {
                return;
            }
            let ws_go = ws.clone();
            req(Rc::new(move || {
                ws_go.select_tab(next);
            }));
        })
    };

    let switch_settings_section_fn: Rc<dyn Fn(Page)> = {
        let ws = workspaces.clone();
        let req = run_navigation.clone();
        Rc::new(move |section: Page| {
            if ws.route().name == section {
                return;
            }
            let ws_go = ws.clone();
            req(Rc::new(move || {
                // A narrow Pad can reach Settings from the hub, then widen.
                // Keep that stack so Back still returns to the original hub.
                ws_go.replace(Route::new(section));
            }));
        })
    };

    let back_fn: Rc<dyn Fn()> = {
        let ws = workspaces.clone();
        let req = run_navigation.clone();
        Rc::new(move || {
            let ws_go = ws.clone();
            let l_wide = layout.get().sidebar;
            req(Rc::new(move || {
                if ws_go.depth() > 1 {
                    ws_go.back();
                    return;
                }
                if !l_wide {
                    let cur = ws_go.route().name;
                    if let Some(parent) = parent_page(cur) {
                        if parent.is_primary_tab() {
                            ws_go.switch(parent.as_str(), || Route::new(parent));
                        } else {
                            ws_go.replace(Route::new(parent));
                        }
                    }
                }
            }));
        })
    };

    let switch_activity_fn: Rc<dyn Fn(Page)> = {
        let ws = workspaces.clone();
        let req = run_navigation.clone();
        Rc::new(move |mode: Page| {
            if mode == ws.route().name {
                return;
            }
            let ws_go = ws.clone();
            req(Rc::new(move || {
                if ws_go.depth() > 1 {
                    ws_go.replace(Route::new(mode));
                } else {
                    ws_go.switch(mode.as_str(), || Route::new(mode));
                }
            }));
        })
    };

    let refresh_profiles_fn: Rc<dyn Fn()> = {
        let c_ref = client.clone();
        let al_ref = alive.clone();
        let ch_ref = chinese_memo(&client);
        Rc::new(move || {
            let c_run = c_ref.clone();
            let c_spawn = c_ref.clone();
            let al = al_ref.clone();
            let zh = ch_ref.get();
            c_spawn.spawn_task(async move {
                if c_run.pending() > 0 {
                    return;
                }
                let attempted: HashSet<String> = c_run.with_profiles_untracked(|p| {
                    p.map(|d| {
                        d.profiles
                            .iter()
                            .filter(|prof| prof.has_source())
                            .map(|prof| prof.id.clone())
                            .collect()
                    })
                    .unwrap_or_default()
                });
                let warn_before = c_run.warning_seq();
                let res = c_run.run("profiles.refreshAll", json!({})).await;
                if !al.get()
                    || res.is_none()
                    || c_run.warning_seq() != warn_before
                    || !c_run
                        .domains()
                        .ready_for_command(&[DomainName::Config, DomainName::Profiles])
                {
                    return;
                }
                let failed = c_run.with_profiles_untracked(|p| {
                    p.map(|d| {
                        d.profiles
                            .iter()
                            .filter(|prof| {
                                attempted.contains(&prof.id) && prof.last_refresh_error.is_some()
                            })
                            .count()
                    })
                    .unwrap_or(0)
                });
                let total = attempted.len();
                let msg = if total > 0 {
                    if zh {
                        format!("全部订阅刷新完成：{} 成功，{} 失败", total - failed, failed)
                    } else {
                        format!(
                            "Subscriptions refreshed: {} succeeded, {} failed",
                            total - failed,
                            failed
                        )
                    }
                } else if zh {
                    "全部订阅没有可刷新的订阅".to_owned()
                } else {
                    "No subscriptions to refresh".to_owned()
                };
                if failed > 0 {
                    c_run.push_warning(msg);
                } else {
                    c_run.push_notice(msg);
                }
            });
        })
    };

    let register_before_leave: Rc<dyn Fn(Route, LeaveGuardFn) -> LeaveRegistration> = {
        let lg = leave_guards.clone();
        Rc::new(move |owner: Route, guard: LeaveGuardFn| {
            let key = format!("{}:{}", owner.name.as_str(), owner.query);
            let idx = {
                let mut map = lg.borrow_mut();
                let entry = map.entry(key.clone()).or_default();
                entry.push(guard);
                entry.len() - 1
            };
            let lg_rm = lg.clone();
            LeaveRegistration::new(move || {
                let mut map = lg_rm.borrow_mut();
                if let Some(list) = map.get_mut(&key) {
                    if idx < list.len() {
                        list.remove(idx);
                    }
                    if list.is_empty() {
                        map.remove(&key);
                    }
                }
            })
        })
    };

    let chinese = chinese_memo(&client);
    let ui_ctx = AppContext {
        owner: root_owner,
        client: client.clone(),
        current_route,
        alive: alive.clone(),
        navigate_fn,
        back_fn,
        refresh_profiles_fn,
        switch_activity_fn,
        register_before_leave,
        import_intent,
        import_consumed,
        resource_intent,
        resource_consumed,
        log_history: signal(false),
        log_recording,
        log_recording_intent,
        layout,
        overlays,
        view_state: Rc::new(RefCell::new(HashMap::new())),
        chinese,
    };
    provide_app_context(ui_ctx.clone());

    // Domain interests follow the current active route.
    let c_dom = client.clone();
    effect(move || {
        let p = current_route.get().name;
        untracked(|| {
            c_dom.domains().set_page_domains(page_domains(p));
        });
    });

    client.connect();

    // Apply appearance preference reactively.
    let c_theme = client.clone();
    effect(move || {
        let prefs = c_theme.preferences();
        let app = match ThemeMode::from_pref(&prefs.theme) {
            ThemeMode::Light => Appearance::Light,
            ThemeMode::Dark => Appearance::Dark,
            ThemeMode::System => Appearance::System,
        };
        set_color_scheme(app);
    });

    // Android / HarmonyOS back button support.
    let ui_back = ui_ctx.clone();
    let ws_back = workspaces.clone();
    on_back_press(move || {
        if overlays.get() > 0 {
            return false;
        }
        let l_wide = layout.get().sidebar;
        let cur = current_route.get().name;
        let can_b = ws_back.depth() > 1 || (!l_wide && parent_page(cur).is_some());
        if can_b {
            ui_back.back();
            true
        } else {
            false
        }
    });

    if is_desktop() {
        for (shortcut, target) in desktop_shortcuts() {
            let sw = switch_workspace_fn.clone();
            on_key(shortcut, move |_| sw(target));
        }
        on_key("mod+b", move |_| {
            let l = layout.get();
            if l.can_expand {
                sidebar_expanded.set(Some(!l.expanded));
            }
        });
        let ui_r = ui_ctx.clone();
        on_key("mod+r", move |_| {
            let p = ui_r.page();
            if p == Page::Editor {
                return;
            }
            if p == Page::Profiles {
                ui_r.refresh_profiles();
            } else {
                ui_r.client.domains().retry_domains(page_domains(p));
            }
        });
    }

    // Build shell layout.
    let c_nav = client.clone();
    let sw_nav = switch_workspace_fn.clone();
    let sidebar_el = when(
        move || layout.get().sidebar,
        move || {
            let c1 = c_nav.clone();
            let c2 = c_nav.clone();
            let ch = chinese;
            let sw = sw_nav.clone();
            desktop_navigation(
                move || current_route.get().name,
                layout,
                move || ch.get(),
                move || c1.with_summary(|s| s.map(|x| x.app_version.clone()).unwrap_or_default()),
                move || {
                    c2.with_status(|st| {
                        let Some(st) = st else {
                            return ("", false);
                        };
                        let connected = st.vpn_running
                            && st.network_protected
                            && VpnLifecycle::from_status(&st.vpn_lifecycle)
                                == VpnLifecycle::Connected;
                        let label = match (ch.get(), connected, st.vpn_running) {
                            (true, true, _) => "已连接",
                            (true, _, true) => "处理中",
                            (true, _, _) => "未连接",
                            (false, true, _) => "Connected",
                            (false, _, true) => "Updating",
                            (false, _, _) => "Disconnected",
                        };
                        (label, connected)
                    })
                },
                sw,
                Rc::new(move || {
                    let cur = layout.get().expanded;
                    sidebar_expanded.set(Some(!cur));
                }),
            )
        },
    );

    let header_has_retry = computed({
        let c = client.clone();
        move || {
            let p = current_route.get().name;
            let doms = page_domains(p);
            !doms.is_empty() && c.domains().has(doms) && !c.domains().error_domains(doms).is_empty()
        }
    });
    let has_connections = computed({
        let c = client.clone();
        move || c.with_connections(|d| d.is_some_and(|x| !x.connections.is_empty()))
    });
    let has_requests = computed({
        let c = client.clone();
        move || c.with_requests(|d| d.is_some_and(|x| !x.request_history.is_empty()))
    });
    let has_logs = computed({
        let c = client.clone();
        move || c.with_logs(|d| d.is_some_and(|x| !x.logs.is_empty()))
    });

    // Header chrome + trailing toolbar actions.
    let header_el = dynamic({
        let ui_h = ui_ctx.clone();
        let ws_h = workspaces.clone();
        let res_seq = resource_sequence.clone();
        move || {
            let u = ui_h.clone();
            let l = layout.get();
            let wide = l.sidebar;
            let p = current_route.get().name;
            let depth = ws_h.depth();
            // The system buttons share the desktop title bar with our commands.
            let controls = if is_desktop() {
                let area = nsh_core::element::desktop::current_window().title_bar();
                (area.left.0 - l.sidebar_width).max(0.0) + area.right.0
            } else {
                0.0
            };
            let available = (l.usable - controls) / font_scale().max(1.0);
            let compact = if is_desktop() {
                available < 540.0
            } else {
                available < if u.chinese.get() { 320.0 } else { 420.0 }
            };
            let can_back = depth > 1 || (!wide && parent_page(p).is_some());
            let back_title = if depth > 1 {
                ws_h.previous_route()
                    .map(|prev| {
                        if prev.name == Page::ProxyGroup && !prev.query.is_empty() {
                            if prev.query.eq_ignore_ascii_case("GLOBAL") {
                                u.tr("全局节点", "Global nodes")
                            } else {
                                prev.query
                            }
                        } else {
                            let (zh_p, en_p) = prev.name.title_pair();
                            u.tr(zh_p, en_p)
                        }
                    })
                    .unwrap_or_default()
            } else {
                parent_page(p)
                    .map(|pp| u.tr(pp.title_pair().0, pp.title_pair().1))
                    .unwrap_or_default()
            };

            let mut left_items: Vec<AnyElement> = Vec::new();
            if can_back {
                let u_b = u.clone();
                let mut back_btn = button()
                    .test_id("nav-back")
                    .accessibility_label(u.tr("返回", "Back"))
                    .min_h(px(if is_desktop() { 32.0 } else { 44.0 }))
                    .min_w(px(if is_desktop() { 28.0 } else { 44.0 }))
                    .max_w(px(l.usable * 0.32))
                    .flex_row()
                    .items_center()
                    .gap(px(4.0))
                    .pr(px(8.0))
                    .rounded(px(radius_control()))
                    .focus_visible(focus_ring)
                    .hover(|s| s.bg(Palette::hover()))
                    .active(|s| s.bg(Palette::SOFT))
                    .on_press(move || u_b.back())
                    .child(icon(IconName::ArrowLeft, 18.0, Palette::ACCENT));
                if !is_desktop() && available >= 280.0 && !back_title.is_empty() {
                    back_btn = back_btn.child(
                        text(back_title)
                            .min_w_0()
                            .flex_shrink(1.0)
                            .number_of_lines(1)
                            .text_size(px(14.0))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(Palette::ACCENT),
                    );
                }
                left_items.push(back_btn.into_element());
            }

            if wide
                && !compact
                && let Some((gzh, en_group)) = desktop_group_title(p)
            {
                left_items.push(
                    view()
                        .flex_row()
                        .items_center()
                        .gap(px(6.0))
                        .child(
                            text(u.tr(gzh, en_group))
                                .text_size(px(14.0))
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(Palette::MUTED),
                        )
                        .child(icon(IconName::ChevronRight, 13.0, Palette::FAINT))
                        .into_element(),
                );
            }

            let title_text = if wide && p.is_settings_section() {
                u.tr("设置", "Settings")
            } else if p == Page::ProxyGroup && !u.query().is_empty() {
                let q = u.query();
                if q.eq_ignore_ascii_case("GLOBAL") {
                    u.tr("全局节点", "Global nodes")
                } else {
                    q
                }
            } else {
                let (zh_t, en_t) = p.title_pair();
                u.tr(zh_t, en_t)
            };

            let u_tr = u.clone();
            let res_seq_tr = res_seq.clone();
            // Keep the menu on the route owner while its commands refresh.
            let menu_open = signal(false);
            let trailing_el = dynamic(move || {
                let trailing = build_header_trailing(
                    &u_tr,
                    p,
                    wide,
                    compact,
                    proxy_delay_loading,
                    &res_seq_tr,
                    menu_open,
                    header_has_retry,
                    has_connections,
                    has_requests,
                    has_logs,
                );
                view()
                    .flex_row()
                    .items_center()
                    .gap(px(8.0))
                    .flex_shrink_0()
                    .children(trailing)
            });

            let bar = view()
                .w_full()
                .h(px(chrome::HEADER))
                .px(px(l.inset))
                .border_b_1()
                .border_color(Palette::BORDER)
                .bg(Palette::BACKGROUND)
                .flex_row()
                .items_center()
                .gap(px(spacing::SM))
                .children(left_items)
                .child(
                    text(title_text)
                        .test_id("nav-title")
                        .role(AccessibilityRole::Header)
                        .flex_1()
                        .min_w_0()
                        .number_of_lines(1)
                        .text_size(px(17.0))
                        .line_height(px(24.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(Palette::TEXT),
                )
                .child(trailing_el);

            if is_desktop() {
                title_bar().child(bar).into_element()
            } else {
                bar.into_element()
            }
        }
    });

    // VPN unconfirmed banner
    let vpn_banner = when(
        {
            let c_u = client.clone();
            move || c_u.vpn_unconfirmed().is_some()
        },
        {
            let ui_v = ui_ctx.clone();
            move || {
                let c1 = ui_v.client.clone();
                let c2 = ui_v.client.clone();
                let actions = action_row(vec![
                    action_button(ActionProps {
                        id: Some("vpn-confirm".to_owned()),
                        label: ui_v.tr("确认状态", "Confirm operation"),
                        kind: ActionKind::Secondary,
                        small: true,
                        icon: Some(IconName::CircleCheck),
                        loading: ui_v.client.is_pending("vpn.confirm"),
                        disabled: ui_v.client.pending() > 0,
                        on_press: Rc::new(move || {
                            if let Some((req_id, _)) = c1.vpn_unconfirmed() {
                                let c = c1.clone();
                                let c_s = c1.clone();
                                c_s.spawn_task(async move {
                                    let _ =
                                        c.run("vpn.confirm", json!({ "requestId": req_id })).await;
                                });
                            }
                        }),
                        ..Default::default()
                    }),
                    action_button(ActionProps {
                        id: Some("vpn-recover".to_owned()),
                        label: ui_v.tr("停止并重新同步", "Stop and resynchronize"),
                        icon: Some(IconName::Stop),
                        kind: ActionKind::Stop,
                        small: true,
                        loading: ui_v.client.is_pending("vpn.recover"),
                        disabled: ui_v.client.pending() > 0,
                        on_press: Rc::new(move || {
                            if let Some((req_id, _)) = c2.vpn_unconfirmed() {
                                let c = c2.clone();
                                let c_s = c2.clone();
                                c_s.spawn_task(async move {
                                    let _ =
                                        c.run("vpn.recover", json!({ "requestId": req_id })).await;
                                });
                            }
                        }),
                        ..Default::default()
                    }),
                ]);
                view().px(px(spacing::LG)).py(px(spacing::SM)).child(alert_banner(
                    StatusTone::Warning,
                    Some(ui_v.t("VPN 操作尚未确认", "VPN operation unconfirmed")),
                    ui_v.tr(
                        "尚未收到原操作的最终回执。请确认原操作，或停止并重新同步；此时不能再次启动。",
                        "The original operation has no final receipt yet. Confirm it or stop and resynchronize before starting again.",
                    ),
                    vec![actions],
                ))
            }
        },
    );

    // Critical error vs settings bar + active workspace stacks
    let has_critical = computed({
        let c_crit = client.clone();
        move || {
            c_crit
                .domains()
                .has(&[DomainName::Config, DomainName::Status])
        }
    });
    let body_area = dynamic({
        let ui_b = ui_ctx.clone();
        let ws_b = workspaces.clone();
        let sw_sec = switch_settings_section_fn.clone();
        move || {
            if !has_critical.get() {
                let err = ui_b
                    .client
                    .domains()
                    .error_domains(&[DomainName::Config, DomainName::Status]);
                let mut center_box = view()
                    .flex_1()
                    .items_center()
                    .justify_center()
                    .gap(px(spacing::MD));
                if err.is_empty() {
                    center_box = center_box.child(loading_view(
                        ui_b.tr("正在读取连接状态…", "Loading connection state…"),
                    ));
                } else {
                    let c_ret = ui_b.client.clone();
                    let mut err_card = view()
                        .w_full()
                        .max_w(px(420.0))
                        .p(px(spacing::LG))
                        .gap(px(spacing::MD))
                        .rounded(px(radius_card()))
                        .border_curve(BorderCurve::Continuous)
                        .bg(Palette::PANEL)
                        .border_1()
                        .border_color(Palette::BORDER)
                        .child(page_error(Some("critical-error"), err, true))
                        .child(action_row(vec![action_button(ActionProps {
                            id: None,
                            label: ui_b.tr("重试", "Retry"),
                            icon: Some(IconName::RefreshCw),
                            kind: ActionKind::Secondary,
                            on_press: Rc::new(move || {
                                c_ret
                                    .domains()
                                    .retry_domains(&[DomainName::Config, DomainName::Status]);
                            }),
                            ..Default::default()
                        })]));
                    err_card = apply_finish(err_card, FinishKind::Card);
                    center_box = center_box.p(px(spacing::LG)).child(err_card);
                }
                return center_box.into_element();
            }

            let settings_bar = when(
                move || layout.get().sidebar && current_route.get().name.is_settings_section(),
                {
                    let ui_bar = ui_b.clone();
                    let sw_s = sw_sec.clone();
                    move || {
                        let ui_dyn = ui_bar.clone();
                        let sw_dyn = sw_s.clone();
                        dynamic(move || {
                            let l = layout.get();
                            let short = l.usable < 448.0 * font_scale().max(1.0);
                            let sw_tabs = sw_dyn.clone();
                            view()
                                .test_id("settings-section-bar")
                                .w_full()
                                .max_w(px(page_measure(Page::Settings, true)))
                                .self_center()
                                .px(px(l.inset))
                                .pt(px(spacing::MD))
                                .pb(px(spacing::XS))
                                .child(segmented_tabs(
                                    vec![
                                        TabOption::simple("settings", ui_dyn.tr("网络", "Network")),
                                        TabOption::simple(
                                            "appearance",
                                            ui_dyn.tr(
                                                "外观",
                                                if short { "Theme" } else { "Appearance" },
                                            ),
                                        ),
                                        TabOption::simple("backups", ui_dyn.tr("备份", "Backups")),
                                        TabOption::simple("about", ui_dyn.tr("关于", "About")),
                                    ],
                                    move || current_route.get().name.as_str().to_owned(),
                                    move |next| {
                                        if let Some(p) = SETTINGS_SECTIONS
                                            .iter()
                                            .copied()
                                            .find(|s| s.as_str() == next)
                                        {
                                            sw_tabs(p);
                                        }
                                    },
                                    Some("settings-section"),
                                    false,
                                    SegmentWidth::Full,
                                    false,
                                ))
                        })
                    }
                },
            );

            // Mount only the active workspace stack so background tabs keep zero
            // ArkUI subtrees, reactive effects, virtual lists, or plot views alive.
            // Route history for each visited workspace remains persisted in `ws_b.stacks`.
            let ui_ws = ui_b.clone();
            let ws_inner = ws_b.clone();
            let ws_views = dynamic(move || {
                let active_key = ws_inner.active.get();
                untracked(|| {
                    let stack = ws_inner
                        .stacks
                        .borrow()
                        .get(&active_key)
                        .cloned()
                        .unwrap_or_else(|| ws_inner.current_stack());
                    let key_s = stack.key.clone();
                    let ui_w = ui_ws.clone();
                    let ws_pop_check = ws_inner.clone();
                    let ws_back_check = ws_inner.clone();
                    let routes_sig = stack.routes;

                    let screen_list = each(
                        routes_sig,
                        |r| format!("{}:{}", r.name.as_str(), r.query),
                        move |r_sig, idx_sig| {
                            let r = r_sig.get_untracked();
                            let r_name = r.name;
                            let r_clone = r.clone();
                            let ui_page = ui_w.clone();

                            let page_layout = computed(move || {
                                window_layout(
                                    sidebar_expanded.get(),
                                    page_measure(r_name, layout.get().sidebar),
                                )
                            });
                            provide_context(ScopedLayout(page_layout));
                            provide_context(ScopedRoute(r.clone()));

                            let inner_page = view()
                                .flex_1()
                                .min_h_0()
                                .w_full()
                                .max_w(move || px(page_measure(r_name, layout.get().sidebar)))
                                .self_center()
                                .child(page_data_wrapper(&ui_page, &r_clone, move || {
                                    render_page(r_clone.name)
                                }));

                            let ui_back = ui_w.clone();
                            let ws_pop = ws_pop_check.clone();
                            let key_pop = key_s.clone();
                            let ws_back_c = ws_back_check.clone();
                            let key_back = key_s.clone();
                            nav_page()
                                .key(format!("{}:{}", r.name.as_str(), r.query))
                                .header_visible(false)
                                .pop_on_back(move || {
                                    let can_back = idx_sig.get() > 0
                                        || (ws_pop.active.get() == key_pop
                                            && !layout.get().sidebar
                                            && parent_page(r_name).is_some());
                                    !can_back
                                })
                                .animation(move || {
                                    if reduce_motion() || is_desktop() || idx_sig.get() == 0 {
                                        ScreenAnimation::None
                                    } else {
                                        ScreenAnimation::Default
                                    }
                                })
                                .bg(Palette::BACKGROUND)
                                .on_back_press(move || {
                                    if ws_back_c.active.get_untracked() == key_back
                                        && ui_back.overlays.get_untracked() == 0
                                    {
                                        ui_back.back();
                                    }
                                })
                                .child(inner_page)
                        },
                    );

                    nav_stack()
                        .flex_1()
                        .min_h_0()
                        .child(screen_list)
                        .into_element()
                })
            });

            view()
                .flex_1()
                .min_h_0()
                .child(settings_bar)
                .child(view().flex_1().min_h_0().child(ws_views))
                .into_element()
        }
    });

    // Bottom navigation tabs for narrow/phone screens when at root depth
    let bottom_nav = when(
        {
            let ws_bn = workspaces.clone();
            move || {
                let l = layout.get();
                let p = current_route.get().name;
                !l.sidebar && ws_bn.depth() == 1 && parent_page(p).is_none()
            }
        },
        {
            let ui_bn = ui_ctx.clone();
            let sw_bn = switch_workspace_fn.clone();
            move || {
                let ui_dyn = ui_bn.clone();
                let sw_dyn = sw_bn.clone();
                dynamic(move || {
                    let sa = safe_area();
                    let pb = spacing::XS.max(sa.bottom.0);
                    let cur = current_route.get().name;
                    let group = match cur {
                        Page::Proxies | Page::Editor | Page::ProfileDetail => Page::Profiles,
                        p if p.is_primary_tab() => p,
                        _ => Page::Tools,
                    };
                    let tab_items: Vec<AnyElement> = PRIMARY_TABS
                        .into_iter()
                        .map(|p| {
                            let (ic, zh, en) = match p {
                                Page::Dashboard => (IconName::LayoutDashboard, "概览", "Overview"),
                                Page::Profiles => (IconName::Rss, "订阅", "Subscriptions"),
                                Page::Traffic => (IconName::Activity, "流量", "Traffic"),
                                Page::Tools => (IconName::Settings, "设置", "Settings"),
                                _ => (IconName::Settings, "设置", "Settings"),
                            };
                            let selected = group == p;
                            let sw = sw_dyn.clone();
                            tab()
                                .test_id(&format!("nav-{}", p.as_str()))
                                .selected(selected)
                                .accessibility_label(ui_dyn.tr(zh, en))
                                .min_w_0()
                                .focus_visible(focus_ring)
                                .flex_1()
                                .items_center()
                                .justify_center()
                                .py(px(4.0))
                                .gap(px(2.0))
                                .on_press(move || sw(p))
                                .child(
                                    view()
                                        .w(px(34.0))
                                        .h(px(26.0))
                                        .rounded(px(radius_control()))
                                        .bg(if selected {
                                            Palette::accent_fill()
                                        } else {
                                            AdaptiveColor::TRANSPARENT
                                        })
                                        .border_curve(BorderCurve::Continuous)
                                        .items_center()
                                        .justify_center()
                                        .child(icon_with_stroke(
                                            ic,
                                            18.0,
                                            if selected {
                                                Palette::ACCENT
                                            } else {
                                                Palette::MUTED
                                            },
                                            if selected { 2.2 } else { 1.8 },
                                        )),
                                )
                                .child(
                                    text(
                                        if p == Page::Profiles
                                            && window().width.0 < 440.0 * font_scale().max(1.0)
                                        {
                                            ui_dyn.tr(zh, "Profiles")
                                        } else {
                                            ui_dyn.tr(zh, en)
                                        },
                                    )
                                    .number_of_lines(1)
                                    .max_w(percentage(1.0))
                                    .text_size(px(font_xs()))
                                    .line_height(px(14.0))
                                    .font_weight(if selected {
                                        FontWeight::SEMIBOLD
                                    } else {
                                        FontWeight::MEDIUM
                                    })
                                    .text_color(if selected {
                                        Palette::TEXT
                                    } else {
                                        Palette::MUTED
                                    }),
                                )
                                .into_element()
                        })
                        .collect();

                    tabs()
                        .test_id("bottom-navigation")
                        .flex_row()
                        .px(px(spacing::SM))
                        .pt(px(spacing::XS))
                        .pb(px(pb))
                        .bg(Palette::PANEL)
                        .border_t_1()
                        .border_color(Palette::BORDER)
                        .children(tab_items)
                })
            }
        },
    );

    let ws_pb = workspaces.clone();
    let dismiss_lbl = ui_ctx.tr("关闭通知", "Dismiss notification");

    view()
        .flex_1()
        .bg(Palette::BACKGROUND)
        .pt(move || px(safe_area().top.0))
        .pb(move || {
            let show_bottom_now = !layout.get().sidebar
                && ws_pb.depth() == 1
                && parent_page(current_route.get().name).is_none();
            px(if show_bottom_now {
                0.0
            } else {
                safe_area().bottom.0
            })
        })
        .pl(move || px(safe_area().left.0))
        .pr(move || px(safe_area().right.0))
        .child(
            view()
                .flex_1()
                .min_h_0()
                .flex_row()
                .child(sidebar_el)
                .child(
                    view()
                        .flex_1()
                        .min_w_0()
                        .min_h_0()
                        .child(header_el)
                        .child(vpn_banner)
                        .child(body_area),
                ),
        )
        .child(bottom_nav)
        .child(notification_viewport(0, false, &dismiss_lbl))
        .into_element()
}

#[allow(clippy::too_many_arguments)]
fn build_header_trailing(
    u: &AppContext,
    p: Page,
    wide: bool,
    compact: bool,
    proxy_delay_loading: Signal<bool>,
    res_seq: &Rc<Cell<u64>>,
    menu_open: Signal<bool>,
    header_has_retry: Memo<bool>,
    has_connections: Memo<bool>,
    has_requests: Memo<bool>,
    has_logs: Memo<bool>,
) -> Vec<AnyElement> {
    let mut items = Vec::new();
    let command = |props: ActionProps| {
        if compact && let Some(icon) = props.icon {
            return icon_button(IconBtnProps {
                id: props.id,
                icon,
                label: props.label,
                large: false,
                loading: props.loading,
                disabled: props.disabled,
                on_press: props.on_press,
            });
        }
        action_button(props)
    };
    let doms = page_domains(p);
    if !doms.is_empty() && header_has_retry.get() {
        let c_ret = u.client.clone();
        items.push(command(ActionProps {
            id: Some("header-domain-retry".to_owned()),
            label: u.tr("重试", "Retry"),
            icon: Some(IconName::RefreshCw),
            kind: ActionKind::Secondary,
            small: true,
            on_press: Rc::new(move || c_ret.domains().retry_domains(doms)),
            ..Default::default()
        }));
    }
    match p {
        Page::Dashboard if wide => {
            let c = u.client.clone();
            items.push(command(ActionProps {
                id: None,
                label: u.tr("刷新", "Refresh"),
                icon: Some(IconName::RefreshCw),
                kind: ActionKind::Secondary,
                small: true,
                disabled: !u
                    .client
                    .domains()
                    .has(&[DomainName::Config, DomainName::Status]),
                on_press: Rc::new(move || c.domains().retry_domains(page_domains(Page::Dashboard))),
                ..Default::default()
            }));
        }
        Page::Profiles => {
            if is_desktop() {
                let u_conv = u.clone();
                items.push(command(ActionProps {
                    id: Some("open-converter".to_owned()),
                    label: u.tr("转换", "Convert"),
                    icon: Some(IconName::Link),
                    kind: ActionKind::Secondary,
                    small: true,
                    on_press: Rc::new(move || u_conv.navigate(Page::Converter, None)),
                    ..Default::default()
                }));
                let u_ref = u.clone();
                let ready = u
                    .client
                    .domains()
                    .ready_for_command(&[DomainName::Config, DomainName::Profiles]);
                items.push(command(ActionProps {
                    id: Some("refresh-profiles".to_owned()),
                    label: u.tr("全部更新", "Refresh all"),
                    icon: Some(IconName::RefreshCw),
                    kind: ActionKind::Secondary,
                    small: true,
                    loading: u.client.is_pending("profiles.refreshAll"),
                    disabled: u.client.pending() > 0 || !ready,
                    on_press: Rc::new(move || u_ref.refresh_profiles()),
                    ..Default::default()
                }));
                let imp = u.import_intent;
                items.push(command(ActionProps {
                    id: Some("add-profile".to_owned()),
                    label: u.tr("添加订阅…", "Add subscription…"),
                    icon: Some(IconName::Plus),
                    kind: ActionKind::Secondary,
                    small: true,
                    on_press: Rc::new(move || imp.update(|n| *n += 1)),
                    ..Default::default()
                }));
            } else {
                let imp = u.import_intent;
                items.push(icon_button(IconBtnProps {
                    id: Some("add-profile".to_owned()),
                    icon: IconName::Plus,
                    label: u.tr("添加订阅", "Add subscription"),
                    large: false,
                    loading: false,
                    disabled: false,
                    on_press: Rc::new(move || imp.update(|n| *n += 1)),
                }));
                // Bind readiness to the individual item. Reading it from the
                // toolbar would recreate the trigger and sheet during a tap.
                let client = u.client.clone();
                let disabled = Reactive::Bound(Rc::new(move || {
                    client.pending() > 0
                        || !client
                            .domains()
                            .ready_for_command(&[DomainName::Config, DomainName::Profiles])
                }));
                let u_ref = u.clone();
                let u_conv = u.clone();
                items.push(object_menu(
                    Some("profiles-more"),
                    u.tr("订阅操作", "Subscription actions"),
                    vec![
                        ObjectCommand {
                            id: "refresh-profiles".to_owned(),
                            label: u.tr("全部更新", "Refresh all"),
                            icon: Some(IconName::RefreshCw),
                            danger: false,
                            disabled,
                            run: Rc::new(move || u_ref.refresh_profiles()),
                        },
                        ObjectCommand {
                            id: "open-converter".to_owned(),
                            label: u.tr("订阅转换", "Converter"),
                            icon: Some(IconName::Link),
                            danger: false,
                            disabled: Reactive::Static(false),
                            run: Rc::new(move || u_conv.navigate(Page::Converter, None)),
                        },
                    ],
                    false,
                    menu_open,
                ));
            }
        }
        Page::Proxies | Page::ProxyGroup => {
            let busy = proxy_delay_loading.get();
            let has_p = u.client.domains().has(&[DomainName::Proxies]);
            let err_p = !u
                .client
                .domains()
                .error_domains(&[DomainName::Proxies])
                .is_empty();
            let fresh_p = u.client.domains().fresh_domains(&[DomainName::Proxies]);
            let dis = busy
                || !has_p
                || err_p
                || (!fresh_p
                    && !u.client.is_pending("proxies.select")
                    && !u.client.is_pending("proxies.unfix"));
            let u_p = u.clone();
            items.push(command(ActionProps {
                id: None,
                label: u.tr("测试延迟", "Test latency"),
                icon: Some(IconName::Zap),
                kind: ActionKind::Secondary,
                small: true,
                loading: busy,
                disabled: dis,
                on_press: Rc::new(move || {
                    if proxy_delay_loading.get_untracked()
                        || !u_p.client.domains().fresh_domains(&[DomainName::Proxies])
                    {
                        return;
                    }
                    let cur_p = u_p.page();
                    let q = u_p.query();
                    let groups: Vec<String> = if cur_p == Page::ProxyGroup && !q.is_empty() {
                        u_p.client.with_proxies_group_untracked(&q, |pg| {
                            pg.map(|d| {
                                d.proxy_groups
                                    .iter()
                                    .filter(|g| g.name == q)
                                    .map(|g| g.name.clone())
                                    .collect()
                            })
                            .unwrap_or_else(|| {
                                u_p.client.with_proxies_untracked(|all| {
                                    all.map(|d| {
                                        d.proxy_groups
                                            .iter()
                                            .filter(|g| g.name == q)
                                            .map(|g| g.name.clone())
                                            .collect()
                                    })
                                    .unwrap_or_default()
                                })
                            })
                        })
                    } else {
                        u_p.client.with_proxies_untracked(|all| {
                            all.map(|d| d.proxy_groups.iter().map(|g| g.name.clone()).collect())
                                .unwrap_or_default()
                        })
                    };
                    if groups.is_empty() {
                        return;
                    }
                    proxy_delay_loading.set(true);
                    let u_run = u_p.clone();
                    let c_spawn = u_run.client.clone();
                    c_spawn.spawn_task(async move {
                        for group in groups {
                            if !u_run.is_alive() {
                                return;
                            }
                            let _ = u_run
                                .client
                                .run("proxies.testGroup", json!({ "group": group }))
                                .await;
                        }
                        if u_run.is_alive() {
                            proxy_delay_loading.set(false);
                        }
                    });
                }),
                ..Default::default()
            }));
        }
        Page::Requests | Page::Connections => {
            let history = p == Page::Requests;
            let has_items = if history {
                has_requests.get()
            } else {
                has_connections.get()
            };
            let dom = if history {
                DomainName::Requests
            } else {
                DomainName::Connections
            };
            let ready = u
                .client
                .domains()
                .ready_for_command(&[DomainName::Config, dom]);
            let dis = !has_items || !ready || u.client.pending() > 0;
            let u_c = u.clone();
            items.push(command(ActionProps {
                id: Some("activity-clear-all".to_owned()),
                label: if history {
                    u.tr("清空记录", "Clear")
                } else {
                    u.tr("全部断开", "Close all")
                },
                icon: Some(IconName::Trash2),
                kind: ActionKind::Secondary,
                small: true,
                loading: u.client.is_pending(if history {
                    "requests.clear"
                } else {
                    "connections.closeAll"
                }),
                disabled: dis,
                on_press: Rc::new(move || {
                    let Some(session) = u_c
                        .client
                        .with_status_untracked(|s| s.map(|x| x.vpn_session_id.clone()))
                    else {
                        return;
                    };
                    let ids: Vec<String> = if history {
                        u_c.client.with_requests_untracked(|r| {
                            r.map(|d| d.request_history.iter().map(|c| c.id.clone()).collect())
                                .unwrap_or_default()
                        })
                    } else {
                        u_c.client.with_connections_untracked(|c| {
                            c.map(|d| d.connections.iter().map(|x| x.id.clone()).collect())
                                .unwrap_or_default()
                        })
                    };
                    let desc = if history {
                        u_c.tr("清空全部请求历史记录。", "Clear all request history records.")
                    } else if u_c.chinese.get_untracked() {
                        format!(
                            "断开这 {} 个活动连接，确认之后新建的连接不受影响。",
                            ids.len()
                        )
                    } else {
                        format!(
                            "Close these {} connections. Connections opened after this confirmation are unaffected.",
                            ids.len()
                        )
                    };
                    let u_run = u_c.clone();
                    confirm_action(
                        u_c.clone(),
                        if history {
                            u_c.tr("清空请求记录？", "Clear request history?")
                        } else {
                            u_c.tr("关闭全部活动连接？", "Close all active connections?")
                        },
                        ConfirmationOptions {
                            action_label: if history {
                                u_c.tr("清空记录", "Clear")
                            } else {
                                u_c.tr("全部断开", "Close all")
                            },
                            cancel_label: None,
                            description: Some(desc),
                            destructive: true,
                        },
                        move || {
                            let Some(now_session) = u_run
                                .client
                                .with_status_untracked(|s| s.map(|x| x.vpn_session_id.clone()))
                            else {
                                return;
                            };
                            let same_reqs = !history
                                || u_run.client.with_requests_untracked(|r| {
                                    r.is_some_and(|d| {
                                        d.request_history
                                            .iter()
                                            .map(|c| c.id.as_str())
                                            .eq(ids.iter().map(String::as_str))
                                    })
                                });
                            if session != now_session || !same_reqs {
                                u_run.client.push_warning(u_run.tr(
                                    "记录或会话已变化，请重新确认范围。",
                                    "Records or session changed. Review the scope again.",
                                ));
                                return;
                            }
                            let u_cmd = u_run.clone();
                            let c_spawn = u_run.client.clone();
                            c_spawn.spawn_task(async move {
                                let _ = u_cmd
                                    .client
                                    .run(
                                        if history {
                                            "requests.clear"
                                        } else {
                                            "connections.closeAll"
                                        },
                                        if history {
                                            json!({
                                                "ids": ids,
                                                "expectedVpnSessionId": session,
                                            })
                                        } else {
                                            json!({
                                                "ids": ids,
                                                "vpnSessionId": session,
                                                "expectedVpnSessionId": session,
                                            })
                                        },
                                    )
                                    .await;
                            });
                        },
                    );
                }),
                ..Default::default()
            }));
        }
        Page::Logs => {
            let rec_sig = u.log_recording;
            let rec_int = u.log_recording_intent;
            let rec = rec_sig.get();
            items.push(command(ActionProps {
                id: Some("log-recording".to_owned()),
                label: if rec {
                    u.tr("暂停", "Pause")
                } else {
                    u.tr("继续", "Resume")
                },
                icon: Some(if rec { IconName::Pause } else { IconName::Play }),
                kind: ActionKind::Secondary,
                small: true,
                disabled: u.client.is_pending("logs.setRecording")
                    || u.client.is_pending("logs.recordingStatus"),
                on_press: Rc::new(move || {
                    rec_int.update(|n| *n += 1);
                }),
                ..Default::default()
            }));
            if u.log_history.get() {
                return items;
            }
            let has_log_items = has_logs.get();
            let ready = u.client.domains().fresh_domains(&[DomainName::Logs]);
            let u_l = u.clone();
            items.push(command(ActionProps {
                id: Some("logs-clear".to_owned()),
                label: u.tr("清空…", "Clear…"),
                icon: Some(IconName::Trash2),
                kind: ActionKind::Secondary,
                small: true,
                loading: u.client.is_pending("logs.clear"),
                disabled: !ready || u.client.is_pending("logs.clear") || !has_log_items,
                on_press: Rc::new(move || {
                    let Some(session) = u_l
                        .client
                        .with_status_untracked(|s| s.map(|x| x.vpn_session_id.clone()))
                    else {
                        return;
                    };
                    let prev_logs = u_l
                        .client
                        .with_logs_untracked(|l| l.map(|d| d.logs.clone()).unwrap_or_default());
                    let desc = if u_l.chinese.get_untracked() {
                        format!(
                            "清空确认时的全部 {} 条内存日志，不受筛选影响；保留归档，继续记录状态不变。",
                            prev_logs.len()
                        )
                    } else {
                        format!(
                            "Clear all {} in-memory entries, including filtered entries. Archives and recording state remain unchanged.",
                            prev_logs.len()
                        )
                    };
                    let u_run = u_l.clone();
                    confirm_action(
                        u_l.clone(),
                        u_l.tr("清空当前内存日志？", "Clear current in-memory logs?"),
                        ConfirmationOptions {
                            action_label: u_l.tr("清空当前日志", "Clear current logs"),
                            cancel_label: None,
                            description: Some(desc),
                            destructive: true,
                        },
                        move || {
                            let Some(now_session) = u_run
                                .client
                                .with_status_untracked(|s| s.map(|x| x.vpn_session_id.clone()))
                            else {
                                return;
                            };
                            let same_logs = u_run
                                .client
                                .with_logs_untracked(|l| l.is_some_and(|d| d.logs == prev_logs));
                            if session != now_session || !same_logs {
                                u_run.client.push_warning(u_run.tr(
                                    "日志或会话已变化，请重新确认。",
                                    "Logs or session changed. Review again.",
                                ));
                                return;
                            }
                            let u_cmd = u_run.clone();
                            let c_spawn = u_run.client.clone();
                            c_spawn.spawn_task(async move {
                                let _ = u_cmd.client.run("logs.clear", json!({})).await;
                            });
                        },
                    );
                }),
                ..Default::default()
            }));
        }
        Page::Converter => {
            let c_ext = u.client.clone();
            items.push(icon_button(IconBtnProps {
                id: None,
                icon: IconName::Github,
                label: u.tr("打开 sub-web 仓库", "Open sub-web repository"),
                large: false,
                loading: false,
                disabled: false,
                on_press: Rc::new(move || {
                    c_ext.open_external_url("https://github.com/CareyWang/sub-web");
                }),
            }));
        }
        Page::Resources => {
            let client = u.client.clone();
            let fresh = computed(move || {
                client
                    .domains()
                    .fresh_domains(page_domains(Page::Resources))
            });
            if is_desktop() {
                let fresh = fresh.get();
                let ri = u.resource_intent;
                let seq = res_seq.clone();
                items.push(command(ActionProps {
                    id: Some("lookup-rule".to_owned()),
                    label: u.tr("规则查询…", "Rule lookup…"),
                    icon: Some(IconName::Search),
                    kind: ActionKind::Secondary,
                    small: true,
                    disabled: !fresh,
                    on_press: Rc::new(move || {
                        let id = seq.get() + 1;
                        seq.set(id);
                        ri.set(Some(ResourceIntent {
                            id,
                            kind: ResourceIntentKind::Lookup,
                        }));
                    }),
                    ..Default::default()
                }));
                let ri2 = u.resource_intent;
                let seq2 = res_seq.clone();
                items.push(command(ActionProps {
                    id: Some("add-rule".to_owned()),
                    label: u.tr("添加规则…", "Add rule…"),
                    icon: Some(IconName::Plus),
                    kind: ActionKind::Secondary,
                    small: true,
                    disabled: !fresh,
                    on_press: Rc::new(move || {
                        let id = seq2.get() + 1;
                        seq2.set(id);
                        ri2.set(Some(ResourceIntent {
                            id,
                            kind: ResourceIntentKind::Add,
                        }));
                    }),
                    ..Default::default()
                }));
            } else {
                let ri = u.resource_intent;
                let seq = res_seq.clone();
                let label = u.tr("添加规则", "Add rule");
                items.push(
                    dynamic(move || {
                        let seq = seq.clone();
                        icon_button(IconBtnProps {
                            id: Some("add-rule".to_owned()),
                            icon: IconName::Plus,
                            label: label.clone(),
                            large: false,
                            loading: false,
                            disabled: !fresh.get(),
                            on_press: Rc::new(move || {
                                let id = seq.get() + 1;
                                seq.set(id);
                                ri.set(Some(ResourceIntent {
                                    id,
                                    kind: ResourceIntentKind::Add,
                                }));
                            }),
                        })
                    })
                    .into_element(),
                );
                let ri2 = u.resource_intent;
                let seq2 = res_seq.clone();
                items.push(object_menu(
                    Some("resources-more"),
                    u.tr("资源操作", "Resource actions"),
                    vec![ObjectCommand {
                        id: "lookup-rule".to_owned(),
                        label: u.tr("规则查询…", "Rule lookup…"),
                        icon: Some(IconName::Search),
                        danger: false,
                        disabled: Reactive::Bound(Rc::new(move || !fresh.get())),
                        run: Rc::new(move || {
                            let id = seq2.get() + 1;
                            seq2.set(id);
                            ri2.set(Some(ResourceIntent {
                                id,
                                kind: ResourceIntentKind::Lookup,
                            }));
                        }),
                    }],
                    false,
                    menu_open,
                ));
            }
        }
        _ => {}
    }
    items
}

fn page_data_wrapper(
    ui: &AppContext,
    route: &Route,
    render: impl Fn() -> AnyElement + 'static,
) -> AnyElement {
    let doms = page_domains(route.name);
    if doms.is_empty() {
        return render();
    }
    let show_loading = signal(false);
    let owner_route = route.clone();
    let ui_eff = ui.clone();
    effect(move || {
        let has_d = ui_eff.client.domains().has(doms);
        let err = if ui_eff.route() == owner_route {
            ui_eff.client.domains().error_domains(doms)
        } else {
            String::new()
        };
        if has_d || !err.is_empty() {
            show_loading.set(false);
            return;
        }
        let h = set_timeout(Duration::from_millis(120), move || {
            show_loading.set(true);
        });
        cleanup(move || h.cancel());
    });

    let ui_ready = ui.clone();
    let ready = computed(move || ui_ready.client.domains().has(doms));
    let ui_view = ui.clone();
    let owner_r2 = route.clone();
    let content = dynamic(move || {
        if ready.get() {
            return untracked(&render);
        }
        let err = if ui_view.route() == owner_r2 {
            ui_view.client.domains().error_domains(doms)
        } else {
            String::new()
        };
        let mut center = view()
            .flex_1()
            .items_center()
            .justify_center()
            .gap(px(12.0));
        if err.is_empty() && show_loading.get() {
            center = center.child(loading_view(
                ui_view.tr("正在读取页面数据…", "Loading page data…"),
            ));
        } else if !err.is_empty() {
            let c_ret = ui_view.client.clone();
            let mut err_card = view()
                .w_full()
                .max_w(px(420.0))
                .p(px(spacing::LG))
                .gap(px(spacing::MD))
                .rounded(px(radius_card()))
                .border_curve(BorderCurve::Continuous)
                .bg(Palette::PANEL)
                .border_1()
                .border_color(Palette::BORDER)
                .child(page_error(None, err, true))
                .child(action_row(vec![action_button(ActionProps {
                    id: Some("page-data-retry".to_owned()),
                    label: ui_view.tr("重试", "Retry"),
                    icon: Some(IconName::RefreshCw),
                    kind: ActionKind::Secondary,
                    on_press: Rc::new(move || c_ret.domains().retry_domains(doms)),
                    ..Default::default()
                })]));
            err_card = apply_finish(err_card, FinishKind::Card);
            center = center.p(px(spacing::LG)).child(err_card);
        }
        center.into_element()
    })
    .into_element();

    view().flex_1().min_h_0().child(content).into_element()
}

fn render_page(page: Page) -> AnyElement {
    match page {
        Page::Dashboard => pages::overview::dashboard_page(),
        Page::Profiles => pages::profiles::profiles_page(),
        Page::ProfileDetail => pages::profiles::profile_detail_page(),
        Page::Proxies => pages::proxies::proxies_page(),
        Page::ProxyGroup => pages::proxies::proxy_group_page(),
        Page::Editor => pages::profile_editor::profile_editor_page(),
        Page::Traffic => pages::overview::traffic_page(),
        Page::DnsDiagnostics => pages::overview::dns_diagnostics_page(),
        Page::Tools => pages::tools::tools_page(),
        Page::Connections => pages::activity::connections_page(),
        Page::Requests => pages::activity::requests_page(),
        Page::ActivityDetail => pages::activity::activity_detail_page(),
        Page::Resources => pages::resources::resources_page(),
        Page::Settings => pages::settings::settings_page(),
        Page::Overrides => pages::overrides::overrides_page(false),
        Page::Mesh => pages::overrides::overrides_page(true),
        Page::Appearance => pages::settings::appearance_page(),
        Page::Logs => pages::logs::logs_page(),
        Page::Diagnostics => pages::tools::diagnostics_page(),
        Page::AdvancedDiagnostics => pages::tools::advanced_diagnostics_page(),
        Page::Backups => pages::tools::backups_page(),
        Page::About => pages::tools::about_page(),
        Page::Privacy => pages::tools::privacy_page(),
        Page::Converter => pages::converter::converter_page(),
    }
}

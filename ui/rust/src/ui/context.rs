use std::any::Any;
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::future::Future;
use std::pin::Pin;
use std::rc::Rc;

use nsh_base::alert_dialog;
use nsh_core::prelude::*;

use crate::client::CoreClient;
use crate::layout::WorkspaceLayout;
use crate::locale::is_chinese;
use crate::model::{DomainInput, Preferences};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Page {
    Dashboard,
    Profiles,
    ProfileDetail,
    Proxies,
    ProxyGroup,
    Traffic,
    DnsDiagnostics,
    Tools,
    Settings,
    Appearance,
    Connections,
    Requests,
    ActivityDetail,
    Resources,
    Logs,
    Diagnostics,
    AdvancedDiagnostics,
    Backups,
    Converter,
    About,
    Privacy,
    Editor,
}

impl Page {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Dashboard => "dashboard",
            Self::Profiles => "profiles",
            Self::ProfileDetail => "profile-detail",
            Self::Proxies => "proxies",
            Self::ProxyGroup => "proxy-group",
            Self::Traffic => "traffic",
            Self::DnsDiagnostics => "dns-diagnostics",
            Self::Tools => "tools",
            Self::Settings => "settings",
            Self::Appearance => "appearance",
            Self::Connections => "connections",
            Self::Requests => "requests",
            Self::ActivityDetail => "activity-detail",
            Self::Resources => "resources",
            Self::Logs => "logs",
            Self::Diagnostics => "diagnostics",
            Self::AdvancedDiagnostics => "advanced-diagnostics",
            Self::Backups => "backups",
            Self::Converter => "converter",
            Self::About => "about",
            Self::Privacy => "privacy",
            Self::Editor => "editor",
        }
    }

    pub fn title_pair(self) -> (&'static str, &'static str) {
        match self {
            Self::Dashboard => ("概览", "Overview"),
            Self::Profiles => ("订阅", "Subscriptions"),
            Self::ProfileDetail => ("订阅详情", "Subscription details"),
            Self::Proxies => ("节点", "Proxies"),
            Self::ProxyGroup => ("分组节点", "Group members"),
            Self::Traffic => ("流量", "Traffic"),
            Self::DnsDiagnostics => ("DNS 诊断", "DNS diagnostics"),
            Self::Tools => ("设置", "Settings"),
            Self::Settings => ("网络", "Network"),
            Self::Appearance => ("外观", "Appearance"),
            Self::Connections | Self::Requests => ("连接", "Connections"),
            Self::ActivityDetail => ("连接详情", "Connection details"),
            Self::Resources => ("规则", "Rules"),
            Self::Logs => ("日志", "Logs"),
            Self::Diagnostics => ("诊断", "Diagnostics"),
            Self::AdvancedDiagnostics => ("高级诊断", "Advanced diagnostics"),
            Self::Backups => ("备份", "Backups"),
            Self::Converter => ("订阅转换", "Converter"),
            Self::About => ("关于", "About"),
            Self::Privacy => ("隐私与出口 IP", "Privacy and exit IP"),
            Self::Editor => ("编辑配置", "Edit profile"),
        }
    }

    pub fn is_primary_tab(self) -> bool {
        matches!(
            self,
            Self::Dashboard | Self::Profiles | Self::Traffic | Self::Tools
        )
    }

    pub fn is_settings_section(self) -> bool {
        SETTINGS_SECTIONS.contains(&self)
    }
}

pub const PRIMARY_TABS: [Page; 4] = [Page::Dashboard, Page::Profiles, Page::Traffic, Page::Tools];

pub const SETTINGS_SECTIONS: [Page; 4] =
    [Page::Settings, Page::Appearance, Page::Backups, Page::About];

pub fn parent_page(page: Page) -> Option<Page> {
    if page.is_primary_tab() {
        return None;
    }
    Some(match page {
        Page::ProxyGroup => Page::Proxies,
        Page::ActivityDetail => Page::Connections,
        Page::DnsDiagnostics => Page::Traffic,
        Page::Proxies | Page::Editor | Page::ProfileDetail => Page::Profiles,
        Page::Privacy => Page::About,
        _ => Page::Tools,
    })
}

pub fn page_measure(page: Page, wide: bool) -> f32 {
    if !wide {
        return 640.0;
    }
    match page {
        Page::Dashboard => 960.0,
        Page::Profiles
        | Page::ProfileDetail
        | Page::Proxies
        | Page::ProxyGroup
        | Page::Traffic
        | Page::Converter
        | Page::Diagnostics => 1120.0,
        Page::Requests
        | Page::Connections
        | Page::ActivityDetail
        | Page::Resources
        | Page::Logs => 1180.0,
        Page::DnsDiagnostics
        | Page::Settings
        | Page::Appearance
        | Page::Backups
        | Page::About
        | Page::Tools
        | Page::AdvancedDiagnostics
        | Page::Privacy
        | Page::Editor => {
            if is_desktop() {
                720.0
            } else {
                640.0
            }
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Route {
    pub name: Page,
    pub query: String,
}

impl Route {
    pub fn new(name: Page) -> Self {
        Self {
            name,
            query: String::new(),
        }
    }

    pub fn with_query(name: Page, query: impl Into<String>) -> Self {
        Self {
            name,
            query: query.into(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResourceIntentKind {
    Lookup,
    Add,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ResourceIntent {
    pub id: u64,
    pub kind: ResourceIntentKind,
}

pub type LeaveGuardFn = Rc<dyn Fn() -> Pin<Box<dyn Future<Output = bool>>>>;
pub type SyncGuardFn = Rc<dyn Fn() -> bool>;

#[derive(Clone)]
pub struct LeaveRegistration {
    unregister: Rc<dyn Fn()>,
}

impl LeaveRegistration {
    pub fn new(f: impl Fn() + 'static) -> Self {
        Self {
            unregister: Rc::new(f),
        }
    }

    pub fn unregister(&self) {
        (self.unregister)();
    }
}

#[derive(Clone)]
pub struct AppContext {
    pub owner: Owner,
    pub client: CoreClient,
    pub current_route: Memo<Route>,
    pub alive: Rc<Cell<bool>>,
    pub navigate_fn: Rc<dyn Fn(Page, Option<String>)>,
    pub back_fn: Rc<dyn Fn()>,
    pub refresh_profiles_fn: Rc<dyn Fn()>,
    pub switch_activity_fn: Rc<dyn Fn(Page)>,
    pub register_before_leave: Rc<dyn Fn(Route, LeaveGuardFn) -> LeaveRegistration>,
    pub import_intent: Signal<u64>,
    pub import_consumed: Rc<Cell<u64>>,
    pub resource_intent: Signal<Option<ResourceIntent>>,
    pub resource_consumed: Rc<Cell<u64>>,
    pub log_recording: Signal<bool>,
    pub log_recording_intent: Signal<u64>,
    pub layout: Memo<WorkspaceLayout>,
    pub overlays: Signal<usize>,
    pub view_state: Rc<RefCell<HashMap<String, Rc<dyn Any>>>>,
    pub chinese: Memo<bool>,
}

impl AppContext {
    pub fn t<'a>(&self, zh: &'a str, en: &'a str) -> &'a str {
        if self.chinese.get() { zh } else { en }
    }

    pub fn tr(&self, zh: &str, en: &str) -> String {
        self.t(zh, en).to_owned()
    }

    pub fn is_alive(&self) -> bool {
        self.alive.get()
    }

    pub fn route(&self) -> Route {
        self.current_route.get()
    }

    pub fn page(&self) -> Page {
        self.current_route.get().name
    }

    pub fn query(&self) -> String {
        self.current_route.get().query
    }

    pub fn navigate(&self, page: Page, query: Option<&str>) {
        (self.navigate_fn)(page, query.map(ToOwned::to_owned));
    }

    pub fn back(&self) {
        (self.back_fn)();
    }

    pub fn edit_profile(&self, id: &str) {
        self.navigate(Page::Editor, Some(id));
    }

    pub fn refresh_profiles(&self) {
        (self.refresh_profiles_fn)();
    }

    pub fn switch_activity(&self, page: Page) {
        (self.switch_activity_fn)(page);
    }

    pub fn consume_import_intent(&self, id: u64) -> bool {
        if id <= self.import_consumed.get() {
            return false;
        }
        self.import_consumed.set(id);
        true
    }

    pub fn consume_resource_intent(&self, id: u64) -> bool {
        if id <= self.resource_consumed.get() {
            return false;
        }
        self.resource_consumed.set(id);
        true
    }

    pub fn prefs(&self) -> Preferences {
        self.client.preferences()
    }

    pub fn before_leave_async(&self, owner: Route, guard: LeaveGuardFn) -> LeaveRegistration {
        (self.register_before_leave)(owner, guard)
    }

    pub fn before_leave_sync(&self, owner: Route, guard: SyncGuardFn) -> LeaveRegistration {
        self.before_leave_async(
            owner,
            Rc::new(move || {
                let ok = guard();
                Box::pin(async move { ok })
            }),
        )
    }
}

#[derive(Clone)]
pub struct ScopedRoute(pub Route);

#[derive(Clone)]
pub struct ScopedLayout(pub Memo<WorkspaceLayout>);

pub fn provide_app_context(ctx: AppContext) {
    provide_context(ctx);
}

pub fn use_app() -> AppContext {
    use_context::<AppContext>().expect("Paws UI context is missing")
}

pub fn try_use_app() -> Option<AppContext> {
    use_context::<AppContext>()
}

pub fn use_layout() -> Memo<WorkspaceLayout> {
    use_context::<ScopedLayout>()
        .map(|s| s.0)
        .unwrap_or_else(|| use_app().layout)
}

pub fn current_route_owner() -> Route {
    use_context::<ScopedRoute>()
        .map(|s| s.0)
        .unwrap_or_else(|| use_app().route())
}

pub fn use_view_state<T: 'static>(
    ctx: &AppContext,
    key: &str,
    create: impl FnOnce() -> T,
) -> Rc<T> {
    let mut map = ctx.view_state.borrow_mut();
    if let Some(existing) = map.get(key)
        && let Ok(typed) = Rc::clone(existing).downcast::<T>()
    {
        return typed;
    }
    let val = Rc::new(ctx.owner.run(create));
    map.insert(key.to_owned(), val.clone());
    val
}

#[derive(Clone)]
pub struct OverlayGuard {
    _counted: Rc<Cell<bool>>,
    _overlays: Option<Signal<usize>>,
}

impl OverlayGuard {
    pub fn bind(open: impl Fn() -> bool + 'static) -> Self {
        let overlays = try_use_app().map(|u| u.overlays);
        let counted = Rc::new(Cell::new(false));
        let counted_eff = counted.clone();
        effect(move || {
            let should = open();
            if should && !counted_eff.get() {
                counted_eff.set(true);
                if let Some(ov) = overlays {
                    ov.update(|n| *n += 1);
                }
            } else if !should && counted_eff.get() {
                counted_eff.set(false);
                if let Some(ov) = overlays {
                    ov.update(|n| *n = n.saturating_sub(1));
                }
            }
        });
        let counted_drop = counted.clone();
        cleanup(move || {
            if counted_drop.replace(false)
                && let Some(ov) = overlays
            {
                ov.update(|n| *n = n.saturating_sub(1));
            }
        });
        Self {
            _counted: counted,
            _overlays: overlays,
        }
    }

    pub fn release_now(&self) {
        if self._counted.replace(false)
            && let Some(ov) = self._overlays
        {
            ov.update(|n| *n = n.saturating_sub(1));
        }
    }
}

pub struct ConfirmationOptions {
    pub action_label: String,
    pub cancel_label: Option<String>,
    pub description: Option<String>,
    pub destructive: bool,
}

pub async fn ask_confirmation(
    ui: &AppContext,
    title: impl Into<String>,
    options: ConfirmationOptions,
) -> bool {
    let route = ui.route();
    ui.overlays.update(|n| *n += 1);
    let cancel_label: SharedString = options
        .cancel_label
        .unwrap_or_else(|| ui.tr("取消", "Cancel"))
        .into();
    let action_label: SharedString = options.action_label.into();
    let mut dlg = alert_dialog()
        .title(title.into())
        .close_on_escape(true)
        .cancel("cancel", cancel_label);
    if let Some(desc) = options.description {
        dlg = dlg.description(desc);
    }
    dlg = if options.destructive {
        dlg.destructive("commit", action_label)
    } else {
        dlg.action("commit", action_label)
    };
    let res = dlg.show().await;
    ui.overlays.update(|n| *n = n.saturating_sub(1));
    matches!(res, Ok(r) if r.action.as_deref() == Some("commit"))
        && ui.is_alive()
        && ui.route() == route
}

pub fn confirm_action(
    ui: AppContext,
    title: impl Into<String>,
    options: ConfirmationOptions,
    on_confirm: impl FnOnce() + 'static,
) {
    let title = title.into();
    ui.client.clone().spawn_task(async move {
        if ask_confirmation(&ui, title, options).await {
            on_confirm();
        }
    });
}

pub fn use_draft_guard(
    dirty: impl Fn() -> bool + 'static,
    discard: impl Fn() + 'static,
    busy: impl Fn() -> bool + 'static,
) {
    let ui = use_app();
    let owner = current_route_owner();
    let ui_guard = ui.clone();
    let dirty = Rc::new(dirty);
    let discard = Rc::new(discard);
    let busy = Rc::new(busy);
    let reg = ui.before_leave_async(
        owner,
        Rc::new(move || {
            let ui_check = ui_guard.clone();
            let dirty = dirty.clone();
            let discard = discard.clone();
            let busy = busy.clone();
            Box::pin(async move {
                if busy() {
                    return false;
                }
                if !dirty() {
                    return true;
                }
                let accepted = ask_confirmation(
                    &ui_check,
                    ui_check.tr("放弃未保存的修改？", "Discard unsaved changes?"),
                    ConfirmationOptions {
                        action_label: ui_check.tr("放弃修改", "Discard changes"),
                        cancel_label: Some(ui_check.tr("继续编辑", "Keep editing")),
                        description: None,
                        destructive: true,
                    },
                )
                .await;
                if accepted {
                    discard();
                }
                accepted
            })
        }),
    );
    cleanup(move || reg.unregister());
}

pub fn copy_text(ui: &AppContext, text: &str, notice: &str) {
    let answer = set_clipboard_text(text.to_owned());
    let ui_c = ui.clone();
    let notice = notice.to_owned();
    ui.client.spawn_task(async move {
        match answer.await {
            ClipboardWrite::Written | ClipboardWrite::Requested => {
                ui_c.client.push_notice(notice);
            }
            ClipboardWrite::Failed => {
                ui_c.client
                    .push_error(ui_c.tr("无法写入剪贴板", "Unable to write to clipboard"));
            }
        }
    });
}

pub fn use_domain_interests(inputs: impl Fn() -> Vec<DomainInput> + 'static) {
    let ui = use_app();
    let owner = current_route_owner();
    let active_handle: Rc<RefCell<Option<crate::domain_store::DomainLease>>> =
        Rc::new(RefCell::new(None));
    let lease_eff = active_handle.clone();
    let ui_eff = ui.clone();
    effect(move || {
        let mut slot = lease_eff.borrow_mut();
        *slot = None;
        if ui_eff.route() != owner {
            return;
        }
        let req = inputs();
        if !req.is_empty() {
            *slot = Some(ui_eff.client.domains().acquire_lease(req));
        }
    });
    cleanup(move || {
        *active_handle.borrow_mut() = None;
    });
}

pub fn use_lifetime() -> Rc<Cell<bool>> {
    let alive = Rc::new(Cell::new(true));
    let drop_flag = alive.clone();
    cleanup(move || {
        drop_flag.set(false);
    });
    alive
}

pub fn chinese_memo(client: &CoreClient) -> Memo<bool> {
    let prefs = client.preferences_signal();
    computed(move || is_chinese(&prefs.get()))
}

pub fn open_external_url(url: &str) {
    let _ = open_url(url.to_owned());
}

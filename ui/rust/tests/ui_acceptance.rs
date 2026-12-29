mod common;

use std::time::Duration;

use common::{MockHost, start_desktop, start_phone, start_tablet};
use nsh_core::geometry::{Points, Size};
use nsh_testing::DialogAnswer;
use paws_nsh::about::ABOUT_LINKS;

#[test]
fn desktop_boot_mode_switch_and_vpn_toggle() {
    let host = MockHost::new();
    let mut app = start_desktop(&host, "zh-CN");

    app.wait_for("id:desktop-sidebar").unwrap();
    app.wait_for("id:desktop-dashboard-workspace").unwrap();
    app.wait_for("id:home-connection-action").unwrap();
    app.wait_for("id:mode-rule").unwrap();

    // Switch routing mode to global
    app.press("id:mode-global").unwrap();
    app.wait(Duration::from_millis(60)).unwrap();
    assert!(
        host.commands()
            .iter()
            .any(|c| c.command == "mode.set" && c.payload["mode"] == "global"),
        "expected mode.set(global), got: {:?}",
        host.commands()
    );

    // Stop active VPN connection
    app.press("id:home-connection-action").unwrap();
    app.wait(Duration::from_millis(60)).unwrap();
    assert!(
        host.commands().iter().any(|c| c.command == "vpn.stop"),
        "expected vpn.stop command"
    );
    app.wait_for("未连接").unwrap();
    app.wait_for("连接").unwrap();

    // Start VPN again
    app.press("id:home-connection-action").unwrap();
    app.wait(Duration::from_millis(60)).unwrap();
    assert!(
        host.commands().iter().any(|c| c.command == "vpn.start"),
        "expected vpn.start command"
    );
    app.wait_for("已连接").unwrap();
}

#[test]
fn responsive_layouts_navigation_and_resize_draft_preservation() {
    // Phone navigation & back stack
    {
        let host = MockHost::new();
        let mut app = start_phone(&host, "zh-CN");
        app.wait_for("id:bottom-navigation").unwrap();
        app.wait_for("id:home-connection-action").unwrap();
        assert!(app.screen().selected("id:nav-dashboard").unwrap());
        assert!(!app.screen().selected("id:nav-profiles").unwrap());

        app.press("id:nav-profiles").unwrap();
        app.wait_for("id:profiles-list").unwrap();
        assert!(app.screen().selected("id:nav-profiles").unwrap());
        assert!(!app.screen().selected("id:nav-dashboard").unwrap());

        app.press("id:nav-traffic").unwrap();
        app.wait_for("id:traffic-chart").unwrap();
        assert!(app.screen().selected("id:nav-traffic").unwrap());
        assert!(!app.screen().selected("id:nav-profiles").unwrap());

        app.press("id:nav-tools").unwrap();
        app.wait_for("id:tool-settings").unwrap();
        assert!(app.screen().selected("id:nav-tools").unwrap());
        assert!(!app.screen().selected("id:nav-traffic").unwrap());

        app.press("id:nav-dashboard").unwrap();
        app.wait_for("id:home-connection-action").unwrap();
        assert!(app.screen().selected("id:nav-dashboard").unwrap());
        assert!(!app.screen().selected("id:nav-tools").unwrap());

        app.press("id:all-proxies").unwrap();
        app.wait_for("id:group-Proxy").unwrap();
        app.press("id:group-Proxy").unwrap();
        app.wait_for("id:proxy-groups-list").unwrap();
        app.press("id:nav-back").unwrap();
        app.wait_for("id:group-Proxy").unwrap();
        app.press("id:nav-back").unwrap();
        app.wait_for("id:home-connection-action").unwrap();
    }

    // Tablet wide layout shows sidebar & master-detail panels
    {
        let host = MockHost::new();
        let mut app = start_tablet(&host, "zh-CN");
        app.wait_for("id:desktop-sidebar").unwrap();
        app.press("id:desktop-nav-settings").unwrap();
        app.wait_for("id:vpn-mtu").unwrap();
        app.type_text("id:vpn-mtu", "1").unwrap();
        assert_eq!(
            app.screen().input_field_text("id:vpn-mtu").unwrap(),
            Some("15001")
        );

        // Resize to narrow width while keeping form draft intact
        app.set_viewport(Size {
            width: Points(620.0),
            height: Points(900.0),
        })
        .unwrap();
        assert_eq!(
            app.screen().input_field_text("id:vpn-mtu").unwrap(),
            Some("15001")
        );
    }
}

#[test]
fn proxies_search_and_node_selection() {
    let host = MockHost::new();
    let mut app = start_desktop(&host, "zh-CN");

    app.wait_for("id:desktop-sidebar").unwrap();
    app.press("id:nav-proxies").unwrap();
    app.wait_for("id:desktop-proxy-workspace").unwrap();
    app.wait_for("id:select-proxy-JP 01").unwrap();

    app.type_text("id:proxies-search", "JP").unwrap();
    app.wait_for("id:select-proxy-JP 01").unwrap();

    app.press("id:select-proxy-JP 01").unwrap();
    app.wait(Duration::from_millis(60)).unwrap();
    assert!(
        host.commands().iter().any(|c| {
            c.command == "proxies.select"
                && c.payload["group"] == "Proxy"
                && c.payload["name"] == "JP 01"
        }),
        "expected proxies.select(Proxy, JP 01), got: {:?}",
        host.commands()
    );
}

#[test]
fn profiles_search_import_and_detail_actions() {
    let host = MockHost::new();
    let mut app = start_desktop(&host, "zh-CN");

    app.wait_for("id:desktop-sidebar").unwrap();
    app.press("id:nav-profiles").unwrap();
    app.wait_for("id:profiles-list").unwrap();
    app.wait_for("Alpha Sub").unwrap();

    // Open import dialog and submit a new profile URL
    app.press("id:add-profile").unwrap();
    app.wait_for("id:profile-input").unwrap();
    app.type_text("id:profile-input", "https://example.com/imported.yaml")
        .unwrap();
    app.press("id:submit-import").unwrap();
    app.wait(Duration::from_millis(80)).unwrap();
    assert!(
        host.commands()
            .iter()
            .any(|c| c.command == "profiles.importUrl"),
        "expected profiles.importUrl command, got: {:?}",
        host.commands()
    );

    // Search profiles list
    app.type_text("id:profiles-search", "Alpha").unwrap();
    app.wait_for("Alpha Sub").unwrap();
}

#[test]
fn profile_yaml_editor_find_wrap_validate_save_and_leave_guard() {
    let host = MockHost::new();
    let mut app = start_desktop(&host, "zh-CN");

    app.wait_for("id:desktop-sidebar").unwrap();
    app.press("id:nav-profiles").unwrap();
    app.wait_for("id:open-profile-p1").unwrap();
    app.press("id:open-profile-p1").unwrap();
    app.wait_for("id:profile-edit-yaml-detail").unwrap();

    app.press("id:profile-edit-yaml-detail").unwrap();
    app.wait_for("id:profile-editor-page").unwrap();
    app.wait_for("id:profile-yaml-editor").unwrap();

    // Toggle Find bar and type query
    app.press("id:editor-find").unwrap();
    app.wait_for("id:editor-search").unwrap();
    app.type_text("id:editor-search", "mixed-port").unwrap();

    // Toggle word wrap
    app.press("id:editor-wrap").unwrap();

    // Validate current YAML
    app.press("id:validate-profile").unwrap();
    app.wait(Duration::from_millis(60)).unwrap();
    assert!(
        host.commands()
            .iter()
            .any(|c| c.command == "profiles.validate"),
        "expected profiles.validate"
    );

    // Type inside YAML editor to mark draft dirty, then test unsaved leave guard
    app.type_text("id:profile-yaml-editor", "# edited\n")
        .unwrap();
    app.on_dialog(|_req| DialogAnswer::Press("继续编辑".to_owned()));
    app.press("id:nav-back").unwrap();
    app.wait(Duration::from_millis(40)).unwrap();
    assert!(
        app.screen().matches("id:profile-yaml-editor").unwrap(),
        "expected editor to stay open when choosing Keep editing"
    );

    // Save dirty YAML
    app.press("id:save-profile").unwrap();
    app.wait(Duration::from_millis(80)).unwrap();
    assert!(
        host.commands().iter().any(|c| c.command == "profiles.save"),
        "expected profiles.save, got: {:?}",
        host.commands()
    );
}

#[test]
fn converter_builds_subscription_url() {
    let host = MockHost::new();
    let mut app = start_phone(&host, "zh-CN");

    app.wait_for("id:bottom-navigation").unwrap();
    app.press("id:nav-tools").unwrap();
    app.wait_for("id:tool-converter").unwrap();
    app.press("id:tool-converter").unwrap();
    app.wait_for("id:converter-build").unwrap();

    app.type_text("id:converter-source", "https://example.com/node")
        .unwrap();
    app.press("id:converter-build").unwrap();
    app.wait(Duration::from_millis(80)).unwrap();
    assert!(
        host.commands()
            .iter()
            .any(|c| c.command == "converter.buildUrl"),
        "expected converter.buildUrl command, got: {:?}",
        host.commands()
    );
}

#[test]
fn activity_connections_and_logs_interactions() {
    let host = MockHost::new();
    let mut app = start_desktop(&host, "zh-CN");

    app.wait_for("id:desktop-sidebar").unwrap();
    app.press("id:desktop-nav-connections").unwrap();
    app.wait_for("id:activity-search").unwrap();
    app.wait_for("api.example.com").unwrap();

    app.type_text("id:activity-search", "missing-host").unwrap();
    app.wait_for("id:activity-clear-filters").unwrap();
    app.press("id:activity-clear-filters").unwrap();
    app.wait_for("api.example.com").unwrap();

    // Navigate to logs
    app.press("id:desktop-nav-logs").unwrap();
    app.wait_for("id:logs-list").unwrap();
    app.wait_for("Core tunnel started cleanly").unwrap();

    app.type_text("id:logs-search", "UDP").unwrap();
    app.wait_for("UDP fallback retry queued").unwrap();

    app.press("id:log-recording").unwrap();
    app.wait(Duration::from_millis(60)).unwrap();
    assert!(
        host.commands()
            .iter()
            .any(|c| c.command == "logs.setRecording"),
        "expected logs.setRecording command"
    );

    app.press("id:logs-tab-history").unwrap();
    app.wait_for("paws-2026-12-06.log").unwrap();
}

#[test]
fn settings_engine_preview_mtu_validation_and_appearance() {
    let host = MockHost::new();
    let mut app = start_desktop(&host, "zh-CN");

    app.wait_for("id:desktop-sidebar").unwrap();
    app.press("id:desktop-nav-settings").unwrap();
    app.wait_for("id:vpn-engine").unwrap();
    app.wait_for("id:engine-preview-status").unwrap();

    // Switch engine to meow and trigger preview warning
    app.press("id:vpn-engine").unwrap();
    app.wait_for("id:select-option-meow").unwrap();
    app.press("id:select-option-meow").unwrap();
    app.wait_for("id:engine-preview-warning").unwrap();

    // Update valid MTU & save VPN settings
    app.clear("id:vpn-mtu").unwrap();
    app.type_text("id:vpn-mtu", "1400").unwrap();
    app.press("id:save-vpn").unwrap();
    app.wait(Duration::from_millis(60)).unwrap();
    assert!(
        host.commands()
            .iter()
            .any(|c| c.command == "settings.vpn" && c.payload["options"]["mtu"] == 1400),
        "expected settings.vpn with mtu=1400, got: {:?}",
        host.commands()
    );

    // Switch theme preference in Appearance section
    app.press("id:settings-section-appearance").unwrap();
    app.wait_for("外观").unwrap();
}

#[test]
fn page_error_shows_single_retry_and_recovers() {
    let host = MockHost::new();
    host.set_failing_query("resources", true);
    host.set_failing_query("rules", true);

    let mut app = start_desktop(&host, "zh-CN");
    app.wait_for("id:desktop-sidebar").unwrap();
    app.press("id:desktop-nav-resources").unwrap();
    app.wait_for("id:page-data-retry").unwrap();
    assert_eq!(
        app.screen().count("id:page-data-retry").unwrap(),
        1,
        "page_data_wrapper must render exactly one retry button when initial load fails"
    );

    host.set_failing_query("rules", false);
    app.press("id:page-data-retry").unwrap();
    app.wait_for("id:resources-list").unwrap();
}

#[test]
fn diagnostics_probe_and_about_links_open_urls() {
    let host = MockHost::new();
    let mut app = start_desktop(&host, "zh-CN");

    app.wait_for("id:desktop-sidebar").unwrap();
    app.press("id:desktop-nav-diagnostics").unwrap();
    app.wait_for("id:diagnostics-probe").unwrap();
    app.wait_until("diagnostics-probe enabled", Duration::from_secs(2), |s| {
        s.enabled("id:diagnostics-probe").unwrap_or(false)
    })
    .unwrap();
    app.press("id:diagnostics-probe").unwrap();
    app.wait(Duration::from_millis(80)).unwrap();
    assert!(
        host.commands()
            .iter()
            .any(|c| c.command == "diagnostics.probe"),
        "expected diagnostics.probe command"
    );

    // Navigate to About via Settings -> About section tab on desktop
    app.press("id:desktop-nav-settings").unwrap();
    app.wait_for("id:settings-section-about").unwrap();
    app.press("id:settings-section-about").unwrap();
    app.wait_for("id:about-scroll").unwrap();

    app.press("id:about-source-0").unwrap();
    app.wait(Duration::from_millis(60)).unwrap();
    assert!(
        app.screen()
            .opened_urls()
            .iter()
            .any(|u| u == ABOUT_LINKS[0].url),
        "expected opened_urls to contain {}, got: {:?}",
        ABOUT_LINKS[0].url,
        app.screen().opened_urls()
    );

    app.press("id:about-privacy").unwrap();
    app.wait_for("Paws stores configurations locally only.")
        .unwrap();
}

#[test]
fn settings_tab_shows_live_trailing_descriptions_and_navigates() {
    let host = MockHost::new();
    let mut app = start_phone(&host, "zh-CN");

    app.wait_for("id:bottom-navigation").unwrap();
    app.press("id:nav-tools").unwrap();

    for tid in [
        "id:tool-settings",
        "id:tool-appearance",
        "id:tool-connections",
        "id:tool-resources",
        "id:tool-logs",
        "id:tool-diagnostics",
        "id:tool-backups",
        "id:tool-converter",
        "id:tool-about",
    ] {
        app.wait_for(tid).unwrap();
    }

    for summary in [
        "自动 · MTU 1500",
        "跟随系统 · 简体中文",
        "活动连接与请求",
        "分流规则与资源",
        "运行日志与归档",
        "连通检测与恢复",
        "本地与 WebDAV",
        "订阅格式与规则",
        "v2.0.0",
    ] {
        app.wait_for(summary).unwrap();
    }
}

#[test]
fn traffic_tab_renders_plot_hero_and_diagnostic_entries() {
    let host = MockHost::new();
    let mut app = start_phone(&host, "zh-CN");

    app.wait_for("id:bottom-navigation").unwrap();
    app.press("id:nav-traffic").unwrap();

    app.wait_for("id:traffic-chart").unwrap();
    app.wait_for("已连接").unwrap();
    app.wait_for("Mihomo").unwrap();
    app.wait_for("本次累计 5.0 KB").unwrap();

    app.wait_for("id:traffic-connections").unwrap();
    app.wait_for("id:traffic-requests").unwrap();
    app.wait_for("id:traffic-dns").unwrap();
    app.wait_for("1 个活跃").unwrap();
    app.wait_for("历史记录").unwrap();
    app.wait_for("命中 30/42").unwrap();

    // Navigate to request history directly from Traffic tab
    app.press("id:traffic-requests").unwrap();
    app.wait_for("id:activity-search").unwrap();
    app.wait_for("api.example.com").unwrap();
    app.press("id:nav-back").unwrap();
    app.wait_for("id:traffic-chart").unwrap();

    // Navigate to DNS diagnostics
    app.press("id:traffic-dns").unwrap();
    app.wait_for("DNS 劫持").unwrap();
}

#[test]
fn scoped_form_error_never_leaks_across_dialogs_or_pages() {
    let host = MockHost::new();
    host.set_failing_command("profiles.importUrl", Some("Simulated short import error"));
    host.set_failing_command(
        "rules.lookup",
        Some("Line 1\nLine 2\nLine 3\nLine 4 detailed rule lookup failure"),
    );

    let mut app = start_desktop(&host, "zh-CN");
    app.wait_for("id:desktop-sidebar").unwrap();
    app.press("id:nav-profiles").unwrap();
    app.wait_for("id:add-profile").unwrap();

    // Trigger scoped import error inside Add Subscription dialog
    app.press("id:add-profile").unwrap();
    app.wait_for("id:profile-input").unwrap();
    app.type_text("id:profile-input", "https://bad.example.com/sub")
        .unwrap();
    app.press("id:submit-import").unwrap();
    app.wait_for("id:profile-import-error").unwrap();
    app.wait_for("Simulated short import error").unwrap();

    // Short error should not render a details modal trigger, and scoped error must not double-toast
    assert!(
        !app.screen()
            .matches("id:profile-import-error-details")
            .unwrap(),
        "short inline error should omit the View details button"
    );
    assert!(
        !app.screen().matches("id:sonner-viewport").unwrap(),
        "scoped form error must not emit a duplicate global toast"
    );

    // Editing input clears the scoped form error immediately
    app.type_text("id:profile-input", "2").unwrap();
    app.wait(Duration::from_millis(40)).unwrap();
    assert!(
        !app.screen().matches("id:profile-import-error").unwrap(),
        "editing form field should clear scoped import error"
    );

    // Trigger it again, dismiss dialog, and verify it does NOT leak into Resources -> Rule Lookup
    app.press("id:submit-import").unwrap();
    app.wait_for("id:profile-import-error").unwrap();
    app.on_dialog(|_req| DialogAnswer::Press("放弃修改".to_owned()));
    app.press("取消").unwrap();
    app.wait(Duration::from_millis(60)).unwrap();

    app.press("id:desktop-nav-resources").unwrap();
    app.wait_for("id:lookup-rule").unwrap();
    app.wait_until("lookup-rule enabled", Duration::from_secs(2), |s| {
        s.enabled("id:lookup-rule").unwrap_or(false)
    })
    .unwrap();
    app.press("id:lookup-rule").unwrap();
    app.wait_for("id:rule-lookup-query").unwrap();
    assert!(
        !app.screen().matches("id:rule-lookup-error").unwrap(),
        "error from import dialog must never leak into rule lookup dialog"
    );

    // Multiline lookup failure shows inline error WITH details modal button
    app.type_text("id:rule-lookup-query", "example.com")
        .unwrap();
    app.press("查询").unwrap();
    app.wait_for("id:rule-lookup-error").unwrap();
    app.wait_for("id:rule-lookup-error-details").unwrap();
    app.press("id:rule-lookup-error-details").unwrap();
    app.wait_for("id:rule-lookup-error-list").unwrap();
    app.press("id:rule-lookup-error-close").unwrap();
}

#[test]
fn background_refresh_failure_uses_toast_without_trailing_error_dump() {
    let host = MockHost::new();
    let mut app = start_phone(&host, "zh-CN");

    app.wait_for("id:bottom-navigation").unwrap();
    app.press("id:nav-profiles").unwrap();
    app.wait_for("id:profiles-list").unwrap();
    app.wait_for("Alpha Sub").unwrap();

    // Simulate background refresh failure on already-loaded Profiles domain
    host.set_failing_query("profiles", true);
    host.push_domain_changed("profiles");

    // Toast capsule AND compact header retry button appear while cached page stays intact
    app.wait_for("id:sonner-viewport").unwrap();
    app.wait_for("Simulated query failure for profiles")
        .unwrap();
    app.wait_for("id:header-domain-retry").unwrap();
    assert!(
        app.screen().matches("id:profiles-list").unwrap(),
        "cached page content must remain intact during background refresh failure"
    );
    assert_eq!(
        app.screen().count("id:page-data-retry").unwrap(),
        0,
        "page_data_wrapper must not inject trailing_err below loaded pages"
    );

    // Mobile toast omits permanent × button and dismisses when tapped
    assert!(
        !app.screen().matches("id:dismiss-toast-1").unwrap(),
        "mobile toast capsule should omit bulky permanent × button"
    );
    app.press("id:toast-1").unwrap();
    app.wait(Duration::from_millis(320)).unwrap();
    assert!(
        !app.screen().matches("id:toast-1").unwrap(),
        "tapping mobile toast capsule should dismiss it"
    );

    // Tapping id:header-domain-retry recovers once the failing query succeeds again
    host.set_failing_query("profiles", false);
    app.press("id:header-domain-retry").unwrap();
    app.wait_until(
        "header retry clears on recovery",
        Duration::from_secs(2),
        |s| !s.matches("id:header-domain-retry").unwrap_or(true),
    )
    .unwrap();
    app.wait_for("Alpha Sub").unwrap();
}

#[test]
fn phone_route_revisit_preserves_view_state_and_shows_actual_back_title() {
    let host = MockHost::new();
    let mut app = start_phone(&host, "zh-CN");

    app.wait_for("id:bottom-navigation").unwrap();
    app.press("id:nav-traffic").unwrap();
    app.wait_for("id:traffic-chart").unwrap();

    // 1st visit: Traffic -> Requests (back button must say "流量", not "设置")
    app.press("id:traffic-requests").unwrap();
    app.wait_for("id:activity-search").unwrap();
    app.wait_for("api.example.com").unwrap();
    app.wait_for("id:nav-back").unwrap();
    assert!(
        app.screen().matches("流量").unwrap() && !app.screen().matches("设置").unwrap(),
        "back button from Traffic -> Requests should show previous route title 流量, got: {:?}",
        app.screen().texts()
    );
    app.press("id:nav-back").unwrap();
    app.wait_for("id:traffic-chart").unwrap();

    // 2nd visit: Traffic -> Requests must NOT panic on disposed view_state Signals
    app.press("id:traffic-requests").unwrap();
    app.wait_for("id:activity-search").unwrap();
    app.wait_for("api.example.com").unwrap();
    assert!(
        app.screen().matches("流量").unwrap() && !app.screen().matches("设置").unwrap(),
        "back button on 2nd visit should still show 流量"
    );
    app.press("id:nav-back").unwrap();
    app.wait_for("id:traffic-chart").unwrap();

    // 1st & 2nd visit: Traffic -> Connections
    app.press("id:traffic-connections").unwrap();
    app.wait_for("id:activity-search").unwrap();
    assert!(
        app.screen().matches("流量").unwrap() && !app.screen().matches("设置").unwrap(),
        "back button from Traffic -> Connections should show 流量"
    );
    app.press("id:nav-back").unwrap();
    app.wait_for("id:traffic-chart").unwrap();

    app.press("id:traffic-connections").unwrap();
    app.wait_for("id:activity-search").unwrap();
    assert!(
        app.screen().matches("流量").unwrap() && !app.screen().matches("设置").unwrap(),
        "back button on 2nd Connections visit should show 流量"
    );
    app.press("id:nav-back").unwrap();
    app.wait_for("id:traffic-chart").unwrap();

    // 1st & 2nd visit: Dashboard -> All Proxies
    app.press("id:nav-dashboard").unwrap();
    app.wait_for("id:all-proxies").unwrap();
    app.press("id:all-proxies").unwrap();
    app.wait_for("id:group-Proxy").unwrap();
    app.press("id:nav-back").unwrap();
    app.wait_for("id:all-proxies").unwrap();

    app.press("id:all-proxies").unwrap();
    app.wait_for("id:group-Proxy").unwrap();
    app.press("id:nav-back").unwrap();
    app.wait_for("id:all-proxies").unwrap();
}

#[test]
fn canceling_import_file_produces_zero_error_toast() {
    let host = MockHost::new();
    let mut app = start_phone(&host, "zh-CN");

    app.wait_for("id:bottom-navigation").unwrap();
    app.press("id:nav-tools").unwrap();
    app.wait_for("id:tool-backups").unwrap();

    // Backups -> Choose a backup file (host returns Value::Null on picker cancel)
    app.press("id:tool-backups").unwrap();
    app.wait_for("选择备份文件…").unwrap();
    app.press("选择备份文件…").unwrap();
    app.wait(Duration::from_millis(120)).unwrap();
    assert!(
        !app.screen().matches("id:sonner-viewport").unwrap(),
        "canceling backup file import must not show an error toast"
    );

    // Resources -> Import rules (host returns Value::Null on picker cancel)
    app.press("id:nav-back").unwrap();
    app.wait_for("id:tool-resources").unwrap();
    app.press("id:tool-resources").unwrap();
    app.wait_for("id:resources-list").unwrap();
    app.wait_for("导入规则").unwrap();
    app.press("导入规则").unwrap();
    app.wait(Duration::from_millis(120)).unwrap();
    assert!(
        !app.screen().matches("id:sonner-viewport").unwrap(),
        "canceling rule file import must not show an error toast"
    );
}

#[test]
fn resources_virtualized_list_keeps_search_mounted_and_filters_rules() {
    let host = MockHost::new();
    let mut app = start_desktop(&host, "zh-CN");

    app.wait_for("id:desktop-sidebar").unwrap();
    app.press("id:desktop-nav-resources").unwrap();
    app.wait_for("id:resources-list").unwrap();
    app.wait_for("id:resources-search").unwrap();
    app.wait_for("DOMAIN-SUFFIX,example.com,Proxy").unwrap();

    app.type_text("id:resources-search", "example").unwrap();
    assert_eq!(
        app.screen()
            .input_field_text("id:resources-search")
            .unwrap(),
        Some("example")
    );
    app.wait_for("DOMAIN-SUFFIX,example.com,Proxy").unwrap();
}

#[test]
fn settings_revisit_unregisters_leave_guard_without_panic() {
    let host = MockHost::new();
    let mut app = start_desktop(&host, "zh-CN");

    app.wait_for("id:desktop-sidebar").unwrap();
    // 1st visit to Settings (Network) -> switch to Overview (unmounts Settings & runs cleanup)
    app.press("id:desktop-nav-settings").unwrap();
    app.wait_for("id:vpn-mtu").unwrap();
    app.press("id:nav-dashboard").unwrap();
    app.wait_for("id:home-connection-action").unwrap();

    // 2nd visit to Settings (Network) -> switch back to Overview must NOT panic on disposed guard
    app.press("id:desktop-nav-settings").unwrap();
    app.wait_for("id:vpn-mtu").unwrap();
    app.press("id:nav-dashboard").unwrap();
    app.wait_for("id:home-connection-action").unwrap();
}

#[test]
fn phone_object_menu_navigates_and_mobile_connection_sheet_has_single_header() {
    let host = MockHost::new();
    let mut app = start_phone(&host, "zh-CN");

    app.wait_for("id:bottom-navigation").unwrap();

    // Phone Subscriptions -> ⋯ (object_menu bottom sheet) -> Converter must release OverlayGuard synchronously
    app.press("id:nav-profiles").unwrap();
    app.wait_for("id:profiles-more").unwrap();
    app.press("id:profiles-more").unwrap();
    app.wait_for("id:open-converter").unwrap();
    app.press("id:open-converter").unwrap();
    app.wait_for("id:converter-build").unwrap();

    // Pop Converter back to primary tabs, then Traffic -> Connections -> tap row
    app.press("id:nav-back").unwrap();
    app.wait_for("id:bottom-navigation").unwrap();
    app.press("id:nav-traffic").unwrap();
    app.wait_for("id:traffic-connections").unwrap();
    app.press("id:traffic-connections").unwrap();
    app.wait_for("id:activity-row-connection-conn-1").unwrap();
    app.press("id:activity-row-connection-conn-1").unwrap();
    app.wait_for("id:copy-for-conn-1").unwrap();
    assert!(
        !app.screen().matches("id:activity-detail-close").unwrap(),
        "mobile connection detail bottom sheet must not duplicate header close button"
    );
    let subtitle_count = app
        .screen()
        .texts()
        .iter()
        .filter(|t| t.contains("TCP · ") && t.contains("建立于"))
        .count();
    assert_eq!(
        subtitle_count,
        1,
        "mobile connection detail bottom sheet should render header subtitle once, texts={:?}",
        app.screen().texts()
    );
}

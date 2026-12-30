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

    let nav_node = |app: &nsh_testing::Headless| {
        app.screen()
            .layout_nodes()
            .into_iter()
            .find(|n| n.test_id.as_deref() == Some("nav-profiles"))
            .unwrap()
            .id
    };
    let nav_before = nav_node(&app);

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
    assert_eq!(nav_node(&app), nav_before, "status remounted sidebar tabs");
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
fn converter_checkbox_exposes_and_toggles_the_actual_draft_value() {
    let host = MockHost::new();
    let mut app = start_phone(&host, "zh-CN");
    app.wait_for("id:nav-tools").unwrap();
    app.press("id:nav-tools").unwrap();
    app.press("id:tool-converter").unwrap();
    app.wait_for("id:converter-mode-advanced").unwrap();
    app.press("id:converter-mode-advanced").unwrap();
    let flag = "id:converter-flag-udp";
    app.wait_for(flag).unwrap();
    let before = app
        .screen()
        .accessibility_state(flag)
        .unwrap()
        .checked
        .unwrap();
    let expected = if before == nsh_core::Checked::True {
        nsh_core::Checked::False
    } else {
        nsh_core::Checked::True
    };
    app.press(flag).unwrap();
    app.wait(Duration::from_millis(80)).unwrap();
    assert_eq!(
        app.screen().accessibility_state(flag).unwrap().checked,
        Some(expected)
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
    app.wait_for("nsh-platform-harmonyos 0.11.0").unwrap();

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
        "v2.1.0",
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
    let menu_node = |app: &nsh_testing::Headless| {
        app.screen()
            .layout_nodes()
            .into_iter()
            .find(|n| n.test_id.as_deref() == Some("open-converter"))
            .unwrap()
            .id
    };
    let original = menu_node(&app);
    // A host refresh while reading the menu must not dismiss or remount the sheet.
    host.push_domain_changed("config");
    host.push_domain_changed("profiles");
    app.wait(Duration::from_millis(220)).unwrap();
    assert_eq!(original, menu_node(&app), "refresh remounted the menu");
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

fn resize(app: &mut nsh_testing::Headless, width: f32, height: f32) {
    app.set_viewport(Size {
        width: Points(width),
        height: Points(height),
    })
    .unwrap();
}

fn visible_box(app: &nsh_testing::Headless, id: &str) -> nsh_core::geometry::Bounds<Points> {
    let layout = app
        .screen()
        .layout(&format!("id:{id}"))
        .unwrap()
        .unwrap_or_else(|| panic!("missing {id}"));
    assert!(
        !layout.hidden
            && !layout.clipped
            && layout.bounds.size.width.0 > 0.0
            && layout.bounds.size.height.0 > 0.0,
        "{id}: {layout:?}"
    );
    layout.bounds
}

#[test]
fn subscription_import_keeps_actions_above_keyboard_and_draft_on_resize() {
    for tablet in [false, true] {
        let host = MockHost::new();
        let mut app = if tablet {
            start_tablet(&host, "zh-CN")
        } else {
            start_phone(&host, "zh-CN")
        };
        app.wait_for("id:nav-profiles").unwrap();
        app.press("id:nav-profiles").unwrap();
        app.press("id:add-profile").unwrap();
        app.wait_for("id:profile-input").unwrap();
        let local = visible_box(&app, "import-local-file");
        let qr = visible_box(&app, "import-scan-qr");
        let field = visible_box(&app, "profile-input");
        assert!((local.size.width.0 - qr.size.width.0).abs() <= 1.);
        assert!(local.size.width.0 + qr.size.width.0 >= field.size.width.0 - 16.);
        app.type_text("id:profile-input", "https://example.com/test.yaml")
            .unwrap();
        app.type_text("id:profile-import-name", "Demo").unwrap();
        app.set_environment("software keyboard", |env| {
            env.keyboard_height = Points(300.);
            env.safe_area.bottom = Points(24.);
            env.safe_area.top = Points(36.);
        })
        .unwrap();
        for (w, h) in if tablet {
            [(1024., 768.), (620., 900.)]
        } else {
            [(390., 844.), (320., 640.)]
        } {
            resize(&mut app, w, h);
            let submit = visible_box(&app, "submit-import");
            assert!(
                submit.origin.y.0 + submit.size.height.0 <= h - 300.,
                "{w} {h} submit {submit:?}"
            );
            assert_eq!(
                app.screen()
                    .input_field_text("id:profile-import-name")
                    .unwrap(),
                Some("Demo")
            );
        }
        app.press("id:submit-import").unwrap();
        app.wait(Duration::from_millis(70)).unwrap();
        assert_eq!(
            host.commands()
                .iter()
                .filter(|cmd| cmd.command == "profiles.importUrl" && cmd.payload["name"] == "Demo")
                .count(),
            1
        );
    }
}

#[test]
fn desktop_columns_and_toolbar_stay_reachable_across_inspector_breakpoint() {
    let host = MockHost::new();
    let mut app = start_desktop(&host, "en-US");
    app.wait_for("id:desktop-sidebar").unwrap();
    host.channel
        .send(
            "core.preferences",
            serde_json::json!({"language":"en","theme":"system"}),
        )
        .unwrap();
    app.set_environment("dark appearance", |env| {
        env.color_scheme = nsh_core::platform::ColorScheme::Dark;
    })
    .unwrap();
    // Desktop content is in an app-owned window. The platform reports its
    // caption buttons to that window, independently of the hidden host.
    let window = app
        .screen()
        .layout_nodes()
        .into_iter()
        .find(|n| n.kind == nsh_core::ViewKind::Modal)
        .unwrap();
    let controls = nsh_core::geometry::Edges {
        top: Points(48.),
        right: Points(140.),
        ..Default::default()
    };
    app.engine().control().dispatch_event(
        window.id,
        nsh_core::EventKind::Window,
        nsh_core::EventPayload::Window(Box::new(nsh_core::desktop::WindowEvent::TitleBar(
            controls,
        ))),
    );
    resize(&mut app, 440., 680.);
    app.press("id:nav-profiles").unwrap();
    app.wait_for("Subscriptions").unwrap();
    let title = visible_box(&app, "nav-title");
    assert!(title.size.width.0 >= 66., "{title:?}");
    for id in ["open-converter", "refresh-profiles", "add-profile"] {
        let b = visible_box(&app, id);
        assert!(b.origin.x.0 + b.size.width.0 <= 300., "{id} {b:?}");
    }
    assert!(!app.screen().matches("id:desktop-toggle-sidebar").unwrap());
    app.press("id:desktop-nav-connections").unwrap();
    app.wait_for("id:activity-table-row-conn-1").unwrap();
    for w in [440., 672., 768., 1024., 1280.] {
        resize(&mut app, w, 720.);
        for split in [false, true] {
            if split {
                if w < 672. {
                    continue;
                }
                app.press("id:activity-table-row-conn-1").unwrap();
                app.wait_for("id:activity-detail-panel").unwrap();
            }
            let row = visible_box(&app, "activity-table-row-conn-1");
            let target = visible_box(&app, "activity-table-destination-conn-1");
            let close = visible_box(&app, "close-connection-conn-1");
            assert!(
                target.size.width.0 >= 100.
                    && close.origin.x.0 >= target.origin.x.0 + target.size.width.0
            );
            assert!(close.origin.x.0 + close.size.width.0 <= row.origin.x.0 + row.size.width.0);
            if split {
                let panel = visible_box(&app, "activity-detail-panel");
                assert!(panel.origin.x.0 >= row.origin.x.0 + row.size.width.0);
                app.press("id:activity-detail-close").unwrap();
            }
        }
    }
    assert!(
        !host
            .commands()
            .iter()
            .any(|c| c.command == "connections.close")
    );
}

#[test]
fn pad_split_selection_stays_in_place_and_archives_have_no_live_inspector() {
    let host = MockHost::new();
    let mut app = start_tablet(&host, "zh-CN");
    app.wait_for("id:desktop-sidebar").unwrap();
    resize(&mut app, 840., 960.);
    assert_eq!(visible_box(&app, "desktop-sidebar").size.width.0, 64.);
    app.press("id:desktop-toggle-sidebar").unwrap();
    assert_eq!(visible_box(&app, "desktop-sidebar").size.width.0, 232.);
    app.press("id:nav-profiles").unwrap();
    app.wait_for("id:open-profile-p1").unwrap();
    app.press("id:open-profile-p1").unwrap();
    app.wait_for("id:profile-detail-panel").unwrap();
    assert!(!app.screen().matches("id:nav-back").unwrap());
    assert!(app.screen().matches("id:add-profile").unwrap());
    let collection = visible_box(&app, "profiles-collection");
    let detail = visible_box(&app, "profile-detail-panel");
    assert!(collection.size.width.0 >= 260. && detail.size.width.0 >= 340.);
    app.press("id:desktop-nav-logs").unwrap();
    app.wait_for("id:logs-detail-panel").unwrap();
    app.press("id:log-12:00:01").unwrap();
    app.press("id:logs-tab-history").unwrap();
    app.wait_for("id:log-archives-list").unwrap();
    assert!(!app.screen().matches("id:logs-detail-panel").unwrap());
    assert!(!app.screen().matches("id:logs-clear").unwrap());
    resize(&mut app, 620., 900.);
    app.wait_for("id:log-archives-list").unwrap();
    assert!(!app.screen().matches("id:log-detail-copy").unwrap());
    app.press("id:nav-back").unwrap();
    app.wait_for("id:bottom-navigation").unwrap();
}

#[test]
fn narrow_pad_settings_back_returns_to_hub_after_switching_section_in_landscape() {
    let host = MockHost::new();
    let mut app = start_tablet(&host, "zh-CN");
    app.wait_for("id:desktop-sidebar").unwrap();
    resize(&mut app, 620., 900.);
    app.press("id:nav-tools").unwrap();
    app.press("id:tool-settings").unwrap();
    app.wait_for("id:vpn-mtu").unwrap();
    resize(&mut app, 1140., 760.);
    app.press("id:settings-section-appearance").unwrap();
    app.wait(Duration::from_millis(60)).unwrap();
    assert!(
        app.screen()
            .selected("id:settings-section-appearance")
            .unwrap()
    );
    resize(&mut app, 620., 900.);
    app.press("id:nav-back").unwrap();
    app.wait(Duration::from_millis(50)).unwrap();
    assert!(app.screen().matches("id:bottom-navigation").unwrap());
    assert!(app.screen().matches("id:tool-settings").unwrap());
}

#[test]
fn phone_landscape_retains_tabs_and_editor_above_keyboard() {
    let host = MockHost::new();
    let mut app = start_phone(&host, "zh-CN");
    app.wait_for("id:bottom-navigation").unwrap();
    resize(&mut app, 920., 420.);
    app.wait_for("id:bottom-navigation").unwrap();
    assert!(!app.screen().matches("id:desktop-sidebar").unwrap());
    app.press("id:nav-profiles").unwrap();
    app.wait_for("id:open-profile-p1").unwrap();
    app.press("id:open-profile-p1").unwrap();
    app.wait_for("id:profile-edit-yaml-detail").unwrap();
    resize(&mut app, 360., 744.);
    app.press("id:profile-edit-yaml-detail").unwrap();
    app.wait_for("id:profile-yaml-editor").unwrap();
    app.type_text("id:profile-yaml-editor", "# draft\n")
        .unwrap();
    app.set_environment("large text and keyboard", |env| {
        env.keyboard_height = Points(300.);
        env.safe_area.bottom = Points(24.);
        env.safe_area.top = Points(32.);
        env.font_scale = 1.3;
    })
    .unwrap();
    for find in [false, true] {
        if find {
            app.press("id:editor-find").unwrap();
            app.wait_for("id:editor-search").unwrap();
            app.type_text("id:editor-search", "draft").unwrap();
        }
        let editor = visible_box(&app, "profile-yaml-editor");
        let footer = visible_box(&app, "editor-status");
        assert!(editor.size.height.0 >= 80., "{editor:?}");
        assert!(editor.origin.y.0 + editor.size.height.0 <= footer.origin.y.0);
        assert!(footer.origin.y.0 + footer.size.height.0 <= 444.);
    }
    assert!(
        !host
            .commands()
            .iter()
            .any(|cmd| cmd.command == "profiles.save")
    );
}

#[test]
fn pad_sidebar_can_return_to_root_after_widening_a_nested_phone_route() {
    let host = MockHost::new();
    let mut app = start_tablet(&host, "zh-CN");
    app.wait_for("id:desktop-sidebar").unwrap();
    resize(&mut app, 700., 900.);
    app.press("id:all-proxies").unwrap();
    app.wait_for("id:group-Proxy").unwrap();
    resize(&mut app, 1100., 800.);
    app.press("id:nav-dashboard").unwrap();
    app.wait_for("id:home-connection-action").unwrap();
    assert!(app.screen().selected("id:nav-dashboard").unwrap());
    assert!(!app.screen().matches("id:nav-back").unwrap());
}

#[test]
fn profile_row_menu_survives_refresh_and_targets_original_item() {
    let host = MockHost::new();
    let mut app = start_phone(&host, "zh-CN");
    app.wait_for("id:nav-profiles").unwrap();
    app.press("id:nav-profiles").unwrap();
    app.wait_for("id:profile-menu-p1").unwrap();
    app.press("id:profile-menu-p1").unwrap();
    app.wait_for("id:edit-yaml-p1").unwrap();
    for domain in ["profiles", "config", "profiles"] {
        host.push_domain_changed(domain);
        app.wait(Duration::from_millis(100)).unwrap();
        assert!(app.screen().matches("id:edit-yaml-p1").unwrap());
    }
    app.press("id:edit-yaml-p1").unwrap();
    app.wait_for("id:profile-yaml-editor").unwrap();
}

#[test]
fn appearance_uses_native_selection_and_adapts_to_available_space() {
    let host = MockHost::new();
    let mut app = start_desktop(&host, "zh-CN");
    app.wait_for("id:desktop-nav-settings").unwrap();
    app.press("id:desktop-nav-settings").unwrap();
    app.press("id:settings-section-appearance").unwrap();
    app.wait_for("id:appearance-theme-system").unwrap();
    for (w, h, wide) in [(1280., 900., true), (440., 720., false), (920., 800., true)] {
        resize(&mut app, w, h);
        let bar = visible_box(&app, "settings-section-bar");
        let tab = visible_box(&app, "settings-section-appearance");
        assert!(tab.size.width.0 > bar.size.width.0 * 0.20);
        let lang = visible_box(&app, "appearance-lang-system");
        let theme = visible_box(&app, "appearance-theme-system");
        if wide {
            assert!((lang.origin.y.0 - theme.origin.y.0).abs() < 1.);
            assert!(lang.origin.x.0 + lang.size.width.0 < theme.origin.x.0);
        } else {
            assert!(lang.origin.y.0 + lang.size.height.0 < theme.origin.y.0);
        }
    }
    app.press("id:appearance-theme-dark").unwrap();
    app.wait(Duration::from_millis(100)).unwrap();
    assert!(
        host.commands()
            .iter()
            .any(|c| c.command == "preferences.set" && c.payload["theme"] == "dark")
    );
    assert_eq!(
        app.screen()
            .accessibility_state("id:appearance-theme-dark")
            .unwrap()
            .checked,
        Some(nsh_core::Checked::True)
    );
    app.press("id:appearance-lang-en").unwrap();
    app.wait_for("Language").unwrap();
    assert_eq!(
        app.screen()
            .accessibility_state("id:appearance-lang-en")
            .unwrap()
            .checked,
        Some(nsh_core::Checked::True)
    );
}

#[test]
fn settings_draft_and_switch_are_accessible_above_the_keyboard() {
    let host = MockHost::new();
    let mut app = start_phone(&host, "zh-CN");
    app.wait_for("id:nav-tools").unwrap();
    app.press("id:nav-tools").unwrap();
    app.press("id:tool-settings").unwrap();
    app.wait_for("id:vpn-dns-hijack").unwrap();
    let switch = "id:vpn-dns-hijack";
    let original = app
        .screen()
        .accessibility_state(switch)
        .unwrap()
        .checked
        .unwrap();
    app.press(switch).unwrap();
    app.wait_for("id:settings-draft-bar").unwrap();
    assert_ne!(
        app.screen().accessibility_state(switch).unwrap().checked,
        Some(original)
    );
    app.set_environment("keyboard and large text", |env| {
        env.keyboard_height = Points(310.);
        env.safe_area.bottom = Points(28.);
        env.font_scale = 1.35;
        env.reduce_motion = true;
    })
    .unwrap();
    resize(&mut app, 320., 640.);
    let discard = visible_box(&app, "settings-discard");
    assert!(discard.origin.y.0 + discard.size.height.0 <= 330.5);
    app.press("id:settings-discard").unwrap();
    app.wait(Duration::from_millis(70)).unwrap();
    assert!(!app.screen().matches("id:settings-draft-bar").unwrap());
    assert_eq!(
        app.screen().accessibility_state(switch).unwrap().checked,
        Some(original)
    );
    assert!(!host.commands().iter().any(|c| c.command == "settings.vpn"));
}

#[test]
fn webdav_validation_is_next_to_the_url_and_keeps_the_draft_on_resize() {
    let host = MockHost::new();
    let mut app = start_tablet(&host, "zh-CN");
    app.wait_for("id:desktop-nav-settings").unwrap();
    app.press("id:desktop-nav-settings").unwrap();
    app.press("id:settings-section-backups").unwrap();
    app.wait_for("id:webdav-url").unwrap();
    app.type_text("id:webdav-username", "Demo").unwrap();
    app.type_text("id:webdav-url", "http://example.org")
        .unwrap();
    app.wait_for("id:webdav-url-error").unwrap();
    let url = visible_box(&app, "webdav-url");
    let err = visible_box(&app, "webdav-url-error");
    let usr = visible_box(&app, "webdav-username");
    assert!(
        url.origin.y.0 + url.size.height.0 <= err.origin.y.0
            && err.origin.y.0 + err.size.height.0 < usr.origin.y.0
    );
    assert!(!app.screen().enabled("id:webdav-upload").unwrap());
    app.clear("id:webdav-url").unwrap();
    app.type_text("id:webdav-url", "https://example.org/backup.json")
        .unwrap();
    resize(&mut app, 600., 920.);
    assert!(!app.screen().matches("id:webdav-url-error").unwrap());
    assert!(app.screen().enabled("id:webdav-upload").unwrap());
    assert_eq!(
        app.screen().input_field_text("id:webdav-username").unwrap(),
        Some("Demo")
    );
    assert_eq!(
        app.screen().input_field_text("id:webdav-url").unwrap(),
        Some("https://example.org/backup.json")
    );
    assert!(
        !host
            .commands()
            .iter()
            .any(|c| c.command.starts_with("backups."))
    );
}

#[test]
fn dns_policy_rejects_incomplete_entries_before_submit() {
    let host = MockHost::new();
    let mut app = start_desktop(&host, "zh-CN");
    app.wait_for("id:desktop-nav-settings").unwrap();
    app.press("id:desktop-nav-settings").unwrap();
    app.wait_for("id:dns-policy").unwrap();
    app.clear("id:dns-policy").unwrap();
    app.type_text("id:dns-policy", "example.org=").unwrap();
    app.wait_for("id:dns-policy-error").unwrap();
    assert!(!app.screen().enabled("id:save-dns").unwrap());
    app.clear("id:dns-policy").unwrap();
    app.type_text("id:dns-policy", "example.org=192.0.2.1")
        .unwrap();
    assert!(!app.screen().matches("id:dns-policy-error").unwrap());
    assert!(app.screen().enabled("id:save-dns").unwrap());
}

#[test]
fn subscription_meter_matches_uploaded_plus_downloaded_bytes_in_list_and_detail() {
    fn assert_fill(app: &nsh_testing::Headless, id: &str, fraction: f32) {
        let nodes = app.screen().layout_nodes();
        let meter = nodes
            .iter()
            .find(|n| n.test_id.as_deref() == Some(id))
            .unwrap();
        let track = nodes.iter().find(|n| n.parent == meter.id).unwrap();
        let fill = nodes.iter().find(|n| n.parent == track.id).unwrap();
        let width = track.bounds.size.width.0;
        assert!(width > 50., "{id}: {width}");
        assert!(
            (fill.bounds.size.width.0 - width * fraction).abs() <= 1.,
            "{id}: expected {fraction} of {width}, got {:?}",
            fill.bounds
        );
    }
    for tablet in [false, true] {
        let host = MockHost::new();
        host.set_subscription_usage(25, 100, Some(1000));
        let mut app = if tablet {
            start_tablet(&host, "zh-CN")
        } else {
            start_phone(&host, "zh-CN")
        };
        app.wait_for("id:nav-profiles").unwrap();
        app.press("id:nav-profiles").unwrap();
        app.wait_for("id:profile-usage-p1").unwrap();
        assert_fill(&app, "profile-usage-p1", 0.125);
        host.set_subscription_usage(120, 630, Some(1000));
        host.push_domain_changed("profiles");
        app.wait_for("750 B / 1000 B").unwrap();
        assert_fill(&app, "profile-usage-p1", 0.75);
        app.press("id:open-profile-p1").unwrap();
        app.wait_for("id:profile-detail-usage-p1").unwrap();
        assert_fill(&app, "profile-detail-usage-p1", 0.75);
    }
    for (up, down, total, expected) in [
        (0, 0, Some(1000), Some(0.0)),
        (1, 9, Some(1000), Some(0.01)),
        (50, 200, Some(1000), Some(0.25)),
        (500, 500, Some(1000), Some(1.0)),
        (400, 900, Some(1000), Some(1.0)),
        (20, 30, Some(0), None),
        (20, 30, None, None),
    ] {
        let host = MockHost::new();
        host.set_subscription_usage(up, down, total);
        let mut app = start_desktop(&host, "zh-CN");
        app.wait_for("id:nav-profiles").unwrap();
        app.press("id:nav-profiles").unwrap();
        app.wait_for("id:profile-detail-panel").unwrap();
        for id in ["profile-usage-p1", "profile-detail-usage-p1"] {
            if let Some(fraction) = expected {
                assert_fill(&app, id, fraction);
            } else {
                assert!(!app.screen().matches(&format!("id:{id}")).unwrap());
            }
        }
        if let Some(fraction) = expected {
            resize(&mut app, 460., 740.);
            assert_fill(&app, "profile-usage-p1", fraction);
        }
    }
}

#[test]
fn connection_action_keeps_size_and_pending_indicator_across_status_updates() {
    let id = "id:home-connection-action";
    for (start, height) in [
        (
            start_phone as fn(&MockHost, &str) -> nsh_testing::Headless,
            48.0,
        ),
        (start_tablet, 48.0),
        (start_desktop, 34.0),
    ] {
        let host = MockHost::new();
        let (tx, rx) = std::sync::mpsc::channel();
        host.channel.handle("core.command", move |call| {
            tx.send(call).unwrap();
        });
        let mut app = start(&host, "zh-CN");
        app.wait_for(id).unwrap();
        let size = visible_box(&app, "home-connection-action").size;
        assert_eq!(size.height.0, height);
        for (command, busy_label, ready_label, connected) in [
            ("vpn.stop", "正在断开", "连接", false),
            ("vpn.start", "正在连接", "停止", true),
        ] {
            app.press(id).unwrap();
            let call = rx.recv_timeout(Duration::from_secs(1)).unwrap();
            assert_eq!(call.data()["command"], command);
            app.wait_until("connection action busy", Duration::from_secs(2), |s| {
                s.accessibility_state(id)
                    .is_ok_and(|a| a.busy && a.disabled)
            })
            .unwrap();
            assert_eq!(visible_box(&app, "home-connection-action").size, size);
            let button = app.screen().accessibility(Some(id)).unwrap().unwrap();
            assert_eq!(button.name, busy_label);
            let node = |app: &nsh_testing::Headless| {
                app.screen()
                    .layout_nodes()
                    .into_iter()
                    .find(|n| n.test_id.as_deref() == Some("home-connection-action"))
                    .unwrap()
                    .id
            };
            let original = node(&app);
            host.state.lock().unwrap().status["controllerRunning"] = serde_json::json!(connected);
            host.push_domain_changed("status");
            app.wait(Duration::from_millis(120)).unwrap();
            assert_eq!(node(&app), original, "telemetry restarted the loader");
            {
                let mut state = host.state.lock().unwrap();
                state.status["vpnLifecycle"] =
                    serde_json::json!(if connected { "connected" } else { "stopped" });
                state.status["vpnRunning"] = serde_json::json!(connected);
                state.status["networkProtected"] = serde_json::json!(connected);
            }
            host.push_domain_changed("status");
            let req = call.data()["id"].clone();
            call.resolve(serde_json::json!({"id": req, "ok": true, "data": null}));
            app.wait_until("connection action ready", Duration::from_secs(2), |s| {
                s.accessibility(Some(id))
                    .unwrap()
                    .is_some_and(|a| !a.busy && !a.disabled && a.name == ready_label)
            })
            .unwrap();
            assert_eq!(visible_box(&app, "home-connection-action").size, size);
        }
    }
}

#[test]
fn diagnostics_require_a_current_group_and_keep_the_doh_draft_on_refresh() {
    let host = MockHost::new();
    let mut app = start_desktop(&host, "zh-CN");
    app.wait_for("id:desktop-nav-diagnostics").unwrap();
    app.press("id:desktop-nav-diagnostics").unwrap();
    app.wait_for("id:diagnostics-route").unwrap();
    app.press("id:diagnostics-route").unwrap();
    app.wait_for("id:select-option-group").unwrap();
    app.press("id:select-option-group").unwrap();
    app.wait_for("id:diagnostics-group").unwrap();
    app.wait_for("请选择").unwrap();
    assert!(!app.screen().enabled("id:diagnostics-probe").unwrap());
    app.press("id:diagnostics-group").unwrap();
    app.wait_for("id:select-option-Proxy").unwrap();
    app.press("id:select-option-Proxy").unwrap();
    app.wait_until("probe ready", Duration::from_secs(2), |s| {
        s.enabled("id:diagnostics-probe").unwrap_or(false)
    })
    .unwrap();
    app.press("id:diagnostics-advanced").unwrap();
    app.wait_for("id:diagnostics-doh-group").unwrap();
    app.type_text("id:diagnostics-doh-domains", "example.com")
        .unwrap();
    app.wait_until("policy ready", Duration::from_secs(2), |s| {
        s.enabled("id:diagnostics-doh-apply").unwrap_or(false)
    })
    .unwrap();

    let groups = host.state.lock().unwrap().summary["groups"].take();
    host.state.lock().unwrap().summary["groups"] = serde_json::json!([]);
    host.push_domain_changed("summary");
    app.wait_for("id:diagnostics-no-groups").unwrap();
    assert!(!app.screen().matches("id:diagnostics-doh-group").unwrap());
    assert!(!app.screen().enabled("id:diagnostics-doh-apply").unwrap());
    assert!(app.screen().enabled("id:generate-report").unwrap());
    host.state.lock().unwrap().summary["groups"] = serde_json::json!([groups[1]]);
    host.push_domain_changed("summary");
    app.wait_for("id:diagnostics-doh-group").unwrap();
    app.wait_for("请选择").unwrap();
    assert!(!app.screen().enabled("id:diagnostics-doh-apply").unwrap());
    app.press("id:diagnostics-doh-group").unwrap();
    app.wait_for("id:select-option-GLOBAL").unwrap();
    app.press("id:select-option-GLOBAL").unwrap();
    app.wait_until("draft retained", Duration::from_secs(2), |s| {
        s.enabled("id:diagnostics-doh-apply").unwrap_or(false)
    })
    .unwrap();
    assert!(
        !host
            .commands()
            .iter()
            .any(|c| c.command == "diagnostics.serviceDns")
    );
}

#[test]
fn profile_override_tabs_preserve_pending_inputs_and_require_preview_and_confirmation() {
    for device in ["phone", "pad", "desktop"] {
        let host = MockHost::new();
        let mut app = match device {
            "phone" => start_phone(&host, "zh-CN"),
            "pad" => start_tablet(&host, "zh-CN"),
            _ => start_desktop(&host, "zh-CN"),
        };
        if device == "phone" {
            app.wait_for("id:nav-tools").unwrap();
            app.press("id:nav-tools").unwrap();
            app.press("id:tool-overrides").unwrap();
        } else {
            app.wait_for("id:desktop-nav-settings").unwrap();
            app.press("id:desktop-nav-settings").unwrap();
            app.wait_for("id:network-overrides").unwrap();
            app.press("id:network-overrides").unwrap();
        }
        app.wait_for("id:override-scope").unwrap();
        app.wait_for("id:override-network").unwrap();
        app.press("id:override-network").unwrap();
        app.wait_for("id:override-addresses").unwrap();
        app.type_text("id:override-routes", "10.0.0.0/8").unwrap();
        app.press("id:override-tab-dns").unwrap();
        app.press("id:override-dns").unwrap();
        app.wait_for("id:override-mode").unwrap();
        app.press("id:override-mode").unwrap();
        app.wait_for("id:select-option-fake-ip").unwrap();
        app.press("id:select-option-fake-ip").unwrap();
        app.wait_for("id:override-fake-filter").unwrap();
        app.type_text("id:override-fake-filter", "*.example.test")
            .unwrap();
        app.press("id:override-tab-rules").unwrap();
        app.press("id:override-insert-domain").unwrap();
        app.press("id:override-tab-scripts").unwrap();
        app.press("id:override-script-add").unwrap();
        app.wait_for("id:override-script-name").unwrap();
        app.type_text("id:override-script-code", "/* 检查编辑 */")
            .unwrap();
        app.press("id:override-script-enabled").unwrap();
        app.press("id:override-script-add").unwrap();
        app.press("id:override-script-up").unwrap();
        app.press("id:override-tab-mesh").unwrap();
        app.wait_for("id:mesh-add-0").unwrap();
        app.press("id:mesh-add-0").unwrap();
        app.wait_for("id:mesh-enabled").unwrap();
        app.press("id:mesh-inbound").unwrap();
        app.press("id:override-tab-network").unwrap();
        app.wait_for("id:override-routes").unwrap();
        app.press("id:override-preview").unwrap();
        app.wait_for("id:override-preview-result").unwrap();
        let sent = host
            .commands()
            .into_iter()
            .find(|r| r.command == "settings.previewOverrides")
            .unwrap();
        let d = &sent.payload["draft"];
        assert_eq!(d["options"]["network"]["routes"], "10.0.0.0/8");
        assert_eq!(d["options"]["dns"]["fakeIpFilter"], "*.example.test");
        assert_eq!(d["options"]["dns"]["mode"], "fake-ip");
        assert_eq!(d["options"]["mesh"][0]["name"], "Lab");
        assert_eq!(d["options"]["mesh"][0]["inbound"], true);
        assert_eq!(d["options"]["mesh"][0]["cidrs"][0], "10.42.0.0/24");
        assert_eq!(d["options"]["scripts"][0]["enabled"], false);
        assert_eq!(d["options"]["scripts"][1]["enabled"], true);
        assert!(
            d["options"]["scripts"][1]["source"]
                .as_str()
                .unwrap()
                .contains("检查编辑")
        );
        assert_eq!(
            d["rules"],
            "DOMAIN,local.test,DIRECT\nDOMAIN,example.org,DIRECT"
        );
        app.on_dialog(|_| DialogAnswer::Press("取消".to_owned()));
        app.press("id:override-apply").unwrap();
        app.wait(Duration::from_millis(40)).unwrap();
        assert!(
            !host
                .commands()
                .iter()
                .any(|r| r.command == "settings.applyOverrides")
        );
        app.on_dialog(|_| DialogAnswer::Press("应用".to_owned()));
        app.press("id:override-apply").unwrap();
        app.wait_for("id:override-network").unwrap();
        let saved = host
            .commands()
            .into_iter()
            .find(|r| r.command == "settings.applyOverrides")
            .unwrap();
        assert_eq!(saved.payload, sent.payload);
        app.press("id:nav-back").unwrap();
    }
}

#[test]
fn overrides_keep_the_draft_on_preview_failure_and_guard_dismissal() {
    let host = MockHost::with_language("en");
    let mut app = start_phone(&host, "en-US");
    app.wait_for("id:nav-tools").unwrap();
    app.press("id:nav-tools").unwrap();
    app.press("id:tool-overrides").unwrap();
    app.wait_for("id:override-tab-scripts").unwrap();
    app.press("id:override-tab-scripts").unwrap();
    app.press("id:override-script-add").unwrap();
    app.press("id:override-script-enabled").unwrap();
    host.set_failing_command("settings.previewOverrides", Some("Invalid script"));
    app.press("id:override-preview").unwrap();
    app.wait_for("id:override-error").unwrap();
    assert!(app.screen().matches("id:override-script-code").unwrap());
    app.on_dialog(|_| DialogAnswer::Press("Keep editing".into()));
    app.press("id:nav-back").unwrap();
    app.wait_for("id:override-error").unwrap();
    app.on_dialog(|_| DialogAnswer::Press("Discard changes".into()));
    app.press("id:nav-back").unwrap();
    app.wait_for("id:settings-hub").unwrap();
    assert!(
        !host
            .commands()
            .iter()
            .any(|c| c.command == "settings.applyOverrides")
    );
}

#[test]
fn override_editor_waits_for_updated_config_and_keeps_edits_during_refresh() {
    let host = MockHost::new();
    let mut app = start_desktop(&host, "zh-CN");
    app.wait_for("id:desktop-nav-settings").unwrap();
    app.press("id:desktop-nav-settings").unwrap();
    app.wait_for("id:network-overrides").unwrap();
    host.set_failing_query("config", true);
    host.push_domain_changed("config");
    app.wait(Duration::from_millis(100)).unwrap();
    app.press("id:network-overrides").unwrap();
    app.wait_for("id:override-retry-config").unwrap();
    assert!(
        !host
            .commands()
            .iter()
            .any(|c| c.command == "settings.overrides")
    );
    host.set_failing_query("config", false);
    app.press("id:override-retry-config").unwrap();
    app.wait_for("id:override-network").unwrap();
    app.press("id:override-tab-scripts").unwrap();
    app.press("id:override-script-add").unwrap();
    app.wait_for("id:override-script-code").unwrap();
    host.push_domain_changed("config");
    app.wait(Duration::from_millis(100)).unwrap();
    assert!(app.screen().matches("id:override-script-code").unwrap());
    assert_eq!(
        host.commands()
            .iter()
            .filter(|c| c.command == "settings.overrides")
            .count(),
        1
    );
}

#[test]
fn standalone_mesh_keeps_access_restricted_until_the_user_opts_in() {
    for device in ["phone", "pad", "desktop"] {
        let host = MockHost::new();
        let mut app = match device {
            "phone" => start_phone(&host, "zh-CN"),
            "pad" => start_tablet(&host, "zh-CN"),
            _ => start_desktop(&host, "zh-CN"),
        };
        let (settings, mesh) = if device == "phone" {
            ("id:nav-tools", "id:tool-mesh")
        } else {
            ("id:desktop-nav-settings", "id:network-mesh")
        };
        app.wait_for(settings).unwrap();
        app.press(settings).unwrap();
        app.wait_for(mesh).unwrap();
        app.press(mesh).unwrap();
        app.wait_for("id:mesh-add-0").unwrap();
        app.on_dialog(|_| DialogAnswer::Press("忘记".to_owned()));
        app.press("id:mesh-forget-1").unwrap();
        app.wait(Duration::from_millis(60)).unwrap();
        let forget = host
            .commands()
            .into_iter()
            .find(|r| r.command == "settings.forgetMeshNetwork")
            .unwrap();
        assert_eq!(forget.payload["networkId"], "b".repeat(32));
        app.press("id:mesh-add-0").unwrap();
        app.wait_for("id:mesh-enabled").unwrap();
        app.press("id:mesh-refresh").unwrap();
        app.wait_for("id:mesh-inbound").unwrap();
        app.press("id:override-preview").unwrap();
        app.wait_for("id:override-preview-result").unwrap();
        let commands = host.commands();
        let preview = commands
            .iter()
            .find(|r| r.command == "settings.previewOverrides")
            .unwrap();
        let networks = preview.payload["draft"]["options"]["mesh"]
            .as_array()
            .unwrap();
        assert_eq!(networks.len(), 1);
        assert_eq!(networks[0]["inbound"], false);
        assert_eq!(networks[0]["broadcast"], false);
        assert_eq!(networks[0]["exitRoutes"], "");
        assert!(
            !commands
                .iter()
                .any(|r| r.command == "settings.applyOverrides")
        );
    }
}

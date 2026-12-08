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

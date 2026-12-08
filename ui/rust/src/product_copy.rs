/// Product copy aligned with the NSH Design Guides lexicon across all platforms.
pub fn copy_pair(key: &str) -> Option<(&'static str, &'static str)> {
    Some(match key {
        "nav-dashboard" => ("概览", "Overview"),
        "nav-proxies" => ("节点", "Proxies"),
        "nav-profiles" => ("订阅", "Subscriptions"),
        "nav-requests" => ("请求", "Requests"),
        "nav-connections" => ("连接", "Connections"),
        "nav-traffic" => ("流量", "Traffic"),
        "nav-resources" => ("规则", "Rules"),
        "nav-logs" => ("日志", "Logs"),
        "nav-tools" => ("设置", "Settings"),
        "nav-settings" => ("网络", "Network"),
        "nav-about" => ("关于", "About"),
        "page-tr-001" => ("外观", "Appearance"),
        "page-tr-002" => ("订阅转换", "Converter"),
        "page-tr-003" => ("隐私与出口 IP", "Privacy and exit IP"),
        "page-tr-022" => ("外观", "Appearance"),
        "page-tr-023" => ("语言、浅色与深色主题", "Language, light and dark themes"),
        "page-tr-024" => ("网络", "Network"),
        "page-tr-025" => ("VPN、DNS 与网络栈", "VPN, DNS and network stack"),
        "page-tr-026" => ("诊断与管理", "Diagnostics & management"),
        "page-tr-027" => (
            "检查最近的请求与规则命中",
            "Inspect recent requests and rule matches",
        ),
        "page-tr-028" => ("查看或断开活动连接", "Inspect or close active connections"),
        "page-tr-029" => ("规则、Provider 与 GeoData", "Rules, providers and GeoData"),
        "page-tr-030" => ("查看 meow-rs 运行日志", "Inspect meow-rs runtime logs"),
        "page-tr-031" => ("关于", "About"),
        "page-tr-032" => (
            "开源信息、组件版本与隐私说明",
            "Open source, component versions and privacy",
        ),
        "page-tr-272" => ("工具", "Tools"),
        "hard-zh-023" => (
            "在订阅链接、客户端格式与远程规则之间转换",
            "Convert between subscription links, client formats, and remote rules",
        ),
        "diagnostics-title" => ("诊断", "Diagnostics"),
        "diagnostics-subtitle" => (
            "连接状态、HTTPS 探测与自动恢复",
            "Connection checks, HTTPS probes, and automatic recovery",
        ),
        "diagnostics-advanced-title" => ("高级诊断", "Advanced diagnostics"),
        "diagnostics-advanced-subtitle" => (
            "域名 DoH 策略与脱敏报告",
            "Domain DoH policies and redacted reports",
        ),
        "backup-title" => ("备份", "Backups"),
        "backup-subtitle" => (
            "本地配置备份与 WebDAV 同步",
            "Local configuration backups and WebDAV sync",
        ),
        _ => return None,
    })
}

pub fn product_copy(key: &str, is_zh: bool) -> &'static str {
    let (zh, en) = copy_pair(key).unwrap_or(("", ""));
    if is_zh { zh } else { en }
}

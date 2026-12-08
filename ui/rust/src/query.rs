use crate::locale::includes;
use crate::model::{Connection, GeodataFile, LogEntry, Profile, Provider, Rule};

fn is_alias(value: &str, aliases: &[&str]) -> bool {
    aliases.contains(&value)
}

pub fn matches_profile(profile: &Profile, query: &str) -> bool {
    let q = query.trim().to_lowercase();
    let sub_title = profile
        .subscription_metadata
        .as_ref()
        .and_then(|m| m.title.as_deref());
    let sub_web = profile
        .subscription_metadata
        .as_ref()
        .and_then(|m| m.web_page_url.as_deref());
    let sub_support = profile
        .subscription_metadata
        .as_ref()
        .and_then(|m| m.support_url.as_deref());
    includes(
        &q,
        &[
            Some(&profile.name),
            Some(&profile.source),
            profile.raw_yaml_path.as_deref(),
            profile.runtime_yaml_path.as_deref(),
            profile.subscription_url.as_deref(),
            profile.updated_at.as_deref(),
            profile.last_refresh_at.as_deref(),
            profile.last_refresh_error.as_deref(),
            sub_title,
            sub_web,
            sub_support,
        ],
    ) || (profile.active && is_alias(&q, &["active", "使用中", "当前"]))
        || (profile
            .subscription_url
            .as_deref()
            .is_some_and(|s| !s.is_empty())
            && is_alias(&q, &["remote", "subscription", "订阅", "网络"]))
        || (profile
            .subscription_url
            .as_deref()
            .is_none_or(str::is_empty)
            && is_alias(&q, &["local", "本地", "yaml"]))
        || (profile.refresh_due && is_alias(&q, &["due", "待刷新", "可刷新"]))
        || (profile
            .last_refresh_error
            .as_deref()
            .is_some_and(|s| !s.is_empty())
            && is_alias(&q, &["failed", "失败", "错误"]))
        || (profile.has_backup && is_alias(&q, &["backup", "备份", "可回滚"]))
}

pub fn matches_connection(connection: &Connection, query: &str) -> bool {
    if includes(
        query,
        &[
            Some(&connection.host),
            Some(&connection.domain),
            Some(&connection.destination_ip),
            Some(&connection.network),
            Some(&connection.rule),
            connection.rule_payload.as_deref(),
            Some(&connection.proxy),
            connection.started_at.as_deref(),
            connection.updated_at.as_deref(),
        ],
    ) {
        return true;
    }
    let needle = query.trim().to_lowercase();
    !needle.is_empty()
        && connection
            .chains
            .as_deref()
            .unwrap_or_default()
            .iter()
            .any(|c| c.to_lowercase().contains(&needle))
}

pub fn matches_rule(rule: &Rule, query: &str) -> bool {
    let q = query.trim().to_lowercase();
    let order_str = rule.order.to_string();
    includes(
        &q,
        &[Some(&rule.line), Some(&rule.source), Some(&order_str)],
    ) || if rule.enabled {
        is_alias(&q, &["enabled", "启用", "on"])
    } else {
        is_alias(&q, &["disabled", "停用", "关闭", "off"])
    }
}

pub fn matches_provider(provider: &Provider, query: &str) -> bool {
    let q = query.trim().to_lowercase();
    let interval_str = provider.interval_seconds.map(|n| n.to_string());
    includes(
        &q,
        &[
            Some(&provider.name),
            Some(&provider.provider_type),
            provider.url.as_deref(),
            provider.path.as_deref(),
            provider.vehicle_type.as_deref(),
            interval_str.as_deref(),
            provider.filter.as_deref(),
            provider.exclude_filter.as_deref(),
            provider.behavior.as_deref(),
            provider.format.as_deref(),
            provider.health_check_url.as_deref(),
            provider.last_refresh_error.as_deref(),
        ],
    ) || (provider.cache_exists && is_alias(&q, &["cached", "已缓存", "缓存"]))
        || (provider.stale_cache_available.unwrap_or(false)
            && is_alias(&q, &["stale", "旧缓存", "失败缓存"]))
        || (provider.health_check_enabled.unwrap_or(false)
            && is_alias(&q, &["health", "health-check", "健康检查"]))
}

pub fn matches_geodata(file: &GeodataFile, query: &str) -> bool {
    let q = query.trim().to_lowercase();
    includes(&q, &[Some(&file.name), Some(&file.path)])
        || if file.exists {
            is_alias(&q, &["available", "可用", "exists"])
        } else {
            is_alias(&q, &["missing", "缺失"])
        }
}

pub fn matches_log(log: &LogEntry, query: &str, level: &str) -> bool {
    let lower = log.level.to_ascii_lowercase();
    let normalized_level = if lower == "warning" {
        "warn"
    } else {
        lower.as_str()
    };
    (level == "all" || normalized_level == level)
        && includes(
            query,
            &[Some(&log.level), Some(&log.message), Some(&log.timestamp)],
        )
}

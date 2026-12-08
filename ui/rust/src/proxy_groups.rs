use std::collections::BTreeSet;

use crate::model::{Proxy, ProxyGroup};

pub fn selected_member(group: &ProxyGroup) -> Option<&str> {
    if let Some(ref sel) = group.selected
        && !sel.is_empty()
    {
        return Some(sel.as_str());
    }
    group
        .proxies
        .iter()
        .find(|p| p.selected)
        .map(|p| p.name.as_str())
}

pub fn effective_group_leaf<'a>(groups: &'a [ProxyGroup], root: &str) -> Option<&'a str> {
    let mut group = groups.iter().find(|g| g.name == root);
    let mut visited = BTreeSet::new();
    while let Some(g) = group {
        if !visited.insert(g.name.as_str()) {
            return None;
        }
        let selected = selected_member(g)?;
        match groups.iter().find(|next| next.name == selected) {
            Some(next) => group = Some(next),
            None => return Some(selected),
        }
    }
    None
}

fn is_adblock_group_name(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    lower.contains("adblock")
        || lower.contains("reject")
        || lower.contains("hijack")
        || name.contains("广告")
        || name.contains("拦截")
}

fn normalize_group_type(group_type: &str) -> String {
    group_type
        .bytes()
        .filter(|b| b.is_ascii_alphanumeric())
        .map(|b| (b as char).to_ascii_lowercase())
        .collect()
}

pub fn is_manual_selector(group: &ProxyGroup) -> bool {
    matches!(
        normalize_group_type(&group.group_type).as_str(),
        "selector" | "select"
    )
}

pub fn selectable_group(group: &ProxyGroup) -> bool {
    matches!(
        normalize_group_type(&group.group_type).as_str(),
        "select" | "selector" | "urltest" | "fallback"
    )
}

pub fn primary_selected_group(groups: &[ProxyGroup]) -> Option<&ProxyGroup> {
    let has_selection = |group: &ProxyGroup| -> bool {
        group
            .effective_selected_node
            .as_deref()
            .is_some_and(|s| !s.is_empty())
            || selected_member(group).is_some()
    };
    let visible: Vec<&ProxyGroup> = groups
        .iter()
        .filter(|g| g.name.to_ascii_uppercase() != "GLOBAL")
        .collect();
    visible
        .iter()
        .copied()
        .find(|g| g.name.eq_ignore_ascii_case("proxy") && has_selection(g))
        .or_else(|| {
            visible.iter().copied().find(|g| {
                is_manual_selector(g) && !is_adblock_group_name(&g.name) && has_selection(g)
            })
        })
        .or_else(|| {
            visible
                .iter()
                .copied()
                .find(|g| is_manual_selector(g) && has_selection(g))
        })
        .or_else(|| visible.into_iter().find(|g| has_selection(g)))
}

pub fn primary_selected_group_leaf(groups: &[ProxyGroup]) -> Option<&str> {
    let primary = primary_selected_group(groups)?;
    effective_group_leaf(groups, &primary.name)
}

pub fn group_members<'a>(groups: &[ProxyGroup], group: &'a ProxyGroup) -> Vec<&'a Proxy> {
    if group.name.to_ascii_uppercase() != "GLOBAL" {
        return group.proxies.iter().collect();
    }
    let group_names: BTreeSet<&str> = groups.iter().map(|g| g.name.as_str()).collect();
    let nodes: Vec<&Proxy> = group
        .proxies
        .iter()
        .filter(|proxy| {
            if group_names.contains(proxy.name.as_str()) {
                return false;
            }
            let kind = proxy.proxy_type.to_ascii_lowercase();
            !matches!(
                kind.as_str(),
                "direct" | "reject" | "rejectdrop" | "reject-drop"
            )
        })
        .collect();
    if !nodes.is_empty() {
        return nodes;
    }
    group
        .proxies
        .iter()
        .filter(|proxy| proxy.name.eq_ignore_ascii_case("DIRECT"))
        .collect()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ProxyGroupSummary {
    pub global: usize,
    pub groups: usize,
    pub members: usize,
}

pub fn proxy_group_summary(groups: &[ProxyGroup]) -> ProxyGroupSummary {
    let global = groups
        .iter()
        .find(|g| g.name.eq_ignore_ascii_case("GLOBAL"));
    let policies: Vec<&ProxyGroup> = groups
        .iter()
        .filter(|g| !g.name.eq_ignore_ascii_case("GLOBAL"))
        .collect();
    ProxyGroupSummary {
        global: global.map_or(0, |g| group_members(groups, g).len()),
        groups: policies.len(),
        members: policies.iter().map(|g| g.proxies.len()).sum(),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GroupSelectionMode {
    Automatic,
    Pinned,
    Manual,
    Policy,
}

pub fn group_selection_mode(group: &ProxyGroup) -> GroupSelectionMode {
    if is_manual_selector(group) {
        return GroupSelectionMode::Manual;
    }
    match group.fixed.as_deref() {
        Some("") => GroupSelectionMode::Automatic,
        Some(_) => GroupSelectionMode::Pinned,
        None => {
            if selectable_group(group) {
                GroupSelectionMode::Automatic
            } else {
                GroupSelectionMode::Policy
            }
        }
    }
}

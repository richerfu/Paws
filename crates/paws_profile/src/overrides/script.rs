//! A new JS realm per step. No module loader, filesystem, native callbacks,
//! timers or pending jobs. Never pass the full profile (including secrets).
use super::*;
use rquickjs::{Context, Function, Runtime};
use std::time::{Duration, Instant};

const FIELDS: &[&str] = &["tcp-concurrent", "unified-delay", "hosts", "dns", "rules"];
const DNS_FIELDS: &[&str] = &[
    "ipv6",
    "prefer-h3",
    "respect-rules",
    "enhanced-mode",
    "fake-ip-range",
    "fake-ip-filter",
    "nameserver",
    "fallback",
    "nameserver-policy",
    "proxy-server-nameserver",
    "direct-nameserver",
];
const LIMIT: usize = 2 * 1024 * 1024;

fn run(source: &str, name: &str, input: &str) -> Result<String, &'static str> {
    if input.len() > LIMIT {
        return Err("script input exceeds 2 MiB");
    }
    let runtime = Runtime::new().map_err(|_| "could not create JavaScript runtime")?;
    runtime.set_memory_limit(24 * 1024 * 1024);
    runtime.set_max_stack_size(256 * 1024);
    let deadline = Instant::now() + Duration::from_millis(150);
    runtime.set_interrupt_handler(Some(Box::new(move || Instant::now() >= deadline)));
    let context = Context::full(&runtime).map_err(|_| "could not create JavaScript context")?;
    let result = context.with(|ctx| {
        let config = ctx.json_parse(input).map_err(|_| "invalid input")?;
        let text = format!("(function(){{'use strict';\n{source}\n;return main;}})()");
        let main: Function = ctx
            .eval(text)
            .map_err(|_| "expected valid JavaScript defining main(config, profileName)")?;
        let result: rquickjs::Value = main
            .call((config, name))
            .map_err(|_| "main() threw an error or exceeded the memory limit")?;
        let output = ctx
            .json_stringify(result)
            .map_err(|_| "result must be JSON")?
            .ok_or("main() must return config")?
            .to_string()
            .map_err(|_| "invalid string result")?;
        if output.len() > LIMIT {
            return Err("script result exceeds 2 MiB");
        }
        Ok(output)
    });
    if Instant::now() >= deadline {
        return Err("script timed out");
    }
    result
}

fn project(root: &Mapping) -> Mapping {
    let mut config = Mapping::new();
    for &key in FIELDS {
        if let Some(value) = root.get(key) {
            if key == "dns" {
                let mut dns = Mapping::new();
                for &field in DNS_FIELDS {
                    if let Some(v) = value.get(field) {
                        dns.insert(value_key(field), v.clone());
                    }
                }
                config.insert(value_key(key), Value::Mapping(dns));
            } else {
                config.insert(value_key(key), value.clone());
            }
        }
    }
    config
        .entry(value_key("rules"))
        .or_insert(Value::Sequence(vec![]));
    config
        .entry(value_key("hosts"))
        .or_insert(Value::Mapping(Mapping::new()));
    config
}

fn validate(output: &Mapping, previous: &Mapping) -> Result<(), PawsError> {
    if output
        .keys()
        .any(|k| !FIELDS.contains(&k.as_str().unwrap_or_default()))
        || previous.keys().any(|k| !output.contains_key(k))
    {
        return Err(error("Scripts must return config without adding or removing top-level fields other than supported network settings"));
    }
    for key in ["tcp-concurrent", "unified-delay"] {
        if output.get(key).is_some_and(|v| v.as_bool().is_none()) {
            return Err(error(format!("{key} must be boolean")));
        }
    }
    let dns = output
        .get("dns")
        .and_then(Value::as_mapping)
        .ok_or_else(|| error("Missing script DNS settings"))?;
    for (k, v) in dns {
        let key = k.as_str().unwrap_or_default();
        if !DNS_FIELDS.contains(&key) {
            return Err(error("Unsupported script DNS field"));
        }
        if previous.get("dns").and_then(|d| d.get(k)) == Some(v) {
            continue;
        }
        let valid = match key {
            "ipv6" | "prefer-h3" | "respect-rules" => v.as_bool().is_some(),
            "enhanced-mode" => matches!(v.as_str(), Some("fake-ip" | "redir-host")),
            "fake-ip-range" => v
                .as_str()
                .is_some_and(|s| s.parse::<ipnet::Ipv4Net>().is_ok()),
            "nameserver-policy" => v.as_mapping().is_some_and(|map| {
                map.iter().all(|(key, v)| {
                    key.as_str().is_some_and(|k| !k.trim().is_empty())
                        && (v.as_str().is_some_and(valid_server)
                            || v.as_sequence().is_some_and(|seq| {
                                !seq.is_empty()
                                    && seq.iter().all(|v| v.as_str().is_some_and(valid_server))
                            }))
                })
            }),
            _ => v.as_sequence().is_some_and(|seq| {
                seq.iter().all(|v| {
                    v.as_str().is_some_and(|s| {
                        if key == "fake-ip-filter" {
                            !s.trim().is_empty()
                        } else {
                            valid_server(s)
                        }
                    })
                })
            }),
        };
        if !valid {
            return Err(error(format!("Invalid script DNS field {key}")));
        }
    }
    if dns
        .get("nameserver")
        .and_then(Value::as_sequence)
        .is_none_or(Vec::is_empty)
    {
        return Err(error("Scripts must keep at least one DNS server"));
    }
    let hosts = output
        .get("hosts")
        .and_then(Value::as_mapping)
        .ok_or_else(|| error("hosts must be a map"))?;
    for (k, v) in hosts {
        if previous.get("hosts").and_then(|h| h.get(k)) == Some(v) {
            continue;
        }
        if k.as_str().is_none_or(|s| s.trim().is_empty())
            || v.as_str().is_none_or(|s| s.parse::<IpAddr>().is_err())
        {
            return Err(error("Script hosts require domain to IP mappings"));
        }
    }
    let rules = output
        .get("rules")
        .and_then(Value::as_sequence)
        .ok_or_else(|| error("rules must be a list"))?;
    let existing: HashSet<_> = previous
        .get("rules")
        .and_then(Value::as_sequence)
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .collect();
    for (i, line) in rules.iter().enumerate() {
        let rule = line
            .as_str()
            .ok_or_else(|| error("Rules must be strings"))?;
        if !existing.contains(rule) {
            validate_rule(rule, i)?;
        }
    }
    Ok(())
}

fn valid_server(s: &str) -> bool {
    !s.is_empty() && !s.contains(['\n', ',']) && servers(s, false).is_ok_and(|v| v.len() == 1)
}

pub(super) fn apply(
    scripts: &[ConfigScript],
    root: &mut Mapping,
    name: &str,
) -> Result<(), PawsError> {
    let mut projection = project(root);
    for (index, script) in scripts.iter().enumerate().filter(|(_, s)| s.enabled) {
        let input = serde_json::to_string(&projection)
            .map_err(|_| error("Script input must be JSON compatible"))?;
        let reported = |reason: &str| error(format!("Script {}: {reason}", index + 1));
        let output = run(&script.source, name, &input).map_err(reported)?;
        let next: Mapping = serde_json::from_str(&output)
            .map_err(|_| reported("main() must return a configuration object"))?;
        validate(&next, &projection).map_err(|e| reported(&e.to_string()))?;
        projection = next;
    }
    for (key, value) in projection {
        if key.as_str() == Some("dns") {
            let dns = root
                .get_mut("dns")
                .and_then(Value::as_mapping_mut)
                .ok_or_else(|| error("Missing DNS settings"))?;
            for &field in DNS_FIELDS {
                dns.remove(field);
            }
            if let Value::Mapping(patch) = value {
                for (k, v) in patch {
                    dns.insert(k, v);
                }
            }
        } else {
            root.insert(key, value);
        }
    }
    Ok(())
}

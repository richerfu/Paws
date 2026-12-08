use crate::model::DomainName;

/// Writes require the data their controls were based on. Stop, recovery,
/// cancellation and independent read/platform operations remain available.
pub fn command_domains(command: &str) -> &'static [DomainName] {
    if matches!(command, "vpn.start" | "vpn.restart" | "mode.set") {
        return &[DomainName::Config, DomainName::Status];
    }
    if matches!(
        command,
        "profiles.activate"
            | "profiles.delete"
            | "profiles.refresh"
            | "profiles.refreshAll"
            | "profiles.restore"
            | "profiles.subscription"
            | "profiles.save"
    ) {
        return &[DomainName::Config, DomainName::Profiles];
    }
    if command == "profiles.importUrl"
        || command == "profiles.importContent"
        || command.starts_with("settings.")
    {
        return &[DomainName::Config];
    }
    if command.starts_with("rules.") && command != "rules.lookup" {
        return &[DomainName::Config, DomainName::Rules];
    }
    if matches!(
        command,
        "providers.refresh" | "providers.healthcheck" | "providers.testProxy"
    ) {
        return &[DomainName::Config, DomainName::Providers];
    }
    if command == "diagnostics.serviceDns" {
        return &[DomainName::Config, DomainName::Summary];
    }
    if command == "requests.clear" {
        return &[DomainName::Requests];
    }
    if matches!(command, "dns.flush" | "dns.fakeIpFlush") {
        return &[DomainName::Status, DomainName::Dns];
    }
    &[]
}

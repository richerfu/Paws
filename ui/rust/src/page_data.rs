use crate::model::DomainName;
use crate::ui::context::Page;

/// Only the foreground route owns these detail subscriptions. Stack's retained
/// pages keep their drafts but cannot keep background query streams alive.
pub fn page_domains(page: Page) -> &'static [DomainName] {
    match page {
        Page::Dashboard => &[DomainName::Summary],
        Page::Profiles | Page::ProfileDetail | Page::Editor => &[DomainName::Profiles],
        Page::Proxies | Page::ProxyGroup => &[DomainName::Proxies],
        Page::Traffic | Page::DnsDiagnostics => &[DomainName::Traffic, DomainName::Dns],
        Page::Resources => &[
            DomainName::Rules,
            DomainName::Providers,
            DomainName::Geodata,
            DomainName::Summary,
        ],
        Page::Connections => &[DomainName::Connections],
        Page::Requests => &[DomainName::Requests],
        Page::ActivityDetail => &[DomainName::Connections, DomainName::Requests],
        Page::Logs => &[DomainName::Logs],
        Page::Diagnostics => &[DomainName::Summary, DomainName::Dns],
        Page::AdvancedDiagnostics | Page::Settings => &[DomainName::Summary],
        Page::About | Page::Privacy => &[DomainName::About],
        Page::Tools | Page::Mesh | Page::Overrides => &[DomainName::Config],
        Page::Appearance | Page::Backups | Page::Converter => &[],
    }
}

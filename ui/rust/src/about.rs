/// Source and license destinations belong to the shipped UI and are testable data.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AboutLink {
    pub name: &'static str,
    pub url: &'static str,
}

pub const ABOUT_LINKS: &[AboutLink] = &[
    AboutLink {
        name: "mihomo · Source",
        url: "https://github.com/chen08209/Clash.Meta/tree/8597778c7df410ebe88c57e59eaab32d203156df",
    },
    AboutLink {
        name: "mihomo · GPL-3.0",
        url: "https://github.com/chen08209/Clash.Meta/blob/8597778c7df410ebe88c57e59eaab32d203156df/LICENSE",
    },
    AboutLink {
        name: "sing-box · Source",
        url: "https://github.com/SagerNet/sing-box/tree/628cb31ffa79cffffd34c2f9cde6cae044e4fc12",
    },
    AboutLink {
        name: "sing-box · GPL-3.0-or-later",
        url: "https://github.com/SagerNet/sing-box/blob/628cb31ffa79cffffd34c2f9cde6cae044e4fc12/LICENSE",
    },
    AboutLink {
        name: "meow-rs · Source",
        url: "https://github.com/meow-rs/meow-rs",
    },
    AboutLink {
        name: "meow-rs · MIT",
        url: "https://github.com/meow-rs/meow-rs/blob/main/LICENSE",
    },
    AboutLink {
        name: "Native Shell · Source",
        url: "https://github.com/richerfu/nsh",
    },
    AboutLink {
        name: "Native Shell · License",
        url: "https://github.com/richerfu/nsh#license",
    },
    AboutLink {
        name: "FlClash",
        url: "https://github.com/chen08209/FlClash",
    },
    AboutLink {
        name: "Paws · Third-party notices",
        url: "https://github.com/richerfu/Paws/blob/main/THIRD_PARTY_NOTICES.md",
    },
];

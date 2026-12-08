#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ClientTypeOption {
    pub label: &'static str,
    pub value: &'static str,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RemoteConfigOption {
    pub label: &'static str,
    pub value: &'static str,
}

// Original sub-web presets from the Paws product baseline.
pub const CLIENT_TYPES: &[ClientTypeOption] = &[
    ClientTypeOption {
        label: "Clash",
        value: "clash",
    },
    ClientTypeOption {
        label: "Surge",
        value: "surge&ver=4",
    },
    ClientTypeOption {
        label: "Quantumult",
        value: "quan",
    },
    ClientTypeOption {
        label: "QuantumultX",
        value: "quanx",
    },
    ClientTypeOption {
        label: "Mellow",
        value: "mellow",
    },
    ClientTypeOption {
        label: "Surfboard",
        value: "surfboard",
    },
    ClientTypeOption {
        label: "Loon",
        value: "loon",
    },
    ClientTypeOption {
        label: "sing-box",
        value: "singbox",
    },
    ClientTypeOption {
        label: "SS",
        value: "ss",
    },
    ClientTypeOption {
        label: "SSD",
        value: "ssd",
    },
    ClientTypeOption {
        label: "SSSub",
        value: "sssub",
    },
    ClientTypeOption {
        label: "SSR",
        value: "ssr",
    },
    ClientTypeOption {
        label: "ClashR",
        value: "clashr",
    },
    ClientTypeOption {
        label: "V2Ray",
        value: "v2ray",
    },
    ClientTypeOption {
        label: "Trojan",
        value: "trojan",
    },
    ClientTypeOption {
        label: "Surge 3",
        value: "surge&ver=3",
    },
];

pub const REMOTE_CONFIGS: &[RemoteConfigOption] = &[
    RemoteConfigOption {
        label: "",
        value: "",
    },
    RemoteConfigOption {
        label: "Universal · No-Urltest",
        value: "https://cdn.jsdelivr.net/gh/SleepyHeeead/subconverter-config@master/remote-config/universal/no-urltest.ini",
    },
    RemoteConfigOption {
        label: "Universal · Urltest",
        value: "https://cdn.jsdelivr.net/gh/SleepyHeeead/subconverter-config@master/remote-config/universal/urltest.ini",
    },
    RemoteConfigOption {
        label: "Customized · Maying",
        value: "https://cdn.jsdelivr.net/gh/SleepyHeeead/subconverter-config@master/remote-config/customized/maying.ini",
    },
    RemoteConfigOption {
        label: "Customized · Ytoo",
        value: "https://cdn.jsdelivr.net/gh/SleepyHeeead/subconverter-config@master/remote-config/customized/ytoo.ini",
    },
    RemoteConfigOption {
        label: "Customized · FlowerCloud",
        value: "https://cdn.jsdelivr.net/gh/SleepyHeeead/subconverter-config@master/remote-config/customized/flowercloud.ini",
    },
    RemoteConfigOption {
        label: "Customized · Nexitally",
        value: "https://cdn.jsdelivr.net/gh/SleepyHeeead/subconverter-config@master/remote-config/customized/nexitally.ini",
    },
    RemoteConfigOption {
        label: "Customized · SoCloud",
        value: "https://cdn.jsdelivr.net/gh/SleepyHeeead/subconverter-config@master/remote-config/customized/socloud.ini",
    },
    RemoteConfigOption {
        label: "Customized · ARK",
        value: "https://cdn.jsdelivr.net/gh/SleepyHeeead/subconverter-config@master/remote-config/customized/ark.ini",
    },
    RemoteConfigOption {
        label: "Customized · ssrCloud",
        value: "https://cdn.jsdelivr.net/gh/SleepyHeeead/subconverter-config@master/remote-config/customized/ssrcloud.ini",
    },
    RemoteConfigOption {
        label: "Special · NeteaseUnblock",
        value: "https://cdn.jsdelivr.net/gh/SleepyHeeead/subconverter-config@master/remote-config/special/netease.ini",
    },
    RemoteConfigOption {
        label: "Special · Basic",
        value: "https://cdn.jsdelivr.net/gh/SleepyHeeead/subconverter-config@master/remote-config/special/basic.ini",
    },
];

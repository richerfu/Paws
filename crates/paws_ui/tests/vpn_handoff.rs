// The N-API cdylib has no host test harness. Exercise the actual Unix socket
// frame implementation independently of the HarmonyOS runtime.
#[allow(dead_code)]
#[path = "../src/vpn_handoff.rs"]
mod vpn_handoff;

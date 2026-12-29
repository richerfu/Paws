use std::path::Path;

/// Seed the same databases as the app so tests never wait for a GeoData download.
pub fn install_bundled_test_geodata(root: &Path) {
    let source = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../entry/src/main/resources/rawfile/geodata");
    let geodata_dir = paws_core::prepare_geodata_dir(root).unwrap();
    for name in ["Country.mmdb", "GeoLite2-ASN.mmdb", "geosite.dat"] {
        let destination = geodata_dir.join(name);
        if destination.exists() {
            continue;
        }
        if std::fs::hard_link(source.join(name), &destination).is_err() {
            std::fs::copy(source.join(name), &destination).unwrap();
        }
    }
}

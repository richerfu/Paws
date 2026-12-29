# GeoData Rawfiles

Paws seeds geodata from HarmonyOS rawfiles on app startup. The databases
live in `$PAWS_HOME/runtime/geodata` so that meow-rs can validate their
paths relative to the runtime YAML. On upgrade, Paws moves the existing
`$PAWS_HOME/geodata` directory into place if the destination is absent.
The UI and VPN process use the same files.

- `Country.mmdb`
- `GeoLite2-ASN.mmdb`
- `geosite.dat`

The rawfile directory is:

```sh
entry/src/main/resources/rawfile/geodata
```

Fetch or refresh the files with:

```sh
scripts/fetch-geodata.sh
```

The fetch script downloads all three files from MetaCubeX
`meta-rules-dat` releases.

The geodata binaries are ignored by git so routine source changes do not churn
large generated artifacts. CI and release runners should run the fetch script
or otherwise provision the three rawfiles before packaging release builds.

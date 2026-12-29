use paws_app::{AppRequest, Application};
use serde_json::json;
use std::fs;

#[tokio::test]
async fn forget_offline_pairing_through_application_dispatch() {
    // Isolate the process-wide core and the grants one level above PAWS_HOME.
    let sandbox = std::env::temp_dir().join(format!("paws-pair-{}", std::process::id()));
    fs::create_dir(&sandbox).unwrap();
    let home = sandbox.join("paws");
    fs::create_dir(&home).unwrap();
    paws_core::configure_app_home(&home).unwrap();
    let app = Application::shared();
    let id = "b".repeat(32);
    let file = sandbox.join(format!("paws-link-{id}"));
    fs::write(&file, "offline").unwrap();
    let list = || AppRequest {
        id: 1,
        command: "settings.meshNetworks".into(),
        payload: json!({}),
    };
    assert_eq!(
        app.dispatch(list()).await.data,
        Some(json!([{"id":id,"online":false}]))
    );
    let forget = |payload| AppRequest {
        id: 2,
        command: "settings.forgetMeshNetwork".into(),
        payload,
    };
    assert!(!app.dispatch(forget(json!(id))).await.ok);
    assert!(file.exists());
    let response = app.dispatch(forget(json!({"networkId":id}))).await;
    assert!(response.ok, "{:?}", response.error);
    assert!(!file.exists());
    assert_eq!(app.dispatch(list()).await.data, Some(json!([])));
    fs::remove_dir_all(sandbox).unwrap();
}

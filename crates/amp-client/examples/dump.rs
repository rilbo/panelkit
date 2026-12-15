//! Dumps raw JSON of a few read-only calls into a folder (for development).
use amp_client::{LoginOutcome, Panel};
use serde_json::json;
fn main() {
    let url = std::env::var("AMP_URL").unwrap();
    let pw = std::fs::read_to_string(std::env::var("AMP_PASSWORD_FILE").unwrap()).unwrap();
    let out = std::path::PathBuf::from(std::env::var("OUT").unwrap());
    let LoginOutcome::LoggedIn(panel) =
        Panel::login(&url, "admin", pw.trim_end_matches(['\n', '\r']), "", false).unwrap()
    else {
        panic!()
    };
    let save = |name: &str, v: serde_json::Value| {
        std::fs::write(out.join(name), serde_json::to_string_pretty(&v).unwrap()).unwrap()
    };
    save(
        "instances.json",
        panel.raw("ADSModule/GetInstances", json!({})).unwrap(),
    );
    save(
        "apps.json",
        panel
            .raw("ADSModule/GetSupportedApplications", json!({}))
            .unwrap(),
    );
    let inst = panel
        .instances()
        .unwrap()
        .into_iter()
        .find(|i| i.running)
        .unwrap();
    let api = panel.open_instance(&inst).unwrap();
    save(
        "settings.json",
        api.raw("Core/GetSettingsSpec", json!({})).unwrap(),
    );
    save(
        "updates.json",
        api.raw("Core/GetUpdates", json!({})).unwrap(),
    );
    std::thread::sleep(std::time::Duration::from_secs(2));
    save(
        "updates2.json",
        api.raw("Core/GetUpdates", json!({})).unwrap(),
    );
    save(
        "backups.json",
        api.raw("LocalFileBackupPlugin/GetBackups", json!({}))
            .unwrap(),
    );
    save(
        "listing.json",
        api.raw(
            "FileManagerPlugin/GetDirectoryListing",
            json!({"Dir": "config"}),
        )
        .unwrap(),
    );
}

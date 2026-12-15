//! Write test against a real panel, limited to throwaway data:
//! - files: a `panelkit-test/` folder in the first running instance (created, then trashed);
//! - instances: one "PanelKit-Test" instance created WITHOUT install or start, then deleted.
use amp_client::*;
use std::time::Duration;

fn main() {
    let url = std::env::var("AMP_URL").unwrap();
    let pw = std::fs::read_to_string(std::env::var("AMP_PASSWORD_FILE").unwrap()).unwrap();
    let LoginOutcome::LoggedIn(panel) =
        Panel::login(&url, "admin", pw.trim_end_matches(['\n', '\r']), "", false).unwrap()
    else {
        panic!("login")
    };
    let inst = panel
        .instances()
        .unwrap()
        .into_iter()
        .find(|i| i.running)
        .expect("running instance");
    let api = panel.open_instance(&inst).unwrap();

    // --- Files ---
    let dir = "panelkit-test";
    api.create_dir(dir).expect("create_dir");
    let tmp = std::env::temp_dir().join("panelkit-write-test");
    std::fs::create_dir_all(&tmp).unwrap();
    let local = tmp.join("blob.bin");
    let data: Vec<u8> = (0..1_300_000u32)
        .map(|i| (i.wrapping_mul(2654435761) >> 13) as u8)
        .collect();
    std::fs::write(&local, &data).unwrap();
    let t = Transfer::new();
    let started = std::time::Instant::now();
    api.upload(&local, &join_path(dir, "blob.bin"), &t)
        .expect("upload");
    println!(
        "upload ok: {} bytes in {:?} ({:.0}%)",
        t.done(),
        started.elapsed(),
        t.fraction() * 100.
    );
    let listing = api.list_dir(dir).unwrap();
    let remote = listing
        .iter()
        .find(|e| e.filename == "blob.bin")
        .expect("listed");
    assert_eq!(remote.size_bytes, data.len() as u64, "remote size");
    let back = tmp.join("back.bin");
    api.download(
        &join_path(dir, "blob.bin"),
        remote.size_bytes,
        &back,
        &Transfer::new(),
    )
    .expect("download");
    assert_eq!(std::fs::read(&back).unwrap(), data, "round trip");
    println!("download ok: identical");
    api.rename_file(&join_path(dir, "blob.bin"), "renamed.bin")
        .expect("rename");
    assert!(
        api.list_dir(dir)
            .unwrap()
            .iter()
            .any(|e| e.filename == "renamed.bin")
    );
    println!("rename ok");
    let lines = api.tail(&join_path(dir, "renamed.bin"), 100).unwrap();
    println!("tail ok ({} lines)", lines.len());
    api.trash_file(&join_path(dir, "renamed.bin"))
        .expect("trash file");
    api.trash_dir(dir).expect("trash dir");
    assert!(!api.list_dir("").unwrap().iter().any(|e| e.filename == dir));
    println!("trash ok");

    // --- Instance create / delete ---
    let apps = panel.supported_apps().unwrap();
    let app = apps
        .iter()
        .find(|a| a.label() == "Minecraft Java Edition")
        .expect("minecraft spec");
    let target = panel
        .targets()
        .unwrap()
        .into_iter()
        .find(|t| t.can_create)
        .expect("target");
    panel
        .create_instance(
            &app.id,
            &target.id,
            "PanelKit-Test",
            PostCreate::DoNothing,
            false,
        )
        .expect("create");
    let mut created = None;
    for _ in 0..30 {
        std::thread::sleep(Duration::from_secs(2));
        if let Some(i) = panel
            .instances()
            .unwrap()
            .into_iter()
            .find(|i| i.friendly_name == "PanelKit-Test")
        {
            created = Some(i);
            break;
        }
    }
    let created = created.expect("created instance listed");
    println!(
        "create ok: {} ({}) running={} state={:?}",
        created.label(),
        created.instance_name,
        created.running,
        created.app_state
    );
    panel
        .delete_instance(&created.instance_name)
        .expect("delete");
    for _ in 0..30 {
        std::thread::sleep(Duration::from_secs(2));
        if !panel
            .instances()
            .unwrap()
            .iter()
            .any(|i| i.friendly_name == "PanelKit-Test")
        {
            println!("delete ok");
            return;
        }
    }
    panic!("test instance still listed after delete");
}

//! Read-only check against a real panel:
//!   AMP_URL=srv….hstgr.cloud AMP_USER=admin AMP_PASSWORD_FILE=/path cargo run -p amp-client --example smoke
//! Lists instances, opens the first running one, prints its status, the root
//! folder, its backups and the number of settings. Changes nothing.
use amp_client::{LoginOutcome, Panel};

fn main() {
    let url = std::env::var("AMP_URL").expect("AMP_URL");
    let user = std::env::var("AMP_USER").unwrap_or_else(|_| "admin".into());
    let pw =
        std::fs::read_to_string(std::env::var("AMP_PASSWORD_FILE").expect("AMP_PASSWORD_FILE"))
            .expect("password file");
    let panel = match Panel::login(&url, &user, pw.trim_end_matches(['\n', '\r']), "", false)
        .expect("login")
    {
        LoginOutcome::LoggedIn(p) => p,
        other => panic!("login: {other:?}"),
    };
    println!("signed in to {}", panel.origin());
    let targets = panel.targets().expect("targets");
    for t in &targets {
        println!(
            "target {} ({}) can_create={}",
            t.friendly_name, t.id, t.can_create
        );
        for i in &t.available_instances {
            println!(
                "  - {} [{}] module={} running={} state={:?} addr={:?} metrics={:?}",
                i.label(),
                i.instance_name,
                i.module,
                i.running,
                i.app_state,
                i.game_address(),
                i.metrics.keys().collect::<Vec<_>>()
            );
        }
    }
    let apps = panel.supported_apps().expect("apps");
    println!(
        "{} supported apps, e.g. {:?}",
        apps.len(),
        apps.iter().take(5).map(|a| a.label()).collect::<Vec<_>>()
    );
    let Some(inst) = targets
        .iter()
        .flat_map(|t| &t.available_instances)
        .find(|i| i.running)
    else {
        println!("no running instance");
        return;
    };
    let api = panel.open_instance(inst).expect("open instance");
    let st = api.status().expect("status");
    println!(
        "status: {:?} uptime={} cpu={:?} mem={:?} players={:?}",
        st.state,
        st.uptime,
        st.cpu(),
        st.memory(),
        st.players()
    );
    let up = api.updates().expect("updates");
    println!(
        "{} console lines, last: {:?}",
        up.console_entries.len(),
        up.console_entries.last()
    );
    for e in api.list_dir("").expect("list").iter().take(10) {
        println!(
            "  {}{} {}B {:?}",
            e.filename,
            if e.is_directory { "/" } else { "" },
            e.size_bytes,
            e.modified
        );
    }
    println!("backups: {:?}", api.backups().map(|b| b.len()));
    let settings = api.settings().expect("settings");
    let mut sections: Vec<String> = settings.iter().map(|s| s.section()).collect();
    sections.dedup();
    println!("{} settings in {:?}", settings.len(), sections);
}

//! A small, blocking client for the CubeCoders AMP API, the engine behind the
//! Hostinger "VPS Game Panel".
//!
//! - [`Panel`]: the panel itself (ADS): sign-in, instance list, create, start,
//!   stop, delete.
//! - [`InstanceApi`]: one instance (one game server): console, files,
//!   settings, backups. Opened with [`Panel::open_instance`], which signs in
//!   to the instance with a one-time token, as the web panel does: the
//!   password is never sent again.
//!
//! Every call blocks: run them off the UI thread. Both types are cheap to
//! clone and `Send + Sync`.

mod error;
mod types;

pub use error::Error;
pub use types::*;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as B64;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

pub type Result<T> = std::result::Result<T, Error>;

/// Bytes sent per upload request (the web panel's size).
pub const UPLOAD_CHUNK: usize = 512 * 1024;
/// Bytes read per download request (the web panel's size).
pub const DOWNLOAD_CHUNK: u64 = 1024 * 1024;
/// Upload requests in flight at once (the web panel's value).
const UPLOAD_CONCURRENCY: usize = 4;
/// Retries of one chunk before the transfer fails.
const CHUNK_RETRIES: u32 = 5;

const USER_AGENT: &str = concat!("PanelKit/", env!("CARGO_PKG_VERSION"));

// --- Transport ----------------------------------------------------------------------------

#[derive(Clone)]
struct Transport {
    agent: ureq::Agent,
    /// `https://host` (no trailing slash).
    origin: String,
}

impl Transport {
    fn new(origin: String) -> Self {
        let agent = ureq::AgentBuilder::new()
            .timeout_connect(Duration::from_secs(10))
            .timeout_read(Duration::from_secs(90))
            .timeout_write(Duration::from_secs(90))
            .user_agent(USER_AGENT)
            .build();
        Transport { agent, origin }
    }

    /// POST `/API/{path}` with the session in the body and the header, as AMP's
    /// own web client does. Returns the JSON answer (`Null` for an empty body).
    fn post(&self, path: &str, session: &str, mut body: Value) -> Result<Value> {
        if let Value::Object(map) = &mut body {
            map.insert("SESSIONID".into(), Value::String(session.to_string()));
        }
        let url = format!("{}/API/{}", self.origin, path);
        let mut req = self
            .agent
            .post(&url)
            .set("Accept", "application/json")
            .set("Content-Type", "application/json");
        if !session.is_empty() {
            req = req.set("Authorization", &format!("Bearer {session}"));
        }
        let resp = match req.send_string(&body.to_string()) {
            Ok(r) => r,
            Err(ureq::Error::Status(401 | 403, _)) => return Err(Error::Unauthorized),
            Err(ureq::Error::Status(status, r)) => {
                let body = r.into_string().unwrap_or_default();
                return Err(Error::Http { status, body });
            }
            Err(ureq::Error::Transport(t)) => return Err(Error::Network(t.to_string())),
        };
        let text = resp
            .into_string()
            .map_err(|e| Error::Network(e.to_string()))?;
        parse_answer(&text)
    }
}

/// JSON text → value, turning AMP's error shapes into [`Error`]s.
fn parse_answer(text: &str) -> Result<Value> {
    let text = text.trim();
    if text.is_empty() {
        return Ok(Value::Null);
    }
    let v: Value = serde_json::from_str(text).map_err(|e| Error::Decode(e.to_string()))?;
    if let Some(obj) = v.as_object() {
        if obj.get("Title").and_then(Value::as_str) == Some("Unauthorized Access") {
            return Err(Error::Unauthorized);
        }
        if obj.contains_key("StackTrace") || obj.contains_key("Error") {
            let msg = obj
                .get("Message")
                .or_else(|| obj.get("Error"))
                .and_then(Value::as_str)
                .or_else(|| obj.get("Title").and_then(Value::as_str))
                .unwrap_or("the panel reported an error");
            return Err(Error::Api(msg.to_string()));
        }
    }
    Ok(v)
}

/// An `ActionResult`: `{Status: false, Reason}` becomes an error; otherwise its
/// `Result` (or the whole value for methods returning something else).
fn action(v: Value) -> Result<Value> {
    if let Some(obj) = v.as_object() {
        if let Some(Value::Bool(false)) = obj.get("Status") {
            let reason = obj
                .get("Reason")
                .and_then(Value::as_str)
                .filter(|r| !r.is_empty())
                .unwrap_or("the panel refused the action");
            return Err(Error::Api(reason.to_string()));
        }
        if let Some(Value::Bool(true)) = obj.get("Status") {
            return Ok(obj.get("Result").cloned().unwrap_or(Value::Null));
        }
    }
    Ok(v)
}

fn decode<T: DeserializeOwned>(v: Value) -> Result<T> {
    // Some AMP versions wrap results: {"result": …}.
    let mut v = match v {
        Value::Object(mut m) if m.len() == 1 && m.contains_key("result") => {
            m.remove("result").unwrap()
        }
        other => other,
    };
    strip_nulls(&mut v);
    serde_json::from_value(v).map_err(|e| Error::Decode(e.to_string()))
}

/// AMP sends `null` for empty fields; dropping them lets `#[serde(default)]` apply.
fn strip_nulls(v: &mut Value) {
    match v {
        Value::Object(m) => {
            m.retain(|_, x| !x.is_null());
            m.values_mut().for_each(strip_nulls);
        }
        Value::Array(a) => a.iter_mut().for_each(strip_nulls),
        _ => {}
    }
}

/// What the user typed → `https://host[:port]`. Accepts `srv1.hstgr.cloud`,
/// `https://srv1.hstgr.cloud/`, `http://1.2.3.4:8080/#/instances`…
pub fn normalize_url(input: &str) -> Result<String> {
    let s = input.trim();
    if s.is_empty() {
        return Err(Error::InvalidUrl(input.to_string()));
    }
    let (scheme, rest) = match s.split_once("://") {
        Some((sch, rest)) => (sch.to_ascii_lowercase(), rest),
        None => ("https".to_string(), s),
    };
    if scheme != "http" && scheme != "https" {
        return Err(Error::InvalidUrl(input.to_string()));
    }
    let host = rest.split(['/', '?', '#']).next().unwrap_or("");
    let host_only = host.rsplit_once('@').map(|(_, h)| h).unwrap_or(host);
    if host_only.is_empty() || host_only.contains(char::is_whitespace) {
        return Err(Error::InvalidUrl(input.to_string()));
    }
    Ok(format!("{scheme}://{host_only}"))
}

// --- Sign-in ------------------------------------------------------------------------------

/// The answer to a sign-in attempt.
#[derive(Clone)]
pub enum LoginOutcome {
    LoggedIn(Panel),
    /// Two-factor is on: ask the code and call [`Panel::login`] again with it.
    TwoFactorRequired,
    /// AMP wants a new password first (do it in the web panel).
    PasswordChangeRequired,
    /// Wrong credentials, disabled account…: AMP's reason.
    Failed(String),
}

impl std::fmt::Debug for LoginOutcome {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            LoginOutcome::LoggedIn(p) => write!(f, "LoggedIn({})", p.origin()),
            LoginOutcome::TwoFactorRequired => write!(f, "TwoFactorRequired"),
            LoginOutcome::PasswordChangeRequired => write!(f, "PasswordChangeRequired"),
            LoginOutcome::Failed(r) => write!(f, "Failed({r})"),
        }
    }
}

struct Auth {
    username: String,
    session: String,
    remember_token: String,
}

/// A signed-in panel (AMP's ADS).
#[derive(Clone)]
pub struct Panel {
    t: Transport,
    auth: Arc<Mutex<Auth>>,
}

impl Panel {
    /// Signs in with a password (and the 2FA code when asked; empty otherwise).
    /// `remember` asks AMP for a token that [`Panel::resume`] accepts later.
    pub fn login(
        url: &str,
        username: &str,
        password: &str,
        two_factor: &str,
        remember: bool,
    ) -> Result<LoginOutcome> {
        let t = Transport::new(normalize_url(url)?);
        let ans = t.post(
            "Core/Login",
            "",
            json!({"username": username, "password": password, "token": two_factor, "rememberMe": remember}),
        )?;
        Ok(Self::outcome(t, username, ans))
    }

    /// Signs in again with the token of an earlier `remember` sign-in.
    pub fn resume(url: &str, username: &str, remember_token: &str) -> Result<LoginOutcome> {
        let t = Transport::new(normalize_url(url)?);
        let ans = t.post(
            "Core/Login",
            "",
            json!({"username": username, "password": "", "token": remember_token, "rememberMe": true}),
        )?;
        Ok(Self::outcome(t, username, ans))
    }

    fn outcome(t: Transport, username: &str, ans: Value) -> LoginOutcome {
        let success = ans.get("success").and_then(Value::as_bool).unwrap_or(false);
        let code = ans.get("result").and_then(Value::as_i64).unwrap_or(0);
        let reason = ans
            .get("resultReason")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        let session = ans.get("sessionID").and_then(Value::as_str).unwrap_or("");
        if success && !session.is_empty() {
            let remember_token = ans
                .get("rememberMeToken")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            return LoginOutcome::LoggedIn(Panel {
                t,
                auth: Arc::new(Mutex::new(Auth {
                    username: username.to_string(),
                    session: session.to_string(),
                    remember_token,
                })),
            });
        }
        match code {
            40 => LoginOutcome::TwoFactorRequired,
            20 => LoginOutcome::PasswordChangeRequired,
            _ => LoginOutcome::Failed(if reason.is_empty() {
                "wrong username or password".to_string()
            } else {
                reason
            }),
        }
    }

    /// `https://host`.
    pub fn origin(&self) -> String {
        self.t.origin.clone()
    }

    pub fn username(&self) -> String {
        self.auth.lock().unwrap().username.clone()
    }

    /// The token to keep (secure storage) to sign in later without the password.
    /// Empty when the sign-in did not ask to be remembered.
    pub fn remember_token(&self) -> String {
        self.auth.lock().unwrap().remember_token.clone()
    }

    fn session(&self) -> String {
        self.auth.lock().unwrap().session.clone()
    }

    /// Calls an ADS method; on an expired session, signs in again once with
    /// the remember token and retries.
    fn call(&self, method: &str, body: Value) -> Result<Value> {
        match self.t.post(method, &self.session(), body.clone()) {
            Err(Error::Unauthorized) if self.relogin() => {
                self.t.post(method, &self.session(), body)
            }
            other => other,
        }
    }

    fn relogin(&self) -> bool {
        let (user, token) = {
            let a = self.auth.lock().unwrap();
            (a.username.clone(), a.remember_token.clone())
        };
        if token.is_empty() {
            return false;
        }
        let Ok(ans) = self.t.post(
            "Core/Login",
            "",
            json!({"username": user, "password": "", "token": token, "rememberMe": true}),
        ) else {
            return false;
        };
        let Some(session) = ans
            .get("sessionID")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
        else {
            return false;
        };
        let mut a = self.auth.lock().unwrap();
        a.session = session.to_string();
        if let Some(tok) = ans
            .get("rememberMeToken")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
        {
            a.remember_token = tok.to_string();
        }
        true
    }

    /// Calls any ADS method and returns its raw JSON (for debugging and for
    /// methods this crate does not wrap yet).
    pub fn raw(&self, method: &str, body: Value) -> Result<Value> {
        self.call(method, body)
    }

    /// Ends the session (and the remember token with it).
    pub fn logout(&self) {
        let _ = self.t.post("Core/Logout", &self.session(), json!({}));
    }

    // --- Instances ---

    /// The machines and their instances (the ADS itself left out).
    pub fn targets(&self) -> Result<Vec<Target>> {
        let mut targets: Vec<Target> = decode(self.call("ADSModule/GetInstances", json!({}))?)?;
        for t in &mut targets {
            t.available_instances.retain(|i| !i.is_ads());
            t.available_instances
                .sort_by_key(|a| a.label().to_lowercase());
        }
        Ok(targets)
    }

    /// Every instance of every machine.
    pub fn instances(&self) -> Result<Vec<Instance>> {
        Ok(self
            .targets()?
            .into_iter()
            .flat_map(|t| t.available_instances)
            .collect())
    }

    /// Starts the instance (AMP's process for it, which then starts the game
    /// if it is set to).
    pub fn start_instance(&self, instance_name: &str) -> Result<()> {
        action(self.call(
            "ADSModule/StartInstance",
            json!({"InstanceName": instance_name}),
        )?)
        .map(drop)
    }

    pub fn stop_instance(&self, instance_name: &str) -> Result<()> {
        action(self.call(
            "ADSModule/StopInstance",
            json!({"InstanceName": instance_name}),
        )?)
        .map(drop)
    }

    pub fn restart_instance(&self, instance_name: &str) -> Result<()> {
        action(self.call(
            "ADSModule/RestartInstance",
            json!({"InstanceName": instance_name}),
        )?)
        .map(drop)
    }

    /// Updates AMP inside the instance.
    pub fn upgrade_instance(&self, instance_name: &str) -> Result<()> {
        action(self.call(
            "ADSModule/UpgradeInstance",
            json!({"InstanceName": instance_name}),
        )?)
        .map(drop)
    }

    /// Deletes the instance and all its files. There is no undo.
    pub fn delete_instance(&self, instance_name: &str) -> Result<()> {
        action(self.call(
            "ADSModule/DeleteInstance",
            json!({"InstanceName": instance_name}),
        )?)
        .map(drop)
    }

    /// The games this panel can create.
    pub fn supported_apps(&self) -> Result<Vec<AppSpec>> {
        let mut apps: Vec<AppSpec> =
            decode(self.call("ADSModule/GetSupportedApplications", json!({}))?)?;
        apps.retain(|a| !a.id.is_empty());
        apps.sort_by_key(|a| a.label().to_lowercase());
        Ok(apps)
    }

    /// Creates an instance of `app` on `target` (what the web panel's wizard does).
    pub fn create_instance(
        &self,
        app_id: &str,
        target_id: &str,
        friendly_name: &str,
        post_create: PostCreate,
        start_on_boot: bool,
    ) -> Result<()> {
        action(self.call(
            "ADSModule/CreateInstanceFromSpec",
            json!({
                "SpecId": app_id,
                "TargetADSInstance": target_id,
                "FriendlyName": friendly_name,
                "PostCreate": post_create as i32,
                "StartOnBoot": start_on_boot,
                "TargetDatastore": -1,
                "Group": "",
            }),
        )?)
        .map(drop)
    }

    /// Signs in to one instance with a one-time token from the panel.
    pub fn open_instance(&self, instance: &Instance) -> Result<InstanceApi> {
        let api = InstanceApi {
            panel: self.clone(),
            id: instance.id.clone(),
            instance_name: instance.instance_name.clone(),
            session: Arc::new(Mutex::new(String::new())),
        };
        api.sign_in()?;
        Ok(api)
    }
}

// --- One instance -------------------------------------------------------------------------

/// A signed-in instance: one game server.
#[derive(Clone)]
pub struct InstanceApi {
    panel: Panel,
    id: String,
    instance_name: String,
    session: Arc<Mutex<String>>,
}

/// Lets a caller stop a transfer and follow its progress (bytes done).
#[derive(Clone, Default)]
pub struct Transfer {
    cancelled: Arc<AtomicBool>,
    done: Arc<AtomicU64>,
    total: Arc<AtomicU64>,
}

impl Transfer {
    pub fn new() -> Self {
        Self::default()
    }
    pub fn cancel(&self) {
        self.cancelled.store(true, Ordering::Relaxed)
    }
    pub fn is_cancelled(&self) -> bool {
        self.cancelled.load(Ordering::Relaxed)
    }
    pub fn done(&self) -> u64 {
        self.done.load(Ordering::Relaxed)
    }
    pub fn total(&self) -> u64 {
        self.total.load(Ordering::Relaxed)
    }
    /// The same transfer (clones share their state).
    pub fn ptr_eq(&self, other: &Transfer) -> bool {
        Arc::ptr_eq(&self.done, &other.done)
    }
    pub fn fraction(&self) -> f32 {
        let total = self.total();
        if total == 0 {
            0.
        } else {
            (self.done() as f64 / total as f64).min(1.) as f32
        }
    }
}

impl InstanceApi {
    pub fn id(&self) -> &str {
        &self.id
    }

    pub fn instance_name(&self) -> &str {
        &self.instance_name
    }

    fn sign_in(&self) -> Result<()> {
        let token = action(
            self.panel
                .call("ADSModule/ManageInstance", json!({"InstanceId": self.id}))?,
        )?;
        let token = token.as_str().filter(|t| !t.is_empty()).ok_or_else(|| {
            Error::Api("the panel gave no sign-in token for this instance (is it running?)".into())
        })?;
        let ans = self.panel.t.post(
            &format!("ADSModule/Servers/{}/API/Core/Login", self.id),
            "",
            json!({"username": self.panel.username(), "password": "", "token": token, "rememberMe": false}),
        )?;
        let session = ans
            .get("sessionID")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .ok_or_else(|| {
                let reason = ans
                    .get("resultReason")
                    .and_then(Value::as_str)
                    .unwrap_or("sign-in refused");
                Error::Api(format!("instance sign-in failed: {reason}"))
            })?;
        *self.session.lock().unwrap() = session.to_string();
        Ok(())
    }

    /// Calls a method of the instance; on an expired session, signs in again once.
    fn call(&self, method: &str, body: Value) -> Result<Value> {
        let path = format!("ADSModule/Servers/{}/API/{}", self.id, method);
        let session = self.session.lock().unwrap().clone();
        match self.panel.t.post(&path, &session, body.clone()) {
            Err(Error::Unauthorized) => {
                self.sign_in()?;
                let session = self.session.lock().unwrap().clone();
                self.panel.t.post(&path, &session, body)
            }
            other => other,
        }
    }

    /// Calls any instance method and returns its raw JSON.
    pub fn raw(&self, method: &str, body: Value) -> Result<Value> {
        self.call(method, body)
    }

    // --- Game server ---

    pub fn status(&self) -> Result<Status> {
        decode(self.call("Core/GetStatus", json!({}))?)
    }

    /// State and the console lines since the last call (per session).
    pub fn updates(&self) -> Result<Updates> {
        decode(self.call("Core/GetUpdates", json!({}))?)
    }

    /// Types a command in the server console (`whitelist add Steve`).
    pub fn send_console(&self, command: &str) -> Result<()> {
        self.call("Core/SendConsoleMessage", json!({"message": command}))
            .map(drop)
    }

    pub fn start(&self) -> Result<()> {
        action(self.call("Core/Start", json!({}))?).map(drop)
    }

    pub fn stop(&self) -> Result<()> {
        self.call("Core/Stop", json!({})).map(drop)
    }

    pub fn restart(&self) -> Result<()> {
        action(self.call("Core/Restart", json!({}))?).map(drop)
    }

    /// Stops the game without saving: for a server that no longer answers.
    pub fn kill(&self) -> Result<()> {
        self.call("Core/Kill", json!({})).map(drop)
    }

    /// Updates the game (downloads the server files again).
    pub fn update_app(&self) -> Result<()> {
        action(self.call("Core/UpdateApplication", json!({}))?).map(drop)
    }

    // --- Settings ---

    /// Every setting, flattened, hidden ones left out.
    pub fn settings(&self) -> Result<Vec<Setting>> {
        let groups: std::collections::BTreeMap<String, Vec<Setting>> =
            decode(self.call("Core/GetSettingsSpec", json!({}))?)?;
        Ok(groups
            .into_values()
            .flatten()
            .filter(|s| !s.is_hidden() && !s.node.is_empty())
            .collect())
    }

    pub fn set_config(&self, node: &str, value: &str) -> Result<()> {
        action(self.call("Core/SetConfig", json!({"node": node, "value": value}))?).map(drop)
    }

    // --- Backups ---

    pub fn backups(&self) -> Result<Vec<Backup>> {
        let mut list: Vec<Backup> =
            decode(self.call("LocalFileBackupPlugin/GetBackups", json!({}))?)?;
        list.sort_by(|a, b| b.modified_date.cmp(&a.modified_date));
        Ok(list)
    }

    pub fn take_backup(&self, title: &str, description: &str) -> Result<()> {
        action(self.call(
            "LocalFileBackupPlugin/TakeBackup",
            json!({"Title": title, "Description": description, "Sticky": false}),
        )?)
        .map(drop)
    }

    /// Restores a backup over the current files. Stop the server first.
    pub fn restore_backup(&self, id: &str) -> Result<()> {
        action(self.call(
            "LocalFileBackupPlugin/RestoreBackup",
            json!({"BackupId": id, "DeleteExistingData": false}),
        )?)
        .map(drop)
    }

    pub fn delete_backup(&self, id: &str) -> Result<()> {
        action(self.call(
            "LocalFileBackupPlugin/DeleteLocalBackup",
            json!({"BackupId": id}),
        )?)
        .map(drop)
    }

    // --- Files ---

    /// The content of `dir` (`""` for the instance's root), folders first.
    pub fn list_dir(&self, dir: &str) -> Result<Vec<DirEntry>> {
        let mut list: Vec<DirEntry> =
            decode(self.call("FileManagerPlugin/GetDirectoryListing", json!({"Dir": dir}))?)?;
        list.sort_by(|a, b| {
            b.is_directory
                .cmp(&a.is_directory)
                .then_with(|| a.filename.to_lowercase().cmp(&b.filename.to_lowercase()))
        });
        Ok(list)
    }

    pub fn create_dir(&self, path: &str) -> Result<()> {
        action(self.call(
            "FileManagerPlugin/CreateDirectory",
            json!({"NewPath": path}),
        )?)
        .map(drop)
    }

    /// Renames in place: `new_name` is a name, not a path.
    pub fn rename_file(&self, path: &str, new_name: &str) -> Result<()> {
        action(self.call(
            "FileManagerPlugin/RenameFile",
            json!({"Filename": path, "NewFilename": new_name}),
        )?)
        .map(drop)
    }

    pub fn rename_dir(&self, path: &str, new_name: &str) -> Result<()> {
        action(self.call(
            "FileManagerPlugin/RenameDirectory",
            json!({"oldDirectory": path, "NewDirectoryName": new_name}),
        )?)
        .map(drop)
    }

    /// Moves a file to the instance's trash.
    pub fn trash_file(&self, path: &str) -> Result<()> {
        action(self.call("FileManagerPlugin/TrashFile", json!({"Filename": path}))?).map(drop)
    }

    pub fn trash_dir(&self, path: &str) -> Result<()> {
        action(self.call(
            "FileManagerPlugin/TrashDirectory",
            json!({"DirectoryName": path}),
        )?)
        .map(drop)
    }

    /// Unzips `archive` into `destination` (its folder when `None`).
    pub fn extract(&self, archive: &str, destination: Option<&str>) -> Result<()> {
        let mut body = json!({"ArchivePath": archive});
        if let Some(d) = destination {
            body["DestinationPath"] = Value::String(d.to_string());
        }
        action(self.call("FileManagerPlugin/ExtractArchive", body)?).map(drop)
    }

    /// Asks the server to download a URL into `dir` itself (fast for big files).
    pub fn download_url_here(&self, url: &str, dir: &str) -> Result<()> {
        action(self.call(
            "FileManagerPlugin/DownloadFileFromURL",
            json!({"Source": url, "TargetDirectory": dir}),
        )?)
        .map(drop)
    }

    fn write_chunk(&self, remote: &str, data: &[u8], offset: u64, last: bool) -> Result<()> {
        let body = json!({"Filename": remote, "Data": B64.encode(data), "Offset": offset, "FinalChunk": last});
        let mut attempt = 0;
        loop {
            match self
                .call("FileManagerPlugin/WriteFileChunk", body.clone())
                .and_then(action)
            {
                Ok(_) => return Ok(()),
                // AMP's refusals (no space, no permission) do not get better by retrying.
                Err(e @ (Error::Api(_) | Error::Unauthorized)) => return Err(e),
                Err(e) if attempt >= CHUNK_RETRIES => return Err(e),
                Err(_) => {
                    attempt += 1;
                    std::thread::sleep(Duration::from_secs(attempt as u64));
                }
            }
        }
    }

    /// Sends a local file to `remote` (a full path in the instance, e.g.
    /// `Minecraft/mods/foo.jar`). Chunks go 4 at a time; the last one is sent
    /// alone, after the others, which tells AMP the file is complete.
    pub fn upload(&self, local: &Path, remote: &str, transfer: &Transfer) -> Result<()> {
        let size = std::fs::metadata(local)?.len();
        transfer.total.store(size, Ordering::Relaxed);
        transfer.done.store(0, Ordering::Relaxed);
        let chunk = UPLOAD_CHUNK as u64;
        let chunks = size.div_ceil(chunk).max(1);
        let read_at = |index: u64| -> Result<Vec<u8>> {
            let mut f = std::fs::File::open(local)?;
            let start = index * chunk;
            let len = (size - start.min(size)).min(chunk) as usize;
            f.seek(SeekFrom::Start(start))?;
            let mut buf = vec![0u8; len];
            f.read_exact(&mut buf)?;
            Ok(buf)
        };
        let result = if chunks > 1 {
            let next = AtomicUsize::new(0);
            let failure: Mutex<Option<Error>> = Mutex::new(None);
            std::thread::scope(|s| {
                for _ in 0..UPLOAD_CONCURRENCY.min((chunks - 1) as usize) {
                    s.spawn(|| {
                        loop {
                            let i = next.fetch_add(1, Ordering::Relaxed) as u64;
                            if i >= chunks - 1 || failure.lock().unwrap().is_some() {
                                return;
                            }
                            if transfer.is_cancelled() {
                                failure.lock().unwrap().get_or_insert(Error::Cancelled);
                                return;
                            }
                            let sent = read_at(i).and_then(|data| {
                                self.write_chunk(remote, &data, i * chunk, false)?;
                                Ok(data.len() as u64)
                            });
                            match sent {
                                Ok(n) => {
                                    transfer.done.fetch_add(n, Ordering::Relaxed);
                                }
                                Err(e) => {
                                    failure.lock().unwrap().get_or_insert(e);
                                    return;
                                }
                            }
                        }
                    });
                }
            });
            match failure.into_inner().unwrap() {
                Some(e) => Err(e),
                None => Ok(()),
            }
        } else {
            Ok(())
        };
        let result = result.and_then(|_| {
            if transfer.is_cancelled() {
                return Err(Error::Cancelled);
            }
            let last = chunks - 1;
            let data = read_at(last)?;
            self.write_chunk(remote, &data, last * chunk, true)?;
            transfer
                .done
                .fetch_add(data.len() as u64, Ordering::Relaxed);
            Ok(())
        });
        if result.is_err() {
            let _ = self.call(
                "FileManagerPlugin/ReleaseFileUploadLock",
                json!({"Filename": remote}),
            );
        }
        result
    }

    /// Reads up to `len` bytes of `remote` from `offset` (one request, at most 1 MiB).
    pub fn read_range(&self, remote: &str, offset: u64, len: u64) -> Result<Vec<u8>> {
        let ans = self.call(
            "FileManagerPlugin/ReadFileChunk",
            json!({"Filename": remote, "Offset": offset, "ChunkSize": len.min(DOWNLOAD_CHUNK)}),
        )?;
        match action(ans)? {
            Value::String(b64) => B64
                .decode(b64.as_bytes())
                .map_err(|e| Error::Decode(e.to_string())),
            Value::Null => Ok(Vec::new()),
            other => Err(Error::Decode(format!("unexpected chunk: {other}"))),
        }
    }

    /// The last lines of a text file (`logs/latest.log`), up to `max_bytes`.
    pub fn tail(&self, remote: &str, max_bytes: u64) -> Result<Vec<String>> {
        let dir = parent_path(remote);
        let name = remote.rsplit('/').next().unwrap_or(remote);
        let size = self
            .list_dir(&dir)?
            .into_iter()
            .find(|e| e.filename == name && !e.is_directory)
            .map(|e| e.size_bytes)
            .ok_or_else(|| Error::Api(format!("{remote} not found")))?;
        let start = size.saturating_sub(max_bytes);
        let bytes = self.read_range(remote, start, size - start)?;
        let text = String::from_utf8_lossy(&bytes);
        let mut lines: Vec<String> = text.lines().map(str::to_string).collect();
        if start > 0 && !lines.is_empty() {
            lines.remove(0); // cut in the middle
        }
        Ok(lines)
    }

    /// Saves the instance file `remote` to `local`. `size` (from the listing)
    /// drives the progress; the download stops at the first short chunk.
    pub fn download(
        &self,
        remote: &str,
        size: u64,
        local: &Path,
        transfer: &Transfer,
    ) -> Result<()> {
        transfer.total.store(size, Ordering::Relaxed);
        transfer.done.store(0, Ordering::Relaxed);
        let part = local.with_extension(match local.extension() {
            Some(e) => format!("{}.part", e.to_string_lossy()),
            None => "part".to_string(),
        });
        let mut out = std::fs::File::create(&part)?;
        let mut offset = 0u64;
        let result = loop {
            if transfer.is_cancelled() {
                break Err(Error::Cancelled);
            }
            let ans = self.call(
                "FileManagerPlugin/ReadFileChunk",
                json!({"Filename": remote, "Offset": offset, "ChunkSize": DOWNLOAD_CHUNK}),
            );
            let data = match ans.and_then(action) {
                Ok(Value::String(b64)) => match B64.decode(b64.as_bytes()) {
                    Ok(d) => d,
                    Err(e) => break Err(Error::Decode(e.to_string())),
                },
                Ok(Value::Null) => Vec::new(),
                Ok(other) => break Err(Error::Decode(format!("unexpected chunk: {other}"))),
                Err(e) => break Err(e),
            };
            if let Err(e) = out.write_all(&data) {
                break Err(e.into());
            }
            offset += data.len() as u64;
            transfer.done.store(offset, Ordering::Relaxed);
            if (data.len() as u64) < DOWNLOAD_CHUNK || (size > 0 && offset >= size) {
                break Ok(());
            }
        };
        drop(out);
        match result {
            Ok(()) => {
                std::fs::rename(&part, local)?;
                Ok(())
            }
            Err(e) => {
                let _ = std::fs::remove_file(&part);
                Err(e)
            }
        }
    }
}

/// Joins a folder and a name the way AMP expects (`a/b` + `c` → `a/b/c`, `""` + `c` → `c`).
pub fn join_path(dir: &str, name: &str) -> String {
    let dir = dir.trim_matches('/');
    let name = name.trim_start_matches('/');
    if dir.is_empty() {
        name.to_string()
    } else {
        format!("{dir}/{name}")
    }
}

/// The folder above `path` (`a/b/c` → `a/b`, `a` → `""`).
pub fn parent_path(path: &str) -> String {
    let p = path.trim_matches('/');
    match p.rsplit_once('/') {
        Some((parent, _)) => parent.to_string(),
        None => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn urls() {
        assert_eq!(
            normalize_url("srv1.hstgr.cloud").unwrap(),
            "https://srv1.hstgr.cloud"
        );
        assert_eq!(
            normalize_url(" https://srv1.hstgr.cloud/ ").unwrap(),
            "https://srv1.hstgr.cloud"
        );
        assert_eq!(
            normalize_url("http://1.2.3.4:8080/#/instances").unwrap(),
            "http://1.2.3.4:8080"
        );
        assert_eq!(
            normalize_url("HTTPS://a.b/API/Core").unwrap(),
            "https://a.b"
        );
        assert!(normalize_url("").is_err());
        assert!(normalize_url("ftp://a.b").is_err());
        assert!(normalize_url("a b").is_err());
    }

    #[test]
    fn answers() {
        assert_eq!(parse_answer("").unwrap(), Value::Null);
        assert_eq!(
            parse_answer(r#"{"Title":"Unauthorized Access","Message":"x"}"#),
            Err(Error::Unauthorized)
        );
        assert_eq!(
            parse_answer(r#"{"Title":"Oops","Message":"Boom","StackTrace":"…"}"#),
            Err(Error::Api("Boom".into()))
        );
        assert!(matches!(parse_answer("<html>"), Err(Error::Decode(_))));
    }

    #[test]
    fn action_results() {
        assert_eq!(
            action(json!({"Status": false, "Reason": "Not enough space"})),
            Err(Error::Api("Not enough space".into()))
        );
        assert_eq!(
            action(json!({"Status": true, "Result": "tok"})).unwrap(),
            json!("tok")
        );
        assert_eq!(action(json!([1, 2])).unwrap(), json!([1, 2]));
    }

    #[test]
    fn decode_ignores_nulls() {
        let i: Instance = decode(json!({"InstanceName": null, "Running": true})).unwrap();
        assert_eq!(i.instance_name, "");
        assert!(i.running);
    }

    #[test]
    fn decode_unwraps_result() {
        let v: Vec<i32> = decode(json!({"result": [1, 2]})).unwrap();
        assert_eq!(v, vec![1, 2]);
    }

    #[test]
    fn paths() {
        assert_eq!(join_path("", "a.txt"), "a.txt");
        assert_eq!(join_path("Minecraft/", "/mods"), "Minecraft/mods");
        assert_eq!(parent_path("Minecraft/mods/x.jar"), "Minecraft/mods");
        assert_eq!(parent_path("Minecraft"), "");
        assert_eq!(parent_path(""), "");
    }

    #[test]
    fn transfer_fraction() {
        let t = Transfer::new();
        assert_eq!(t.fraction(), 0.);
        t.total.store(200, Ordering::Relaxed);
        t.done.store(50, Ordering::Relaxed);
        assert_eq!(t.fraction(), 0.25);
    }
}

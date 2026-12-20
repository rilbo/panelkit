//! What AMP answers, parsed leniently: every field has a default, unknown
//! fields are ignored, so a newer panel adding fields does not break us.

use serde::{Deserialize, Deserializer};
use serde_json::Value;
use std::collections::BTreeMap;

/// AMP's application state (`ApplicationState`), with a fallback for unknown codes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum AppState {
    #[default]
    Undefined,
    Stopped,
    PreStart,
    Configuring,
    Starting,
    Ready,
    Restarting,
    Stopping,
    PreparingForSleep,
    Sleeping,
    Waiting,
    Installing,
    Updating,
    AwaitingUserInput,
    Failed,
    Suspended,
    Maintenance,
    Indeterminate,
    Other(i32),
}

impl AppState {
    pub fn from_code(code: i32) -> Self {
        match code {
            -1 => AppState::Undefined,
            0 => AppState::Stopped,
            5 => AppState::PreStart,
            7 => AppState::Configuring,
            10 => AppState::Starting,
            20 => AppState::Ready,
            30 => AppState::Restarting,
            40 => AppState::Stopping,
            45 => AppState::PreparingForSleep,
            50 => AppState::Sleeping,
            60 => AppState::Waiting,
            70 => AppState::Installing,
            75 => AppState::Updating,
            80 => AppState::AwaitingUserInput,
            100 => AppState::Failed,
            200 => AppState::Suspended,
            250 => AppState::Maintenance,
            999 => AppState::Indeterminate,
            other => AppState::Other(other),
        }
    }

    /// The server is up (players can join).
    pub fn is_running(self) -> bool {
        matches!(self, AppState::Ready)
    }

    /// Between two stable states: buttons should wait.
    pub fn is_transitioning(self) -> bool {
        matches!(
            self,
            AppState::PreStart
                | AppState::Configuring
                | AppState::Starting
                | AppState::Restarting
                | AppState::Stopping
                | AppState::PreparingForSleep
                | AppState::Installing
                | AppState::Updating
        )
    }

    /// The server is off and can be started.
    pub fn is_stopped(self) -> bool {
        matches!(
            self,
            AppState::Stopped | AppState::Failed | AppState::Sleeping | AppState::Undefined
        )
    }
}

impl<'de> Deserialize<'de> for AppState {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let v = Value::deserialize(d)?;
        Ok(match v {
            Value::Number(n) => AppState::from_code(n.as_i64().unwrap_or(-1) as i32),
            _ => AppState::Undefined,
        })
    }
}

/// One gauge: CPU, memory, players.
#[derive(Debug, Clone, Default, Deserialize, PartialEq)]
#[serde(default, rename_all = "PascalCase")]
pub struct Metric {
    pub raw_value: f64,
    pub max_value: f64,
    pub percent: f64,
    pub units: String,
    pub short_name: String,
}

impl Metric {
    /// 0…1, computed from the raw values (AMP's `Percent` is 0 past the maximum).
    pub fn fraction(&self) -> f32 {
        if self.max_value > 0. {
            (self.raw_value / self.max_value).clamp(0., 1.) as f32
        } else {
            (self.percent / 100.).clamp(0., 1.) as f32
        }
    }
}

/// A way to reach the game ("203.0.113.10:25565").
#[derive(Debug, Clone, Default, Deserialize, PartialEq)]
#[serde(default, rename_all = "PascalCase")]
pub struct Endpoint {
    pub display_name: String,
    pub endpoint: String,
}

/// An AMP instance (one game server) as listed by the panel.
#[derive(Debug, Clone, Default, Deserialize, PartialEq)]
#[serde(default, rename_all = "PascalCase")]
pub struct Instance {
    #[serde(rename = "InstanceID", alias = "InstanceId")]
    pub id: String,
    #[serde(rename = "TargetID", alias = "TargetId")]
    pub target_id: String,
    /// Internal name (`RagnamodVII01`), used by start/stop/delete.
    pub instance_name: String,
    /// Name shown to people (`RagnamodVII`).
    pub friendly_name: String,
    pub description: String,
    /// `Minecraft`, `GenericModule`, `ADS`…
    pub module: String,
    pub module_display_name: String,
    /// The instance process (AMP itself) runs; the game may still be stopped.
    pub running: bool,
    pub suspended: bool,
    pub app_state: AppState,
    #[serde(rename = "IP")]
    pub ip: String,
    /// AMP's management port for this instance (not the game port).
    pub port: i32,
    pub disk_usage_mb: f64,
    pub application_endpoints: Vec<Endpoint>,
    pub metrics: BTreeMap<String, Metric>,
    pub display_image_source: String,
}

impl Instance {
    /// The name to show.
    pub fn label(&self) -> &str {
        if self.friendly_name.is_empty() {
            &self.instance_name
        } else {
            &self.friendly_name
        }
    }

    /// The game's name: the module's display name ("Terraria"), else its id.
    pub fn game(&self) -> &str {
        if self.module_display_name.is_empty() {
            &self.module
        } else {
            &self.module_display_name
        }
    }

    /// The address players type, when the panel reports one.
    pub fn game_address(&self) -> Option<&str> {
        self.application_endpoints
            .iter()
            .map(|e| e.endpoint.as_str())
            .find(|e| !e.is_empty())
    }

    pub fn is_ads(&self) -> bool {
        self.module == "ADS"
    }
}

/// A machine (ADS target) that hosts instances. A Hostinger VPS has one.
#[derive(Debug, Clone, Default, Deserialize, PartialEq)]
#[serde(default, rename_all = "PascalCase")]
pub struct Target {
    #[serde(rename = "InstanceId", alias = "InstanceID")]
    pub id: String,
    pub friendly_name: String,
    pub can_create: bool,
    pub available_instances: Vec<Instance>,
}

/// One line of the server console.
#[derive(Debug, Clone, Default, Deserialize, PartialEq)]
#[serde(default, rename_all = "PascalCase")]
pub struct ConsoleEntry {
    pub timestamp: String,
    pub source: String,
    /// `Console`, `Chat`, `Join`, `Leave`, `Action`…
    #[serde(rename = "Type")]
    pub kind: String,
    pub contents: String,
}

/// State, uptime and gauges of a running instance.
#[derive(Debug, Clone, Default, Deserialize, PartialEq)]
#[serde(default, rename_all = "PascalCase")]
pub struct Status {
    pub state: AppState,
    pub uptime: String,
    pub metrics: BTreeMap<String, Metric>,
}

impl Status {
    pub fn cpu(&self) -> Option<&Metric> {
        self.metrics.get("CPU Usage")
    }
    pub fn memory(&self) -> Option<&Metric> {
        self.metrics.get("Memory Usage")
    }
    pub fn players(&self) -> Option<&Metric> {
        self.metrics.get("Active Users")
    }
}

/// What changed since the last poll (`Core/GetUpdates`).
#[derive(Debug, Clone, Default, Deserialize, PartialEq)]
#[serde(default, rename_all = "PascalCase")]
pub struct Updates {
    pub status: Status,
    pub console_entries: Vec<ConsoleEntry>,
}

/// A file or folder in an instance.
#[derive(Debug, Clone, Default, Deserialize, PartialEq)]
#[serde(default, rename_all = "PascalCase")]
pub struct DirEntry {
    pub filename: String,
    pub is_directory: bool,
    pub size_bytes: u64,
    #[serde(deserialize_with = "amp_date")]
    pub modified: Option<i64>,
    pub is_archive: bool,
    pub is_downloadable: bool,
    pub is_editable: bool,
}

/// A backup kept by the panel.
#[derive(Debug, Clone, Default, Deserialize, PartialEq)]
#[serde(default, rename_all = "PascalCase")]
pub struct Backup {
    pub id: String,
    pub name: String,
    pub description: String,
    pub created_automatically: bool,
    pub sticky: bool,
    pub stored_locally: bool,
    pub total_size_bytes: u64,
    #[serde(deserialize_with = "amp_date")]
    pub modified_date: Option<i64>,
    pub taken_by: String,
}

/// A game the panel can create an instance for.
#[derive(Debug, Clone, Default, Deserialize, PartialEq)]
#[serde(default, rename_all = "PascalCase")]
pub struct AppSpec {
    pub id: String,
    pub friendly_name: String,
    pub display_name: String,
    pub description: String,
    #[serde(alias = "ModuleName")]
    pub module: String,
    pub display_image_source: String,
    pub author: String,
}

impl AppSpec {
    pub fn label(&self) -> &str {
        if !self.display_name.is_empty() {
            &self.display_name
        } else {
            &self.friendly_name
        }
    }
}

/// What to do once an instance is created (AMP's `PostCreateAppActions`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PostCreate {
    DoNothing = 0,
    UpdateOnce = 1,
    UpdateAlways = 2,
    #[default]
    UpdateAndStartOnce = 3,
    UpdateAndStartAlways = 4,
    StartAlways = 5,
}

/// One setting of an instance (`Core/GetSettingsSpec`).
#[derive(Debug, Clone, Default, Deserialize, PartialEq)]
#[serde(default, rename_all = "PascalCase")]
pub struct Setting {
    pub name: String,
    pub description: String,
    /// The settings page (`Minecraft`, `Backups`, `System Settings`…).
    pub category: String,
    /// `Server and Startup:dns`: a group of the page and its icon.
    pub subcategory: String,
    pub order: i64,
    /// The key to give `set_config` (`MinecraftModule.Game.Difficulty`).
    pub node: String,
    /// `text`, `number`, `checkbox`, `enum`, `password`, `textarea`…
    pub input_type: String,
    pub current_value: Value,
    pub enum_values: BTreeMap<String, String>,
    pub read_only: bool,
    pub hidden: bool,
    pub placeholder: String,
    pub suffix: String,
    pub requires_restart: bool,
}

impl Setting {
    /// The current value as text, the way `set_config` takes it.
    pub fn value_text(&self) -> String {
        match &self.current_value {
            Value::Null => String::new(),
            Value::String(s) => s.clone(),
            Value::Bool(b) => if *b { "True" } else { "False" }.to_string(),
            other => other.to_string(),
        }
    }

    pub fn is_bool(&self) -> bool {
        self.input_type.eq_ignore_ascii_case("checkbox")
            || matches!(self.current_value, Value::Bool(_))
    }

    pub fn is_enum(&self) -> bool {
        !self.enum_values.is_empty()
    }

    /// The settings page ("Minecraft", "Backups"…), "General" when none.
    pub fn section(&self) -> String {
        let c = self.category.split(':').next().unwrap_or("").trim();
        if c.is_empty() {
            "General".to_string()
        } else {
            c.to_string()
        }
    }

    /// The group inside the page ("Server and Startup:dns" → "Server and Startup").
    pub fn group(&self) -> String {
        self.subcategory
            .split(':')
            .next()
            .unwrap_or("")
            .trim()
            .to_string()
    }

    /// AMP marks some settings as not to be shown.
    pub fn is_hidden(&self) -> bool {
        self.hidden || self.input_type.eq_ignore_ascii_case("hidden")
    }

    pub fn is_secret(&self) -> bool {
        let t = self.input_type.to_ascii_lowercase();
        t == "password" || t == "randompassword"
    }

    /// Structured values (lists, dictionaries) this app does not edit.
    pub fn is_structured(&self) -> bool {
        matches!(self.current_value, Value::Object(_) | Value::Array(_))
    }
}

/// `/Date(1700000000000)/`, an ISO date, or a number → milliseconds since 1970.
fn amp_date<'de, D: Deserializer<'de>>(d: D) -> Result<Option<i64>, D::Error> {
    let v = Value::deserialize(d)?;
    Ok(parse_amp_date(&v))
}

pub(crate) fn parse_amp_date(v: &Value) -> Option<i64> {
    match v {
        Value::Number(n) => n.as_i64(),
        Value::String(s) => {
            if let Some(rest) = s.strip_prefix("/Date(") {
                let digits: String = rest
                    .chars()
                    .take_while(|c| c.is_ascii_digit() || *c == '-')
                    .collect();
                digits.parse().ok()
            } else {
                parse_iso8601(s)
            }
        }
        _ => None,
    }
}

/// `2026-12-15T07:05:51(.123)(Z|+01:00)` → ms since 1970 (UTC). Enough for display.
fn parse_iso8601(s: &str) -> Option<i64> {
    let b = s.as_bytes();
    if b.len() < 19 || b[4] != b'-' || b[7] != b'-' || (b[10] != b'T' && b[10] != b' ') {
        return None;
    }
    let num = |r: std::ops::Range<usize>| s.get(r)?.parse::<i64>().ok();
    let (y, mo, d) = (num(0..4)?, num(5..7)?, num(8..10)?);
    let (h, mi, se) = (num(11..13)?, num(14..16)?, num(17..19)?);
    // Days from civil (Howard Hinnant's algorithm).
    let y2 = if mo <= 2 { y - 1 } else { y };
    let era = if y2 >= 0 { y2 } else { y2 - 399 } / 400;
    let yoe = y2 - era * 400;
    let mp = (mo + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146097 + doe - 719468;
    let mut ms = ((days * 24 + h) * 60 + mi) * 60_000 + se * 1000;
    // Offset, if any (after optional fraction).
    let tail = &s[19..];
    let tail = tail.trim_start_matches(|c: char| c == '.' || c.is_ascii_digit());
    if let Some(sign) = tail.chars().next().filter(|c| *c == '+' || *c == '-') {
        let oh: i64 = tail.get(1..3)?.parse().ok()?;
        let om: i64 = tail.get(4..6).and_then(|x| x.parse().ok()).unwrap_or(0);
        let off = (oh * 60 + om) * 60_000;
        ms = if sign == '+' { ms - off } else { ms + off };
    }
    Some(ms)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn dates() {
        assert_eq!(
            parse_amp_date(&json!("/Date(1700000000000)/")),
            Some(1_700_000_000_000)
        );
        assert_eq!(
            parse_amp_date(&json!("/Date(1700000000000+0100)/")),
            Some(1_700_000_000_000)
        );
        assert_eq!(
            parse_amp_date(&json!("1970-01-02T00:00:00Z")),
            Some(86_400_000)
        );
        assert_eq!(parse_amp_date(&json!("1970-01-01T01:00:00+01:00")), Some(0));
        assert_eq!(parse_amp_date(&json!("nope")), None);
    }

    #[test]
    fn instance_parses_with_missing_fields() {
        let i: Instance = serde_json::from_value(json!({
            "InstanceID": "abc", "InstanceName": "RagnamodVII01", "FriendlyName": "RagnamodVII",
            "Module": "Minecraft", "Running": true, "AppState": 20, "Unknown": [1, 2],
            "ApplicationEndpoints": [{"DisplayName": "Minecraft", "Endpoint": "1.2.3.4:25565"}],
            "Metrics": {"CPU Usage": {"RawValue": 5, "MaxValue": 100, "Percent": 5, "Units": "%"}}
        }))
        .unwrap();
        assert_eq!(i.label(), "RagnamodVII");
        assert!(i.app_state.is_running());
        assert_eq!(i.game_address(), Some("1.2.3.4:25565"));
        assert_eq!(i.metrics["CPU Usage"].percent, 5.0);
    }

    #[test]
    fn unknown_state_code_is_kept() {
        assert_eq!(AppState::from_code(42), AppState::Other(42));
        assert!(AppState::from_code(0).is_stopped());
        assert!(AppState::from_code(10).is_transitioning());
    }

    #[test]
    fn setting_helpers() {
        let s: Setting = serde_json::from_value(json!({
            "Name": "Difficulty", "Category": "Minecraft", "Subcategory": "Gameplay and Difficulty:joystick",
            "Node": "MinecraftModule.Game.Difficulty", "InputType": "enum",
            "CurrentValue": "Hard", "EnumValues": {"Easy": "Easy", "Hard": "Hard"}
        }))
        .unwrap();
        assert_eq!(s.section(), "Minecraft");
        assert!(s.is_enum());
        assert_eq!(s.group(), "Gameplay and Difficulty");
        assert_eq!(s.value_text(), "Hard");
        let b: Setting = serde_json::from_value(json!({"CurrentValue": true})).unwrap();
        assert!(b.is_bool());
        assert_eq!(b.value_text(), "True");
        assert_eq!(b.section(), "General");
    }
}

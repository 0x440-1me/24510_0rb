//! Upstream payload, probe text, log parsing, and the quest model.
//!
//! `assets/dc_cmd_script.js` is a verbatim copy of 0x440-1me/24510_0rb
//! `dc_cmd_script.js`. Nothing in this module rewrites it: ORB FARM evaluates
//! it inside the running Discord client over the Chrome DevTools Protocol and
//! reads its console output back out.

use serde::{Deserialize, Serialize};
use serde_json::Value;

pub const PAYLOAD_JS: &str = include_str!("../assets/dc_cmd_script.js");
pub const PROBE_JS: &str = include_str!("../assets/probe.js");

pub const TAG: &str = "[0x440]";
pub const ACCEPT_TAG: &str = "[AUTO-QUEST-ACCEPT]";

pub const SUPPORTED_TASKS: [&str; 5] = [
    "WATCH_VIDEO",
    "WATCH_VIDEO_ON_MOBILE",
    "PLAY_ON_DESKTOP",
    "STREAM_ON_DESKTOP",
    "PLAY_ACTIVITY",
];

/// One console line produced by the payload.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LogLine {
    pub at: i64,
    pub level: String,
    pub tag: String,
    pub text: String,
}

/// Turn a `Runtime.consoleAPICalled` argument list into a farm log line.
/// Lines that do not carry one of the payload's tags are ignored.
pub fn parse_console_args(args: &[Value], level: &str, now_ms: i64) -> Option<LogLine> {
    let joined: String = args
        .iter()
        .map(|a| match a {
            Value::String(s) => s.clone(),
            Value::Number(n) => n.to_string(),
            Value::Bool(b) => b.to_string(),
            _ => match a.get("value") {
                Some(Value::String(s)) => s.clone(),
                Some(Value::Number(n)) => n.to_string(),
                Some(Value::Bool(b)) => b.to_string(),
                _ => a
                    .get("description")
                    .and_then(Value::as_str)
                    .map(str::to_owned)
                    .or_else(|| {
                        a.get("preview")
                            .and_then(|p| p.get("description"))
                            .and_then(Value::as_str)
                            .map(str::to_owned)
                    })
                    .unwrap_or_else(|| "[object]".into()),
            },
        })
        .collect::<Vec<_>>()
        .join(" ");
    parse_console_text(&joined, level, now_ms)
}

pub fn parse_console_text(joined: &str, level: &str, now_ms: i64) -> Option<LogLine> {
    let trimmed = joined.trim();
    let (tag, text) = if let Some(rest) = trimmed.strip_prefix(TAG) {
        ("0x440", rest.trim_start())
    } else if let Some(rest) = trimmed.strip_prefix(ACCEPT_TAG) {
        ("accept", rest.trim_start())
    } else if let Some(rest) = trimmed.strip_prefix("[ORB FARM]") {
        ("farm", rest.trim_start())
    } else {
        return None;
    };
    if text.is_empty() {
        return None;
    }
    let level = match level {
        "warning" | "warn" => "warn",
        "error" | "assert" => "error",
        _ => "info",
    };
    Some(LogLine {
        at: now_ms,
        level: level.into(),
        tag: tag.into(),
        text: text.to_owned(),
    })
}

/// `Date.parse`-style ISO-8601 reader for `config.expires_at` / `user_status`.
/// Accepts `YYYY-MM-DDTHH:MM:SS[.fff...](Z|±HH:MM)` and returns Unix millis.
pub fn parse_iso8601_ms(input: &str) -> Option<i64> {
    let s = input.trim();
    if s.len() < 19 {
        return None;
    }
    let b = s.as_bytes();
    if b[4] != b'-' || b[7] != b'-' || (b[10] != b'T' && b[10] != b' ') || b[13] != b':' {
        return None;
    }
    if b[16] != b':' {
        return None;
    }
    let num = |range: std::ops::Range<usize>| -> Option<i64> { s.get(range)?.parse().ok() };
    let (year, month, day) = (num(0..4)?, num(5..7)?, num(8..10)?);
    let (hour, minute, second) = (num(11..13)?, num(14..16)?, num(17..19)?);
    if !(1..=12).contains(&month) || !(1..=31).contains(&day) || hour > 23 || minute > 59 {
        return None;
    }
    let mut rest = &s[19..];
    let mut millis = 0i64;
    if let Some(after_dot) = rest.strip_prefix('.') {
        let digits: String = after_dot.chars().take_while(|c| c.is_ascii_digit()).collect();
        if digits.is_empty() {
            return None;
        }
        let mut frac: String = digits.chars().take(3).collect();
        while frac.len() < 3 {
            frac.push('0');
        }
        millis = frac.parse().ok()?;
        rest = &after_dot[digits.len()..];
    }
    let offset_minutes = if rest.is_empty() || rest == "Z" || rest == "z" {
        0
    } else {
        let sign = match rest.as_bytes()[0] {
            b'+' => 1,
            b'-' => -1,
            _ => return None,
        };
        let body = &rest[1..];
        let (h, m) = match body.len() {
            5 if body.as_bytes()[2] == b':' => (&body[0..2], &body[3..5]),
            4 => (&body[0..2], &body[2..4]),
            _ => return None,
        };
        sign * (h.parse::<i64>().ok()? * 60 + m.parse::<i64>().ok()?)
    };
    // Howard Hinnant's days_from_civil.
    let y = if month <= 2 { year - 1 } else { year };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let doy = (153 * (if month > 2 { month - 3 } else { month + 9 }) + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + doe - 719_468;
    let secs = days * 86_400 + hour * 3600 + minute * 60 + second - offset_minutes * 60;
    Some(secs * 1000 + millis)
}

/// A quest as reported by `window.__orbFarmProbe()`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Quest {
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub application: String,
    #[serde(default)]
    pub task: String,
    #[serde(default)]
    pub task_supported: bool,
    #[serde(default)]
    pub needed: f64,
    #[serde(default)]
    pub done: f64,
    #[serde(default)]
    pub enrolled_at: Option<String>,
    #[serde(default)]
    pub completed_at: Option<String>,
    #[serde(default)]
    pub claimed_at: Option<String>,
    #[serde(default)]
    pub expires_at: Option<String>,
    #[serde(default)]
    pub reward: Option<f64>,
    #[serde(default, rename = "rewardType")]
    pub reward_type: String,
    /// Sealed traffic metadata the claim endpoint expects back.
    #[serde(default)]
    pub traffic_sealed: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    Done,
    Ready,
    Active,
    Available,
    Unsupported,
    Expired,
}

impl Status {
    pub fn label(self) -> &'static str {
        match self {
            Self::Done => "DONE",
            Self::Ready => "READY",
            Self::Active => "ACTIVE",
            Self::Available => "AVAILABLE",
            Self::Unsupported => "UNSUPPORTED",
            Self::Expired => "EXPIRED",
        }
    }
}

impl Quest {
    pub fn is_expired(&self, now_ms: i64) -> bool {
        match self.expires_at.as_deref().and_then(parse_iso8601_ms) {
            Some(ms) => ms <= now_ms,
            None => false,
        }
    }

    pub fn status(&self, now_ms: i64) -> Status {
        if self.completed_at.is_some() {
            if self.claimed_at.is_some() {
                Status::Done
            } else {
                Status::Ready
            }
        } else if !self.task_supported {
            Status::Unsupported
        } else if self.is_expired(now_ms) {
            Status::Expired
        } else if self.enrolled_at.is_some() {
            Status::Active
        } else {
            Status::Available
        }
    }

    pub fn fraction(&self) -> f32 {
        if self.completed_at.is_some() {
            return 1.;
        }
        if self.needed <= 0. {
            return 0.;
        }
        (self.done / self.needed).clamp(0., 1.) as f32
    }

    /// Display name falling back to the application, then the raw id.
    pub fn title(&self) -> String {
        let name = self.name.trim();
        if !name.is_empty() && name != self.id {
            return name.to_owned();
        }
        let app = self.application.trim();
        if !app.is_empty() {
            return app.to_owned();
        }
        self.id.clone()
    }

    pub fn task_label(&self) -> String {
        if self.task.is_empty() {
            "UNKNOWN".into()
        } else {
            self.task.clone()
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Summary {
    pub total: usize,
    pub active: usize,
    pub ready: usize,
    pub done: usize,
    pub available: usize,
    pub unsupported: usize,
    pub expired: usize,
    pub orbs_claimable: f64,
    pub orbs_done: f64,
    pub orbs_available: f64,
}

pub fn summarize(quests: &[Quest], now_ms: i64) -> Summary {
    let mut s = Summary {
        total: quests.len(),
        ..Default::default()
    };
    for q in quests {
        let reward = q.reward.unwrap_or(0.).max(0.);
        match q.status(now_ms) {
            Status::Done => {
                s.done += 1;
                s.orbs_done += reward;
            }
            Status::Ready => {
                s.ready += 1;
                s.orbs_claimable += reward;
            }
            Status::Active => s.active += 1,
            Status::Available => {
                s.available += 1;
                s.orbs_available += reward;
            }
            Status::Unsupported => s.unsupported += 1,
            Status::Expired => s.expired += 1,
        }
    }
    s
}

/// Result of one probe round-trip.
#[derive(Clone, Debug, PartialEq)]
pub struct ProbeOutcome {
    pub quests: Vec<Quest>,
    pub via: String,
    pub at: i64,
}

/// Parse the object returned by `window.__orbFarmProbe()`.
/// Errors are returned as `Err(message)`; a rate-limit response becomes a
/// special error carrying the Retry-After in seconds.
#[derive(Debug, PartialEq)]
pub enum ProbeError {
    Message(String),
    RateLimited { retry_after_s: f64 },
}

pub fn parse_probe(value: &Value) -> Result<ProbeOutcome, ProbeError> {
    let ok = value.get("ok").and_then(Value::as_bool).unwrap_or(false);
    if !ok {
        if value.get("rateLimited").and_then(Value::as_bool).unwrap_or(false) {
            return Err(ProbeError::RateLimited {
                retry_after_s: value
                    .get("retryAfter")
                    .and_then(Value::as_f64)
                    .unwrap_or(5.5),
            });
        }
        let message = value
            .get("error")
            .and_then(Value::as_str)
            .unwrap_or("probe returned no data")
            .to_owned();
        return Err(ProbeError::Message(message));
    }
    let quests: Vec<Quest> = value
        .get("quests")
        .cloned()
        .map(serde_json::from_value)
        .transpose()
        .map_err(|e| ProbeError::Message(format!("malformed quest payload: {e}")))?
        .unwrap_or_default();
    Ok(ProbeOutcome {
        quests,
        via: value
            .get("via")
            .and_then(Value::as_str)
            .unwrap_or("unknown")
            .to_owned(),
        at: value.get("at").and_then(Value::as_i64).unwrap_or(0),
    })
}

/// Mirrors `parseRetryAfterMs` in the upstream payload: seconds → millis with a
/// 500 ms guard band, falling back to `fallback_ms` when absent or invalid.
pub fn parse_retry_after_ms(seconds: Option<f64>, fallback_ms: f64) -> f64 {
    match seconds {
        Some(s) if s.is_finite() && s > 0. => (s * 1000.).ceil() + 500.,
        _ => fallback_ms,
    }
}

pub fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

// ---------------------------------------------------------------------------
// Expressions evaluated inside Discord over CDP
// ---------------------------------------------------------------------------

/// Wrap the payload so one evaluation is a full start: guard against a double
/// start, run the payload, and report whether it began.
pub fn start_expression() -> String {
    format!(
        "(() => {{ if (window.__orbFarmRunning) return 'already-running'; window.__orbFarmRunning = true; try {{ {PAYLOAD_JS}\n }} catch (e) {{ window.__orbFarmRunning = false; return 'error: ' + e; }} return 'started'; }})()"
    )
}

pub const STOP_RUNNER_EXPR: &str = "(() => { if (typeof window.stopQuestRunner !== 'function') return 'no-runner'; window.stopQuestRunner(); return 'stopping'; })()";

pub const STOP_PROGRAM_EXPR: &str = "(() => { window.__orbFarmRunning = false; if (typeof window.stopQuestProgram !== 'function') return 'no-program'; window.stopQuestProgram(); return 'stopping-program'; })()";

pub const DIAGNOSE_EXPR: &str = "(() => { if (typeof window.__questRunnerDiagnose !== 'function') return { ok: false, error: 'payload not loaded' }; try { return { ok: true, report: window.__questRunnerDiagnose() }; } catch (e) { return { ok: false, error: String(e) }; } })()";

pub const RUNNING_EXPR: &str = "(() => ({ running: !!window.__orbFarmRunning, payload: typeof window.stopQuestProgram === 'function' }))()";

pub const PROBE_EXPR: &str = "window.__orbFarmProbe()";

/// Make sure the current probe helper exists in the renderer context.
/// Bump `PROBE_VERSION` together with `__orbFarmProbeVersion` in probe.js.
pub const PROBE_VERSION: u32 = 4;

pub fn ensure_probe_expression() -> String {
    format!(
        "(() => {{ if (typeof window.__orbFarmProbe !== 'function' || window.__orbFarmProbeVersion !== {PROBE_VERSION}) {{ {PROBE_JS}\n }} return typeof window.__orbFarmProbe === 'function' && window.__orbFarmProbeVersion === {PROBE_VERSION}; }})()"
    )
}

pub fn claim_expression(id: &str, traffic_sealed: Option<&str>) -> String {
    let id = serde_json::to_string(id).unwrap_or_else(|_| "\"\"".into());
    let sealed = match traffic_sealed {
        Some(s) => serde_json::to_string(s).unwrap_or_else(|_| "null".into()),
        None => "null".into(),
    };
    format!("window.__orbFarmClaim({id}, {sealed})")
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn payload_is_embedded_verbatim_with_public_handles() {
        assert!(PAYLOAD_JS.contains("window.stopQuestRunner ="));
        assert!(PAYLOAD_JS.contains("window.stopQuestProgram ="));
        assert!(PAYLOAD_JS.contains("window.__questRunnerDiagnose ="));
        assert!(PAYLOAD_JS.contains("0x440 quest runner loaded ;d"));
        assert!(PAYLOAD_JS.len() > 30_000);
    }

    #[test]
    fn start_expression_wraps_payload_without_editing_it() {
        let expr = start_expression();
        assert!(expr.contains("window.__orbFarmRunning = true"));
        assert!(expr.contains("0x440 quest runner loaded ;d"));
        assert!(expr.ends_with("})()"));
        assert!(expr.contains("return 'started';"));
    }

    #[test]
    fn console_lines_are_tagged_and_filtered() {
        let args = vec![
            json!({"type": "string", "value": "[0x440]"}),
            json!({"type": "string", "value": "Quest completed: Play X"}),
        ];
        let line = parse_console_args(&args, "log", 1234).unwrap();
        assert_eq!(line.tag, "0x440");
        assert_eq!(line.level, "info");
        assert_eq!(line.text, "Quest completed: Play X");
        assert_eq!(line.at, 1234);

        let args = vec![
            json!({"type": "string", "value": "[AUTO-QUEST-ACCEPT]"}),
            json!({"type": "string", "value": "✓ Accepted: Foo"}),
        ];
        let line = parse_console_args(&args, "log", 1).unwrap();
        assert_eq!(line.tag, "accept");
        assert_eq!(line.text, "✓ Accepted: Foo");

        let args = vec![json!("[0x440]"), json!("Rate limited. Retrying in 5500ms.")];
        assert_eq!(parse_console_args(&args, "warning", 1).unwrap().level, "warn");

        let noise = vec![json!("Some Discord chatter")];
        assert!(parse_console_args(&noise, "log", 1).is_none());
        assert!(parse_console_text("[0x440]   ", "log", 1).is_none());
    }

    #[test]
    fn console_objects_fall_back_to_description() {
        let args = vec![
            json!("[0x440]"),
            json!("Quest runner cycle failed:"),
            json!({"type": "object", "description": "Error: Could not find api"}),
        ];
        let line = parse_console_args(&args, "error", 5).unwrap();
        assert_eq!(line.level, "error");
        assert_eq!(line.text, "Quest runner cycle failed: Error: Could not find api");
    }

    #[test]
    fn iso_timestamps_match_date_parse() {
        assert_eq!(parse_iso8601_ms("1970-01-01T00:00:00Z"), Some(0));
        assert_eq!(parse_iso8601_ms("2026-12-27T12:00:00Z"), Some(1_798_372_800_000));
        assert_eq!(
            parse_iso8601_ms("2026-12-27T12:00:00.250000+00:00"),
            Some(1_798_372_800_250)
        );
        assert_eq!(
            parse_iso8601_ms("2026-12-27T20:00:00+08:00"),
            Some(1_798_372_800_000)
        );
        assert_eq!(parse_iso8601_ms(""), None);
        assert_eq!(parse_iso8601_ms("not a date"), None);
    }

    fn quest(v: Value) -> Quest {
        serde_json::from_value(v).unwrap()
    }

    #[test]
    fn status_follows_enrolment_completion_and_expiry() {
        let now = 1_798_372_800_000; // 2026-12-27T12:00:00Z
        let future = "2027-01-10T00:00:00+00:00";
        let past = "2026-12-01T00:00:00+00:00";

        let available = quest(json!({"id":"a","task":"WATCH_VIDEO","taskSupported":true,"needed":60,"expiresAt":future}));
        assert_eq!(available.status(now), Status::Available);

        let active = quest(json!({"id":"b","task":"WATCH_VIDEO","taskSupported":true,"needed":60,"enrolledAt":"2026-12-27T11:00:00Z","expiresAt":future,"done":30}));
        assert_eq!(active.status(now), Status::Active);
        assert!((active.fraction() - 0.5).abs() < 1e-6);

        let ready = quest(json!({"id":"c","task":"PLAY_ON_DESKTOP","taskSupported":true,"needed":60,"enrolledAt":"2026-12-27T11:00:00Z","completedAt":"2026-12-27T11:30:00Z","expiresAt":future}));
        assert_eq!(ready.status(now), Status::Ready);
        assert_eq!(ready.fraction(), 1.0);

        let done = quest(json!({"id":"d","task":"PLAY_ON_DESKTOP","taskSupported":true,"needed":60,"enrolledAt":"2026-12-27T11:00:00Z","completedAt":"2026-12-27T11:30:00Z","claimedAt":"2026-12-27T11:31:00Z","expiresAt":future}));
        assert_eq!(done.status(now), Status::Done);

        let unsupported = quest(json!({"id":"e","task":"ACHIEVEMENT_IN_ACTIVITY","taskSupported":false,"needed":1,"enrolledAt":"2026-12-27T11:00:00Z","expiresAt":future}));
        assert_eq!(unsupported.status(now), Status::Unsupported);

        let expired = quest(json!({"id":"f","task":"WATCH_VIDEO","taskSupported":true,"needed":60,"enrolledAt":"2026-11-30T11:00:00Z","expiresAt":past}));
        assert_eq!(expired.status(now), Status::Expired);
    }

    #[test]
    fn summary_counts_orb_rewards_by_state() {
        let now = 1_798_372_800_000;
        let future = "2027-01-10T00:00:00+00:00";
        let quests = vec![
            quest(json!({"id":"1","name":"A","task":"WATCH_VIDEO","taskSupported":true,"needed":60,"done":10,"enrolledAt":"2026-12-27T11:00:00Z","expiresAt":future,"reward":5})),
            quest(json!({"id":"2","name":"B","task":"WATCH_VIDEO","taskSupported":true,"needed":60,"enrolledAt":"2026-12-27T11:00:00Z","completedAt":"2026-12-27T11:30:00Z","expiresAt":future,"reward":15})),
            quest(json!({"id":"3","name":"C","task":"PLAY_ACTIVITY","taskSupported":true,"needed":60,"enrolledAt":"2026-12-27T11:00:00Z","completedAt":"2026-12-27T11:30:00Z","claimedAt":"2026-12-27T11:31:00Z","expiresAt":future,"reward":10})),
            quest(json!({"id":"4","name":"D","task":"WATCH_VIDEO","taskSupported":true,"needed":60,"expiresAt":future,"reward":5})),
            quest(json!({"id":"5","name":"E","task":"PLAY_ON_XBOX","taskSupported":false,"needed":60,"expiresAt":future,"reward":5})),
        ];
        let s = summarize(&quests, now);
        assert_eq!(s.total, 5);
        assert_eq!(s.active, 1);
        assert_eq!(s.ready, 1);
        assert_eq!(s.done, 1);
        assert_eq!(s.available, 1);
        assert_eq!(s.unsupported, 1);
        assert_eq!(s.orbs_claimable, 15.);
        assert_eq!(s.orbs_done, 10.);
        assert_eq!(s.orbs_available, 5.);
    }

    #[test]
    fn probe_payload_parses_into_quests() {
        let value = json!({
            "ok": true, "via": "fingerprint", "at": 1_798_372_800_000i64,
            "quests": [{
                "id": "123", "name": "Play a game for 15 min", "application": "Game",
                "task": "PLAY_ON_DESKTOP", "taskSupported": true, "needed": 900, "done": 60,
                "enrolledAt": "2026-12-27T11:00:00Z", "completedAt": null, "claimedAt": null,
                "expiresAt": "2027-01-10T00:00:00+00:00", "reward": 5, "rewardType": "ORB"
            }]
        });
        let out = parse_probe(&value).unwrap();
        assert_eq!(out.via, "fingerprint");
        assert_eq!(out.quests.len(), 1);
        assert_eq!(out.quests[0].title(), "Play a game for 15 min");
        assert_eq!(out.quests[0].status(1_798_372_800_000), Status::Active);

        let limited = parse_probe(&json!({"ok": false, "rateLimited": true, "retryAfter": 4.0}));
        assert_eq!(limited, Err(ProbeError::RateLimited { retry_after_s: 4.0 }));

        let failed = parse_probe(&json!({"ok": false, "error": "Discord REST client not found in webpack"}));
        assert!(matches!(failed, Err(ProbeError::Message(m)) if m.contains("webpack")));
    }

    #[test]
    fn retry_after_matches_upstream_math() {
        assert_eq!(parse_retry_after_ms(Some(2.0), 60_000.), 2500.);
        assert_eq!(parse_retry_after_ms(Some(0.0), 5000.), 5000.);
        assert_eq!(parse_retry_after_ms(Some(f64::NAN), 5000.), 5000.);
        assert_eq!(parse_retry_after_ms(None, 5000.), 5000.);
    }
}

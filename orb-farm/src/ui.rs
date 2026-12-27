//! ORB FARM dashboard - RIBBON visual language (light lilac canvas, Space
//! Grotesk, painter-drawn cards, single mint/pink/lavender accent set).

use crate::app::Bridge;
use crate::cdp::{Cmd, Event, Link};
use crate::ledger::Ledger;
use crate::payload::{self, LogLine, Quest, Status, Summary};
use egui::{
    Align2, Color32 as C, Context, FontId, Id, Pos2, Rect, Sense, Stroke, StrokeKind, Ui, Vec2,
    vec2, pos2,
};
use std::collections::{HashMap, VecDeque};
use std::time::Duration;

const BASE: C = C::from_rgb(249, 246, 249);
const RAIL: C = C::from_rgb(244, 237, 245);
const PANEL: C = C::from_rgb(255, 253, 255);
const BORDER: C = C::from_rgb(227, 214, 230);
const TXT: C = C::from_rgb(41, 29, 54);
const SUB: C = C::from_rgb(100, 83, 116);
const PINK: C = C::from_rgb(159, 42, 107);
const MINT: C = C::from_rgb(19, 111, 84);
const LAV: C = C::from_rgb(98, 72, 161);
const GOLD: C = C::from_rgb(143, 80, 25);
const SILVER: C = C::from_rgb(115, 105, 130);
const NOTICE_SECONDS: f64 = 5.0;

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Page {
    Farm,
    Quests,
    Console,
    Setup,
    Payload,
}

impl Page {
    fn name(self) -> &'static str {
        match self {
            Self::Farm => "Farm",
            Self::Quests => "Quests",
            Self::Console => "Console",
            Self::Setup => "Setup",
            Self::Payload => "Payload",
        }
    }
    fn icon(self) -> &'static [u8] {
        match self {
            Self::Farm => include_bytes!("../assets/nav-home.png"),
            Self::Quests => include_bytes!("../assets/nav-story.png"),
            Self::Console => include_bytes!("../assets/nav-activity.png"),
            Self::Setup => include_bytes!("../assets/nav-settings.png"),
            Self::Payload => include_bytes!("../assets/nav-services.png"),
        }
    }
    const ALL: [Page; 5] = [Page::Farm, Page::Quests, Page::Console, Page::Setup, Page::Payload];
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Filter {
    All,
    Live,
    Ready,
    Done,
    Expired,
}

impl Filter {
    fn name(self) -> &'static str {
        match self {
            Self::All => "All",
            Self::Live => "Live",
            Self::Ready => "Ready",
            Self::Done => "Done",
            Self::Expired => "Expired",
        }
    }
    fn matches(self, status: Status) -> bool {
        match self {
            Self::All => !matches!(status, Status::Expired),
            Self::Live => matches!(status, Status::Active | Status::Available),
            Self::Ready => status == Status::Ready,
            Self::Done => status == Status::Done,
            Self::Expired => status == Status::Expired,
        }
    }
    const ALL: [Filter; 5] = [Filter::All, Filter::Live, Filter::Ready, Filter::Done, Filter::Expired];
}

const RIBBON_LIMIT: usize = 8;

fn status_rank(s: Status) -> u8 {
    match s {
        Status::Ready => 0,
        Status::Active => 1,
        Status::Available => 2,
        Status::Unsupported => 3,
        Status::Done => 4,
        Status::Expired => 5,
    }
}

// ---------------------------------------------------------------------------
// painter helpers (RIBBON conventions)
// ---------------------------------------------------------------------------

fn col(x: u8, y: u8, z: u8) -> C {
    C::from_rgb(x, y, z)
}
fn alpha(c: C, a: u8) -> C {
    C::from_rgba_unmultiplied(c.r(), c.g(), c.b(), a)
}
fn rr(x: f32, y: f32, w: f32, h: f32) -> Rect {
    Rect::from_min_size(pos2(x, y), vec2(w.max(0.), h.max(0.)))
}
fn txt(p: &egui::Painter, at: Pos2, s: &str, size: f32, c: C) {
    p.text(at, Align2::LEFT_TOP, s, FontId::proportional(size), c);
}
fn mono(p: &egui::Painter, at: Pos2, s: &str, size: f32, c: C) {
    p.text(at, Align2::LEFT_TOP, s, FontId::monospace(size), c);
}
fn right_mono(p: &egui::Painter, at: Pos2, s: &str, size: f32, c: C) {
    p.text(at, Align2::RIGHT_TOP, s, FontId::monospace(size), c);
}
fn bounded(p: &egui::Painter, r: Rect, s: &str, size: f32, c: C) {
    txt(&p.with_clip_rect(r), r.min, s, size, c);
}
fn panel(p: &egui::Painter, r: Rect, bg: C) {
    p.rect(r, 14., bg, Stroke::new(1_f32, BORDER), StrokeKind::Inside);
}
fn dot(p: &egui::Painter, at: Pos2, c: C) {
    p.circle_filled(at, 7., alpha(c, 28));
    p.circle_filled(at, 3., c);
}
fn rounded_gradient(p: &egui::Painter, r: Rect, t: [C; 4]) {
    let mut mesh = egui::Mesh::default();
    let radius = 13.;
    let inner = r.shrink(radius);
    let corners = [inner.left_top(), inner.right_top(), inner.right_bottom(), inner.left_bottom()];
    for (i, corner) in corners.into_iter().enumerate() {
        for step in 0..=8 {
            let angle = (i as f32 + 2. + step as f32 / 8.) * std::f32::consts::FRAC_PI_2;
            mesh.colored_vertex(corner + Vec2::angled(angle) * radius, t[i]);
        }
    }
    for i in 2..mesh.vertices.len() as u32 {
        mesh.add_triangle(0, i - 1, i);
    }
    p.add(egui::Shape::mesh(mesh));
}

fn button(
    ui: &mut Ui,
    r: Rect,
    id: impl std::hash::Hash,
    label: &str,
    active: bool,
    tint: C,
    enabled: bool,
) -> egui::Response {
    let res = ui.interact(r, ui.id().with(id), Sense::click());
    res.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, enabled, label));
    let h = ui.ctx().animate_bool_with_time(res.id.with("hover"), res.hovered() && enabled, 0.16);
    let p = ui.painter();
    if active || h > 0.01 {
        p.rect_filled(r, 8., alpha(tint, (if active { 35. } else { 22. * h }) as u8));
    }
    p.text(
        r.center(),
        Align2::CENTER_CENTER,
        label,
        FontId::proportional(13.),
        if !enabled {
            alpha(SUB, 120)
        } else if active || res.hovered() {
            tint
        } else {
            SUB
        },
    );
    if res.hovered() && enabled {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    if res.clicked() && enabled {
        res
    } else {
        // swallow clicks when disabled
        res
    }
}

/// Filled primary action (mint/pink) with dark-on-accent or white-on-accent text.
fn cta(ui: &mut Ui, r: Rect, id: impl std::hash::Hash, label: &str, tint: C, enabled: bool) -> bool {
    let res = ui.interact(r, ui.id().with(id), Sense::click());
    res.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, enabled, label));
    let h = ui.ctx().animate_bool_with_time(res.id.with("hover"), res.hovered() && enabled, 0.16);
    let p = ui.painter();
    let fill = if !enabled {
        col(226, 213, 231)
    } else {
        alpha(tint, (200. + 40. * h) as u8)
    };
    p.rect_filled(r, 9., fill);
    p.text(
        r.center(),
        Align2::CENTER_CENTER,
        label,
        FontId::proportional(13.),
        if enabled { col(255, 252, 255) } else { col(128, 112, 140) },
    );
    if res.hovered() && enabled {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    res.clicked() && enabled
}

fn chip(p: &egui::Painter, at: Pos2, label: &str, ink: C) -> f32 {
    let w = label.chars().count() as f32 * 7.4 + 14.;
    let r = rr(at.x, at.y, w, 18.);
    p.rect_filled(r, 9., alpha(ink, 24));
    p.text(r.center(), Align2::CENTER_CENTER, label, FontId::monospace(9.5), ink);
    w
}

fn shorten(s: &str, max: usize) -> String {
    if s.chars().count() > max {
        let cut: String = s.chars().take(max.saturating_sub(1)).collect();
        cut.trim_end().to_owned() + "…"
    } else {
        s.to_owned()
    }
}

/// Word-aware truncation for titles: never cuts a word in half when a space
/// is available before `max`.
fn shorten_words(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        return s.to_owned();
    }
    let cut: String = s.chars().take(max.saturating_sub(1)).collect();
    match cut.rfind(' ') {
        Some(i) if i >= max / 3 => cut[..i].trim_end().to_owned() + "…",
        _ => cut.trim_end().to_owned() + "…",
    }
}

/// Compact duration: "45s", "7m", "1m 30s", "1h 05m".
fn fmt_secs_compact(v: f64) -> String {
    let s = v.max(0.).round() as i64;
    if s >= 3600 {
        format!("{}h {:02}m", s / 3600, (s % 3600) / 60)
    } else if s >= 60 {
        if s % 60 == 0 {
            format!("{}m", s / 60)
        } else {
            format!("{}m{:02}s", s / 60, s % 60)
        }
    } else {
        format!("{s}s")
    }
}

/// Word-wrapped text that stays inside `r`.
fn wrapped(p: &egui::Painter, r: Rect, s: &str, size: f32, c: C) {
    let galley = p.layout(s.to_owned(), FontId::proportional(size), c, r.width().max(1.));
    p.galley(r.min, galley, c);
}

fn status_ink(s: Status) -> C {
    match s {
        Status::Done => MINT,
        Status::Ready => GOLD,
        Status::Active => LAV,
        Status::Available => PINK,
        Status::Unsupported | Status::Expired => SILVER,
    }
}

fn link_ink(link: &Link) -> C {
    match link {
        Link::Connected { .. } => MINT,
        Link::NoPort | Link::NoPage => GOLD,
        Link::NoDiscord => PINK,
    }
}

fn link_label(link: &Link) -> String {
    match link {
        Link::Connected { .. } => "Discord linked".into(),
        Link::NoPort => "Port closed".into(),
        Link::NoPage => "No Discord page".into(),
        Link::NoDiscord => "Discord offline".into(),
    }
}

fn clock_hms(ms: i64) -> String {
    let s = ms.div_euclid(1000).rem_euclid(86_400);
    format!("{:02}:{:02}:{:02}", s / 3600, (s % 3600) / 60, s % 60)
}

fn fmt_remaining(expires_at: Option<&str>, now_ms: i64) -> String {
    let Some(ms) = expires_at.and_then(payload::parse_iso8601_ms) else {
        return "no expiry".into();
    };
    let left = ms - now_ms;
    if left <= 0 {
        return "expired".into();
    }
    let mins = left / 60_000;
    let (d, h, m) = (mins / 1440, (mins % 1440) / 60, mins % 60);
    if d > 0 {
        format!("{d}d {h}h left")
    } else if h > 0 {
        format!("{h}h {m}m left")
    } else {
        format!("{m}m left")
    }
}

fn fmt_secs(v: f64) -> String {
    let s = v.max(0.).round() as i64;
    if s >= 60 {
        format!("{}m {:02}s", s / 60, s % 60)
    } else {
        format!("{s}s")
    }
}

fn orbs_label(v: f64) -> String {
    if v.fract() == 0. {
        format!("{:.0}", v)
    } else {
        format!("{v:.1}")
    }
}

// ---------------------------------------------------------------------------
// Dashboard
// ---------------------------------------------------------------------------

pub struct Dashboard {
    bridge: Option<Bridge>,
    port: u16,
    demo: bool,
    initialized: bool,
    page: Page,
    link: Link,
    logs: VecDeque<LogLine>,
    quests: Vec<Quest>,
    report_at: Option<i64>,
    probe_via: String,
    probe_error: Option<String>,
    program_on: bool,
    activity: String,
    cooldown_until: Option<f64>,
    ledger: Ledger,
    ledger_dirty: bool,
    selected: Option<String>,
    filter: Filter,
    query: String,
    confirm_restart: Option<String>,
    notice: Option<(String, f64)>,
    motion: bool,
    marked: Option<TextureHandle>,
    nav_icons: HashMap<Page, TextureHandle>,
    discord_exe: Option<String>,
    discord_running: bool,
    port_open: bool,
    info_at: f64,
    orbs_history: VecDeque<f32>,
    scene: usize,
}

type TextureHandle = egui::TextureHandle;

impl Dashboard {
    fn new(bridge: Option<Bridge>, port: u16) -> Self {
        Self {
            bridge,
            port,
            demo: false,
            initialized: false,
            page: Page::Farm,
            link: Link::NoDiscord,
            logs: VecDeque::new(),
            quests: Vec::new(),
            report_at: None,
            probe_via: String::new(),
            probe_error: None,
            program_on: false,
            activity: "Idle - connect to Discord, then start the farm".into(),
            cooldown_until: None,
            ledger: Ledger::default(),
            ledger_dirty: false,
            selected: None,
            filter: Filter::All,
            query: String::new(),
            confirm_restart: None,
            notice: None,
            motion: true,
            marked: None,
            nav_icons: HashMap::new(),
            discord_exe: None,
            discord_running: false,
            port_open: false,
            info_at: f64::NEG_INFINITY,
            orbs_history: VecDeque::with_capacity(48),
            scene: 0,
        }
    }

    pub fn live(bridge: Bridge, port: u16) -> Self {
        let mut d = Self::new(Some(bridge), port);
        d.ledger = Ledger::load();
        d
    }

    /// Fixture data so the UI can be captured and inspected without Discord.
    pub fn demo() -> Self {
        let mut d = Self::new(None, 9222);
        d.demo = true;
        d.link = Link::Connected {
            title: "Discord".into(),
            url: "https://discord.com/channels/@me".into(),
        };
        d.discord_exe =
            Some("C:\\Users\\demo\\AppData\\Local\\Discord\\app-1.0.9275\\Discord.exe".into());
        d.discord_running = true;
        d.port_open = true;
        let now = payload::now_ms();
        let iso = |plus_ms: i64| -> String {
            let ms = now + plus_ms;
            let secs = ms.div_euclid(1000);
            let days = secs.div_euclid(86_400);
            let rem = secs.rem_euclid(86_400);
            // civil_from_days
            let z = days + 719_468;
            let era = z.div_euclid(146_097);
            let doe = z - era * 146_097;
            let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
            let y = yoe + era * 400;
            let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
            let mp = (5 * doy + 2) / 153;
            let day = doy - (153 * mp + 2) / 5 + 1;
            let month = if mp < 10 { mp + 3 } else { mp - 9 };
            let year = if month <= 2 { y + 1 } else { y };
            format!(
                "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}Z",
                rem / 3600,
                (rem % 3600) / 60,
                rem % 60
            )
        };
        d.quests = vec![
            Quest {
                id: "1200000000000001".into(),
                name: "Play a game for 15 minutes".into(),
                application: "Ribbon Riff".into(),
                task: "PLAY_ON_DESKTOP".into(),
                task_supported: true,
                needed: 900.,
                done: 420.,
                enrolled_at: Some(iso(-3_600_000)),
                completed_at: None,
                claimed_at: None,
                expires_at: Some(iso(4 * 86_400_000 + 7 * 3_600_000)),
                reward: Some(15.),
                reward_type: "ORB".into(),
                traffic_sealed: None,
            },
            Quest {
                id: "1200000000000002".into(),
                name: "Watch a video".into(),
                application: "Ribbon Ripper".into(),
                task: "WATCH_VIDEO".into(),
                task_supported: true,
                needed: 60.,
                done: 60.,
                enrolled_at: Some(iso(-7_200_000)),
                completed_at: Some(iso(-600_000)),
                claimed_at: None,
                expires_at: Some(iso(2 * 86_400_000)),
                reward: Some(5.),
                reward_type: "ORB".into(),
                traffic_sealed: None,
            },
            Quest {
                id: "1200000000000003".into(),
                name: "Stream a window for 15 minutes".into(),
                application: "RibbonInk".into(),
                task: "STREAM_ON_DESKTOP".into(),
                task_supported: true,
                needed: 900.,
                done: 900.,
                enrolled_at: Some(iso(-20_000_000)),
                completed_at: Some(iso(-18_000_000)),
                claimed_at: Some(iso(-17_900_000)),
                expires_at: Some(iso(86_400_000)),
                reward: Some(10.),
                reward_type: "ORB".into(),
                traffic_sealed: None,
            },
            Quest {
                id: "1200000000000004".into(),
                name: "Try an activity for 5 minutes".into(),
                application: "Orb Garden".into(),
                task: "PLAY_ACTIVITY".into(),
                task_supported: true,
                needed: 300.,
                done: 0.,
                enrolled_at: None,
                completed_at: None,
                claimed_at: None,
                expires_at: Some(iso(6 * 86_400_000)),
                reward: Some(5.),
                reward_type: "ORB".into(),
                traffic_sealed: None,
            },
            Quest {
                id: "1200000000000005".into(),
                name: "Unlock an achievement in an activity".into(),
                application: "Orb Garden".into(),
                task: "ACHIEVEMENT_IN_ACTIVITY".into(),
                task_supported: false,
                needed: 1.,
                done: 0.,
                enrolled_at: Some(iso(-86_400_000)),
                completed_at: None,
                claimed_at: None,
                expires_at: Some(iso(3 * 86_400_000)),
                reward: Some(20.),
                reward_type: "ORB".into(),
                traffic_sealed: None,
            },
        ];
        d.ledger = Ledger::default();
        d.ledger.counted.insert("1200000000000003".into(), 10.);
        d.ledger.orbs = 10.;
        d.ledger.completed = 1;
        d.ledger.observe(&d.quests);
        d.report_at = Some(now);
        d.probe_via = "fingerprint".into();
        d.program_on = true;
        d.activity = "Play a game for 15 minutes (PLAY_ON_DESKTOP)".into();
        let base = now - 61_000;
        for (i, (level, tag, text)) in [
            ("info", "farm", "connected to Discord - probe armed"),
            ("info", "accept", "✓ Accepted: Play a game for 15 minutes"),
            ("info", "0x440", "0x440 quest runner loaded ;d"),
            ("info", "0x440", "Starting quest: Play a game for 15 minutes (PLAY_ON_DESKTOP)"),
            ("info", "0x440", "Spoofed game to Ribbon Riff. Wait 8 more minutes."),
            ("info", "0x440", "Quest progress: 420/900"),
            ("info", "farm", "Quest completed: Watch a video - banked +5 orbs"),
            ("info", "farm", "Quest completed: Stream a window for 15 minutes - banked +10 orbs"),
            ("warn", "0x440", "Skipping known unsupported quest: 1200000000000005 Unlock an achievement in an activity"),
        ]
        .into_iter()
        .enumerate()
        {
            d.logs.push_back(LogLine {
                at: base + i as i64 * 6_000,
                level: level.into(),
                tag: tag.into(),
                text: text.into(),
            });
        }
        d.orbs_history = [0.04, 0.08, 0.1, 0.16, 0.18, 0.25, 0.3, 0.42, 0.48, 0.6, 0.72, 0.86, 1.0]
            .into_iter()
            .collect();
        d
    }

    /// Capture scenes: 0 farm, 1 quests (with drawer), 2 console, 3 setup,
    /// 4 payload, 5 confirm modal.
    pub fn set_scene(&mut self, scene: usize) {
        self.scene = scene;
        self.confirm_restart = None;
        self.selected = None;
        self.page = match scene {
            1 | 5 => Page::Farm,
            2 => Page::Console,
            3 => Page::Setup,
            4 => Page::Payload,
            _ => Page::Farm,
        };
        if scene == 1 {
            self.page = Page::Quests;
            self.selected = Some("1200000000000002".into());
        }
        if scene == 5 {
            self.page = Page::Setup;
            self.confirm_restart = Some(
                "Discord will be closed and reopened with --remote-debugging-port=9222. An active call or upload is interrupted."
                    .into(),
            );
        }
    }

    fn send(&self, cmd: Cmd) {
        if let Some(b) = &self.bridge {
            b.send(cmd);
        } else {
            // demo mode: nothing to talk to
        }
    }

    fn notify(&mut self, text: impl Into<String>, now: f64) {
        self.notice = Some((text.into(), now));
    }

    fn ingest(&mut self, event: Event, now: f64) {
        match event {
            Event::Link(link) => {
                if let Link::Connected { .. } = &link {
                    self.probe_error = None;
                    self.activity = "Connected - probing quests".into();
                } else {
                    if self.program_on {
                        self.activity = "Link lost - waiting for Discord".into();
                    }
                    self.probe_error = None;
                }
                if !matches!(link, Link::Connected { .. }) {
                    self.program_on = false;
                }
                self.link = link;
            }
            Event::Log(line) => {
                self.absorb_log(&line, now);
                self.logs.push_back(line);
                while self.logs.len() > 600 {
                    self.logs.pop_front();
                }
            }
            Event::Quests(outcome) => {
                self.probe_error = None;
                self.report_at = Some(outcome.at);
                self.probe_via = outcome.via;
                for ev in self.ledger.observe(&outcome.quests) {
                    self.ledger_dirty = true;
                    let text = if ev.reward > 0. {
                        format!("Quest completed: {} - banked +{} orbs", ev.name, orbs_label(ev.reward))
                    } else {
                        format!("Quest completed: {} (no reward amount reported)", ev.name)
                    };
                    self.notify(text.clone(), now);
                    self.logs.push_back(LogLine {
                        at: payload::now_ms(),
                        level: "info".into(),
                        tag: "farm".into(),
                        text,
                    });
                }
                self.quests = outcome.quests;
                let s = payload::summarize(&self.quests, payload::now_ms());
                let ratio = if s.total > 0 {
                    (s.done as f32 + s.ready as f32) / s.total as f32
                } else {
                    0.
                };
                self.orbs_history.push_back(ratio);
                while self.orbs_history.len() > 48 {
                    self.orbs_history.pop_front();
                }
            }
            Event::ProbeError(message) => {
                self.probe_error = Some(message);
            }
            Event::Notice(message) => {
                self.notify(message.clone(), now);
                if message.starts_with("Farm started") {
                    self.program_on = true;
                    self.activity = "Starting payload…".into();
                } else if message.starts_with("Program stop") || message.starts_with("Stop requested") {
                    self.program_on = false;
                    self.active_label_from_stop(&message);
                } else if message.starts_with("Relaunched") || message.starts_with("Launched") {
                    self.activity = "Starting Discord with the farm port…".into();
                }
            }
        }
    }

    fn active_label_from_stop(&mut self, message: &str) {
        self.activity = if message.starts_with("Program stop") {
            "Stopped by you".into()
        } else {
            "Stopping after the current loop…".into()
        };
    }

    fn absorb_log(&mut self, line: &LogLine, now: f64) {
        if line.tag != "0x440" && line.tag != "farm" && line.tag != "accept" {
            return;
        }
        let t = line.text.as_str();
        if t == "0x440 quest runner loaded ;d" {
            self.program_on = true;
            self.activity = "Enrolling available quests…".into();
        } else if t == "upstream payload is already running in this window" {
            self.program_on = true;
            self.activity = "Runner already active in Discord".into();
        } else if let Some(rest) = t.strip_prefix("Accepting: ") {
            self.activity = format!("Enrolling {rest}");
        } else if let Some(rest) = t.strip_prefix("✓ Accepted: ") {
            self.activity = format!("Enrolled {rest}");
        } else if t == "No unaccepted available quests found." {
            self.activity = "No new quests to enroll".into();
        } else if t == "Quest runner started." {
            self.program_on = true;
            self.activity = "Runner active".into();
        } else if t == "No supported accepted active quests remaining." {
            self.activity = "Queue clear - waiting for next cycle".into();
        } else if let Some(rest) = t.strip_prefix("Starting quest: ") {
            self.activity = format!("Driving {rest}");
        } else if t.starts_with("Quest progress: ") {
            self.activity = format!("Progress {}", t.trim_start_matches("Quest progress: "));
        } else if let Some(rest) = t.strip_prefix("Quest completed: ") {
            self.activity = format!("Completed {rest} - picking next quest");
        } else if let Some(rest) = t.strip_prefix("Spoofing") .or_else(|| t.strip_prefix("Spoofed game to ")) {
            self.activity = format!("Spoofed {rest}");
        } else if t.starts_with("Cycle stopped; restarting in ") {
            let secs: f64 = t
                .trim_start_matches("Cycle stopped; restarting in ")
                .split_whitespace()
                .next()
                .and_then(|s| s.parse().ok())
                .unwrap_or(60.);
            self.cooldown_until = Some(now + secs);
            self.activity = "Cooling down before next cycle".into();
        } else if t == "Program stop requested." {
            self.program_on = false;
            self.cooldown_until = None;
            self.activity = "Stopped by you".into();
        } else if t.starts_with("Quest runner failed:") {
            self.program_on = false;
            self.activity = "Payload failed - see Console".into();
        } else if t.starts_with("Quest completed:") && line.tag == "farm" {
            // ledger line already formatted
        }
    }

    fn sync(&mut self, now: f64) {
        if let Some(bridge) = &self.bridge {
            let events = bridge.drain();
            for ev in events {
                self.ingest(ev, now);
            }
            if self.ledger_dirty {
                let _ = self.ledger.save();
                self.ledger_dirty = false;
            }
        }
        if self.demo {
            return;
        }
        if now - self.info_at > 2.5 || self.info_at < 0. {
            self.info_at = now;
            self.discord_running = crate::discord::discord_running();
            self.port_open = crate::discord::port_listening(self.port);
            self.discord_exe = crate::discord::find_exe().map(|p| p.display().to_string());
        }
    }

    pub fn render(&mut self, ctx: &Context) {
        if !self.initialized {
            let mut fonts = egui::FontDefinitions::default();
            fonts.font_data.insert(
                "jcc-display".into(),
                std::sync::Arc::new(egui::FontData::from_static(include_bytes!(
                    "../assets/SpaceGrotesk.ttf"
                ))),
            );
            fonts
                .families
                .entry(egui::FontFamily::Proportional)
                .or_default()
                .insert(0, "jcc-display".into());
            fonts
                .families
                .entry(egui::FontFamily::Monospace)
                .or_default()
                .push("jcc-display".into());
            ctx.set_fonts(fonts);
            let mut style = (*ctx.style()).clone();
            style.visuals = egui::Visuals::light();
            style.visuals.override_text_color = Some(TXT);
            style.visuals.extreme_bg_color = col(255, 253, 255);
            style.visuals.panel_fill = BASE;
            style.visuals.widgets.inactive.bg_stroke = Stroke::new(1_f32, BORDER);
            style.visuals.widgets.hovered.bg_stroke = Stroke::new(1_f32, LAV);
            style.spacing.item_spacing = vec2(10., 10.);
            ctx.set_style(style);
            self.initialized = true;
        }
        let now = ctx.input(|i| i.time);
        self.sync(now);
        if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.selected = None;
            self.confirm_restart = None;
        }
        egui::CentralPanel::default()
            .frame(egui::Frame::NONE.fill(BASE))
            .show(ctx, |ui| {
                let screen = ui.max_rect();
                let narrow = screen.width() < 1060.;
                let sw = if narrow { 164. } else { 214. };
                let margin = if narrow { 22. } else { 35. };
                let main = rr(
                    screen.left() + sw + margin,
                    screen.top() + 27.,
                    screen.width() - sw - margin * 2.,
                    screen.height() - 51.,
                );
                self.rail(ui, screen, sw);
                self.header(ui, main, now);
                let area = rr(main.left(), main.top() + 76., main.width(), main.height() - 96.);
                let show_detail =
                    self.selected.is_some() && matches!(self.page, Page::Farm | Page::Quests);
                let iw = if narrow { 272. } else { 320. };
                let reserve = if show_detail && !narrow { iw + 16. } else { 0. };
                let content = rr(area.left(), area.top(), area.width() - reserve, area.height());
                ui.scope_builder(egui::UiBuilder::new().max_rect(content), |u| {
                    u.set_clip_rect(content);
                    egui::ScrollArea::vertical()
                        .id_salt(("page", self.page))
                        .auto_shrink([false, false])
                        .max_height(content.height())
                        .show(u, |body| {
                            let width = content.width() - 1.;
                            match self.page {
                                Page::Farm => self.farm_page(body, width, now),
                                Page::Quests => self.quests_page(body, width, now),
                                Page::Console => self.console_page(body, width, now),
                                Page::Setup => self.setup_page(body, width, now),
                                Page::Payload => self.payload_page(body, width, now),
                            }
                        });
                });
                if show_detail {
                    let x = area.right() - iw;
                    self.drawer(ui, rr(x, area.top(), iw, area.height()), now);
                }
                if let Some((text, when)) = &self.notice {
                    let remaining = NOTICE_SECONDS - (now - *when).max(0.);
                    if remaining > 0. {
                        let p = ui.painter();
                        let rect = rr(main.right() - 392., screen.bottom() - 66., 392., 41.);
                        panel(p, rect, col(252, 236, 246));
                        bounded(p, rect.shrink(11.), &shorten(text, 58), 13., TXT);
                        ctx.request_repaint_after(Duration::from_secs_f64(remaining));
                    }
                }
            });
        if self.confirm_restart.is_some() {
            let mut decision: Option<bool> = None;
            egui::Window::new("Relaunch Discord")
                .collapsible(false)
                .resizable(false)
                .anchor(Align2::CENTER_CENTER, vec2(0., 0.))
                .show(ctx, |ui| {
                    ui.set_max_width(380.);
                    if let Some(msg) = &self.confirm_restart {
                        ui.label(msg);
                    }
                    ui.add_space(8.);
                    ui.horizontal(|ui| {
                        if ui.button("Cancel").clicked() {
                            decision = Some(false);
                        }
                        if ui.button("Restart Discord").clicked() {
                            decision = Some(true);
                        }
                    });
                });
            if let Some(ok) = decision {
                self.confirm_restart = None;
                if ok {
                    if self.discord_running || self.port_open {
                        self.send(Cmd::RelaunchDiscord);
                        self.activity = "Relaunching Discord with the farm port…".into();
                    } else {
                        self.send(Cmd::LaunchDiscord);
                        self.activity = "Launching Discord with the farm port…".into();
                    }
                    self.notify("Discord is restarting with the farm port", now);
                }
            }
        }
        if self.motion && matches!(self.page, Page::Farm) {
            ctx.request_repaint_after(Duration::from_millis(80));
        }
    }

    fn rail(&mut self, ui: &mut Ui, r: Rect, w: f32) {
        let p = ui.painter().clone();
        let area = rr(r.left(), r.top(), w, r.height());
        p.rect_filled(area, 0., RAIL);
        p.line_segment([area.right_top(), area.right_bottom()], Stroke::new(1_f32, BORDER));
        let x = area.left() + 19.;
        let y = area.top() + 27.;
        let mark = rr(x, y, 40., 40.);
        let logo = self.marked.get_or_insert_with(|| {
            ui.ctx().load_texture(
                "ribbon-fold",
                egui::ColorImage::from(crate::brand::icon()),
                egui::TextureOptions::LINEAR,
            )
        });
        p.image(logo.id(), mark.expand(2.), rr(0., 0., 1., 1.), C::WHITE);
        txt(&p, pos2(x + 49., y + 1.), "RIBBON", 19., TXT);
        mono(&p, pos2(x + 49., y + 24.), "ORB FARM", 9., LAV);
        mono(&p, pos2(x + 3., y + 78.), "WORKSPACE / 01", 10., SUB);
        let spacing = ((r.height() - 224.) / 5.).clamp(34., 46.);
        for (i, page) in Page::ALL.into_iter().enumerate() {
            let rect = rr(x, y + 105. + i as f32 * spacing, w - 36., (spacing - 3.).min(37.));
            let resp = ui.interact(rect, Id::new(("nav", page)), Sense::click());
            resp.widget_info(|| {
                egui::WidgetInfo::labeled(egui::WidgetType::Button, true, page.name())
            });
            let active = self.page == page;
            let h = ui.ctx().animate_bool_with_time(resp.id, resp.hovered(), 0.16);
            if active || h > 0.01 {
                p.rect_filled(
                    rect,
                    8.,
                    if active { col(234, 218, 238) } else { alpha(LAV, (21. * h) as u8) },
                );
            }
            if active {
                p.rect_filled(rr(rect.left(), rect.top() + 8., 3., 21.), 1., PINK);
            }
            let texture = self.nav_icons.entry(page).or_insert_with(|| {
                let pixels =
                    eframe::icon_data::from_png_bytes(page.icon()).expect("navigation icon");
                ui.ctx().load_texture(
                    page.name(),
                    egui::ColorImage::from(pixels),
                    egui::TextureOptions::LINEAR,
                )
            });
            let center = pos2(rect.left() + 20., rect.center().y.round());
            p.image(
                texture.id(),
                Rect::from_center_size(center, vec2(20., 20.)),
                rr(0., 0., 1., 1.),
                if active {
                    PINK
                } else if resp.hovered() {
                    LAV
                } else {
                    SUB
                },
            );
            let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
            if resp.has_focus() {
                p.rect_stroke(rect, 8., Stroke::new(1.5_f32, LAV), StrokeKind::Inside);
            }
            txt(
                &p,
                pos2(rect.left() + 37., rect.center().y - 9.),
                page.name(),
                14.,
                if active { TXT } else { SUB },
            );
            if resp.clicked() {
                self.page = page;
                self.selected = None;
                self.notice = None;
                ui.ctx().request_repaint();
            }
        }
        let b = rr(x, area.bottom() - 84., w - 37., 59.);
        panel(&p, b, col(249, 240, 250));
        let ink = if self.demo { LAV } else { link_ink(&self.link) };
        dot(&p, b.min + vec2(15., 20.), ink);
        let label = if self.demo { "Preview mode".to_owned() } else { link_label(&self.link) };
        txt(&p, b.min + vec2(27., 11.), &label, 12., TXT);
        let sub = if self.demo { "SIMULATED DATA".to_owned() } else { format!("PORT {} / LOCAL", self.port) };
        mono(&p, b.min + vec2(13., 34.), &sub, 9., SUB);
    }

    fn header(&mut self, ui: &mut Ui, r: Rect, now: f64) {
        let p = ui.painter().clone();
        mono(&p, r.min, "RIBBON  /  ORB FARM  /  DISCORD QUESTS", 10., LAV);
        txt(&p, r.min + vec2(0., 19.), self.page.name(), 34., TXT);
        let ink = link_ink(&self.link);
        let pill = rr(r.right() - 96. - 12. - 178., r.top() + 13., 178., 35.);
        p.rect_filled(pill, 9., alpha(ink, 22));
        dot(&p, pill.min + vec2(17., 17.5), ink);
        bounded(
            &p,
            rr(pill.left() + 30., pill.top() + 9., 142., 18.),
            &if self.demo { "Preview · linked".into() } else { link_label(&self.link) },
            13.,
            ink,
        );
        if cta(ui, rr(r.right() - 96., r.top() + 13., 96., 35.), "probe", "↻  Probe", MINT, true) {
            self.send(Cmd::Probe);
            if self.demo {
                self.notify("Demo probe - fixtures unchanged", now);
            }
        }
    }

    // -----------------------------------------------------------------------
    // Farm
    // -----------------------------------------------------------------------

    fn farm_page(&mut self, ui: &mut Ui, w: f32, now: f64) {
        let height = ui.ctx().content_rect().height();
        let compact = height < 720. || w < 620.;
        let hero_h = if compact { (height - 420.).clamp(168., 224.) } else { 244. };
        let (hero, resp) = ui.allocate_exact_size(vec2(w, hero_h), Sense::hover());
        let p = ui.painter().clone();
        panel(&p, hero, col(246, 230, 246));
        let ir = hero.shrink(1.);
        let inside = p.with_clip_rect(ir);
        rounded_gradient(
            &inside,
            ir,
            [col(255, 247, 252), col(245, 223, 242), col(224, 245, 237), col(248, 238, 252)],
        );
        let pointer = resp
            .hover_pos()
            .map(|q| ((q.x - hero.center().x) / (hero.width() * 0.5)).clamp(-1., 1.))
            .unwrap_or(0.);
        let follow = if self.motion {
            ui.ctx().animate_value_with_time(Id::new("hero-parallax"), pointer, 0.26)
        } else {
            0.
        };
        let time = if self.motion { now as f32 } else { 0.5 };
        crate::art::orbs(&inside, ir, time, follow, 1.);

        let left = hero.left() + 26.;
        let ink = if self.demo { MINT } else { link_ink(&self.link) };
        let pulse = if self.motion { (time * 3.0).sin() * 0.5 + 0.5 } else { 0.4 };
        p.circle_filled(pos2(left + 4., hero.top() + 26.), 5. + 2. * pulse, alpha(ink, 34));
        p.circle_filled(pos2(left + 4., hero.top() + 26.), 2.8, ink);
        mono(
            &p,
            pos2(left + 16., hero.top() + 20.),
            "DISCORD QUESTS  /  LIVE RUNNER",
            11.,
            ink,
        );
        let font = if compact { 38. } else { 54. };
        let face = FontId::proportional(font);
        let headline = p.with_clip_rect(rr(left, hero.top() + 36., w * 0.56, hero_h - 80.));
        headline.text(pos2(left - 2., hero.top() + 36.), Align2::LEFT_TOP, "Orb", face.clone(), TXT);
        headline.text(pos2(left - 2., hero.top() + 36. + font * 0.88), Align2::LEFT_TOP, "farm.", face, PINK);
        if !compact {
            let sentence = self.hero_sentence();
            wrapped(&p, rr(left, hero.top() + 36. + font * 2.06, w * 0.46, 44.), &sentence, 13., SUB);
        }
        // actions: exactly one filled primary at a time
        let connected = matches!(self.link, Link::Connected { .. }) || self.demo;
        let by = hero.bottom() - 46.;
        if cta(ui, rr(left, by, 128., 32.), "start", "▶  Start farm", MINT, connected && !self.program_on) {
            if self.demo {
                self.program_on = true;
                self.notify("Demo: farm started", now);
            } else {
                self.send(Cmd::Start);
                self.notify("Start sent to Discord", now);
            }
            self.activity = "Starting payload…".into();
        }
        let stop_clicked = if self.program_on {
            cta(ui, rr(left + 136., by, 82., 32.), "stop-runner", "■  Stop", PINK, true)
        } else {
            button(ui, rr(left + 136., by, 82., 32.), "stop-runner", "■  Stop", false, PINK, false).clicked()
        };
        if stop_clicked && self.program_on {
            if self.demo {
                self.program_on = false;
                self.notify("Demo: runner stopped", now);
            } else {
                self.send(Cmd::StopRunner);
                self.notify("Stop requested", now);
            }
            self.activity = "Stopping after the current loop…".into();
        }
        if button(ui, rr(left + 224., by, 88., 32.), "diagnose", "Diagnose", false, LAV, connected).clicked() && connected {
            self.send(Cmd::Diagnose);
            if self.demo {
                self.notify("Demo: module report printed to Console", now);
            }
        }
        if self.program_on && w > 700. && button(ui, rr(left + 318., by, 92., 32.), "stop-program", "Stop all", true, PINK, true).clicked() {
            self.send(Cmd::StopProgram);
            self.program_on = false;
            self.cooldown_until = None;
            self.activity = "Stopped by you".into();
            self.notify("Program stop requested", now);
        }
        if w > 650. {
            let pill = rr(hero.right() - 206., hero.top() + 16., 190., 23.);
            p.rect_filled(pill, 12., C::from_rgba_unmultiplied(255, 255, 255, 228));
            p.rect_stroke(pill, 12., Stroke::new(1_f32, alpha(LAV, 60)), StrokeKind::Inside);
            p.text(pill.center(), Align2::CENTER_CENTER, "UPSTREAM  /  24510_0rb", FontId::monospace(10.5), LAV);
        }

        ui.add_space(10.);
        self.stat_cards(ui, w, compact, now);
        ui.add_space(13.);

        // Quest ribbon
        let now_ms = payload::now_ms();
        let summary = payload::summarize(&self.quests, now_ms);
        let (head, _) = ui.allocate_exact_size(vec2(w, 54.), Sense::hover());
        let p = ui.painter().clone();
        txt(&p, head.min, "Quest ribbon", if compact { 20. } else { 24. }, TXT);
        let sub = if summary.unsupported > 0 {
            format!(
                "{} ACTIVE  ·  {} READY  ·  {} DONE  ·  {} AVAILABLE  ·  {} UNSUPPORTED",
                summary.active, summary.ready, summary.done, summary.available, summary.unsupported
            )
        } else {
            format!(
                "{} ACTIVE  ·  {} READY  ·  {} DONE  ·  {} AVAILABLE",
                summary.active, summary.ready, summary.done, summary.available
            )
        };
        mono(&p, head.min + vec2(0., 33.), &sub, 10., SUB);
        if let Some(at) = self.report_at {
            let age = ((now_ms - at).max(0) / 1000).min(999);
            let age_label = if age < 2 { "JUST NOW".to_owned() } else { format!("UPDATED {age}s AGO") };
            right_mono(&p, pos2(head.right(), head.top() + 10.), &format!("{age_label}  /  VIA {}", self.probe_via.to_uppercase()), 9.5, SILVER);
        }
        self.quest_grid(ui, w, now_ms, Filter::All, false, Some(RIBBON_LIMIT));
    }

    fn hero_sentence(&self) -> String {
        match &self.link {
            Link::Connected { .. } => "Connected to Discord - the runner lives inside your own client.".into(),
            Link::NoPort => "Discord is running without the farm port. Open Setup and relaunch it once.".into(),
            Link::NoPage => "The farm port answered, but no Discord page is open yet.".into(),
            Link::NoDiscord => "Discord is not running. Open Setup to start it with the farm port.".into(),
        }
    }

    fn stat_cards(&mut self, ui: &mut Ui, w: f32, compact: bool, now: f64) {
        let card_h = if compact { 92. } else { 108. };
        let (r, _) = ui.allocate_exact_size(vec2(w, card_h), Sense::hover());
        let p = ui.painter().clone();
        let now_ms = payload::now_ms();
        let s: Summary = payload::summarize(&self.quests, now_ms);
        let cw = (w - 24.) / 3.;
        let activity = if let Some(until) = self.cooldown_until {
            let left = (until - now).max(0.);
            if left > 0. {
                format!("Cooling down {}s", left.ceil() as i64)
            } else {
                self.activity.clone()
            }
        } else {
            self.activity.clone()
        };
        let cards: [(&str, C, String, String); 3] = [
            ("ORBS BANKED", MINT, orbs_label(self.ledger.orbs), format!("KNOWN REWARDS · {} QUESTS", self.ledger.completed)),
            ("READY TO CLAIM", PINK, format!("{}", s.ready), if s.ready > 0 { format!("{} ORBS WAITING", orbs_label(s.orbs_claimable)) } else { format!("{} DONE · {} BANKABLE", s.done, orbs_label(s.orbs_done)) }),
            ("RUNNER", LAV, if self.program_on { "ON".into() } else { "OFF".into() }, activity),
        ];
        for (i, (label, ink, value, caption)) in cards.into_iter().enumerate() {
            let rect = rr(r.left() + i as f32 * (cw + 12.), r.top(), cw, card_h);
            panel(&p, rect, PANEL);
            txt(&p, rect.min + vec2(12., 12.), label, 11., ink);
            txt(&p, rect.min + vec2(12., 31.), &value, 26., TXT);
            let cap_w = if i == 2 { cw - 24. } else { cw - 23. };
            let cap_chars = (cap_w / 5.4).floor().clamp(16., 60.) as usize;
            bounded(&p, rr(rect.left() + 12., rect.bottom() - if compact { 22. } else { 28. }, cap_w, 16.), &shorten_words(&caption, cap_chars), 9., SUB);
            if i < 2 {
                let chart = rr(rect.left() + cw * 0.52, rect.top() + if compact { 28. } else { 40. }, cw * 0.40, 38.);
                spark(&p, chart, &self.orbs_history, ink);
            }
        }
    }

    // -----------------------------------------------------------------------
    // Quests page
    // -----------------------------------------------------------------------

    fn quests_page(&mut self, ui: &mut Ui, w: f32, _now: f64) {
        let now_ms = payload::now_ms();
        let (head, _) = ui.allocate_exact_size(vec2(w, 104.), Sense::hover());
        let p = ui.painter().clone();
        txt(&p, head.min + vec2(0., 1.), "Your quests", 24., TXT);
        let s = payload::summarize(&self.quests, now_ms);
        mono(&p, head.min + vec2(0., 34.), &format!("{} TRACKED  /  +{} ORBS READY OR AVAILABLE", s.total, orbs_label(s.orbs_available + s.orbs_claimable)), 10., SUB);
        const TAB_W: f32 = 68.;
        let search_w = 200.;
        let tabs_w = 5. * (TAB_W + 2.);
        let row_y = head.top() + 60.;
        let field = rr(head.left(), row_y, search_w, 32.);
        let edit = egui::TextEdit::singleline(&mut self.query)
            .id(Id::new("quest-search"))
            .hint_text("Find a quest")
            .font(FontId::proportional(13.));
        let edit_resp = ui.put(field, edit);
        p.rect_stroke(field, 4., Stroke::new(1_f32, if edit_resp.has_focus() { LAV } else { BORDER }), StrokeKind::Outside);
        for (i, f) in Filter::ALL.into_iter().enumerate() {
            let r = rr(head.right() - tabs_w + i as f32 * (TAB_W + 2.), row_y, TAB_W, 30.);
            if button(ui, r, ("filter", f.name()), &format!("{} {}", f.name(), self.count_filter(f, now_ms)), self.filter == f, LAV, true).clicked() {
                self.filter = f;
            }
        }
        self.quest_grid(ui, w, now_ms, self.filter, true, None);
    }

    fn count_filter(&self, f: Filter, now_ms: i64) -> usize {
        self.quests.iter().filter(|q| f.matches(q.status(now_ms))).count()
    }

    /// Wrapped grid of quest cards, most actionable first. Selection is stored.
    fn quest_grid(
        &mut self,
        ui: &mut Ui,
        w: f32,
        now_ms: i64,
        filter: Filter,
        use_query: bool,
        limit: Option<usize>,
    ) {
        let query = if use_query { self.query.to_lowercase() } else { String::new() };
        let mut items: Vec<Quest> = self
            .quests
            .iter()
            .filter(|q| filter.matches(q.status(now_ms)))
            .filter(|q| {
                query.is_empty()
                    || q.title().to_lowercase().contains(&query)
                    || q.task.to_lowercase().contains(&query)
                    || (use_query && q.application.to_lowercase().contains(&query))
            })
            .cloned()
            .collect();
        items.sort_by_key(|q| (status_rank(q.status(now_ms)), -(q.reward.unwrap_or(0.) as i64), q.title()));
        let total = items.len();
        let hidden = limit.map(|l| total.saturating_sub(l)).unwrap_or(0);
        if let Some(l) = limit {
            items.truncate(l);
        }
        let cols = if w >= 560. { 2 } else { 1 };
        if items.is_empty() {
            let msg = if let Some(err) = &self.probe_error {
                format!("Probe unavailable: {err}")
            } else if self.quests.is_empty() {
                if matches!(self.link, Link::Connected { .. }) || self.demo {
                    "No quests reported yet - the probe runs every few seconds.".into()
                } else {
                    "Not connected to Discord yet. Open Setup to link the farm port.".into()
                }
            } else if matches!(self.link, Link::Connected { .. }) || self.demo {
                "No quests match this view.".into()
            } else {
                "Not connected to Discord yet. Open Setup to link the farm port.".into()
            };
            let (r, _) = ui.allocate_exact_size(vec2(w, 96.), Sense::hover());
            let p = ui.painter().clone();
            panel(&p, r, PANEL);
            dot(&p, r.left_center() + vec2(24., 0.), if self.probe_error.is_some() { GOLD } else { SILVER });
            bounded(&p, rr(r.left() + 44., r.center().y - 9., r.width() - 60., 20.), &shorten(&msg, 70), 13., SUB);
            return;
        }
        let gap = 12.;
        let card_w = (w - gap * (cols as f32 - 1.)) / cols as f32;
        let card_h = 84.;
        let rows = items.len().div_ceil(cols);
        let extra = if hidden > 0 { 44. } else { 0. };
        let (grid, _) = ui.allocate_exact_size(vec2(w, rows as f32 * (card_h + gap) + extra), Sense::hover());
        let mut clicked: Option<String> = None;
        for (i, q) in items.iter().enumerate() {
            let col_i = i % cols;
            let row_i = i / cols;
            let rect = rr(grid.left() + col_i as f32 * (card_w + gap), grid.top() + row_i as f32 * (card_h + gap), card_w, card_h);
            if self.quest_card(ui, rect, q, now_ms, self.selected.as_deref() == Some(q.id.as_str())) {
                clicked = Some(q.id.clone());
            }
        }
        if hidden > 0 {
            let r = rr(grid.left(), grid.bottom() - 34., 220., 32.);
            if button(ui, r, "open-quests", &format!("Open all {total} quests →"), true, PINK, true).clicked() {
                self.page = Page::Quests;
                self.filter = Filter::All;
                self.selected = None;
            }
        }
        if let Some(id) = clicked {
            self.selected = if self.selected.as_deref() == Some(id.as_str()) { None } else { Some(id) };
        }
    }

    fn quest_card(&self, ui: &mut Ui, rect: Rect, q: &Quest, now_ms: i64, selected: bool) -> bool {
        let resp = ui.interact(rect, Id::new(("quest", &q.id)), Sense::click());
        let status = q.status(now_ms);
        resp.widget_info(|| {
            egui::WidgetInfo::labeled(egui::WidgetType::Button, true, format!("{} - {}", q.title(), status.label()))
        });
        let p = ui.painter().clone();
        let ink = status_ink(status);
        let hover = ui.ctx().animate_bool_with_time(resp.id.with("h"), resp.hovered(), 0.14);
        panel(&p, rect, if selected { col(252, 240, 250) } else if hover > 0.01 { col(253, 249, 254) } else { PANEL });
        if selected {
            p.rect_stroke(rect, 14., Stroke::new(1.4_f32, alpha(ink, 130)), StrokeKind::Inside);
        }
        let x = rect.left() + 14.;
        let y = rect.top() + 12.;
        dot(&p, pos2(x + 4., y + 8.), ink);
        let label = status.label();
        let chip_w = label.chars().count() as f32 * 7.4 + 14.;
        chip(&p, pos2(rect.right() - 12. - chip_w, y + 1.), label, ink);
        let title_w = (rect.right() - 12. - chip_w - 8. - (x + 17.)).max(24.);
        let max_chars = (title_w / 8.1).floor().clamp(8., 44.) as usize;
        bounded(&p, rr(x + 17., y - 2., title_w, 22.), &shorten_words(&q.title(), max_chars), 14., TXT);
        // second line: task + compact progress text
        let mut meta = q.task_label();
        if q.needed > 0. {
            meta.push_str(&format!(" · {} / {}", fmt_secs_compact(q.done), fmt_secs_compact(q.needed)));
        }
        let meta_w = rect.width() - (if q.reward.is_some() { 112. } else { 28. });
        let meta_chars = (meta_w / 6.6).floor().clamp(10., 60.) as usize;
        bounded(&p, rr(x, y + 25., meta_w, 16.), &shorten(&meta, meta_chars), 10., SUB);
        if let Some(reward) = q.reward {
            right_mono(&p, pos2(rect.right() - 13., y + 25.), &format!("+{} ORBS", orbs_label(reward)), 10., GOLD);
        }
        let bar = rr(x, rect.bottom() - 22., rect.width() - 28., 6.);
        p.rect_filled(bar, 3., col(236, 228, 239));
        let f = q.fraction();
        if f > 0. {
            p.rect_filled(rr(bar.left(), bar.top(), bar.width() * f, bar.height()), 3., ink);
        }
        if resp.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        resp.clicked()
    }

    // -----------------------------------------------------------------------
    // Drawer
    // -----------------------------------------------------------------------

    fn drawer(&mut self, ui: &mut Ui, r: Rect, now: f64) {
        let Some(id) = self.selected.clone() else { return };
        let now_ms = payload::now_ms();
        let Some(q) = self.quests.iter().find(|q| q.id == id).cloned() else {
            self.selected = None;
            return;
        };
        let p = ui.painter().clone();
        panel(&p, r, PANEL);
        if button(ui, rr(r.right() - 38., r.top() + 10., 28., 28.), "drawer-close", "×", false, PINK, true).clicked() {
            self.selected = None;
            return;
        }
        let inner = r.shrink(16.);
        mono(&p, inner.min, "QUEST DETAILS", 9.5, LAV);
        let galley = p.layout(q.title(), FontId::proportional(19.), TXT, inner.width());
        let h = galley.size().y;
        p.galley(inner.min + vec2(0., 18.), galley, TXT);
        let status = q.status(now_ms);
        let ink = status_ink(status);
        let mut y = inner.top() + 18. + h + 10.;
        chip(&p, pos2(inner.left(), y), status.label(), ink);
        y += 30.;
        let rows: [(&str, String); 6] = [
            ("TASK", q.task_label()),
            ("PROGRESS", if q.needed > 0. { format!("{} / {}", fmt_secs(q.done), fmt_secs(q.needed)) } else { "unknown".into() }),
            ("REWARD", match q.reward { Some(v) => format!("+{} orbs{}", orbs_label(v), if q.reward_type.is_empty() { String::new() } else { format!(" ({})", q.reward_type) }), None => "not reported".into() }),
            ("EXPIRES", fmt_remaining(q.expires_at.as_deref(), now_ms)),
            ("APP", if q.application.is_empty() { q.name.clone() } else { q.application.clone() }),
            ("QUEST ID", q.id.clone()),
        ];
        for (label, value) in rows {
            mono(&p, pos2(inner.left(), y), label, 9., SUB);
            bounded(&p, rr(inner.left(), y + 12., inner.width(), 18.), &shorten(&value, 40), 13., TXT);
            y += 38.;
        }
        // progress bar
        let bar = rr(inner.left(), y, inner.width(), 8.);
        p.rect_filled(bar, 4., col(236, 228, 239));
        let f = q.fraction();
        if f > 0. {
            p.rect_filled(rr(bar.left(), bar.top(), bar.width() * f, bar.height()), 4., ink);
        }
        y += 22.;
        match status {
            Status::Ready => {
                if cta(ui, rr(inner.left(), y, inner.width(), 34.), "claim", "Claim reward", MINT, true) {
                    if self.demo {
                        self.notify("Demo: claim sent (fixture unchanged)", now);
                    } else {
                        self.send(Cmd::Claim {
                            id: q.id.clone(),
                            traffic_sealed: q.traffic_sealed.clone(),
                        });
                        self.notify("Claim requested", now);
                    }
                }
                y += 44.;
                wrapped(&p, rr(inner.left(), y, inner.width(), 70.), "ORB FARM asks Discord's claim-reward endpoint. If it refuses, claim this quest from the Quests panel inside Discord.", 11., SUB);
            }
            Status::Active => {
                wrapped(&p, rr(inner.left(), y, inner.width(), 80.), "The runner drives this quest while the farm is on. It is skipped only if it stalls or needs a real client state.", 11., SUB);
            }
            Status::Available => {
                wrapped(&p, rr(inner.left(), y, inner.width(), 70.), "Starting the farm enrolls available quests automatically, one per cycle.", 11., SUB);
            }
            Status::Unsupported => {
                wrapped(&p, rr(inner.left(), y, inner.width(), 80.), "The upstream payload knows this task but cannot drive it. It is skipped each pass.", 11., SUB);
            }
            Status::Done => {
                wrapped(&p, rr(inner.left(), y, inner.width(), 50.), "Reward claimed. Nothing left to do for this quest.", 11., SUB);
            }
            Status::Expired => {
                wrapped(&p, rr(inner.left(), y, inner.width(), 50.), "Past its expiry window; Discord will drop it.", 11., SUB);
            }
        }
    }

    // -----------------------------------------------------------------------
    // Console
    // -----------------------------------------------------------------------

    fn console_page(&mut self, ui: &mut Ui, w: f32, now: f64) {
        let (head, _) = ui.allocate_exact_size(vec2(w, 54.), Sense::hover());
        let p = ui.painter().clone();
        txt(&p, head.min, "Runner console", 24., TXT);
        mono(&p, head.min + vec2(0., 33.), &format!("{} LINES  /  TIMES IN UTC  /  TAGS: 0x440 · ACCEPT · FARM", self.logs.len()), 10., SUB);
        if button(ui, rr(head.right() - 84., head.top() + 6., 84., 30.), "clear-log", "Clear", false, PINK, true).clicked() {
            self.logs.clear();
        }
        let row_h = 20.;
        let lines: Vec<LogLine> = self.logs.iter().cloned().collect();
        let (body, _) = ui.allocate_exact_size(vec2(w, (lines.len() as f32 * row_h + 26.).max(72.)), Sense::hover());
        let p = ui.painter().clone();
        panel(&p, body, PANEL);
        let clip = p.with_clip_rect(body.shrink(1.));
        if lines.is_empty() {
            monotxt(&clip, body.min + vec2(16., 16.), "No farm output yet. Start the farm or press Probe.", 12., SUB);
            return;
        }
        let max_chars = ((w - 196.) / 6.6).max(20.) as usize;
        for (i, line) in lines.iter().enumerate() {
            let y = body.top() + 10. + i as f32 * row_h;
            let ink = match line.level.as_str() {
                "error" => PINK,
                "warn" => GOLD,
                _ => TXT,
            };
            monotxt(&clip, pos2(body.left() + 12., y), &clock_hms(line.at), 10.5, SILVER);
            let tag = format!("[{}]", line.tag);
            let tag_w = tag.chars().count() as f32 * 6.3 + 6.;
            monotxt(&clip, pos2(body.left() + 78., y), &tag, 10.5, if line.tag == "0x440" { LAV } else if line.tag == "accept" { MINT } else if line.tag == "page" { PINK } else { LAV });
            let shown = line.text.trim_start_matches('✓').trim_start();
            monotxt(&clip, pos2(body.left() + 78. + tag_w + 4., y), &shorten(shown, max_chars), 10.5, ink);
        }
        let _ = now;
    }

    // -----------------------------------------------------------------------
    // Setup
    // -----------------------------------------------------------------------

    fn setup_page(&mut self, ui: &mut Ui, w: f32, now: f64) {
        let (panel_r, _) = ui.allocate_exact_size(vec2(w, 272.), Sense::hover());
        let p = ui.painter().clone();
        panel(&p, panel_r, PANEL);
        let x = panel_r.left() + 18.;
        let mut y = panel_r.top() + 16.;
        txt(&p, pos2(x, y), "Discord client", 20., TXT);
        mono(&p, pos2(x, y + 30.), "LOCAL DEVTOOLS PORT  /  127.0.0.1 ONLY", 9.5, LAV);
        y += 66.;
        let running = self.discord_running || self.demo;
        let port_open = self.port_open || self.demo;
        let linked = matches!(self.link, Link::Connected { .. }) || self.demo;
        let rows: Vec<(&str, String, C)> = vec![
            ("PROCESS", if running { "Discord is running".into() } else { "Discord is not running".into() }, if running { MINT } else { PINK }),
            ("EXECUTABLE", self.discord_exe.clone().unwrap_or_else(|| "not found in %LOCALAPPDATA%\\Discord".into()), if self.discord_exe.is_some() || self.demo { MINT } else { PINK }),
            ("FARM PORT", format!("{} · {}", self.port, if port_open { "open" } else { "closed" }), if port_open { MINT } else { GOLD }),
            ("TARGET", match &self.link { Link::Connected { title, url } => format!("{title} · {}", shorten(url, 56)), _ => "not linked yet".into() }, if linked { MINT } else { SILVER }),
        ];
        for (label, value, ink) in rows {
            mono(&p, pos2(x, y), label, 9., SUB);
            dot(&p, pos2(panel_r.right() - 22., y + 8.), ink);
            bounded(&p, rr(x, y + 12., panel_r.width() - 56., 18.), &shorten(&value, 84), 13., if label == "EXECUTABLE" { SUB } else { TXT });
            y += 36.;
        }
        if cta(ui, rr(panel_r.right() - 218., panel_r.bottom() - 46., 200., 32.), "relaunch", if running { "↻  Relaunch with farm port" } else { "▶  Launch with farm port" }, MINT, true) {
            let exe_ready = self.discord_exe.is_some() || self.demo;
            if !exe_ready {
                self.notify("Discord executable not found on this machine", now);
            } else {
                self.confirm_restart = Some(format!(
                    "Discord will be {} with --remote-debugging-port={}. An active call or upload is interrupted. ORB FARM does not close it again when you quit.",
                    if running { "closed and reopened" } else { "started" },
                    self.port
                ));
            }
        }
        ui.add_space(12.);
        self.info_card(ui, w, "How it works", &[
            "1 · ORB FARM opens Discord with a local DevTools port bound to 127.0.0.1.",
            "2 · It evaluates dc_cmd_script.js verbatim inside the Discord renderer.",
            "3 · The payload enrolls available quests and drives accepted ones from inside Discord.",
            "4 · ORB FARM reads /quests/@me over the same port every 4 s and banks known rewards.",
            "No token is read, copied, or stored. Quitting ORB FARM leaves Discord running as is.",
        ]);
        ui.add_space(12.);
        self.info_card(ui, w, "Troubleshooting", &[
            "Port closed: Discord was already open without the flag. Use Relaunch with farm port.",
            "Modules drift after Discord updates: press Diagnose - it prints how each module resolved.",
            "Desktop quests need the real Discord client; browser tabs cannot spoof a running game.",
            "If the payload cannot find a voice or private channel, PLAY_ACTIVITY is skipped for that pass.",
        ]);
    }

    fn payload_page(&mut self, ui: &mut Ui, w: f32, now: f64) {
        let lines = payload::PAYLOAD_JS.lines().count();
        let bytes = payload::PAYLOAD_JS.len();
        let (card, _) = ui.allocate_exact_size(vec2(w, 150.), Sense::hover());
        let p = ui.painter().clone();
        panel(&p, card, PANEL);
        let x = card.left() + 18.;
        txt(&p, pos2(x, card.top() + 16.), "Upstream payload", 20., TXT);
        mono(&p, pos2(x, card.top() + 46.), "0x440-1me / 24510_0rb  ·  dc_cmd_script.js", 10., LAV);
        bounded(&p, rr(x, card.top() + 66., card.width() - 36., 20.), &format!("{lines} lines · {bytes} bytes · embedded verbatim, never edited at runtime"), 13., SUB);
        wrapped(&p, rr(x, card.top() + 94., card.width() - 240., 50.), "Evaluated over CDP with Runtime.evaluate. Console output tagged [0x440] and [AUTO-QUEST-ACCEPT] is streamed back into the Console page.", 11., SUB);
        if button(ui, rr(card.right() - 190., card.top() + 90., 172., 32.), "diag2", "Diagnose modules", true, LAV, true).clicked() {
            self.send(Cmd::Diagnose);
            self.notify("Diagnose requested", now);
        }
        ui.add_space(12.);
        self.info_card(ui, w, "Public handles the payload exposes", &[
            "window.stopQuestRunner()   ·  stop after the current quest finishes",
            "window.stopQuestProgram()  ·  stop the whole recurring program",
            "window.__questRunnerDiagnose()  ·  report how each internal module resolved",
        ]);
        ui.add_space(12.);
        self.info_card(ui, w, "Supported task payloads", &[
            "WATCH_VIDEO / WATCH_VIDEO_ON_MOBILE  ·  forges video progress through /quests/:id/video-progress",
            "PLAY_ON_DESKTOP  ·  spoofs running-game metadata to RunningGameStore + RUNNING_GAMES_CHANGE",
            "STREAM_ON_DESKTOP  ·  fakes active stream metadata; needs a voice channel with someone else",
            "PLAY_ACTIVITY  ·  posts heartbeat stream_key on a private or voice channel",
        ]);
        ui.add_space(12.);
        self.info_card(ui, w, "Notes from the field (upstream README)", &[
            "Browser-only runs may not fully support desktop-level quest spoofing.",
            "Some quests still need legit client state or real interaction.",
            "Discord updates can break module detection fast - that is what Diagnose is for.",
            "Educational research artifact. Keep it in the lab.",
        ]);
    }

    fn info_card(&self, ui: &mut Ui, w: f32, title: &str, lines: &[&str]) {
        let h = 46. + lines.len() as f32 * 21. + 10.;
        let (r, _) = ui.allocate_exact_size(vec2(w, h), Sense::hover());
        let p = ui.painter().clone();
        panel(&p, r, PANEL);
        txt(&p, r.min + vec2(18., 14.), title, 16., TXT);
        for (i, line) in lines.iter().enumerate() {
            bounded(&p, rr(r.left() + 18., r.top() + 44. + i as f32 * 21., r.width() - 36., 18.), &shorten(line, ((w - 60.) / 6.1) as usize), 11.5, SUB);
        }
    }
}

fn monotxt(p: &egui::Painter, at: Pos2, s: &str, size: f32, c: C) {
    p.text(at, Align2::LEFT_TOP, s, FontId::monospace(size), c);
}

fn spark(p: &egui::Painter, r: Rect, h: &VecDeque<f32>, c: C) {
    if h.len() < 2 {
        p.line_segment([r.left_bottom(), r.right_bottom()], Stroke::new(1_f32, alpha(c, 72)));
        return;
    }
    let pts: Vec<_> = h
        .iter()
        .enumerate()
        .map(|(i, n)| {
            pos2(
                r.left() + r.width() * i as f32 / (h.len() - 1) as f32,
                r.bottom() - r.height() * n.clamp(0., 1.),
            )
        })
        .collect();
    let mut mesh = egui::Mesh::default();
    for pt in &pts {
        mesh.colored_vertex(*pt, alpha(c, 42));
        mesh.colored_vertex(pos2(pt.x, r.bottom()), alpha(c, 0));
    }
    for i in 0..pts.len() - 1 {
        let k = (i * 2) as u32;
        mesh.add_triangle(k, k + 1, k + 2);
        mesh.add_triangle(k + 1, k + 2, k + 3);
    }
    p.add(egui::Shape::mesh(mesh));
    p.add(egui::Shape::line(pts, Stroke::new(1.6_f32, c)));
}

impl eframe::App for Dashboard {
    fn update(&mut self, ctx: &Context, _frame: &mut eframe::Frame) {
        self.render(ctx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn demo_data_has_one_ready_and_one_active_quest() {
        let d = Dashboard::demo();
        let now = payload::now_ms();
        let s = payload::summarize(&d.quests, now);
        assert_eq!(s.total, 5);
        assert_eq!(s.active, 1);
        assert_eq!(s.ready, 1);
        assert_eq!(s.done, 1);
        assert_eq!(s.available, 1);
        assert_eq!(s.unsupported, 1);
        assert_eq!(d.ledger.completed, 2);
    }

    #[test]
    fn log_lines_drive_the_runner_state() {
        let mut d = Dashboard::demo();
        d.program_on = false;
        d.ingest(Event::Log(LogLine { at: 1, level: "info".into(), tag: "0x440".into(), text: "0x440 quest runner loaded ;d".into() }), 10.);
        assert!(d.program_on);
        assert!(d.activity.contains("Enrolling"));
        d.ingest(Event::Log(LogLine { at: 2, level: "info".into(), tag: "0x440".into(), text: "Cycle stopped; restarting in 60 seconds. Call window.stopQuestProgram() to stop.".into() }), 10.);
        assert_eq!(d.cooldown_until, Some(70.));
        d.ingest(Event::Log(LogLine { at: 3, level: "info".into(), tag: "0x440".into(), text: "Program stop requested.".into() }), 11.);
        assert!(!d.program_on);
        assert!(d.cooldown_until.is_none());
        d.ingest(Event::Log(LogLine { at: 4, level: "info".into(), tag: "accept".into(), text: "Accepting: Foo".into() }), 12.);
        assert_eq!(d.activity, "Enrolling Foo");
        // untagged lines do not touch state
        d.ingest(Event::Log(LogLine { at: 5, level: "info".into(), tag: "page".into(), text: "Program stop requested.".into() }), 13.);
        assert_eq!(d.activity, "Enrolling Foo");
    }

    #[test]
    fn new_completed_quest_is_banked_and_logged() {
        let mut d = Dashboard::demo();
        let before = d.ledger.orbs;
        let mut q = d.quests[0].clone();
        q.completed_at = Some("2026-12-27T11:30:00Z".into());
        d.ingest(Event::Quests(payload::ProbeOutcome { quests: vec![q], via: "scan".into(), at: 1 }), 5.);
        assert_eq!(d.ledger.orbs, before + 15.);
        assert!(d.logs.iter().any(|l| l.text.contains("banked +15 orbs")));
        assert_eq!(d.probe_via, "scan");
    }

    #[test]
    fn formatting_helpers_are_stable() {
        assert_eq!(clock_hms(3_723_000), "01:02:03");
        assert_eq!(fmt_secs(90.), "1m 30s");
        assert_eq!(fmt_secs(45.), "45s");
        assert_eq!(orbs_label(10.), "10");
        assert_eq!(orbs_label(2.5), "2.5");
        assert_eq!(fmt_remaining(Some("2027-01-10T00:00:00Z"), 1_798_372_800_000), "13d 12h left");
        assert_eq!(fmt_remaining(Some("2026-12-01T00:00:00Z"), 1_798_372_800_000), "expired");
        assert_eq!(shorten("abcdef", 4), "abc…");
        assert_eq!(shorten_words("Try an activity for 5 minutes", 26), "Try an activity for 5…");
        assert_eq!(shorten_words("Short", 10), "Short");
        assert_eq!(fmt_secs_compact(0.), "0s");
        assert_eq!(fmt_secs_compact(45.), "45s");
        assert_eq!(fmt_secs_compact(900.), "15m");
        assert_eq!(fmt_secs_compact(450.), "7m30s");
        assert_eq!(fmt_secs_compact(3900.), "1h 05m");
    }
}

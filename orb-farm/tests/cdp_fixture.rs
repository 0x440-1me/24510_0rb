//! End-to-end check of the CDP controller + probe + upstream payload against a
//! mock Discord renderer page loaded in headless Edge. Skips itself when Edge
//! is not installed on the machine.

use orb_farm::cdp::{self, Cmd, Event, Link};
use orb_farm::payload::{self, ProbeOutcome, Status};
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::time::Duration;
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};

fn edge_path() -> Option<PathBuf> {
    [
        r"C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe",
        r"C:\Program Files\Microsoft\Edge\Application\msedge.exe",
        r"C:\Program Files\Google\Chrome\Application\chrome.exe",
    ]
    .into_iter()
    .map(PathBuf::from)
    .find(|p| p.is_file())
}

struct Guard(Child);
impl Drop for Guard {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn free_port() -> u16 {
    std::net::TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port()
}

async fn next_event(rx: &mut UnboundedReceiver<Event>, wait: Duration) -> Option<Event> {
    match tokio::time::timeout(wait, rx.recv()).await {
        Ok(ev) => ev,
        Err(_) => None,
    }
}

/// Ask for a probe every 2 s until quests arrive (the page may still be
/// loading when the DevTools target first appears).
async fn wait_for_quests(
    cmd_tx: &UnboundedSender<Cmd>,
    rx: &mut UnboundedReceiver<Event>,
    secs: u64,
) -> ProbeOutcome {
    let deadline = tokio::time::Instant::now() + Duration::from_secs(secs);
    let mut next_probe = tokio::time::Instant::now();
    loop {
        if tokio::time::Instant::now() >= next_probe {
            let _ = cmd_tx.send(Cmd::Probe);
            next_probe = tokio::time::Instant::now() + Duration::from_secs(2);
        }
        if tokio::time::Instant::now() >= deadline {
            panic!("probe returned no quests within {secs}s");
        }
        match next_event(rx, Duration::from_millis(250)).await {
            Some(Event::Quests(outcome)) => return outcome,
            Some(Event::ProbeError(message)) => eprintln!("probe error: {message}"),
            Some(Event::Log(line)) => eprintln!("log: [{}] {}", line.tag, line.text),
            Some(other) => eprintln!("event: {other:?}"),
            None => {}
        }
    }
}

#[test]
fn controller_drives_the_payload_against_a_mock_discord_page() {
    let Some(edge) = edge_path() else {
        eprintln!("skipping: no Edge/Chrome found for the mock CDP page");
        return;
    };
    let port = free_port();
    let fixture = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/discord_mock.html");
    let url = format!("file:///{}", fixture.display().to_string().replace('\\', "/"));
    let profile = tempfile::tempdir().unwrap();
    let child = Command::new(&edge)
        .args([
            "--headless=new",
            "--disable-gpu",
            "--no-first-run",
            "--no-default-browser-check",
            &format!("--remote-debugging-port={port}"),
            &format!("--user-data-dir={}", profile.path().display()),
            &url,
        ])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .expect("spawn headless browser");
    let _guard = Guard(child);

    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    rt.block_on(async {
        let (tx, mut rx) = unbounded_channel();
        let (cmd_tx, cmd_rx) = unbounded_channel();
        let controller = tokio::spawn(cdp::run_filtered(port, tx, cmd_rx, false));

        // 1. controller connects to the mock page
        let mut connected = false;
        let deadline = tokio::time::Instant::now() + Duration::from_secs(30);
        while tokio::time::Instant::now() < deadline && !connected {
            if let Ok(Some(Event::Link(Link::Connected { .. }))) =
                tokio::time::timeout(Duration::from_millis(500), rx.recv()).await
            {
                connected = true;
            }
        }
        assert!(connected, "controller never connected to the mock page");

        // 2. probe reports the mock quests with the expected states
        let outcome = wait_for_quests(&cmd_tx, &mut rx, 25).await;
        assert_eq!(outcome.via, "fingerprint");
        assert_eq!(outcome.quests.len(), 4);
        let now = payload::now_ms();
        let s = payload::summarize(&outcome.quests, now);
        assert_eq!(
            (s.active, s.ready, s.done, s.available, s.unsupported),
            (1, 0, 1, 1, 1),
            "unexpected quest states: {outcome:?}"
        );
        assert_eq!(s.orbs_claimable, 0.);
        assert_eq!(s.orbs_done, 10.);
        let watch = outcome.quests.iter().find(|q| q.id == "q-avail").unwrap();
        assert_eq!(watch.status(now), Status::Available);
        assert_eq!(watch.needed, 21.);
        assert_eq!(watch.reward, Some(5.));

        // 3. start the real upstream payload in the page and watch it work
        cmd_tx.send(Cmd::Start).unwrap();
        let mut logs: Vec<String> = Vec::new();
        let deadline = tokio::time::Instant::now() + Duration::from_secs(40);
        while tokio::time::Instant::now() < deadline {
            match tokio::time::timeout(Duration::from_millis(500), rx.recv()).await {
                Ok(Some(Event::Log(line))) => {
                    logs.push(format!("[{}] {}", line.tag, line.text));
                    if line.text.starts_with("Quest completed: Watch a video (mock)") {
                        break;
                    }
                }
                Ok(Some(other)) => eprintln!("DEBUG event: {other:?}"),
                _ => {}
            }
        }
        assert!(
            logs.iter().any(|l| l.contains("0x440 quest runner loaded ;d")),
            "payload did not announce itself: {logs:?}"
        );
        assert!(
            logs.iter().any(|l| l.starts_with("[accept]") && l.contains("Accepted: Watch a video (mock)")),
            "payload did not enroll the available quest: {logs:?}"
        );
        assert!(
            logs.iter().any(|l| l.contains("Quest completed: Watch a video (mock)")),
            "payload did not complete the video quest: {logs:?}"
        );

        // 4. a fresh probe now shows that quest completed
        let after = wait_for_quests(&cmd_tx, &mut rx, 15).await;
        let watch = after.quests.iter().find(|q| q.id == "q-avail").unwrap();
        assert!(watch.completed_at.is_some(), "mock never saw completion: {watch:?}");
        assert_eq!(watch.status(payload::now_ms()), Status::Ready);

        // 5. diagnose finds the api module by fingerprint and names the rest
        cmd_tx.send(Cmd::Diagnose).unwrap();
        let mut report: Vec<String> = Vec::new();
        let deadline = tokio::time::Instant::now() + Duration::from_secs(10);
        while tokio::time::Instant::now() < deadline {
            if let Ok(Some(Event::Log(line))) =
                tokio::time::timeout(Duration::from_millis(500), rx.recv()).await
            {
                if line.tag == "farm" && line.text.starts_with("api:") {
                    report.push(line.text);
                    break;
                }
            }
        }
        assert_eq!(report, vec!["api: via fingerprint (api)".to_string()]);

        // 6. the stop handle reaches the payload
        cmd_tx.send(Cmd::StopProgram).unwrap();
        let mut stopped = false;
        let deadline = tokio::time::Instant::now() + Duration::from_secs(10);
        while tokio::time::Instant::now() < deadline && !stopped {
            if let Ok(Some(Event::Notice(text))) =
                tokio::time::timeout(Duration::from_millis(500), rx.recv()).await
            {
                stopped = text.starts_with("Program stop requested");
            }
        }
        assert!(stopped, "StopProgram did not acknowledge");

        drop(cmd_tx);
        let _ = tokio::time::timeout(Duration::from_secs(5), controller).await;
    });
}

//! Developer helper: connect to a running Discord on --port (default 9222),
//! probe quests and print what it sees. Usage:
//!   cargo run --example live_probe -- --port 9222 [--start] [--secs 20]

use orb_farm::cdp::{self, Cmd, Event};
use std::time::Duration;
use tokio::sync::mpsc::unbounded_channel;

#[tokio::main]
async fn main() {
    let args: Vec<String> = std::env::args().collect();
    let port: u16 = args
        .iter()
        .position(|a| a == "--port")
        .and_then(|i| args.get(i + 1))
        .and_then(|s| s.parse().ok())
        .unwrap_or(9222);
    let secs: u64 = args
        .iter()
        .position(|a| a == "--secs")
        .and_then(|i| args.get(i + 1))
        .and_then(|s| s.parse().ok())
        .unwrap_or(20);
    let start = args.iter().any(|a| a == "--start");
    let diagnose = args.iter().any(|a| a == "--diagnose");

    let (tx, mut rx) = unbounded_channel();
    let (cmd_tx, cmd_rx) = unbounded_channel();
    tokio::spawn(cdp::run(port, tx, cmd_rx));

    let deadline = tokio::time::Instant::now() + Duration::from_secs(secs);
    let mut next_probe = tokio::time::Instant::now() + Duration::from_secs(2);
    let mut connected = false;
    let mut started = false;
    let mut diagnosed = false;
    loop {
        if tokio::time::Instant::now() >= deadline {
            println!("[live_probe] deadline reached");
            break;
        }
        match tokio::time::timeout(Duration::from_millis(400), rx.recv()).await {
            Ok(Some(Event::Link(link))) => {
                println!("[link] {link:?}");
                connected = matches!(link, cdp::Link::Connected { .. });
            }
            Ok(Some(Event::Log(line))) => println!("[log:{}:{}] {}", line.level, line.tag, line.text),
            Ok(Some(Event::ProbeError(err))) => println!("[probe-error] {err}"),
            Ok(Some(Event::Notice(text))) => println!("[notice] {text}"),
            Ok(Some(Event::Quests(outcome))) => {
                println!("[quests] via={} at={} count={}", outcome.via, outcome.at, outcome.quests.len());
                for q in &outcome.quests {
                    println!("  - {} | task={} supported={} done={}/{} enrolled={} completed={} claimed={} expires={:?} reward={:?} type={:?} app={:?}",
                        q.title(), q.task, q.task_supported, q.done, q.needed,
                        q.enrolled_at.is_some(), q.completed_at.is_some(), q.claimed_at.is_some(),
                        q.expires_at, q.reward, q.reward_type, q.application);
                }
                if start && !started {
                    started = true;
                    println!("[live_probe] sending Start");
                    let _ = cmd_tx.send(Cmd::Start);
                }
                if diagnose && !diagnosed {
                    diagnosed = true;
                    let _ = cmd_tx.send(Cmd::Diagnose);
                }
            }
            Ok(None) => break,
            Err(_) => {}
        }
        if connected && tokio::time::Instant::now() >= next_probe {
            let _ = cmd_tx.send(Cmd::Probe);
            next_probe = tokio::time::Instant::now() + Duration::from_secs(3);
        }
    }
}

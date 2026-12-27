#![cfg_attr(all(windows, not(test)), windows_subsystem = "windows")]

use orb_farm::{app, brand, capture, discord, ledger, payload, ui};
use std::path::Path;

fn main() {
    if let Err(e) = run() {
        let msg = e.to_string();
        eprintln!("{msg}");
        let path = std::env::temp_dir().join("orb-farm-startup-error.txt");
        let _ = std::fs::write(path, &msg);
        std::process::exit(1);
    }
}

fn run() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let port: u16 = args
        .iter()
        .position(|a| a == "--port")
        .and_then(|i| args.get(i + 1))
        .and_then(|s| s.parse().ok())
        .or_else(|| std::env::var("ORB_FARM_PORT").ok().and_then(|s| s.parse().ok()))
        .unwrap_or(9222);

    if let Some(i) = args.iter().position(|a| a == "--capture") {
        let dir = args
            .get(i + 1)
            .ok_or("--capture requires an output directory")?;
        return capture::run(
            Path::new(dir),
            &mut ui::Dashboard::demo(),
            args.iter().any(|a| a == "--first-frame"),
        );
    }

    if args.iter().any(|a| a == "--check") {
        let ledger = ledger::Ledger::load();
        println!("ORB FARM check");
        println!(
            "payload: {} lines, {} bytes (verbatim upstream)",
            payload::PAYLOAD_JS.lines().count(),
            payload::PAYLOAD_JS.len()
        );
        println!("probe: {} bytes", payload::PROBE_JS.len());
        println!("discord exe: {:?}", discord::find_exe());
        println!("discord running: {}", discord::discord_running());
        println!("port {port} open: {}", discord::port_listening(port));
        println!(
            "ledger: {} ({} quests, {} orbs)",
            ledger::Ledger::path().display(),
            ledger.completed,
            ledger.orbs
        );
        return Ok(());
    }

    let demo = args.iter().any(|a| a == "--demo");
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1380.0, 940.0])
            .with_min_inner_size([800.0, 590.0])
            .with_icon(std::sync::Arc::new(
                eframe::icon_data::from_png_bytes(include_bytes!("../assets/OrbFarm.png"))
                    .unwrap_or_else(|_| brand::icon()),
            )),
        ..Default::default()
    };
    eframe::run_native(
        "ORB FARM",
        options,
        Box::new(move |cc| {
            if demo {
                return Ok(Box::new(ui::Dashboard::demo()));
            }
            let bridge =
                app::Bridge::start(cc.egui_ctx.clone(), port).map_err(std::io::Error::other)?;
            Ok(Box::new(ui::Dashboard::live(bridge, port)))
        }),
    )
    .map_err(|e| std::io::Error::other(e.to_string()))?;
    Ok(())
}

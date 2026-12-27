//! Bridge between the egui UI thread and the tokio CDP controller task.

use crate::cdp::{self, Cmd, Event};
use std::sync::Mutex;
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};

pub struct Bridge {
    tx: UnboundedSender<Cmd>,
    rx: Mutex<UnboundedReceiver<Event>>,
    _runtime: tokio::runtime::Runtime,
}

impl Bridge {
    /// Start the controller for `port`. Every event asks egui for a repaint.
    pub fn start(ctx: egui::Context, port: u16) -> Result<Self, String> {
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()
            .map_err(|e| format!("tokio runtime: {e}"))?;
        let (cmd_tx, cmd_rx) = unbounded_channel();
        let (ev_tx, ev_rx) = unbounded_channel();
        let repaint = ctx.clone();
        runtime.spawn(async move {
            let (inner_tx, mut inner_rx) = unbounded_channel();
            let forward = tokio::spawn(async move {
                while let Some(event) = inner_rx.recv().await {
                    if ev_tx.send(event).is_err() {
                        break;
                    }
                    repaint.request_repaint();
                }
            });
            cdp::run(port, inner_tx, cmd_rx).await;
            forward.abort();
        });
        Ok(Self {
            tx: cmd_tx,
            rx: Mutex::new(ev_rx),
            _runtime: runtime,
        })
    }

    pub fn send(&self, cmd: Cmd) {
        let _ = self.tx.send(cmd);
    }

    pub fn drain(&self) -> Vec<Event> {
        let mut out = Vec::new();
        let mut rx = self.rx.lock().unwrap();
        while let Ok(event) = rx.try_recv() {
            out.push(event);
        }
        out
    }
}

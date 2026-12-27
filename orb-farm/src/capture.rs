//! Offscreen capture of the real dashboard for visual QA. Renders demo data
//! into a surface-free wgpu texture; never enters the native event loop.

use std::error::Error;
use std::fs;
use std::io;
use std::path::Path;

use eframe::{egui_wgpu, wgpu};
use egui::vec2;
use egui_kittest::wgpu::WgpuTestRenderer;
use egui_kittest::Harness;

use crate::ui::Dashboard;

const PREVIEW_W: f32 = 1280.;
const PREVIEW_H: f32 = 930.;
const SCENES: [(&str, usize); 6] = [
    ("farm.png", 0),
    ("quests.png", 1),
    ("console.png", 2),
    ("setup.png", 3),
    ("payload.png", 4),
    ("confirm.png", 5),
];

fn cpu_renderer() -> Result<WgpuTestRenderer, Box<dyn Error>> {
    let egui_wgpu::WgpuSetup::CreateNew(mut setup) = egui_kittest::wgpu::default_wgpu_setup() else {
        return Err(io::Error::other("Unexpected capture device setup").into());
    };
    #[cfg(windows)]
    {
        setup.instance_descriptor.backends = wgpu::Backends::DX12;
    }
    setup.native_adapter_selector = Some(std::sync::Arc::new(|adapters, _| {
        for adapter in adapters {
            let info = adapter.get_info();
            if info.device_type == wgpu::DeviceType::Cpu {
                eprintln!(
                    "ORB FARM capture adapter: {:?} / {:?} / {}",
                    info.backend, info.device_type, info.name
                );
                return Ok(adapter.clone());
            }
        }
        Err("No CPU rasterizer found; capture will not fall back to GPU".to_owned())
    }));
    let config = egui_wgpu::WgpuConfiguration {
        wgpu_setup: setup.into(),
        ..Default::default()
    };
    let runtime = tokio::runtime::Builder::new_current_thread().build()?;
    let render_state = runtime.block_on(async {
        let instance = config.wgpu_setup.new_instance().await;
        egui_wgpu::RenderState::create(
            &config,
            &instance,
            None,
            egui_wgpu::RendererOptions::PREDICTABLE,
        )
        .await
    })?;
    Ok(WgpuTestRenderer::from_render_state(render_state))
}

pub fn run(dir: &Path, app: &mut Dashboard, first_frame: bool) -> Result<(), Box<dyn Error>> {
    fs::create_dir_all(dir)?;
    let renderer = cpu_renderer()?;
    app.set_scene(0);
    let mut harness = Harness::builder()
        .with_size(vec2(PREVIEW_W, PREVIEW_H))
        .with_step_dt(0.08)
        .with_wait_for_pending_images(false)
        .with_os(egui::os::OperatingSystem::from_target_os())
        .renderer(renderer)
        .build_state(|ctx, app: &mut &mut Dashboard| app.render(ctx), app);
    harness.ctx.all_styles_mut(|style| style.animation_time = 0.18);

    for (name, scene) in SCENES {
        harness.state_mut().set_scene(scene);
        for _ in 0..5 {
            harness.step();
        }
        harness
            .render()
            .map_err(io::Error::other)?
            .save(dir.join(name))?;
        if first_frame {
            return Ok(());
        }
    }

    harness.set_size(vec2(800., 590.));
    for (name, scene) in [("farm-small.png", 0usize), ("quests-small.png", 1)] {
        harness.state_mut().set_scene(scene);
        for _ in 0..5 {
            harness.step();
        }
        harness
            .render()
            .map_err(io::Error::other)?
            .save(dir.join(name))?;
    }
    Ok(())
}

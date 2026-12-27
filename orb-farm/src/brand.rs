//! RIBBON brand mark (green bowline), generated at build time by build.rs.

pub fn icon() -> egui::IconData {
    egui::IconData {
        rgba: include_bytes!(concat!(env!("OUT_DIR"), "/ribbon.rgba")).to_vec(),
        width: 64,
        height: 64,
    }
}

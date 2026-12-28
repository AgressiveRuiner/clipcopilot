//! Встраивает значок и манифест: PerMonitorV2 DPI, Common Controls v6, запуск без прав администратора.

use embed_manifest::{embed_manifest, new_manifest};

fn main() {
    if std::env::var_os("CARGO_CFG_WINDOWS").is_some() {
        embed_manifest(new_manifest("ClipCopilot")).expect("не удалось встроить манифест");
        embed_resource::compile("assets/icon.rc", embed_resource::NONE).manifest_required().expect("значок");
    }
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=assets");
}

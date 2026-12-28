use cxx_qt_build::{CxxQtBuilder, QmlModule};
use std::path::PathBuf;
use std::process::Command;

fn find_qsb() -> PathBuf {
    for cand in ["/usr/lib/qt6/bin/qsb", "/usr/lib64/qt6/bin/qsb", "/usr/bin/qsb6", "/usr/bin/qsb"] {
        let p = PathBuf::from(cand);
        if p.exists() {
            return p;
        }
    }
    PathBuf::from("qsb")
}

/// Compile the shaders to .qsb (Qt Shader Baker) so the RHI can use them
/// on any backend (GL / Vulkan). Output goes into OUT_DIR and is embedded via qrc.
fn bake_shaders() -> PathBuf {
    let out = PathBuf::from(std::env::var("OUT_DIR").unwrap()).join("shaders");
    std::fs::create_dir_all(&out).unwrap();
    let qsb = find_qsb();
    for name in ["canvas.vert", "canvas.frag", "glow.frag"] {
        let src = PathBuf::from("shaders").join(name);
        println!("cargo::rerun-if-changed={}", src.display());
        let dst = out.join(format!("{name}.qsb"));
        let mut cmd = Command::new(&qsb);
        // Qt Quick materials need batchable vertex shaders.
        if name.ends_with(".vert") {
            cmd.arg("-b");
        }
        let status = cmd
            .args(["--glsl", "100es,120,150", "--hlsl", "50", "--msl", "12", "-O", "-o"])
            .arg(&dst)
            .arg(&src)
            .status()
            .expect("failed to run qsb (install qt6-shadertools)");
        assert!(status.success(), "qsb failed for {name}");
    }
    out
}

/// Link with mold when the C compiler can use it. cxx-qt's build crate avoids GNU ld.bfd by asking
/// for gold whenever that is installed, but rustc warns that gold is deprecated and buggy.
/// The last `-fuse-ld` wins, so call this after `CxxQtBuilder::build`. Without mold, cxx-qt's choice stays.
fn prefer_mold() {
    // An explicit choice in RUSTFLAGS or a cargo config comes first.
    if std::env::var("CARGO_ENCODED_RUSTFLAGS").is_ok_and(|f| f.contains("-fuse-ld")) {
        return;
    }
    // Ask the compiler driver, not `mold` itself: GCC before 12 rejects `-fuse-ld=mold`.
    let cc = std::env::var("RUSTC_LINKER").unwrap_or_else(|_| "cc".into());
    let probe = Command::new(cc).args(["-fuse-ld=mold", "-Wl,--version"]).output();
    if probe.is_ok_and(|o| o.status.success()) {
        println!("cargo::rustc-link-arg=-fuse-ld=mold");
    }
}

fn main() {
    let shader_dir = bake_shaders();
    // Copy baked shaders next to a generated qrc so they live at :/vaimage/shaders/*.qsb
    let qrc_path = shader_dir.join("shaders.qrc");
    std::fs::write(
        &qrc_path,
        r#"<RCC><qresource prefix="/vaimage/shaders"><file>canvas.vert.qsb</file><file>canvas.frag.qsb</file><file>glow.frag.qsb</file></qresource></RCC>"#,
    )
    .unwrap();

    let builder = CxxQtBuilder::new_qml_module(QmlModule::new("Vaimage").qml_files([
        "qml/Main.qml",
        "qml/FloatingPane.qml",
        "qml/PaneButton.qml",
        "qml/QuitGlow.qml",
        "qml/Osd.qml",
        "qml/SettingsOverlay.qml",
        "qml/OpenDialog.qml",
        "qml/WindowChrome.qml",
    ]))
    // Icon shown in the drag handle.
    .qrc_resources(["packaging/icons/vaimage-small.svg"])
    .qt_module("Gui")
    .qt_module("Quick")
    .files(["src/bridge/viewer.rs", "src/bridge/settings.rs", "src/bridge/ffi.rs"])
    .cpp_files(["cpp/imagecanvas.h", "cpp/imagecanvas.cpp", "cpp/helpers.h", "cpp/helpers.cpp"])
    .qrc(&qrc_path);

    let builder = unsafe {
        builder.cc_builder(|cc| {
            cc.flag_if_supported("-std=c++20");
            cc.flag_if_supported("-O2");
            cc.flag_if_supported("-Wno-unused-parameter");
        })
    };
    builder.build();
    prefer_mold();
}

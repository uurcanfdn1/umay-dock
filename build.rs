use std::{env, fs, path::PathBuf, process::Command};

fn main() {
    let resources = ["umay-dock.rc", "umay-dock.ico", "umay-dock.manifest"];
    for file in resources {
        println!("cargo:rerun-if-changed=assets/{file}");
    }
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    if env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("gnu") {
        let output = PathBuf::from(env::var_os("OUT_DIR").expect("Cargo output directory"));
        // Relative paths keep windres's C preprocessor working in paths with spaces.
        for file in resources {
            fs::copy(PathBuf::from("assets").join(file), output.join(file))
                .expect("copy Windows resource");
        }
        let status = Command::new("windres")
            .current_dir(&output)
            .args(["-i", "umay-dock.rc", "-O", "coff", "-o", "umay-dock.o"])
            .status()
            .expect("run MinGW windres");
        assert!(status.success(), "compile Windows resources");
        println!(
            "cargo:rustc-link-arg-bin=umay-dock={}",
            output.join("umay-dock.o").display()
        );
    } else {
        embed_resource::compile_for("assets/umay-dock.rc", ["umay-dock"], embed_resource::NONE)
            .manifest_required()
            .unwrap();
    }
}

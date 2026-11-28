fn main() {
    println!("cargo:rerun-if-changed=assets/kenar.rc");
    println!("cargo:rerun-if-changed=assets/kenar.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        embed_resource::compile_for("assets/kenar.rc", ["umay-dock"], embed_resource::NONE)
            .manifest_required()
            .unwrap();
    }
}

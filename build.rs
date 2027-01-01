fn main() {
    println!("cargo:rerun-if-changed=packaging/windows/naviwave.rc");
    println!("cargo:rerun-if-changed=packaging/windows/naviwave.ico");
    embed_resource::compile("packaging/windows/naviwave.rc", embed_resource::NONE)
        .manifest_optional()
        .unwrap();
}

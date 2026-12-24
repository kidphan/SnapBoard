fn main() {
    println!("cargo:rerun-if-changed=snapboard.manifest");
    println!("cargo:rerun-if-changed=icons/icon.ico");
    embed_resource::compile("snapboard.rc", embed_resource::NONE).manifest_required().unwrap();
}

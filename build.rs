fn main() {
    println!("cargo:rerun-if-changed=assets");
    embed_resource::compile("assets/incident.rc", embed_resource::NONE)
        .manifest_required()
        .expect("Could not embed application resources");
}

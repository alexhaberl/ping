fn main() {
    const ASSETS: &str = "../../packaging";
    const RESOURCE: &str = "../../packaging/pingtool.rc";

    println!("cargo:rerun-if-changed={RESOURCE}");
    println!("cargo:rerun-if-changed={ASSETS}/pingtool.ico");

    embed_resource::compile(RESOURCE, embed_resource::ParamsIncludeDirs([ASSETS]))
        .manifest_required()
        .expect("embed the Windows application icon");
}

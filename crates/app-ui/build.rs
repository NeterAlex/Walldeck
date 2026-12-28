fn main() {
    println!("cargo:rerun-if-changed=walldeck.rc");
    println!("cargo:rerun-if-changed=../../assets/walldeck.ico");

    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        embed_resource::compile("walldeck.rc", embed_resource::NONE)
            .manifest_optional()
            .expect("failed to embed the Walldeck application icon");
    }
}

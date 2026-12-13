fn main() {
    if std::env::var_os("CARGO_CFG_WINDOWS").is_none() {
        return;
    }
    println!("cargo:rerun-if-changed=assets/mpm-icon.ico");
    println!("cargo:rerun-if-changed=assets/mpm-icon.rc");
    embed_resource::compile("assets/mpm-icon.rc", embed_resource::NONE)
        .manifest_optional()
        .expect("No se pudo incluir el ícono del ejecutable");
}

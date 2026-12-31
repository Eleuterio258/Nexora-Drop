//! Ícone e dados do executável no Windows.
fn main() {
    println!("cargo:rerun-if-changed=assets/icon.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let mut resource = winresource::WindowsResource::new();
    resource
        .set_icon("assets/icon.ico")
        .set("ProductName", "Nexora Drop")
        .set("FileDescription", "Nexora Drop")
        .set_language(0x0816); // português
    if let Err(error) = resource.compile() {
        println!("cargo:warning=executável sem ícone: {error}");
    }
}

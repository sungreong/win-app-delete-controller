fn main() {
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }

    let mut resource = winresource::WindowsResource::new();
    resource.set_icon("assets/app_icon.ico");
    resource.set("FileDescription", "앱 제거 관리자");
    resource.set("ProductName", "앱 제거 관리자");
    resource.set("ProductVersion", env!("CARGO_PKG_VERSION"));
    resource.set("FileVersion", env!("CARGO_PKG_VERSION"));
    resource.set("CompanyName", "sungreong");
    resource.set("LegalCopyright", "Copyright (c) sungreong");
    resource
        .compile()
        .expect("failed to compile Windows executable resources");
}

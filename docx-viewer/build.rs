//! Windows only: embed the icon and the version information (product, author, URL, license)
//! shown in Explorer's file properties.

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=../installer/icons/docx.ico");
    println!("cargo:rerun-if-env-changed=PXD_VERSION");
    println!("cargo:rerun-if-env-changed=PXD_NUMVERSION");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    // release version from CI (e.g. 1.2.3 or dev-abc1234), else the crate version
    let version = std::env::var("PXD_VERSION").unwrap_or_else(|_| std::env::var("CARGO_PKG_VERSION").unwrap());
    // x.y.z.w for the binary version fields
    let numeric = std::env::var("PXD_NUMVERSION").unwrap_or_else(|_| std::env::var("CARGO_PKG_VERSION").unwrap());
    let mut nums = numeric.split(|c: char| !c.is_ascii_digit()).filter(|s| !s.is_empty()).map(|s| s.parse::<u64>().unwrap_or(0));
    let packed = (0..4).fold(0u64, |acc, _| (acc << 16) | (nums.next().unwrap_or(0) & 0xffff));

    let mut res = winresource::WindowsResource::new();
    res.set_icon("../installer/icons/docx.ico")
        .set("ProductName", "PXD Viewers")
        .set("FileDescription", "DOCX Viewer")
        .set("InternalName", "docx-viewer")
        .set("OriginalFilename", "docx-viewer.exe")
        .set("CompanyName", "Absolute-Value")
        .set("LegalCopyright", "© Absolute-Value. Licensed under CC BY-ND 4.0")
        .set("Comments", "https://github.com/Absolute-Value/pxd-viewers")
        .set("FileVersion", &version)
        .set("ProductVersion", &version)
        .set_version_info(winresource::VersionInfo::FILEVERSION, packed)
        .set_version_info(winresource::VersionInfo::PRODUCTVERSION, packed);
    if let Err(e) = res.compile() {
        panic!("failed to compile Windows resources: {e}");
    }
}

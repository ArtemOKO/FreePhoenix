//! Adds the icon and version details to the Windows executable.

fn main() -> std::io::Result<()> {
    println!("cargo:rerun-if-changed=../../assets/icon/freephoenix.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        winresource::WindowsResource::new()
            // GPUI loads its window icon from resource number 1.
            .set_icon_with_id("../../assets/icon/freephoenix.ico", "1")
            .set("ProductName", "FreePhoenix")
            .set("FileDescription", "FreePhoenix")
            .set("OriginalFilename", "freephoenix.exe")
            .set(
                "LegalCopyright",
                "FreePhoenix contributors, MIT OR Apache-2.0",
            )
            .compile()?;
    }
    Ok(())
}

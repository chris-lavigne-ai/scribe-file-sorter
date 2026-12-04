//! Gives the .exe the Scribe icon in Explorer and the taskbar.
fn main() {
    println!("cargo:rerun-if-changed=assets/scribe.ico");
    #[cfg(windows)]
    {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("assets/scribe.ico");
        res.set("ProductName", "Scribe File Sorter");
        res.set("FileDescription", "Scribe File Sorter");
        // A missing resource compiler should not stop the build; the window icon still works.
        if let Err(e) = res.compile() {
            println!("cargo:warning=exe icon not embedded: {e}");
        }
    }
}

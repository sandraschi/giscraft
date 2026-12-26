//! Puts the app icon into the Windows program file. Without a resource
//! compiler the program still builds, only with the default icon.
fn main() {
    println!("cargo:rerun-if-changed=../../assets/icon.ico");
    #[cfg(windows)]
    {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("../../assets/icon.ico");
        res.set("ProductName", "GISCraft");
        res.set("FileDescription", "GISCraft");
        if let Err(e) = res.compile() {
            println!("cargo:warning=no program icon: {e}");
        }
    }
}

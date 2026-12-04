fn main() {
    #[cfg(windows)]
    {
        println!("cargo:rerun-if-changed=assets/meditor.ico");
        winresource::WindowsResource::new()
            .set_icon("assets/meditor.ico")
            .set("ProductName", "MEditor")
            .set("FileDescription", "MEditor Markdown editor")
            .compile()
            .expect("Embed the Windows application icon and version information");
    }
}

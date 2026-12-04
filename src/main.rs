#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]

#[cfg(windows)]
mod desktop;

#[cfg(windows)]
fn main() {
    if let Err(error) = desktop::run() {
        rfd::MessageDialog::new()
            .set_level(rfd::MessageLevel::Error)
            .set_title("MEditor could not start")
            .set_description(format!(
                "{error}\n\nMEditor requires the Microsoft Edge WebView2 Runtime."
            ))
            .show();
    }
}

#[cfg(not(windows))]
fn main() {
    eprintln!("MEditor is a Windows desktop application.");
}

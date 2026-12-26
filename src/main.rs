#![windows_subsystem = "windows"]

mod buffer;
mod capture;
mod config;
mod hotkey;
mod muxer;
mod ui;

fn main() {
    // Keep the process COM apartment alive across recording sessions.
    let initialized = wasapi::initialize_mta().is_ok();
    if let Err(error) = ui::run() {
        ui::show_error(&error.to_string());
    }
    if initialized {
        unsafe { windows_sys::Win32::System::Com::CoUninitialize() };
    }
}

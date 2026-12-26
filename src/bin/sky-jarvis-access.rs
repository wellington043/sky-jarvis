#![windows_subsystem = "windows"]
// Deliberately independent from the app, preferences and ML runtime.
fn main() -> std::process::ExitCode {
    if sky_jarvis_control::serve().is_ok() {
        std::process::ExitCode::SUCCESS
    } else {
        std::process::ExitCode::FAILURE
    }
}

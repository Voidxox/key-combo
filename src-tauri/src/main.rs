#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    if key_combo_lib::signal::try_handle_cli_signal() {
        return;
    }
    key_combo_lib::run()
}

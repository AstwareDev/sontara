//! Sontara as a desktop app.
//!
//! The data side is the same `sontara-core` the terminal app uses: one
//! `Hub` runs every feed in the background. This file only connects it to
//! the web UI in `desktop/ui`:
//!
//! - **Commands** (`invoke` in the UI) ask for things: a chart, news, the
//!   order book of a ticker, saving a key, opening a panel in its own window.
//! - **Events** (`listen` in the UI) carry what arrives: prices, books,
//!   trades, charts with their studies, company numbers.
//!
//! Prices and order books can change many times a second, so they are
//! gathered and sent about twelve times a second, newest value only. The UI
//! never waits on the network, the same as in the terminal.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod bridge;
mod commands;
mod logos;

use tauri::Manager;

fn main() {
    if let Err(e) = run() {
        eprintln!("Sontara could not start: {e:#}");
        std::process::exit(1);
    }
}

fn run() -> anyhow::Result<()> {
    let shared = bridge::Shared::start()?;
    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .manage(shared)
        .setup(|app| {
            bridge::forward(app.handle().clone());
            Ok(())
        })
        .on_window_event(|window, event| {
            if let tauri::WindowEvent::Destroyed = event {
                // Closing the main window quits, panel windows included.
                if window.label() == "main" {
                    window.app_handle().exit(0);
                    return;
                }
                commands::window_closed(window);
            }
        })
        .invoke_handler(tauri::generate_handler![
            commands::boot,
            commands::set_wants,
            commands::chart,
            commands::news,
            commands::movers,
            commands::fundamentals,
            commands::company,
            commands::watch_add,
            commands::watch_remove,
            commands::watch_add_many,
            commands::watch_remove_many,
            commands::watch_move,
            commands::set_studies,
            commands::set_chart_style,
            commands::keys,
            commands::save_keys,
            commands::set_sec_contact,
            commands::portfolio,
            commands::hold_add,
            commands::hold_sell,
            commands::hold_remove,
            commands::open_window,
            commands::open_link,
            commands::search,
            commands::logo,
            commands::bond_yield,
            commands::chat_send,
            commands::chat_stop,
            commands::chat_reset,
            commands::ai_settings,
            commands::save_ai_settings,
            commands::ai_models,
            commands::ai_test,
            commands::save_tavily_key,
            commands::oil,
            commands::economy,
            commands::congress,
            commands::world_map,
            commands::supply,
        ])
        .run(tauri::generate_context!())?;
    Ok(())
}

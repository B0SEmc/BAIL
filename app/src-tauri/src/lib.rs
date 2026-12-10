//! The BAIL desktop app: Tauri commands that the Svelte UI calls.

mod history;
mod test;

use serde::Serialize;
use tauri::Manager;

/// Basic facts about the running app, shown in the footer.
#[derive(Serialize)]
struct AppInfo {
    version: &'static str,
}

#[tauri::command]
fn app_info() -> AppInfo {
    AppInfo {
        version: env!("CARGO_PKG_VERSION"),
    }
}

/// Runs a full test and records it in the history.
#[tauri::command]
async fn run_test(app: tauri::AppHandle, input: String) -> Result<test::TestResult, String> {
    let result = test::run(&input).await?;
    if let Ok(dir) = app.path().app_local_data_dir() {
        history::push(&dir, history::Entry::from_result(&result));
    }
    Ok(result)
}

#[tauri::command]
fn history(app: tauri::AppHandle) -> Vec<history::Entry> {
    app.path()
        .app_local_data_dir()
        .map(|dir| history::load(&dir))
        .unwrap_or_default()
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .invoke_handler(tauri::generate_handler![app_info, run_test, history])
        .run(tauri::generate_context!())
        .expect("error while running BAIL");
}

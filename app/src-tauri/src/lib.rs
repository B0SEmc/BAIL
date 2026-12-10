//! The BAIL desktop app: Tauri commands that the Svelte UI calls.

mod apps;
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

#[tauri::command]
async fn list_apps() -> Vec<apps::AppRow> {
    apps::list().await
}

#[tauri::command]
async fn app_servers(process: String) -> Result<apps::AppServers, String> {
    apps::servers(&process).await
}

/// Runs a full test and records it in the history. `label` names the app
/// when the target comes from the app list.
#[tauri::command]
async fn run_test(
    app: tauri::AppHandle,
    input: String,
    label: Option<String>,
) -> Result<test::TestResult, String> {
    let mut result = test::run(&input).await?;
    if let Some(label) = label {
        result.target = format!("{label} ({})", result.target);
    }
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
        .invoke_handler(tauri::generate_handler![
            app_info,
            list_apps,
            app_servers,
            run_test,
            history
        ])
        .run(tauri::generate_context!())
        .expect("error while running BAIL");
}

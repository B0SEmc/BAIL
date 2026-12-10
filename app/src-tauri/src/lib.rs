//! The BAIL desktop app: Tauri commands that the Svelte UI calls.

use bail_probe::{Probe, ProbeOpts, Report, Target};
use serde::Serialize;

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

/// What the PC itself sees: ICMP always, TCP too when the target has a port.
#[derive(Serialize)]
struct LocalTest {
    target: String,
    ip: String,
    icmp: Report,
    tcp: Option<Report>,
}

#[tauri::command]
async fn local_test(input: String) -> Result<LocalTest, String> {
    let target = Target::parse(&input).map_err(|e| e.to_string())?;
    let ip = target.resolve().await.map_err(|e| e.to_string())?;
    let opts = ProbeOpts::default();
    let icmp = bail_probe::run(ip, Probe::Icmp, opts);
    let tcp = async {
        match target.port {
            Some(port) => Some(bail_probe::run(ip, Probe::Tcp(port), opts).await),
            None => None,
        }
    };
    let (icmp, tcp) = tokio::join!(icmp, tcp);
    Ok(LocalTest {
        target: target.to_string(),
        ip: ip.to_string(),
        icmp,
        tcp,
    })
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .invoke_handler(tauri::generate_handler![app_info, local_test])
        .run(tauri::generate_context!())
        .expect("error while running BAIL");
}

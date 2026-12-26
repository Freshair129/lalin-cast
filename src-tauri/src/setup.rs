//! First-run "setup" window: shows the detected Windows network profile and
//! the current DIAL status, since a Public network profile is the #1 cause
//! of "my phone can't find the TV" (see the H0 RCA). Auto-opens once, 2
//! seconds after the `media` window is shown, unless the user already
//! dismissed it for good (`setupCompleted` in the settings store).

use std::thread;
use std::time::Duration;

use serde::Serialize;
use tauri::{AppHandle, Manager, WebviewUrl, WebviewWindowBuilder, Window};
use tauri_plugin_store::StoreExt;

use crate::dial::{self, DialStatus};
use crate::i18n::{self, Key};
use crate::log;
use crate::network::{self, NetworkProfile};
use crate::portable;

pub const SETUP_LABEL: &str = "setup";
const SETUP_WINDOW_WIDTH: f64 = 560.0;
const SETUP_WINDOW_HEIGHT: f64 = 560.0;
const AUTO_OPEN_DELAY: Duration = Duration::from_secs(2);
const SETUP_COMPLETED_KEY: &str = "setupCompleted";
/// Fixed target; never built from page/argument input.
const NETWORK_SETTINGS_URI: &str = "ms-settings:network-status";

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct SetupPayload {
    lang: &'static str,
    first_run: bool,
    network: NetworkProfile,
    dial: DialStatus,
}

impl SetupPayload {
    fn init_script(&self) -> String {
        let json = serde_json::to_string(self).unwrap_or_else(|_| "null".to_owned());
        format!("window.__LALIN_SETUP__ = {json};")
    }
}

fn is_setup_completed(app: &AppHandle) -> bool {
    app.store(portable::settings_store_path())
        .ok()
        .and_then(|store| {
            store
                .get(SETUP_COMPLETED_KEY)
                .and_then(|value| value.as_bool())
        })
        .unwrap_or(false)
}

fn set_setup_completed(app: &AppHandle, value: bool) {
    if let Ok(store) = app.store(portable::settings_store_path()) {
        store.set(SETUP_COMPLETED_KEY, value);
        let _ = store.save();
    }
}

/// Opens the single `setup` window, or focuses it if one is already open.
/// Callable any time (tray "tray-setup", media menu "network-setup", and
/// the first-run auto-open timer all funnel through this); `first_run` is
/// auto-detected from `setupCompleted`. See [`open_setup_window_explicit`]
/// for callers that need to force it.
pub fn open_setup_window(app: &AppHandle) {
    open_setup_window_explicit(app, !is_setup_completed(app));
}

/// Same as [`open_setup_window`], but with an explicit `first_run` instead
/// of auto-detecting it from `setupCompleted`. Used by
/// `settings::settings_open_setup`: the contract specifies that reopening
/// the wizard from the settings window always shows it as `firstRun=false`
/// — a user who got there through Settings should never see first-run
/// framing again, even if `setupCompleted` was never actually set.
pub fn open_setup_window_explicit(app: &AppHandle, first_run: bool) {
    if let Some(window) = app.get_webview_window(SETUP_LABEL) {
        let _ = window.show();
        let _ = window.set_focus();
        return;
    }

    let lang = i18n::load(app);
    let payload = SetupPayload {
        lang: lang.store_value(),
        first_run,
        network: network::detect_network_profile(),
        dial: dial::read_status(app),
    };
    let title = i18n::t(lang, Key::SetupWindowTitle);
    let init_script = payload.init_script();
    let result = portable::apply_data_dir(WebviewWindowBuilder::new(
        app,
        SETUP_LABEL,
        WebviewUrl::App("setup.html".into()),
    ))
    .title(title)
    .inner_size(SETUP_WINDOW_WIDTH, SETUP_WINDOW_HEIGHT)
    .resizable(false)
    .initialization_script(&init_script)
    .build();

    if let Err(error) = result {
        log::error(
            app,
            "setup",
            &format!("Lalin Cast: could not open the setup window: {error}"),
        );
    }
}

/// Schedules the first-run auto-open, 2 seconds after the `media` window is
/// shown, unless `setupCompleted` is already `true`. Re-checks the flag
/// right before opening in case the user completed setup (or it was set)
/// during that 2-second window.
pub fn schedule_auto_open(app: &AppHandle) {
    if is_setup_completed(app) {
        return;
    }
    // Cloned under its own name (rather than the previous
    // shadowing `let app = app.clone();`) so the original `app: &AppHandle`
    // parameter is still available below for the `log::warn` call after the
    // clone is moved into the thread closure.
    let thread_app = app.clone();
    let spawned = thread::Builder::new()
        .name("lalin-cast-setup-auto-open".to_owned())
        .spawn(move || {
            thread::sleep(AUTO_OPEN_DELAY);
            if !is_setup_completed(&thread_app) {
                open_setup_window(&thread_app);
            }
        });
    if let Err(error) = spawned {
        log::warn(
            app,
            "setup",
            &format!("Lalin Cast: could not schedule the setup auto-open: {error}"),
        );
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SetupRefreshResult {
    network: NetworkProfile,
    dial: DialStatus,
}

#[tauri::command]
pub fn setup_refresh(window: Window) -> Result<SetupRefreshResult, String> {
    if window.label() != SETUP_LABEL {
        return Err("setup_refresh is only available from the setup window".to_owned());
    }
    Ok(SetupRefreshResult {
        network: network::detect_network_profile(),
        dial: dial::read_status(window.app_handle()),
    })
}

/// Opens the OS network settings page. Takes no argument from the page —
/// the target is the fixed [`NETWORK_SETTINGS_URI`] constant.
#[tauri::command]
pub fn setup_open_network_settings(window: Window) -> Result<(), String> {
    if window.label() != SETUP_LABEL {
        return Err(
            "setup_open_network_settings is only available from the setup window".to_owned(),
        );
    }
    let mut command = std::process::Command::new("cmd");
    command.args(["/c", "start", "", NETWORK_SETTINGS_URI]);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // CREATE_NO_WINDOW.
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    command
        .spawn()
        .map(|_| ())
        .map_err(|error| format!("could not open network settings: {error}"))
}

#[tauri::command]
pub fn setup_complete(dont_show_again: bool, window: Window) -> Result<(), String> {
    if window.label() != SETUP_LABEL {
        return Err("setup_complete is only available from the setup window".to_owned());
    }
    if dont_show_again {
        set_setup_completed(window.app_handle(), true);
    }
    window
        .close()
        .map_err(|error| format!("could not close the setup window: {error}"))
}

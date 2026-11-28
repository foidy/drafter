#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod cache;
mod commands;
mod config;
mod engine;
mod models;
mod provider;
mod traits;
mod updater;

use cache::CacheManager;
use commands::*;
use config::load_config;
use provider::DataProvider;
use std::collections::HashMap;
use std::sync::Arc;
use tauri::Manager;
use tokio::sync::{Mutex, RwLock};

#[cfg(windows)]
pub fn is_windows_11() -> bool {
    #[repr(C)]
    struct OsVersionInfoExW {
        dw_os_version_info_size: u32,
        dw_major_version: u32,
        dw_minor_version: u32,
        dw_build_number: u32,
        dw_platform_id: u32,
        sz_csd_version: [u16; 128],
        w_service_pack_major: u16,
        w_service_pack_minor: u16,
        w_suite_mask: u16,
        w_product_type: u8,
        w_reserved: u8,
    }

    extern "system" {
        fn RtlGetVersion(info: *mut OsVersionInfoExW) -> u32;
    }

    unsafe {
        let mut info = std::mem::zeroed::<OsVersionInfoExW>();
        info.dw_os_version_info_size = std::mem::size_of::<OsVersionInfoExW>() as u32;
        if RtlGetVersion(&mut info) == 0 {
            return info.dw_build_number >= 22000;
        }
    }
    false
}

#[cfg(not(windows))]
pub fn is_windows_11() -> bool {
    false
}

#[cfg(windows)]
pub fn apply_window_effects(window: &tauri::WebviewWindow, is_dark: bool) {
    if let Ok(hwnd_raw) = window.hwnd() {
        let hwnd = windows::Win32::Foundation::HWND(hwnd_raw.0 as _);

        #[link(name = "dwmapi")]
        extern "system" {
            fn DwmSetWindowAttribute(
                hwnd: windows::Win32::Foundation::HWND,
                dwAttribute: u32,
                pvAttribute: *const std::ffi::c_void,
                cbAttribute: u32,
            ) -> i32;
        }

        let dark: i32 = if is_dark { 1 } else { 0 };
        unsafe {
            let _ = DwmSetWindowAttribute(hwnd, 20, &dark as *const _ as _, 4);
            let _ = DwmSetWindowAttribute(hwnd, 19, &dark as *const _ as _, 4);
        }

        if is_windows_11() {
            let round: u32 = 2;
            unsafe {
                let _ = DwmSetWindowAttribute(hwnd, 33, &round as *const _ as _, 4);
            }

            let border_color: u32 = if is_dark { 0x0033_3333 } else { 0x00D0_D0D0 };
            unsafe {
                let _ = DwmSetWindowAttribute(hwnd, 34, &border_color as *const _ as _, 4);
            }
        }
    }
}

#[cfg(not(windows))]
pub fn apply_window_effects(_window: &tauri::WebviewWindow, _is_dark: bool) {}

#[cfg(windows)]
fn check_single_instance() -> bool {
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;
    use windows::core::PCWSTR;
    use windows::Win32::Foundation::{GetLastError, ERROR_ALREADY_EXISTS};
    use windows::Win32::System::Threading::CreateMutexW;

    let name: Vec<u16> = OsStr::new("FoidyDrafter_Rust_SingleInstance")
        .encode_wide()
        .chain(Some(0))
        .collect();
    unsafe {
        let _ = CreateMutexW(None, true, PCWSTR(name.as_ptr()));
        GetLastError() == ERROR_ALREADY_EXISTS
    }
}

#[cfg(windows)]
fn bring_existing_instance_to_top() -> bool {
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;
    use windows::core::PCWSTR;
    use windows::Win32::UI::WindowsAndMessaging::{
        FindWindowW, SetForegroundWindow, ShowWindow, SW_RESTORE, SW_SHOW,
    };

    let title: Vec<u16> = OsStr::new("Foidy Drafter")
        .encode_wide()
        .chain(Some(0))
        .collect();
    unsafe {
        if let Ok(hwnd) = FindWindowW(PCWSTR::null(), PCWSTR(title.as_ptr())) {
            if !hwnd.0.is_null() {
                let _ = ShowWindow(hwnd, SW_RESTORE);
                let _ = ShowWindow(hwnd, SW_SHOW);
                let _ = SetForegroundWindow(hwnd);
                return true;
            }
        }
    }
    false
}

#[cfg(not(windows))]
fn check_single_instance() -> bool {
    false
}

#[cfg(windows)]
fn is_windows_apps_dark_mode() -> bool {
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;
    use windows::core::PCWSTR;
    use windows::Win32::System::Registry::{
        RegCloseKey, RegOpenKeyExW, RegQueryValueExW, HKEY, HKEY_CURRENT_USER, KEY_READ,
        REG_VALUE_TYPE,
    };

    let subkey: Vec<u16> = OsStr::new(
        r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize",
    )
    .encode_wide()
    .chain(Some(0))
    .collect();
    let val_name: Vec<u16> = OsStr::new("AppsUseLightTheme")
        .encode_wide()
        .chain(Some(0))
        .collect();

    unsafe {
        let mut hkey = HKEY::default();
        if RegOpenKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(subkey.as_ptr()),
            0,
            KEY_READ,
            &mut hkey,
        )
        .is_err()
        {
            return true;
        }
        let mut val_type = REG_VALUE_TYPE(0);
        let mut dword: u32 = 0;
        let mut len: u32 = std::mem::size_of::<u32>() as u32;
        let ok = RegQueryValueExW(
            hkey,
            PCWSTR(val_name.as_ptr()),
            None,
            Some(&mut val_type),
            Some(&mut dword as *mut u32 as *mut u8),
            Some(&mut len),
        )
        .is_ok();
        let _ = RegCloseKey(hkey);
        if ok {
            dword == 0
        } else {
            true
        }
    }
}

#[cfg(not(windows))]
fn is_windows_apps_dark_mode() -> bool {
    true
}

fn resolve_startup_is_dark(theme_mode: &str) -> bool {
    match theme_mode.trim().to_ascii_lowercase().as_str() {
        "light" => false,
        "system" => is_windows_apps_dark_mode(),
        _ => true,
    }
}

#[tokio::main]
async fn main() {
    if check_single_instance() {
        #[cfg(windows)]
        let _ = bring_existing_instance_to_top();
        return;
    }

    updater::sync_installed_registry_version();

    let initial_config = load_config();
    let provider = match DataProvider::new() {
        Ok(p) => Arc::new(p),
        Err(e) => {
            eprintln!("Failed to initialize HTTP provider: {e}");
            return;
        }
    };

    let state = AppState {
        config: Arc::new(Mutex::new(initial_config.clone())),
        dataset: Arc::new(RwLock::new(None)),
        details: Arc::new(RwLock::new(HashMap::new())),
        provider,
        cache: Arc::new(CacheManager::new()),
    };

    if let Err(e) = tauri::Builder::default()
        .manage(state)
        .setup(move |app| {
            #[cfg(target_os = "windows")]
            if let Some(window) = app.get_webview_window("main") {
                let is_dark = resolve_startup_is_dark(&initial_config.theme_mode);
                let is_oled = initial_config.theme.eq_ignore_ascii_case("oled");
                apply_window_effects(&window, is_dark);

                let (bg_r, bg_g, bg_b) = if !is_dark {
                    (255u8, 255u8, 255u8)
                } else if is_oled {
                    (0u8, 0u8, 0u8)
                } else {
                    (25u8, 25u8, 25u8)
                };

                let _ = window.set_background_color(Some(tauri::window::Color(
                    bg_r, bg_g, bg_b, 255,
                )));

                let _ = window.with_webview(move |wv| {
                    use webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2Settings3;
                    use windows_core::Interface;

                    unsafe {
                        let controller = wv.controller();
                        if let Ok(c2) = controller.cast::<webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2Controller2>() {
                            let _ = c2.SetDefaultBackgroundColor(
                                webview2_com::Microsoft::Web::WebView2::Win32::COREWEBVIEW2_COLOR {
                                    A: 255,
                                    R: bg_r,
                                    G: bg_g,
                                    B: bg_b,
                                },
                            );
                        }
                        if let Ok(core) = controller.CoreWebView2() {
                            if let Ok(settings) = core.Settings() {
                                let _ = settings.SetAreDefaultContextMenusEnabled(false);
                                let _ = settings.SetAreDevToolsEnabled(false);
                                let _ = settings.SetIsStatusBarEnabled(false);
                                let _ = settings.SetIsZoomControlEnabled(false);
                                if let Ok(settings3) = settings.cast::<ICoreWebView2Settings3>() {
                                    let _ = settings3.SetAreBrowserAcceleratorKeysEnabled(false);
                                }
                            }
                        }
                    }
                });

                let win_clone = window.clone();
                tokio::spawn(async move {
                    tokio::time::sleep(tokio::time::Duration::from_millis(1600)).await;
                    if !win_clone.is_visible().unwrap_or(false) {
                        let _ = win_clone.show();
                    }
                });
            }
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            get_config,
            save_app_config,
            reset_app_config,
            toggle_pool_champion,
            set_pool_champion_tier,
            bootstrap_data,
            bootstrap_offline_fallback,
            fetch_champion_detail,
            analyze_draft_cmd,
            check_app_update,
            install_app_update,
            open_external_url,
            window_start_dragging,
            window_show,
            window_minimize,
            window_toggle_maximize,
            is_window_maximized,
            window_close,
            check_is_windows_11,
            update_window_theme,
        ])
        .on_window_event(|window, event| {
            if let tauri::WindowEvent::CloseRequested { .. } = event {
                if window.label() == "main" {
                    window.app_handle().exit(0);
                }
            }
        })
        .run(tauri::generate_context!())
    {
        eprintln!("Foidy Drafter runtime error: {e}");
    }
}

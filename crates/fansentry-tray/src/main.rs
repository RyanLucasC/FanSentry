//! FanSentry in the tray: shows temperature and fan speed, warns and records the history. Never controls the fans.
#![windows_subsystem = "windows"]

mod extras;
mod number;
mod startup;
mod text;
mod window;

use fansentry_core::monitor::{self, Connect, Control, Snapshot};
use fansentry_core::{tr, trf, History, Language, ReadError};
use fansentry_games::{
    load_rules, power_mode, running_apps, save_rules, set_power_mode, PowerMode,
};
use fansentry_lights::{LightThemes, OnBattery, Scene};
use fansentry_sim::{Scenario, Simulator};
use fansentry_ui::LightStatus;
use fansentry_wmi::{
    harden_process, load_heat_limit, load_language, load_light, load_light_battery,
    load_light_control, load_light_status, load_light_themes, load_theme, load_tray_number,
    load_unit, local_timestamp, model, save_heat_limit, save_language, save_light,
    save_light_battery, save_light_control, save_light_themes, save_theme, save_tray_number,
    save_unit, Laptop,
};
use std::fs::{self, File, OpenOptions};
use std::os::windows::fs::OpenOptionsExt;
use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::{mpsc, Arc, Mutex, PoisonError};
use std::thread;
use windows::core::{w, HSTRING, PCWSTR};
use windows::Win32::Foundation::{
    CloseHandle, GetLastError, ERROR_ALREADY_EXISTS, ERROR_FILE_NOT_FOUND,
};
use windows::Win32::System::Threading::{CreateMutexW, OpenMutexW, SYNCHRONIZATION_SYNCHRONIZE};
use windows::Win32::UI::HiDpi::{
    SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
};
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::{
    MessageBoxW, MB_ICONERROR, MB_ICONINFORMATION, SW_SHOWNORMAL,
};

fn main() -> ExitCode {
    harden_process();
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    let mut list: Vec<&str> = arguments.iter().map(String::as_str).collect();
    // `--lang` holds for this run only; otherwise the tray and the window follow the saved choice.
    let forced = match list.iter().position(|a| *a == "--lang") {
        None => None,
        Some(i) => {
            let code = list.get(i + 1).copied().unwrap_or_default();
            let language = Language::from_code(code);
            list.drain(i..(i + 2).min(list.len()));
            if language.is_none() {
                list = vec!["--help"];
            }
            language
        }
    };
    forced.unwrap_or_else(load_language).set();
    load_unit().set();
    // The tray opens the window with `--window`, in another process.
    let window_only = list.first() == Some(&"--window");
    if window_only {
        list.remove(0);
    }
    let compact = window_only && list.first() == Some(&"--compact");
    if compact {
        list.remove(0);
    }
    let name = list.get(1).map(|n| n.to_string());
    let simulate = match list[..] {
        [] => None,
        ["--simulate", name] if Scenario::by_name(name).is_some() => Scenario::by_name(name),
        _ => {
            message(tr("Usage: fansentry-tray [--lang en|pt|es] [--simulate idle|load|g-mode|stuck|silent|faulty|other-model]", "Uso: fansentry-tray [--lang en|pt|es] [--simulate idle|load|g-mode|stuck|silent|faulty|other-model]", "Uso: fansentry-tray [--lang en|pt|es] [--simulate idle|load|g-mode|stuck|silent|faulty|other-model]"));
            return ExitCode::from(2);
        }
    };

    // The simulation can run alongside the real monitor.
    let single = match simulate {
        Some(_) => w!("Local\\FanSentryTraySimulated"),
        None => w!("Local\\FanSentryTray"),
    };
    // Check before asking for administrator rights, so as not to ask for nothing.
    if !window_only && exists(single) {
        message(already_open());
        return ExitCode::SUCCESS;
    }

    // Without administrator rights there is no reading: ask Windows and continue in the new process.
    let laptop = match simulate {
        Some(_) => None,
        None => {
            match Laptop::connect() {
                Err(ReadError::NoPermission) => return ask_for_admin(window_only),
                Err(ReadError::NoInterface) => {
                    message(tr("This computer does not have Dell's fan interface, which FanSentry reads.", "Este computador não tem a interface de ventoinhas da Dell que o FanSentry lê.", "Este equipo no tiene la interfaz de ventiladores de Dell que FanSentry lee."));
                    return ExitCode::FAILURE;
                }
                // Other failures may pass: the monitor tries again and warns.
                other => other.ok(),
            }
        }
    };

    let connect: Connect = match simulate {
        Some(c) => Box::new(move || Ok(Box::new(Simulator::new(c)))),
        None => {
            let mut ready = laptop;
            Box::new(move || match ready.take() {
                Some(n) => Ok(Box::new(n)),
                None => Ok(Box::new(Laptop::connect()?)),
            })
        }
    };
    // Made-up numbers do not go into the real history.
    let path = simulate.is_none().then(History::default_path).flatten();
    if window_only {
        let fixed = forced.is_some() || simulate.is_some();
        let actions = fansentry_ui::Actions {
            save_language: if fixed { |_| () } else { save_language },
            save_unit: if fixed { |_| () } else { save_unit },
            open_history: window::open_history,
            open_releases: startup::open_releases,
            set_startup: startup::set,
            save_theme: if fixed { |_| () } else { save_theme },
            save_heat_limit: if fixed { |_| () } else { save_heat_limit },
            save_tray_number: if fixed { |_| () } else { save_tray_number },
        };
        let saved = fansentry_ui::Saved {
            theme: load_theme(),
            heat_limit: load_heat_limit(),
            tray_number: load_tray_number(),
            compact,
        };
        // A simulation changes neither the real light nor Windows.
        let real = simulate.is_none();
        let extras = fansentry_ui::Extras {
            scene: load_light()
                .and_then(|text| Scene::from_text(&text))
                .unwrap_or_default(),
            light_control: load_light_control(),
            on_battery: OnBattery::from_name(&load_light_battery()),
            themes: LightThemes::from_text(&load_light_themes()),
            rules: load_rules(),
            save_scene: if real {
                |s| save_light(&s.to_text())
            } else {
                |_| ()
            },
            save_light_control: if real { save_light_control } else { |_| () },
            save_on_battery: if real {
                |choice| save_light_battery(choice.name())
            } else {
                |_| ()
            },
            save_themes: if real {
                |themes| save_light_themes(&themes.to_text())
            } else {
                |_| ()
            },
            light_status: if real {
                || LightStatus::from_name(&load_light_status())
            } else {
                || LightStatus::Working
            },
            save_rules: if real { save_rules } else { |_| true },
            power: if real {
                power_mode
            } else {
                || Some(PowerMode::Balanced)
            },
            set_power: if real { set_power_mode } else { |_| true },
            programs: running_apps,
        };
        let (model, starts) = match simulate {
            Some(_) => (None, fansentry_ui::Startup::Unavailable),
            None => (model(), startup::state()),
        };
        return match fansentry_ui::open(
            connect,
            path,
            local_timestamp,
            simulate.is_some(),
            model,
            starts,
            saved,
            actions,
            extras,
        ) {
            Ok(()) => ExitCode::SUCCESS,
            Err(e) => {
                message(&trf!(
                    "Could not open the window: {e}",
                    "Não consegui abrir a janela: {e}",
                    "No se pudo abrir la ventana: {e}"
                ));
                ExitCode::FAILURE
            }
        };
    }

    // SAFETY: plain calls; the mutex handle stays open until the process ends.
    let duplicate = unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let m = CreateMutexW(None, false, single);
        m.is_err() || GetLastError() == ERROR_ALREADY_EXISTS
    };
    if duplicate {
        message(already_open());
        return ExitCode::SUCCESS;
    }
    let (program, _lock) = match lock_program() {
        Ok(p) => p,
        Err(e) => {
            message(&trf!(
                "Could not protect the program file: {e}",
                "Não consegui proteger o arquivo do programa: {e}",
                "No se pudo proteger el archivo del programa: {e}"
            ));
            return ExitCode::FAILURE;
        }
    };

    let snapshot = Arc::new(Mutex::new(Snapshot::initial()));
    let (controls, queue) = mpsc::channel::<Control>();
    let shared = Arc::clone(&snapshot);
    let result = window::run(program, name, forced, snapshot, controls, move |window| {
        thread::spawn(move || {
            monitor::run(connect, path, local_timestamp, &[], queue, |new| {
                *shared.lock().unwrap_or_else(PoisonError::into_inner) = new;
                window::notify_snapshot(window);
            })
        });
    });
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            message(&trf!(
                "Could not create the tray icon: {e}",
                "Não consegui criar o ícone na bandeja: {e}",
                "No se pudo crear el icono en la bandeja: {e}"
            ));
            ExitCode::FAILURE
        }
    }
}

fn already_open() -> &'static str {
    tr(
        "FanSentry is already open in the tray, near the clock.",
        "O FanSentry já está aberto na bandeja, perto do relógio.",
        "FanSentry ya está abierto en la bandeja, cerca del reloj.",
    )
}

/// Does another FanSentry hold this name? "Access denied" also means yes: it runs as administrator.
fn exists(name: PCWSTR) -> bool {
    // SAFETY: plain query; the handle, if any, is closed right away.
    unsafe {
        match OpenMutexW(SYNCHRONIZATION_SYNCHRONIZE, false, name) {
            Ok(m) => {
                let _ = CloseHandle(m);
                true
            }
            Err(e) => e.code() != ERROR_FILE_NOT_FOUND.to_hresult(),
        }
    }
}

/// Prevents anyone from swapping the .exe while the tray runs: the tray opens the window from it,
/// already as administrator and with no new prompt. The real path goes through no links.
fn lock_program() -> std::io::Result<(PathBuf, File)> {
    const READ_ONLY: u32 = 1; // FILE_SHARE_READ: nobody writes, deletes or renames
    let path = fs::canonicalize(std::env::current_exe()?)?;
    let trava = OpenOptions::new()
        .read(true)
        .share_mode(READ_ONLY)
        .open(&path)?;
    Ok((path, trava))
}

fn ask_for_admin(window_only: bool) -> ExitCode {
    let Ok(program) = std::env::current_exe() else {
        return ExitCode::FAILURE;
    };
    // SAFETY: the strings live during the call.
    let r = unsafe {
        ShellExecuteW(
            None,
            w!("runas"),
            &HSTRING::from(program.as_path()),
            &HSTRING::from(if window_only { "--window" } else { "" }),
            None,
            SW_SHOWNORMAL,
        )
    };
    // Values up to 32 are errors, including when the person declines.
    if r.0 as usize > 32 {
        return ExitCode::SUCCESS;
    }
    message(tr("Windows only allows reading the fans as administrator. Open it again and accept the prompt.", "O Windows só libera a leitura das ventoinhas para administrador. Abra de novo e aceite a confirmação.", "Windows solo permite leer los ventiladores al administrador. Ábrelo de nuevo y acepta la confirmación."));
    ExitCode::FAILURE
}

fn message(text: &str) {
    let icon = if text == already_open() {
        MB_ICONINFORMATION
    } else {
        MB_ICONERROR
    };
    // SAFETY: the strings live during the call.
    unsafe { MessageBoxW(None, &HSTRING::from(text), w!("FanSentry"), icon) };
}

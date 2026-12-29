//! FanSentry in the tray: shows temperature and fan speed, warns, records the history and changes
//! the mode when the person asks. It is the only process that commands the laptop.
#![windows_subsystem = "windows"]

mod extras;
mod health;
mod hibernate;
mod number;
mod startup;
mod text;
mod watch;
mod window;

use fansentry_core::mode::Levels;
use fansentry_core::monitor::{self, Connect, Control, Rules, Snapshot};
use fansentry_core::{mark_cleaned, tr, trf, Health, Language, ReadError};
use fansentry_games::{
    command_center_running, load_rules, power_mode, running_apps, save_rules, set_power_mode,
    PowerMode,
};
use fansentry_lights::{LightThemes, OnBattery, Scene};
use fansentry_sim::{Scenario, Simulator};
use fansentry_ui::{LightStatus, ModeLink};
use fansentry_wmi::{
    harden_process, health_path, history_path, load_cool, load_heat_limit, load_hibernate,
    load_language, load_levels, load_light, load_light_battery, load_light_control,
    load_light_status, load_light_themes, load_rescue, load_restart, load_start_custom, load_theme,
    load_tray_number, load_unit, local_timestamp, model, name_in_use, save_cool, save_heat_limit,
    save_hibernate, save_language, save_levels, save_light, save_light_battery, save_light_control,
    save_light_themes, save_rescue, save_restart, save_start_custom, save_theme, save_tray_number,
    save_unit, Laptop, TRAY_NAME,
};
use std::fs::{self, File, OpenOptions};
use std::os::windows::fs::OpenOptionsExt;
use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::{mpsc, Arc, Mutex, PoisonError};
use std::thread;
use std::time::{Duration, Instant};
use windows::core::{w, HSTRING};
use windows::Win32::Foundation::{GetLastError, ERROR_ALREADY_EXISTS};
use windows::Win32::System::Threading::CreateMutexW;
use windows::Win32::UI::HiDpi::{
    SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
};
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::{
    MessageBoxW, MB_ICONERROR, MB_ICONINFORMATION, SW_SHOWNORMAL,
};

fn main() -> ExitCode {
    harden_process();
    let mut arguments: Vec<String> = std::env::args().skip(1).collect();
    if arguments.first().is_some_and(|a| a == watch::WATCH) {
        return watch_tray(&arguments[1..]);
    }
    // Reopened by the watcher, which goes on watching it.
    let watched = arguments.first().is_some_and(|a| a == watch::WATCHED);
    if watched {
        arguments.remove(0);
    }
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
    // The process of the tray that opened this window.
    if let (true, ["--tray", tray, ..]) = (window_only, &list[..]) {
        match tray.parse() {
            Ok(tray) => {
                window::follow_tray(tray);
                list.drain(..2);
            }
            Err(_) => list = vec!["--help"],
        }
    }
    let name = list.get(1).map(|n| n.to_string());
    let simulate = match list[..] {
        [] => None,
        ["--simulate", name] if Scenario::by_name(name).is_some() => Scenario::by_name(name),
        _ => {
            message(tr("Usage: fansentry-tray [--lang en|pt|es] [--simulate idle|load|g-mode|stuck|stopped|gpu-stopped|emergency|cool|hot|silent|faulty|other-model|mode-fails]", "Uso: fansentry-tray [--lang en|pt|es] [--simulate idle|load|g-mode|stuck|stopped|gpu-stopped|emergency|cool|hot|silent|faulty|other-model|mode-fails]", "Uso: fansentry-tray [--lang en|pt|es] [--simulate idle|load|g-mode|stuck|stopped|gpu-stopped|emergency|cool|hot|silent|faulty|other-model|mode-fails]"));
            return ExitCode::from(2);
        }
    };

    // The simulation can run alongside the real monitor.
    let single = match simulate {
        Some(_) => w!("Local\\FanSentryTraySimulated"),
        None => TRAY_NAME,
    };
    // Check before asking for administrator rights, so as not to ask for nothing.
    if !window_only && name_in_use(single) {
        if !watched {
            message(already_open());
        }
        return ExitCode::SUCCESS;
    }

    // Before anything slow, so that nobody swaps the file meanwhile.
    let locked = if window_only {
        None
    } else {
        match lock_program() {
            Ok(p) => Some(p),
            Err(e) => {
                message(&trf!(
                    "Could not protect the program file: {e}",
                    "Não consegui proteger o arquivo do programa: {e}",
                    "No se pudo proteger el archivo del programa: {e}"
                ));
                return ExitCode::FAILURE;
            }
        }
    };

    // Without administrator rights there is no reading: ask Windows and continue in the new process.
    let laptop = match simulate {
        Some(_) => None,
        None => {
            match Laptop::connect() {
                Err(ReadError::NoPermission) => return ask_for_admin(&arguments),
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
    let path = simulate.is_none().then(history_path).flatten();
    let Some((program, _lock)) = locked else {
        let simulated = simulate.is_some();
        let fixed = forced.is_some() || simulated;
        return open_window(connect, path, simulated, fixed, compact);
    };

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
    if !watched {
        watch::start(&program, &arguments);
    }

    let snapshot = Arc::new(Mutex::new(Snapshot::initial()));
    let (controls, queue) = mpsc::channel::<Control>();
    let shared = Arc::clone(&snapshot);
    let rules = match simulate {
        Some(scenario) => Rules {
            conflict: || false,
            rescue: || false,
            restart: || true,
            // The other scenarios show what happens without it.
            cool: if scenario == Scenario::Hot {
                || true
            } else {
                || false
            },
            keep: || true,
            levels: Levels::default,
            start: || false,
            hibernate: || true,
        },
        None => Rules {
            conflict: command_center_running,
            rescue: load_rescue,
            restart: load_restart,
            cool: load_cool,
            keep: || true,
            levels: load_levels,
            // Reopened after a crash, the laptop was not just turned on.
            start: if watched {
                || false
            } else {
                || load_start_custom() && startup::just_signed_in()
            },
            hibernate: || load_hibernate() && hibernate::is_possible(),
        },
    };
    let last = Arc::clone(&snapshot);
    let mut reading = None;
    let result = window::run(program, name, forced, snapshot, controls, |window| {
        reading = Some(thread::spawn(move || {
            monitor::run(connect, path, local_timestamp, &[], rules, queue, |new| {
                // Not left to the window, which may be busy.
                if new.modes.hibernating == Some(0) {
                    window::hibernate(window, simulate.is_some());
                }
                *shared.lock().unwrap_or_else(PoisonError::into_inner) = new;
                window::notify_snapshot(window);
            })
        }));
    });
    // Leaving in the middle of a change would leave the laptop between two modes.
    let began = Instant::now();
    while reading.as_ref().is_some_and(|t| !t.is_finished()) {
        let limit = if window::is_switching(&last) { 10 } else { 1 };
        if began.elapsed() >= Duration::from_secs(limit) {
            break;
        }
        thread::sleep(Duration::from_millis(20));
    }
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

/// Runs as the window, and not as the tray. With `fixed`, the choices of this run are not saved.
fn open_window(
    connect: Connect,
    path: Option<PathBuf>,
    simulated: bool,
    fixed: bool,
    compact: bool,
) -> ExitCode {
    let actions = fansentry_ui::Actions {
        save_language: if fixed { |_| () } else { save_language },
        save_unit: if fixed { |_| () } else { save_unit },
        open_history: window::open_history,
        open_releases: startup::open_releases,
        set_startup: startup::set,
        save_theme: if fixed { |_| () } else { save_theme },
        save_heat_limit: if fixed { |_| () } else { save_heat_limit },
        save_tray_number: if fixed { |_| () } else { save_tray_number },
        save_rescue: if simulated { |_| () } else { save_rescue },
        save_restart: if simulated { |_| () } else { save_restart },
        save_cool: if simulated { |_| () } else { save_cool },
        save_levels: if simulated { |_| () } else { save_levels },
        save_start_custom: if simulated { |_| () } else { save_start_custom },
        save_hibernate: if simulated { |_| () } else { save_hibernate },
        mark_cleaned: if simulated {
            || ()
        } else {
            || {
                if let Some(path) = health_path() {
                    let _ = mark_cleaned(&path, &local_timestamp());
                }
            }
        },
    };
    let saved = fansentry_ui::Saved {
        theme: load_theme(),
        heat_limit: load_heat_limit(),
        tray_number: load_tray_number(),
        rescue: load_rescue(),
        restart: load_restart(),
        cool: load_cool(),
        levels: load_levels(),
        start_custom: load_start_custom(),
        hibernate: hibernate::is_possible().then(load_hibernate),
        compact,
    };
    // A simulation changes neither the real light nor Windows.
    let real = !simulated;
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
    let (model, startup) = if simulated {
        (None, fansentry_ui::Startup::Unavailable)
    } else {
        (model(), startup::state())
    };
    match fansentry_ui::open(fansentry_ui::Setup {
        connect,
        history: path,
        timestamp: local_timestamp,
        simulated,
        model,
        startup,
        saved,
        actions,
        extras,
        health: if simulated {
            || Health::Changed(2)
        } else {
            || {
                health_path().map_or(Health::Learning(0), |path| {
                    fansentry_core::health(&path, &local_timestamp()).0
                })
            }
        },
        // Made-up data must not reach the tray that commands the laptop.
        modes: real.then_some(ModeLink {
            request: window::request_mode,
            status: window::mode_status,
            stay: window::request_stay,
        }),
    }) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            message(&trf!(
                "Could not open the window: {e}",
                "Não consegui abrir a janela: {e}",
                "No se pudo abrir la ventana: {e}"
            ));
            ExitCode::FAILURE
        }
    }
}

/// Runs as the watcher: `arguments` are the number of the tray's process and the tray's own ones.
fn watch_tray(arguments: &[String]) -> ExitCode {
    let Some(tray) = arguments.first().and_then(|n| n.parse().ok()) else {
        return ExitCode::from(2);
    };
    // Locked here too: when the tray ends, its own lock goes with it.
    match lock_program() {
        Ok((program, _lock)) => {
            if watch::run(&program, tray, &arguments[1..]) {
                message(tr(
                    "FanSentry closed several times because of an error and is no longer watching the fans. Open it again.",
                    "O FanSentry fechou várias vezes por causa de um erro e não está mais vigiando as ventoinhas. Abra de novo.",
                    "FanSentry se cerró varias veces por un error y ya no vigila los ventiladores. Ábrelo de nuevo.",
                ));
            }
            ExitCode::SUCCESS
        }
        Err(_) => ExitCode::FAILURE,
    }
}

fn already_open() -> &'static str {
    tr(
        "FanSentry is already open in the tray, near the clock.",
        "O FanSentry já está aberto na bandeja, perto do relógio.",
        "FanSentry ya está abierto en la bandeja, cerca del reloj.",
    )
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

/// `arguments` were already checked, and none of them has spaces.
fn ask_for_admin(arguments: &[String]) -> ExitCode {
    let Ok(program) = std::env::current_exe() else {
        return ExitCode::FAILURE;
    };
    // SAFETY: the strings live during the call.
    let r = unsafe {
        ShellExecuteW(
            None,
            w!("runas"),
            &HSTRING::from(program.as_path()),
            &HSTRING::from(arguments.join(" ")),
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

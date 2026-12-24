//! FanSentry na bandeja: mostra temperatura e rotação, avisa e grava o histórico. Só lê.
#![windows_subsystem = "windows"]

mod janela;
mod texto;

use fansentry_core::monitor::{self, Conectar, Ordem, Retrato};
use fansentry_core::{Erro, Historico};
use fansentry_sim::{Cenario, Simulador};
use fansentry_wmi::{hora_local, proteger_processo, Notebook};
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
    proteger_processo();
    let argumentos: Vec<String> = std::env::args().skip(1).collect();
    let mut lista: Vec<&str> = argumentos.iter().map(String::as_str).collect();
    // A bandeja abre a janela com `--janela`, em outro processo.
    let so_janela = lista.first() == Some(&"--janela");
    if so_janela {
        lista.remove(0);
    }
    let nome = lista.get(1).map(|n| n.to_string());
    let simular = match lista[..] {
        [] => None,
        ["--simular", nome] if Cenario::por_nome(nome).is_some() => Cenario::por_nome(nome),
        _ => {
            mensagem("Uso: fansentry-tray [--simular parado|carga|g-mode|travado|mudo|defeito]");
            return ExitCode::from(2);
        }
    };

    // A simulação pode rodar junto com o monitor de verdade.
    let unico = match simular {
        Some(_) => w!("Local\\FanSentryBandejaSimulada"),
        None => w!("Local\\FanSentryBandeja"),
    };
    // Conferir antes de pedir administrador, para não pedir à toa.
    if !so_janela && existe(unico) {
        mensagem(JA_ABERTO);
        return ExitCode::SUCCESS;
    }

    // Sem administrador não há leitura: pedir a confirmação do Windows e continuar no novo processo.
    let notebook = match simular {
        Some(_) => None,
        None => {
            match Notebook::conectar() {
                Err(Erro::SemPermissao) => return pedir_administrador(so_janela),
                Err(Erro::SemInterface) => {
                    mensagem("Este computador não tem a interface de ventoinhas da Dell que o FanSentry lê.");
                    return ExitCode::FAILURE;
                }
                // Outras falhas podem passar: o monitor tenta de novo e avisa.
                outro => outro.ok(),
            }
        }
    };

    let conectar: Conectar = match simular {
        Some(c) => Box::new(move || Ok(Box::new(Simulador::novo(c)))),
        None => {
            let mut pronto = notebook;
            Box::new(move || match pronto.take() {
                Some(n) => Ok(Box::new(n)),
                None => Ok(Box::new(Notebook::conectar()?)),
            })
        }
    };
    // Números inventados não entram no histórico real.
    let caminho = simular.is_none().then(Historico::caminho_padrao).flatten();
    if so_janela {
        return match fansentry_ui::abrir(conectar, caminho, hora_local, simular.is_some()) {
            Ok(()) => ExitCode::SUCCESS,
            Err(e) => {
                mensagem(&format!("Não consegui abrir a janela: {e}"));
                ExitCode::FAILURE
            }
        };
    }

    // SAFETY: chamadas simples; o identificador do mutex fica aberto até o processo terminar.
    let ja_aberto = unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let m = CreateMutexW(None, false, unico);
        m.is_err() || GetLastError() == ERROR_ALREADY_EXISTS
    };
    if ja_aberto {
        mensagem(JA_ABERTO);
        return ExitCode::SUCCESS;
    }
    let (programa, _trava) = match travar_programa() {
        Ok(p) => p,
        Err(e) => {
            mensagem(&format!("Não consegui proteger o arquivo do programa: {e}"));
            return ExitCode::FAILURE;
        }
    };

    let retrato = Arc::new(Mutex::new(Retrato::inicial()));
    let (ordens, fila) = mpsc::channel::<Ordem>();
    let compartilhado = Arc::clone(&retrato);
    let resultado = janela::rodar(programa, nome, retrato, ordens, move |janela| {
        thread::spawn(move || {
            monitor::rodar(conectar, caminho, hora_local, &[], fila, |novo| {
                *compartilhado.lock().unwrap_or_else(PoisonError::into_inner) = novo;
                janela::avisar_retrato(janela);
            })
        });
    });
    match resultado {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            mensagem(&format!("Não consegui criar o ícone na bandeja: {e}"));
            ExitCode::FAILURE
        }
    }
}

const JA_ABERTO: &str = "O FanSentry já está aberto na bandeja, perto do relógio.";

/// Outro FanSentry tem este nome? "Acesso negado" também é sim: é um aberto como administrador.
fn existe(nome: PCWSTR) -> bool {
    // SAFETY: consulta simples; o identificador, se vier, é fechado em seguida.
    unsafe {
        match OpenMutexW(SYNCHRONIZATION_SYNCHRONIZE, false, nome) {
            Ok(m) => {
                let _ = CloseHandle(m);
                true
            }
            Err(e) => e.code() != ERROR_FILE_NOT_FOUND.to_hresult(),
        }
    }
}

/// Impede que alguém troque o .exe enquanto a bandeja roda: ela abre a janela a partir dele, já
/// como administrador e sem nova confirmação. O caminho real não passa por atalhos.
fn travar_programa() -> std::io::Result<(PathBuf, File)> {
    const SO_LEITURA: u32 = 1; // FILE_SHARE_READ: ninguém escreve, apaga ou renomeia
    let caminho = fs::canonicalize(std::env::current_exe()?)?;
    let trava = OpenOptions::new()
        .read(true)
        .share_mode(SO_LEITURA)
        .open(&caminho)?;
    Ok((caminho, trava))
}

fn pedir_administrador(so_janela: bool) -> ExitCode {
    let Ok(programa) = std::env::current_exe() else {
        return ExitCode::FAILURE;
    };
    // SAFETY: os textos vivem durante a chamada.
    let r = unsafe {
        ShellExecuteW(
            None,
            w!("runas"),
            &HSTRING::from(programa.as_path()),
            &HSTRING::from(if so_janela { "--janela" } else { "" }),
            None,
            SW_SHOWNORMAL,
        )
    };
    // Valores até 32 são erros, inclusive quando a pessoa recusa.
    if r.0 as usize > 32 {
        return ExitCode::SUCCESS;
    }
    mensagem("O Windows só libera a leitura das ventoinhas para administrador. Abra de novo e aceite a confirmação.");
    ExitCode::FAILURE
}

fn mensagem(texto: &str) {
    let icone = if texto == JA_ABERTO {
        MB_ICONINFORMATION
    } else {
        MB_ICONERROR
    };
    // SAFETY: os textos vivem durante a chamada.
    unsafe { MessageBoxW(None, &HSTRING::from(texto), w!("FanSentry"), icone) };
}

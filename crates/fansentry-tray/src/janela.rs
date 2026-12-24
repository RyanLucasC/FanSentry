//! Conversa com a bandeja do Windows por uma janela que nunca aparece.

use crate::texto;
use fansentry_core::monitor::{Ordem, Retrato, Vigia};
use fansentry_core::{Estado, Historico};
use fansentry_ui::icone::carregar_icone;
use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::process::{Child, Command};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};
use windows::core::{w, Result, HSTRING, PCWSTR};
use windows::Win32::Foundation::{ERROR_SUCCESS, HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Registry::{RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_DWORD};
use windows::Win32::System::RemoteDesktop::{
    WTSRegisterSessionNotification, WTSUnRegisterSessionNotification, NOTIFY_FOR_THIS_SESSION,
};
use windows::Win32::System::SystemInformation::GetSystemWindowsDirectoryW;
use windows::Win32::UI::Shell::{
    Shell_NotifyIconW, NIF_ICON, NIF_INFO, NIF_MESSAGE, NIF_SHOWTIP, NIF_TIP, NIIF_WARNING,
    NIM_ADD, NIM_DELETE, NIM_MODIFY, NOTIFYICONDATAW,
};
use windows::Win32::UI::WindowsAndMessaging::*;

/// Com a ventoinha travada, repete o aviso: a primeira notificação pode passar sem ser vista.
const REPETIR: Duration = Duration::from_secs(300);
const TEMPO_VIGIA: usize = 1;
const TEMPO_ABRIR: usize = 2;
const MSG_ICONE: u32 = WM_APP + 1;
pub const MSG_RETRATO: u32 = WM_APP + 2;
const CMD_HISTORICO: usize = 1;
const CMD_SAIR: usize = 2;
const CMD_ABRIR: usize = 3;
const DESBLOQUEOU: usize = 8; // WTS_SESSION_UNLOCK

const ICONE_NORMAL: &[u8] = include_bytes!("../../../docs/marca/bandeja-normal.ico");
const ICONE_CLARO: &[u8] = include_bytes!("../../../docs/marca/bandeja-normal-claro.ico");
const ICONE_ALERTA: &[u8] = include_bytes!("../../../docs/marca/bandeja-alerta.ico");

struct Bandeja {
    janela: HWND,
    /// Dados inventados: todo texto precisa dizer isso.
    simulado: bool,
    /// Janela principal, em outro processo para devolver a memória ao fechar.
    aberta: RefCell<Option<Child>>,
    /// Argumentos que a janela recebe.
    argumentos: Vec<String>,
    /// Este programa, no caminho real e bloqueado contra troca.
    programa: PathBuf,
    vigia: RefCell<Vigia>,
    avisado_em: Cell<Instant>,
    retrato: Arc<Mutex<Retrato>>,
    ordens: Sender<Ordem>,
    /// Mensagem que o Explorer manda quando reinicia e perde os ícones.
    explorer_voltou: u32,
    icone: Cell<HICON>,
    /// Alerta e tema do ícone atual, para só trocar quando mudar.
    aparencia: Cell<Option<(bool, bool)>>,
    dica: RefCell<String>,
    avisado: Cell<Estado>,
}

/// Cria a bandeja e atende o Windows até o usuário sair. `pronta` recebe a janela.
pub fn rodar(
    programa: PathBuf,
    simulado: Option<String>,
    retrato: Arc<Mutex<Retrato>>,
    ordens: Sender<Ordem>,
    pronta: impl FnOnce(isize),
) -> Result<()> {
    // SAFETY: tudo acontece nesta thread. `bandeja` só é liberada depois do fim do laço de
    // mensagens, quando a janela já foi destruída e não chama mais `atender`.
    unsafe {
        let modulo = GetModuleHandleW(None)?;
        let classe = w!("FanSentryBandeja");
        RegisterClassW(&WNDCLASSW {
            lpfnWndProc: Some(atender),
            hInstance: modulo.into(),
            lpszClassName: classe,
            ..Default::default()
        });
        let janela = CreateWindowExW(
            Default::default(),
            classe,
            w!("FanSentry (bandeja)"),
            WS_OVERLAPPED,
            0,
            0,
            0,
            0,
            None,
            None,
            Some(modulo.into()),
            None,
        )?;
        let bandeja = Box::new(Bandeja {
            janela,
            simulado: simulado.is_some(),
            aberta: RefCell::default(),
            programa,
            vigia: RefCell::default(),
            avisado_em: Cell::new(Instant::now()),
            argumentos: ["--janela".to_string()]
                .into_iter()
                .chain(simulado.into_iter().flat_map(|c| ["--simular".into(), c]))
                .collect(),
            retrato,
            ordens,
            explorer_voltou: RegisterWindowMessageW(w!("TaskbarCreated")),
            icone: Cell::default(),
            aparencia: Cell::default(),
            dica: RefCell::default(),
            avisado: Cell::new(Estado::Normal),
        });
        SetWindowLongPtrW(janela, GWLP_USERDATA, &*bandeja as *const Bandeja as isize);
        // Como administrador, o Windows barra esta mensagem do Explorer se não for liberada.
        let _ = ChangeWindowMessageFilterEx(janela, bandeja.explorer_voltou, MSGFLT_ALLOW, None);
        // Sem isso só se perde o aviso repetido ao desbloquear a tela.
        let _ = WTSRegisterSessionNotification(janela, NOTIFY_FOR_THIS_SESSION);
        bandeja.atualizar(true);
        pronta(janela.0 as isize);
        SetTimer(Some(janela), TEMPO_VIGIA, 10_000, None);

        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).0 > 0 {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        let _ = DestroyIcon(bandeja.icone.get());
    }
    Ok(())
}

/// Avisa a janela, de qualquer thread, que há um retrato novo.
pub fn avisar_retrato(janela: isize) {
    // SAFETY: PostMessageW aceita chamadas de outras threads; janela inválida só devolve erro.
    let _ = unsafe {
        PostMessageW(
            Some(HWND(janela as *mut _)),
            MSG_RETRATO,
            WPARAM(0),
            LPARAM(0),
        )
    };
}

extern "system" fn atender(janela: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    // SAFETY: o ponteiro é nulo ou aponta para a `Bandeja` viva em `rodar`, na mesma thread.
    let bandeja = unsafe { (GetWindowLongPtrW(janela, GWLP_USERDATA) as *const Bandeja).as_ref() };
    if let Some(b) = bandeja {
        match msg {
            MSG_RETRATO => {
                b.vigia.borrow_mut().chegou(Instant::now());
                b.atualizar(false);
            }
            WM_TIMER if w.0 == TEMPO_ABRIR => {
                // SAFETY: relógio criado por esta mesma janela.
                let _ = unsafe { KillTimer(Some(janela), TEMPO_ABRIR) };
                b.abrir();
            }
            WM_TIMER => b.conferir_monitor(),
            MSG_ICONE if l.0 as u32 == WM_RBUTTONUP => b.menu(),
            MSG_ICONE if l.0 as u32 == WM_LBUTTONUP => b.abrir(),
            WM_POWERBROADCAST => {
                let ordem = match w.0 as u32 {
                    PBT_APMSUSPEND => Some(Ordem::Suspender),
                    PBT_APMRESUMEAUTOMATIC => Some(Ordem::Retomar),
                    _ => None,
                };
                if let Some(o) = ordem {
                    let _ = b.ordens.send(o);
                }
                return LRESULT(1);
            }
            // Um aviso dado com a tela bloqueada pode ter passado despercebido.
            WM_WTSSESSION_CHANGE if w.0 == DESBLOQUEOU => {
                b.avisado.set(Estado::Normal);
                b.atualizar(false);
            }
            WM_SETTINGCHANGE => b.atualizar(false),
            WM_CLOSE | WM_DESTROY => b.sair(msg == WM_CLOSE),
            m if m == b.explorer_voltou => b.atualizar(true),
            // SAFETY: repassa os mesmos argumentos recebidos do Windows.
            _ => return unsafe { DefWindowProcW(janela, msg, w, l) },
        }
        return LRESULT(0);
    }
    // SAFETY: idem.
    unsafe { DefWindowProcW(janela, msg, w, l) }
}

impl Bandeja {
    fn dados(&self) -> NOTIFYICONDATAW {
        NOTIFYICONDATAW {
            cbSize: size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: self.janela,
            uID: 1,
            ..Default::default()
        }
    }

    fn retrato(&self) -> Retrato {
        self.retrato
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    fn marcar(&self, texto: String) -> String {
        if self.simulado {
            format!("[Simulação] {texto}")
        } else {
            texto
        }
    }

    fn conferir_monitor(&self) {
        let aviso = self.vigia.borrow_mut().conferir(Instant::now());
        if let Some(r) = aviso {
            *self.retrato.lock().unwrap_or_else(PoisonError::into_inner) = r;
            self.atualizar(false);
        }
    }

    fn atualizar(&self, criar: bool) {
        let r = self.retrato();
        let mut d = self.dados();
        d.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP | NIF_SHOWTIP;
        d.uCallbackMessage = MSG_ICONE;

        let aparencia = (r.estado == Estado::Travada, barra_clara());
        let trocar = self.aparencia.get() != Some(aparencia);
        if trocar {
            let arquivo = match aparencia {
                (true, _) => ICONE_ALERTA,
                (_, true) => ICONE_CLARO,
                _ => ICONE_NORMAL,
            };
            if let Ok(novo) = carregar_icone(arquivo, SM_CXSMICON) {
                let antigo = self.icone.replace(novo);
                self.aparencia.set(Some(aparencia));
                d.hIcon = novo;
                self.enviar(criar, &d);
                // SAFETY: a bandeja já usa a cópia do ícone novo.
                let _ = unsafe { DestroyIcon(antigo) };
            }
        }
        d.hIcon = self.icone.get();
        let dica = self.marcar(texto::dica(&r));
        if criar || trocar || *self.dica.borrow() != dica {
            copiar(&dica, &mut d.szTip);
            self.dica.replace(dica);
            // Depois de uma criação com ícone novo, aqui é só uma atualização.
            self.enviar(criar && !trocar, &d);
        }

        let repetir = r.estado == Estado::Travada && self.avisado_em.get().elapsed() >= REPETIR;
        if r.estado != self.avisado.get() || repetir {
            // Suspeita não apaga um aviso já dado, para não repetir a mesma notificação.
            if r.estado != Estado::Suspeita {
                self.avisado.set(r.estado);
            }
            if let Some((titulo, mensagem)) = texto::aviso(&r) {
                let mut d = self.dados();
                d.uFlags = NIF_INFO;
                d.dwInfoFlags = NIIF_WARNING;
                self.avisado_em.set(Instant::now());
                copiar(&self.marcar(titulo.into()), &mut d.szInfoTitle);
                copiar(&mensagem, &mut d.szInfo);
                self.enviar(false, &d);
            }
        }
    }

    fn enviar(&self, criar: bool, d: &NOTIFYICONDATAW) {
        let acao = if criar { NIM_ADD } else { NIM_MODIFY };
        // SAFETY: `d` está preenchido, com o tamanho certo em cbSize.
        let deu_certo = unsafe { Shell_NotifyIconW(acao, d) }.as_bool();
        if !deu_certo && !criar {
            // A bandeja ainda não existia (início do Windows, por exemplo): criar agora.
            // SAFETY: idem.
            let _ = unsafe { Shell_NotifyIconW(NIM_ADD, d) };
        }
    }

    fn menu(&self) {
        // SAFETY: o menu é criado, usado e destruído aqui; os textos vivem durante as chamadas.
        unsafe {
            let Ok(menu) = CreatePopupMenu() else { return };
            if self.simulado {
                let _ = AppendMenuW(menu, MF_STRING | MF_DISABLED, 0, w!("Simulação"));
            }
            for linha in texto::linhas(&self.retrato()) {
                // `&` vira sublinhado em menus; dobrado, aparece normal.
                let t = HSTRING::from(linha.replace('&', "&&"));
                let _ = AppendMenuW(menu, MF_STRING | MF_DISABLED, 0, &t);
            }
            let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
            let _ = AppendMenuW(menu, MF_STRING, CMD_ABRIR, w!("Abrir FanSentry"));
            let _ = AppendMenuW(
                menu,
                MF_STRING,
                CMD_HISTORICO,
                w!("Abrir pasta do histórico"),
            );
            let _ = AppendMenuW(menu, MF_STRING, CMD_SAIR, w!("Sair"));
            let mut p = POINT::default();
            let _ = GetCursorPos(&mut p);
            // Sem trazer a janela para frente, o menu não fecha ao clicar fora.
            let _ = SetForegroundWindow(self.janela);
            let escolha = TrackPopupMenu(
                menu,
                TPM_RETURNCMD | TPM_NONOTIFY | TPM_RIGHTBUTTON,
                p.x,
                p.y,
                None,
                self.janela,
                None,
            );
            let _ = DestroyMenu(menu);
            match escolha.0 as usize {
                CMD_ABRIR => self.abrir(),
                CMD_HISTORICO => abrir_historico(),
                CMD_SAIR => self.sair(true),
                _ => {}
            }
        }
    }

    /// Abre a janela ou traz para a frente a que já está aberta.
    fn abrir(&self) {
        // Trazer outra janela para a frente pode entregar um segundo clique aqui no meio.
        let Ok(mut aberta) = self.aberta.try_borrow_mut() else {
            return;
        };
        if let Some(Ok(None)) = aberta.as_mut().map(Child::try_wait) {
            // SAFETY: consulta e foco; janela inexistente só devolve erro.
            unsafe {
                let janela = FindWindowW(None, &HSTRING::from(fansentry_ui::titulo(self.simulado)))
                    .ok()
                    .filter(|j| IsWindowVisible(*j).as_bool());
                if let Some(j) = janela {
                    let _ = ShowWindow(j, SW_RESTORE);
                    let _ = SetForegroundWindow(j);
                } else {
                    // Ainda abrindo ou já fechando: tentar de novo em vez de perder o clique.
                    SetTimer(Some(self.janela), TEMPO_ABRIR, 700, None);
                }
            }
            return;
        }
        match Command::new(&self.programa).args(&self.argumentos).spawn() {
            Ok(filha) => *aberta = Some(filha),
            Err(e) => {
                let mut d = self.dados();
                d.uFlags = NIF_INFO;
                d.dwInfoFlags = NIIF_WARNING;
                copiar("Não consegui abrir a janela", &mut d.szInfoTitle);
                copiar(&e.to_string(), &mut d.szInfo);
                self.enviar(false, &d);
            }
        }
    }

    fn sair(&self, destruir: bool) {
        // SAFETY: remove o ícone e destrói a própria janela, na thread que a criou.
        unsafe {
            if destruir {
                let _ = DestroyWindow(self.janela);
                return;
            }
            // "Sair" fecha tudo. A janela só lê, então encerrar no meio não deixa nada pendente.
            if let Ok(mut aberta) = self.aberta.try_borrow_mut() {
                if let Some(mut filha) = aberta.take() {
                    let _ = filha.kill();
                }
            }
            let _ = self.ordens.send(Ordem::Encerrar);
            let _ = Shell_NotifyIconW(NIM_DELETE, &self.dados());
            let _ = WTSUnRegisterSessionNotification(self.janela);
            PostQuitMessage(0);
        }
    }
}

fn copiar(texto_: &str, destino: &mut [u16]) {
    let cortado = texto::cortar(texto_, destino.len() - 1);
    destino.fill(0);
    for (d, c) in destino.iter_mut().zip(cortado.encode_utf16()) {
        *d = c;
    }
}

fn abrir_historico() {
    let Some(pasta) = Historico::caminho_padrao().and_then(|c| Some(c.parent()?.to_path_buf()))
    else {
        return;
    };
    // Pelo Explorador, com caminho completo: "abrir" a pasta direto, como administrador, poderia
    // executar um arquivo de mesmo nome deixado ali. O Explorador abre com o usuário comum.
    let mut windows = [0u16; 260];
    // SAFETY: a função recebe o tamanho real do destino.
    let n = unsafe { GetSystemWindowsDirectoryW(Some(&mut windows)) } as usize;
    if let Some(raiz) = windows.get(..n).filter(|r| !r.is_empty()) {
        let explorador = PathBuf::from(String::from_utf16_lossy(raiz)).join("explorer.exe");
        let _ = Command::new(explorador).arg(pasta).spawn();
    }
}

/// Verdadeiro quando a barra de tarefas usa o tema claro.
fn barra_clara() -> bool {
    let (mut valor, mut bytes) = (0u32, 4u32);
    // SAFETY: `bytes` informa o tamanho real de `valor`.
    let r = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize"),
            w!("SystemUsesLightTheme"),
            RRF_RT_REG_DWORD,
            None,
            Some((&raw mut valor).cast()),
            Some(&mut bytes),
        )
    };
    r == ERROR_SUCCESS && valor == 1
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn icones_da_bandeja_abrem() {
        for ico in [ICONE_NORMAL, ICONE_CLARO, ICONE_ALERTA] {
            assert!(carregar_icone(ico, SM_CXSMICON).is_ok());
        }
    }
}

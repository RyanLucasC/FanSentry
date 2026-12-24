//! Única parte do FanSentry que fala com o hardware, pela interface da Dell no Windows (WMI).
//!
//! Só aceita [`Consulta`], a lista fechada de leituras do núcleo.

use fansentry_core::{Consulta, Erro, Fonte};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::thread;
use std::time::{Duration, Instant};
use windows::core::{w, BSTR, PCWSTR};
use windows::Win32::Foundation::{ERROR_SUCCESS, E_ACCESSDENIED};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoSetProxyBlanket, CoUninitialize, CLSCTX_INPROC_SERVER,
    COINIT_MULTITHREADED, EOAC_NONE, RPC_C_AUTHN_LEVEL_CALL, RPC_C_IMP_LEVEL_IMPERSONATE,
};
use windows::Win32::System::LibraryLoader::{
    SetDefaultDllDirectories, LOAD_LIBRARY_SEARCH_SYSTEM32,
};
use windows::Win32::System::Registry::{RegGetValueW, HKEY_LOCAL_MACHINE, RRF_RT_REG_SZ};
use windows::Win32::System::Rpc::{RPC_C_AUTHN_WINNT, RPC_C_AUTHZ_NONE};
use windows::Win32::System::SystemInformation::GetLocalTime;
use windows::Win32::System::Threading::{
    ProcessExtensionPointDisablePolicy, ProcessImageLoadPolicy, ProcessRedirectionTrustPolicy,
    SetProcessMitigationPolicy,
};
use windows::Win32::System::Variant::VARIANT;
use windows::Win32::System::Wmi::{
    IWbemClassObject, IWbemLocator, IWbemServices, WbemLocator, WBEM_E_ACCESS_DENIED,
    WBEM_E_INVALID_CLASS, WBEM_E_INVALID_NAMESPACE, WBEM_E_NOT_FOUND, WBEM_FLAG_FORWARD_ONLY,
    WBEM_FLAG_RETURN_IMMEDIATELY,
};

/// Tempo máximo para conectar ou para cada leitura.
const ESPERA: Duration = Duration::from_secs(5);
/// Pausa antes de reconectar. Dobra a cada falha, porque cada tentativa pode deixar uma thread presa.
const RECONECTAR: Duration = Duration::from_secs(60);
/// Erros seguidos do Windows que indicam conexão perdida (serviço de WMI reiniciado, por exemplo).
const CONEXAO_PERDIDA: u32 = 3;
const CLASSE: &str = "AWCCWmiMethodFunction";

struct Pedido {
    consulta: Consulta,
    argumento: u8,
    resposta: Sender<Result<u32, Erro>>,
}

/// Conexão com o notebook. As chamadas rodam em outra thread, para que uma
/// interface travada não trave o programa.
pub struct Notebook {
    pedidos: Sender<Pedido>,
    /// Até quando não insistir. A thread antiga pode estar presa: não mandar mais nada a ela.
    pausa_ate: Option<Instant>,
    /// Vezes seguidas sem resposta.
    silencios: u32,
    /// Erros seguidos do Windows.
    erros: u32,
}

impl Notebook {
    pub fn conectar() -> Result<Notebook, Erro> {
        Ok(Notebook::com(iniciar()?))
    }

    fn com(pedidos: Sender<Pedido>) -> Notebook {
        Notebook {
            pedidos,
            pausa_ate: None,
            silencios: 0,
            erros: 0,
        }
    }

    fn pausar(&mut self) {
        self.pausa_ate = Some(Instant::now() + RECONECTAR * 2u32.pow(self.silencios.min(5)));
        self.silencios += 1;
    }
}

fn iniciar() -> Result<Sender<Pedido>, Erro> {
    let (pedidos, fila) = mpsc::channel::<Pedido>();
    let (avisar, pronto) = mpsc::channel();
    thread::Builder::new()
        .name("wmi".into())
        .spawn(move || trabalhar(fila, avisar))
        .map_err(|e| Erro::Sistema(e.to_string()))?;
    esperar(&pronto)?;
    Ok(pedidos)
}

impl Fonte for Notebook {
    fn consultar(&mut self, consulta: Consulta, argumento: u8) -> Result<u32, Erro> {
        if let Some(ate) = self.pausa_ate {
            if Instant::now() < ate {
                return Err(Erro::SemResposta);
            }
            match iniciar() {
                Ok(p) => self.pedidos = p,
                Err(e) => {
                    self.pausar();
                    return Err(e);
                }
            }
            self.pausa_ate = None;
            self.erros = 0;
        }
        let (resposta, chegada) = mpsc::channel();
        let pedido = Pedido {
            consulta,
            argumento,
            resposta,
        };
        let resultado = match self.pedidos.send(pedido) {
            Ok(()) => esperar(&chegada),
            Err(_) => Err(Erro::SemResposta),
        };
        match &resultado {
            Err(Erro::SemResposta) => self.pausar(),
            Err(Erro::Sistema(_)) => {
                self.erros += 1;
                if self.erros >= CONEXAO_PERDIDA {
                    self.pausa_ate = Some(Instant::now() + ESPERA);
                }
            }
            _ => (self.silencios, self.erros) = (0, 0),
        }
        resultado
    }
}

fn esperar<T>(canal: &Receiver<Result<T, Erro>>) -> Result<T, Erro> {
    match canal.recv_timeout(ESPERA) {
        Ok(resultado) => resultado,
        Err(RecvTimeoutError::Timeout | RecvTimeoutError::Disconnected) => Err(Erro::SemResposta),
    }
}

/// Encerra o COM da thread por último, depois de soltar os objetos.
struct Com;
impl Drop for Com {
    fn drop(&mut self) {
        // SAFETY: só existe depois de um CoInitializeEx bem-sucedido nesta mesma thread.
        unsafe { CoUninitialize() }
    }
}

fn trabalhar(fila: Receiver<Pedido>, avisar: Sender<Result<(), Erro>>) {
    // SAFETY: chamada na própria thread, com o CoUninitialize correspondente em `Com`.
    if let Err(e) = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.ok() {
        let _ = avisar.send(Err(traduzir(e)));
        return;
    }
    let _com = Com;
    let conexao = match Conexao::abrir() {
        Ok(c) => c,
        Err(e) => {
            let _ = avisar.send(Err(traduzir(e)));
            return;
        }
    };
    if avisar.send(Ok(())).is_err() {
        return;
    }
    for p in fila {
        let r = conexao.chamar(p.consulta, p.argumento).map_err(traduzir);
        let _ = p.resposta.send(r);
    }
}

fn traduzir(e: windows::core::Error) -> Erro {
    let codigo = e.code().0;
    if codigo == WBEM_E_ACCESS_DENIED.0 || codigo == E_ACCESSDENIED.0 {
        Erro::SemPermissao
    } else if [
        WBEM_E_INVALID_CLASS.0,
        WBEM_E_INVALID_NAMESPACE.0,
        WBEM_E_NOT_FOUND.0,
    ]
    .contains(&codigo)
    {
        Erro::SemInterface
    } else {
        Erro::Sistema(format!("{} (0x{codigo:08X})", e.message().trim()))
    }
}

struct Conexao {
    servico: IWbemServices,
    classe: IWbemClassObject,
    instancia: BSTR,
}

impl Conexao {
    fn abrir() -> windows::core::Result<Conexao> {
        // SAFETY: COM já iniciado nesta thread; todos os ponteiros apontam para variáveis locais vivas.
        unsafe {
            let localizador: IWbemLocator =
                CoCreateInstance(&WbemLocator, None, CLSCTX_INPROC_SERVER)?;
            let vazio = BSTR::new();
            let servico = localizador.ConnectServer(
                &BSTR::from("ROOT\\WMI"),
                &vazio,
                &vazio,
                &vazio,
                0,
                &vazio,
                None,
            )?;
            CoSetProxyBlanket(
                &servico,
                RPC_C_AUTHN_WINNT,
                RPC_C_AUTHZ_NONE,
                None,
                RPC_C_AUTHN_LEVEL_CALL,
                RPC_C_IMP_LEVEL_IMPERSONATE,
                None,
                EOAC_NONE,
            )?;
            let mut classe = None;
            servico.GetObject(
                &BSTR::from(CLASSE),
                Default::default(),
                None,
                Some(&mut classe),
                None,
            )?;
            let nao_achou =
                || windows::core::Error::from_hresult(windows::core::HRESULT(WBEM_E_NOT_FOUND.0));
            let classe = classe.ok_or_else(nao_achou)?;

            let lista = servico.CreateInstanceEnum(
                &BSTR::from(CLASSE),
                WBEM_FLAG_FORWARD_ONLY | WBEM_FLAG_RETURN_IMMEDIATELY,
                None,
            )?;
            let (mut itens, mut quantos) = ([None], 0);
            lista
                .Next(ESPERA.as_millis() as i32, &mut itens, &mut quantos)
                .ok()?;
            let item = itens[0].take().ok_or_else(nao_achou)?;
            let mut caminho = VARIANT::default();
            item.Get(w!("__PATH"), 0, &mut caminho, None, None)?;
            Ok(Conexao {
                servico,
                classe,
                instancia: BSTR::try_from(&caminho)?,
            })
        }
    }

    fn chamar(&self, consulta: Consulta, argumento: u8) -> windows::core::Result<u32> {
        let metodo = BSTR::from(consulta.par().0);
        // SAFETY: COM ativo nesta thread; os objetos e ponteiros locais vivem até o fim do bloco.
        unsafe {
            let mut molde = None;
            self.classe
                .GetMethod(PCWSTR(metodo.as_ptr()), 0, &mut molde, std::ptr::null_mut())?;
            let faltou =
                || windows::core::Error::from_hresult(windows::core::HRESULT(WBEM_E_NOT_FOUND.0));
            let entrada = molde.ok_or_else(faltou)?.SpawnInstance(0)?;
            let numero = VARIANT::from(consulta.empacotar(argumento) as i32);
            entrada.Put(w!("arg2"), 0, &numero, 0)?;
            let mut saida = None;
            self.servico.ExecMethod(
                &self.instancia,
                &metodo,
                Default::default(),
                None,
                &entrada,
                Some(&mut saida),
                None,
            )?;
            let mut resultado = VARIANT::default();
            saida
                .ok_or_else(faltou)?
                .Get(w!("argr"), 0, &mut resultado, None, None)?;
            // O WMI entrega uint32 como inteiro com sinal: -1 é o 0xFFFFFFFF do firmware.
            Ok(i32::try_from(&resultado)? as u32)
        }
    }
}

/// Reforça o processo antes de qualquer outra coisa. Chamar na primeira linha do programa.
///
/// Recusas são ignoradas: versões antigas do Windows não conhecem todas as proteções.
pub fn proteger_processo() {
    const REMOTO_E_PREFERIR_SYSTEM32: u32 = 0b101;
    const SIM: u32 = 1;
    // SAFETY: cada política recebe um número de 32 bits, com o tamanho informado.
    unsafe {
        // Bibliotecas só da System32: ninguém consegue pôr uma falsa ao lado do programa.
        let _ = SetDefaultDllDirectories(LOAD_LIBRARY_SEARCH_SYSTEM32);
        for (politica, valor) in [
            (ProcessImageLoadPolicy, REMOTO_E_PREFERIR_SYSTEM32),
            // Impede ganchos antigos que carregam código de outros programas aqui dentro.
            (ProcessExtensionPointDisablePolicy, SIM),
            // Não segue junções criadas por quem não é administrador (Windows 11).
            (ProcessRedirectionTrustPolicy, SIM),
        ] {
            let _ = SetProcessMitigationPolicy(politica, (&raw const valor).cast(), 4);
        }
    }
}

/// Modelo informado pela BIOS, por exemplo "Dell G15 5515".
pub fn modelo() -> Option<String> {
    let mut texto = [0u16; 128];
    let mut bytes = size_of_val(&texto) as u32;
    // SAFETY: `bytes` informa o tamanho real de `texto`, e a função não escreve além dele.
    let r = unsafe {
        RegGetValueW(
            HKEY_LOCAL_MACHINE,
            w!("HARDWARE\\DESCRIPTION\\System\\BIOS"),
            w!("SystemProductName"),
            RRF_RT_REG_SZ,
            None,
            Some(texto.as_mut_ptr().cast()),
            Some(&mut bytes),
        )
    };
    let nome = String::from_utf16_lossy(texto.split(|c| *c == 0).next()?);
    (r == ERROR_SUCCESS && !nome.trim().is_empty()).then(|| nome.trim().to_string())
}

/// Data e hora local, no formato `2026-12-24 07:30:00`.
pub fn hora_local() -> String {
    // SAFETY: a função apenas devolve uma estrutura preenchida.
    let t = unsafe { GetLocalTime() };
    format!(
        "{:04}-{:02}-{:02} {:02}:{:02}:{:02}",
        t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hora_tem_o_formato_do_historico() {
        assert_eq!(hora_local().len(), 19);
    }

    #[test]
    fn interface_que_nao_responde_vira_erro_e_nao_insiste() {
        // Thread que recebe o pedido e nunca responde, como um WMI travado e já encerrado.
        let (pedidos, fila) = mpsc::channel::<Pedido>();
        thread::spawn(move || drop(fila.recv()));
        let mut n = Notebook::com(pedidos);
        assert_eq!(
            n.consultar(Consulta::Temperatura, 1),
            Err(Erro::SemResposta)
        );
        let ate = n.pausa_ate.expect("deveria marcar uma pausa");
        assert_eq!(
            n.consultar(Consulta::Temperatura, 1),
            Err(Erro::SemResposta)
        );
        assert_eq!(n.pausa_ate, Some(ate), "não deveria tentar de novo já");
    }

    #[test]
    fn conexao_perdida_pede_reconexao() {
        let (pedidos, fila) = mpsc::channel::<Pedido>();
        thread::spawn(move || {
            for p in fila {
                let _ = p.resposta.send(Err(Erro::Sistema("RPC".into())));
            }
        });
        let mut n = Notebook::com(pedidos);
        for vez in 1..=CONEXAO_PERDIDA {
            assert!(n.consultar(Consulta::Temperatura, 1).is_err());
            assert_eq!(n.pausa_ate.is_some(), vez == CONEXAO_PERDIDA);
        }
    }
}

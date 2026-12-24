//! Leitura em segundo plano, para a bandeja e a janela. Só entrega retratos.

use crate::{Detector, Erro, Estado, Fonte, Historico, Inventario, Leitura};
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::time::{Duration, Instant};

const INTERVALO: Duration = Duration::from_secs(2);
/// Depois de acordar, o firmware leva um tempo para voltar a responder direito.
const DESCANSO: Duration = Duration::from_secs(10);

/// Enquanto não conecta, de quanto em quanto tempo repete o aviso de falha.
const SEM_CONEXAO: Duration = Duration::from_secs(10);
/// Se o Windows desistir de dormir, volta a ler sozinho depois disso.
const SONO_MAXIMO: Duration = Duration::from_secs(30);
/// Silêncio maior que isso significa que o monitor parou. Quem mostra os dados precisa avisar.
pub const SILENCIO: Duration = Duration::from_secs(60);

pub enum Ordem {
    Suspender,
    Retomar,
    Encerrar,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Retrato {
    pub leitura: Leitura,
    pub estado: Estado,
    pub problema: Option<String>,
}

impl Retrato {
    pub fn inicial() -> Retrato {
        Retrato {
            leitura: Leitura::default(),
            estado: Estado::Normal,
            problema: Some("Conectando...".into()),
        }
    }
}

/// Vigia o próprio monitor: se ele parar, os últimos números não podem continuar na tela como atuais.
pub struct Vigia {
    ultimo: Instant,
    batida: Instant,
}

impl Default for Vigia {
    fn default() -> Vigia {
        Vigia {
            ultimo: Instant::now(),
            batida: Instant::now(),
        }
    }
}

impl Vigia {
    pub fn chegou(&mut self, agora: Instant) {
        self.ultimo = agora;
    }

    /// Chamar a cada poucos segundos. Devolve o aviso quando o monitor está mudo.
    pub fn conferir(&mut self, agora: Instant) -> Option<Retrato> {
        // Se a própria conferência atrasou, foi o notebook que dormiu, não o monitor.
        if agora.saturating_duration_since(self.batida) > SONO_MAXIMO {
            self.ultimo = agora;
        }
        self.batida = agora;
        (agora.saturating_duration_since(self.ultimo) > SILENCIO).then(|| Retrato {
            leitura: Leitura::default(),
            estado: Estado::SemLeitura,
            problema: Some("o monitor parou; feche e abra o FanSentry".into()),
        })
    }
}

pub type Conectar = Box<dyn FnMut() -> Result<Box<dyn Fonte>, Erro> + Send>;

/// `passado` traz leituras recentes com a idade de cada uma, da mais antiga para a mais nova.
/// Roda até receber `Encerrar` ou até o dono das ordens sumir.
pub fn rodar(
    mut conectar: Conectar,
    caminho: Option<PathBuf>,
    hora: fn() -> String,
    passado: &[(Duration, Leitura)],
    ordens: Receiver<Ordem>,
    entregar: impl Fn(Retrato),
) {
    let inicio = Instant::now();
    let mut detector = Detector::default();
    let base = passado.first().map_or(Duration::ZERO, |(idade, _)| *idade);
    for (idade, leitura) in passado {
        detector.observar(base.saturating_sub(*idade), leitura);
    }
    let mut aberta: Option<(Box<dyn Fonte>, Inventario)> = None;
    let mut historico = None;
    // Cada tentativa pode deixar uma thread presa no Windows: o intervalo dobra, até meia hora.
    let (mut tentativas, mut proxima, mut motivo) = (0u32, Duration::ZERO, Erro::SemResposta);
    loop {
        if aberta.is_none() && inicio.elapsed() >= proxima {
            let nova = conectar().and_then(|mut f| {
                let i = Inventario::descobrir(f.as_mut())?;
                Ok((f, i))
            });
            match nova {
                Ok(c) => {
                    aberta = Some(c);
                    tentativas = 0;
                }
                Err(e) => {
                    let pausa = SEM_CONEXAO * 2u32.pow(tentativas.min(8));
                    proxima = inicio.elapsed() + pausa.min(Duration::from_secs(1_800));
                    tentativas += 1;
                    motivo = e;
                }
            }
        }
        let (leitura, mut espera) = match &mut aberta {
            Some((fonte, inventario)) => (Leitura::obter(fonte.as_mut(), inventario), INTERVALO),
            None => (
                Leitura {
                    falhas: vec![("conexão", motivo.clone())],
                    ..Leitura::default()
                },
                SEM_CONEXAO,
            ),
        };
        let estado = detector.observar(base + inicio.elapsed(), &leitura);
        let gravou = gravar(&mut historico, caminho.as_ref(), &hora(), &leitura, estado);
        let problema = match (leitura.falhas.first(), gravou) {
            (Some((nome, e)), _) => Some(format!("{nome}: {e}")),
            (None, Err(e)) => Some(format!("histórico não gravado: {e}")),
            (None, Ok(())) => None,
        };
        entregar(Retrato {
            leitura,
            estado,
            problema,
        });
        loop {
            match ordens.recv_timeout(espera) {
                Err(RecvTimeoutError::Timeout) => break,
                Ok(Ordem::Encerrar) | Err(RecvTimeoutError::Disconnected) => return,
                Ok(Ordem::Suspender) => espera = SONO_MAXIMO,
                // O tempo dormindo não conta como ventoinha travada.
                Ok(Ordem::Retomar) => {
                    detector = Detector::default();
                    proxima = Duration::ZERO;
                    espera = DESCANSO;
                }
            }
        }
    }
}

/// Uma falha ao gravar não para o monitoramento; a próxima volta tenta abrir de novo.
fn gravar(
    historico: &mut Option<Historico>,
    caminho: Option<&PathBuf>,
    hora: &str,
    leitura: &Leitura,
    estado: Estado,
) -> std::io::Result<()> {
    let Some(caminho) = caminho else {
        return Ok(());
    };
    let mut h = match historico.take() {
        Some(h) => h,
        None => Historico::abrir(caminho)?,
    };
    h.gravar(hora, leitura, estado)?;
    *historico = Some(h);
    Ok(())
}

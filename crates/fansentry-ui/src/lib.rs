//! Janela do FanSentry. Só mostra o que o monitor lê.

use fansentry_core::monitor::{self, Conectar, Ordem, Retrato, Vigia};
use fansentry_core::{recentes, Estado, Leitura, VERSAO};
use slint::{ComponentHandle, ModelRc, PlatformError, VecModel};
use std::collections::VecDeque;
use std::fmt::Write;
use std::path::PathBuf;
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};
use windows::core::BOOL;
use windows::Win32::UI::WindowsAndMessaging::{SystemParametersInfoW, SPI_GETCLIENTAREAANIMATION};

pub mod icone;

mod tela {
    slint::include_modules!();
}
use tela::{Janela, Ponto};

const PERIODO: Duration = Duration::from_secs(600);
/// Buraco maior que isso interrompe a linha do gráfico em vez de ligar os pontos.
const BURACO: Duration = Duration::from_secs(15);
const COLUNAS: usize = 20;
/// Altura cheia das colunas: um pouco acima do G-Mode.
const ROTACAO_TOPO: f32 = 5_200.0;

pub fn titulo(simulado: bool) -> &'static str {
    if simulado {
        "FanSentry (simulação)"
    } else {
        "FanSentry"
    }
}

/// Abre a janela e só volta quando ela fechar. `historico` é o arquivo que a bandeja grava.
pub fn abrir(
    conectar: Conectar,
    historico: Option<PathBuf>,
    hora: fn() -> String,
    simulado: bool,
) -> Result<(), PlatformError> {
    let janela = Janela::new()?;
    janela.set_titulo(titulo(simulado).into());
    janela.set_versao(VERSAO.into());
    janela.set_anima(animacoes_ligadas());
    janela.set_pontos(ModelRc::new(VecModel::from(pontos())));

    let passado = historico.map_or_else(Vec::new, |c| recentes(&c, &hora(), PERIODO));
    let mut serie = Serie::nova(&passado);
    mostrar(&janela, &Retrato::inicial(), &serie);
    // Leituras velhas servem para o gráfico, não para decidir se a ventoinha travou agora.
    let atual = passado.last().is_some_and(|(idade, _)| *idade <= BURACO);
    let para_detector = if atual { passado } else { Vec::new() };

    let (ordens, fila) = mpsc::channel();
    let fraca = janela.as_weak();
    let (saida, retratos) = mpsc::channel::<Retrato>();
    let leitura = thread::spawn(move || {
        monitor::rodar(conectar, None, hora, &para_detector, fila, move |r| {
            let _ = saida.send(r);
        });
    });
    // Recebe na thread da tela, sem travar: um relógio curto olha se chegou algo.
    let mut com_icone = false;
    let mut vigia = Vigia::default();
    let relogio = slint::Timer::default();
    relogio.start(
        slint::TimerMode::Repeated,
        Duration::from_millis(250),
        move || {
            let Some(janela) = fraca.upgrade() else {
                return;
            };
            if !com_icone {
                icone::aplicar();
                com_icone = true;
            }
            janela.set_visivel(!janela.window().is_minimized());
            if let Some(r) = vigia.conferir(Instant::now()) {
                mostrar(&janela, &r, &serie);
            }
            for r in retratos.try_iter() {
                vigia.chegou(Instant::now());
                serie.guardar(&r.leitura);
                mostrar(&janela, &r, &serie);
            }
        },
    );
    let resultado = janela.run();
    let _ = ordens.send(Ordem::Encerrar);
    // Uma leitura presa no firmware não pode segurar o fechamento da janela.
    let limite = Instant::now() + Duration::from_millis(500);
    while !leitura.is_finished() && Instant::now() < limite {
        thread::sleep(Duration::from_millis(20));
    }
    resultado
}

fn mostrar(janela: &Janela, r: &Retrato, serie: &Serie) {
    let l = &r.leitura;
    let (situacao, detalhe) = frase(r);
    janela.set_situacao(situacao.into());
    janela.set_detalhe(maiuscula(&detalhe).into());
    janela.set_travada(r.estado == Estado::Travada);
    janela.set_perfil(l.perfil.map(|p| p.to_string()).unwrap_or_default().into());
    janela.set_cpu_c(l.cpu_c.map_or(0, i32::from));
    janela.set_gpu_c(l.gpu_c.map_or(0, i32::from));
    janela.set_cpu_rpm(l.cpu_rpm.map_or(-1, i32::from));
    janela.set_cpu_rotacao(rotacao(l.cpu_rpm).into());
    janela.set_gpu_rotacao(rotacao(l.gpu_rpm).into());
    janela.set_grafico(serie.linha().into());
    janela.set_colunas(ModelRc::new(VecModel::from(serie.colunas())));
}

fn frase(r: &Retrato) -> (&'static str, String) {
    let l = &r.leitura;
    match (r.estado, l.cpu_c, l.cpu_rpm) {
        (Estado::Travada, Some(c), Some(rpm)) => (
            "Ventoinha travada?",
            format!(
                "Processador a {c} °C e rotação parada em {}.",
                rotacao(Some(rpm))
            ),
        ),
        (Estado::Travada, ..) => ("Ventoinha travada?", "A última leitura falhou.".into()),
        (Estado::Suspeita, ..) => (
            "Conferindo a ventoinha",
            "Processador quente com rotação baixa. Aviso se continuar por 20 segundos.".into(),
        ),
        (Estado::Normal, Some(_), Some(_)) => (
            "Ventoinhas respondendo",
            r.problema.clone().unwrap_or_default(),
        ),
        _ => (
            "Sem leitura",
            r.problema
                .clone()
                .unwrap_or_else(|| "Tentando de novo.".into()),
        ),
    }
}

fn maiuscula(frase: &str) -> String {
    let mut letras = frase.chars();
    letras
        .next()
        .map(|c| c.to_uppercase().chain(letras).collect())
        .unwrap_or_default()
}

/// `3800` vira `3.800 RPM`.
fn rotacao(rpm: Option<u16>) -> String {
    match rpm {
        None => "sem leitura".into(),
        Some(v) if v >= 1_000 => format!("{}.{:03} RPM", v / 1_000, v % 1_000),
        Some(v) => format!("{v} RPM"),
    }
}

/// Últimos 10 minutos de temperatura e rotação do processador.
struct Serie {
    inicio: Instant,
    /// Momento, contado a partir de `inicio - PERIODO`, temperatura e rotação.
    itens: VecDeque<(Duration, Option<u8>, Option<u16>)>,
}

impl Serie {
    fn nova(passado: &[(Duration, Leitura)]) -> Serie {
        Serie {
            inicio: Instant::now(),
            itens: passado
                .iter()
                .map(|(idade, l)| (PERIODO.saturating_sub(*idade), l.cpu_c, l.cpu_rpm))
                .collect(),
        }
    }

    fn agora(&self) -> Duration {
        PERIODO + self.inicio.elapsed()
    }

    fn guardar(&mut self, l: &Leitura) {
        let agora = self.agora();
        self.itens.push_back((agora, l.cpu_c, l.cpu_rpm));
        while self
            .itens
            .front()
            .is_some_and(|(t, ..)| *t + PERIODO < agora)
        {
            self.itens.pop_front();
        }
    }

    /// Posição de 0 (dez minutos atrás) a 1 (agora).
    fn posicao(&self, t: Duration, agora: Duration) -> f32 {
        1.0 - agora.saturating_sub(t).as_secs_f32() / PERIODO.as_secs_f32()
    }

    /// Desenho em 680 x 84, de 40 a 100 graus. Sem leitura, a linha se interrompe.
    fn linha(&self) -> String {
        let agora = self.agora();
        let mut d = String::new();
        let mut anterior: Option<Duration> = None;
        for (t, c, _) in &self.itens {
            let Some(c) = c else {
                anterior = None;
                continue;
            };
            let ligado = anterior.is_some_and(|a| *t - a <= BURACO);
            let x = self.posicao(*t, agora).max(0.0) * 680.0;
            let y = (100.0 - f32::from(*c)).clamp(0.0, 60.0) / 60.0 * 84.0;
            let _ = write!(d, "{}{x:.1} {y:.1}", if ligado { 'L' } else { 'M' });
            anterior = Some(*t);
        }
        d
    }

    /// Última rotação de cada trecho de 30 segundos, de 0 a 1. Zero esconde a coluna.
    fn colunas(&self) -> Vec<f32> {
        let agora = self.agora();
        let mut c = vec![0.0; COLUNAS];
        for (t, _, rpm) in &self.itens {
            let i = (self.posicao(*t, agora).max(0.0) * COLUNAS as f32) as usize;
            c[i.min(COLUNAS - 1)] =
                rpm.map_or(0.0, |r| (f32::from(r) / ROTACAO_TOPO).clamp(0.02, 1.0));
        }
        c
    }
}

/// Mostrador: 8 faixas de pontos. A acesa vai na frente e as outras apagam atrás.
fn pontos() -> Vec<Ponto> {
    let mut lista = Vec::new();
    for faixa in 0..8u8 {
        for anel in 0..8u8 {
            for lado in [-1.0f32, 0.0, 1.0] {
                let (b, k) = (f32::from(faixa), f32::from(anel) / 7.0);
                let abertura = 4.0 + 9.0 * (std::f32::consts::PI * (0.12 + k * 0.8)).sin();
                lista.push(Ponto {
                    raio: 76.0 + f32::from(anel) * 9.3,
                    angulo: -150.0 + b * 45.0 + k * 82.0 + lado * abertura,
                    tamanho: 1.5 + k * 1.7,
                    vivo: faixa == 0,
                    forca: if faixa == 0 {
                        1.0
                    } else {
                        0.3 + 0.7 * (b - 1.0) / 6.0
                    },
                });
            }
        }
    }
    lista
}

/// Opção "Efeitos de animação" do Windows.
fn animacoes_ligadas() -> bool {
    let mut ligadas = BOOL(1);
    // SAFETY: esta consulta grava um BOOL no ponteiro, que é válido durante a chamada.
    let r = unsafe {
        SystemParametersInfoW(
            SPI_GETCLIENTAREAANIMATION,
            0,
            Some((&raw mut ligadas).cast()),
            Default::default(),
        )
    };
    r.is_err() || ligadas.as_bool()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn leitura(c: u8, rpm: u16) -> Leitura {
        Leitura {
            cpu_c: Some(c),
            cpu_rpm: Some(rpm),
            ..Leitura::default()
        }
    }

    #[test]
    fn numeros_e_frases() {
        assert_eq!(rotacao(Some(3_050)), "3.050 RPM");
        assert_eq!(rotacao(Some(0)), "0 RPM");
        assert_eq!(rotacao(None), "sem leitura");
        assert_eq!(maiuscula("é só"), "É só");
        let mut r = Retrato {
            leitura: leitura(91, 2_800),
            estado: Estado::Travada,
            problema: None,
        };
        assert!(frase(&r).1.contains("91 °C") && frase(&r).1.contains("2.800"));
        r.estado = Estado::Normal;
        assert_eq!(frase(&r).0, "Ventoinhas respondendo");
        r.leitura = Leitura::default();
        assert_eq!(frase(&r).0, "Sem leitura");
    }

    #[test]
    fn grafico_interrompe_onde_falta_leitura() {
        let s = |t| Duration::from_secs(t);
        let serie = Serie::nova(&[
            (s(600), leitura(100, 5_200)),
            (s(598), leitura(40, 5_200)),
            (s(300), leitura(70, 2_600)),
            (s(298), Leitura::default()),
            (s(296), leitura(70, 2_600)),
        ]);
        assert_eq!(serie.linha().matches('M').count(), 3);
        assert_eq!(serie.linha().matches('L').count(), 1);
        let c = serie.colunas();
        assert_eq!((c[0], c[5]), (1.0, 0.0));
    }
}

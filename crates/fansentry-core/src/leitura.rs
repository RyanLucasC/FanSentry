use crate::{Consulta, Erro, Fonte};
use std::fmt;

pub const VENTOINHA_CPU: u8 = 0x32;
pub const VENTOINHA_GPU: u8 = 0x33;
const SENSOR_CPU: u8 = 0x01;
const SENSOR_GPU: u8 = 0x06;

/// Mais itens do que isso indica resposta inválida.
const MAXIMO_DE_ITENS: u32 = 16;
const TEMPERATURAS: std::ops::RangeInclusive<u32> = 1..=115;
const ROTACAO_LIMITE: u32 = 8_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Perfil {
    Balanced,
    GMode,
    Personalizado,
    Outro(u8),
}

impl Perfil {
    fn de_codigo(codigo: u8) -> Perfil {
        match codigo {
            0x97 => Perfil::Balanced,
            0xAB => Perfil::GMode,
            0x00 => Perfil::Personalizado,
            outro => Perfil::Outro(outro),
        }
    }
}

impl fmt::Display for Perfil {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Perfil::Balanced => write!(f, "Balanced"),
            Perfil::GMode => write!(f, "G-Mode"),
            Perfil::Personalizado => write!(f, "Personalizado (AWCC)"),
            Perfil::Outro(c) => write!(f, "desconhecido (0x{c:02X})"),
        }
    }
}

fn bruto(fonte: &mut dyn Fonte, consulta: Consulta, argumento: u8) -> Result<u32, Erro> {
    match fonte.consultar(consulta, argumento)? {
        u32::MAX => Err(Erro::Firmware),
        valor => Ok(valor),
    }
}

/// O que o firmware diz que existe no notebook.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Inventario {
    pub ventoinhas: Vec<u8>,
    pub sensores: Vec<u8>,
}

impl Inventario {
    pub fn descobrir(fonte: &mut dyn Fonte) -> Result<Inventario, Erro> {
        let descricao = bruto(fonte, Consulta::Descricao, 0)?;
        let (ventoinhas, sensores) = (descricao & 0xFF, descricao >> 8 & 0xFF);
        if ventoinhas == 0 || ventoinhas + sensores > MAXIMO_DE_ITENS {
            return Err(Erro::ValorImpossivel(descricao));
        }
        // O firmware lista primeiro as ventoinhas e depois os sensores. Neste modelo os
        // sensores vêm com um bit a mais (0x101, 0x106); o código fica no primeiro byte.
        let mut codigos = Vec::new();
        for posicao in 0..ventoinhas + sensores {
            codigos.push((bruto(fonte, Consulta::Identificador, posicao as u8)? & 0xFF) as u8);
        }
        let sensores = codigos.split_off(ventoinhas as usize);
        Ok(Inventario {
            ventoinhas: codigos,
            sensores,
        })
    }
}

/// Maior rotação que o firmware informa para a ventoinha.
pub fn rotacao_maxima(fonte: &mut dyn Fonte, ventoinha: u8) -> Result<u16, Erro> {
    match bruto(fonte, Consulta::RotacaoMaxima, ventoinha)? {
        v if (1..=ROTACAO_LIMITE).contains(&v) => Ok(v as u16),
        v => Err(Erro::ValorImpossivel(v)),
    }
}

/// Um retrato do notebook. `None` significa "sem leitura".
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Leitura {
    pub cpu_c: Option<u8>,
    pub gpu_c: Option<u8>,
    pub cpu_rpm: Option<u16>,
    pub gpu_rpm: Option<u16>,
    pub perfil: Option<Perfil>,
    pub g_mode: Option<bool>,
    /// O que falhou e por quê, para mostrar ao usuário.
    pub falhas: Vec<(&'static str, Erro)>,
}

impl Leitura {
    pub fn obter(fonte: &mut dyn Fonte, inventario: &Inventario) -> Leitura {
        let mut leitor = Leitor {
            fonte,
            falhas: Vec::new(),
        };
        let tem_ventoinha = |c| inventario.ventoinhas.contains(&c);
        let tem_sensor = |c| inventario.sensores.contains(&c);
        let cpu_c = leitor.temperatura("temperatura da CPU", SENSOR_CPU, tem_sensor(SENSOR_CPU));
        let gpu_c = leitor.temperatura("temperatura da GPU", SENSOR_GPU, tem_sensor(SENSOR_GPU));
        let cpu_rpm = leitor.rotacao(
            "ventoinha da CPU",
            VENTOINHA_CPU,
            tem_ventoinha(VENTOINHA_CPU),
        );
        let gpu_rpm = leitor.rotacao(
            "ventoinha da GPU",
            VENTOINHA_GPU,
            tem_ventoinha(VENTOINHA_GPU),
        );
        let perfil = leitor
            .valor("perfil", Consulta::PerfilAtual, 0, |v| v & !0x1FF == 0)
            .map(|v| Perfil::de_codigo((v & 0xFF) as u8));
        let g_mode = leitor
            .valor("G-Mode", Consulta::GMode, 0, |v| v <= 1)
            .map(|v| v == 1);
        Leitura {
            cpu_c,
            gpu_c,
            cpu_rpm,
            gpu_rpm,
            perfil,
            g_mode,
            falhas: leitor.falhas,
        }
    }
}

struct Leitor<'a> {
    fonte: &'a mut dyn Fonte,
    falhas: Vec<(&'static str, Erro)>,
}

impl Leitor<'_> {
    fn valor(
        &mut self,
        nome: &'static str,
        consulta: Consulta,
        argumento: u8,
        valido: impl Fn(u32) -> bool,
    ) -> Option<u32> {
        // Depois de um erro geral, insistir só faria o programa esperar mais.
        let resultado = match self.falhas.last() {
            Some((_, e)) if e.interrompe() => Err(e.clone()),
            _ => bruto(self.fonte, consulta, argumento),
        };
        match resultado {
            Ok(v) if valido(v) => Some(v),
            Ok(v) => {
                self.falhas.push((nome, Erro::ValorImpossivel(v)));
                None
            }
            Err(e) => {
                self.falhas.push((nome, e));
                None
            }
        }
    }

    fn temperatura(&mut self, nome: &'static str, sensor: u8, existe: bool) -> Option<u8> {
        if !existe {
            self.falhas.push((nome, Erro::SemItem));
            return None;
        }
        self.valor(nome, Consulta::Temperatura, sensor, |v| {
            TEMPERATURAS.contains(&v)
        })
        .map(|v| v as u8)
    }

    fn rotacao(&mut self, nome: &'static str, ventoinha: u8, existe: bool) -> Option<u16> {
        if !existe {
            self.falhas.push((nome, Erro::SemItem));
            return None;
        }
        self.valor(nome, Consulta::Rotacao, ventoinha, |v| v <= ROTACAO_LIMITE)
            .map(|v| v as u16)
    }
}

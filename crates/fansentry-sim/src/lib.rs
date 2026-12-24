//! Notebook simulado, com os números medidos no Dell G15 5515 em novembro de 2026.

use fansentry_core::{Consulta, Erro, Fonte};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Cenario {
    Parado,
    Carga,
    GMode,
    Travado,
    /// A interface da Dell parou de responder.
    Mudo,
    /// O firmware devolve números sem sentido.
    Defeito,
}

impl Cenario {
    pub const TODOS: [(&'static str, Cenario); 6] = [
        ("parado", Cenario::Parado),
        ("carga", Cenario::Carga),
        ("g-mode", Cenario::GMode),
        ("travado", Cenario::Travado),
        ("mudo", Cenario::Mudo),
        ("defeito", Cenario::Defeito),
    ];

    pub fn por_nome(nome: &str) -> Option<Cenario> {
        Cenario::TODOS
            .iter()
            .find(|(n, _)| *n == nome)
            .map(|(_, c)| *c)
    }
}

#[derive(Debug)]
pub struct Simulador {
    pub cenario: Cenario,
    /// Tudo o que foi pedido, para os testes conferirem.
    pub pedidos: Vec<(Consulta, u8)>,
}

impl Simulador {
    pub fn novo(cenario: Cenario) -> Simulador {
        Simulador {
            cenario,
            pedidos: Vec::new(),
        }
    }
}

impl Fonte for Simulador {
    fn consultar(&mut self, consulta: Consulta, argumento: u8) -> Result<u32, Erro> {
        self.pedidos.push((consulta, argumento));
        // CPU °C, GPU °C, CPU RPM, GPU RPM, perfil, G-Mode
        let (cpu, gpu, rpm_cpu, rpm_gpu, perfil, g) = match self.cenario {
            Cenario::Parado => (48, 44, 0, 0, 0x97, 0),
            Cenario::Carga => (90, 74, 3_400, 3_100, 0x97, 0),
            Cenario::GMode => (82, 68, 5_000, 4_700, 0xAB, 1),
            Cenario::Travado => (91, 78, 2_800, 2_500, 0x97, 0),
            Cenario::Mudo => return Err(Erro::SemResposta),
            Cenario::Defeito => (0, 250, u32::MAX, 60_000, 0x97, 7),
        };
        let erro = u32::MAX;
        Ok(match (consulta, argumento) {
            (Consulta::Descricao, _) => 0x01_00_02_02,
            (Consulta::Identificador, i) => *[0x32, 0x33, 0x101, 0x106, 0x97]
                .get(i as usize)
                .unwrap_or(&erro),
            (Consulta::Temperatura, 0x01) => cpu,
            (Consulta::Temperatura, 0x06) => gpu,
            (Consulta::Rotacao, 0x32) => rpm_cpu,
            (Consulta::Rotacao, 0x33) => rpm_gpu,
            (Consulta::RotacaoMaxima, 0x32) => 5_000,
            (Consulta::RotacaoMaxima, 0x33) => 4_700,
            (Consulta::PerfilAtual, _) => perfil,
            (Consulta::Reforco, 0x32 | 0x33) => 0,
            (Consulta::GMode, _) => g,
            _ => erro,
        })
    }
}

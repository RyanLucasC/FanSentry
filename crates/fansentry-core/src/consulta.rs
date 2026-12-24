use std::fmt;

/// Lista fechada do que o programa pode pedir ao notebook. Tudo aqui é só leitura.
///
/// O que controla o hardware não tem variante, então não existe como ser pedido:
/// `Thermal_Control` e `GameShiftStatus` `0x01` (que liga e desliga o G-Mode).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Consulta {
    /// Quantas ventoinhas, sensores e perfis existem.
    Descricao,
    /// Código do item em uma posição da lista.
    Identificador,
    Temperatura,
    Rotacao,
    RotacaoMaxima,
    PerfilAtual,
    Reforco,
    GMode,
}

impl Consulta {
    pub const TODAS: [Consulta; 8] = [
        Consulta::Descricao,
        Consulta::Identificador,
        Consulta::Temperatura,
        Consulta::Rotacao,
        Consulta::RotacaoMaxima,
        Consulta::PerfilAtual,
        Consulta::Reforco,
        Consulta::GMode,
    ];

    /// Método e operação enviados ao firmware.
    pub const fn par(self) -> (&'static str, u8) {
        match self {
            Consulta::Descricao => ("Thermal_Information", 0x02),
            Consulta::Identificador => ("Thermal_Information", 0x03),
            Consulta::Temperatura => ("Thermal_Information", 0x04),
            Consulta::Rotacao => ("Thermal_Information", 0x05),
            Consulta::RotacaoMaxima => ("Thermal_Information", 0x09),
            Consulta::PerfilAtual => ("Thermal_Information", 0x0B),
            Consulta::Reforco => ("Thermal_Information", 0x0C),
            Consulta::GMode => ("GameShiftStatus", 0x02),
        }
    }

    /// Converte um par em consulta. Qualquer par fora da lista é recusado.
    pub fn autorizar(metodo: &str, operacao: u8) -> Result<Consulta, Erro> {
        Consulta::TODAS
            .into_iter()
            .find(|c| c.par() == (metodo, operacao))
            .ok_or_else(|| Erro::Recusado(format!("{metodo} 0x{operacao:02X}")))
    }

    /// Número único que o firmware espera: operação no primeiro byte, argumento no segundo.
    pub const fn empacotar(self, argumento: u8) -> u32 {
        self.par().1 as u32 | (argumento as u32) << 8
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Erro {
    /// O Windows exige administrador para esta leitura.
    SemPermissao,
    /// O notebook não tem a interface da Dell.
    SemInterface,
    /// A interface da Dell não respondeu a tempo.
    SemResposta,
    /// O firmware respondeu com erro.
    Firmware,
    /// O número recebido não faz sentido.
    ValorImpossivel(u32),
    /// O notebook não informou este sensor ou ventoinha.
    SemItem,
    /// Pedido fora da lista de leitura.
    Recusado(String),
    Sistema(String),
}

impl Erro {
    /// Erros que valem para todas as leituras: não adianta tentar as próximas.
    pub fn interrompe(&self) -> bool {
        matches!(
            self,
            Erro::SemPermissao | Erro::SemInterface | Erro::SemResposta
        )
    }
}

impl fmt::Display for Erro {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Erro::SemPermissao => write!(f, "o Windows só libera esta leitura para administrador"),
            Erro::SemInterface => write!(f, "a interface da Dell não existe neste computador"),
            Erro::SemResposta => write!(f, "a interface da Dell não respondeu a tempo"),
            Erro::Firmware => write!(f, "o firmware respondeu com erro"),
            Erro::ValorImpossivel(v) => write!(f, "valor impossível recebido (0x{v:X})"),
            Erro::SemItem => write!(f, "não encontrado neste notebook"),
            Erro::Recusado(o) => write!(f, "operação fora da lista de leitura: {o}"),
            Erro::Sistema(m) => write!(f, "erro do Windows: {m}"),
        }
    }
}

impl std::error::Error for Erro {}

/// De onde vêm os números: o notebook real ou o simulador.
pub trait Fonte {
    /// Devolve o número bruto. `0xFFFFFFFF` ainda precisa ser tratado como erro.
    fn consultar(&mut self, consulta: Consulta, argumento: u8) -> Result<u32, Erro>;
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Percorre todas as operações possíveis dos métodos conhecidos.
    #[test]
    fn so_aceita_os_oito_pares_do_plano() {
        let mut aceitos = Vec::new();
        for metodo in [
            "Thermal_Information",
            "GameShiftStatus",
            "Thermal_Control",
            "MemoryOCControl",
            "FWUpdateGPIOtoggle",
        ] {
            for op in 0..=u8::MAX {
                match Consulta::autorizar(metodo, op) {
                    Ok(c) => {
                        assert_eq!(c.par(), (metodo, op));
                        aceitos.push((metodo, op));
                    }
                    Err(e) => assert!(matches!(e, Erro::Recusado(_))),
                }
            }
        }
        assert_eq!(
            aceitos,
            [
                ("Thermal_Information", 0x02),
                ("Thermal_Information", 0x03),
                ("Thermal_Information", 0x04),
                ("Thermal_Information", 0x05),
                ("Thermal_Information", 0x09),
                ("Thermal_Information", 0x0B),
                ("Thermal_Information", 0x0C),
                ("GameShiftStatus", 0x02),
            ]
        );
    }

    #[test]
    fn recusa_o_que_controla_o_hardware() {
        assert!(Consulta::autorizar("GameShiftStatus", 0x01).is_err());
        assert!(Consulta::autorizar("Thermal_Control", 0x01).is_err());
        assert!(Consulta::autorizar("Thermal_Control", 0x02).is_err());
    }

    /// O argumento não pode alterar a operação, qualquer que seja o valor.
    #[test]
    fn argumento_nao_muda_a_operacao() {
        for c in Consulta::TODAS {
            for a in 0..=u8::MAX {
                let n = c.empacotar(a);
                assert_eq!(n & 0xFF, c.par().1 as u32);
                assert_eq!(n >> 8, a as u32);
            }
        }
    }
}

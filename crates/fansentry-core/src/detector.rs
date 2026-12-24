use crate::Leitura;
use std::time::Duration;

/// Valores iniciais, a calibrar com o histórico real do notebook.
#[derive(Debug, Clone, Copy)]
pub struct Limites {
    pub cpu_quente_c: u8,
    /// Depois da suspeita, só esfriar até aqui a desfaz. Sem isso, oscilar perto do limite esconderia o problema.
    pub cpu_fria_c: u8,
    pub rotacao_minima: u16,
    pub espera: Duration,
    pub falhas_seguidas: u32,
    /// Tempo sem observar (notebook dormindo) que faz a contagem recomeçar.
    pub lacuna: Duration,
}

impl Default for Limites {
    fn default() -> Self {
        Limites {
            cpu_quente_c: 85,
            cpu_fria_c: 80,
            rotacao_minima: 3_000,
            espera: Duration::from_secs(20),
            falhas_seguidas: 3,
            lacuna: Duration::from_secs(90),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Estado {
    Normal,
    /// CPU quente com rotação baixa, ainda dentro do tempo de espera.
    Suspeita,
    /// Continuou assim pelo tempo todo.
    Travada,
    /// Não dá para saber: várias leituras seguidas falharam.
    SemLeitura,
}

/// Só observa e avisa. Não corrige nada.
#[derive(Debug, Default)]
pub struct Detector {
    limites: Limites,
    suspeita_desde: Option<Duration>,
    ultima: Option<Duration>,
    falhas: u32,
}

impl Detector {
    pub fn novo(limites: Limites) -> Detector {
        Detector {
            limites,
            ..Detector::default()
        }
    }

    /// `agora` é o tempo desde o início do monitoramento.
    pub fn observar(&mut self, agora: Duration, leitura: &Leitura) -> Estado {
        if self
            .ultima
            .is_some_and(|u| agora.saturating_sub(u) > self.limites.lacuna)
        {
            self.suspeita_desde = None;
            self.falhas = 0;
        }
        self.ultima = Some(agora);
        let (Some(temperatura), Some(rotacao)) = (leitura.cpu_c, leitura.cpu_rpm) else {
            // Uma falha isolada não apaga a suspeita: o problema pode continuar lá.
            self.falhas += 1;
            return if self.falhas >= self.limites.falhas_seguidas {
                Estado::SemLeitura
            } else {
                self.estado(agora)
            };
        };
        self.falhas = 0;
        let quente = if self.suspeita_desde.is_some() {
            self.limites.cpu_fria_c
        } else {
            self.limites.cpu_quente_c
        };
        if temperatura >= quente && rotacao < self.limites.rotacao_minima {
            self.suspeita_desde.get_or_insert(agora);
        } else {
            self.suspeita_desde = None;
        }
        self.estado(agora)
    }

    fn estado(&self, agora: Duration) -> Estado {
        match self.suspeita_desde {
            None => Estado::Normal,
            Some(inicio) if agora.saturating_sub(inicio) >= self.limites.espera => Estado::Travada,
            Some(_) => Estado::Suspeita,
        }
    }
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
    const fn s(n: u64) -> Duration {
        Duration::from_secs(n)
    }

    #[test]
    fn avisa_so_depois_da_espera() {
        let mut d = Detector::default();
        assert_eq!(d.observar(s(0), &leitura(91, 2_800)), Estado::Suspeita);
        assert_eq!(d.observar(s(19), &leitura(91, 2_800)), Estado::Suspeita);
        assert_eq!(d.observar(s(20), &leitura(91, 2_800)), Estado::Travada);
        assert_eq!(d.observar(s(22), &leitura(82, 5_000)), Estado::Normal);
    }

    #[test]
    fn respeita_os_limites_exatos() {
        let mut d = Detector::default();
        assert_eq!(d.observar(s(0), &leitura(84, 2_800)), Estado::Normal);
        assert_eq!(d.observar(s(1), &leitura(85, 3_000)), Estado::Normal);
        assert_eq!(d.observar(s(2), &leitura(85, 2_999)), Estado::Suspeita);
    }

    #[test]
    fn recuperacao_reinicia_a_contagem() {
        let mut d = Detector::default();
        d.observar(s(0), &leitura(91, 2_800));
        d.observar(s(15), &leitura(91, 3_200));
        assert_eq!(d.observar(s(25), &leitura(91, 2_800)), Estado::Suspeita);
    }

    #[test]
    fn ventoinha_parada_no_frio_e_normal() {
        let mut d = Detector::default();
        for t in 0..100 {
            assert_eq!(d.observar(s(t), &leitura(45, 0)), Estado::Normal);
        }
    }

    #[test]
    fn falha_isolada_nao_apaga_a_suspeita() {
        let mut d = Detector::default();
        d.observar(s(0), &leitura(91, 2_800));
        assert_eq!(d.observar(s(10), &Leitura::default()), Estado::Suspeita);
        assert_eq!(d.observar(s(20), &leitura(91, 2_800)), Estado::Travada);
    }

    #[test]
    fn falhas_seguidas_geram_aviso() {
        let mut d = Detector::default();
        assert_eq!(d.observar(s(0), &Leitura::default()), Estado::Normal);
        assert_eq!(d.observar(s(2), &Leitura::default()), Estado::Normal);
        assert_eq!(d.observar(s(4), &Leitura::default()), Estado::SemLeitura);
    }

    #[test]
    fn oscilar_perto_do_limite_nao_esconde_o_travamento() {
        let mut d = Detector::default();
        let l = |c| Leitura {
            cpu_c: Some(c),
            cpu_rpm: Some(2_800),
            ..Leitura::default()
        };
        let mut fim = Estado::Normal;
        for i in 0..=12u64 {
            fim = d.observar(
                Duration::from_secs(i * 2),
                &l(if i % 2 == 0 { 86 } else { 83 }),
            );
        }
        assert_eq!(fim, Estado::Travada);
        assert_eq!(d.observar(Duration::from_secs(26), &l(79)), Estado::Normal);
    }

    #[test]
    fn tempo_dormindo_nao_conta() {
        let mut d = Detector::default();
        let l = Leitura {
            cpu_c: Some(90),
            cpu_rpm: Some(2_800),
            ..Leitura::default()
        };
        assert_eq!(d.observar(Duration::from_secs(0), &l), Estado::Suspeita);
        assert_eq!(d.observar(Duration::from_secs(3_600), &l), Estado::Suspeita);
        assert_eq!(d.observar(Duration::from_secs(3_620), &l), Estado::Travada);
    }
}

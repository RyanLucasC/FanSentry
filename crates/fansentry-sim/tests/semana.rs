//! Uma semana de uso em segundos: jogo, descanso, sono, leituras perdidas e travamentos.

use fansentry_core::{Detector, Erro, Estado, Historico, Leitura};
use std::time::Duration;

#[test]
fn uma_semana_sem_alarme_falso_nem_travamento_perdido() {
    let pasta = std::env::temp_dir().join(format!("fansentry-semana-{}", std::process::id()));
    let caminho = pasta.join("historico.csv");
    let mut historico = Historico::abrir(&caminho).unwrap();
    let mut detector = Detector::default();
    // Sorteio simples e sempre igual, para o teste não mudar de resultado.
    let mut semente = 0x2545_F491u32;
    let mut sorteio = move |ate: u32| {
        semente ^= semente << 13;
        semente ^= semente >> 17;
        semente ^= semente << 5;
        semente % ate
    };
    let (mut t, mut dormiu) = (0u64, 0u64);
    let (mut episodios, mut avisados, mut quando) = (0, 0, None);
    for volta in 0..302_400u64 {
        t += 2;
        if volta % 20_000 == 19_999 {
            t += 8 * 3_600; // uma noite
            dormiu += 1;
        }
        // Trava durante 2 minutos a cada 3 horas de uso.
        let travada = volta % 5_400 >= 5_340;
        let jogando = volta / 900 % 2 == 1;
        let ruido = sorteio(5) as u8;
        let mut l = Leitura {
            cpu_c: Some(if travada {
                86
            } else if jogando {
                86 + ruido
            } else {
                60 + ruido
            }),
            cpu_rpm: Some(if travada {
                2_800
            } else if jogando {
                3_800
            } else {
                2_300
            }),
            ..Leitura::default()
        };
        // Uma leitura perdida de vez em quando não pode virar aviso.
        if sorteio(200) == 0 {
            l = Leitura {
                falhas: vec![("CPU", Erro::Firmware)],
                ..Leitura::default()
            };
        }
        let estado = detector.observar(Duration::from_secs(t), &l);
        historico.gravar("2026-12-24 07:30:00", &l, estado).unwrap();

        if travada && quando.is_none() {
            episodios += 1;
            quando = Some((t, false));
        } else if !travada && l.cpu_c.is_some() {
            quando = None;
        }
        if estado == Estado::Travada {
            let (inicio, ja) = quando.expect("alarme falso");
            if !ja {
                assert!(t - inicio <= 30, "demorou {} s", t - inicio);
                avisados += 1;
                quando = Some((inicio, true));
            }
        }
    }
    assert_eq!((episodios, avisados, dormiu), (56, 56, 15));
    drop(historico);
    let arquivos: Vec<_> = std::fs::read_dir(&pasta).unwrap().flatten().collect();
    assert_eq!(arquivos.len(), 2);
    for a in arquivos {
        assert!(a.metadata().unwrap().len() <= 2 * 1024 * 1024);
    }
    std::fs::remove_dir_all(&pasta).unwrap();
}

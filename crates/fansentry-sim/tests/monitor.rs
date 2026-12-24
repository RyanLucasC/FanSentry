use fansentry_core::monitor::{rodar, Conectar, Ordem, Retrato, Vigia};
use fansentry_core::{Erro, Estado, Leitura};
use std::sync::mpsc::Receiver;
use std::time::Duration;

const INTERVALO: Duration = Duration::from_secs(2);
use fansentry_sim::{Cenario, Simulador};
use std::sync::mpsc;
use std::thread;

fn iniciar(
    conectar: Conectar,
    passado: Vec<(Duration, Leitura)>,
) -> (
    mpsc::Sender<Ordem>,
    Receiver<Retrato>,
    thread::JoinHandle<()>,
) {
    let (ordens, fila) = mpsc::channel();
    let (saida, retratos) = mpsc::channel();
    let t = thread::spawn(move || {
        rodar(conectar, None, String::new, &passado, fila, move |r| {
            let _ = saida.send(r);
        })
    });
    (ordens, retratos, t)
}
const PRAZO: Duration = Duration::from_secs(4);

#[test]
fn entrega_leituras_e_encerra() {
    let (ordens, retratos, t) = iniciar(
        Box::new(|| Ok(Box::new(Simulador::novo(Cenario::Carga)))),
        Vec::new(),
    );
    let r = retratos.recv_timeout(PRAZO).unwrap();
    assert_eq!((r.leitura.cpu_c, r.problema), (Some(90), None));
    ordens.send(Ordem::Encerrar).unwrap();
    t.join().unwrap();
}

#[test]
fn suspenso_nao_le() {
    let (ordens, retratos, t) = iniciar(
        Box::new(|| Ok(Box::new(Simulador::novo(Cenario::Carga)))),
        Vec::new(),
    );
    retratos.recv_timeout(PRAZO).unwrap();
    ordens.send(Ordem::Suspender).unwrap();
    assert!(retratos.recv_timeout(INTERVALO * 2).is_err());
    drop(ordens);
    t.join().unwrap();
}

#[test]
fn falha_ao_conectar_e_informada() {
    let (ordens, retratos, t) = iniciar(Box::new(|| Err(Erro::SemInterface)), Vec::new());
    let r = retratos.recv_timeout(PRAZO).unwrap();
    assert!(r.problema.is_some());
    drop(ordens);
    t.join().unwrap();
}

#[test]
fn passado_recente_conta_para_o_travamento() {
    let presa = Leitura {
        cpu_c: Some(91),
        cpu_rpm: Some(2_800),
        ..Leitura::default()
    };
    let passado = (1..=15)
        .rev()
        .map(|i| (INTERVALO * i, presa.clone()))
        .collect();
    let (ordens, retratos, t) = iniciar(
        Box::new(|| Ok(Box::new(Simulador::novo(Cenario::Travado)))),
        passado,
    );
    assert_eq!(
        retratos.recv_timeout(PRAZO).unwrap().estado,
        Estado::Travada
    );
    drop(ordens);
    t.join().unwrap();
}

#[test]
fn vigia_percebe_o_monitor_parado_mas_nao_o_sono() {
    let t = std::time::Instant::now();
    let s = |n| t + Duration::from_secs(n);
    let mut v = Vigia::default();
    v.chegou(t);
    for n in (10..=60).step_by(10) {
        assert!(v.conferir(s(n)).is_none(), "{n}");
    }
    assert_eq!(v.conferir(s(70)).unwrap().estado, Estado::SemLeitura);
    v.chegou(s(71));
    assert!(v.conferir(s(80)).is_none());
    assert!(v.conferir(s(9_000)).is_none(), "dormiu, não travou");
}

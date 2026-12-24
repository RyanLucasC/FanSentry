use fansentry_core::{
    rotacao_maxima, Consulta, Detector, Erro, Estado, Fonte, Inventario, Leitura, Perfil,
    VENTOINHA_CPU,
};
use fansentry_sim::{Cenario, Simulador};
use std::time::Duration;

fn ler(cenario: Cenario) -> Leitura {
    let mut s = Simulador::novo(Cenario::Parado);
    let inventario = Inventario::descobrir(&mut s).unwrap();
    s.cenario = cenario;
    Leitura::obter(&mut s, &inventario)
}

#[test]
fn descobre_ventoinhas_e_sensores() {
    let i = Inventario::descobrir(&mut Simulador::novo(Cenario::Parado)).unwrap();
    assert_eq!(i.ventoinhas, [0x32, 0x33]);
    assert_eq!(i.sensores, [0x01, 0x06]);
}

#[test]
fn le_os_valores() {
    let l = ler(Cenario::Carga);
    assert_eq!((l.cpu_c, l.gpu_c), (Some(90), Some(74)));
    assert_eq!((l.cpu_rpm, l.gpu_rpm), (Some(3_400), Some(3_100)));
    assert_eq!((l.perfil, l.g_mode), (Some(Perfil::Balanced), Some(false)));
    assert!(l.falhas.is_empty());
    assert_eq!(ler(Cenario::GMode).perfil, Some(Perfil::GMode));
}

#[test]
fn valor_impossivel_vira_sem_leitura() {
    let l = ler(Cenario::Defeito);
    assert_eq!((l.cpu_c, l.gpu_c), (None, None));
    assert_eq!((l.cpu_rpm, l.gpu_rpm), (None, None));
    assert_eq!(l.g_mode, None);
    assert_eq!(l.falhas.len(), 5);
    assert!(l.falhas.contains(&("ventoinha da CPU", Erro::Firmware)));
}

#[test]
fn le_a_rotacao_maxima() {
    let mut s = Simulador::novo(Cenario::Carga);
    assert_eq!(rotacao_maxima(&mut s, VENTOINHA_CPU), Ok(5_000));
    assert_eq!(rotacao_maxima(&mut s, 0x99), Err(Erro::Firmware));
}

#[test]
fn sem_resposta_nao_insiste() {
    let mut s = Simulador::novo(Cenario::Parado);
    let i = Inventario::descobrir(&mut s).unwrap();
    s.cenario = Cenario::Mudo;
    s.pedidos.clear();
    let l = Leitura::obter(&mut s, &i);
    assert_eq!(s.pedidos.len(), 1);
    assert_eq!(l.falhas.len(), 6);
}

#[test]
fn descricao_absurda_e_recusada() {
    struct Absurda(u32);
    impl Fonte for Absurda {
        fn consultar(&mut self, _: Consulta, _: u8) -> Result<u32, Erro> {
            Ok(self.0)
        }
    }
    for valor in [0, 0xFFFF, u32::MAX] {
        assert!(Inventario::descobrir(&mut Absurda(valor)).is_err());
    }
}

#[test]
fn travamento_medido_no_notebook_gera_aviso() {
    let mut d = Detector::default();
    let em = |t| Duration::from_secs(t);
    assert_eq!(d.observar(em(0), &ler(Cenario::Carga)), Estado::Normal);
    assert_eq!(d.observar(em(2), &ler(Cenario::Travado)), Estado::Suspeita);
    assert_eq!(d.observar(em(22), &ler(Cenario::Travado)), Estado::Travada);
    assert_eq!(d.observar(em(24), &ler(Cenario::GMode)), Estado::Normal);
}

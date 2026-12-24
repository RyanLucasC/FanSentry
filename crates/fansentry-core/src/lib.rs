//! Regras puras do FanSentry. Este crate não acessa o hardware.

mod consulta;
mod detector;
mod historico;
mod leitura;
pub mod monitor;

pub use consulta::{Consulta, Erro, Fonte};
pub use detector::{Detector, Estado, Limites};
pub use historico::{recentes, Historico};
pub use leitura::{rotacao_maxima, Inventario, Leitura, Perfil, VENTOINHA_CPU, VENTOINHA_GPU};

/// Versão do FanSentry.
pub const VERSAO: &str = env!("CARGO_PKG_VERSION");

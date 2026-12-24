//! Ícones do Windows a partir dos arquivos da marca.

use windows::core::{Result, BOOL};
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::WindowsAndMessaging::*;

/// Usa o `.ico`, que tem um desenho próprio para cada tamanho.
const ICONE: &[u8] = include_bytes!("../../../docs/marca/fansentry.ico");

/// Põe o ícone nas janelas desta thread.
pub(crate) fn aplicar() {
    extern "system" fn uma(janela: HWND, _: LPARAM) -> BOOL {
        for (tipo, medida) in [(ICON_SMALL, SM_CXSMICON), (ICON_BIG, SM_CXICON)] {
            if let Ok(i) = carregar_icone(ICONE, medida) {
                // SAFETY: a janela é desta thread; o ícone dura até o processo terminar.
                unsafe {
                    SendMessageW(
                        janela,
                        WM_SETICON,
                        Some(WPARAM(tipo as usize)),
                        Some(LPARAM(i.0 as isize)),
                    )
                };
            }
        }
        BOOL(1)
    }
    // SAFETY: a função recebida só usa as janelas durante a chamada.
    let _ = unsafe { EnumThreadWindows(GetCurrentThreadId(), Some(uma), LPARAM(0)) };
}

/// Escolhe dentro do `.ico` a imagem do tamanho que o Windows usa nesta tela.
/// `medida` é `SM_CXSMICON` (bandeja e título) ou `SM_CXICON` (barra de tarefas).
pub fn carregar_icone(ico: &[u8], medida: SYSTEM_METRICS_INDEX) -> Result<HICON> {
    // SAFETY: consulta simples de sistema.
    let alvo = unsafe { GetSystemMetrics(medida) };
    let imagem = imagem_do_ico(ico, alvo as u32).ok_or_else(windows::core::Error::empty)?;
    // SAFETY: `imagem` é uma fatia válida com um PNG completo.
    unsafe { CreateIconFromResourceEx(imagem, true, 0x0003_0000, alvo, alvo, LR_DEFAULTCOLOR) }
}

/// Menor imagem que cobre o tamanho pedido; se nenhuma cobrir, a maior.
fn imagem_do_ico(ico: &[u8], alvo: u32) -> Option<&[u8]> {
    let quantas = u16::from_le_bytes(ico.get(4..6)?.try_into().ok()?) as usize;
    let mut itens = Vec::new();
    for i in 0..quantas {
        let e = ico.get(6 + i * 16..22 + i * 16)?;
        let numero =
            |p: usize| Some(u32::from_le_bytes(e.get(p..p + 4)?.try_into().ok()?) as usize);
        let lado = if e[0] == 0 { 256 } else { u32::from(e[0]) };
        let (tamanho, inicio) = (numero(8)?, numero(12)?);
        itens.push((lado, ico.get(inicio..inicio.checked_add(tamanho)?)?));
    }
    itens.sort_by_key(|(lado, _)| *lado);
    itens
        .iter()
        .find(|(lado, _)| *lado >= alvo)
        .or(itens.last())
        .map(|(_, dados)| *dados)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn icones_tem_as_imagens_certas() {
        {
            let ico = ICONE;
            for (alvo, esperado) in [(16, 16), (18, 20), (24, 24), (32, 32), (48, 48)] {
                let png = imagem_do_ico(ico, alvo).unwrap();
                assert_eq!(&png[1..4], b"PNG");
                assert_eq!(
                    u32::from_be_bytes(png[16..20].try_into().unwrap()),
                    esperado
                );
            }
            assert!(carregar_icone(ico, SM_CXSMICON).is_ok());
        }
        assert!(imagem_do_ico(&[0; 5], 16).is_none());
    }
}

use fansentry_core::monitor::Retrato;
use fansentry_core::Estado;

fn valor(v: Option<impl ToString>, unidade: &str) -> String {
    v.map_or("sem leitura".into(), |v| {
        format!("{}{unidade}", v.to_string())
    })
}

/// Linhas do menu: processador, placa de vídeo, perfil e, se houver, o problema.
pub fn linhas(r: &Retrato) -> Vec<String> {
    let l = &r.leitura;
    let mut linhas = vec![
        format!(
            "Processador: {}, {}",
            valor(l.cpu_c, " °C"),
            valor(l.cpu_rpm, " RPM")
        ),
        format!(
            "Placa de vídeo: {}, {}",
            valor(l.gpu_c, " °C"),
            valor(l.gpu_rpm, " RPM")
        ),
        format!("Perfil: {}", valor(l.perfil, "")),
    ];
    if r.estado == Estado::Travada {
        linhas.push("Ventoinha da CPU pode estar travada".into());
    }
    linhas.extend(r.problema.clone());
    linhas
}

/// Texto ao passar o mouse. O Windows aceita até 127 caracteres.
pub fn dica(r: &Retrato) -> String {
    let l = &r.leitura;
    if l.cpu_c.is_none() && l.cpu_rpm.is_none() {
        return cortar(
            &format!(
                "FanSentry: {}",
                r.problema.as_deref().unwrap_or("sem leitura")
            ),
            127,
        );
    }
    let aviso = if r.estado == Estado::Travada {
        "Ventoinha travada?\n"
    } else {
        ""
    };
    cortar(
        &format!(
            "{aviso}CPU {}, {}\nGPU {}, {}",
            valor(l.cpu_c, " °C"),
            valor(l.cpu_rpm, " RPM"),
            valor(l.gpu_c, " °C"),
            valor(l.gpu_rpm, " RPM")
        ),
        127,
    )
}

/// Título e texto da notificação, só quando há algo a fazer.
pub fn aviso(r: &Retrato) -> Option<(&'static str, String)> {
    match r.estado {
        Estado::Travada => Some((
            "Ventoinha travada?",
            format!(
                "CPU a {} e rotação parada em {}. Salve seu trabalho. Se não melhorar, desligue, tire o carregador e segure o botão de ligar por 30 segundos.",
                valor(r.leitura.cpu_c, " °C"),
                valor(r.leitura.cpu_rpm, " RPM")
            ),
        )),
        Estado::SemLeitura => Some((
            "Sem leitura das ventoinhas",
            format!(
                "Não dá para saber se elas estão bem. Motivo: {}.",
                r.problema.as_deref().unwrap_or("desconhecido")
            ),
        )),
        Estado::Normal | Estado::Suspeita => None,
    }
}

/// Corta contando em UTF-16, como o Windows conta.
pub fn cortar(texto: &str, maximo: usize) -> String {
    let mut usado = 0;
    texto
        .chars()
        .take_while(|c| {
            usado += c.len_utf16();
            usado <= maximo
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use fansentry_core::Leitura;

    fn retrato(estado: Estado) -> Retrato {
        Retrato {
            leitura: Leitura {
                cpu_c: Some(91),
                cpu_rpm: Some(2_800),
                ..Leitura::default()
            },
            estado,
            problema: None,
        }
    }

    #[test]
    fn so_avisa_quando_ha_problema() {
        assert!(aviso(&retrato(Estado::Normal)).is_none());
        assert!(aviso(&retrato(Estado::Suspeita)).is_none());
        assert!(aviso(&retrato(Estado::SemLeitura)).is_some());
        let (_, texto) = aviso(&retrato(Estado::Travada)).unwrap();
        assert!(texto.contains("91 °C") && texto.encode_utf16().count() <= 255);
    }

    #[test]
    fn dica_mostra_os_valores_e_cabe_no_limite() {
        let d = dica(&retrato(Estado::Travada));
        assert!(d.starts_with("Ventoinha travada?") && d.contains("sem leitura"));
        assert!(d.encode_utf16().count() <= 127);
        assert_eq!(cortar("aé😀b", 3), "aé");
    }
}

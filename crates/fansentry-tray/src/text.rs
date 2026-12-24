use fansentry_core::monitor::Snapshot;
use fansentry_core::{temperature, tr, trf, Reading, State};

fn value(v: Option<impl ToString>, unit: &str) -> String {
    v.map_or(tr("no reading", "sem leitura", "sin lectura").into(), |v| {
        format!("{}{unit}", v.to_string())
    })
}

/// Temperature and speed of the graphics card, without what this model does not have.
fn graphics(l: &Reading) -> Option<String> {
    let mut parts = Vec::new();
    if !l.no_gpu_sensor {
        parts.push(value(l.gpu_c.map(temperature), ""));
    }
    if !l.no_gpu_fan {
        parts.push(value(l.gpu_rpm, " RPM"));
    }
    (!parts.is_empty()).then(|| parts.join(", "))
}

/// Menu lines: CPU, graphics card, profile and the problem, if any.
pub fn menu_lines(r: &Snapshot) -> Vec<String> {
    let l = &r.reading;
    let mut menu_lines = vec![trf!(
        "CPU: {}, {}",
        "Processador: {}, {}",
        "Procesador: {}, {}",
        value(l.cpu_c.map(temperature), ""),
        value(l.cpu_rpm, " RPM")
    )];
    menu_lines.extend(graphics(l).map(|text| {
        trf!(
            "Graphics card: {text}",
            "Placa de vídeo: {text}",
            "Tarjeta gráfica: {text}"
        )
    }));
    menu_lines.push(trf!(
        "Profile: {}",
        "Perfil: {}",
        "Perfil: {}",
        value(l.profile, "")
    ));
    if r.state == State::Stuck {
        menu_lines.push(
            tr(
                "The CPU fan may be stuck",
                "Ventoinha da CPU pode estar travada",
                "El ventilador de la CPU puede estar atascado",
            )
            .into(),
        );
    }
    menu_lines.extend(r.problem.clone());
    menu_lines
}

/// Text shown on hover. Windows accepts up to 127 characters.
pub fn tooltip(r: &Snapshot) -> String {
    let l = &r.reading;
    if l.cpu_c.is_none() && l.cpu_rpm.is_none() {
        return truncate(
            &format!(
                "FanSentry: {}",
                r.problem
                    .as_deref()
                    .unwrap_or(tr("no reading", "sem leitura", "sin lectura"))
            ),
            127,
        );
    }
    let alert = if r.state == State::Stuck {
        tr(
            "Fan stuck?\n",
            "Ventoinha travada?\n",
            "¿Ventilador atascado?\n",
        )
    } else {
        ""
    };
    truncate(
        &format!(
            "{alert}CPU {}, {}{}",
            value(l.cpu_c.map(temperature), ""),
            value(l.cpu_rpm, " RPM"),
            graphics(l).map_or(String::new(), |text| format!("\nGPU {text}"))
        ),
        127,
    )
}

/// Notification title and text, only when there is something to do.
pub fn alert(r: &Snapshot) -> Option<(&'static str, String)> {
    match r.state {
        State::Stuck => Some((
            tr("Fan stuck?", "Ventoinha travada?", "¿Ventilador atascado?"),
            trf!("CPU at {} and fan not going above {}. Save your work. If it does not improve, shut down, unplug the charger and hold the power button for 30 seconds.", "CPU a {} e rotação parada em {}. Salve seu trabalho. Se não melhorar, desligue, tire o carregador e segure o botão de ligar por 30 segundos.", "CPU a {} y el ventilador no pasa de {}. Guarda tu trabajo. Si no mejora, apaga el equipo, desconecta el cargador y mantén pulsado el botón de encendido 30 segundos.",
                value(r.reading.cpu_c.map(temperature), ""),
                value(r.reading.cpu_rpm, " RPM")
            ),
        )),
        State::NoReading if r.reading.cpu_not_reported() => Some((
            tr("No fan alert on this model", "Sem alerta de ventoinha neste modelo", "Sin aviso de ventilador en este modelo"),
            tr("This laptop does not report the CPU fan or its temperature, so FanSentry cannot tell whether the fan is stuck.", "Este notebook não informa a ventoinha ou a temperatura do processador. O FanSentry não consegue saber se a ventoinha travou.", "Este portátil no informa el ventilador o la temperatura del procesador. FanSentry no puede saber si el ventilador se atascó.").into(),
        )),
        State::NoReading => Some((
            tr("No fan readings", "Sem leitura das ventoinhas", "Sin lectura de los ventiladores"),
            trf!("There is no way to tell whether the fans are fine. Reason: {}.", "Não dá para saber se elas estão bem. Motivo: {}.", "No se puede saber si están bien. Motivo: {}.",
                r.problem.as_deref().unwrap_or(tr("unknown", "desconhecido", "desconocido"))
            ),
        )),
        State::Normal | State::Suspected => None,
    }
}

/// Truncates counting in UTF-16, as Windows does.
pub fn truncate(text: &str, max: usize) -> String {
    let mut used = 0;
    text.chars()
        .take_while(|c| {
            used += c.len_utf16();
            used <= max
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use fansentry_core::Language;

    fn snapshot(state: State) -> Snapshot {
        Snapshot {
            reading: Reading {
                cpu_c: Some(91),
                cpu_rpm: Some(2_800),
                ..Reading::default()
            },
            state,
            problem: None,
        }
    }

    /// One test only, because the language belongs to the whole process.
    #[test]
    fn texts_are_right_and_fit_in_every_language() {
        for (language, stuck, missing) in [
            (Language::English, "Fan stuck?", "no reading"),
            (Language::Portuguese, "Ventoinha travada?", "sem leitura"),
            (Language::Spanish, "¿Ventilador atascado?", "sin lectura"),
        ] {
            language.set();
            assert!(alert(&snapshot(State::Normal)).is_none());
            assert!(alert(&snapshot(State::Suspected)).is_none());
            assert!(alert(&snapshot(State::NoReading)).is_some());
            let (title, text) = alert(&snapshot(State::Stuck)).unwrap();
            assert_eq!(title, stuck);
            assert!(text.contains("91 °C") && text.encode_utf16().count() <= 255);
            let t = tooltip(&snapshot(State::Stuck));
            assert!(t.starts_with(stuck) && t.contains(missing));
            assert!(t.encode_utf16().count() <= 127);
        }
    }

    #[test]
    fn items_the_model_does_not_have_are_left_out() {
        let mut r = snapshot(State::Normal);
        assert_eq!(menu_lines(&r).len(), 3);
        (r.reading.no_gpu_sensor, r.reading.no_gpu_fan) = (true, true);
        assert_eq!(menu_lines(&r).len(), 2);
        assert!(!tooltip(&r).contains("GPU"));
        (r.reading.no_gpu_sensor, r.reading.gpu_c) = (false, Some(60));
        assert!(tooltip(&r).ends_with("GPU 60 °C"));
    }

    #[test]
    fn truncates_by_utf16_units() {
        assert_eq!(truncate("aé😀b", 3), "aé");
    }
}

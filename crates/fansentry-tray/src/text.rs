use fansentry_core::mode::{Mode, ModeStatus, SwitchError};
use fansentry_core::monitor::Snapshot;
use fansentry_core::{temperature, tr, trf, Reading, State};

fn value(v: Option<impl ToString>, unit: &str) -> String {
    v.map_or(tr("no reading", "sem leitura", "sin lectura").into(), |v| {
        format!("{}{unit}", v.to_string())
    })
}

/// Speed now. Right after a change of mode it is on its way, and not missing.
fn speed(rpm: Option<u16>, r: &Snapshot) -> String {
    if rpm.is_none() && r.settling {
        tr("adjusting", "ajustando", "ajustando").into()
    } else {
        value(rpm, " RPM")
    }
}

/// Temperature and speed of the graphics card, without what this model does not have.
fn graphics(r: &Snapshot) -> Option<String> {
    let l: &Reading = &r.reading;
    let mut parts = Vec::new();
    if !l.no_gpu_sensor {
        parts.push(value(l.gpu_c.map(temperature), ""));
    }
    if !l.no_gpu_fan {
        parts.push(speed(l.gpu_rpm, r));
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
        speed(l.cpu_rpm, r)
    )];
    menu_lines.extend(graphics(r).map(|text| {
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
    menu_lines.extend(r.modes.problem.map(|e| e.to_string()));
    menu_lines
}

/// Text of the menu item that chooses a mode.
pub fn mode_item(mode: Mode, status: &ModeStatus) -> String {
    if status.switching == Some(mode) {
        trf!(
            "{} (changing...)",
            "{} (trocando...)",
            "{} (cambiando...)",
            mode.name()
        )
    } else {
        mode.name().into()
    }
}

/// Title and text about a change of mode, only when `before` did not have it yet.
/// With the window in front, a failure the person asked for already shows there.
pub fn mode_notice(
    before: &ModeStatus,
    now: &ModeStatus,
    in_front: bool,
) -> Option<(&'static str, String)> {
    if now.rescued && !before.rescued {
        return Some((
            tr("G-Mode turned on", "G-Mode ligado", "G-Mode activado"),
            tr(
                "The CPU fan was slow with the CPU hot. If the speed does not go up, save your work and shut down.",
                "A ventoinha estava lenta com o processador quente. Se a rotação não subir, salve seu trabalho e desligue.",
                "El ventilador iba lento con el procesador caliente. Si no acelera, guarda tu trabajo y apaga el equipo.",
            )
            .into(),
        ));
    }
    let problem = now.problem.filter(|e| before.problem != Some(*e))?;
    // A fan that does not speed up matters too much to depend on the page that is open.
    (!in_front || problem == SwitchError::FanDidNotFollow).then(|| {
        (
            tr(
                "Fan mode",
                "Modo das ventoinhas",
                "Modo de los ventiladores",
            ),
            problem.to_string(),
        )
    })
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
            speed(l.cpu_rpm, r),
            graphics(r).map_or(String::new(), |text| format!("\nGPU {text}"))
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
            modes: ModeStatus::default(),
            settling: false,
        }
    }

    #[test]
    fn a_failed_change_of_mode_is_said_once() {
        let idle = ModeStatus::default();
        let failed = ModeStatus {
            problem: Some(SwitchError::NotConfirmed),
            ..idle
        };
        let rescued = ModeStatus {
            rescued: true,
            ..idle
        };
        assert!(mode_notice(&idle, &idle, false).is_none());
        assert!(mode_notice(&idle, &failed, false).is_some());
        assert!(mode_notice(&failed, &failed, false).is_none());
        assert!(mode_notice(&idle, &failed, true).is_none());
        assert!(mode_notice(&idle, &rescued, true).is_some());
        let mut r = snapshot(State::Normal);
        let lines = menu_lines(&r).len();
        r.modes = failed;
        assert_eq!(menu_lines(&r).len(), lines + 1);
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

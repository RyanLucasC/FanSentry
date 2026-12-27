//! What the window writes: the state of the fans, speeds and times.

use fansentry_core::monitor::Snapshot;
use fansentry_core::{temperature, tr, trf, Health, ReadError, State, Unit, FIRST_DAYS};
use std::time::Duration;

/// `hot`: the CPU has been too hot for a while.
pub fn headline(r: &Snapshot, hot: bool) -> (&'static str, String) {
    let l = &r.reading;
    match (r.state, l.cpu_c, l.cpu_rpm) {
        (State::Stuck, Some(c), Some(0)) => (
            tr("Fan stopped?", "Ventoinha parada?", "¿Ventilador parado?"),
            trf!(
                "CPU at {} and fan at 0 RPM.",
                "Processador a {} e ventoinha em 0 RPM.",
                "Procesador a {} y ventilador a 0 RPM.",
                temperature(c)
            ),
        ),
        (State::GpuFanStopped, ..) => (
            tr(
                "Graphics card fan stopped?",
                "Ventoinha da placa parada?",
                "¿Ventilador de la gráfica parado?",
            ),
            tr(
                "It is at 0 RPM with the laptop warm.",
                "Está em 0 RPM com o notebook quente.",
                "Está a 0 RPM con el portátil caliente.",
            )
            .into(),
        ),
        (State::Suspected, _, Some(0)) => (
            tr(
                "Checking the fan",
                "Conferindo a ventoinha",
                "Comprobando el ventilador",
            ),
            tr(
                "The fan is at 0 RPM with the CPU warm. Alert if it lasts.",
                "Ventoinha em 0 RPM, processador quente. Alerta se durar.",
                "Ventilador a 0 RPM con la CPU caliente. Aviso si dura.",
            )
            .into(),
        ),
        (State::Stuck, Some(c), Some(rpm)) => (
            tr("Fan stuck?", "Ventoinha travada?", "¿Ventilador atascado?"),
            trf!(
                "CPU at {} and fan not going above {}.",
                "Processador a {} e rotação parada em {}.",
                "Procesador a {} y el ventilador no pasa de {}.",
                temperature(c),
                speed(Some(rpm))
            ),
        ),
        (State::Stuck, ..) if r.settling => (
            tr("Fan stuck?", "Ventoinha travada?", "¿Ventilador atascado?"),
            tr(
                "Waiting for the new fan speed.",
                "Aguardando a nova rotação da ventoinha.",
                "Esperando la nueva velocidad del ventilador.",
            )
            .into(),
        ),
        (State::Stuck, ..) => (
            tr("Fan stuck?", "Ventoinha travada?", "¿Ventilador atascado?"),
            tr(
                "The last reading failed.",
                "A última leitura falhou.",
                "La última lectura falló.",
            )
            .into(),
        ),
        (State::Suspected, ..) => (
            tr(
                "Checking the fan",
                "Conferindo a ventoinha",
                "Comprobando el ventilador",
            ),
            tr(
                "Hot CPU and slow fan. Alert if it lasts 20 seconds.",
                "Processador quente, rotação baixa. Alerta se durar 20 s.",
                "Procesador caliente, ventilador lento. Aviso si dura 20 s.",
            )
            .into(),
        ),
        (State::Normal, ..) if r.settling => (
            tr(
                "Adjusting the fans",
                "Ajustando as ventoinhas",
                "Ajustando los ventiladores",
            ),
            String::new(),
        ),
        (State::Normal, Some(_), Some(0)) => (
            tr(
                "The CPU fan is not turning",
                "Ventoinha da CPU parada",
                "El ventilador de la CPU no gira",
            ),
            r.problem.clone().unwrap_or(
                tr(
                    "It can stop while the CPU is cool.",
                    "Ela pode parar com o processador frio.",
                    "Puede detenerse con el procesador frío.",
                )
                .into(),
            ),
        ),
        (State::Normal, Some(_), Some(_)) if hot => (
            tr(
                "The CPU is hot",
                "Processador quente",
                "Procesador caliente",
            ),
            r.problem.clone().unwrap_or(
                tr(
                    "The fans are responding.",
                    "As ventoinhas estão respondendo.",
                    "Los ventiladores responden.",
                )
                .into(),
            ),
        ),
        (State::Normal, Some(_), Some(_)) => (
            tr(
                "Fans are responding",
                "Ventoinhas respondendo",
                "Los ventiladores responden",
            ),
            r.problem.clone().unwrap_or_default(),
        ),
        _ if l.cpu_not_reported() => (
            tr(
                "No fan alert on this model",
                "Sem alerta neste modelo",
                "Sin aviso en este modelo",
            ),
            r.problem.clone().unwrap_or_default(),
        ),
        // The number received only matters to whoever reads the terminal.
        _ if l
            .failures
            .iter()
            .any(|f| matches!(f.1, ReadError::ImpossibleValue(_))) =>
        {
            (
                tr("No reading", "Sem leitura", "Sin lectura"),
                tr(
                    "The laptop sent an invalid reading. Trying again.",
                    "O notebook enviou uma leitura inválida. Tentando de novo.",
                    "El portátil envió una lectura no válida. Intentando de nuevo.",
                )
                .into(),
            )
        }
        _ => (
            tr("No reading", "Sem leitura", "Sin lectura"),
            r.problem.clone().unwrap_or_else(|| {
                tr("Trying again.", "Tentando de novo.", "Intentando de nuevo.").into()
            }),
        ),
    }
}

/// What the summary says about how the laptop cools down.
pub fn health(h: Health) -> String {
    // A difference, not a temperature: Fahrenheit only changes the size of each degree.
    let degrees = |c: i32| match Unit::current() {
        Unit::Celsius => format!("{} °C", c.abs()),
        Unit::Fahrenheit => format!("{} °F", c.abs() * 9 / 5),
    };
    match h {
        Health::Learning(days) => trf!(
            "Learning how your laptop heats up: day {days} of {FIRST_DAYS}.",
            "Aprendendo como seu notebook esquenta: dia {days} de {FIRST_DAYS}.",
            "Aprendiendo cómo se calienta tu portátil: día {days} de {FIRST_DAYS}."
        ),
        Health::Waiting => tr(
            "It needs a few more days of use to compare.",
            "Faltam alguns dias de uso para comparar.",
            "Faltan algunos días de uso para comparar.",
        )
        .into(),
        Health::Changed(c) if h.is_hotter() => trf!(
            "{} hotter than before for the same work. It may need cleaning.",
            "{} mais quente que antes no mesmo esforço. Pode precisar de limpeza.",
            "{} más caliente que antes con el mismo esfuerzo. Puede necesitar limpieza.",
            degrees(c)
        ),
        Health::Changed(c) if c > 0 => trf!(
            "{} above the first days for the same work. Normal.",
            "{} acima dos primeiros dias, no mesmo esforço. Normal.",
            "{} por encima de los primeros días, con el mismo esfuerzo. Normal.",
            degrees(c)
        ),
        Health::Changed(_) => tr(
            "No hotter than in the first days, for the same work.",
            "Não esquenta mais que nos primeiros dias, no mesmo esforço.",
            "No se calienta más que en los primeros días, con el mismo esfuerzo.",
        )
        .into(),
    }
}

pub fn capitalize(headline: &str) -> String {
    let mut letters = headline.chars();
    letters
        .next()
        .map(|c| c.to_uppercase().chain(letters).collect())
        .unwrap_or_default()
}

/// `3800` becomes `3,800 RPM`, or `3.800 RPM` in Portuguese and Spanish.
pub fn speed(rpm: Option<u16>) -> String {
    match rpm {
        None => tr("no reading", "sem leitura", "sin lectura").into(),
        Some(v) if v >= 1_000 => trf!(
            "{},{:03} RPM",
            "{}.{:03} RPM",
            "{}.{:03} RPM",
            v / 1_000,
            v % 1_000
        ),
        Some(v) => format!("{v} RPM"),
    }
}

/// Speed now. Right after a change of mode it is on its way, and not missing.
pub fn speed_now(rpm: Option<u16>, settling: bool) -> String {
    match rpm {
        None if settling => tr("adjusting", "ajustando", "ajustando").into(),
        rpm => speed(rpm),
    }
}

/// `5 min ago`.
pub fn ago(seconds: u64) -> String {
    match seconds {
        0..30 => tr("now", "agora", "ahora").into(),
        30..60 => trf!("{seconds} s ago", "há {seconds} s", "hace {seconds} s"),
        60..3_600 => trf!("{} min ago", "há {} min", "hace {} min", seconds / 60),
        _ => trf!("{} ago", "há {}", "hace {}", lasting(seconds)),
    }
}

/// `5 h 20 min`.
pub fn lasting(seconds: u64) -> String {
    match (seconds / 3_600, seconds / 60 % 60) {
        (0, 0) => format!("{seconds} s"),
        (0, m) => format!("{m} min"),
        (h, 0) => format!("{h} h"),
        (h, m) => format!("{h} h {m} min"),
    }
}

/// `21:34`, some time before a moment written as `2026-12-24 22:00:00`.
pub fn clock(now: &str, age: Duration) -> Option<String> {
    let mut parts = now
        .split(' ')
        .nth(1)?
        .split(':')
        .map(|p| p.parse::<u64>().ok());
    let minutes = parts.next()?? * 60 + parts.next()??;
    let then = (minutes + 2 * 1_440).checked_sub(age.as_secs() / 60)? % 1_440;
    Some(format!("{:02}:{:02}", then / 60, then % 60))
}

/// The language belongs to the whole process, and tests run side by side: the one that changes it and
/// the ones that compare translated texts take turns.
#[cfg(test)]
pub fn language_turn() -> std::sync::MutexGuard<'static, ()> {
    static TURN: std::sync::Mutex<()> = std::sync::Mutex::new(());
    TURN.lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

#[cfg(test)]
mod tests {
    use super::*;
    use fansentry_core::{Language, Reading};

    #[test]
    fn numbers_and_sentences_in_every_language() {
        let _turn = language_turn();
        assert_eq!(speed(Some(3_050)), "3,050 RPM");
        assert_eq!(speed(Some(0)), "0 RPM");
        assert_eq!(speed(None), "no reading");
        assert_eq!(capitalize("é só"), "É só");
        assert_eq!(ago(3 * 3_600 + 1_200), "3 h 20 min ago");
        let at = |age| clock("2026-12-24 00:10:00", Duration::from_secs(age)).unwrap();
        assert_eq!(
            (at(0), at(1_200), at(86_400)),
            ("00:10".into(), "23:50".into(), "00:10".into())
        );
        assert_eq!(clock("?", Duration::ZERO), None);
        let mut r = Snapshot {
            reading: Reading {
                cpu_c: Some(91),
                cpu_rpm: Some(2_800),
                ..Reading::default()
            },
            state: State::Stuck,
            problem: None,
            modes: Default::default(),
            settling: false,
        };
        assert!(headline(&r, false).1.contains("91 °C") && headline(&r, false).1.contains("2,800"));
        r.reading.cpu_rpm = Some(0);
        assert_eq!(headline(&r, false).0, "Fan stopped?");
        r.state = State::GpuFanStopped;
        assert_eq!(headline(&r, false).0, "Graphics card fan stopped?");
        assert!(health(Health::Changed(9)).starts_with("9 °C hotter"));
        assert!(health(Health::Changed(-3)).starts_with("No hotter"));
        assert!(health(Health::Learning(3)).contains("day 3 of 14"));
        (r.state, r.reading.cpu_rpm) = (State::Normal, Some(2_800));
        assert_eq!(headline(&r, false).0, "Fans are responding");
        assert_eq!(headline(&r, true).0, "The CPU is hot");
        r.state = State::Suspected;
        assert_eq!(headline(&r, true).0, "Checking the fan");
        r.state = State::Normal;
        (r.settling, r.reading.cpu_rpm) = (true, None);
        assert_eq!(headline(&r, false).0, "Adjusting the fans");
        assert_eq!(speed_now(None, true), "adjusting");
        assert_eq!(speed_now(None, false), "no reading");
        r.settling = false;
        r.reading = Reading::default();
        assert_eq!(headline(&r, false).0, "No reading");
        Language::Portuguese.set();
        assert_eq!(headline(&r, false).0, "Sem leitura");
        assert_eq!(speed(Some(3_050)), "3.050 RPM");
        Language::Spanish.set();
        assert_eq!(headline(&r, false).0, "Sin lectura");
    }
}

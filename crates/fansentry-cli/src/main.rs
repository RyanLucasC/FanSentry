use fansentry_core::{
    max_speed, temperature, tr, trf, Detector, History, Inventory, Language, ReadError, Reading,
    Source, State, CPU_FAN, GPU_FAN, VERSION,
};
use fansentry_sim::{Scenario, Simulator};
use fansentry_wmi::{
    harden_process, history_path, load_language, load_unit, local_timestamp, model, name_in_use,
    Laptop, TRAY_NAME,
};
use std::path::PathBuf;
use std::process::ExitCode;
use std::thread;
use std::time::{Duration, Instant};

const HELP_EN: &str = "\
Usage:
  fansentry status                 shows temperature and fan speed now
  fansentry record                 records the history until you press Ctrl+C

Options for record:
  --interval SECONDS               time between readings, from 1 to 60 (default: 2)
  --for SECONDS                    stops by itself after this long
  --file PATH                      where to record (default: %LOCALAPPDATA%\\FanSentry\\history.csv)

For both commands:
  --simulate SCENARIO              uses a simulated laptop:
                                   idle, load, g-mode, stuck, stopped, gpu-stopped, emergency, cool, hot, silent, faulty, other-model or mode-fails
  --lang en|pt|es                  language (default: the one chosen in the window, or Windows')

These commands only read. They change nothing on the laptop.";

const HELP_PT: &str = "\
Uso:
  fansentry status                 mostra temperatura e rotação agora
  fansentry record                 grava o histórico até você apertar Ctrl+C

Opções de record:
  --interval SEGUNDOS              tempo entre leituras, de 1 a 60 (padrão: 2)
  --for SEGUNDOS                   para sozinho depois desse tempo
  --file CAMINHO                   onde gravar (padrão: %LOCALAPPDATA%\\FanSentry\\history.csv)

Nos dois comandos:
  --simulate CENARIO               usa um notebook simulado:
                                   idle, load, g-mode, stuck, stopped, gpu-stopped, emergency, cool, hot, silent, faulty, other-model ou mode-fails
  --lang en|pt|es                  idioma (padrão: o escolhido na janela, ou o do Windows)

Estes comandos só leem. Eles não mudam nada no notebook.";

const HELP_ES: &str = "\
Uso:
  fansentry status                 muestra la temperatura y la velocidad ahora
  fansentry record                 guarda el historial hasta que pulses Ctrl+C

Opciones de record:
  --interval SEGUNDOS              tiempo entre lecturas, de 1 a 60 (por defecto: 2)
  --for SEGUNDOS                   se detiene solo después de ese tiempo
  --file RUTA                      dónde guardar (por defecto: %LOCALAPPDATA%\\FanSentry\\history.csv)

En los dos comandos:
  --simulate ESCENARIO             usa un portátil simulado:
                                   idle, load, g-mode, stuck, stopped, gpu-stopped, emergency, cool, hot, silent, faulty, other-model o mode-fails
  --lang en|pt|es                  idioma (por defecto: el elegido en la ventana, o el de Windows)

Estos comandos solo leen. No cambian nada en el portátil.";

macro_rules! say {
    ($($t:tt)*) => { println!("{}", trf!($($t)*)) };
}
macro_rules! complain {
    ($($t:tt)*) => { eprintln!("{}", trf!($($t)*)) };
}

#[derive(Debug, PartialEq, Eq)]
struct Options {
    record: bool,
    simulate: Option<Scenario>,
    interval: Duration,
    run_for: Option<Duration>,
    file: Option<PathBuf>,
}

/// `Ok(None)` means show the help.
fn parse_args(arguments: &[String]) -> Result<Option<Options>, String> {
    let mut items = arguments.iter();
    let record = match items.next().map(String::as_str) {
        Some("status") => false,
        Some("record") => true,
        None | Some("help" | "--help" | "-h") => return Ok(None),
        Some(other) => {
            return Err(trf!(
                "unknown command: {other}",
                "comando desconhecido: {other}",
                "comando desconocido: {other}"
            ))
        }
    };
    let mut o = Options {
        record,
        simulate: None,
        interval: Duration::from_secs(2),
        run_for: None,
        file: None,
    };
    while let Some(option) = items.next() {
        let record_only = ["--interval", "--for", "--file"].contains(&option.as_str());
        if !["--simulate", "--lang"].contains(&option.as_str()) && !(record_only && record) {
            return Err(trf!(
                "unknown option for this command: {option}",
                "opção desconhecida neste comando: {option}",
                "opción desconocida en este comando: {option}"
            ));
        }
        let value = items.next().ok_or_else(|| {
            trf!(
                "missing value for {option}",
                "faltou o valor de {option}",
                "falta el valor de {option}"
            )
        })?;
        let seconds = |limit: u64| match value.parse::<u64>() {
            Ok(n) if (1..=limit).contains(&n) => Ok(Duration::from_secs(n)),
            _ => Err(trf!(
                "{option} accepts 1 to {limit} seconds",
                "{option} aceita de 1 a {limit} segundos",
                "{option} acepta de 1 a {limit} segundos"
            )),
        };
        match option.as_str() {
            "--interval" => o.interval = seconds(60)?,
            "--for" => o.run_for = Some(seconds(86_400)?),
            "--lang" => Language::from_code(value)
                .ok_or_else(|| {
                    trf!(
                        "unknown language: {value}",
                        "idioma desconhecido: {value}",
                        "idioma desconocido: {value}"
                    )
                })?
                .set(),
            "--file" => o.file = Some(PathBuf::from(value)),
            _ => {
                o.simulate = Some(Scenario::by_name(value).ok_or_else(|| {
                    trf!(
                        "unknown scenario: {value}",
                        "cenário desconhecido: {value}",
                        "escenario desconocido: {value}"
                    )
                })?)
            }
        }
    }
    Ok(Some(o))
}

fn main() -> ExitCode {
    harden_process();
    load_unit().set();
    load_language().set();
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    let options = match parse_args(&arguments) {
        Ok(Some(o)) => o,
        Ok(None) => {
            println!("FanSentry {VERSION}\n\n{}", tr(HELP_EN, HELP_PT, HELP_ES));
            return ExitCode::SUCCESS;
        }
        Err(e) => {
            eprintln!("{e}\n\n{}", tr(HELP_EN, HELP_PT, HELP_ES));
            return ExitCode::from(2);
        }
    };
    let result = if options.record {
        record(&options)
    } else {
        status(&options)
    };
    match result {
        Ok(code) => code,
        Err(e) => {
            complain!("Error: {e}", "Erro: {e}", "Error: {e}");
            ExitCode::FAILURE
        }
    }
}

fn explain(e: ReadError) -> String {
    match e {
        ReadError::NoPermission => {
            trf!(
                "{e}.\nOpen the terminal as administrator and try again.",
                "{e}.\nAbra o terminal como administrador e tente de novo.",
                "{e}.\nAbre la terminal como administrador e inténtalo de nuevo."
            )
        }
        _ => format!("{e}."),
    }
}

fn open(o: &Options) -> Result<(Box<dyn Source>, Inventory), String> {
    let mut source: Box<dyn Source> = match o.simulate {
        Some(c) => Box::new(Simulator::new(c)),
        None => Box::new(Laptop::connect().map_err(explain)?),
    };
    let inventory = Inventory::discover(source.as_mut()).map_err(explain)?;
    Ok((source, inventory))
}

fn text(value: Option<impl ToString>, unit: &str) -> String {
    match value {
        Some(v) => format!("{}{unit}", v.to_string()),
        None => tr("no reading", "sem leitura", "sin lectura").into(),
    }
}

fn status(o: &Options) -> Result<ExitCode, String> {
    let (mut source, inventory) = open(o)?;
    let mut l = Reading::take(source.as_mut(), &inventory);
    let mut percent = |name, fan, rpm: Option<u16>| {
        let rpm = rpm?;
        match max_speed(source.as_mut(), fan) {
            Ok(max) => Some(trf!(
                "{}% of {max}",
                "{}% de {max}",
                "{}% de {max}",
                (u32::from(rpm) * 100 + u32::from(max) / 2) / u32::from(max)
            )),
            Err(e) => {
                // Some models do not report it, and nothing is wrong with them.
                if e.is_fatal() {
                    l.failures.push((name, e));
                }
                None
            }
        }
    };
    let cpu = percent(
        tr(
            "CPU max speed",
            "rotação máxima da CPU",
            "velocidad máxima de la CPU",
        ),
        CPU_FAN,
        l.cpu_rpm,
    );
    let gpu = percent(
        tr(
            "GPU max speed",
            "rotação máxima da GPU",
            "velocidad máxima de la GPU",
        ),
        GPU_FAN,
        l.gpu_rpm,
    );
    let name = match o.simulate {
        Some(_) => tr("Simulated laptop", "Notebook simulado", "Portátil simulado").into(),
        None => model().unwrap_or_else(|| {
            tr(
                "Model not reported",
                "Modelo não informado",
                "Modelo no informado",
            )
            .into()
        }),
    };
    println!("{name}\n");
    say!(
        "CPU              {:>11}   {:>11}   {}",
        "Processador      {:>11}   {:>11}   {}",
        "Procesador       {:>11}   {:>11}   {}",
        text(l.cpu_c.map(temperature), ""),
        text(l.cpu_rpm, " RPM"),
        cpu.unwrap_or_default()
    );
    say!(
        "Graphics card    {:>11}   {:>11}   {}",
        "Placa de vídeo   {:>11}   {:>11}   {}",
        "Tarjeta gráfica  {:>11}   {:>11}   {}",
        optional(l.no_gpu_sensor, text(l.gpu_c.map(temperature), "")),
        optional(l.no_gpu_fan, text(l.gpu_rpm, " RPM")),
        gpu.unwrap_or_default()
    );
    say!(
        "Profile          {}",
        "Perfil           {}",
        "Perfil           {}",
        text(l.profile, "")
    );
    let g = l.g_mode.map(|g| {
        if g {
            tr("on", "ligado", "activado")
        } else {
            tr("off", "desligado", "desactivado")
        }
    });
    let g = match g {
        None if !inventory.has_g_mode => {
            tr("not available", "não disponível", "no disponible").to_string()
        }
        g => text(g, ""),
    };
    println!("G-Mode           {g}");
    // Identifies the hardware in a report about a new model.
    let codes = |list: &[u8]| {
        let list: Vec<String> = list.iter().map(|c| format!("{c:02X}")).collect();
        list.join(" ")
    };
    say!(
        "Fans             {}\nSensors          {}",
        "Ventoinhas       {}\nSensores         {}",
        "Ventiladores     {}\nSensores         {}",
        codes(&inventory.fans),
        codes(&inventory.sensors)
    );
    for (name, error) in &l.failures {
        complain!(
            "Failed: {name}: {error}",
            "Falhou: {name}: {error}",
            "Falló: {name}: {error}"
        );
    }
    Ok(if l.failures.is_empty() {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    })
}

/// An item that this model does not have is a dash, not a failed reading.
fn optional(absent: bool, text: String) -> String {
    if absent {
        "–".into()
    } else {
        text
    }
}

fn record(o: &Options) -> Result<ExitCode, String> {
    let path = match &o.file {
        Some(c) => c.clone(),
        None if o.simulate.is_some() => {
            return Err(tr(
                "A simulation does not go into the real history. Choose a file with --file",
                "Uma simulação não entra no histórico real. Escolha um arquivo com --file",
                "Una simulación no se guarda en el historial real. Elige un archivo con --file",
            )
            .into())
        }
        // Two programs moving the same file to the previous one would lose rows.
        None if name_in_use(TRAY_NAME) => {
            return Err(tr(
                "The tray is already recording the history. To record another one, use --file",
                "A bandeja já está gravando o histórico. Para gravar outro, use --file",
                "La bandeja ya está guardando el historial. Para guardar otro, usa --file",
            )
            .into())
        }
        None => history_path().ok_or(tr(
            "user folder not found",
            "não achei a pasta do usuário",
            "no encontré la carpeta del usuario",
        ))?,
    };
    let (mut source, inventory) = open(o)?;
    let record = |e: std::io::Error| {
        trf!(
            "could not record the history: {e}",
            "não consegui gravar o histórico: {e}",
            "no se pudo guardar el historial: {e}"
        )
    };
    let mut history = History::open(&path).map_err(record)?;
    say!(
        "Recording to {}",
        "Gravando em {}",
        "Guardando en {}",
        path.display()
    );
    say!(
        "Press Ctrl+C to stop.\n",
        "Aperte Ctrl+C para parar.\n",
        "Pulsa Ctrl+C para parar.\n"
    );

    let began = Instant::now();
    let mut detector = Detector::for_laptop(&inventory);
    let mut previous = State::Normal;
    loop {
        let round = Instant::now();
        let l = Reading::take(source.as_mut(), &inventory);
        let state = detector.observe(began.elapsed(), &l);
        let timestamp = local_timestamp();
        history.record(&timestamp, &l, state).map_err(record)?;
        println!(
            "{timestamp}   CPU {} {}   GPU {} {}",
            text(l.cpu_c.map(temperature), ""),
            text(l.cpu_rpm, " RPM"),
            optional(l.no_gpu_sensor, text(l.gpu_c.map(temperature), "")),
            optional(l.no_gpu_fan, text(l.gpu_rpm, " RPM"))
        );
        if state != previous {
            notify(state);
            previous = state;
        }
        if o.run_for.is_some_and(|limit| began.elapsed() >= limit) {
            return Ok(ExitCode::SUCCESS);
        }
        thread::sleep(o.interval.saturating_sub(round.elapsed()));
    }
}

fn notify(state: State) {
    match state {
        State::Stuck => say!(
            "\nWARNING: the CPU fan may be stuck. The CPU is hot and the fan does not speed up.\n\
             Save your work. If it does not improve: shut down the laptop, unplug the charger and\n\
             hold the power button for 30 seconds.\n",
            "\nATENÇÃO: a ventoinha da CPU pode estar travada. A CPU está quente e a rotação não sobe.\n\
             Salve seu trabalho. Se não melhorar: desligue o notebook, tire o carregador e\n\
             segure o botão de ligar por 30 segundos.\n",
            "\nATENCIÓN: el ventilador de la CPU puede estar atascado. La CPU está caliente y el ventilador no acelera.\n\
             Guarda tu trabajo. Si no mejora: apaga el portátil, desconecta el cargador y\n\
             mantén pulsado el botón de encendido 30 segundos.\n"
        ),
        State::GpuFanStopped => say!(
            "\nWARNING: the graphics card fan is at 0 RPM with the laptop warm.\n\
             Save your work. If it does not turn again, shut down the laptop.\n",
            "\nATENÇÃO: a ventoinha da placa de vídeo está em 0 RPM com o notebook quente.\n\
             Salve seu trabalho. Se ela não voltar a girar, desligue o notebook.\n",
            "\nATENCIÓN: el ventilador de la gráfica está a 0 RPM con el portátil caliente.\n\
             Guarda tu trabajo. Si no vuelve a girar, apaga el portátil.\n"
        ),
        State::NoReading => say!("\nWARNING: several readings in a row failed. There is no way to tell whether the fans are fine.\n", "\nATENÇÃO: várias leituras seguidas falharam. Não dá para saber se as ventoinhas estão bem.\n", "\nATENCIÓN: fallaron varias lecturas seguidas. No se puede saber si los ventiladores están bien.\n"
        ),
        State::Suspected => say!("Hot CPU with a slow fan. Watching.", "CPU quente com rotação baixa. Observando.", "CPU caliente con el ventilador lento. Observando."),
        State::Normal => say!("Back to normal.", "Voltou ao normal.", "Volvió a la normalidad."),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(text: &str) -> Result<Option<Options>, String> {
        let items: Vec<String> = text.split_whitespace().map(String::from).collect();
        parse_args(&items)
    }

    #[test]
    fn understands_the_commands() {
        assert_eq!(read(""), Ok(None));
        assert!(!read("status").unwrap().unwrap().record);
        let o = read("record --interval 5 --for 60 --simulate stuck")
            .unwrap()
            .unwrap();
        assert_eq!(o.interval, Duration::from_secs(5));
        assert_eq!(o.run_for, Some(Duration::from_secs(60)));
        assert_eq!(o.simulate, Some(Scenario::Stuck));
    }

    #[test]
    fn refuses_bad_requests() {
        for t in [
            "gmode",
            "status --for 5",
            "record --interval 0",
            "record --interval",
            "status --simulate x",
        ] {
            assert!(read(t).is_err(), "{t}");
        }
    }
}

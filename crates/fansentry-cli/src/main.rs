use fansentry_core::{
    rotacao_maxima, Detector, Erro, Estado, Fonte, Historico, Inventario, Leitura, VENTOINHA_CPU,
    VENTOINHA_GPU, VERSAO,
};
use fansentry_sim::{Cenario, Simulador};
use fansentry_wmi::{hora_local, modelo, proteger_processo, Notebook};
use std::path::PathBuf;
use std::process::ExitCode;
use std::thread;
use std::time::{Duration, Instant};

const AJUDA: &str = "\
Uso:
  fansentry status                 mostra temperatura e rotação agora
  fansentry registrar              grava o histórico até você apertar Ctrl+C

Opções de registrar:
  --intervalo SEGUNDOS             tempo entre leituras, de 1 a 60 (padrão: 2)
  --por SEGUNDOS                   para sozinho depois desse tempo
  --arquivo CAMINHO                onde gravar (padrão: %LOCALAPPDATA%\\FanSentry\\historico.csv)

Nos dois comandos:
  --simular CENARIO                usa um notebook simulado:
                                   parado, carga, g-mode, travado, mudo ou defeito

O FanSentry só lê. Ele não muda nada no notebook.";

#[derive(Debug, PartialEq, Eq)]
struct Opcoes {
    registrar: bool,
    simular: Option<Cenario>,
    intervalo: Duration,
    por: Option<Duration>,
    arquivo: Option<PathBuf>,
}

/// `Ok(None)` significa mostrar a ajuda.
fn interpretar(argumentos: &[String]) -> Result<Option<Opcoes>, String> {
    let mut itens = argumentos.iter();
    let registrar = match itens.next().map(String::as_str) {
        Some("status") => false,
        Some("registrar") => true,
        None | Some("ajuda" | "--help" | "-h") => return Ok(None),
        Some(outro) => return Err(format!("comando desconhecido: {outro}")),
    };
    let mut o = Opcoes {
        registrar,
        simular: None,
        intervalo: Duration::from_secs(2),
        por: None,
        arquivo: None,
    };
    while let Some(opcao) = itens.next() {
        let so_registrar = ["--intervalo", "--por", "--arquivo"].contains(&opcao.as_str());
        if opcao != "--simular" && !(so_registrar && registrar) {
            return Err(format!("opção desconhecida neste comando: {opcao}"));
        }
        let valor = itens
            .next()
            .ok_or_else(|| format!("faltou o valor de {opcao}"))?;
        let segundos = |limite: u64| match valor.parse::<u64>() {
            Ok(n) if (1..=limite).contains(&n) => Ok(Duration::from_secs(n)),
            _ => Err(format!("{opcao} aceita de 1 a {limite} segundos")),
        };
        match opcao.as_str() {
            "--intervalo" => o.intervalo = segundos(60)?,
            "--por" => o.por = Some(segundos(86_400)?),
            "--arquivo" => o.arquivo = Some(PathBuf::from(valor)),
            _ => {
                o.simular = Some(
                    Cenario::por_nome(valor)
                        .ok_or_else(|| format!("cenário desconhecido: {valor}"))?,
                )
            }
        }
    }
    Ok(Some(o))
}

fn main() -> ExitCode {
    proteger_processo();
    let argumentos: Vec<String> = std::env::args().skip(1).collect();
    let opcoes = match interpretar(&argumentos) {
        Ok(Some(o)) => o,
        Ok(None) => {
            println!("FanSentry {VERSAO}\n\n{AJUDA}");
            return ExitCode::SUCCESS;
        }
        Err(e) => {
            eprintln!("{e}\n\n{AJUDA}");
            return ExitCode::from(2);
        }
    };
    let resultado = if opcoes.registrar {
        registrar(&opcoes)
    } else {
        status(&opcoes)
    };
    match resultado {
        Ok(codigo) => codigo,
        Err(e) => {
            eprintln!("Erro: {e}");
            ExitCode::FAILURE
        }
    }
}

fn explicar(e: Erro) -> String {
    match e {
        Erro::SemPermissao => {
            format!("{e}.\nAbra o terminal como administrador e tente de novo.")
        }
        _ => format!("{e}."),
    }
}

fn abrir(o: &Opcoes) -> Result<(Box<dyn Fonte>, Inventario), String> {
    let mut fonte: Box<dyn Fonte> = match o.simular {
        Some(c) => Box::new(Simulador::novo(c)),
        None => Box::new(Notebook::conectar().map_err(explicar)?),
    };
    let inventario = Inventario::descobrir(fonte.as_mut()).map_err(explicar)?;
    Ok((fonte, inventario))
}

fn texto(valor: Option<impl ToString>, unidade: &str) -> String {
    match valor {
        Some(v) => format!("{}{unidade}", v.to_string()),
        None => "sem leitura".into(),
    }
}

fn status(o: &Opcoes) -> Result<ExitCode, String> {
    let (mut fonte, inventario) = abrir(o)?;
    let mut l = Leitura::obter(fonte.as_mut(), &inventario);
    let mut porcento = |nome, ventoinha, rpm: Option<u16>| {
        let rpm = rpm?;
        match rotacao_maxima(fonte.as_mut(), ventoinha) {
            Ok(maxima) => Some(format!(
                "{}% de {maxima}",
                (u32::from(rpm) * 100 + u32::from(maxima) / 2) / u32::from(maxima)
            )),
            Err(e) => {
                l.falhas.push((nome, e));
                None
            }
        }
    };
    let cpu = porcento("rotação máxima da CPU", VENTOINHA_CPU, l.cpu_rpm);
    let gpu = porcento("rotação máxima da GPU", VENTOINHA_GPU, l.gpu_rpm);
    let nome = match o.simular {
        Some(_) => "Notebook simulado".into(),
        None => modelo().unwrap_or_else(|| "Modelo não informado".into()),
    };
    println!("{nome}\n");
    println!(
        "Processador      {:>11}   {:>11}   {}",
        texto(l.cpu_c, " °C"),
        texto(l.cpu_rpm, " RPM"),
        cpu.unwrap_or_default()
    );
    println!(
        "Placa de vídeo   {:>11}   {:>11}   {}",
        texto(l.gpu_c, " °C"),
        texto(l.gpu_rpm, " RPM"),
        gpu.unwrap_or_default()
    );
    println!("Perfil           {}", texto(l.perfil, ""));
    let g = l.g_mode.map(|g| if g { "ligado" } else { "desligado" });
    println!("G-Mode           {}", texto(g, ""));
    for (nome, erro) in &l.falhas {
        eprintln!("Falhou: {nome}: {erro}");
    }
    Ok(if l.falhas.is_empty() {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    })
}

fn registrar(o: &Opcoes) -> Result<ExitCode, String> {
    let caminho = match &o.arquivo {
        Some(c) => c.clone(),
        None => Historico::caminho_padrao().ok_or("não achei a pasta LOCALAPPDATA")?,
    };
    let (mut fonte, inventario) = abrir(o)?;
    let gravar = |e: std::io::Error| format!("não consegui gravar o histórico: {e}");
    let mut historico = Historico::abrir(&caminho).map_err(gravar)?;
    println!("Gravando em {}", caminho.display());
    println!("Aperte Ctrl+C para parar.\n");

    let inicio = Instant::now();
    let mut detector = Detector::default();
    let mut anterior = Estado::Normal;
    loop {
        let volta = Instant::now();
        let l = Leitura::obter(fonte.as_mut(), &inventario);
        let estado = detector.observar(inicio.elapsed(), &l);
        let hora = hora_local();
        historico.gravar(&hora, &l, estado).map_err(gravar)?;
        println!(
            "{hora}   CPU {} {}   GPU {} {}",
            texto(l.cpu_c, " °C"),
            texto(l.cpu_rpm, " RPM"),
            texto(l.gpu_c, " °C"),
            texto(l.gpu_rpm, " RPM")
        );
        if estado != anterior {
            avisar(estado);
            anterior = estado;
        }
        if o.por.is_some_and(|limite| inicio.elapsed() >= limite) {
            return Ok(ExitCode::SUCCESS);
        }
        thread::sleep(o.intervalo.saturating_sub(volta.elapsed()));
    }
}

fn avisar(estado: Estado) {
    match estado {
        Estado::Travada => println!(
            "\nATENÇÃO: a ventoinha da CPU pode estar travada. A CPU está quente e a rotação não sobe.\n\
             Salve seu trabalho. Se não melhorar: desligue o notebook, tire o carregador e\n\
             segure o botão de ligar por 30 segundos.\n"
        ),
        Estado::SemLeitura => println!(
            "\nATENÇÃO: várias leituras seguidas falharam. Não dá para saber se as ventoinhas estão bem.\n"
        ),
        Estado::Suspeita => println!("CPU quente com rotação baixa. Observando."),
        Estado::Normal => println!("Voltou ao normal."),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ler(texto: &str) -> Result<Option<Opcoes>, String> {
        let itens: Vec<String> = texto.split_whitespace().map(String::from).collect();
        interpretar(&itens)
    }

    #[test]
    fn entende_os_comandos() {
        assert_eq!(ler(""), Ok(None));
        assert!(!ler("status").unwrap().unwrap().registrar);
        let o = ler("registrar --intervalo 5 --por 60 --simular travado")
            .unwrap()
            .unwrap();
        assert_eq!(o.intervalo, Duration::from_secs(5));
        assert_eq!(o.por, Some(Duration::from_secs(60)));
        assert_eq!(o.simular, Some(Cenario::Travado));
    }

    #[test]
    fn recusa_pedidos_errados() {
        for t in [
            "gmode",
            "status --por 5",
            "registrar --intervalo 0",
            "registrar --intervalo",
            "status --simular x",
        ] {
            assert!(ler(t).is_err(), "{t}");
        }
    }
}

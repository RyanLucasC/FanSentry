use crate::{Estado, Leitura};
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::time::Duration;

const CABECALHO: &str = "hora;cpu_c;gpu_c;cpu_rpm;gpu_rpm;perfil;g_mode;estado\n";
/// Ao passar disso, o arquivo vira `.anterior.csv` e começa outro.
const TAMANHO_MAXIMO: u64 = 2 * 1024 * 1024;

/// Histórico em CSV separado por ponto e vírgula, que o Excel em português abre direto.
pub struct Historico {
    caminho: PathBuf,
    arquivo: File,
    /// Manter a pasta aberta impede que alguém a troque por um atalho para outro lugar.
    _pasta: Option<File>,
    tamanho: u64,
    maximo: u64,
}

impl Historico {
    /// `%LOCALAPPDATA%\\FanSentry\\historico.csv`
    pub fn caminho_padrao() -> Option<PathBuf> {
        let base = std::env::var_os("LOCALAPPDATA")?;
        Some(PathBuf::from(base).join("FanSentry").join("historico.csv"))
    }

    pub fn abrir(caminho: &Path) -> io::Result<Historico> {
        Historico::com_limite(caminho, TAMANHO_MAXIMO)
    }

    fn com_limite(caminho: &Path, maximo: u64) -> io::Result<Historico> {
        let pasta = match caminho.parent().filter(|p| !p.as_os_str().is_empty()) {
            Some(p) => {
                fs::create_dir_all(p)?;
                Some(abrir_pasta(p)?)
            }
            None => None,
        };
        let (arquivo, tamanho) = iniciar(caminho, pasta.as_ref())?;
        Ok(Historico {
            caminho: caminho.to_path_buf(),
            arquivo,
            _pasta: pasta,
            tamanho,
            maximo,
        })
    }

    pub fn gravar(&mut self, hora: &str, leitura: &Leitura, estado: Estado) -> io::Result<()> {
        let linha = linha(hora, leitura, estado);
        if self.tamanho + linha.len() as u64 > self.maximo {
            fs::rename(&self.caminho, self.caminho.with_extension("anterior.csv"))?;
            (self.arquivo, self.tamanho) = iniciar(&self.caminho, self._pasta.as_ref())?;
        }
        self.arquivo.write_all(linha.as_bytes())?;
        self.tamanho += linha.len() as u64;
        Ok(())
    }
}

/// Leituras gravadas há no máximo `limite`, com a idade de cada uma, da mais antiga para a mais nova.
/// Sem arquivo ou com linhas estragadas, devolve só o que der para aproveitar.
pub fn recentes(caminho: &Path, agora: &str, limite: Duration) -> Vec<(Duration, Leitura)> {
    let (Ok(texto), Some(agora)) = (final_do_arquivo(caminho), segundos(agora)) else {
        return Vec::new();
    };
    texto
        .lines()
        .filter_map(|l| {
            let c: Vec<&str> = l.split(';').collect();
            let idade = Duration::from_secs(agora.checked_sub(segundos(c.first()?)?)?);
            let leitura = Leitura {
                cpu_c: c.get(1)?.parse().ok(),
                gpu_c: c.get(2)?.parse().ok(),
                cpu_rpm: c.get(3)?.parse().ok(),
                gpu_rpm: c.get(4)?.parse().ok(),
                ..Leitura::default()
            };
            (idade <= limite).then_some((idade, leitura))
        })
        .collect()
}

/// Só o fim do arquivo: dez minutos ocupam cerca de 25 KB, e um arquivo gigante não pode encher a memória.
fn final_do_arquivo(caminho: &Path) -> io::Result<String> {
    const TRECHO: u64 = 128 * 1024;
    let mut arquivo = File::open(caminho)?;
    let tamanho = arquivo.metadata()?.len();
    arquivo.seek(SeekFrom::Start(tamanho.saturating_sub(TRECHO)))?;
    let mut bytes = Vec::new();
    arquivo.take(TRECHO).read_to_end(&mut bytes)?;
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

/// `2026-12-24 07:30:00` em segundos. Só serve para comparar duas horas.
fn segundos(hora: &str) -> Option<u64> {
    let n: Vec<u64> = hora
        .split(['-', ' ', ':'])
        // u16 mantém a conta abaixo pequena, mesmo com um arquivo adulterado.
        .map(|p| p.parse::<u16>().ok().map(u64::from))
        .collect::<Option<_>>()?;
    let [ano, mes, dia, h, m, s] = n[..] else {
        return None;
    };
    // Conta os meses a partir de março, para o dia extra de fevereiro cair no fim.
    let (a, mm) = if mes > 2 {
        (ano, mes - 3)
    } else {
        (ano.checked_sub(1)?, mes + 9)
    };
    let dias = 365 * a + a / 4 - a / 100 + a / 400 + (153 * mm + 2) / 5 + dia;
    Some(((dias * 24 + h) * 60 + m) * 60 + s)
}

// O programa roda como administrador e grava em uma pasta do usuário. Um atalho (junção ou link)
// ali faria a gravação cair em outro lugar, com poder de administrador. Por isso nada é seguido.
const NAO_SEGUIR_ATALHO: u32 = 0x0020_0000; // FILE_FLAG_OPEN_REPARSE_POINT
const ABRIR_PASTA: u32 = 0x0200_0000; // FILE_FLAG_BACKUP_SEMANTICS
const SEM_APAGAR: u32 = 1 | 2; // compartilha leitura e escrita, mas não apagar ou renomear
const ATALHO: u32 = 0x400; // FILE_ATTRIBUTE_REPARSE_POINT
const PASTA: u32 = 0x10; // FILE_ATTRIBUTE_DIRECTORY

fn recusar_atalho(aberto: &File) -> io::Result<()> {
    if aberto.metadata()?.file_attributes() & ATALHO != 0 {
        return Err(io::Error::other(
            "o caminho é um atalho para outro lugar; não gravei por segurança",
        ));
    }
    Ok(())
}

fn abrir_pasta(caminho: &Path) -> io::Result<File> {
    let pasta = OpenOptions::new()
        .read(true)
        .share_mode(SEM_APAGAR)
        .custom_flags(ABRIR_PASTA | NAO_SEGUIR_ATALHO)
        .open(caminho)?;
    recusar_atalho(&pasta)?;
    if pasta.metadata()?.file_attributes() & PASTA == 0 {
        return Err(io::Error::other("o caminho não é uma pasta"));
    }
    Ok(pasta)
}

fn iniciar(caminho: &Path, pasta: Option<&File>) -> io::Result<(File, u64)> {
    let mut arquivo = OpenOptions::new()
        .create(true)
        .append(true)
        .custom_flags(NAO_SEGUIR_ATALHO)
        .open(caminho)?;
    recusar_atalho(&arquivo)?;
    // De novo, agora com o arquivo aberto: a pasta só pode virar atalho enquanto está vazia.
    if let Some(p) = pasta {
        recusar_atalho(p)?;
    }
    let mut tamanho = arquivo.metadata()?.len();
    if tamanho == 0 {
        arquivo.write_all(CABECALHO.as_bytes())?;
        tamanho = CABECALHO.len() as u64;
    }
    Ok((arquivo, tamanho))
}

fn linha(hora: &str, l: &Leitura, estado: Estado) -> String {
    fn campo(v: Option<impl ToString>) -> String {
        v.map(|v| v.to_string()).unwrap_or_default()
    }
    let estado = match estado {
        Estado::Normal => "normal",
        Estado::Suspeita => "suspeita",
        Estado::Travada => "travada",
        Estado::SemLeitura => "sem leitura",
    };
    format!(
        "{hora};{};{};{};{};{};{};{estado}\n",
        campo(l.cpu_c),
        campo(l.gpu_c),
        campo(l.cpu_rpm),
        campo(l.gpu_rpm),
        campo(l.perfil),
        l.g_mode.map_or("", |g| if g { "sim" } else { "não" }),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sem_leitura_fica_vazio_e_nunca_vira_zero() {
        let l = Leitura {
            cpu_c: Some(90),
            cpu_rpm: Some(0),
            ..Leitura::default()
        };
        assert_eq!(linha("h", &l, Estado::Normal), "h;90;;0;;;;normal\n");
    }

    #[test]
    fn le_so_o_que_e_recente() {
        let caminho = std::env::temp_dir().join(format!("fansentry-r-{}.csv", std::process::id()));
        let l = Leitura {
            cpu_c: Some(90),
            cpu_rpm: Some(3_800),
            ..Leitura::default()
        };
        let texto = [
            CABECALHO.to_string(),
            linha("2026-12-31 23:40:00", &l, Estado::Normal),
            linha("2026-12-31 23:59:58", &l, Estado::Normal),
            "estragada;;\n".into(),
        ];
        fs::write(&caminho, texto.concat()).unwrap();
        let r = recentes(&caminho, "2027-01-01 00:00:04", Duration::from_secs(600));
        fs::remove_file(&caminho).unwrap();
        assert_eq!(r, [(Duration::from_secs(6), l)]);
        let d = |a, b| segundos(b).unwrap() - segundos(a).unwrap();
        assert_eq!(d("2028-02-28 00:00:00", "2028-03-01 00:00:00"), 2 * 86_400);
    }

    #[test]
    fn nao_grava_atraves_de_atalho() {
        let base = std::env::temp_dir().join(format!("fansentry-a-{}", std::process::id()));
        let (alvo, atalho) = (base.join("alvo"), base.join("atalho"));
        fs::create_dir_all(&alvo).unwrap();
        // Junção: qualquer usuário consegue criar, sem administrador.
        let criou = std::process::Command::new("cmd")
            .args(["/C", "mklink", "/J"])
            .args([&atalho, &alvo])
            .output()
            .unwrap();
        assert!(criou.status.success());
        assert!(Historico::abrir(&atalho.join("h.csv")).is_err());
        assert_eq!(fs::read_dir(&alvo).unwrap().count(), 0);

        // Com o histórico aberto, a pasta não pode ser trocada.
        let h = Historico::abrir(&alvo.join("h.csv")).unwrap();
        assert!(fs::rename(&alvo, base.join("outra")).is_err());
        drop(h);
        fs::remove_dir(&atalho).unwrap();
        fs::remove_dir_all(&base).unwrap();
    }

    #[test]
    fn historico_adulterado_nao_derruba() {
        let caminho = std::env::temp_dir().join(format!("fansentry-x-{}.csv", std::process::id()));
        let mut lixo = vec![0xFFu8; 300_000];
        lixo.extend(b"\n18446744073709551615-1-1 0:0:0;1;1;1;1;;;\n0-0-0 0:0:0;;;;;;;\n");
        fs::write(&caminho, lixo).unwrap();
        let r = recentes(&caminho, "2026-12-24 07:30:00", Duration::from_secs(600));
        fs::remove_file(&caminho).unwrap();
        assert!(r.is_empty());
    }

    #[test]
    fn arquivo_tem_tamanho_limitado() {
        let pasta = std::env::temp_dir().join(format!("fansentry-teste-{}", std::process::id()));
        let caminho = pasta.join("h.csv");
        let mut h = Historico::com_limite(&caminho, 200).unwrap();
        for _ in 0..50 {
            h.gravar("2026-12-24 07:30:00", &Leitura::default(), Estado::Normal)
                .unwrap();
        }
        drop(h);
        assert_eq!(fs::read_dir(&pasta).unwrap().count(), 2);
        for item in fs::read_dir(&pasta).unwrap() {
            let texto = fs::read_to_string(item.unwrap().path()).unwrap();
            assert!(texto.len() <= 200 && texto.starts_with(CABECALHO));
        }
        fs::remove_dir_all(&pasta).unwrap();
    }
}

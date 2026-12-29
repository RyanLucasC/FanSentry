use crate::{tr, Reading, State};
use std::fs::{self, File, OpenOptions};
use std::io::{self, BufRead, BufReader, Read, Seek, SeekFrom, Write};
use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::time::Duration;

const HEADER: &str = "time;cpu_c;gpu_c;cpu_rpm;gpu_rpm;profile;g_mode;state\n";
/// Past this size, the file becomes `.previous.csv` and a new one starts.
/// A day takes about 2.4 MB, so the two files together always hold the last 24 hours.
const MAX_SIZE: u64 = 3 * 1024 * 1024;

/// History as semicolon-separated CSV. Always in English, whatever the interface language.
pub struct History {
    path: PathBuf,
    file: File,
    /// Keeping the folder open prevents anyone from swapping it for a link to somewhere else.
    _folder: Option<File>,
    size: u64,
    max: u64,
}

impl History {
    pub fn open(path: &Path) -> io::Result<History> {
        History::with_limit(path, MAX_SIZE)
    }

    fn with_limit(path: &Path, max: u64) -> io::Result<History> {
        let folder = match path.parent().filter(|p| !p.as_os_str().is_empty()) {
            Some(p) => {
                fs::create_dir_all(p)?;
                Some(open_folder(p)?)
            }
            None => None,
        };
        let (file, size) = start(path, folder.as_ref(), HEADER)?;
        Ok(History {
            path: path.to_path_buf(),
            file,
            _folder: folder,
            size,
            max,
        })
    }

    pub fn record(&mut self, timestamp: &str, reading: &Reading, state: State) -> io::Result<()> {
        let line = line(timestamp, reading, state);
        if self.size + line.len() as u64 > self.max {
            if let Some(folder) = &self._folder {
                refuse_link(folder)?;
            }
            match fs::rename(&self.path, self.path.with_extension("previous.csv")) {
                Ok(()) => {
                    (self.file, self.size) = start(&self.path, self._folder.as_ref(), HEADER)?
                }
                // Open in another program, such as a spreadsheet: goes on in the same file.
                Err(e) if self.size > self.max * 2 => return Err(e),
                Err(_) => {}
            }
        }
        self.file.write_all(line.as_bytes())?;
        self.size += line.len() as u64;
        Ok(())
    }
}

/// Readings recorded at most `limit` ago, with the age of each one, oldest first.
/// With no file or with damaged rows, returns whatever is usable.
pub fn recent(path: &Path, now: &str, limit: Duration) -> Vec<(Duration, Reading)> {
    let (Ok(text), Some(now)) = (file_tail(path), seconds(now)) else {
        return Vec::new();
    };
    let mut newest = Duration::ZERO;
    let mut rows: Vec<_> = text
        .lines()
        .rev()
        .filter_map(|l| row(l, now))
        // If the clock went back, rows from before that overlap the new ones.
        .filter(|(age, _)| {
            let in_order = *age >= newest;
            newest = newest.max(*age);
            in_order && *age <= limit
        })
        .collect();
    rows.reverse();
    rows
}

/// Calls `visit` for every reading recorded at most `limit` ago, oldest first, including those
/// already moved to the previous file. One row at a time, so that a whole day costs no memory.
pub fn each_since(
    path: &Path,
    now: &str,
    limit: Duration,
    mut visit: impl FnMut(Duration, Reading),
) {
    let Some(now) = seconds(now) else {
        return;
    };
    for file in [path.with_extension("previous.csv"), path.to_path_buf()] {
        let Ok(mut file) = File::open(file) else {
            continue;
        };
        let size = file.metadata().map_or(0, |m| m.len());
        if file
            .seek(SeekFrom::Start(size.saturating_sub(MAX_SIZE)))
            .is_err()
        {
            continue;
        }
        let mut rows = BufReader::new(file.take(MAX_SIZE));
        let mut bytes = Vec::new();
        while rows.read_until(b'\n', &mut bytes).is_ok_and(|n| n > 0) {
            if let Some((age, reading)) = row(&String::from_utf8_lossy(&bytes), now) {
                if age <= limit {
                    visit(age, reading);
                }
            }
            bytes.clear();
        }
    }
}

/// Age and values of a row. Damaged ones and those from the future return nothing.
fn row(line: &str, now: u64) -> Option<(Duration, Reading)> {
    let c: Vec<&str> = line.split(';').collect();
    let age = Duration::from_secs(now.checked_sub(seconds(c.first()?)?)?);
    let reading = Reading {
        cpu_c: c.get(1)?.parse().ok(),
        gpu_c: c.get(2)?.parse().ok(),
        cpu_rpm: c.get(3)?.parse().ok(),
        gpu_rpm: c.get(4)?.parse().ok(),
        ..Reading::default()
    };
    Some((age, reading))
}

/// Only the end of the file: ten minutes take about 25 KB, and a huge file must not fill the memory.
fn file_tail(path: &Path) -> io::Result<String> {
    const CHUNK: u64 = 128 * 1024;
    let mut file = File::open(path)?;
    let size = file.metadata()?.len();
    file.seek(SeekFrom::Start(size.saturating_sub(CHUNK)))?;
    let mut bytes = Vec::new();
    file.take(CHUNK).read_to_end(&mut bytes)?;
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

/// `2026-12-24 07:30:00` in seconds. Only good for comparing two times.
pub(crate) fn seconds(timestamp: &str) -> Option<u64> {
    let n: Vec<u64> = timestamp
        .split(['-', ' ', ':'])
        // u16 keeps the arithmetic below small, even with a tampered file.
        .map(|p| p.parse::<u16>().ok().map(u64::from))
        .collect::<Option<_>>()?;
    let [year, month, day, h, m, s] = n[..] else {
        return None;
    };
    // Counts months from March, so that February's extra day falls at the end.
    let (a, mm) = if month > 2 {
        (year, month - 3)
    } else {
        (year.checked_sub(1)?, month + 9)
    };
    let days = 365 * a + a / 4 - a / 100 + a / 400 + (153 * mm + 2) / 5 + day;
    Some(((days * 24 + h) * 60 + m) * 60 + s)
}

// The program runs as administrator and writes to a user folder. A link (junction or symlink)
// there would redirect the write elsewhere with administrator rights. So links are never followed.
const DO_NOT_FOLLOW_LINKS: u32 = 0x0020_0000; // FILE_FLAG_OPEN_REPARSE_POINT
const OPEN_FOLDER: u32 = 0x0200_0000; // FILE_FLAG_BACKUP_SEMANTICS
const NO_DELETE: u32 = 1 | 2; // shares reading and writing, but not deleting or renaming
const LINK: u32 = 0x400; // FILE_ATTRIBUTE_REPARSE_POINT
const FOLDER: u32 = 0x10; // FILE_ATTRIBUTE_DIRECTORY

fn refuse_link(entry: &File) -> io::Result<()> {
    if entry.metadata()?.file_attributes() & LINK != 0 {
        return Err(io::Error::other(tr(
            "the path is a link to somewhere else; not recorded, for safety",
            "o caminho é um atalho para outro lugar; não gravei por segurança",
            "la ruta es un enlace a otro lugar; no se guardó, por seguridad",
        )));
    }
    Ok(())
}

pub(crate) fn open_folder(path: &Path) -> io::Result<File> {
    let folder = OpenOptions::new()
        .read(true)
        .share_mode(NO_DELETE)
        .custom_flags(OPEN_FOLDER | DO_NOT_FOLLOW_LINKS)
        .open(path)?;
    refuse_link(&folder)?;
    if folder.metadata()?.file_attributes() & FOLDER == 0 {
        return Err(io::Error::other(tr(
            "the path is not a folder",
            "o caminho não é uma pasta",
            "la ruta no es una carpeta",
        )));
    }
    Ok(folder)
}

/// Opens to add to the end. An empty file gets the header first.
pub(crate) fn start(path: &Path, folder: Option<&File>, header: &str) -> io::Result<(File, u64)> {
    let mut file = OpenOptions::new()
        .create(true)
        .append(true)
        .custom_flags(DO_NOT_FOLLOW_LINKS)
        .open(path)?;
    refuse_link(&file)?;
    // Again, now with the file open: the folder can only become a link while it is empty.
    if let Some(p) = folder {
        refuse_link(p)?;
    }
    let mut size = file.metadata()?.len();
    if size == 0 {
        file.write_all(header.as_bytes())?;
        size = header.len() as u64;
    }
    Ok((file, size))
}

fn line(timestamp: &str, l: &Reading, state: State) -> String {
    fn field(v: Option<impl ToString>) -> String {
        v.map(|v| v.to_string()).unwrap_or_default()
    }
    let state = match state {
        State::Normal => "normal",
        State::Suspected => "suspected",
        State::Stuck => "stuck",
        State::GpuFanStopped => "gpu fan stopped",
        State::NoReading => "no reading",
    };
    format!(
        "{timestamp};{};{};{};{};{};{};{state}\n",
        field(l.cpu_c),
        field(l.gpu_c),
        field(l.cpu_rpm),
        field(l.gpu_rpm),
        field(l.profile.map(|p| match l.boost {
            Some([cpu, gpu]) if cpu > 0 && cpu == gpu => format!("{} +{cpu}", p.id()),
            Some([cpu, gpu]) if cpu > 0 && gpu > 0 => format!("{} +{cpu}/{gpu}", p.id()),
            _ => p.id(),
        })),
        l.g_mode.map_or("", |g| if g { "yes" } else { "no" }),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_reading_stays_empty_and_never_becomes_zero() {
        let l = Reading {
            cpu_c: Some(90),
            cpu_rpm: Some(0),
            ..Reading::default()
        };
        assert_eq!(line("h", &l, State::Normal), "h;90;;0;;;;normal\n");
    }

    #[test]
    fn rows_stay_in_order_when_the_clock_goes_back() {
        let path = std::env::temp_dir().join(format!("fansentry-c-{}.csv", std::process::id()));
        let l = Reading {
            cpu_c: Some(90),
            ..Reading::default()
        };
        let text: String = ["07:20:00", "07:20:10", "07:20:12", "07:20:05", "07:20:07"]
            .map(|t| line(&format!("2026-12-24 {t}"), &l, State::Normal))
            .concat();
        fs::write(&path, text).unwrap();
        let r = recent(&path, "2026-12-24 07:20:20", Duration::from_secs(600));
        fs::remove_file(&path).unwrap();
        let ages: Vec<u64> = r.iter().map(|(age, _)| age.as_secs()).collect();
        assert_eq!(ages, [20, 15, 13]);
    }

    #[test]
    fn reads_only_recent_rows() {
        let path = std::env::temp_dir().join(format!("fansentry-r-{}.csv", std::process::id()));
        let l = Reading {
            cpu_c: Some(90),
            cpu_rpm: Some(3_800),
            ..Reading::default()
        };
        let text = [
            HEADER.to_string(),
            line("2026-12-31 23:40:00", &l, State::Normal),
            line("2026-12-31 23:59:58", &l, State::Normal),
            "damaged;;\n".into(),
        ];
        fs::write(&path, text.concat()).unwrap();
        let r = recent(&path, "2027-01-01 00:00:04", Duration::from_secs(600));
        fs::remove_file(&path).unwrap();
        assert_eq!(r, [(Duration::from_secs(6), l)]);
        let d = |a, b| seconds(b).unwrap() - seconds(a).unwrap();
        assert_eq!(d("2028-02-28 00:00:00", "2028-03-01 00:00:00"), 2 * 86_400);
    }

    #[test]
    fn a_day_includes_the_previous_file() {
        let folder = std::env::temp_dir().join(format!("fansentry-d-{}", std::process::id()));
        fs::create_dir_all(&folder).unwrap();
        let path = folder.join("history.csv");
        let at = |time: &str, c| {
            let l = Reading {
                cpu_c: Some(c),
                ..Reading::default()
            };
            line(time, &l, State::Normal)
        };
        let old = [
            HEADER,
            &at("2026-12-23 07:00:00", 50),
            &at("2026-12-23 09:00:00", 60),
        ]
        .concat();
        fs::write(path.with_extension("previous.csv"), old).unwrap();
        let mut new = [HEADER, &at("2026-12-24 07:00:00", 70), "damaged;;\n"]
            .concat()
            .into_bytes();
        new.extend([0xFF, b'\n']);
        fs::write(&path, new).unwrap();
        let mut seen = Vec::new();
        let day = Duration::from_secs(86_400);
        each_since(&path, "2026-12-24 08:00:00", day, |age, r| {
            seen.push((age.as_secs(), r.cpu_c.unwrap()));
        });
        fs::remove_dir_all(&folder).unwrap();
        assert_eq!(seen, [(82_800, 60), (3_600, 70)]);
    }

    #[test]
    fn never_writes_through_a_link() {
        let base = std::env::temp_dir().join(format!("fansentry-a-{}", std::process::id()));
        let (target, link) = (base.join("target"), base.join("link"));
        fs::create_dir_all(&target).unwrap();
        // Junction: any user can create one, without administrator rights.
        let created = std::process::Command::new("cmd")
            .args(["/C", "mklink", "/J"])
            .args([&link, &target])
            .output()
            .unwrap();
        assert!(created.status.success());
        assert!(History::open(&link.join("h.csv")).is_err());
        assert_eq!(fs::read_dir(&target).unwrap().count(), 0);

        // With the history open, the folder cannot be swapped.
        let h = History::open(&target.join("h.csv")).unwrap();
        assert!(fs::rename(&target, base.join("other")).is_err());
        drop(h);
        fs::remove_dir(&link).unwrap();
        fs::remove_dir_all(&base).unwrap();
    }

    #[test]
    fn tampered_history_does_not_crash() {
        let path = std::env::temp_dir().join(format!("fansentry-x-{}.csv", std::process::id()));
        let mut junk = vec![0xFFu8; 300_000];
        junk.extend(b"\n18446744073709551615-1-1 0:0:0;1;1;1;1;;;\n0-0-0 0:0:0;;;;;;;\n");
        fs::write(&path, junk).unwrap();
        let r = recent(&path, "2026-12-24 07:30:00", Duration::from_secs(600));
        fs::remove_file(&path).unwrap();
        assert!(r.is_empty());
    }

    #[test]
    fn file_size_is_limited() {
        let folder = std::env::temp_dir().join(format!("fansentry-test-{}", std::process::id()));
        let path = folder.join("h.csv");
        let mut h = History::with_limit(&path, 200).unwrap();
        for _ in 0..50 {
            h.record("2026-12-24 07:30:00", &Reading::default(), State::Normal)
                .unwrap();
        }
        drop(h);
        assert_eq!(fs::read_dir(&folder).unwrap().count(), 2);
        for item in fs::read_dir(&folder).unwrap() {
            let text = fs::read_to_string(item.unwrap().path()).unwrap();
            assert!(text.len() <= 200 && text.starts_with(HEADER));
        }
        fs::remove_dir_all(&folder).unwrap();
    }
}

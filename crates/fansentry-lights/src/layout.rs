//! Which zones the keyboard of this laptop has.
//!
//! The same controller lights many Dell and Alienware laptops, with other zones and other ids.
//! Without knowing them nothing is sent.

use crate::{ZONES, ZONE_ID_SETS};
use std::fs::{self, File, OpenOptions};
use std::io::Read;
use std::os::windows::fs::OpenOptionsExt;
use std::os::windows::io::AsRawHandle;
use std::path::{Path, PathBuf};
use windows::Win32::Foundation::{LocalFree, ERROR_SUCCESS, HANDLE, HLOCAL};
use windows::Win32::Security::Authorization::{GetSecurityInfo, SE_FILE_OBJECT};
use windows::Win32::Security::{
    IsWellKnownSid, WinBuiltinAdministratorsSid, WinLocalSystemSid, OWNER_SECURITY_INFORMATION,
    PSECURITY_DESCRIPTOR, PSID,
};
use windows::Win32::Storage::FileSystem::{
    FILE_FLAG_OPEN_REPARSE_POINT, FILE_GENERIC_READ, FILE_READ_ATTRIBUTES, READ_CONTROL,
};
use windows::Win32::System::Com::CoTaskMemFree;
use windows::Win32::UI::Shell::{FOLDERID_ProgramData, SHGetKnownFolderPath, KF_FLAG_DEFAULT};

/// The model that Dell's description was read from.
const DESCRIBED_MODEL: &str = "G15 5515";
/// Dell's names of the four zones, without spaces, in the order of [`crate::Scene::colors`].
const NAMES: [&str; ZONES] = ["KBLeft", "KBCenter-Left", "KBCenter-Right", "KBRight"];
const MAX_FILE: u64 = 1 << 20;
const MAX_FILES: usize = 32;

/// Controller ids of the four zones, left to right. `None` for a keyboard we do not know.
pub fn zones(model: Option<&str>) -> Option<[u8; ZONES]> {
    choose(&described(), model)
}

/// `found` has one item per description of this controller: `None` when its zones are not ours.
fn choose(found: &[Option<[u8; ZONES]>], model: Option<&str>) -> Option<[u8; ZONES]> {
    match found {
        [] => model?.contains(DESCRIBED_MODEL).then_some(ZONE_ID_SETS[0]),
        // Two descriptions that disagree are the same as none.
        [first, others @ ..] => others.iter().all(|o| o == first).then_some(*first)?,
    }
}

/// What Alienware Command Center, if installed, says about the keyboard of this laptop.
fn described() -> Vec<Option<[u8; ZONES]>> {
    let Some(data) = program_data() else {
        return Vec::new();
    };
    let folder = data.join(r"Alienware\Alienware Command Center\FXMetadata");
    let Ok(files) = fs::read_dir(folder) else {
        return Vec::new();
    };
    files
        .flatten()
        .take(MAX_FILES)
        .filter_map(|file| {
            let mut text = String::new();
            let file = open_trusted(&file.path())?;
            file.take(MAX_FILE).read_to_string(&mut text).ok()?;
            let json = description(&text)?;
            Some(zones_in(&json))
        })
        .collect()
}

/// Asked from Windows: any program of the same user can change the environment variable.
fn program_data() -> Option<PathBuf> {
    // SAFETY: Windows allocates the text, which is copied and then freed once.
    unsafe {
        let text = SHGetKnownFolderPath(&FOLDERID_ProgramData, KF_FLAG_DEFAULT, None).ok()?;
        let path = text.to_string().ok().map(PathBuf::from);
        CoTaskMemFree(Some(text.0 as *const _));
        path
    }
}

/// Any user can add files to that folder, and the tray runs as administrator. Only takes a real
/// file, not a link, that belongs to Windows or to the administrators.
fn open_trusted(path: &Path) -> Option<File> {
    // First without asking for the contents: its owner could make that wait forever.
    for access in [READ_CONTROL.0 | FILE_READ_ATTRIBUTES.0, FILE_GENERIC_READ.0] {
        let file = OpenOptions::new()
            .access_mode(access)
            .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT.0)
            .open(path)
            .ok()?;
        if !file.metadata().ok()?.is_file() || !owned_by_system(&file) {
            return None;
        }
        if access == FILE_GENERIC_READ.0 {
            return Some(file);
        }
    }
    None
}

fn owned_by_system(file: &File) -> bool {
    let (mut owner, mut descriptor) = (PSID::default(), PSECURITY_DESCRIPTOR::default());
    // SAFETY: the handle is open while `file` lives. `owner` points into `descriptor`, which is
    // only freed after being used.
    unsafe {
        let r = GetSecurityInfo(
            HANDLE(file.as_raw_handle()),
            SE_FILE_OBJECT,
            OWNER_SECURITY_INFORMATION,
            Some(&mut owner),
            None,
            None,
            None,
            Some(&mut descriptor),
        );
        if r != ERROR_SUCCESS {
            return false;
        }
        let trusted = [WinLocalSystemSid, WinBuiltinAdministratorsSid]
            .into_iter()
            .any(|kind| IsWellKnownSid(owner, kind).as_bool());
        LocalFree(Some(HLOCAL(descriptor.0)));
        trusted
    }
}

/// The description inside a file, without spaces, if it is about this controller: JSON in base64,
/// inside another JSON.
fn description(file: &str) -> Option<String> {
    let inner = decode_base64(text_after(file, "\"JsonData\":")?)?;
    let json: String = String::from_utf8(inner)
        .ok()?
        .chars()
        .filter(|c| !c.is_whitespace())
        .collect();
    let (_, device) = json.split_once("\"DeviceInfo\":")?;
    let ours =
        text_after(device, "\"VID\":")? == "0x187C" && text_after(device, "\"PID\":")? == "0x0550";
    ours.then_some(json)
}

/// It only picks one of [`ZONE_ID_SETS`], so a damaged file cannot make up an id.
fn zones_in(json: &str) -> Option<[u8; ZONES]> {
    let (_, lights) = json.split_once("\"Leds\":[")?;
    let (lights, _) = lights.split_once(']')?;
    let lights: Vec<(&str, u8)> = lights
        .split('}')
        .filter(|light| !light.is_empty())
        .map(|light| {
            let id = light.split_once("\"ID\":")?.1.split(',').next()?;
            Some((text_after(light, "\"Description\":")?, id.parse().ok()?))
        })
        .collect::<Option<_>>()?;
    let mut keyboard = lights.iter().filter(|(name, _)| name.starts_with("KB"));
    let ids = NAMES.map(|name| {
        keyboard
            .next()
            .filter(|(n, _)| *n == name)
            .map(|(_, id)| *id)
    });
    let ids = [ids[0]?, ids[1]?, ids[2]?, ids[3]?];
    (keyboard.next().is_none() && ZONE_ID_SETS.contains(&ids)).then_some(ids)
}

/// The quoted text that follows a key.
fn text_after<'a>(json: &'a str, key: &str) -> Option<&'a str> {
    let (_, rest) = json.split_once(key)?;
    let (text, _) = rest.trim_start().strip_prefix('"')?.split_once('"')?;
    Some(text)
}

fn decode_base64(text: &str) -> Option<Vec<u8>> {
    let mut bytes = Vec::with_capacity(text.len() / 4 * 3);
    let (mut bits, mut count) = (0u32, 0);
    for c in text.trim_end_matches('=').bytes() {
        let value = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => return None,
        };
        bits = bits << 6 | u32::from(value);
        count += 6;
        if count >= 8 {
            count -= 8;
            bytes.push((bits >> count) as u8);
        }
    }
    Some(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn encode(text: &str) -> String {
        const LETTERS: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
        let mut out = String::new();
        for part in text.as_bytes().chunks(3) {
            let mut three = [0; 3];
            three[..part.len()].copy_from_slice(part);
            let bits = u32::from_be_bytes([0, three[0], three[1], three[2]]);
            for i in 0..4 {
                out.push(if i <= part.len() {
                    LETTERS[(bits >> (18 - 6 * i) & 63) as usize] as char
                } else {
                    '='
                });
            }
        }
        out
    }

    fn file(product: &str, lights: &[(&str, u32)]) -> String {
        let lights: Vec<String> = lights
            .iter()
            .map(|(name, id)| format!("{{ \"ID\": {id},\r\n \"Description\": \"{name}\" }}"))
            .collect();
        let json = format!(
            "{{ \"DeviceInfo\": {{ \"VID\": \"0x187C\", \"PID\": \"{product}\" }}, \"L\": {{ \"Leds\": [ {} ] }} }}",
            lights.join(", ")
        );
        format!("{{\"Signature\":\"x\",\"JsonData\":\"{}\"}}", encode(&json))
    }

    fn read(file: &str) -> Option<Option<[u8; ZONES]>> {
        description(file).map(|json| zones_in(&json))
    }

    const FOUR: [(&str, u32); 4] = [
        ("KB Left", 8),
        ("KB Center-Left", 9),
        ("KB Center-Right", 10),
        ("KB Right", 11),
    ];

    #[test]
    fn four_known_zones_are_read() {
        assert_eq!(read(&file("0x0550", &FOUR)), Some(Some([8, 9, 10, 11])));
        // Other lights of the laptop are left alone.
        let mut more = FOUR.to_vec();
        more.insert(0, ("Alien Head", 0));
        assert_eq!(read(&file("0x0550", &more)), Some(Some([8, 9, 10, 11])));
    }

    #[test]
    fn any_other_keyboard_is_unknown() {
        let mut swapped = FOUR;
        swapped.swap(0, 1);
        let mut five = FOUR.to_vec();
        five.push(("KB Numpad", 12));
        let made_up = [("KB Left", 40), FOUR[1], FOUR[2], FOUR[3]];
        let huge = [("KB Left", 264), FOUR[1], FOUR[2], FOUR[3]];
        for lights in [&swapped[..], &five, &FOUR[..1], &made_up, &huge, &[]] {
            assert_eq!(read(&file("0x0550", lights)), Some(None), "{lights:?}");
        }
        assert_eq!(read(&file("0x0551", &FOUR)), None);
        for damaged in ["", "{}", "\"JsonData\":\"*\"", "\"JsonData\":\"AAAA\""] {
            assert_eq!(read(damaged), None);
        }
    }

    #[test]
    #[ignore = "reads what Alienware Command Center left on this computer"]
    fn this_laptop() {
        println!("{:?}", described());
    }

    #[test]
    fn without_a_description_only_the_known_model_is_lit() {
        assert_eq!(choose(&[], Some("Dell G15 5515")), Some([8, 9, 10, 11]));
        assert_eq!(choose(&[], Some("Dell G15 5511")), None);
        assert_eq!(choose(&[], Some("Alienware m18 R1")), None);
        assert_eq!(choose(&[], None), None);
        let (a, b) = (ZONE_ID_SETS[0], ZONE_ID_SETS[1]);
        assert_eq!(choose(&[Some(b), Some(b)], None), Some(b));
        assert_eq!(choose(&[Some(a), Some(b)], Some("Dell G15 5515")), None);
        // Described, but with other zones: not even the known model is lit.
        assert_eq!(choose(&[None], Some("Dell G15 5515")), None);
    }

    #[test]
    fn a_file_of_a_common_user_is_not_trusted() {
        let path = std::env::temp_dir().join(format!("fansentry-layout-{}", std::process::id()));
        fs::write(&path, "x").unwrap();
        let ours = owned_by_system(&File::open(&path).unwrap());
        // On a build machine the user may be an administrator, who is trusted.
        assert_eq!(open_trusted(&path).is_some(), ours);
        fs::remove_file(&path).unwrap();
        assert!(open_trusted(&std::env::temp_dir()).is_none());
    }
}

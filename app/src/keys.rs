//! Ten phim: cai dat luu theo ten cua trinh duyet ("Ctrl+Backquote") de ban cu va ban moi doc chung.

const NAMED: [(&str, &str, u32); 26] = [
    ("PrintScreen", "PrtSc", 0x2C), ("Backquote", "`", 0xC0), ("Minus", "-", 0xBD), ("Equal", "=", 0xBB),
    ("BracketLeft", "[", 0xDB), ("BracketRight", "]", 0xDD), ("Backslash", "\\", 0xDC), ("Semicolon", ";", 0xBA),
    ("Quote", "'", 0xDE), ("Comma", ",", 0xBC), ("Period", ".", 0xBE), ("Slash", "/", 0xBF), ("Space", "Space", 0x20),
    ("Tab", "Tab", 0x09), ("Enter", "Enter", 0x0D), ("Insert", "Insert", 0x2D), ("Delete", "Delete", 0x2E),
    ("Home", "Home", 0x24), ("End", "End", 0x23), ("PageUp", "PageUp", 0x21), ("PageDown", "PageDown", 0x22),
    ("ArrowUp", "↑", 0x26), ("ArrowDown", "↓", 0x28), ("ArrowLeft", "←", 0x25), ("ArrowRight", "→", 0x27),
    ("Pause", "Pause", 0x13),
];
/// Ten va bit cua RegisterHotKey.
const HELD: [(&str, &str, u32); 4] = [("Ctrl", "Ctrl", 2), ("Alt", "Alt", 1), ("Shift", "Shift", 4), ("Super", "Win", 8)];

/// Ma phim Windows -> ten luu trong cai dat.
pub fn name_of(vk: u32) -> Option<String> {
    let letter = || char::from_u32(vk).filter(char::is_ascii_alphanumeric);
    match vk {
        0x30..=0x39 => letter().map(|c| format!("Digit{c}")),
        0x41..=0x5A => letter().map(|c| format!("Key{c}")),
        0x60..=0x69 => Some(format!("Numpad{}", vk - 0x60)),
        0x70..=0x87 => Some(format!("F{}", vk - 0x6F)),
        _ => NAMED.iter().find(|k| k.2 == vk).map(|k| k.0.to_owned()),
    }
}

fn code_of(name: &str) -> Option<u32> {
    if let Some(named) = NAMED.iter().find(|k| k.0 == name) {
        return Some(named.2);
    }
    (0x30..=0x87).find(|vk| name_of(*vk).as_deref() == Some(name))
}

/// "Ctrl+Backquote" -> (bit phim giu, ma phim).
pub fn parse(keys: &str) -> Option<(u32, u32)> {
    let (held, key) = keys.rsplit_once('+').unwrap_or(("", keys));
    let mut bits = 0;
    for part in held.split('+').filter(|p| !p.is_empty()) {
        bits |= HELD.iter().find(|h| h.0 == part)?.2;
    }
    Some((bits, code_of(key)?))
}

pub fn join(bits: u32, key: &str) -> String {
    let held = HELD.iter().filter(|h| bits & h.2 != 0).map(|h| h.0);
    held.chain([key]).collect::<Vec<_>>().join("+")
}

/// "Ctrl+Backquote" -> ["Ctrl", "`"]
pub fn labels(keys: &str) -> Vec<String> {
    let label = |part: &str| {
        let known = NAMED.iter().map(|k| (k.0, k.1)).chain(HELD.iter().map(|h| (h.0, h.1))).find(|k| k.0 == part);
        let short = part.strip_prefix("Key").or(part.strip_prefix("Digit")).unwrap_or(part);
        known.map_or(short, |k| k.1).to_owned()
    };
    keys.split('+').filter(|p| !p.is_empty()).map(label).collect()
}

/// Phim dung mot minh duoc, khong can kem Ctrl hay Alt.
pub fn stands_alone(vk: u32) -> bool {
    matches!(vk, 0x2C | 0x13 | 0x2D | 0x70..=0x87)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn doc_phim_tat_cua_ban_cu() {
        assert_eq!(parse("PrintScreen"), Some((0, 0x2C)));
        assert_eq!(parse("Ctrl+Backquote"), Some((2, 0xC0)));
        assert_eq!(parse("Ctrl+Alt+Shift+KeyV"), Some((7, 0x56)));
        assert_eq!(parse("Super+F12"), Some((8, 0x7B)));
        assert_eq!(parse("Ctrl+Digit7"), Some((2, 0x37)));
        assert_eq!(parse("Ctrl+KhongCo"), None);
        assert_eq!(parse(""), None);
    }

    #[test]
    fn ghi_ra_roi_doc_lai_khong_doi() {
        for vk in (0x30..=0x39).chain(0x41..=0x5A).chain(0x60..=0x69).chain(0x70..=0x87).chain(NAMED.map(|k| k.2)) {
            let keys = join(6, &name_of(vk).unwrap());
            assert_eq!(parse(&keys), Some((6, vk)), "{keys}");
        }
        assert_eq!(labels("Ctrl+Backquote"), ["Ctrl", "`"]);
        assert_eq!(labels("Super+KeyV"), ["Win", "V"]);
    }
}

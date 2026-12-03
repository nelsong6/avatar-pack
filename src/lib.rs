//! The pack's rules (README, The rules): `check` holds a pack folder to format 1, and with
//! main's pack.json to the rule that an id's picture never changes.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::{self, Cursor};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Deserializer};
use serde_json::Value;
use serde_json::value::RawValue;
use sha2::{Digest, Sha256};

/// One entry of pack.json, format 1 (README, Format 1). A `null` reads as the field left
/// out, as it always has.
#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields)]
pub struct Avatar {
    #[serde(default, deserialize_with = "or_empty")]
    pub id: String,
    #[serde(default, deserialize_with = "or_empty")]
    pub kind: String,
    #[serde(default, deserialize_with = "or_empty")]
    pub name: String,
    #[serde(default, deserialize_with = "list")]
    pub handles: Vec<String>,
    /// The crop as written, `null` included; `None` when it is left out.
    #[serde(default, deserialize_with = "raw")]
    pub crop: Option<Box<RawValue>>,
    #[serde(default, deserialize_with = "or_empty")]
    pub original: String,
    #[serde(default, deserialize_with = "or_empty")]
    pub sha256: String,
}

#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields)]
pub struct Pack {
    #[serde(default)]
    pub format: Option<i64>,
    #[serde(default, deserialize_with = "list")]
    pub avatars: Vec<Avatar>,
}

fn or_empty<'de, D: Deserializer<'de>, T: Deserialize<'de> + Default>(d: D) -> Result<T, D::Error> {
    Ok(Option::<T>::deserialize(d)?.unwrap_or_default())
}

fn list<'de, D: Deserializer<'de>, T: Deserialize<'de> + Default>(
    d: D,
) -> Result<Vec<T>, D::Error> {
    let entries = Option::<Vec<Option<T>>>::deserialize(d)?.unwrap_or_default();
    Ok(entries.into_iter().map(Option::unwrap_or_default).collect())
}

fn raw<'de, D: Deserializer<'de>>(d: D) -> Result<Option<Box<RawValue>>, D::Error> {
    Box::<RawValue>::deserialize(d).map(Some)
}

/// Reads pack.json strictly: an unknown field is a mistake, not something to skip.
pub fn parse(b: &[u8]) -> Result<Pack, String> {
    let mut d = serde_json::Deserializer::from_slice(b);
    let pack = Option::<Pack>::deserialize(&mut d).map_err(|e| format!("pack.json: {e}"))?;
    if d.end().is_err() {
        return Err("pack.json: more than one JSON value".to_string());
    }
    Ok(pack.unwrap_or_default())
}

/// The kinds an avatar can be.
pub const KINDS: [&str; 4] = ["agent", "system", "personal", "reviewer"];

fn id_shape(s: &str) -> bool {
    (1..=100).contains(&s.len())
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

fn handle_shape(s: &str) -> bool {
    !s.is_empty()
        && s.bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
}

fn sha_shape(s: &str) -> bool {
    s.len() == 64
        && s.bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

/// `rel` (slash-separated) under `dir`, written as the path it is opened by: under `.` it is
/// `rel` itself.
fn under(dir: &Path, rel: &str) -> PathBuf {
    let rel: PathBuf = rel.split('/').collect();
    if dir == Path::new(".") {
        rel
    } else {
        dir.join(rel)
    }
}

fn read(path: &Path) -> Result<Vec<u8>, String> {
    fs::read(path).map_err(|e| format!("open {}: {}", path.display(), os_text(&e)))
}

/// The OS's words for an error, without Rust's ` (os error N)` after them.
pub fn os_text(e: &io::Error) -> String {
    let s = e.to_string();
    match s.rfind(" (os error ") {
        Some(i) if s.ends_with(')') => s[..i].to_string(),
        _ => s,
    }
}

/// Holds the pack in `dir` to every rule, and, with `base` (main's pack.json before the
/// change), to the rule that an id's picture never changes. It returns every problem found,
/// not just the first.
pub fn check(dir: &Path, base: Option<&[u8]>) -> Vec<String> {
    let mut errs = Vec::new();
    let b = match read(&under(dir, "pack.json")) {
        Ok(b) => b,
        Err(e) => return vec![e],
    };
    let p = match parse(&b) {
        Ok(p) => p,
        Err(e) => return vec![e],
    };
    if p.format != Some(1) {
        return vec!["pack.json: format must be 1".to_string()];
    }

    let mut seen = HashSet::new();
    let mut listed = HashSet::new();
    let (mut personal, mut reviewer) = (0, 0);
    for (i, a) in p.avatars.iter().enumerate() {
        let at = format!("avatar {i} ({})", a.id);
        if !id_shape(&a.id) {
            errs.push(format!(
                "{at}: id must be 1 to 100 letters, digits, - and _ (it goes in a URL)"
            ));
        }
        if !seen.insert(a.id.as_str()) {
            errs.push(format!("{at}: id is listed twice"));
        }
        if !KINDS.contains(&a.kind.as_str()) {
            errs.push(format!(
                "{at}: kind {} is not agent, system, personal or reviewer",
                quote(&a.kind)
            ));
        }
        match a.kind.as_str() {
            "personal" => personal += 1,
            "reviewer" => reviewer += 1,
            _ => {}
        }
        if !(1..=80).contains(&a.name.chars().count()) {
            errs.push(format!("{at}: name must be 1 to 80 characters"));
        }
        for h in &a.handles {
            if !handle_shape(h) {
                errs.push(format!(
                    "{at}: handle {} must be lowercase letters and digits",
                    quote(h)
                ));
            }
        }
        if a.kind == "agent" && a.handles.is_empty() {
            errs.push(format!("{at}: an agent needs at least one handle"));
        }
        if !matches!(
            a.crop.as_deref().map(|c| serde_json::from_str(c.get())),
            Some(Ok(Value::Object(_)))
        ) {
            errs.push(format!("{at}: crop must be a JSON object"));
        }
        let want = format!("originals/{}.png", a.id);
        if a.original != want {
            errs.push(format!("{at}: original must be {want}"));
            continue;
        }
        listed.insert(format!("{}.png", a.id));
        if !sha_shape(&a.sha256) {
            errs.push(format!("{at}: sha256 must be 64 lowercase hex digits"));
        }
        let f = match read(&under(dir, &a.original)) {
            Ok(f) => f,
            Err(e) => {
                errs.push(format!("{at}: {e}"));
                continue;
            }
        };
        let sum: String = Sha256::digest(&f)
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        if sum != a.sha256 {
            errs.push(format!(
                "{at}: {} has sha256 {sum}, not the {} listed",
                a.original, a.sha256
            ));
        }
        if let Err(e) = decode_png(&f) {
            errs.push(format!("{at}: {} does not decode as PNG: {e}", a.original));
        }
    }
    if personal > 1 {
        errs.push(format!(
            "pack.json: {personal} personal avatars, at most one"
        ));
    }
    if reviewer > 1 {
        errs.push(format!(
            "pack.json: {reviewer} reviewer avatars, at most one"
        ));
    }
    // A service refuses a pack with none of a dealt kind: loading it would mark every
    // avatar of that kind it holds deleted (nelsong6/avatars#30).
    for kind in ["agent", "system"] {
        if !p.avatars.iter().any(|a| a.kind == kind) {
            errs.push(format!(
                "pack.json: no {kind} avatar, and a pack needs at least one"
            ));
        }
    }

    let mut stray = Vec::new();
    match fs::read_dir(under(dir, "originals")) {
        Ok(entries) => {
            for e in entries {
                match e {
                    Ok(e) => {
                        let name = e.file_name().to_string_lossy().into_owned();
                        if !listed.contains(&name) {
                            stray.push(format!("originals/{name}"));
                        }
                    }
                    Err(e) => errs.push(format!("originals: {}", os_text(&e))),
                }
            }
        }
        Err(e) if e.kind() == io::ErrorKind::NotFound => {}
        Err(e) => errs.push(format!("originals: {}", os_text(&e))),
    }
    stray.sort();
    for s in stray {
        errs.push(format!(
            "{s} is not listed in pack.json: remove it with its entry"
        ));
    }

    if let Some(base) = base {
        let old = match parse(base) {
            Ok(old) => old,
            Err(e) => {
                errs.push(format!("main's {e}"));
                return errs;
            }
        };
        let now: HashMap<&str, &Avatar> = p.avatars.iter().map(|a| (a.id.as_str(), a)).collect();
        for o in &old.avatars {
            // An id gone from the pack was removed, which is allowed.
            let Some(a) = now.get(o.id.as_str()) else {
                continue;
            };
            if a.sha256 != o.sha256 {
                errs.push(format!(
                    "{}: its picture changed (sha256 {} on main): a changed picture is a new id",
                    o.id, o.sha256
                ));
            }
            if !same_json(a.crop.as_deref(), o.crop.as_deref()) {
                errs.push(format!(
                    "{}: its crop changed ({} on main), which changes its circle: a re-cropped picture is a new id",
                    o.id,
                    o.crop.as_deref().map_or("", RawValue::get)
                ));
            }
        }
    }
    errs
}

/// Decodes the whole picture and reads to its end, checking every chunk's CRC and the image
/// data's Adler-32, with no limit on its size.
fn decode_png(f: &[u8]) -> Result<(), png::DecodingError> {
    let mut options = png::DecodeOptions::default();
    options.set_ignore_checksums(false);
    options.set_skip_ancillary_crc_failures(false);
    let mut decoder = png::Decoder::new_with_options(Cursor::new(f), options);
    decoder.set_limits(png::Limits { bytes: usize::MAX });
    let mut reader = decoder.read_info()?;
    let mut buf = vec![
        0;
        reader
            .output_buffer_size()
            .ok_or(png::DecodingError::LimitsExceeded)?
    ];
    reader.next_frame(&mut buf)?;
    reader.finish()
}

/// Compares two JSON values by meaning, not by spacing, key order or how a number is written.
/// A value missing or not JSON is compared by its text.
pub fn same_json(a: Option<&RawValue>, b: Option<&RawValue>) -> bool {
    let value = |r: Option<&RawValue>| r.and_then(|r| serde_json::from_str::<Value>(r.get()).ok());
    match (value(a), value(b)) {
        (Some(x), Some(y)) => same_value(&x, &y),
        _ => a.map(RawValue::get) == b.map(RawValue::get),
    }
}

fn same_value(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Number(x), Value::Number(y)) => x.as_f64() == y.as_f64(),
        (Value::Array(x), Value::Array(y)) => {
            x.len() == y.len() && x.iter().zip(y).all(|(x, y)| same_value(x, y))
        }
        (Value::Object(x), Value::Object(y)) => {
            x.len() == y.len()
                && x.iter()
                    .all(|(k, v)| y.get(k).is_some_and(|w| same_value(v, w)))
        }
        _ => a == b,
    }
}

/// A string double-quoted, with escapes for what isn't printable, as the checker has always
/// written a kind or handle in its messages.
pub fn quote(s: &str) -> String {
    let mut out = String::from("\"");
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\u{7}' => out.push_str("\\a"),
            '\u{8}' => out.push_str("\\b"),
            '\u{c}' => out.push_str("\\f"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\u{b}' => out.push_str("\\v"),
            c if printable(c) => out.push(c),
            c if (c as u32) < 0x80 => out.push_str(&format!("\\x{:02x}", c as u32)),
            c if (c as u32) < 0x10000 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push_str(&format!("\\U{:08x}", c as u32)),
        }
    }
    out.push('"');
    out
}

/// No control, format, private-use or space character but the ASCII space.
fn printable(c: char) -> bool {
    let n = c as u32;
    let format = matches!(n, 0xad | 0x600..=0x605 | 0x61c | 0x6dd | 0x70f | 0x180e | 0x200b..=0x200f
        | 0x202a..=0x202e | 0x2060..=0x2064 | 0x2066..=0x206f | 0xfeff | 0xfff9..=0xfffb);
    let private = matches!(n, 0xe000..=0xf8ff | 0xf0000..);
    c == ' ' || !(c.is_control() || c.is_whitespace() || format || private)
}

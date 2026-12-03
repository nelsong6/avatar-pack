//! The rules, each on a small pack laid out in a new folder.

use std::collections::HashMap;
use std::fs;
use std::path::Path;

use avatar_pack::{check, same_json};
use serde_json::value::RawValue;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

fn tiny_png(shade: u8) -> Vec<u8> {
    let mut b = Vec::new();
    let mut e = png::Encoder::new(&mut b, 2, 2);
    e.set_color(png::ColorType::Grayscale);
    e.set_depth(png::BitDepth::Eight);
    let mut w = e.write_header().unwrap();
    w.write_image_data(&[shade, 0, 0, 0]).unwrap();
    w.finish().unwrap();
    b
}

type Files = HashMap<&'static str, Vec<u8>>;

/// Lays out a pack in a new folder: each avatar's file, then pack.json from edit's changes to
/// the entries.
fn write(files: &Files, edit: Option<&dyn Fn(&mut Value)>) -> (tempfile::TempDir, Vec<u8>) {
    let dir = tempfile::tempdir().unwrap();
    fs::create_dir_all(dir.path().join("originals")).unwrap();
    let mut avatars = Vec::new();
    for (id, kind) in [("a1", "agent"), ("s1", "system"), ("me", "personal")] {
        let Some(b) = files.get(id) else { continue };
        fs::write(dir.path().join("originals").join(format!("{id}.png")), b).unwrap();
        let sum: String = Sha256::digest(b)
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        let handles = if kind == "agent" {
            json!(["jim"])
        } else {
            json!([])
        };
        avatars.push(
            json!({"id": id, "kind": kind, "name": format!("N {id}"), "handles": handles,
            "crop": {"size": 1, "center_x": 0.5, "center_y": 0.5},
            "original": format!("originals/{id}.png"), "sha256": sum}),
        );
    }
    let mut p = json!({"format": 1, "avatars": avatars});
    if let Some(edit) = edit {
        edit(&mut p);
    }
    let b = serde_json::to_vec(&p).unwrap();
    fs::write(dir.path().join("pack.json"), &b).unwrap();
    (dir, b)
}

fn entry(p: &mut Value, i: usize) -> &mut Value {
    &mut p["avatars"][i]
}

/// A change to pack.json's entries.
type EditFn = Box<dyn Fn(&mut Value)>;
/// A change to the pack folder once it is written.
type ExtraFn = Box<dyn Fn(&Path)>;

struct Case {
    name: &'static str,
    files: Files,
    edit: Option<EditFn>,
    extra: Option<ExtraFn>,
    /// "" is a good pack.
    want: &'static str,
}

fn case(name: &'static str, files: &Files, want: &'static str) -> Case {
    Case {
        name,
        files: files.clone(),
        edit: None,
        extra: None,
        want,
    }
}

fn edit(
    name: &'static str,
    files: &Files,
    edit: impl Fn(&mut Value) + 'static,
    want: &'static str,
) -> Case {
    Case {
        edit: Some(Box::new(edit)),
        ..case(name, files, want)
    }
}

fn extra(
    name: &'static str,
    files: &Files,
    extra: impl Fn(&Path) + 'static,
    want: &'static str,
) -> Case {
    Case {
        extra: Some(Box::new(extra)),
        ..case(name, files, want)
    }
}

fn only(files: &Files, ids: &[&'static str]) -> Files {
    ids.iter().map(|id| (*id, files[id].clone())).collect()
}

#[test]
fn rules() {
    let files: Files = HashMap::from([
        ("a1", tiny_png(1)),
        ("s1", tiny_png(2)),
        ("me", tiny_png(3)),
    ]);
    let (_main_dir, main) = write(&files, None);
    let me = files["me"].clone();

    let cases = vec![
        case("good", &files, ""),
        case(
            "a removed avatar is allowed",
            &only(&files, &["a1", "s1"]),
            "",
        ),
        case("no agent", &only(&files, &["s1", "me"]), "no agent avatar"),
        case(
            "no system",
            &only(&files, &["a1", "me"]),
            "no system avatar",
        ),
        edit(
            "a rename is allowed",
            &files,
            |p| {
                entry(p, 0)["name"] = json!("New");
                entry(p, 0)["handles"] = json!(["joe"]);
            },
            "",
        ),
        edit(
            "format",
            &files,
            |p| p["format"] = json!(2),
            "format must be 1",
        ),
        edit(
            "unknown field",
            &files,
            |p| entry(p, 0)["colour"] = json!("red"),
            "unknown field",
        ),
        edit(
            "kind",
            &files,
            |p| entry(p, 1)["kind"] = json!("robot"),
            "kind \"robot\"",
        ),
        edit(
            "two personal",
            &files,
            |p| entry(p, 1)["kind"] = json!("personal"),
            "2 personal",
        ),
        edit(
            "a reviewer is allowed",
            &files,
            |p| entry(p, 2)["kind"] = json!("reviewer"),
            "",
        ),
        Case {
            extra: Some(Box::new(move |dir: &Path| {
                fs::write(dir.join("originals").join("me2.png"), &me).unwrap()
            })),
            ..edit(
                "two reviewers",
                &files,
                |p| {
                    entry(p, 2)["kind"] = json!("reviewer");
                    let mut second = entry(p, 2).clone();
                    second["id"] = json!("me2");
                    second["original"] = json!("originals/me2.png");
                    p["avatars"].as_array_mut().unwrap().push(second);
                },
                "2 reviewer",
            )
        },
        edit(
            "agent without handle",
            &files,
            |p| entry(p, 0)["handles"] = json!([]),
            "at least one handle",
        ),
        edit(
            "bad handle",
            &files,
            |p| entry(p, 0)["handles"] = json!(["Jim"]),
            "lowercase letters",
        ),
        edit(
            "duplicate id",
            &files,
            |p| {
                entry(p, 1)["id"] = json!("a1");
                entry(p, 1)["original"] = json!("originals/a1.png");
            },
            "listed twice",
        ),
        edit(
            "wrong sha",
            &files,
            |p| entry(p, 0)["sha256"] = json!("0".repeat(64)),
            "has sha256",
        ),
        case(
            "not a png",
            &HashMap::from([
                ("a1", b"not a picture".to_vec()),
                ("s1", files["s1"].clone()),
            ]),
            "does not decode as PNG",
        ),
        extra(
            "missing file",
            &files,
            |dir| fs::remove_file(dir.join("originals").join("s1.png")).unwrap(),
            "s1.png",
        ),
        extra(
            "stray file",
            &files,
            |dir| fs::write(dir.join("originals").join("x.png"), b"").unwrap(),
            "originals/x.png is not listed",
        ),
        edit(
            "original path",
            &files,
            |p| entry(p, 0)["original"] = json!("originals/s1.png"),
            "original must be originals/a1.png",
        ),
        edit(
            "crop not an object",
            &files,
            |p| entry(p, 0)["crop"] = json!(1),
            "crop must be a JSON object",
        ),
        case(
            "changed picture",
            &HashMap::from([
                ("a1", tiny_png(9)),
                ("s1", files["s1"].clone()),
                ("me", files["me"].clone()),
            ]),
            "a1: its picture changed",
        ),
        edit(
            "changed crop",
            &files,
            |p| entry(p, 0)["crop"] = json!({"size": 0.5}),
            "a1: its crop changed",
        ),
        // Not in the Go checker's tests; behaviours it had that the port keeps.
        edit(
            "a null name is a missing one",
            &files,
            |p| entry(p, 0)["name"] = Value::Null,
            "name must be 1 to 80",
        ),
        edit(
            "a null crop is not an object",
            &files,
            |p| entry(p, 0)["crop"] = Value::Null,
            "crop must be a JSON object",
        ),
        edit(
            "a crop's 1 is its 1.0",
            &files,
            |p| entry(p, 0)["crop"]["size"] = json!(1.0),
            "",
        ),
        case(
            "a broken checksum does not decode",
            &HashMap::from([
                ("a1", broken_crc(&files["a1"])),
                ("s1", files["s1"].clone()),
            ]),
            "does not decode as PNG",
        ),
    ];
    for c in cases {
        let (dir, _) = write(&c.files, c.edit.as_deref());
        if let Some(extra) = &c.extra {
            extra(dir.path());
        }
        let got = check(dir.path(), Some(&main)).join("\n");
        let ok = if c.want.is_empty() {
            got.is_empty()
        } else {
            got.contains(c.want)
        };
        assert!(ok, "{}: want {:?}, got:\n{got}", c.name, c.want);
    }
}

/// The picture with its last chunk's (IEND's) CRC wrong: a reader that stops at the image
/// data never sees it.
fn broken_crc(png: &[u8]) -> Vec<u8> {
    let mut b = png.to_vec();
    *b.last_mut().unwrap() ^= 0xff;
    b
}

/// The crop is compared by meaning: main's own spacing and key order don't count as a change.
#[test]
fn crop_key_order() {
    let raw = |s: &str| -> Box<RawValue> { serde_json::from_str(s).unwrap() };
    assert!(same_json(
        Some(&raw(r#"{"size": 1, "center_x": 0.5}"#)),
        Some(&raw(r#"{"center_x":0.5,"size":1}"#))
    ));
    assert!(!same_json(
        Some(&raw(r#"{"size": 1}"#)),
        Some(&raw(r#"{"size": 0.5}"#))
    ));
    assert!(!same_json(Some(&raw(r#"{"size": 1}"#)), None));
    assert!(same_json(None, None));
}

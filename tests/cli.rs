//! The checker as CI runs it: its flags, its comparison with a git revision, what it prints
//! and how it exits.

use std::fs;
use std::path::Path;
use std::process::{Command, Output};

use serde_json::json;
use sha2::{Digest, Sha256};

fn tiny_png(shade: u8) -> Vec<u8> {
    let mut b = Vec::new();
    let mut e = png::Encoder::new(&mut b, 1, 1);
    e.set_color(png::ColorType::Grayscale);
    let mut w = e.write_header().unwrap();
    w.write_image_data(&[shade]).unwrap();
    w.finish().unwrap();
    b
}

/// A good pack of one agent and one system avatar in `dir`, with `shade` the agent's picture.
fn pack(dir: &Path, shade: u8) {
    fs::create_dir_all(dir.join("originals")).unwrap();
    let mut avatars = Vec::new();
    for (id, kind, picture) in [
        ("a1", "agent", tiny_png(shade)),
        ("s1", "system", tiny_png(200)),
    ] {
        fs::write(dir.join("originals").join(format!("{id}.png")), &picture).unwrap();
        let sum: String = Sha256::digest(&picture)
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        avatars.push(json!({"id": id, "kind": kind, "name": id, "handles": if kind == "agent" { json!(["jim"]) } else { json!([]) },
            "crop": {"size": 1, "center_x": 0.5, "center_y": 0.5}, "original": format!("originals/{id}.png"), "sha256": sum}));
    }
    fs::write(
        dir.join("pack.json"),
        serde_json::to_vec(&json!({"format": 1, "avatars": avatars})).unwrap(),
    )
    .unwrap();
}

fn git(dir: &Path, args: &[&str]) {
    let ok = Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(["-c", "user.name=test", "-c", "user.email=test@example.com"])
        .args(args)
        .status()
        .unwrap()
        .success();
    assert!(ok, "git {args:?}");
}

/// A repository whose first commit has no pack and whose second (HEAD) has a good one.
fn repo() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    git(dir.path(), &["init", "-q"]);
    git(
        dir.path(),
        &["commit", "-q", "--allow-empty", "-m", "before the pack"],
    );
    pack(dir.path(), 1);
    git(dir.path(), &["add", "-A"]);
    git(dir.path(), &["commit", "-q", "-m", "the pack"]);
    dir
}

fn check(cwd: &Path, args: &[&str]) -> (i32, String, String) {
    let Output {
        status,
        stdout,
        stderr,
    } = Command::new(env!("CARGO_BIN_EXE_check"))
        .current_dir(cwd)
        .args(args)
        .output()
        .unwrap();
    (
        status.code().unwrap(),
        String::from_utf8(stdout).unwrap(),
        String::from_utf8(stderr).unwrap(),
    )
}

const GOOD: &str = "pack is good: 1 agent, 1 system, 0 personal, 0 reviewer\n";

#[test]
fn a_good_pack_says_so() {
    let dir = repo();
    assert_eq!(check(dir.path(), &[]), (0, GOOD.to_string(), String::new()));
    assert_eq!(
        check(dir.path(), &["-base", "HEAD"]),
        (0, GOOD.to_string(), String::new())
    );
    let parent = dir.path().parent().unwrap();
    let folder = dir.path().to_str().unwrap();
    assert_eq!(
        check(parent, &["--base=HEAD", folder]),
        (0, GOOD.to_string(), String::new())
    );
    assert_eq!(
        check(parent, &["-base", "HEAD", "--", folder]),
        (0, GOOD.to_string(), String::new())
    );
}

#[test]
fn a_revision_before_the_pack_has_nothing_to_compare() {
    let dir = repo();
    let want = format!("HEAD~1 has no pack.json: nothing to compare with\n{GOOD}");
    assert_eq!(
        check(dir.path(), &["-base", "HEAD~1"]),
        (0, want, String::new())
    );
}

#[test]
fn a_revision_that_cannot_be_read_exits_2() {
    let dir = repo();
    let (code, out, err) = check(dir.path(), &["-base", "no-such-revision"]);
    assert_eq!((code, out.as_str()), (2, ""));
    assert!(
        err.starts_with("check: can't read revision no-such-revision:"),
        "{err}"
    );
}

#[test]
fn a_changed_picture_is_a_problem() {
    let dir = repo();
    pack(dir.path(), 2);
    let (code, out, err) = check(dir.path(), &["-base", "HEAD"]);
    assert_eq!((code, out.as_str()), (1, ""));
    assert!(err.contains("a1: its picture changed (sha256 "), "{err}");
    assert!(err.ends_with("\n1 problems\n"), "{err}");
}

#[test]
fn a_missing_pack_is_named_as_opened() {
    let dir = tempfile::tempdir().unwrap();
    let (code, out, err) = check(dir.path(), &[]);
    assert_eq!((code, out.as_str()), (1, ""));
    assert!(
        err.starts_with("open pack.json: ") && !err.contains("os error"),
        "{err}"
    );
    assert!(err.ends_with("\n1 problems\n"), "{err}");
}

#[test]
fn flags_as_ever() {
    let dir = tempfile::tempdir().unwrap();
    let usage = "  -base string\n    \tgit revision whose pack.json the pack is compared with\n";
    for help in ["-h", "-help", "--help"] {
        let (code, out, err) = check(dir.path(), &[help]);
        assert_eq!((code, out.as_str()), (0, ""), "{help}");
        assert!(
            err.starts_with("Usage of ") && err.ends_with(usage),
            "{help}: {err}"
        );
    }
    for (args, why) in [
        (
            &["-nope"][..],
            "flag provided but not defined: -nope\nUsage of ",
        ),
        (&["-base"][..], "flag needs an argument: -base\nUsage of "),
        (&["---base"][..], "bad flag syntax: ---base\nUsage of "),
    ] {
        let (code, out, err) = check(dir.path(), args);
        assert_eq!((code, out.as_str()), (2, ""), "{args:?}");
        assert!(
            err.starts_with(why) && err.ends_with(usage),
            "{args:?}: {err}"
        );
    }
}

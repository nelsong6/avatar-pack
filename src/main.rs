//! check holds the pack to format 1's rules (README, The rules). With -base it also compares
//! with the pack.json that git revision holds, so an id already there keeps its picture; a
//! revision with no pack.json (before the first pack) has nothing to compare.
//!
//! ```text
//! check [-base <git revision>] [pack folder]
//! ```

use std::collections::HashMap;
use std::env;
use std::fs;
use std::path::Path;
use std::process::{Command, exit};

use avatar_pack::{check, os_text, parse};

fn main() {
    let mut args = env::args_os().map(|a| a.to_string_lossy().into_owned());
    let program = args.next().unwrap_or_else(|| "check".to_string());
    let (base_rev, rest) = flags(&program, args.collect());
    let dir = rest.first().map_or(".", String::as_str);

    let mut base = None;
    if !base_rev.is_empty() {
        match pack_at(dir, &base_rev) {
            Ok(b) => base = b,
            Err(e) => {
                eprintln!("check: {e}");
                exit(2);
            }
        }
        if base.is_none() {
            println!("{base_rev} has no pack.json: nothing to compare with");
        }
    }

    let errs = check(Path::new(dir), base.as_deref());
    for e in &errs {
        eprintln!("{e}");
    }
    if !errs.is_empty() {
        eprintln!("{} problems", errs.len());
        exit(1);
    }
    if let Some(pack) = fs::read(format!("{dir}/pack.json"))
        .ok()
        .and_then(|b| parse(&b).ok())
    {
        let mut counts: HashMap<&str, usize> = HashMap::new();
        for a in &pack.avatars {
            *counts.entry(a.kind.as_str()).or_default() += 1;
        }
        let n = |kind| counts.get(kind).copied().unwrap_or(0);
        println!(
            "pack is good: {} agent, {} system, {} personal, {} reviewer",
            n("agent"),
            n("system"),
            n("personal"),
            n("reviewer")
        );
    }
}

const USAGE_BASE: &str = "git revision whose pack.json the pack is compared with";

/// The command line read as it always has been: `-base` or `--base`, its value after `=` or
/// as the next argument, flags ending at the first other argument or `--`. `-h` or `-help`
/// prints the usage and exits 0; anything else wrong prints why and the usage and exits 2.
/// It returns the revision (empty for none) and the arguments after the flags.
fn flags(program: &str, args: Vec<String>) -> (String, Vec<String>) {
    let usage = || eprint!("Usage of {program}:\n  -base string\n    \t{USAGE_BASE}\n");
    let fail = |msg: String| -> ! {
        eprintln!("{msg}");
        usage();
        exit(2);
    };
    let mut base = String::new();
    let mut i = 0;
    while i < args.len() {
        let s = &args[i];
        if s.len() < 2 || !s.starts_with('-') {
            break;
        }
        let minuses = if s.starts_with("--") { 2 } else { 1 };
        if s == "--" {
            i += 1;
            break;
        }
        let name = &s[minuses..];
        if name.starts_with('-') || name.starts_with('=') {
            fail(format!("bad flag syntax: {s}"));
        }
        i += 1;
        let (name, value) = match name.find('=') {
            Some(eq) => (&name[..eq], Some(name[eq + 1..].to_string())),
            None => (name, None),
        };
        if name != "base" {
            if name == "help" || name == "h" {
                usage();
                exit(0);
            }
            fail(format!("flag provided but not defined: -{name}"));
        }
        base = match value {
            Some(v) => v,
            None if i < args.len() => {
                i += 1;
                args[i - 1].clone()
            }
            None => fail(format!("flag needs an argument: -{name}")),
        };
    }
    (base, args[i..].to_vec())
}

/// pack.json at a git revision: none when the revision has none, an error when the revision
/// itself can't be read.
fn pack_at(dir: &str, rev: &str) -> Result<Option<Vec<u8>>, String> {
    if let Err((e, out)) = git(
        dir,
        &[
            "rev-parse",
            "--verify",
            "--quiet",
            &format!("{rev}^{{commit}}"),
        ],
    ) {
        return Err(format!(
            "can't read revision {rev}: {e} {}",
            String::from_utf8_lossy(&out)
        ));
    }
    if git(dir, &["cat-file", "-e", &format!("{rev}:pack.json")]).is_err() {
        return Ok(None);
    }
    match git(dir, &["show", &format!("{rev}:pack.json")]) {
        Ok(out) if out.is_empty() => Ok(None),
        Ok(out) => Ok(Some(out)),
        Err((e, _)) => Err(format!("git show {rev}:pack.json: {e}")),
    }
}

/// Runs git in `dir`: its output, or why it failed (git's own words when it ran) with the
/// output it gave.
fn git(dir: &str, args: &[&str]) -> Result<Vec<u8>, (String, Vec<u8>)> {
    match Command::new("git").arg("-C").arg(dir).args(args).output() {
        Ok(out) if out.status.success() => Ok(out.stdout),
        Ok(out) => Err((
            String::from_utf8_lossy(&out.stderr).trim().to_string(),
            out.stdout,
        )),
        Err(e) => Err((os_text(&e), Vec::new())),
    }
}

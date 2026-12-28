// SPDX-License-Identifier: MIT
//! Command-line mode (GNU/BSD-compatible output, scriptable exit codes).

use lbf_digest::{Algorithm, ChecksumEntry, ChecksumFormat, checksum_file, hash_file};
use std::path::{Path, PathBuf};

const HELP: &str = "LBF Hash — fast checksums for Windows

USAGE:
  lbfhash [FILES/FOLDERS...]                 open the window with these items
  lbfhash --verify <SUMS FILE>               open the window and verify a checksum file
  lbfhash --cli [-a ALGOS] [--upper] PATHS   print checksums (BSD tagged format)
  lbfhash --check <SUMS FILE>                verify a checksum file; exit 1 on any failure
  lbfhash --create <OUT> -a ALGO PATHS       write a checksum file (GNU format; SFV for crc32)
  lbfhash --install-integration | --remove-integration
  lbfhash --help | --version

ALGOS: crc32, md5, sha1, sha256, sha512, blake3, xxh3 (comma-separated)
";

pub fn is_cli(args: &[String]) -> bool {
    matches!(args.first().map(String::as_str), Some("--cli" | "--check" | "--create" | "--help" | "-h" | "/?" | "--version"))
}

fn expand(paths: &[PathBuf]) -> Vec<PathBuf> {
    let mut out = Vec::new();
    for p in paths {
        if p.is_dir() {
            crate::worker::walk(p, &mut out);
        } else {
            out.push(p.clone());
        }
    }
    out
}

fn parse_algos(s: &str) -> Result<Vec<Algorithm>, String> {
    s.split(',').filter(|x| !x.trim().is_empty()).map(|x| Algorithm::parse(x).ok_or_else(|| format!("unknown algorithm: {x}"))).collect()
}

pub fn run(args: &[String]) -> i32 {
    let mut it = args.iter();
    let mode = it.next().cloned().unwrap_or_default();
    let mut algos = vec![Algorithm::Sha256];
    let mut upper = false;
    let mut target: Option<PathBuf> = None;
    let mut paths = Vec::new();
    while let Some(a) = it.next() {
        match a.as_str() {
            "-a" | "--algo" | "--algorithms" => match parse_algos(it.next().map(String::as_str).unwrap_or("")) {
                Ok(v) if !v.is_empty() => algos = v,
                Ok(_) => {}
                Err(e) => {
                    eprintln!("{e}");
                    return 2;
                }
            },
            "--upper" => upper = true,
            _ if target.is_none() && (mode == "--check" || mode == "--create") => target = Some(a.into()),
            _ => paths.push(PathBuf::from(a)),
        }
    }
    match mode.as_str() {
        "--version" => {
            println!("lbfhash {}", env!("CARGO_PKG_VERSION"));
            0
        }
        "--cli" => print_hashes(&expand(&paths), &algos, upper),
        "--check" => match target {
            Some(t) => check(&t),
            None => {
                eprintln!("--check needs a checksum file");
                2
            }
        },
        "--create" => match target {
            Some(t) => create(&t, &expand(&paths), algos[0]),
            None => {
                eprintln!("--create needs an output file");
                2
            }
        },
        _ => {
            print!("{HELP}");
            0
        }
    }
}

fn print_hashes(files: &[PathBuf], algos: &[Algorithm], upper: bool) -> i32 {
    let mut failed = false;
    for f in files {
        match hash_file(f, algos, None, None) {
            Ok(ds) => {
                for d in ds {
                    let hex = if upper { d.hex.to_ascii_uppercase() } else { d.hex };
                    println!("{} ({}) = {hex}", d.algorithm.bsd_tag(), f.display());
                }
            }
            Err(e) => {
                eprintln!("{}: {e}", f.display());
                failed = true;
            }
        }
    }
    i32::from(failed)
}

/// Resolves a path from a checksum file relative to the file's folder.
pub fn resolve(base: &Path, p: &str) -> PathBuf {
    let p = p.replace('/', "\\");
    let pb = PathBuf::from(&p);
    if pb.is_absolute() { pb } else { base.join(pb) }
}

pub fn load_sums(file: &Path) -> std::io::Result<Vec<ChecksumEntry>> {
    let bytes = std::fs::read(file)?;
    let text = String::from_utf8_lossy(&bytes);
    let hint = file.file_name().and_then(|n| Algorithm::from_file_name(&n.to_string_lossy()));
    Ok(checksum_file::parse(&text, hint))
}

fn check(file: &Path) -> i32 {
    let entries = match load_sums(file) {
        Ok(e) => e,
        Err(e) => {
            eprintln!("{}: {e}", file.display());
            return 2;
        }
    };
    let base = file.parent().unwrap_or(Path::new("."));
    let (mut ok, mut bad) = (0, 0);
    for e in &entries {
        let p = resolve(base, &e.path);
        match hash_file(&p, &[e.algorithm], None, None) {
            Ok(d) if d[0].hex == e.hex => {
                println!("{}: OK", e.path);
                ok += 1;
            }
            Ok(_) => {
                println!("{}: FAILED", e.path);
                bad += 1;
            }
            Err(_) => {
                println!("{}: MISSING", e.path);
                bad += 1;
            }
        }
    }
    eprintln!("{ok} OK, {bad} failed");
    i32::from(bad > 0 || entries.is_empty())
}

/// Path of `p` relative to `base` with `/` separators when `p` is inside `base`.
pub fn relative_for_sums(base: &Path, p: &Path) -> String {
    match p.strip_prefix(base) {
        Ok(rel) => rel.to_string_lossy().replace('\\', "/"),
        Err(_) => p.display().to_string(),
    }
}

fn create(out: &Path, files: &[PathBuf], algo: Algorithm) -> i32 {
    let base = std::path::absolute(out).ok().and_then(|p| p.parent().map(Path::to_path_buf)).unwrap_or_default();
    let mut entries = Vec::new();
    for f in files {
        let abs = std::path::absolute(f).unwrap_or_else(|_| f.clone());
        match hash_file(&abs, &[algo], None, None) {
            Ok(d) => entries.push(ChecksumEntry { algorithm: algo, hex: d[0].hex.clone(), path: relative_for_sums(&base, &abs) }),
            Err(e) => {
                eprintln!("{}: {e}", f.display());
                return 1;
            }
        }
    }
    let fmt = if algo == Algorithm::Crc32 { ChecksumFormat::Sfv } else { ChecksumFormat::Gnu };
    match std::fs::write(out, checksum_file::format_entries(&entries, fmt)) {
        Ok(()) => 0,
        Err(e) => {
            eprintln!("{}: {e}", out.display());
            1
        }
    }
}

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

/// All files, and whether every folder could be read (if not, that is reported).
fn expand(paths: &[PathBuf]) -> (Vec<PathBuf>, bool) {
    let (mut out, mut whole) = (Vec::new(), true);
    for p in paths {
        if p.is_dir() {
            let mut files = Vec::new();
            let unread = crate::worker::walk(p, &mut files);
            if unread > 0 {
                eprintln!("{}: {unread} folder(s) could not be read", p.display());
                whole = false;
            }
            out.extend(files.into_iter().map(|f| f.0));
        } else {
            out.push(p.clone());
        }
    }
    (out, whole)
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
        "--cli" => {
            let (files, whole) = expand(&paths);
            print_hashes(&files, &algos, upper).max(i32::from(!whole))
        }
        "--check" => match target {
            Some(t) => check(&t),
            None => {
                eprintln!("--check needs a checksum file");
                2
            }
        },
        "--create" => match target {
            Some(t) => {
                let (files, whole) = expand(&paths);
                create(&t, &files, algos[0]).max(i32::from(!whole))
            }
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
    use lbf_text::encoding::{TextEncoding, decode, decode_with};
    let bytes = std::fs::read(file)?;
    let hint = file.file_name().and_then(|n| Algorithm::from_file_name(&n.to_string_lossy()));
    // PowerShell writes UTF-16, and old programs the code page of their country.
    let (text, detected) = decode(&bytes);
    let entries = checksum_file::parse(&text, hint);
    if detected.bom || std::str::from_utf8(&bytes).is_ok() {
        return Ok(entries);
    }
    // A few names are too little to recognise a code page by, but the right one names files that exist.
    let base = file.parent().unwrap_or(Path::new("."));
    let found = |e: &Vec<ChecksumEntry>| e.iter().filter(|e| resolve(base, &e.path).exists()).count();
    let others = ["windows-1256", "windows-1251", "windows-1252", "gbk", "shift_jis", "ibm866"];
    let guesses = others.iter().filter_map(|l| TextEncoding::from_label(l, false)).map(|enc| checksum_file::parse(&decode_with(&bytes, enc), hint));
    // The detected one wins a tie.
    Ok(guesses.fold((found(&entries), entries), |best, e| if found(&e) > best.0 { (found(&e), e) } else { best }).1)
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
            Err(x) => {
                if p.exists() {
                    println!("{}: FAILED ({x})", e.path);
                } else {
                    println!("{}: MISSING", e.path);
                }
                bad += 1;
            }
        }
    }
    if entries.is_empty() {
        eprintln!("{}: no checksums found", file.display());
        return 2;
    }
    eprintln!("{ok} OK, {bad} failed");
    i32::from(bad > 0)
}

/// Path of `p` relative to `base` with `/` separators when `p` is inside `base`.
pub fn relative_for_sums(base: &Path, p: &Path) -> String {
    match p.strip_prefix(base) {
        Ok(rel) => rel.to_string_lossy().replace('\\', "/"),
        Err(_) => p.display().to_string(),
    }
}

fn create(out: &Path, files: &[PathBuf], algo: Algorithm) -> i32 {
    let out_abs = std::path::absolute(out).unwrap_or_else(|_| out.to_path_buf());
    let base = out_abs.parent().map(Path::to_path_buf).unwrap_or_default();
    let mut entries = Vec::new();
    for f in files {
        let abs = std::path::absolute(f).unwrap_or_else(|_| f.clone());
        // An older version of the checksum file itself: its hash would be wrong as soon as the new one is written.
        if abs.as_os_str().eq_ignore_ascii_case(&out_abs) {
            continue;
        }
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn checksum_files_check_themselves_out() {
        let d = std::env::temp_dir().join(format!("lbfhash-cli-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(d.join("a.txt"), "hello\n").unwrap();
        std::fs::write(d.join("نامه.txt"), "salam\n").unwrap();
        let sums = d.join("SHA256SUMS");
        for _ in 0..2 {
            let (files, whole) = expand(std::slice::from_ref(&d));
            assert!(whole);
            assert_eq!(create(&sums, &files, Algorithm::Sha256), 0);
            assert_eq!(check(&sums), 0); // the second time the file is there already
        }
        // As PowerShell writes it, and in the Persian code page of old programs.
        let line = "b1946ac92492d2347c6235b4d2611184  a.txt\r\n";
        let utf16: Vec<u8> = [0xFFu8, 0xFE].into_iter().chain(line.encode_utf16().flat_map(u16::to_le_bytes)).collect();
        std::fs::write(d.join("u16.md5"), utf16).unwrap();
        assert_eq!(check(&d.join("u16.md5")), 0);
        let md5 = hash_file(&d.join("نامه.txt"), &[Algorithm::Md5], None, None).unwrap()[0].hex.clone();
        let old = lbf_text::encoding::TextEncoding::from_label("windows-1256", false).unwrap();
        std::fs::write(d.join("old.md5"), lbf_text::encoding::encode(&format!("{md5}  نامه.txt\r\n"), old).unwrap()).unwrap();
        assert_eq!(check(&d.join("old.md5")), 0);
        std::fs::write(d.join("none.md5"), "not a checksum").unwrap();
        assert_eq!(check(&d.join("none.md5")), 2);
        let _ = std::fs::remove_dir_all(&d);
    }
}

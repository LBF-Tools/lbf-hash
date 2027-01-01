# Changelog

## 0.1.2 — unreleased

- Settings survive a power cut; a damaged settings file is kept as `….toml.broken`; and when another program holds the file at
  the start, it is no longer replaced by the standard settings.
- The progress bar is dark in the dark theme.

## 0.1.1 — 2026-12-30

- Fixed: a file that was finished while a message or menu was open stayed at "Hashing…" for good.
- Fixed: `--create` listed an older version of the checksum file itself, so that a later check always failed.
- Fixed: checksum files in UTF-16 (PowerShell) and in old encodings (Persian, Cyrillic, Chinese, Japanese) are read.
- A checksum file without checksums, folders that cannot be read and files missing in a saved checksum file are now reported.
- Folders with thousands of files: the window opens at once (5,000 files: 2 s → 0.1 s) and they are hashed a third faster.

## 0.1.0 — 2026-12-28

- First version of LBF Hash.
- Hash files and folders with CRC32, MD5, SHA-1, SHA-256, SHA-512, BLAKE3 and XXH3 in one read pass (parallel per algorithm).
- Verify checksum files (GNU `sha256sum`, BSD tagged, SFV) with OK/mismatch/missing results; drop a checksum file to verify it.
- Save checksum files (GNU, BSD or SFV, relative paths).
- Compare box: paste a hash; the clipboard is checked automatically when the window is activated.
- Explorer integration (per user, removable): a **Hashes** tab in file Properties, “Hash with LBF Hash” and “Verify checksums” menu entries.
- Command line: `--cli`, `--check`, `--create`.
- English and Persian (right-to-left) UI, light/dark theme, Per-Monitor-V2 DPI, portable mode.
- Measured (release, x64): ~35 ms to window, ~2.2 MB idle private memory, ~1.0 MB exe.

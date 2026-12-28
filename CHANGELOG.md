# Changelog

## 0.1.0 — unreleased

- First version of LBF Hash.
- Hash files and folders with CRC32, MD5, SHA-1, SHA-256, SHA-512, BLAKE3 and XXH3 in one read pass (parallel per algorithm).
- Verify checksum files (GNU `sha256sum`, BSD tagged, SFV) with OK/mismatch/missing results; drop a checksum file to verify it.
- Save checksum files (GNU, BSD or SFV, relative paths).
- Compare box: paste a hash; the clipboard is checked automatically when the window is activated.
- Explorer integration (per user, removable): a **Hashes** tab in file Properties, “Hash with LBF Hash” and “Verify checksums” menu entries.
- Command line: `--cli`, `--check`, `--create`.
- English and Persian (right-to-left) UI, light/dark theme, Per-Monitor-V2 DPI, portable mode.
- Measured (release, x64): ~35 ms to window, ~2.2 MB idle private memory, ~1.0 MB exe.

# LBF Hash

**Fast checksums for Windows** — part of [LBF Tools](https://github.com/LBF-Tools) (Light, Blazing Fast).

[فارسی](README.fa.md)

- Hash files and whole folders with **CRC32, MD5, SHA-1, SHA-256, SHA-512, BLAKE3 and XXH3** in a single read pass.
- **Verify** `SHA256SUMS`, `*.sha256`, `*.md5`, `*.sfv`, BSD-tagged files… — or just drop one on the window.
- **Compare** with a hash from a website: paste it (or just copy it — LBF Hash checks the clipboard when you switch to it).
- **Explorer integration** (optional, per user): a **Hashes** tab in every file's Properties, plus *Hash with LBF Hash* and *Verify checksums* in the context menu.
- **Command line** for scripts: `lbfhash --cli -a sha256 file.iso`, `lbfhash --check SHA256SUMS`, `lbfhash --create SHA256SUMS -a sha256 *.iso`.
- English and **Persian** (right-to-left), light/dark theme, Windows 10 and 11, x64 and ARM64.
- No installer needed, no telemetry, no network.

| Measured (release build, x64) | LBF Hash | Budget |
|---|---|---|
| Start → window | ~35 ms | ≤ 50 ms |
| Idle private memory | ~2.2 MB | ≤ 4 MB |
| Program size | ~1.0 MB | ≤ 1.5 MB |

## Install

- **Portable:** download the zip from [Releases](https://github.com/LBF-Tools/lbf-hash/releases), extract anywhere, run `lbfhash.exe`.
- **winget** (after the first release): `winget install LBF-Tools.Hash`

To add the Explorer tab and menu entries: **More… → Add to Explorer**. Remove them the same way, or run `lbfhash --remove-integration`.

## Uninstall

1. If you added it to Explorer: **More… → Remove from Explorer** (or run `lbfhash --remove-integration`). If Windows then says that `lbfhash_shell.dll` is in use, sign out and in again.
2. Close the program and delete the folder you extracted it to.
3. To delete your settings and data too, delete `%APPDATA%\LBF\hash` and `%LOCALAPPDATA%\LBF\hash`, as far as they exist.

With a file named `portable` next to the program, its data is in the `data` folder there instead. Preferences shared by all LBF
tools are in `%APPDATA%\LBF\common.toml`.

[Code signing policy](https://github.com/LBF-Tools/.github/blob/main/CODE_SIGNING.md) · [Privacy](https://github.com/LBF-Tools/.github/blob/main/PRIVACY.md)

## Keyboard

| Keys | Action |
|---|---|
| Ctrl+O / Ctrl+Shift+O | Add files / add folder |
| Ctrl+S | Save checksum file |
| Ctrl+Shift+C, Ctrl+C in the list, double-click | Copy results |
| Delete | Remove selected rows |

## Data and privacy

Settings: `%APPDATA%\LBF\hash\settings.toml` (or `.\data\` next to the exe when a file named `portable` exists).
Nothing is sent anywhere. See [PRIVACY](https://github.com/LBF-Tools/.github/blob/main/PRIVACY.md).

## Build

```powershell
git clone https://github.com/LBF-Tools/lbf-sdk
git clone https://github.com/LBF-Tools/lbf-hash
cd lbf-hash
cargo build --release                          # app
cargo build --profile release-shellext -p lbf-hash-shell   # Explorer extension
./scripts/dist.ps1                             # portable zip in .\dist
```

MIT License.

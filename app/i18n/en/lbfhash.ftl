app-title = LBF Hash
verify-file = Verify checksum file…
save-checksums = Save checksums…
copy-results = Copy results
more = More…
col-name = Name
col-size = Size
col-status = Status
compare-caption = Compare:
compare-cue = Paste a hash to compare with the results
compare-match = ✓ Matches { $algo } of { $file }
compare-nomatch = ✗ No match among the computed hashes
compare-invalid = Not a valid hexadecimal hash
compare-pending = Waiting for results…
status-ready = Drop files or folders here, or use “Add files…”.
status-queued = Queued
status-hashing = Hashing… { $pct }%
status-done = Done
status-ok = OK
status-mismatch = Mismatch
status-missing = File not found
status-error = Error: { $msg }
status-progress = Hashing { $done } of { $total } — { $file }
status-finished = { $count ->
    [one] 1 file hashed
   *[other] { $count } files hashed
}
status-verify-summary = Verified { $total }: { $ok } OK, { $bad } failed, { $missing } missing
dialog-add-files = Add files to hash
dialog-add-folder = Add a folder (all files inside)
dialog-verify = Open a checksum file
dialog-save = Save checksum file
filter-checksums = Checksum files
filter-all = All files
saved-file = Saved { $path }
copied = Copied { $count ->
    [one] 1 line
   *[other] { $count } lines
}
nothing-to-copy = Nothing to copy yet.
nothing-to-save = Hash some files first.
menu-integration-install = Add to Explorer (Hashes tab and menus)
menu-integration-remove = Remove from Explorer
menu-uppercase = Uppercase hex
menu-lang-system = Language: System default
menu-lang-en = Language: English
menu-lang-fa = Language: فارسی (Persian)
menu-theme-system = Theme: System
menu-theme-light = Theme: Light
menu-theme-dark = Theme: Dark
menu-about = About LBF Hash
restart-to-apply = Restart LBF Hash to apply this change.
integration-installed = LBF Hash was added to Explorer: a “Hashes” tab in file properties, “Hash with LBF Hash” in the context menu and “Verify checksums” for checksum files.
integration-removed = LBF Hash was removed from Explorer.
integration-missing-dll = The Explorer extension (lbfhash_shell.dll) was not found next to lbfhash.exe.
verb-hash = Hash with LBF Hash
verb-verify = Verify checksums with LBF Hash

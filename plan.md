# Implementation Plan: Port `rstpd-gtk` to Native macOS (AppKit/Cocoa + Scintilla Cocoa)

---

## 1. Objective

Port `rstpd-gtk` into a **macOS-only native derivative** (`rstpd` for macOS) that replaces GTK3 and Linux OS primitives with **native AppKit/Cocoa** and **statically linked Scintilla Cocoa + Lexilla**, while preserving 100% of the portable Rust core features, safety invariants, and regression coverage.

Expected user-visible and developer-visible outcomes:
- Zero third-party GUI runtime dependencies (no GTK3, Homebrew, GLib, Pango, or Cairo). Links only standard Apple system frameworks (`Cocoa`, `QuartzCore`, `CoreText`, `CoreGraphics`, `UniformTypeIdentifiers`).
- Native macOS UI: global top-of-screen menu bar (`NSMenu`), unified compact `NSToolbar` with SF Symbols, native light/dark/system `NSAppearance` tracking, native `NSOpenPanel` / `NSSavePanel` / `NSAlert`, `NSOutlineView` JSON tree, `NSSplitView` dual panes and bottom search results, custom native-styled dual-pane tab bars with drag reorder / pinning / overflow scrolling / context menu / empty-strip double-click, document map, and Finder "Open With" / Dock drag-and-drop support (`application:openURLs:`).
- macOS-idiomatic defaults and shortcuts (`Cmd+N/O/S/W/F/D/Z`, `Opt+Cmd+F`, `Cmd+Q` preserving session, `Option+drag` rectangular selection, `Cmd+click` multiple carets, `Cmd+scroll` zoom, default editor font `Menlo` 11 pt, recovery directory `~/Library/Application Support/rstpd`).
- Native macOS crash-safe persistence (`renamex_np(..., RENAME_EXCL)` for atomic non-overwriting new-file publication and recovery quarantine) and single-instance forwarding (private filesystem Unix domain socket + `getpeereid`).
- Universal (`arm64` + `x86_64`) unsigned `.app` bundle (ad-hoc signed for Apple Silicon execution) packaged into `.zip` with SHA-256 checksum via local scripts and GitHub Actions CI/Release workflows.

---

## 2. Current-State Analysis

### Portable Rust Core (Keep Unchanged Except Minor Defaults)
These modules contain **zero GTK or Linux-only code** and compile directly on macOS:
- `src/comparison.rs` — line/character diffing, moved-line detection, alignment padding calculation.
- `src/completion.rs` — contextual completion, declaration/type heuristics, parameter hints, XML API import.
- `src/core.rs` — encoding/decoding, bounded search/replace (`fancy-regex`), case/line transforms, JSON spans, `EditorFont` (only `EditorFont::default()` is OS-conditional: `"Consolas"` on Windows, `"Monospace"` otherwise).
- `src/folder_search.rs` — background directory search, glob filters (`case_insensitive(cfg!(windows))`), binary/size guards.
- `src/json_tools.rs` — lossless JSON/JSON5 formatter and minifier.
- `src/languages.rs` — 94-entry language catalog, extension detection, menu grouping, keyword lookup.
- `src/launch.rs` — `Request` serialization/validation and `session_key` (already uses `#[cfg(unix)]` with `canonicalize` + `session::fingerprint` + `OsStrExt::as_bytes`).
- `src/markdown.rs` — CommonMark/GFM source highlighter (`pulldown-cmark`).
- `src/monitor.rs` — background external file change polling.
- `src/search_results.rs` — multi-document Find All aggregation and rendering.
- `src/symbols.rs` — `ShowSymbols` flags and C0/C1/non-printing labels.
- `src/syntax.rs` — semantic token roles and style mapping.
- `src/tabs.rs` — pinned-left boundary tab-move validation (`move_target`).
- `src/udl.rs` — UDL 2.0/2.1 XML parser and container highlighter.
- `src/main.rs` — thin entry point calling `rstpd::ui::run()` and `rstpd::ui::show_error(&error)`.
- `tests/fuzz_parsers.rs`, `tests/large_files.rs` — fully portable.

### Vendored Sources Already Present
- `vendor/scintilla566.zip` unpacks `vendor/scintilla/src/*.cxx` **and** `vendor/scintilla/cocoa/`:
  - Objective-C++ sources: `InfoBar.mm`, `PlatCocoa.mm`, `ScintillaCocoa.mm`, `ScintillaView.mm` (all require `-fobjc-arc` and C++17; verified in `vendor/scintilla/cocoa/ScintillaView.mm:28` and `Scintilla.xcodeproj/project.pbxproj`).
  - Cursor resources: `vendor/scintilla/cocoa/res/mac_cursor_busy{,@2x}.png` and `mac_cursor_flipped{,@2x}.png`. `ScintillaView +initialize` loads `mac_cursor_busy.tiff` and `mac_cursor_flipped.tiff` from `[NSBundle bundleForClass:[ScintillaView class]]` (`ScintillaView.mm`), which Xcode normally creates via `COMBINE_HIDPI_IMAGES` (`tiffutil -cathidpicheck`).
  - `ScintillaCocoa::TranslateModifierFlags` already maps `Cmd` → `KeyMod::Ctrl`, `Option` → `KeyMod::Alt`, `Control` → `KeyMod::Meta`, `Shift` → `KeyMod::Shift`.
  - `ScintillaCocoa::PerformDragOperation` calls `NotifyURIDropped([uri path].UTF8String)` once per dropped file (passing a raw POSIX path, unlike GTK's `text/uri-list`).
- `vendor/lexilla553.zip` unpacks `vendor/lexilla/` (pure C++17; builds statically on macOS with `LEXILLA_NO_EXPORT`).
- `vendor/scite566.zip` unpacks `vendor/language-data/*.properties` (build-time data only).

### Linux / GTK3 Platform Layer (Must Be Ported or Replaced)
- `Cargo.toml` — depends on `gtk = { version = "0.18", features = ["v3_24"] }` and build-dep `pkg-config = "0.3"`.
- `build.rs` — panics unless `CARGO_CFG_TARGET_OS == "linux"`, probes `gtk+-3.0` & `gmodule-no-export-2.0`, compiles `vendor/scintilla/gtk/*.cxx`, `scintilla-marshal.c`, and `src/native_bridge.cxx` with `-DGTK`.
- `src/native_bridge.cxx` — GLib/GTK-specific (`<glib-object.h>`, `g_signal_emit_by_name`, `rstpd_copy_notification`, `rstpd_document_release`).
- `src/editor.rs` — wraps `gtk::Widget`, calls `scintilla_new`/`scintilla_send_message`, connects `sci-notify` GObject signal, uses `glib::g_warning!`, checks `gtk::is_initialized_main_thread()`.
- `src/toolbar.rs` — builds `gtk::Toolbar` with `gtk::ToolButton` and Freedesktop symbolic icon names.
- `src/ui.rs` (4,777 lines) — mixes portable `App` state machine / command logic with GTK3 widgets (`gtk::Window`, `gtk::MenuBar`, `gtk::Notebook`, `gtk::Grid`, `gtk::Paned`, `gtk::TreeView`/`TreeStore`, `gtk::Overlay`, `gtk::EventBox`, `gtk::Label`, `gtk::FileChooserNative`, `gtk::FontChooserDialog`, `gtk::MessageDialog`, `gtk::Dialog`, `gtk::Clipboard`, `gio::Settings` GNOME `color-scheme`, `gio::File::for_uri`, `glib::timeout_add_local`, `gtk::main`).
- `src/session.rs` — gates POSIX locking/permissions/verification under `#[cfg(target_os = "linux")]`; uses Linux-only `XDG_STATE_HOME`/`~/.local/state/rstpd-gtk` and `libc::syscall(libc::SYS_renameat2, ..., libc::RENAME_NOREPLACE)`.
- `src/instance.rs` — uses Linux-only `std::os::linux::net::SocketAddrExt::from_abstract_name` and `SO_PEERCRED` (`libc::ucred`).
- `scripts/bootstrap.sh` — requires GNU `sha256sum` (macOS ships `shasum -a 256`).
- `scripts/build.sh` — requires `DISPLAY`/`WAYLAND_DISPLAY` or `xvfb-run`.
- `.github/workflows/ci.yml` & `.github/workflows/release.yml` — run on `ubuntu-latest` with `apt-get install libgtk-3-dev xvfb` and package Linux `.tar.gz`.
- `assets/io.github.Sockolet.rstpd-gtk.desktop`, `assets/app.manifest`, `assets/app.rc` — Linux/Windows packaging metadata.
- Tests using GTK3 or Linux-only guards: `src/ui/tests.rs`, `tests/native_editor.rs`, `tests/toolbar_icons.rs`, `tests/symbols_and_counts.rs`, `tests/syntax_highlighting.rs`, `tests/instance_launch.rs`, `tests/recovery_cli.rs`, `tests/parity_contract.rs`.

---

## 3. Desired End State

### Architectural Choice: Thin Objective-C++ Cocoa Bridge + Rust State Machine (Zero New Cargo Crates)
Instead of pulling in 25+ `objc2`/`objc2-app-kit` crates with verbose macro class declarations, the AppKit integration will live in **two focused Objective-C++17 ARC translation units** compiled directly by the existing `cc` build dependency:
1. `src/native_bridge.mm` — C-ABI bridge for `ScintillaView` (lifecycle, retain/release, `WndProc` messaging, `WM_NOTIFY` translation, focus/drag control, `IDocumentEditable::Release`, and test URI notification emitter).
2. `src/cocoa_bridge.h` + `src/cocoa_bridge.mm` — C-ABI bridge for the native AppKit UI shell (`NSApplication` delegate & run loop timer, `NSWindow`, `NSMenu` bar, `NSToolbar` with SF Symbols, custom `RstpdTabBarView`, `NSSplitView` panes, `RstpdCompareContainerView`, `SearchBar`, `ResultPanel`, `NSOutlineView` JSON tree, `RstpdMapOverlayView`, status bar, `NSAlert`, `NSOpenPanel`/`NSSavePanel`, modal Font Chooser backed by `NSFontManager`, modal Compare Options window, `NSPasteboard`, and `NSAppearance` KVO/semantic colors).
3. `src/cocoa.rs` — safe, typed Rust wrappers over `cocoa_bridge.h` consumed by `src/ui.rs` and `src/toolbar.rs`.

**Why this approach fits `rstpd` best:**
- **Removes `gtk` and `pkg-config` while adding zero new Cargo dependencies**, keeping `Cargo.lock` minimal and compile times fast.
- Preserves the **exact existing Rust API of `src/editor.rs`** and the **exact event-driven `App` state machine in `src/ui.rs`**, keeping diff size, reviewability, and test parity high.
- Uses standard, stable Apple AppKit Objective-C APIs (`MACOSX_DEPLOYMENT_TARGET=12.0`) directly without Rust FFI macro translation layers.

### File & Module Map

**Removed files:**
- `src/native_bridge.cxx` (replaced by `src/native_bridge.mm`)
- `assets/io.github.Sockolet.rstpd-gtk.desktop`
- `assets/app.manifest`
- `assets/app.rc`

**New files:**
- `src/native_bridge.mm` — Objective-C++ ARC bridge to `ScintillaView` & `Scintilla::IDocumentEditable`.
- `src/cocoa_bridge.h` — Shared C-ABI header declaring opaque handles, callback function pointers, structs (`RstpdNotification`, `RstpdTabBounds`, `RstpdCompareOptionsC`, `RstpdFontC`, `RstpdPaletteC`), and functions.
- `src/cocoa_bridge.mm` — Objective-C++ ARC implementation of all AppKit views, controllers, delegates, menus, dialogs, appearance tracking, and test hooks.
- `src/cocoa.rs` — Safe Rust wrapper types (`AppHandle`, `Window`, `TabBar`, `SearchBarView`, `ResultPanelView`, `JsonTreeView`, `MapOverlayView`, `ComparePaneView`, `DialogResponse`, etc.) with RAII cleanup.
- `assets/macos/Info.plist` — macOS app bundle manifest template (`__VERSION__` placeholder replaced by packaging script).
- `scripts/package-macos.sh` — Universal (`arm64` + `x86_64`) build, `.icns` + HiDPI Scintilla cursor `.tiff` generation, `.app` bundle assembly, ad-hoc `codesign`, `.zip` + `.sha256` output.

**Modified files:**
- `Cargo.toml` — remove `gtk` and `pkg-config`, update description.
- `build.rs` — target macOS, compile Scintilla core (`.cxx`), Scintilla Cocoa + bridges (`.mm` with `-fobjc-arc`), Lexilla (`.cxx`), link Apple frameworks.
- `src/lib.rs` — expose `pub(crate) mod cocoa;`.
- `src/core.rs` — `EditorFont::default()` returns `"Menlo"` (1100 hundredths = 11 pt) on macOS.
- `src/editor.rs` — replace `gtk::Widget` / `glib` with retained opaque `ScintillaView` pointer via `native_bridge.mm`, preserving public API.
- `src/toolbar.rs` — replace `gtk::Toolbar` with SF Symbol `Button` definitions and Cocoa `NSToolbar` creation via `crate::cocoa`.
- `src/session.rs` — port `#[cfg(target_os = "linux")]` to macOS (`macos_default_directory` → `~/Library/Application Support/rstpd`, `macos_publish_new_file` → `libc::renamex_np(..., libc::RENAME_EXCL)`), update lock error wording and tests.
- `src/instance.rs` — replace Linux abstract socket + `SO_PEERCRED` with private filesystem Unix domain socket + `libc::getpeereid` + stale-socket cleanup + `(dev, ino)`-checked `Drop`.
- `src/ui.rs` — replace GTK3 widgets/dialogs/signals/loop with `crate::cocoa` wrappers, macOS menu bar & shortcut table, `ScintillaCocoa` raw-path + `file://` drop parsing, and `application:openURLs:` launch handling.
- `src/ui/tests.rs` — port test harness (`pump`, dialog responders, tab-strip mouse/context-menu helpers, visible tab bounds) to `crate::cocoa` while keeping all workflow assertions.
- `tests/native_editor.rs`, `tests/toolbar_icons.rs`, `tests/symbols_and_counts.rs`, `tests/syntax_highlighting.rs`, `tests/instance_launch.rs`, `tests/recovery_cli.rs`, `tests/parity_contract.rs` — update GTK init/window harness and Linux path/env assumptions to macOS AppKit and `HOME/Library/Application Support/rstpd`.
- `scripts/bootstrap.sh`, `scripts/build.sh` — macOS `shasum -a 256` support, remove Xvfb logic.
- `.github/workflows/ci.yml`, `.github/workflows/release.yml` — migrate runners to `macos-15`, add Universal build & `.app`/`.zip` packaging.
- `README.md`, `THIRD_PARTY_NOTICES.txt` — update documentation, macOS shortcuts, recovery path (`~/Library/Application Support/rstpd`), build instructions, and Scintilla Cocoa / Apple framework notices.

---

## 4. Implementation Steps

Execute steps strictly in order; each step leaves the repository in a clean, verifiable milestone.

### Step 1: Update `scripts/bootstrap.sh` for macOS Compatibility
- **File:** `scripts/bootstrap.sh`
- **Why:** macOS does not ship GNU `sha256sum` by default; it ships `shasum`.
- **Changes:**
  1. Replace the `sha256sum` tool check with a check that accepts either `shasum` or `sha256sum`, plus `unzip`:
     ```bash
     if command -v shasum >/dev/null 2>&1; then
         verify_sha256() { shasum -a 256 -c; }
     elif command -v sha256sum >/dev/null 2>&1; then
         verify_sha256() { sha256sum --check; }
     else
         printf 'Missing bootstrap dependency: shasum or sha256sum\n' >&2
         exit 1
     fi
     ```
  2. Replace `sha256sum --check <<'CHECKSUMS'` with `verify_sha256 <<'CHECKSUMS'`.
  3. Keep the exact pinned SHA-256 hashes and `.rstpd-source-hash` stamp logic unchanged.

### Step 2: Update `Cargo.toml` and `src/core.rs` Defaults
- **Files:** `Cargo.toml`, `src/core.rs`, `src/lib.rs`
- **Changes:**
  1. In `Cargo.toml`:
     - Set `description = "A small, native macOS Cocoa text editor without plugins"`.
     - Remove `gtk = { version = "0.18", features = ["v3_24"] }` from `[dependencies]`.
     - Remove `pkg-config = "0.3"` from `[build-dependencies]`.
     - Regenerate `Cargo.lock` later via `cargo update --workspace` (or `cargo check`) once `build.rs` and sources compile.
  2. In `src/core.rs`:
     - Update `EditorFont::default()` to select `"Menlo"` when `cfg!(target_os = "macos")`, `"Consolas"` on Windows, and `"Monospace"` otherwise (keeping `size_hundredths: 1100`).
     - Verify `core::tests` still pass (tests constructing explicit `"Monospace"` font names validate string rules only and remain valid).
  3. In `src/lib.rs`:
     - Add `pub(crate) mod cocoa;` (the module file is created in Step 7).

### Step 3: Port `src/session.rs` to macOS Atomic Persistence & Locking
- **File:** `src/session.rs`
- **Why:** Replace Linux-only `target_os = "linux"` gates, XDG directory resolution, and `SYS_renameat2` with native macOS equivalents preserving every security invariant.
- **Changes:**
  1. Replace every `#[cfg(target_os = "linux")]` with `#[cfg(target_os = "macos")]` (and remove dead `#[cfg(windows)]` / `#[cfg(not(target_os = "linux"))]` fallback branches inside `atomic_write_impl` and `quarantine` so macOS always enforces full atomic/ownership/permission guarantees).
  2. Replace `linux_default_directory` and `linux_directory_from_paths` with:
     - `pub fn macos_default_directory() -> Result<PathBuf>` reading `std::env::var_os("HOME")` and calling `macos_directory_from_home(home.as_deref().map(Path::new))`.
     - `fn macos_directory_from_home(home: Option<&Path>) -> Result<PathBuf>`: requires `home` to be `Some(p)` where `p.is_absolute()`, returning `Ok(p.join("Library/Application Support/rstpd"))`, otherwise `Err("Recovery requires an absolute HOME directory.".into())`.
  3. Rename internal helpers `same_linux_file` → `same_unix_file`, `unchanged_linux_file` → `unchanged_unix_file`, `linux_save_destination` → `macos_save_destination`, `linux_verify_destination` → `macos_verify_destination`.
     - **Important macOS edge case in `create_private_directories`:** Do **not** `chmod 0o700` pre-existing macOS system directories such as `~/Library` or `~/Library/Application Support`. The existing recursive logic in `create_private_directories` already returns `Ok(())` immediately if `fs::metadata(directory)` succeeds and `is_dir()`, and only applies `0o700` to newly created leaf directories (`.../rstpd` or custom `--session-dir`). Verify this behavior is preserved.
     - **Important macOS edge case in `try_lock_directory`:** Update error message `"Another rstpd-gtk session..."` → `"Another rstpd session..."`. Keep `fs::File::try_lock()` (backed by `flock`), `0o600` lock file creation, `nlink() == 1`, owner check, `sync_all()` on both lock file and parent directory.
  4. Replace `linux_publish_new_file` with `macos_publish_new_file(staging: &Path, destination: &Path) -> std::io::Result<()>`:
     ```rust
     fn macos_publish_new_file(staging: &Path, destination: &Path) -> std::io::Result<()> {
         use std::{ffi::CString, os::unix::ffi::OsStrExt};

         let staging = CString::new(staging.as_os_str().as_bytes())
             .map_err(|error| std::io::Error::new(std::io::ErrorKind::InvalidInput, error))?;
         let destination = CString::new(destination.as_os_str().as_bytes())
             .map_err(|error| std::io::Error::new(std::io::ErrorKind::InvalidInput, error))?;
         // RENAME_EXCL atomically publishes without overwriting any existing file, symlink, or dir.
         let result = unsafe {
             libc::renamex_np(staging.as_ptr(), destination.as_ptr(), libc::RENAME_EXCL)
         };
         if result == 0 {
             Ok(())
         } else {
             Err(std::io::Error::last_os_error())
         }
     }
     ```
     - Update the error message in `atomic_write_impl` from `renameat2(RENAME_NOREPLACE)` to `renamex_np(RENAME_EXCL)`.
  5. Update `mod linux` tests in `src/session.rs` to `#[cfg(target_os = "macos")] mod macos`:
     - Update `run_lock_probe` test path to `"session::tests::macos::lock_probe"` and env var names to `RSTPD_TEST_LOCK_DIRECTORY` / `RSTPD_TEST_LOCK_EXPECTED` and error string `"Another rstpd session"`.
     - Replace `default_paths_require_absolute_roots_and_follow_xdg_precedence` with `default_paths_require_absolute_home_and_use_application_support` testing `None`, `""`, `"relative/home"` (all `Err`) and `"/Users/editor"` → `"/Users/editor/Library/Application Support/rstpd"`.
     - Replace `new_file_publication_preserves_non_utf8_paths` with `new_file_publication_preserves_unicode_and_spaces` testing multi-byte UTF-8 (e.g., `"document-日本語 café.txt"`), since APFS enforces valid UTF-8 paths at the VFS layer.

### Step 4: Port `src/instance.rs` to Private Filesystem Unix Domain Socket + `getpeereid`
- **File:** `src/instance.rs`
- **Why:** macOS has neither Linux abstract Unix sockets (`SocketAddrExt::from_abstract_name`) nor `SO_PEERCRED` (`libc::ucred`). Additionally, macOS enforces `sizeof(sockaddr_un.sun_path) == 104` bytes.
- **Changes:**
  1. Replace `address(directory: &Path) -> Result<SocketAddr>` with `socket_path(directory: &Path) -> Result<PathBuf>`:
     - Compute `key = launch::session_key(directory)?` (16 hex chars).
     - Compute `uid = unsafe { libc::geteuid() }`.
     - Candidate 1: `std::env::temp_dir().join(format!("rstpd.{uid}.{key}.sock"))`. Validate its parent directory exists, is owned by `uid`, is not group/other writable (`mode & 0o022 == 0`), and the full path byte length is `<= 100` bytes (strictly under macOS 104-byte `sun_path` limit).
     - Candidate 2 (if `$TMPDIR` is too long or unset/world-writable): create (or verify existing) private directory `/tmp/rstpd-{uid}` with `0o700` permissions, verify `symlink_metadata` is a real directory owned by `uid` with `mode & 0o077 == 0`, and use `/tmp/rstpd-{uid}/{key}.sock` (always `< 55` bytes).
  2. Replace `check_peer(stream: &UnixStream) -> Result<()>` using `libc::getpeereid`:
     ```rust
     fn check_peer(stream: &UnixStream) -> Result<()> {
         let mut euid: libc::uid_t = 0;
         let mut egid: libc::gid_t = 0;
         if unsafe { libc::getpeereid(stream.as_raw_fd(), &mut euid, &mut egid) } != 0 {
             return Err(format!(
                 "Could not verify the file launch peer: {}",
                 std::io::Error::last_os_error()
             ));
         }
         if euid != unsafe { libc::geteuid() } {
             return Err("File launches must come from the same user.".into());
         }
         Ok(())
     }
     ```
  3. Update `Server` struct to store `path: PathBuf` and `identity: (u64, u64)` (`(dev, ino)`):
     - In `Server::new(directory: &Path)` (always called only AFTER `SessionLock` is acquired):
       - Resolve `path = socket_path(directory)?`.
       - If `fs::symlink_metadata(&path)` succeeds: verify it is a Unix socket (`metadata.file_type().is_socket()`, NOT a symlink or regular file) and `metadata.uid() == unsafe { libc::geteuid() }`; then `fs::remove_file(&path)` to clear a stale socket from a prior crash. If it's not a user-owned socket, return an explicit error without deleting it.
       - Bind `UnixListener::bind(&path)`.
       - Immediately `fs::set_permissions(&path, fs::Permissions::from_mode(0o600))`.
       - Record `meta = fs::symlink_metadata(&path)?` → `identity = (meta.dev(), meta.ino())`.
       - Set nonblocking.
     - Implement `Drop for Server`: inspect `fs::symlink_metadata(&self.path)`; only if it is still a socket with `(meta.dev(), meta.ino()) == self.identity`, call `let _ = fs::remove_file(&self.path);`.
  4. Update `forward(directory: &Path, request: &Request)`:
     - Resolve `path = socket_path(directory)?`.
     - Connect via `UnixStream::connect(&path)` with the same 10-second retry loop on `ConnectionRefused | NotFound`.
     - Keep `check_peer(&stream)?`, 5-second timeouts, 4-byte LE frame length + payload, and 1-byte `[1]` ack unchanged.
  5. Keep existing unit tests (`partial_requests_do_not_block_and_complete_only_after_the_full_frame`, `oversized_and_expired_requests_are_rejected_without_blocking`) and add tests for:
     - `socket_path_stays_under_macos_sun_path_limit_for_deep_session_directories`
     - `server_replaces_stale_socket_and_cleans_up_on_drop`
     - `server_refuses_to_remove_regular_file_at_socket_path`

### Step 5: Rewrite `build.rs` for Static Scintilla Cocoa + Lexilla + Bridges
- **File:** `build.rs`
- **Dependencies:** Requires `src/native_bridge.mm` (Step 6) and `src/cocoa_bridge.mm` (Step 7) to exist before running `cargo build`.
- **Changes:**
  1. Guard target OS:
     ```rust
     if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("macos") {
         panic!("This rstpd port requires macOS and AppKit/Cocoa.");
     }
     ```
  2. Determine deployment target: read `env::var("MACOSX_DEPLOYMENT_TARGET").unwrap_or_else(|_| "12.0".into())`.
  3. Keep `language_data()` and `Scintilla.h`/`Scintilla.iface` → `OUT_DIR/scintilla.rs` generation completely unchanged.
  4. Remove all `pkg_config` calls and `scintilla_marshal` C build.
  5. Build **four** static archives with `cc::Build`:
     - **`scintilla_core`** (pure C++17 `.cxx` files in `vendor/scintilla/src`):
       - `.cpp(true).std("c++17").pic(true).warnings(false)`
       - `.flag(&format!("-mmacosx-version-min={deployment_target}"))`
       - `.define("NDEBUG", None).define("NO_CXX11_REGEX", None)`
       - **Do NOT define `GTK`** (`Platform.h` automatically sets `PLAT_MACOSX = 1` when `__APPLE__` is defined and `GTK` is not).
       - `.include("vendor/scintilla/include").include("vendor/scintilla/src")`
       - `sources(&mut sci_core, "vendor/scintilla/src")`
     - **`scintilla_cocoa`** (Objective-C++17 ARC `.mm` files in `vendor/scintilla/cocoa`):
       - `.cpp(true).std("c++17").pic(true).warnings(false)`
       - `.flag("-x").flag("objective-c++").flag("-fobjc-arc")`
       - `.flag(&format!("-mmacosx-version-min={deployment_target}"))`
       - `.define("NDEBUG", None).define("NO_CXX11_REGEX", None)`
       - `.include("vendor/scintilla/include").include("vendor/scintilla/src").include("vendor/scintilla/cocoa")`
       - Explicit files (matching `Scintilla.xcodeproj`):
         - `vendor/scintilla/cocoa/InfoBar.mm`
         - `vendor/scintilla/cocoa/PlatCocoa.mm`
         - `vendor/scintilla/cocoa/ScintillaCocoa.mm`
         - `vendor/scintilla/cocoa/ScintillaView.mm`
     - **`rstpd_cocoa_bridge`** (Objective-C++17 ARC bridges):
       - Same Objective-C++17 + `-fobjc-arc` + `-mmacosx-version-min` flags.
       - `.include("src").include("vendor/scintilla/include").include("vendor/scintilla/src").include("vendor/scintilla/cocoa")`
       - `.file("src/native_bridge.mm").file("src/cocoa_bridge.mm")`
     - **`lexilla`** (unchanged from current `build.rs`, plus `.flag(&format!("-mmacosx-version-min={deployment_target}"))`).
  6. Emit link directives in order (after archives):
     ```rust
     for framework in [
         "Cocoa",
         "QuartzCore",
         "CoreText",
         "CoreGraphics",
         "UniformTypeIdentifiers",
     ] {
         println!("cargo:rustc-link-lib=framework={framework}");
     }
     ```
  7. Emit `cargo:rerun-if-changed` for `src/native_bridge.mm`, `src/cocoa_bridge.h`, `src/cocoa_bridge.mm`, `vendor/scintilla/cocoa`, and `cargo:rerun-if-env-changed=MACOSX_DEPLOYMENT_TARGET`.

### Step 6: Implement `src/native_bridge.mm` and Port `src/editor.rs`
- **Files:** Delete `src/native_bridge.cxx`; create `src/native_bridge.mm`; update `src/editor.rs`.
- **Changes in `src/native_bridge.mm`:**
  1. Define the C-ABI notification payload struct matching `NativeNotification` in `src/editor.rs`:
     ```cpp
     struct RstpdNotification {
         uint32_t code;
         intptr_t position;
         int32_t ch;
         int32_t modification;
         int32_t updated;
         int32_t x;
         int32_t y;
         const char *text;
         size_t text_length;
     };
     typedef void (*RstpdNotifyFn)(void *user_data, const RstpdNotification *notification);
     typedef void (*RstpdDropFn)(void *user_data);
     ```
  2. Define an Objective-C helper class `RstpdScintillaObserver : NSObject <ScintillaNotificationProtocol>` holding `RstpdNotifyFn callback`, `void *userData`, `RstpdDropFn dropData`, `size_t textLimit`, and `BOOL destroyed`:
     - In `- (void)notification:(SCNotification *)source`: if `destroyed || !callback`, return; populate `RstpdNotification` identically to the old `rstpd_copy_notification` (for `SCN_URIDROPPED && source->text`, set `text = source->text` and `text_length = strnlen(source->text, textLimit)`); invoke `callback(userData, &dest)`.
     - In `- (void)clearCallback`: if `dropData && userData`, call `dropData(userData)`; set `callback = nullptr; userData = nullptr; dropData = nullptr;`.
     - In `- (void)dealloc`: call `[self clearCallback]`.
     - Associate the observer with the `ScintillaView` via `objc_setAssociatedObject` (`OBJC_ASSOCIATION_RETAIN_NONATOMIC`) and set `view.delegate = observer` (since `ScintillaView.delegate` is `unsafe_unretained`, clear `view.delegate = nil` in `clearCallback` / `rstpd_scintilla_destroy` BEFORE releasing).
  3. Implement C-ABI functions:
     - `bool rstpd_is_main_thread(void)` → `[NSThread isMainThread]`.
     - `void *rstpd_scintilla_new(void)` → requires main thread; allocates `[[ScintillaView alloc] initWithFrame:NSMakeRect(0, 0, 100, 100)]`, attaches `RstpdScintillaObserver`, returns `(__bridge_retained void *)view`.
     - `void *rstpd_scintilla_retain(void *view)` → `(__bridge_retained void *)(__bridge ScintillaView *)view`.
     - `void rstpd_scintilla_release(void *view)` → `CFRelease(view)`.
     - `void rstpd_scintilla_destroy(void *view)` → clears observer callback & `view.delegate = nil`, marks observer destroyed, removes `view` from superview, calls `[[view content] unregisterDraggedTypes]`.
     - `intptr_t rstpd_scintilla_send_message(void *view, uint32_t message, uintptr_t w_param, intptr_t l_param)` → `[(__bridge ScintillaView *)view message:message wParam:w_param lParam:l_param]`.
     - `void rstpd_scintilla_set_notify(void *view, RstpdNotifyFn cb, void *user_data, RstpdDropFn drop_data, size_t text_limit)` → installs callback on the view's observer (dropping any previous callback).
     - `void rstpd_scintilla_focus(void *view)` → `[view.window makeFirstResponder:[view content]]`.
     - `bool rstpd_scintilla_has_focus(void *view)` → checks `NSResponder *r = view.window.firstResponder; return r == view || r == [view content];`.
     - `void rstpd_scintilla_set_drag_enabled(void *view, bool enabled)` → when `false`, calls `[[view content] unregisterDraggedTypes]` and `[view unregisterDraggedTypes]`.
     - `void rstpd_scintilla_set_can_focus(void *view, bool enabled)` → sets `refusesFirstResponder` / disables editable focus on map view (for map, `SCI_SETREADONLY` + overlay absorbs clicks).
     - `void rstpd_document_release(void *document)` → `static_cast<Scintilla::IDocumentEditable *>(document)->Release();`.
     - `void rstpd_test_emit_uri_notification(void *view, const char *text)` → constructs stack `SCNotification` with `code = SCN_URIDROPPED` and `text = text`, and calls `[observer notification:&notification]`.
- **Changes in `src/editor.rs`:**
  1. Remove `use gtk::...` imports.
  2. Replace `Editor` internals with:
     ```rust
     struct Inner {
         raw: NonNull<c_void>,
         alive: Cell<bool>,
     }
     impl Drop for Inner {
         fn drop(&mut self) {
             unsafe {
                 if self.alive.get() {
                     rstpd_scintilla_destroy(self.raw.as_ptr());
                     self.alive.set(false);
                 }
                 rstpd_scintilla_release(self.raw.as_ptr());
             }
         }
     }
     #[derive(Clone)]
     pub struct Editor {
         inner: Rc<Inner>,
     }
     ```
     - Expose `pub(crate) fn raw_view(&self) -> *mut c_void`, `pub fn mark_destroyed(&self)` (called when its owning window closes so `assert_alive()` panics after window destroy), `pub fn has_focus(&self) -> bool`, `pub fn set_drag_enabled(&self, enabled: bool)`, and `pub fn is_alive(&self) -> bool`.
  3. In `Editor::new()`:
     - Require `crate::cocoa::is_initialized()` (true once `cocoa::init()` has initialized `NSApplication` on the main thread; returns `Err("Initialize AppKit on the UI thread before creating an editor.".into())` beforehand).
     - Keep every Scintilla initialization message (`SCI_SETCODEPAGE = 65001`, `SCI_SETRECTANGULARSELECTIONMODIFIER = 4`, margins, markers, etc.) identical.
  4. In `Editor::connect_notify`:
     - Box the closure `Box<dyn Fn(Notification)>` into `*mut c_void`, pass trampoline `extern "C" fn notify_trampoline(...)` and destructor `extern "C" fn drop_trampoline(...)` to `rstpd_scintilla_set_notify`.
     - Validate `SCN_URIDROPPED` text (`!null`, `<= MAX_DOCUMENT_BYTES`, valid UTF-8) identically; on invalid URI payload, log via `eprintln!("rstpd: ...")` and return without invoking the handler.
  5. Update `transform_selections` error message from `"Select text first. Alt+drag makes a rectangular selection."` to `"Select text first. Option+drag makes a rectangular selection."`.
  6. Keep all other `Editor` methods unchanged in signature and behavior.

### Step 7: Implement `src/cocoa_bridge.h`, `src/cocoa_bridge.mm`, and `src/cocoa.rs`
- **Files:** Create `src/cocoa_bridge.h`, `src/cocoa_bridge.mm`, `src/cocoa.rs`.
- **Purpose:** Provide the complete, self-contained native AppKit UI host with narrow C-ABI bindings and safe Rust wrappers.

#### Detailed Components in `src/cocoa_bridge.h` / `src/cocoa_bridge.mm`:
1. **Application Lifecycle & Event Dispatch:**
   - `bool rstpd_app_init(bool headless_test_mode)`:
     - Asserts main thread.
     - Calls `[NSApplication sharedApplication]`.
     - Sets activation policy: `NSApplicationActivationPolicyRegular` in normal runs, `NSApplicationActivationPolicyAccessory` in test mode so `cargo test` does not steal desktop focus or bounce a Dock icon.
     - Installs `RstpdAppDelegate : NSObject <NSApplicationDelegate>`:
       - `- (void)application:(NSApplication *)sender openURLs:(NSArray<NSURL *> *)urls`: collects local `file://` URLs (`url.isFileURL`), passes UTF-8 POSIX paths to registered Rust callback (or buffers in `pendingOpenPaths` until `rstpd_app_set_open_files_cb` is called, then flushes immediately).
       - `- (NSApplicationTerminateReply)applicationShouldTerminate:(NSApplication *)sender`: calls registered close callback (`Event::Close`) and returns `NSTerminateCancel` so Rust flushes recovery and calls `rstpd_app_stop()` when safe.
       - `- (BOOL)applicationShouldHandleReopen:(NSApplication *)sender hasVisibleWindows:(BOOL)flag`: brings main window to front (`[window makeKeyAndOrderFront:nil]`).
     - Installs KVO observer on `NSApp` for keyPath `"effectiveAppearance"` → invokes registered theme-change callback (`Event::Theme`).
     - Calls `[NSApp finishLaunching]` in test mode (and before starting the run loop in normal mode).
   - `void rstpd_app_run(uint32_t interval_ms, RstpdVoidFn tick_cb)` — schedules repeating `NSTimer` on `NSRunLoopCommonModes` every `interval_ms` (16 ms) and calls `[NSApp run]`.
   - `void rstpd_app_stop(void)` — invalidates timer, calls `[NSApp stop:nil]`, posts a synthetic `NSEventTypeApplicationDefined` event so `[NSApp run]` exits immediately on the next tick.
   - `void rstpd_app_pump_events(uint32_t max_iterations)` — drains pending `NSApp` events non-blockingly (`nextEventMatchingMask:NSEventMaskAny untilDate:[NSDate distantPast] inMode:NSDefaultRunLoopMode dequeue:YES`) for deterministic `pump()` in tests.
   - `bool rstpd_app_is_dark_system_appearance(void)` — evaluates `[NSApp.effectiveAppearance bestMatchFromAppearancesWithNames:@[NSAppearanceNameAqua, NSAppearanceNameDarkAqua]] == NSAppearanceNameDarkAqua`.
   - `void rstpd_window_set_appearance(void *window, int32_t mode)` — `0` = system (`nil`), `1` = light (`NSAppearanceNameAqua`), `2` = dark (`NSAppearanceNameDarkAqua`).
   - `RstpdPaletteC rstpd_window_resolve_palette(void *window, bool dark)` — executes `[appearance performAsCurrentDrawingAppearance:^{ ... }]` to read `textBackgroundColor`, `windowBackgroundColor`, `textColor`, `secondaryLabelColor`, `separatorColor`, `controlAccentColor`, `selectedTextBackgroundColor` converted to `sRGBColorSpace` and returns packed `0x00BBGGRR` `u32` values matching `editor::rgb(r, g, b)`.

2. **Main Window & Global Keyboard Monitor:**
   - `void *rstpd_window_new(const char *title, int32_t width, int32_t height, int32_t min_width, int32_t min_height, RstpdVoidFn on_close, RstpdKeyFn on_key)`:
     - Creates `NSWindow` with `NSWindowStyleMaskTitled | NSWindowStyleMaskClosable | NSWindowStyleMaskMiniaturizable | NSWindowStyleMaskResizable`.
     - Delegate implements `windowShouldClose:` → calls `on_close()` and returns `NO` (Rust destroys window after flushing recovery).
     - Registers `NSEvent addLocalMonitorForEventsMatchingMask:NSEventMaskKeyDown` scoped to this window (removed when window is destroyed) that passes `(keyCode, modifiers, charsIgnoringModifiers, is_in_text_input)` to `on_key`. If `on_key` returns `true` (handled), monitor returns `nil` to consume the event; otherwise returns `event` so AppKit / `ScintillaView` / `NSTextField` handle it normally.
   - `void rstpd_window_set_title(void *window, const char *title)`
   - `void rstpd_window_show(void *window)` / `void rstpd_window_present(void *window)` (`[window deminiaturize:nil]; [NSApp activateIgnoringOtherApps:YES]; [window makeKeyAndOrderFront:nil];`)
   - `void rstpd_window_hide(void *window)` / `void rstpd_window_destroy(void *window)` (removes key monitor, clears delegate, closes window, releases).
   - `void rstpd_window_register_file_drop(void *window, RstpdStrFn on_drop)` — registers `NSPasteboardTypeFileURL` on the window's content view for drops outside the editor widgets (e.g., tab bar or status bar), verifying `url.isFileURL` and forwarding paths to `on_drop`.

3. **Native macOS Menu Bar (`NSMenu`):**
   - `void *rstpd_menu_new(const char *title)`
   - `void *rstpd_menu_add_item(void *menu, const char *title, uint32_t command_id, const char *key_equiv, uint32_t mod_mask, bool checkable, RstpdCmdFn on_cmd)`
     - Sets `item.tag = command_id`, `item.keyEquivalent`, `item.keyEquivalentModifierMask`, target/action invoking `on_cmd(command_id)` (no-op if `checkable` programmatic state update is in progress).
     - Returns opaque `NSMenuItem*` so `CheckMenuItem` state can be updated via `rstpd_menu_item_set_checked(void *item, bool checked)` (`NSControlStateValueOn`/`Off`).
   - `void rstpd_menu_add_separator(void *menu)`
   - `void rstpd_menu_add_submenu(void *parent, const char *title, void *submenu)`
   - `void rstpd_app_set_main_menu(void *menubar)` — installs on `[NSApp setMainMenu:menubar]`.

4. **Native Window Toolbar (`NSToolbar` with SF Symbols):**
   - `struct RstpdToolbarButtonC { uint32_t command; const char *name; const char *tooltip; const char *sf_symbol; };`
   - `void *rstpd_toolbar_attach(void *window, const RstpdToolbarButtonC *buttons, size_t count, RstpdCmdFn on_cmd)`:
     - Creates `NSToolbar` (`displayMode = NSToolbarDisplayModeIconOnly`), sets `window.toolbarStyle = NSWindowToolbarStyleUnifiedCompact`.
     - For each button, builds an `NSToolbarItem` with `label = name`, `paletteLabel = name`, `toolTip = tooltip`, `image = [NSImage imageWithSystemSymbolName:sf_symbol accessibilityDescription:name]`.
     - Exposes inspection helpers (`rstpd_toolbar_item_count`, `rstpd_toolbar_item_info`, `rstpd_toolbar_trigger_item`) for `tests/toolbar_icons.rs`.

5. **Custom Dual-Pane Tab Strip (`RstpdTabBarView : NSView`):**
   - Uses `isFlipped = YES`, height `28pt`, native `windowBackgroundColor` / `controlBackgroundColor` / `separatorColor` drawing so it adapts automatically to Aqua & Dark Aqua.
   - Retains an ordered array of `RstpdTabItemView` instances keyed by `uint64_t doc_id`:
     - Each tab displays a truncated title `NSTextField` (up to ~180pt) and an inline close `NSButton` using SF Symbol `"xmark"` (`accessibilityLabel = "Close tab"`, `toolTip = "Close tab"`).
     - Clicking selects (`on_select(pane, id)`).
     - Clicking `×` closes (`on_close(pane, id)`).
     - Dragging horizontally past a 6pt threshold reorders visually and on mouse-up calls `on_move(pane, id, target_index)` (Rust `App::move_tab` validates pinned boundary via `crate::tabs::move_target`).
     - Right-click (`menuForEvent:`) constructs and pops an `NSMenu` with `Pin tab`/`Unpin tab`, `Move tab left`, `Move tab right`, `Open in split view`, `Compare with current view` (disabled when `current_id == id`), `Clone to other pane`.
     - Trailing empty region (always at least `48pt` wide) handles double-click (`event.clickCount == 2`) → `on_new(pane)`.
   - Overflow handling:
     - Tracks `CGFloat scrollOffset`.
     - When total tab width > `bounds.width - 48.0`, displays left (`chevron.left`) and right (`chevron.right`) overflow scroll buttons on the edges of the tab viewport.
     - When `rstpd_tab_bar_select(bar, doc_id)` is called and the tab is newly added or scrolled out of view, adjusts `scrollOffset` so the selected tab sits at the right edge of the viewport with as many consecutive preceding tabs visible to its left as fit.
     - Updating a tab's title/dirty marker or pinned state updates the existing `RstpdTabItemView` in place without resetting `scrollOffset`.
     - Resizing (`resizeSubviewsWithOldSize:`) clamps `scrollOffset` so the viewport stays filled without dead space on the right.
   - Test helpers: `rstpd_tab_bar_visible_bounds(bar, out_bounds, max_count)`, `rstpd_tab_bar_simulate_double_click_empty(bar)`, `rstpd_tab_bar_context_menu_items(bar, doc_id, ...)` / `rstpd_tab_bar_invoke_context_action(bar, doc_id, action)`.

6. **Workspace Layout (`NSSplitView`, `RstpdCompareContainerView`, `RstpdMapOverlayView`, `SearchBar`, `ResultPanel`, `NSOutlineView`, Status Bar):**
   - Root content view (flipped vertical layout):
     1. Collapsible `SearchBar` view (hidden by default; contains Find/Replace `NSTextField`s with `32768` length guard via `NSFormatter`, Mode `NSPopUpButton`, `Match case` & `Whole word` `NSButton` checkboxes, `Previous`/`Next`/`Close`/`Replace`/`Replace all`/`Find all: current document`/`Find all: all open documents` buttons, and collapsible `FolderControls` subview with `Folder`/`File filters` `NSTextField`s, `Choose folder...`/`Find in files` buttons, `Include subfolders`/`Include hidden files` checkboxes).
     2. Vertical `NSSplitView` (`content`):
        - Top pane (`body`, horizontal layout):
          - Left collapsible `NSScrollView` + `NSOutlineView` (260pt width) for JSON tree (stores `(label, node_index)` tree nodes, expands/collapses by index, supports reading expanded/selected indices and `setEnabled:`).
          - Center horizontal `NSSplitView` (`split`) holding Pane 0 and Pane 1 (each is a vertical stack of `RstpdTabBarView` + `RstpdCompareContainerView` wrapping `ScintillaView`). `RstpdCompareContainerView` insets the `ScintillaView` downward by `top_inset` (clamped to `height - 1` so minimum window height never grows) and forwards `scrollWheel:` over the inset area to `on_compare_scroll(pane, delta)`.
          - Right collapsible `RstpdMapOverlayView` (115pt width, `isFlipped = YES`) containing the 2pt `ScintillaView` with an invisible foreground hit-test view capturing left mouse down/drag (`y` from top → `on_map_click(y)`) and `scrollWheel:` → `on_map_scroll(delta)`.
        - Bottom collapsible `ResultPanel` (`minHeight = 120pt`): header bar (`NSTextField` status label + `Previous`/`Next`/`Cancel`/`Clear`/`Close` buttons) + read-only `ScintillaView` (drag disabled; `Return`/`Escape` handled via key monitor when results editor has focus).
     3. Bottom Status Bar (`24pt` height): non-editable `NSTextField` with `NSLineBreakByTruncatingTail` and `toolTip`.

7. **Native Dialogs & Clipboard:**
   - `int32_t rstpd_alert(void *parent, const char *text, int32_t kind, const char *const *buttons, size_t count)` — displays `NSAlert` (`kind`: 0=info, 1=warning, 2=error) and returns 0-based clicked button index (`-1` if cancelled). Supports an internal test response queue (`rstpd_test_push_alert_response`) so `src/ui/tests.rs` fails immediately on unexpected dialogs.
   - `char *rstpd_file_dialog(void *parent, int32_t mode, const char *title, const char *initial_dir, const char *initial_name)` — `mode`: `0` = Open (`NSOpenPanel`), `1` = Save (`NSSavePanel`), `2` = Select Folder (`NSOpenPanel` with `canChooseDirectories = YES, canChooseFiles = NO`). Returns `strdup`'d UTF-8 path (freed via `rstpd_string_free`) or `NULL` on cancel.
   - `bool rstpd_font_dialog(void *parent, const RstpdFontC *initial, RstpdFontC *out)` — opens a modal `NSWindow` ("Editor font") with a searchable/scrollable font family list from `[[NSFontManager sharedFontManager] availableFontFamilies]`, point-size `NSTextField` + `NSStepper` (`4.0`–`72.0` pt), live sample preview using `NSFont`, and `Cancel` / `OK` buttons. Supports a test override hook (`rstpd_test_set_font_dialog_response`) so `exercise_editor_font_selection` verifies initial font, applies selection, or cancels deterministically.
   - `bool rstpd_compare_options_dialog(void *parent, const RstpdCompareOptionsC *initial, RstpdCompareOptionsC *out)` — opens a modal `NSWindow` ("Compare options") with the 5 checkboxes + `Ignore regex matches` `NSTextField` (max 32768 chars) + `Cancel` / `Apply` buttons. Supports a test override hook (`rstpd_test_set_compare_dialog_response`).
   - `char *rstpd_clipboard_get_text(void)` — reads `[[NSPasteboard generalPasteboard] stringForType:NSPasteboardTypeString]`.

8. **Rust Wrapper Module (`src/cocoa.rs`):**
   - Wrap all `extern "C"` declarations from `src/cocoa_bridge.h` in safe Rust structs (`Window`, `Menu`, `MenuItem`, `TabBar`, `SearchBar`, `ResultPanel`, `JsonTree`, `MapOverlay`, `ComparePane`, `Toolbar`) with proper `Drop`, UTF-8 `CString` conversions (rejecting interior NULs), and `is_initialized()` flag.

### Step 8: Port `src/toolbar.rs` to Native `NSToolbar` + SF Symbols
- **File:** `src/toolbar.rs`
- **Changes:**
  1. Keep `pub struct Button` with fields `command: usize`, `name: &'static str`, `tooltip: &'static str`, `icon: &'static str` (holding Apple SF Symbol names).
  2. Replace `pub fn build(...) -> gtk::Toolbar` with `pub fn attach(window: &crate::cocoa::Window, buttons: &[Button], activate: impl Fn(usize) + 'static) -> crate::cocoa::Toolbar`.
  3. Update `TOOLS` in `src/ui.rs` to macOS SF Symbols and `Cmd+...` tooltips:
     - `New`: `"doc.badge.plus"`, `"New document (Cmd+N)"`
     - `Open`: `"folder"`, `"Open file (Cmd+O)"`
     - `Save`: `"square.and.arrow.down"`, `"Save document (Cmd+S)"`
     - `Find`: `"magnifyingglass"`, `"Find and replace (Cmd+F)"`
     - `Split`: `"rectangle.split.2x1"`, `"Toggle split view (Opt+Cmd+Right)"`
     - `Compare`: `"arrow.left.arrow.right"`, `"Compare active tab with next tab"`
     - `JSON tree`: `"list.bullet.indent"`, `"Toggle JSON tree (Opt+Cmd+T)"`
     - `Document map`: `"doc.plaintext"`, `"Toggle document map"`

### Step 9: Port `src/ui.rs` to `crate::cocoa` + macOS Shortcuts, Menus, Theme & File Drops
- **File:** `src/ui.rs`
- **Changes (preserving all portable `App` state, workers, and command logic):**
  1. Remove `use gtk::{gdk, gio, glib, prelude::*};` and replace GTK widget fields in `SearchBar`, `ResultPanel`, `App` with `crate::cocoa` handles.
  2. **Theme & Palette (`apply_theme`):**
     - Remove `gio::Settings` (`org.gnome.desktop.interface`) and `gtk-theme-name = "Adwaita"`.
     - Map `"system"` → `cocoa::is_dark_system_appearance()` + `window.set_appearance(Appearance::System)`, `"light"` → `false` + `Appearance::Light`, `"dark"` → `true` + `Appearance::Dark`.
     - Populate `self.palette` from `Palette::new(dark)` then overlay `self.window.resolve_palette(dark)` (reading native Aqua / Dark Aqua semantic `NSColor`s).
     - Rename menu items from `"Theme: Adwaita light"` / `"Theme: Adwaita dark"` to `"Theme: macOS light"` / `"Theme: macOS dark"`.
  3. **macOS Global Menu Bar (`make_menu`):**
     - Build the macOS app menu (`rstpd`) first (`About rstpd`, `Editor font...` `Cmd+,`, standard `Hide`/`Hide Others`/`Show All`, `Quit rstpd (keep session)` `Cmd+Q` → `EXIT`), followed by `File`, `Edit`, `Search`, `View`, `Tools`, `Language`, `Encoding`, `Help` (without GTK `_` mnemonic underscores).
     - Wire real macOS `keyEquivalent` + modifier masks on menu items (`Cmd+N`, `Cmd+O`, `Cmd+S`, `Shift+Cmd+S`, `Cmd+W`, `Cmd+Z`, `Shift+Cmd+Z`, `Cmd+X/C/V/A`, `Cmd+D`, `Shift+Cmd+L`, `Cmd+F`, `Opt+Cmd+F`, `Shift+Cmd+F`, `Cmd+G`, `Shift+Cmd+G`, `Opt+Cmd+Return`, `Shift+Cmd+Return`, `Opt+Cmd+R`, `Opt+Cmd+Right`, `Cmd+0`, `Opt+Cmd+J`, `Opt+Cmd+T`, `Cmd+U`, `Shift+Cmd+U`).
  4. **Local Key Handler (`keyboard`):**
     - Handle non-menu and special keys from the `NSEvent` key monitor:
       - `Ctrl+Shift+PageUp` → `TAB_LEFT`, `Ctrl+Shift+PageDown` → `TAB_RIGHT`
       - `Ctrl+Tab` / `Ctrl+Shift+Tab` → `Event::NextTab(shift)`
       - `F3` / `Shift+F3` → `FIND_NEXT` / `FIND_PREVIOUS`
       - `F4` / `Shift+F4` → `RESULTS_NEXT` / `RESULTS_PREVIOUS`
       - `F6` → `Event::OtherPane`
       - `F7` / `Shift+F7` → `DIFF_NEXT` / `DIFF_PREVIOUS`
       - `Ctrl+Space` → `COMPLETE`, `Ctrl+Shift+Space` → `PARAMETER_HINT`
       - `Escape` → `Event::Escape`
       - When `self.results.has_focus()`: bare `Return` / `KP_Enter` → `RESULTS_ACTIVATE`, `Escape` → `RESULTS_CLOSE`.
     - **Important guard:** When an `NSTextField` (Search Bar / Folder inputs) is first responder, let standard text-editing shortcuts (`Cmd+C/V/X/A/Z`, `Return` inside Find/Replace fields) pass through to AppKit instead of stealing them into Scintilla.
  5. **File Drops (`Event::Uris(text)`):**
     - Replace `gio::File::for_uri(uri)` with a pure-Rust helper `parse_dropped_paths(text: &str) -> Vec<Result<PathBuf>>`:
       - Split by lines (`\r\n` / `\n`), trim, skip empty lines and `#` comments.
       - If a line starts with `file://`: parse local `file://` URI (accept `file:///` and `file://localhost/`, reject non-local hosts, percent-decode UTF-8 bytes, reject NUL bytes).
       - Else if a line starts with `/` (raw POSIX path emitted by `ScintillaCocoa::PerformDragOperation`): accept directly as `PathBuf::from(line)`.
       - Else if a line contains `://` (e.g., `http://`, `https://`, `ftp://`): return `Err(format!("Only local file drops are supported: {line}"))`.
       - Else: reject as unsupported non-local drop.
  6. **About / Keyboard Help Text & `--help`:**
     - Update About text to describe native macOS AppKit + statically linked Scintilla + Lexilla, macOS shortcuts (`Option+drag`, `Cmd+click`, `Cmd+D` / `Shift+Cmd+L`, `Ctrl+Tab`, `F6`, `Ctrl+Space`, `Cmd+scroll`, `Opt+Cmd+J`, `Opt+Cmd+T`, `F7`/`Shift+F7`), and recovery path `~/Library/Application Support/rstpd`.
     - Update `--help` text to `"Native macOS AppKit editor. Quit the app to preserve unsaved tabs."`.
  7. **Startup & Event Loop (`run()`):**
     - Replace `gtk::init()` with `cocoa::init(false)?`.
     - Replace `session::linux_default_directory()?` with `session::macos_default_directory()?`.
     - Register `cocoa::set_open_files_handler` so Finder "Open With" / Dock drops (including files delivered during initial launch before `App::new_with_lock`) construct `LaunchRequest::new(paths, vec![], vec![])` and enqueue `Event::Launch(request)`.
     - Replace `glib::timeout_add_local(16ms, ...)` + `gtk::main()` with `cocoa::run(16, move || { ... })` polling `instance::Server`, draining up to 512 events per tick, running `app.tick()` every 250 ms, and calling `cocoa::stop()` when `app.exiting` becomes true.
  8. **Dialogs, Clipboard & Alerts:**
     - `show_error`: if `cocoa::is_initialized()`, show `NSAlert` (`Error`); otherwise `eprintln!`.
     - `dialog(save)` / `choose_search_folder`: call `cocoa::file_dialog(...)`.
     - `choose_editor_font`: call `cocoa::font_dialog(&self.window, &self.editor_font)`.
     - `choose_compare_options`: call `cocoa::compare_options_dialog(&self.window, &self.compare_options)`.
     - `compare_snapshot(clipboard = true)`: call `cocoa::clipboard_text()?`.

### Step 10: Port GUI & Integration Tests to macOS
- **Files:** `src/ui/tests.rs`, `tests/native_editor.rs`, `tests/toolbar_icons.rs`, `tests/symbols_and_counts.rs`, `tests/syntax_highlighting.rs`, `tests/instance_launch.rs`, `tests/recovery_cli.rs`, `tests/parity_contract.rs`.
- **Changes:**
  1. `tests/native_editor.rs`:
     - Expose minimal public test-host helpers in `rstpd::editor` (`pub fn init_app() -> Result<()>`, `pub struct HostWindow`, `pub fn pump_events()`) so integration tests create real `NSWindow` hosts without leaking Cocoa FFI details.
     - Replace `rstpd_test_emit_uri_notification(editor.widget().as_ptr(), ...)` with `editor.emit_test_uri_drop(bytes)`.
     - Update font assertions to use macOS-installed fonts (`"Helvetica"` / `"Times"` / `"Menlo"` instead of Linux Fontconfig aliases `"Sans"` / `"Serif"` / `"Monospace"`) so CoreText resolves real distinct font metrics.
  2. `tests/toolbar_icons.rs`:
     - Initialize Cocoa (`init_app()`), attach toolbar via `toolbar::attach(&window, &buttons, ...)`, verify SF Symbol names (`"doc.badge.plus"`, `"folder"`, `"square.and.arrow.down"`), non-nil resolved `NSImage`s, accessible labels, tooltips, and click callbacks.
  3. `tests/symbols_and_counts.rs` & `tests/syntax_highlighting.rs`:
     - Replace `gtk::init()` / `gtk::Window` with `editor::init_app()` / `editor::HostWindow`, pump AppKit events via `editor::pump_events()`, keep all assertions unchanged.
  4. `tests/instance_launch.rs`:
     - Change `#![cfg(target_os = "linux")]` to `#![cfg(target_os = "macos")]`.
     - Replace the second half's `XDG_STATE_HOME` default-workspace test with setting `HOME` to a temporary directory and asserting recovery appears at `$HOME/Library/Application Support/rstpd/session.lock` and `session.json`.
  5. `tests/recovery_cli.rs`:
     - Replace `.env("XDG_STATE_HOME", &fresh_state)` and `fresh_state.join("rstpd-gtk/session.json")` with `.env("HOME", &fresh_home)` and `fresh_home.join("Library/Application Support/rstpd/session.json")`.
  6. `tests/parity_contract.rs`:
     - Change `#[cfg(target_os = "linux")]` on `linux_recovery_symlinks_and_hard_links_remain_untouched` to `#[cfg(target_os = "macos")]` and rename to `macos_recovery_symlinks_and_hard_links_remain_untouched`.
  7. `src/ui/tests.rs`:
     - Port `pump()`, `respond_to_font_dialog()`, `respond_to_compare_options()`, `with_message_response()`, `tab_context_menu` / `activate_tab_context()`, `visible_tab_bounds()` to call the `crate::cocoa` test hooks.
     - Rename test function to `macos_workflows_preserve_editing_features_and_recovery`, update temp dir prefix to `"rstpd-macos-workflows-..."`, replace `"Sans"`/`"Monospace"` test font families with `"Helvetica"`/`"Menlo"`, and verify native Aqua/Dark Aqua contrast ratios.

### Step 11: Add macOS Bundle Assets & Packaging Scripts
- **Files:** Remove `assets/io.github.Sockolet.rstpd-gtk.desktop`, `assets/app.manifest`, `assets/app.rc`; create `assets/macos/Info.plist`, `scripts/package-macos.sh`; update `scripts/build.sh`.
- **Changes:**
  1. Create `assets/macos/Info.plist`:
     - `CFBundleIdentifier`: `io.github.Sockolet.rstpd`
     - `CFBundleName` / `CFBundleDisplayName` / `CFBundleExecutable`: `rstpd`
     - `CFBundleShortVersionString` / `CFBundleVersion`: `__VERSION__`
     - `CFBundlePackageType`: `APPL`
     - `CFBundleIconFile`: `rstpd`
     - `LSMinimumSystemVersion`: `12.0`
     - `NSHighResolutionCapable`: `<true/>`
     - `NSSupportsAutomaticGraphicsSwitching`: `<true/>`
     - `CFBundleDocumentTypes`: declare `Editor` role for `public.plain-text`, `public.source-code`, `public.text`, `public.json`, `public.xml`, `net.daringfireball.markdown`, and `public.data` (so macOS Finder "Open With" lists `rstpd` for text and source files).
  2. Update `scripts/build.sh`:
     - Run `./scripts/bootstrap.sh`, `cargo test --locked --tests`, and `cargo build --locked --release`.
     - Remove `DISPLAY`/`WAYLAND_DISPLAY`/`xvfb-run` logic.
     - Print `Built target/release/rstpd (native macOS AppKit binary; run ./scripts/package-macos.sh for a Universal .app bundle).`.
  3. Create `scripts/package-macos.sh` (`chmod +x`):
     - Require macOS host (`uname -s == Darwin`), `lipo`, `tiffutil`, `sips`, `iconutil`, `codesign`, `ditto`, `shasum`.
     - Run `./scripts/bootstrap.sh`.
     - Export `MACOSX_DEPLOYMENT_TARGET=12.0`.
     - Build both architectures:
       - `cargo build --locked --release --target aarch64-apple-darwin`
       - `cargo build --locked --release --target x86_64-apple-darwin`
     - Combine into Universal binary:
       - `lipo -create target/aarch64-apple-darwin/release/rstpd target/x86_64-apple-darwin/release/rstpd -output dist/rstpd.app/Contents/MacOS/rstpd`
     - Verify `lipo -info` reports both `x86_64` and `arm64`.
     - Render `Info.plist` substituting `__VERSION__` from `cargo metadata --locked --no-deps --format-version 1`.
     - Generate Scintilla HiDPI cursor TIFFs into `dist/rstpd.app/Contents/Resources/`:
       - `tiffutil -cathidpicheck vendor/scintilla/cocoa/res/mac_cursor_busy.png vendor/scintilla/cocoa/res/mac_cursor_busy@2x.png -out dist/rstpd.app/Contents/Resources/mac_cursor_busy.tiff`
       - `tiffutil -cathidpicheck vendor/scintilla/cocoa/res/mac_cursor_flipped.png vendor/scintilla/cocoa/res/mac_cursor_flipped@2x.png -out dist/rstpd.app/Contents/Resources/mac_cursor_flipped.tiff`
     - Generate `dist/rstpd.app/Contents/Resources/rstpd.icns` via `sips` + `iconutil` from `assets/macos/icon_1024.png` if present, otherwise from `assets/rstpd.ico`.
     - Copy `README.md`, `LICENSE`, `THIRD_PARTY_NOTICES.txt`, and `vendor/scintilla/License.txt` into `dist/${name}/` alongside `rstpd.app`.
     - Ad-hoc sign the bundle (mandatory on Apple Silicon so macOS does not kill the binary with `SIGKILL`):
       - `codesign --force --deep --sign - "dist/${name}/rstpd.app"`
       - Verify with `codesign --verify --deep --strict "dist/${name}/rstpd.app"`.
     - Verify dynamic library dependencies with `otool -L "dist/${name}/rstpd.app/Contents/MacOS/rstpd"` — fail the script if any non-`/System/Library/` / non-`/usr/lib/` dylib is linked.
     - Archive with `ditto -c -k --sequesterRsrc --keepParent "dist/${name}" "dist/${name}.zip"` and compute `shasum -a 256 "${name}.zip" > "${name}.zip.sha256"`.

### Step 12: Migrate CI & Release Workflows and Update Documentation
- **Files:** `.github/workflows/ci.yml`, `.github/workflows/release.yml`, `README.md`, `THIRD_PARTY_NOTICES.txt`.
- **Changes:**
  1. `.github/workflows/ci.yml`:
     - Runner: `runs-on: macos-15` (Apple Silicon with Xcode CLI tools preinstalled).
     - Remove `apt-get` / `xvfb-run`.
     - Install Rust stable with `clippy`, `rustfmt`, and add targets `aarch64-apple-darwin` and `x86_64-apple-darwin`.
     - Steps: `./scripts/bootstrap.sh`, `cargo fmt --check`, `cargo clippy --locked --all-targets -- -D warnings`, `cargo test --locked --tests`, `cargo test --locked --release --test fuzz_parsers`, `./scripts/package-macos.sh`.
     - On `workflow_dispatch`, upload `dist/*.zip` and `dist/*.sha256`.
  2. `.github/workflows/release.yml`:
     - Same `macos-15` verification pipeline (format, clippy, tests, fuzz guard, `./scripts/package-macos.sh`).
     - Publish `rstpd-${version}-macos-universal.zip` and `.sha256` to GitHub Releases.
  3. `README.md`:
     - Update title to `# rstpd for macOS`, architecture summary (AppKit/Cocoa + statically linked Scintilla Cocoa + Lexilla, zero external runtime dependencies), installation note for unsigned `.app` (`xattr -dr com.apple.quarantine rstpd.app` / right-click → Open), macOS keyboard table, recovery path (`~/Library/Application Support/rstpd`), `renamex_np(RENAME_EXCL)` persistence guarantees, and Xcode CLT / Rust build steps.
  4. `THIRD_PARTY_NOTICES.txt`:
     - Replace GTK3/GLib/LGPL notices with Apple AppKit/SF Symbols system framework notes and clarify that Scintilla Cocoa (`ScintillaView.h`/`.mm`, dual-licensed LGPL v2.1 / Scintilla license) is used under the Scintilla license.

---

## 5. Testing Plan

### Automated Unit & Integration Tests
| Test Target | File | What It Verifies |
|---|---|---|
| Core & parsers | `src/core.rs`, `src/comparison.rs`, `src/completion.rs`, `src/folder_search.rs`, `src/json_tools.rs`, `src/languages.rs`, `src/launch.rs`, `src/markdown.rs`, `src/monitor.rs`, `src/search_results.rs`, `src/symbols.rs`, `src/syntax.rs`, `src/tabs.rs`, `src/udl.rs` | Unchanged portable logic + `EditorFont::default()` returns `"Menlo"` (1100) on macOS. |
| macOS session & locking | `src/session.rs` (`mod macos`) | `~/Library/Application Support/rstpd` path rules; `renamex_np(RENAME_EXCL)` moves staging inode atomically without clobbering files/symlinks/dangling-symlinks/dirs; preserves mode/uid/gid; follows explicit save symlinks; rejects hard links, read-only, special-mode, recovery symlinks; cross-process `flock` contention via `lock_probe`. |
| macOS single-instance IPC | `src/instance.rs` | Non-blocking framed reads; oversized/expired rejection; `getpeereid` same-user check; `socket_path` stays under 104-byte `sun_path` limit even for 200-byte `--session-dir`; stale socket cleanup; refuses to delete non-socket file; removes own socket on `Drop`. |
| Native Scintilla Cocoa | `tests/native_editor.rs` | Pre-init error; unparented widget leak check; Unicode/NUL/UTF-8 boundary checks; `SCN_MODIFIED` / `SCN_UPDATEUI` / `SCN_URIDROPPED` (both raw POSIX path and `file://` URI list, plus `MAX_DOCUMENT_BYTES` + invalid UTF-8 rejection); shared document + undo; multi-selection & rectangular selection; all Lexilla lexers; `Helvetica`/`Menlo` font styling & zoom-aware line-number margin; completion & call tips; UDL custom font overrides; compare padding; callback drop leak check; destroyed-widget panic guard. |
| Native toolbar | `tests/toolbar_icons.rs` | `NSToolbar` attaches 8 SF Symbol buttons, each resolves a non-nil `NSImage`, exposes expected label and macOS shortcut tooltip, and triggers the expected command ID. |
| Symbols, counts & results | `tests/symbols_and_counts.rs` | Unicode code-point totals & multi/rectangular/virtual-space selection counts; C0/C1/non-printing symbol representations across light/dark; read-only search results highlighting & folding. |
| Syntax highlighting | `tests/syntax_highlighting.rs` | Visible Markdown/Python/HTML/CSS styles in both Aqua light and Dark Aqua palettes. |
| End-to-end UI workflows | `src/ui/tests.rs` | Full workflow regression: font chooser OK/Cancel + zoom reset, symbol toggles, search/replace/Find All/Folder Search, tab drag reorder & pinned boundary, tab context menu (Pin/Move/Split/Clone/Compare), dynamic tab overflow with real Cocoa tab bounds, external file reload, compare modes/alignment/options dialog, JSON tree navigation, recovery quarantine, BOM-less UTF-16 reopen consent. |
| Multi-process CLI & recovery | `tests/instance_launch.rs`, `tests/recovery_cli.rs`, `tests/parity_contract.rs` | Spawns real `rstpd` binary; verifies default `$HOME/Library/Application Support/rstpd` and `--session-dir` forwarding, crash recovery after `SIGKILL`, symlink/hard-link quarantine refusal. |
| Parser fuzz guard | `tests/fuzz_parsers.rs` | Deterministic fuzz corpus in `--release` mode. |

### Manual Verification Checklist (on real macOS hardware)
1. Double-click `dist/rstpd.app` from Finder; confirm no Dock hang, global menu bar shows `rstpd`, `File`, `Edit`, `Search`, `View`, `Tools`, `Language`, `Encoding`, `Help`, and SF Symbol toolbar icons render crisply on Retina display.
2. Drag local files from Finder onto (a) editor pane, (b) tab strip, (c) Dock icon, and test Finder **Right-click → Open With → rstpd** — verify existing instance opens tabs without replacing unsaved edits.
3. Drag an `https://` URL from Safari onto the editor — verify it is explicitly rejected without network access.
4. Switch macOS **System Settings → Appearance** between Light and Dark while theme is set to `System` — confirm instant live update of window chrome, tab bar, JSON tree, and Scintilla syntax palette.
5. Verify **Option+drag** rectangular selection, **Cmd+click** multiple carets, **Cmd+scroll** zoom, **Cmd+Q** session preservation, and **Editor font...** OK/Cancel behavior.
6. Test `otool -L` on Universal `.app` binary on both Apple Silicon (`arm64`) and Intel (`x86_64`, or Rosetta 2 via `arch -x86_64`).

---

## 6. Validation Commands

- **Bootstrap vendored sources:**
  ```sh
  ./scripts/bootstrap.sh
  ```
- **Formatting check:**
  ```sh
  cargo fmt --check
  ```
- **Lints (warnings as errors):**
  ```sh
  cargo clippy --locked --all-targets -- -D warnings
  ```
- **Full unit + integration test suite (macOS host):**
  ```sh
  cargo test --locked --tests
  ```
- **Deterministic parser fuzz guard (release mode):**
  ```sh
  cargo test --locked --release --test fuzz_parsers
  ```
- **Single-arch release build & tests:**
  ```sh
  ./scripts/build.sh
  ```
- **Universal `.app` bundle + `.zip` + checksum + dylib & signature verification:**
  ```sh
  ./scripts/package-macos.sh
  ```

**Validation Gap:** Compilation, native AppKit/Scintilla Cocoa linking, GUI tests, and `.app` packaging require Apple's macOS SDKs and tools (`clang`, `lipo`, `codesign`, `tiffutil`, `iconutil`) and must be validated on a macOS host or GitHub Actions `macos-15` runner.

---

## 7. Risk Review

| Risk | Impact | Mitigation |
|---|---|---|
| **Objective-C++ ARC / Scintilla Cocoa compile flags** | `ScintillaView.mm` fails with `#error ARC must be enabled`, or `.cxx` files fail if `-x objective-c++` is misapplied. | Separate `cc::Build` invocations in `build.rs`: pure C++17 for `vendor/scintilla/src/*.cxx` and `vendor/lexilla/**`, Objective-C++17 + `-fobjc-arc` strictly for `.mm` files. |
| **`ScintillaView` first responder & focus mismatch** | Calling `[window makeFirstResponder:scintillaView]` fails to deliver keystrokes; `SCIContentView` (`[view content]`) is the real text input responder. | `rstpd_scintilla_focus` targets `[view content]`, and `rstpd_scintilla_has_focus` checks both `view` and `[view content]`. |
| **`ScintillaCocoa` `SCN_URIDROPPED` payload format** | `ScintillaCocoa::PerformDragOperation` emits one raw POSIX path per file instead of GTK's `file://` URI list; parsing only `file://` would break all Finder drops. | `parse_dropped_paths` explicitly handles both leading-`/` local POSIX paths and `file://` URI lists while rejecting non-local schemes. |
| **macOS 104-byte Unix socket `sun_path` limit** | Binding `<session_dir>/instance.sock` fails with `EINVAL`/`ENAMETOOLONG` when `--session-dir` is a deep temp or project path. | `src/instance.rs` places sockets in validated `$TMPDIR` or `/tmp/rstpd-<uid>/<16-char-key>.sock` (always `< 80` bytes) with `0700` dir + `0600` socket + `getpeereid`. |
| **Apple Silicon `SIGKILL` on unsigned Universal binaries** | Un-signed `arm64` Mach-O executables are terminated by macOS Gatekeeper/kernel immediately on launch. | `scripts/package-macos.sh` runs `codesign --force --deep --sign -` (ad-hoc signature) and verifies with `codesign --verify --deep --strict`. |
| **Flipped coordinate systems in AppKit** | AppKit `NSView` defaults to bottom-left origin (`y=0` at bottom), inverting Document Map click-to-line and tab-strip hit testing. | Override `- (BOOL)isFlipped { return YES; }` on `RstpdMapOverlayView`, `RstpdTabBarView`, and `RstpdCompareContainerView`. |
| **Scintilla Cocoa missing cursor TIFFs** | Without `mac_cursor_busy.tiff` and `mac_cursor_flipped.tiff` in `Contents/Resources/`, `ScintillaView` logs `NSLog` warnings on launch. | `scripts/package-macos.sh` builds HiDPI `.tiff` files from `vendor/scintilla/cocoa/res/*.png` via `tiffutil -cathidpicheck`. |
| **`Cmd+H` / `Cmd+Q` / `NSTextField` shortcut collisions** | `Cmd+H` hides macOS apps; global `Cmd+C/V/X/A/Z` intercepts could break typing in the Find/Replace text fields; `Cmd+Q` could exit without flushing recovery. | Map Find/Replace alternate shortcut to `Opt+Cmd+F`, route `Cmd+Q` + `applicationShouldTerminate:` to `App::close()`, and let `NSTextField` handle editing keys when focused. |
| **APFS case-insensitivity & UTF-8 filename enforcement** | `new_file_publication_preserves_non_utf8_paths` fails on APFS (`EILSEQ`), and `FolderOptions` glob filters behave differently if case-folding is unexpected. | Replace non-UTF-8 filename test with multi-byte UTF-8 test; keep `folder_search` filter behavior explicit and documented in `README.md`. |
| **Headless CI `NSApplication` tests** | AppKit tests can hang if `NSAlert`/dialogs block or if run loop is not pumped cleanly. | Use `NSApplicationActivationPolicyAccessory` in test mode, deterministic `rstpd_app_pump_events`, and strict test dialog response hooks that fail immediately on unexpected alerts. |

---

## 8. Rollback or Recovery Notes

- **Repository isolation:** Because this port turns the repository into a macOS-only derivative, execute it on a dedicated fork/branch (e.g., `macos-port` from the last Linux commit `b03d7b0`). Rolling back completely is a single `git checkout main` or reverting the port branch — no upstream Windows or Linux repositories are touched.
- **No data migration or destructive user-state changes:** The macOS app stores recovery in `~/Library/Application Support/rstpd/session.json` using the exact same `SESSION_VERSION = 2` JSON schema; it never touches `~/.local/state/rstpd-gtk` or Windows `%LOCALAPPDATA%\rstpd`.
- **Clean build artifacts:** If `build.rs` or vendored extraction caches become stale during iteration, clear `target/`, `dist/`, and extracted `vendor/scintilla`, `vendor/lexilla`, `vendor/language-data` (all git-ignored/re-extractable from the pinned `.zip` archives via `./scripts/bootstrap.sh`).
- **Stale runtime socket recovery:** If a development run is killed with `SIGKILL`, the next launch for the same session directory automatically detects and replaces the stale user-owned socket file after acquiring `SessionLock`; manual cleanup only requires removing `/tmp/rstpd-<uid>/<key>.sock` or `$TMPDIR/rstpd.<uid>.<key>.sock`.

---

## 9. Final Execution Checklist

- [ ] `scripts/bootstrap.sh` verifies pinned archives with `shasum -a 256` on macOS.
- [ ] `Cargo.toml` drops `gtk` and `pkg-config`; `Cargo.lock` updated cleanly with zero new crates.
- [ ] `src/core.rs` defaults `EditorFont` to `"Menlo"` (11 pt) on macOS.
- [ ] `src/session.rs` uses `~/Library/Application Support/rstpd` and `libc::renamex_np(..., libc::RENAME_EXCL)` with all macOS unit/lock tests passing.
- [ ] `src/instance.rs` uses short private Unix domain socket + `libc::getpeereid` + stale-socket cleanup + `(dev, ino)` `Drop` guard.
- [ ] `build.rs` compiles Scintilla core, Scintilla Cocoa (ARC), `native_bridge.mm`, `cocoa_bridge.mm`, and Lexilla statically and links only Apple system frameworks.
- [ ] `src/native_bridge.mm` and `src/editor.rs` pass all `tests/native_editor.rs`, `tests/symbols_and_counts.rs`, and `tests/syntax_highlighting.rs` tests.
- [ ] `src/cocoa_bridge.h`, `src/cocoa_bridge.mm`, `src/cocoa.rs`, `src/toolbar.rs`, and `src/ui.rs` implement full native AppKit UI, SF Symbol toolbar, custom dual-pane tab bar, macOS menus/shortcuts, `NSAppearance` dark mode, and `application:openURLs:`.
- [ ] `tests/toolbar_icons.rs`, `src/ui/tests.rs`, `tests/instance_launch.rs`, `tests/recovery_cli.rs`, `tests/parity_contract.rs`, and `tests/fuzz_parsers.rs` all pass on macOS.
- [ ] `assets/macos/Info.plist` and `scripts/package-macos.sh` produce an ad-hoc signed Universal (`arm64` + `x86_64`) `rstpd.app` with HiDPI cursor TIFFs, verified by `lipo -info`, `codesign --verify`, and `otool -L`.
- [ ] `.github/workflows/ci.yml` and `.github/workflows/release.yml` pass on `macos-15`.
- [ ] `README.md` and `THIRD_PARTY_NOTICES.txt` reflect macOS usage, shortcuts, recovery path, and licenses; Linux/Windows-only assets removed.

---

## 10. Open Questions

None that block implementation — all core architectural decisions (native AppKit + Scintilla Cocoa, macOS-only derivative, Universal unsigned `.app` in `.zip`) are resolved.

One non-blocking asset refinement to consider before the first public release:
- **High-resolution macOS app icon (`assets/macos/icon_1024.png`):** The existing `assets/rstpd.ico` only contains `16x16` and `32x32` PNG frames, which will appear blurry when upscaled for macOS Dock/Finder icons. Step 11 falls back cleanly to `assets/rstpd.ico` so builds are never blocked, and automatically picks up `assets/macos/icon_1024.png` as soon as a 1024×1024 macOS icon artwork file is added.

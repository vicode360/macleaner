# Macleaner — Product Specification

Macleaner is a native macOS menu-bar disk cleaner, storage inspector, and smart app uninstaller built with **Tauri v2**, **Rust**, and **TypeScript + Vite**.

## Core Principles

- **Zero Telemetry & Local-First:** No analytics, tracking, or silent network calls. Only optional user-initiated GitHub Release checks and optional AI classification run over the network.
- **Trash-First Reversibility:** User files are never deleted via `std::fs::remove_dir_all` or `rm -rf`. Every cleanup action moves items to the macOS Trash through the `trash` crate so removal remains reversible.
- **macOS Native Discipline:** Runs as a Dock-free menu-bar accessory (`ActivationPolicy::Accessory`) in a `420×540px` popover backed by `NSVisualEffectMaterial::Popover` vibrancy, honoring System Light/Dark mode, SIP/TCC boundaries, and silent `PermissionDenied` handling.
- **Full i18n Parity:** Complete runtime localization across English (`en`, default), Portuguese (`pt-br`), and Spanish (`es`).

## Key Capabilities

1. **Summary & Disk Health Telemetry**
   - Finder-accurate APFS disk utilization with 3-segment breakdown (**Used**, **Purgeable**, and **Free**), ambient health states (`healthy`, `warn`, `critical`), and reclaimable estimate.
   - Interactive category storage breakdown (Developer, Orphaned, Browser, AI, Apps, Other) and Quick Villains jump-list.
   - Full Disk Access (FDA) awareness banner with one-click deep link to macOS System Settings when restricted paths are skipped.
   - Time Machine local snapshot inspection and cleanup controls.

2. **Items Explorer & Deterministic + Local AI Classification**
   - Fast parallel scanning (`jwalk` + `rayon`, with serial inner walkers to prevent thread-pool deadlocks) across `~/Library/Caches`, `~/Library/Application Support`, `~/Library/Developer`, `~/.cache`, and developer caches.
   - Instant deterministic classification via embedded rules (`known.toml`) and orphan detection for uninstalled apps.
   - Optional hybrid AI refinement using local **Ollama** (loopback-only, metadata-only prompts, `keep_alive: 0`) or an HTTPS OpenAI-compatible endpoint.
   - Search, sort, risk/orphan filtering, inline subfolder drill-down, Reveal in Finder, and persistent Ignore list.

3. **Smart App Uninstaller**
   - Scans installed `.app` bundles with native macOS app icons and 2-phase progressive size streaming.
   - Maps related leftovers (`Application Support`, `Caches`, `Preferences`, `Containers`, `Logs`, etc.) with granular selection, running-app detection, and Trash-first removal.

4. **Developer Tools**
   - Dedicated workspace subview for stale project build artifacts (`node_modules`, `target`, `.venv`, etc.) across configured developer roots, plus Docker, Xcode, and Homebrew cleanup previews and actions.

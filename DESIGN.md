# Macleaner — Design System (`DESIGN.md`)

**Visual Direction:** *macOS 26/27 Tahoe Liquid Glass Minimalist* — Crafted for a `420×540px` macOS menu-bar popover backed by native `NSGlassEffectView` (`radius: 24.0`, `opaque: false`, `interactive: true`). Ultra-sheer optical glazing, concentric corner geometry (`24px` → `16px` → `999px`/`10px`), specular top hairlines, floating capsule navigation and CTAs, `24×24px` rounded-square icon tiles, and instant `System / Light / Dark` appearance parity.

## 1. Architecture & File Map

`src/styles.css` is a strict `@import` entrypoint bundling six focused layers in order:

| File | Responsibility |
| --- | --- |
| `src/styles/tokens.css` | Semantic Liquid Glass Light/Dark tokens (`data-theme="system" \| "light" \| "dark"`), ultra-sheer window glaze, optical glass surfaces, specular rim highlights, luminous status/bar colors, icon tile palette, motion. **Only file permitted to contain color literals.** |
| `src/styles/base.css` | Transparent `html, body` canvas, resets, browser chrome (`::selection`, `caret-color`, slim scrollbars, `:focus-visible`), `24px`-radius `.popover-shell`, borderless floating `.popover-toolbar`, keyframes, `prefers-reduced-motion`. |
| `src/styles/components.css` | `16px`-radius Liquid Glass `.inset-group` panels (`backdrop-filter: blur(20px) saturate(160%)` + specular top rim), `24×24px` `.icon-tile` palette (`7px` radius), `30px` floating capsule `.segmented-control`, circular `30×30px` glass toolbar buttons, capsule primary CTAs, `10px`-radius secondary controls, `26×15px` `.toggle-switch`, accordions, skeletons, empty states, floating `16px`-radius `#confirm-bar`, HUD `#toast`. |
| `src/styles/views.css` | Summary (luminous minimalist Disk Hero with `34px` Display figure, status dot + `% used`, `6px` 3-segment capsule bar with luminous amber `Purgeable`, zero-boilerplate floating `Scan Disk` capsule + profile pill, translucent scan progress pill, post-scan summary strip, Storage Breakdown, Utilities, Largest Culprits), Items, Settings (including Appearance switcher & centered version/update footer). |
| `src/styles/dev.css` | Developer Tools subview (capsule segmented subnav, project roots, Liquid Glass artifact lists, monospace preview boxes). |
| `src/styles/uninstaller.css` | Smart App Uninstaller (`28×28px` rounded `.app-icon-slot`, 2-phase `.uninstaller-size-pending` shimmer pill, Liquid Glass list & inset leftover rows). |

## 2. Token System & Optical Glass Geometry

- **True Transparent Canvas:** `html, body` stay `background: transparent`; `.popover-shell` applies only an ultra-sheer glaze (`--material-window`: `rgba(255, 255, 255, 0.08)` Light / `rgba(18, 18, 24, 0.16)` Dark) so native macOS `NSGlassEffectView` refracts the desktop wallpaper directly.
- **Concentric Radii:** Outer shell `--r-window: 24px` → glass panels/groups & floating confirm bar `--r-group: 16px` → pill nav & primary CTAs `--r-capsule: 999px` → secondary controls/inputs `--r-control: 10px` → icon tiles `--r-tile: 7px`.
- **Optical Surfaces:** Glass containers use `--glass-surface` (`rgba(255, 255, 255, 0.44)` Light / `rgba(255, 255, 255, 0.075)` Dark), `backdrop-filter: blur(20px) saturate(160%)`, `0.5px solid var(--glass-border)`, and `inset 0 0.5px 0 var(--glass-specular-top)`.
- **Theme Override:** `document.documentElement.dataset.theme` (`system | light | dark`, persisted in `macleaner.theme`) switches instantly between Light (`:root[data-theme="light"]`), Dark (`:root[data-theme="dark"]`), and OS-following (`@media (prefers-color-scheme: dark)` with `:root:not([data-theme="light"])`).
- **Typography & WCAG AA (≥ 4.5:1):** San Francisco stack (`--font-sans`, `--font-display`, `--font-mono`), `--text-hero: 34px` (`letter-spacing: -0.03em`, `line-height: 1.05`, `tabular-nums`), `--text-brand: 14px`. Separate text ink tokens (`--accent-text`, `--green-text`, `--orange-text`, `--red-text`, `--purple-text`) guarantee ≥ 4.5:1 contrast across Light and Dark glass.
- **Luminous Storage Bar:** `--bar-purgeable` uses luminous amber/gold (`#f59e0b` Light / `#fbbf24` Dark) alongside `--health-bar-accent` (`Used`) and translucent `--bar-track` (`Free`).

## 3. Core Patterns & Craft Rules

- **Minimalist Floating Header:** Borderless `.popover-toolbar` with `24×24px` brand mark + `14px` `Macleaner` title on left; circular `30×30px` glass Refresh button on right (header `#update-header-btn` stays hidden unless an update is available or installing). App version (`#app-version`) and manual "Check for Updates" live in a subtle centered Settings footer.
- **Floating Pill Navigation:** `30px`-tall capsule `.segmented-control` (`padding: 3px`, `gap: 2px`) with specular-rimmed capsule `.segment-thumb` using exact-gap translation math.
- **Zero-Boilerplate Smart Cleanup:** Pre-scan renders only the floating capsule `Scan Disk` CTA + glass profile pill (`Full`/`Fast`); scanning renders a translucent glass progress pill with spinner + live phase text; post-scan renders a compact glass summary strip (`X reclaimable`, `Clean Safe` capsule, circular `Rescan` button, profile pill).
- **Floating Liquid Glass Confirm Bar:** `#confirm-bar` floats `12px` off the bottom/sides at `16px` radius with `blur(24px) saturate(180%)` and top specular rim, dynamically offsetting `#toast` via `--toast-bottom`.
- **Motion & Accessibility:** `150ms`/`220ms` exponential ease-out (`--ease-out`), `3px` `:focus-visible` rings, roving `tabindex` on tablists, keyboard shortcuts (`⌘R`, `⌘F`, `⌘U`, `⌘1–3`, `Esc`), and full `@media (prefers-reduced-motion: reduce)` suppression.

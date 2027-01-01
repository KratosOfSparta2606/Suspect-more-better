# SMB — Suspect More Better (`v3.3.0-smb.1.9.7`)

**SMB (Suspect More Better)** is a community performance, 8 GB VRAM stability, and visual-fidelity fork of **Suspect Native `v3.3.0`** (based on **Darner**), licensed under **GPL-3.0-or-later**.

**This repository contains no game files, code, or assets.** SMB is an independent compatibility and optimization tool. It is not affiliated with, endorsed by, or sponsored by any game publisher or developer. Game names and other marks, when used, identify compatibility targets or third-party projects; their owners retain all rights. You need your own lawfully obtained copy of any supported title. SMB does not provide or authorize access to copyrighted content, nor does it bundle proprietary NVIDIA DLSS/Streamline or AMD FSR SDK DLLs.

---

## What SMB Changes on Top of Suspect Native `v3.3.0`

- **8 GB VRAM Reclamation (`textures.rs`, `space.rs`):**
  - Automatically enables `lets_go()` (releasing overwritten render targets that lie wholly under newer ones) and `late_twins()` (lazy depth UAV twin allocation on first shader write) on 8 GB discrete GPUs (`card::tight_vram()`, 6–10 GiB VRAM), freeing VRAM directly without requiring system RAM headroom.
  - Fixes a `stale::frame()` double-tick bug in `Textures::moves()` so `put_behind()` and `written_over()` run reliably every 600 frames.
  - Tighter `16 MiB` empty buffer-heap reserve on 8 GB GPUs (`space.rs`) and `5 GiB` free-RAM threshold for 2× PSO compilation on 16 GB RAM PCs.
- **DLSS Ray Reconstruction & Visual Parity (`dlss.rs`, `rr/light.rs`, `rr_light.hlsl`, `ray_edge.rs`, `renewed.rs`):**
  - Runs `rr::light` spark/NaN cleanup + moving-shadow disocclusion reactive mask (`rr_light.hlsl`) with silhouette-safe local tangent-plane depth matching (`DEPTH_PLANE = 0.03`) and forward-driving temporal depth tolerance (`TEMPORAL_DEPTH_NEAR = 0.12`).
  - Default-on `ray_edge.rs` hold, `LIGHT_ONCE_USUAL = true`, and Blackwell-native DLSS Preset `K`.
  - Adds `0.25` to `upscaler_sharpening` in `settings.rs` for clean AMD RCAS sharpening.
- **SMB Hybrid (8 GB) Profile:**
  - Combines the **Series S** console profile's lean `3,977 MiB` streaming pool & compact BVH footprint (`~297 MiB` vs. `682 MiB` on Series X) with targeted **Series X+** visual overrides (`decoration_texture_shift = 0`, `subsurface_scatter_quality = high`, `directional_screen_space_shadow_quality = 1`, `shadow_alpha_shadow_quality = high`, `texture_distance_high_mat = 0.5`, `vehicle_hd_count = 2`, `vehicle_texture_limit = high`, `pom_quality = high`, `aniso = 16`, `mip_bias = -1`, `water_reflection_ssr = on`, `rt_dynamic_shadows = off`).

---

## Verified 8 GB VRAM Benchmarks

**Test Rig:** Intel Core i5-14400F (Alder Lake, 16T) · 15.8 GiB DDR4-3200 · NVIDIA GeForce RTX 5060 Ti 8 GB (DXGI budget `6,926–6,970 MiB`, PCIe 3.0 x8) · `1920×1080` Borderless · DLSS Quality (`1280×720` internal, Preset K) + Hardware DXR + DLSS Ray Reconstruction + DLSS FG 2×.

| Metric | `v1.9.5` (Series X) | `v1.9.7` (**SMB Hybrid 8 GB**, 14-min run) | Improvement |
| :--- | :---: | :---: | :---: |
| **Streaming Pool** | `6,236 MiB` | **`3,977 MiB`** | `-2,259 MiB` ceiling |
| **VRAM (Median / Peak)** | `7,257 / 7,405 MiB` | **`5,814 / 6,488 MiB`** | **`-1,443 MiB` median / `-917 MiB` peak** |
| **Windows VRAM Eviction** | `145–352 MiB` | **`0 MiB`** | **Eliminated** |
| **`structures` (BVH / RTAS)** | `682 MiB` | **`297 MiB`** | `-385 MiB` |
| **`textures` (RTs & Depth)** | `1,852 MiB` | **`1,485 MiB`** | `-367 MiB` (`141` targets freed + `63 MiB` lazy twins) |
| **Free System RAM (16 GB PC)** | `312–418 MiB` | **`1,577 MiB`** | **`+1.2 GiB` free RAM** |
| **Native FPS (Gameplay)** | `19.3–26.2 fps` | **`38.0` med / `43.1` p90 / `79.3` max** | **~2× native FPS (`76–86+` w/ FG 2×)** |
| **Present Frame Times** | `53.2 ms` med / `64.1` p95 / `110.8` max | **`25.9 ms` med / `29.8` p95 / `30.4` p99 / `32.4` max** | **Flat, stutter-free pacing** |

---

## Quick Start (Prebuilt Release — Recommended)

### 1. Download
Download **`SMB-Launcher.exe`** and **`suspect-native.exe`** from the [**Releases**](https://github.com/rayansantouh2606-eng/Suspect-more-better/releases/latest) tab.

> **Prerequisite:** Make sure the [Microsoft Visual C++ 2015–2022 x64 Redistributable](https://aka.ms/vs/17/release/vc_redist.x64.exe) is installed.

### 2. Place the Files in the Right Folders
Put **`SMB-Launcher.exe`** anywhere convenient (for example, your Desktop or `C:\SMB\`), and place **`suspect-native.exe`** in SMB's isolated local app folder:

```text
%LOCALAPPDATA%\SMB\
└── native\
    ├── suspect-native.exe          <-- Place downloaded suspect-native.exe here
    ├── D3D12\                      (auto-extracted on first run)
    ├── nvidia\                     (auto-fetched via launcher "Get DLSS")
    └── home\
        ├── cache-next\             (compiled shaders & DirectStorage cache)
        ├── logs\                   (play logs: suspect-native-play-*.log)
        └── data\7952987A\
            ├── settings.ini        (graphics & upscaler settings)
            ├── menu_style.ini      (console profile, aniso, tearing)
            └── saves\              (your save files — isolated from official Suspect)
```

*(Quick way to open that folder: press `Win + R`, paste `%LOCALAPPDATA%\SMB\native`, create the folder if prompted, and copy `suspect-native.exe` into it.)*

### 3. First-Time Setup in `SMB-Launcher.exe`
1. Open **`SMB-Launcher.exe`** — the bottom-left pill should show **`SMB Native v3.3.0-smb.1.9.7`**.
2. Point the launcher to your lawfully obtained game folder (containing `game_scarlett_master.exe`).
3. Under **Graphics**, click **Get DLSS** (NVIDIA RTX) or **Get FSR** (AMD/Intel) if prompted so the launcher fetches the official upscaler DLLs automatically.
4. Under **Graphics → Quality → Profile**, select **`SMB Hybrid (8GB)`** (for 8 GB GPUs) or **`Series X`** (for 12 GB+ GPUs).
5. On your very first install, click **Prepare shaders now** (one-time local shader pack generation), then click **PLAY**.

### 4. Migrating Saves from Official Suspect (Optional)
SMB keeps its own isolated folder (`%LOCALAPPDATA%\SMB\`) so it never touches your official Suspect install. To copy your existing saves over, copy the contents of:
- `%LOCALAPPDATA%\Suspect\native\home\data\7952987A\saves\`  
into:
- `%LOCALAPPDATA%\SMB\native\home\data\7952987A\saves\`

### 5. Useful In-Game Hotkeys
- **`F10`** — Open the in-game Settings menu *(settings tagged `Next start` such as `ray_tracing`, `mip_bias`, or `console` require clicking **Save & restart now** in F10)*.
- **`F9`** — Toggle the live FPS / VRAM / frame-time performance overlay.

---

## Building from Source

Requirements: Windows 10/11 x64, Rust via `rustup` (`rust-toolchain.toml`), Visual Studio 2022 C++ Build Tools, and Windows 10/11 SDK (`dxc.exe`).

`suspect-native.exe` embeds the native runtime built from the `native/` workspace. Build `native/` first, then pass `SUSPECT_NATIVE_NATIVE_DIR` to the outer build:

```powershell
# Optional: tune for your CPU architecture (e.g., alderlake, znver4, native)
$env:RUSTFLAGS = "-C target-cpu=native"
$env:SUSPECT_NATIVE_BUILD = "v3.3.0-smb.1.9.7"
$env:SUSPECT_NATIVE_BUILD_ID = "v3.3.0-smb.1.9.7"

# Stage 1: build native/ (suspect_native.dll + suspect-native-maker.exe)
cargo build --manifest-path native\Cargo.toml --release

# Stage 2: build suspect-native.exe with embedded native runtime
$env:SUSPECT_NATIVE_NATIVE_DIR = "$PWD\native\target\release"
# Optional: bundle Microsoft Agility SDK D3D12Core.dll
# $env:SUSPECT_NATIVE_D3D12_DIR = "C:\path\to\D3D12"
cargo build --release -p suspect-native
```

### Runtime Dependencies (Not Included in This Repo)
- **D3D12 Agility SDK:** Place `D3D12\D3D12Core.dll` beside `suspect-native.exe` (from Microsoft's official `Microsoft.Direct3D.D3D12` NuGet package).
- **NVIDIA DLSS / RR / Streamline or AMD FSR:** Fetch with `suspect-native.exe get-dlss` or `suspect-native.exe get-fsr` (or via the launcher).
- **Visual C++ 2015–2022 x64 Redistributable:** Required on Windows.

---

## Documentation (Inherited from Upstream)

| Guide | What it covers |
| :--- | :--- |
| [Setup and save migration](docs/setup-and-quickstart.md) | Folder layout, `nv-profile`, `series-s` / `series-x`, save transfers |
| [Troubleshooting](docs/troubleshooting-and-crashes.md) | Exit codes and crash offsets |
| [Controls and input](docs/controls-and-input.md) | Mouse and keyboard, DualSense, `controls.ini`, `mods\` |
| [Switches](docs/environment-variables.md) | Every CLI command and `SUSPECT_NATIVE_*` switch |

---

## License & Credits

SMB is licensed under **GPL-3.0-or-later** (see [LICENSE](LICENSE)).  
All upstream work by **Suspect Native** and **Darner** (`git.gtahub.st/TrustNo1/Darner`) is credited in [NOTICE.md](NOTICE.md), [CREDITS.md](CREDITS.md), and [THIRD-PARTY-NOTICES.md](THIRD-PARTY-NOTICES.md).

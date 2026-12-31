# Interactive Mechanic (`viper_interactive_mechanic`)

Hands-on FiveM-inspired interactive vehicle mechanic mod for **GTA VI (`1.0.2.1`)** built as a freestanding `#![no_std]` VIper mod (`ABI v2`) using 100% verified GTA VI natives and zero risky memory patches.

## Features

- **Walk-Around Part Inspection & Context Prompts**: Stand next to any vehicle on foot with Mechanic Mode enabled. The mod tracks your distance to real GTA VI vehicle skeleton bones (`engine`, `bonnet`, `boot`, `door_dside_f`, `door_pside_f`, `door_dside_r`, `door_pside_r`, `wheel_lf`, `wheel_rf`, `wheel_lr`, `wheel_rr`, `exhaust`) and offers live context prompts (`[E]`/`(X)` & `[G]`/`(LB)`) for the exact part you are facing.
- **Take Parts Off & Bolt New Parts On**:
  - **Engine Bay**: Open/close/detach/install the hood, check engine & petrol tank health %, headlights, and service/rebuild smoking engines.
  - **Body Panels (Doors, Hood, Trunk)**: Physically detach any individual door, hood, or trunk (either cleanly into your workshop or dropped onto the ground!) and bolt on a brand-new replacement panel. Single-panel installation uses surgical state snapshot/restore so other missing panels, burst tires, engine wear, and dirt stay untouched.
  - **Wheels & Tires (`FL`, `FR`, `RL`, `RR`)**: Walk up to each wheel to unbolt/remove the tire down to the rim, mount a fresh replacement tire, or upgrade the vehicle to Bulletproof Tires.
  - **Windows & Glass**: Remove or install individual windows and roll them up/down.
- **Authentic Timed GTA VI Mechanic Animations**: Plays verified GTA VI mechanic scenarios (`Inspect Engine`, `Weld`, `Angle Grinder`, `Clean Rims`, `Buff Hood With Rag`, `Browse Toolbox`) with a live on-screen progress bar.
- **Performance, Native Custom Parts & Shop Detail Right Outside the Car**:
  - Install Engine Tune / Turbo stages (`Stock` to `Stage 5 Drag +100%`).
  - Browse and install/remove the vehicle's live native RAGE9 customisation items grouped by slot right on the street.
  - Apply 12 curated shop respray presets, wash & detail dirt, or run a Full Shop Overhaul.
- **Customer Work Orders & Persistent Career**:
  - Start `Quick Service`, `Collision Repair`, or `Full Restoration` jobs that spawn a realistically damaged customer vehicle nearby with a map blip and live repair checklist.
  - Fix every broken part to earn real wallet cash payouts and level up your persistent Mechanic Career Rank (`Apprentice` -> `Vice City Legend`).
- **VIper Launcher Settings UI**: Customize work duration, proximity radius, free vs paid parts economy, auto-open hood, dropped panels, and animations in `viper_interactive_mechanic.ui.html`.

## Controls

- **Mod Menu**: Auto-assigned by the VIper Launcher in the **Key Bindings** tab (`F5`–`F12`, or `L3 + R3` on controller).
- **Walk-Around Primary Prompt**: `[E]` (Keyboard) / `(X)` or `(Square)` (Controller) — context-sensitive action for the nearest vehicle part.
- **Walk-Around Secondary Prompt**: `[G]` (Keyboard) / `(LB)` or `(L1)` (Controller) — secondary part action (e.g. detach door/hood or close panel).
- **Console Commands**: `mechanic_status`, `mechanic_inspect`, `mechanic_job`.

## Building

```sh
rustup target add x86_64-pc-windows-msvc
cargo build --release --locked
```

Run host unit tests:

```sh
cargo test --target "$(rustc -vV | awk '/host:/ {print $2}')"
```

## License

`GPL-3.0-or-later` — see [LICENSE](LICENSE).

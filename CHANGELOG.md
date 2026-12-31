# Changelog

## v0.1.0-beta

- **Initial beta release** of **Interactive Mechanic** (`viper_interactive_mechanic.dll`) for GTA VI `1.0.2.1` (VIper ABI v2).
- **Walk-Around Bone-Proximity Inspection & Context Prompts**:
  - Resolves real GTA VI vehicle skeleton bones (`engine`, `bonnet`, `boot`, `door_dside_f`, `door_pside_f`, `door_dside_r`, `door_pside_r`, `wheel_lf`, `wheel_rf`, `wheel_lr`, `wheel_rr`, `exhaust`) via `GET_ENTITY_BONE_INDEX_BY_NAME` / `GET_WORLD_POSITION_OF_ENTITY_BONE` with full oriented local-space geometric fallbacks.
  - Offers live context button prompts (`[E]`/`(X)` primary action, `[G]`/`(LB)` secondary action) as you walk around any vehicle on foot.
- **Individual Part Disassembly & Surgical Replacement**:
  - Physically detach or bolt on individual doors (FL, FR, RL, RR), hood, or trunk (`SET_VEHICLE_DOOR_BROKEN` + surgical state-preserving single-panel reinstallation that keeps every other missing panel, burst tire, broken window, dirt level, and engine/body health intact!).
  - Unbolt/strip individual tires down to the bare rim or mount fresh replacement tires (`FL`, `FR`, `RL`, `RR`), plus toggle Bulletproof Tires.
  - Remove or replace individual door/side windows and roll glass up/down.
  - Pop the hood automatically on engine work, inspect Engine/Body/Petrol health %, headlights, and rebuild damaged engines & fuel tanks.
- **Timed Authentic GTA VI Mechanic Animations & Live Progress Bar**:
  - Plays verified GTA VI `1.0.2.1` mechanic scenarios matched to the part you are working on (`Vehicle: Interact Car Inspectengine`, `Kneel: Weld Ground`, `Kneel: Anglegrinder Ground`, `Vehicle: Exterior Car Clean Rims`, `Vehicle: Exterior Car Buff Hood Withrag`, `Squat: Browse Toolbox`) with a live on-screen progress bar and auto-cancel if you walk away or enter a car.
- **On-Spot Performance Tuning, Native Custom Parts & Shop Detail**:
  - Install Engine Tune / Turbo stages (`Stock` through `Stage 5 Drag +100%`), browse & install/remove live native RAGE9 vehicle custom parts grouped by slot right outside the car, apply 12 shop respray presets, wash & detail body grime, or perform a Full Shop Overhaul.
- **Customer Work Orders & Persistent Mechanic Career**:
  - Spawn damaged customer vehicles nearby across 3 tiers (`Quick Service`, `Collision Repair`, `Full Restoration`) with yellow map blips, live repair checklists, real wallet cash payouts (`Ped::give_cash`), completion banners, and persistent Career Ranks (`Apprentice` -> `Vice City Legend`).
- **VIper Launcher Settings UI (`viper_interactive_mechanic.ui.html`)**:
  - Configure Walk-Around Mode, Work Duration, Prompt Radius, Free vs Paid Parts economy, Auto-Open Hood, Drop Removed Panels on Ground, and Mechanic Animations directly from the VIper Launcher.

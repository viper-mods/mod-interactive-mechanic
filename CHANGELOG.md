# Changelog

## v0.1.1-beta.5

- Request the streaming assets for matching doors, body panels and tires together. Drift and reinforced tires use the same tire models as individual replacements.
- Show a projected 2D preview at the carry position after 350 ms if the 3D part is still loading. A short notice explains when the model is unavailable. Fitting and dropping still work.
- Remove wheels at their named bones and check separation before counting a removal. Try a targeted tire repair first and restore other tracked damage if a wheel needs a vehicle rebuild.

## v0.1.1-beta.4

- Held keys at startup or after a keyboard source change wait for release before opening the menu. Driving inputs pressed after closing no longer extend the control block. Added menu opening and timeout diagnostics.

## v0.1.1-beta.3

- Check for a matching resident door, panel or tire after 350 ms while keeping the full streaming window if none is available.
- Give new parts a frame to settle, use radians and the full collision-off call, then verify up to three attachment attempts. Log each outcome once.
- Keep the same part on failed attachment and follow the upper spine on game ticks. Drop, fit, vehicle entry, death, teleport and unload stop the carry.

## v0.1.1-beta.2

- Carry props now check the streaming request, model store and live drawables. A resident matching panel, door or tire variant can stand in after a timeout. Fitting remains available if no mesh loads.
- Use the GTA VI upper-spine bone and check attachment and visibility on the next heartbeat. Carry animations remain optional and off by default.
- Removed windows and successfully removed custom parts now enter the same carry and refit flow as doors and tires.
- Log removals, requests, load results, object handles, attachment checks and cleanup reasons once per transition. Release the model on cleanup.

## v0.1.1-beta.1

- Versioning: published as `0.1.1-beta.1` (semver-clean) because `0.1.0-beta.8` sorts *older* than the current stable `0.1.0-beta7` under SemVer (`beta` < `beta7`).
- **Control-lockout hardening after Trainer vehicle spawns / menu closes**:
  - New global **menu watch**: while ANY VIper menu is up (this mod's or another mod's, e.g. VIPER PRO TRAINER > Vehicles) and for **1.5 s after the last one closes**, Interactive Mechanic is now fully passive — no `[E]` / `D-Pad Right` world prompt, no carry prompt, no vehicle natives. Previously only *our own* menu had a 1 s cooldown, so right after a Trainer menu closed (the exact moment a spawned car appears and the player is warped into it, and while the menu host is still handing the controls back to the game) the mod could immediately scan the new car and put its prompt up.
  - The 1.0 s new-vehicle settle timer now restarts whenever a menu was open, so a car spawned from a menu is never touched mid-spawn/warp.
  - Transition-only diagnostics in the VIper log (`interactive-mechanic: ...`): menu opened/closed, player in vehicle / on foot, world prompt shown / withdrawn — so any remaining lockout report can be tied to (or ruled out from) this mod from a single log.
  - Audit result: the mod never calls `SET_PLAYER_CONTROL`, `DISABLE_(ALL_)CONTROL_ACTIONS`, `FREEZE_ENTITY_POSITION(ped, true)`, scenarios or looping locking anims; its prompt registers no blocked controls.

## v0.1.0-beta.7

- **P0 FIX — Eliminated All Movement / Control Lockout Vectors**:
  - Removed the 2nd `ButtonPrompt` (`Key::G` / `PadButton::Left`, which collided with SDK `MENU_BUTTONS` `BTN_DPAD_LEFT`) — restored the single proven, conflict-free **`[E]` / `D-Pad Right`** world prompt that had zero control lockouts across `beta3`–`beta5`!
  - **Triple Collision Disable on Carried 3D Props**: `attach_carry_prop` now calls ALL THREE verified GTA VI `1.0.2.1` collision natives (`SET_ENTITY_COLLISION(prop, false, false)`, `SET_ENTITY_COMPLETELY_DISABLE_COLLISION(prop, false, false)` `0xB7EC78A51FA7F137`, AND `SET_ENTITY_NO_COLLISION_ENTITY(prop, ped, false)` `0x7DDC3C721FC840F9`) so bulky carried car parts (doors, hoods, engine blocks, bumpers) can NEVER trap the player physics capsule!
  - **No Default Locking Carry Animation**: Gated `PLAY_ENTITY_SCRIPTED_ANIM` (`duration_ms = -1`) behind the opt-in `play_animations` toggle (OFF by default) so carrying 3D car-part props NEVER touches ped locomotion or traps walking controls.
  - **Anti-Bounce Menu Watchdog & Unfreeze Rescue**: Added a `1000 ms` menu-close cooldown (`Event::Closed` + `m.close()`) so `[E]` / `D-Pad Right` can NEVER bounce or auto-reopen the menu, auto-drop carried props on teleport (`> 35 m`) / vehicle entry / death / unload, and added `FREEZE_ENTITY_POSITION(ped, false)` to `Emergency Reset` / `mechanic_unstuck`.
- **Streamlined Single-Button Bone Part Picker UX**:
  - With the hood closed: `[E]` / `D-Pad Right` at the front hood pops the hood (`Pop Hood (Start Mechanic Work)`).
  - With the hood up (Mechanic Mode ACTIVE!): `[E]` / `D-Pad Right` at ANY bone (Engine Bay, Hood, Doors, Trunk, Wheels, Exhaust — attached OR detached!) opens the **Bone Part Picker** directly for that exact bone — row 0 is the quick detach/install/close action, followed immediately by Forged Engine Block, Nitrous N2O Kit, all 6 ECU/Turbo Stages, Bulletproof Tires, Drift Slicks vs Street Grip, Forged Suspension, Performance Exhaust, Shop Respray, and **FIXED Native Vehicle Custom Parts** (`_ADD_MOD_ITEM_TO_VEHICLE` `0xF8D9720AB9633C40` / `_REMOVE_MOD_ITEM_FROM_VEHICLE` `0xBAF45734DD937C4E`)!
  - While carrying a 3D prop, walk up to the bone for `[E]: Fit <Part>`, or walk > 2.8 m away from the car for `[E]: Drop / Set Down <Part>`!

## v0.1.0-beta.6

- **FIX — Real GTA VI Native Custom Part Installing (`_ADD_MOD_ITEM_TO_VEHICLE` / `_REMOVE_MOD_ITEM_FROM_VEHICLE`)**:
  - Replaced pinned SDK's inverted `add_custom_item` / `remove_custom_item` calls with direct disassembly-verified GTA VI `1.0.2.1` natives: `VEHICLE::SET_VEHICLE_MOD_KIT(veh, 0)` (`0x3A33F4F946FA55EE`), `VEHICLE::_ADD_MOD_ITEM_TO_VEHICLE(veh, hash, false)` (`0xF8D9720AB9633C40`, RVA `0x04A7E390`), `VEHICLE::_REMOVE_MOD_ITEM_FROM_VEHICLE(veh, hash)` (`0xBAF45734DD937C4E`, RVA `0x04A8CF40`), and `VEHICLE::_IS_MOD_INSTALLED_ON_VEHICLE(veh, hash)` (`0x2A3EF9B7C56C783A`).
- **NEW — Unmistakable In-World `[G]` / `D-Pad Left` (`Choose / Swap Parts`) Prompt at EVERY Car Bone**:
  - Standing next to ANY bone on a car with the hood up (whether attached OR already detached!) now displays BOTH conflict-free prompts side-by-side:
    - **`[E]` / `D-Pad Right`**: Quick action (`Detach` / `Install New` / `Rebuild` / `Unbolt` / `Mount` / `Fit Carried Part`).
    - **`[G]` / `D-Pad Left`**: Opens the **Bone Part Picker** directly for that exact bone with one press (zero menu-hunting!) — and switches to **`Drop <Part>`** while carrying a 3D prop!
- **NEW — Rich Mechanical, Performance & Custom Part Catalog at EVERY Bone (Even on Stock NPC Cars!)**:
  - **Engine Bay**: Brand-New Hood, Rebuild Engine, **Forged Engine Block (Fireproof & Zero Degradation)**, **Nitrous Oxide (N2O) Bottle Kit**, Fuel Tank Service, all 6 **ECU / Turbo Tune Stages** (`Stock` through `Stage 5 Drag +100%`), plus direct **Native Custom Parts**!
  - **Wheels & Tires**: Unbolt/Mount individual or all 4 tires, **Bulletproof Kevlar Tires**, **Drift Slicks vs Street Grip Compound** (`SET_VEHICLE_REDUCE_GRIP`), **Reinforced Forged Suspension & Hubs** (`SET_VEHICLE_CAN_DEFORM_WHEELS` / `SET_VEHICLE_WHEELS_CAN_BREAK`), plus direct **Native Custom Parts**!
  - **Doors / Hood / Trunk**: Detach/Fit individual panel (always available even after detached!), Window Pane replacement, **Reinforced Chassis Armor**, **Shop Respray Paint**, plus direct **Native Custom Parts**!
  - **Exhaust / Rear**: **Performance Exhaust & Top-Speed Kit** (`MODIFY_VEHICLE_TOP_SPEED`), **Nitrous Oxide Refill**, Wash & Detail, Body Repair, Full Overhaul, plus **Browse ALL Native Custom Parts** (both by slot and flat list)!
  - Selecting any replacement part or upgrade puts the matching verified 3D GTA VI prop in your hands so you walk up to the car bone and press `[E]` / `D-Pad Right` to bolt it on!
- **Diagnostic Logging**: Logs vehicle model, bone zone, `SET_VEHICLE_MOD_KIT`, `custom_items` count, chosen part hash, carry-prop spawn, and install verification to VIper logs on user actions (zero tick spam).

## v0.1.0-beta.5

- **FIX — Detached Parts Always Reinstallable After Closing & Reopening Hood**:
  - Added persistent per-vehicle `DetachedParts` tracking (evicted only when a vehicle despawns — never cleared on hood close/reopen or Off Duty) merged with live GTA VI native state (`IS_VEHICLE_DOOR_BROKEN`, `IS_VEHICLE_DOOR_DAMAGED`, `IS_VEHICLE_TYRE_BURST`, `IS_VEHICLE_WINDOW_INTACT`).
  - Anchored broken/detached doors, hood, and trunk to vehicle-local doorway geometry (and ignored stale detached bone coordinates > 4.5 m from the vehicle) so reinstall zones never drift or vanish after closing and reopening the hood.
- **NEW — Choose Specific Custom Parts to Install Right at Each Bone**:
  - Added a context-aware **Bone Part Picker** (`Choose Part for Current Bone`) that detects your current zone (`Engine Bay / Hood`, `Doors`, `Trunk`, `Wheels / Tires`, `Exhaust / Rear`) and lets you choose specific ECU/Turbo tune stages directly (`Stock` through `Stage 5 Drag`), specific shop respray colors, panel/tire/window swaps, and live GTA VI native vehicle custom items (`SET_VEHICLE_MOD_KIT(veh, 0)` + `add_custom_item` / `remove_custom_item`).
- **NEW — Physically Carry Car Part Props in Your Hands & Walk Up to Fit Them (FiveM `jim-mechanic` / `jg-mechanic` Style!)**:
  - Uses 100% verified GTA VI `1.0.2.1` auto-part prop models (`Scrap Car Door 01A`, `Scrap Parts Carbodyparts 02A`, `Tyre New 01A`, `Super Furia Wheel 01A`, `Car Engine Block New 01A`, `Scrap Car Bumper 01D`, `Scrap Car Exhaust 01A`, `Battery Car 01A`, `Spraypaint 01A`, `Car Cleaning Bottle 01A`, `Toolbox 01A`).
  - Choosing any part to install puts that physical 3D prop into your hands (collision disabled, attached to `SKEL_SPINE3`, optional upper-body movable carry anim probed via `DOES_ANIM_DICT_EXIST` — never locks walking or camera controls); walk to the target bone on the car and press `[E] / D-Pad Right` (`Fit <Part>`) to bolt it on!
  - Detaching a door, hood, trunk, or tire puts the removed part in your hands so you can carry it away and set it down (`[E] / D-Pad Right: Set Down`) or walk back to re-mount it.
  - Added **Carry Props in Hands** toggle (`ON` by default) in Workshop Settings & VIper Launcher UI, plus **Drop Carried Part** menu action / hotkey (`drop_carried_part`) and automatic clean prop detach/delete on vehicle entry, death, or mod unload.
- **Polish**: Updated Pay 'n' Spray arrival toast to remind players to park right outside the bay so vanilla Pay 'n' Spray doesn't auto-trigger.

## v0.1.0-beta.4

- **NEW — Hood-Up Auto-Mechanic Mode (ON by default, FiveM `jg-mechanic` / `jim-mechanic` style!)**:
  - Simply park any car, step out on foot, walk to the **front hood**, and press **`[E]` / `D-Pad Right`** (`Pop Hood (Start Mechanic Work)`) — OR lift the hood via VIper Trainer / any mod!
  - The moment a stopped vehicle's hood is lifted (`GET_VEHICLE_DOOR_ANGLE_RATIO(veh, 4) > 0.15`) or detached, **Mechanic Mode activates automatically** for that vehicle — walk around its doors, trunk, engine bay, wheels, and exhaust to disassemble, repair, or upgrade!
  - Walking past the driver/passenger doors with the hood closed NEVER shows mechanic prompts, so normal getting in/out of cars is 100% undisturbed.
  - Close the hood (`[E] / D-Pad Right` at the hood -> `Close Hood (Finish Mechanic Work)`) or enter any vehicle to cleanly exit Mechanic Mode with zero prompts and zero background overhead.
- **Zero-Menu-Hunting Garage Arrival Toast & Updated Defaults**:
  - Confirmed `Pay 'n' Spray - Grayson` (`-5746.9, 6637.1, 14.7`, 1.8m from player log) and all 32 Leonida Pay 'n' Spray & Auto Shops are covered; driving/walking into any garage now shows a one-time welcome hint explaining how to pop the hood or clock On Duty.
  - `Garage Only Mode` now defaults to `OFF` so Hood-Up Mechanic Mode works seamlessly anywhere you pop a hood (toggle `Garage Only Mode` ON in Workshop Settings or Launcher UI if you want repairs restricted strictly to the 32 Leonida Mechanic Garages).
  - Keeps ALL `beta3` vehicle-spawn and seated-driver safety invariants intact (`1.0 s` settle grace, stationary `< 0.8 m/s` gate, zero native calls while driving/spawning, never calls `CLEAR_PED_TASKS` while seated).

## v0.1.0-beta.3

- **CRITICAL FIX — Eliminated Spawn-Into-Vehicle Control Lockout**:
  - Starts **Off Duty** by default: when Off Duty, the mod performs **zero** background vehicle queries, **zero** native calls, and **zero** button prompts — completely isolating normal driving, missions, and vehicle spawning.
  - Added a strict **1.0s settle grace (`VEHICLE_SETTLE_MS`)** and stationary check (`speed < 0.8 m/s`) on both vehicle exits and newly appearing vehicle handles so mid-spawn/warping vehicles (e.g., Trainer / Kerosene Spawn & Warp) are **never** touched by a single native during registration.
  - Fixed `cancel_active_job` to **never** call `clear_mechanic_tasks` / `CLEAR_PED_TASKS` when the player enters or spawns into a vehicle, while instantaneously withdrawing all walk-around prompts on vehicle entry.
  - Re-verifies On-Duty, on-foot, menu-closed, garage-zone, and stationary-vehicle guards inside the `[E]` / `D-Pad Right` prompt callback itself.
- **FiveM-Style Mechanic Garages & Go On Duty System (32 Real Leonida Shops)**:
  - Added all **32 verified GTA VI `1.0.2.1` Pay 'n' Spray & Auto Shops** across Leonida (Ocean Beach, Washington Beach, Downtown, Vice Auto Customs, Rideout Customs, Stockyard Speedshop, Lowballers Customs, Euroform Automotive, Port Gellhorn, Ambrosia, Key Lento, and more).
  - **Garage Only Mode (`ON` by default)**: Drive to any Mechanic Garage (or use the new **Mechanic Garages & Teleport** menu) and click **Clock On Duty** to begin taking cars apart and repairing them — no more accidentally dismantling your own car when stepping out on the street! Automatically clocks you Off Duty if you drive/walk away (`> 45 m`).
  - Players who want roadside sandbox repairs can opt out of `Garage Only Mode` in **Workshop Settings** or the VIper Launcher UI.
  - Added a single clean map blip pointing to the nearest Mechanic Garage (toggleable in Settings) plus instant **Teleport to Nearest Mechanic Garage** (brings your vehicle with you!) and **Set GPS Waypoint** actions.

## v0.1.0-beta.2

- **CRITICAL FIX — Eliminated PC & Gamepad Control Lockout**:
  - Removed infinite (`-1`) `TASK_START_SCENARIO_IN_PLACE_HASH` calls with attached `Vehicle:` scenarios (`0x1AADBD34`, `0x26DF0A58`, `0x9B61598C`) and `Ped::face(...)` which could lock player movement and combat controls on both PC and gamepad.
  - Replaced scenario playback with an optional (default OFF) strictly bounded `TASK_CROUCH` (`0x679453DC5EB4A040`, capped `<= 3500 ms`) on low tire work, cleaned up via `TASK::CLEAR_PED_TASKS(ped, true)` + `Ped::clear_tasks()`.
  - Auto-close the Mod Menu (`menu.close()`) whenever starting a timed repair/install action so VIper's menu input blocker releases PC & gamepad controls immediately while the progress bar runs.
  - Removed heavy 650 ms `MenuHandler::tick` row rebuilds and cached vehicle display names by model hash so opening and navigating the menu never stalls the home thread.
  - Replaced `PadButton::X` (`X`/`Square`) & `PadButton::Lb` (`LB`/`L1`) walk-around prompts with a single non-conflicting context prompt (`Key::E` / `PadButton::Right` D-Pad Right, priority `45`) that automatically pauses whenever any menu is open and runs on a lightweight 350 ms heartbeat.
  - Added a built-in **Cancel Job / Clear Ped Tasks (Unstuck)** menu action, unbound hotkey (`clear_mechanic_tasks`), and console command (`mechanic_unstuck`).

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

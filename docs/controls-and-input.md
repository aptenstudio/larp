# Controls, Mouse & Keyboard, DualSense & Trainer Guide

---

## 1. Mouse & Keyboard (`LARP_CONTROLS=native|auto|mnk|pad`)

The default is `native` (below): keys and mouse drive the game's own actions, a controller works beside them, and button prompts follow the last device used. On a game build whose addresses larp does not know, `native` works as `mnk`. `auto` (the stand-in pad from the keys until a controller is used), `mnk` and `pad` are picked under **`F10` → Controls** or with `LARP_CONTROLS`.

Stock `larp` only supported keyboard-as-gamepad buttons with no mouse input. Our **Enhanced Fork (v2+)** adds Raw Input (`WM_INPUT`) mouse camera look, mouse triggers, scroll-wheel cycling, PC keyboard key-cap prompts, and customizable `controls.ini` keybinds.

### Capturing & Releasing the Mouse
- In `auto`, an active physical controller takes priority. Keyboard/mouse mapping returns after the last active pad has been idle for 300 ms, or immediately when it disconnects. `mnk` keeps the configured bindings available regardless of past controller input.
- While captured, every sampled button/trigger press reaches the game, also through a hitch: a press and release between two of the game's reads arrives as one press, several as that many (down, up, down, ...), each mouse wheel notch is a press of its own, and a click whose down and up messages arrive together still counts. A press waits up to 1 s for the game to read it, at most 8 per button. This does not change key bindings or extend mouse movement.
- **Capture mouse:** Wait for startup shader compilation to finish, then **left-click inside the game window** (when no controller is active, or anytime when `LARP_CONTROLS=mnk`).
- **Release mouse:** Press **`F10`** (opens the settings overlay) or **`Alt+Tab`** out of the window.
- **Toggle capture without a menu:** **`F6`** releases the mouse, or captures it again.
- **Look sensitivity:** while the mouse is captured, each press of **`]`** multiplies it by 1.15 and each press of **`[`** divides it by 1.15, so one undoes the other (0.05 to 10). The new value is saved to `controls.ini` as `sensitivity`.

### Default PC Keyboard & Mouse Bindings

| Action | Default Key / Mouse Button | Xbox Equivalent |
|---|---|---|
| **Move / Steer** | `W` `A` `S` `D` | Left Stick |
| **Camera Look / Aim** | **Mouse Movement** *(or `I` `J` `K` `L` by default; rebindable in F10 → Controls)* | Right Stick |
| **Mouse as Right Stick (minigames)** | Hold `Alt` | Right Stick |
| **Shoot / Accelerate (Gas)** | **Left Mouse Button** *(or `X`)* | Right Trigger (`RT`) |
| **Aim / Brake / Reverse** | **Right Mouse Button** *(or `Z`)* | Left Trigger (`LT`) |
| **Sprint** | `Shift` | `L3` |
| **Walk** | Hold `G` | Left Stick pushed part-way (`walk_scale`, 0.4) |
| **Confirm / Accept** | `Enter` | `A` |
| **Jump / Handbrake** | `Space` | `A` |
| **Crouch / Back** | `Ctrl` / `Backspace` | `B` |
| **Melee** | `B` | `X` |
| **Interact / Enter or Exit Vehicle** | `F` or `E` | `Y` |
| **Weapon / Item Wheel** | Hold `Tab` | Left Bumper (`LB`) |
| **Next Inventory Panel** | Middle click while holding `Tab` | `LB` + `RB` |
| **Take Cover** | `Q` or middle click | Right Bumper (`RB`) |
| **Cycle Weapons / D-Pad Left-Right** | **Mouse Scroll Wheel** | D-Pad Left / Right |
| **Look Behind** | `C` | Right Stick Click (`R3`) |
| **Focus / Special** | `CapsLock` *(default; configurable as `focus` in `controls.ini`)* | Left + Right Stick Click (`LS+RS`) |
| **Phone / D-Pad** | `T` for phone, arrow keys for D-pad | D-Pad Up / Down / Left / Right |
| **Map** | `M` or `V` | View |
| **Pause** | `Esc` or `P` | Menu |
| **Larp Settings Menu** | **`F10`** | `View` + `Menu` (`Create` + `Options` on PlayStation), or `LB` + `RB` + `View` |
| **First-person view** *(build 1.0.2.1)* | **`F7`** | — |
| **Larp Performance Overlay** | **`F9`** | — |
| **Borderless Window Toggle** | **`Alt + Enter`** | — |

### Controls profiles
`F10` → Controls starts with a **Controls profile** row. **Classic PC** is the default above and uses the game's **Default** controller scheme. **Modern PC** is the previous built-in layout. Picking a preset replaces the bindings and keeps the mouse options. Editing a binding saves the layout as **Custom**.

Use `profile = classic`, `profile = modern` or `profile = custom` in `controls.ini`. A file with an older or unknown profile name is recognised by its layout: the Classic PC layout loads as Classic PC, anything else as Custom. Existing Classic PC preset files pick up the inventory and puzzle shortcuts automatically. Edited layouts retain their bindings. Some INI names predate the game's Default layout. For example, `sprint` sends Xbox A, `crouch` sends L3, and `reload` sends Xbox B. The table above lists what those buttons do in the game.

### Sharing `F10` settings (export / import)
`F10` → Picture → **Export settings** writes every `F10` setting to `larp-settings-export.ini` beside `settings.ini` and shows it in Explorer; **Import settings** (same tab; `F10` → Display → Menu in the new look) reads such a file chosen in the Windows file dialog and applies it through the menu's own save. The file has `[larp-settings]` (`format`, `version = 1`), `[settings]` (the `settings.ini` options), `[menu]` (the menu's own options and start options) and `[controls]` (profile, mouse options, keyboard driving and, for a Custom profile, every binding). Unknown keys are ignored; invalid values are skipped, and the result line says how many were applied, skipped and ignored and whether some wait for the next start. Never exported or imported: folders and paths (`pipeline_cache_dir`, anything `*_dir` / path / DLL / device-like), and the memory budgets (`stream_budget`, `card_budget`), which depend on the machine. An option fixed by an environment variable or the command line is skipped.

### Vehicle Controls
- **Keyboard driving** (on by default in Classic PC, configurable with `keyboard_driving` in `controls.ini`). At the wheel, `W` / `S` are gas / brake, `A` / `D` steer, `Space` is the handbrake, and `Shift` / `Ctrl` lean. In the Cinematic Camera and other non-gameplay vehicle cameras (body / mod shop menus) `Shift` / `Ctrl` keep their normal bindings, so Classic PC `Ctrl` is **B** (back / exit) there.
- **No vehicle camera auto-center** (`vehicle_auto_center = 0`, or `LARP_VEHICLE_AUTO_CENTER=0`): in a vehicle the camera stays where you left it.
- **`F8`** cycles vehicle camera auto-center between `auto`, `off` and `on`, and saves the choice as `vehicle_auto_center` in `controls.ini`. It works only while the auto-center hook is active (build 1.0.2.1).
- **`F5`** switches on-foot keys on and off. While it's on, keyboard driving and the flight keys are off, so in a vehicle your keys do what they do on foot. It isn't saved, so it is always off when the game starts.

- **Horn / radio / headlights** (Classic PC binds `G`, `Q` and `H`). With keyboard driving enabled, these keys sound the horn, open the radio / vehicle menu, and toggle headlights. While the weapon / item wheel key (`Tab`) is held they keep their on-foot action, so `Tab` + `Q` switches the wheel's panel (RB) on a bike or in a car as it does on foot. For NOS in a boost-equipped vehicle, try the horn key (`G` by default in Classic PC). It sends left-stick click (`LS`) at the wheel; rebind `horn` in `controls.ini` to change it.

- **Pilot-seat flight keys** (Classic PC, configurable with the flight bindings in `controls.ini`). Hold `W` to accelerate or climb in a helicopter and `S` to brake or descend. `A` / `D` work the rudder. To take off in a plane, build speed with `W` and keep it held while pulling the nose up with `Num5` or `K`. `Num8` / `I` lower the nose. `Num4` / `J` and `Num6` / `L` roll left and right. `Num+` / `Num-` are alternate throttle keys and `Num7` / `Num9` are alternate rudder keys. `Space` / `Num0` fire and `G` toggles the landing gear. Turn NumLock on to use the numpad. Mouse buttons keep their trigger inputs unless a flight binding claims them. Set `flight_mouse = 1` (or `LARP_FLIGHT_MOUSE=1`) to control pitch and roll with the mouse in the pilot seat.

These need build 1.0.2.1 (checked at start) and change nothing when left off.

### Puzzle drag (swipe / drag / turn minigames)
When a puzzle shows the **R** stick icon, hold **R** or **Mouse5** and move the mouse in the indicated direction. You can keep the mouse still to hold the angle, or trace a circle to turn the stick. Release the button to center it.

Classic PC uses **Mouse4** for left-stick puzzles. Both drag bindings are editable in F10 or with `left_stick_drag` and `right_stick_drag`. The camera pauses during a drag. With both held, the mouse moves only the stick whose key was pressed last and the other stays where it was left, so two-stick puzzles such as hotwiring are set one stick at a time. `stick_drag_range` (default 400 mouse counts) sets how far you move the mouse to reach the edge of the stick's range.

### Customizing Keybinds & Sensitivity (`controls.ini`)
`controls.ini` is **optional** (defaults work automatically without creating it). To customize bindings or sensitivity:
1. Copy [`docs/controls.example.ini`](controls.example.ini) into your main **`Larp\`** folder and rename it to **`controls.ini`** (next to `options.ini`).
2. Edit any key or sensitivity value and restart the game. The four `right_stick_*` bindings can also be changed live in **F10 → Controls**. They act only while the mouse is idle, and only in mouse & keyboard mode (with `LARP_CONTROLS=pad` the keyboard stand-in pad keeps `I` `J` `K` `L`).

### Keyboard layouts (AZERTY, QWERTZ, Dvorak, Colemak and others)
larp reads letters, digits and punctuation by **where the key is**, not by what is printed on it, so the bindings sit under the same fingers on every layout. On AZERTY the default `W` `A` `S` `D` are the keys printed `Z` `Q` `S` `D`; on QWERTZ `Y` is the key printed `Z`; on Dvorak and Colemak the same physical keys as on QWERTY work. Cyrillic, Greek and other layouts that keep the US key places need nothing either. This holds in every mode (`native`, `auto`, `mnk`) and for keys bound with `F10` → Controls.

- **Names in `controls.ini` and `controls.native.ini`** are the keys of a US keyboard at that place: `W` means the key right of `Q` on a US keyboard, whatever yours prints there. `IntlBackslash` is the extra key left of `Z` on European keyboards.
- **What you see follows your layout:** key-cap prompts, the `F10` Controls page and its hints show what your keyboard prints (`Z` for forward on AZERTY). After switching layouts in Windows, the prompts change the next time the title loads them; `logs\play.log` names the layout and the keys it moves (search `keyboard layout`).
- Function keys, arrows, the numpad, modifiers, `Space`, `Enter`, `Tab`, `Esc` and the navigation keys are the same on every layout and are read as they are.

### Showing PC Key-Cap Button Prompts In-Game
With `LARP_PROMPTS=auto` (the default) and `LARP_CONTROLS=native` (the default) or `auto`, prompts follow the last device you used: key caps after a key, a mouse click or a deliberate mouse movement; PlayStation symbols after a DualSense/DS4; Xbox prompts after another pad. Prompts already on screen (doors, vehicle and quick-time prompts) switch as soon as you change device. With `LARP_CONTROLS=mnk` or `pad`, `auto` is chosen once at start (key caps for `mnk` or when no controller is connected). To force key caps always, set in `Larp\bin\launch.ps1`:
```powershell
$env:LARP_PROMPTS = 'keys'
```

Original exported icon classes follow the live style too, including hint UI that caches a class instead of looking it up again. Consumers that do not execute the UI scripts retain stock Xbox artwork rather than a keyboard-styled snapshot.

### Native Keyboard & Mouse (`LARP_CONTROLS=native`, the default)
`native` makes keys and mouse buttons drive the title's own control actions directly, depending on what the player is doing (on foot, aiming, in a car, on a bike, in a boat, helicopter or plane), instead of pressing buttons on a pretend controller. The bindings come from truekeys (MIT) and live in **`controls.native.ini`**, next to `controls.ini`. If that file is missing, larp writes the default one there once native controls are on (on a build it does not know, nothing is written). Saved changes apply within a second, apart from `[native]`, which is read at start-up only.

- It works only on a game build whose addresses larp knows. Before changing anything, larp checks every address it would hook. If one does not match, nothing is changed, `logs\play.log` says what failed (search `native controls`), and the keys work as with `mnk`.
- `[native]` keys are read by the title itself. Shortly after start-up, larp connects the title's own keyboard to the player's controls and gives each listed action a binding of its own that holds the key. `key:K` presses key `K` the same way, and natively bound mouse buttons work too. A mouse button that is already down when a layer that binds it comes on keeps its `[native]` meaning until you let it go (as a passenger, hold the right button, then `E`: the list stays open); pressed while the layer is on, it is the layer's. The weapon wheel is the exception: while it is open, or was a moment ago, a click never reaches the world behind it. If anything about the title's input setup is not what larp expects, larp binds nothing, says so once in the log, and the keys still drive the actions through the sections.
- **A controller and `[native]`.** You can switch between a controller and the keys at any time (`pad_turn`, below). While the keys and mouse are in use, an action's `[native]` key replaces that action's controller button; press anything on the controller and its buttons drive those actions again. A connected controller always does every action `[native]` does not list, and `pad:` targets add to it.
  - **`keep_pad = on`** (`[options]`, read at start-up, **off by default**) keeps the controller button where the title allows it. The title gives an action one or more bindings. With `keep_pad`, an action with two or more keeps its first one as the game made it, controller button and prompt included, and the key goes on the others. An action with a single binding, or whose other bindings cannot take a key, is replaced as before, and `logs\play.log` names it once (search `keep_pad`). larp never adds a key to a controller binding: the game reads only a binding's first entry, so an added key would do nothing.
  - It is off by default because how many actions have a second binding depends on the game's control layouts, which only a run shows. With it on, look for the `keep_pad` lines in the log: each one names an action whose controller button the key still replaces.
  - **`pad_turn = on`** (`[options]`, read at start-up, **the default**) gives the `[native]` actions to the device in use: press anything on a controller and they are on its buttons again, and they go back to the keys once the keyboard or the mouse is used with the controller at rest (0.3 s). The game keeps each on-screen prompt filed under the button of its action, so larp tells it of every change and it files them again (without that it crashed once a prompt on screen during the change went away). larp also tells it when it binds a key in play (with `pad_turn = off` too). **`pad_turn = off`** keeps the `[native]` actions on their keys for good: the controller no longer does any action `[native]` lists (for example, the pad's `A` no longer jumps, because `JUMP` is on `Space`), which is how `native` worked before. If a hand-over ever crashes the game, `pad_turn = slow` hands one binding over every quarter second and names each in `logs\play.log` (search `pad_turn slow`), so the lines before the crash name the candidates, and `pad_turn_except = ACTION ACTION` leaves those actions on their keys.
- `pad:X` presses a controller input (a button, a trigger or a stick direction) together with a real controller. It never lowers or replaces what the controller holds. While the weapon wheel is open, the mouse moves its pointer (`[mouse] wheel_sensitivity`).
- At start-up, before the `[native]` keys work, `Enter`, `Backspace`, `Y` and the arrow keys act as the controller's `A`, `B`, `Y` and D-pad. Each one stops doing that once a section binds it, and they all stop once the `[native]` keys work, so no key ever does two things at once. If larp gives up binding the `[native]` keys, a key that `[menu]` only aliases to one of them (`Backspace`, the arrows) is the controller's again.
- **Default keys worth knowing** (`controls.native.ini`): `Ctrl` crouches (and dives while swimming) and `Backspace` rests, so crouching next to a bench never starts a rest; in menus `Backspace` goes back. In a helicopter or plane, `I` / `K` pitch the nose down / up and `J` / `L` roll left / right, as `Num8` / `Num5` / `Num4` / `Num6` do (NumLock on), so a keyboard without a numpad can fly. While aiming on foot (right button held), the wheel zooms; scopes and binoculars read different zoom actions, so larp sends both. In a boat, `A` / `D` also work the hot-wiring minigame; on a bicycle, `W` pedals at full strength. `W` held in a vehicle makes the wheel set the throttle level (5% a notch) instead of picking weapons; nothing detects a rev prompt, so hold `W` to use it there.
- With `native`, the arrows, `Page Up`/`Page Down`, `Home`, `End`, `Insert` and `Delete` reach the title with their extended scan codes, so they are not read as numpad keys. Other modes are unchanged.
- **Weapon slots** (`weapon:1`-`weapon:9` on the number keys, `weapon:next` / `weapon:prev` on the wheel): on foot, larp reads the player's inventory every 2 s and equips through the title's own equip function. The keys are 1 unarmed, 2 melee, 3 sidearms, 4 gadgets (binoculars, flashlight, fishing rod), 5 long guns and 6 other firearms and throwables; pressing a key again picks its next item. The wheel steps through unarmed and every weapon (gadgets left out), and zooms instead while a scope or binoculars are up (both of the title's zoom actions, as while aiming). In a vehicle, or when the inventory cannot be read (the log says why, once), the wheel falls back to the title's own next / previous weapon. Known limits:
  - The inventory includes items in storage, so a slot can pick one the player has not carried out. The game's equip check compares an item against a short, fixed list of equipped and holstered slots, not a list of what the player carries, so larp cannot use it to filter the inventory. With `trace_reads = on` the log shows, per inventory change, whether each item is in that list.
  - Unverified: that larp's equip call and the game's own equip calls never run at the same time. larp equips from the game's input thread, as the game's own input does. Not every equip caller in the game has been shown to run on that thread or under the same lock. With `trace_reads = on` the log names the threads involved.
- **The mouse** goes to exactly one place at a time: the camera (larp's direct 1:1 camera, which `native` always uses), the weapon wheel's pointer while the wheel is held, a lockpick minigame's stick, the world map, or a menu. Sensitivity, invert Y, ADS sensitivity, wheel invert and vehicle auto-center (F10 > Controls, F8) apply as in `mnk`. Of `[mouse]`, `wheel_sensitivity` and the `menu_*` keys below are used; any other key the file sets is named once in the log, with where to set it instead.
- **The world map** works with the mouse as in `mnk`: the cursor follows it, a left click sets a waypoint, a drag pans, the wheel zooms, the middle button adds a marker, the right button goes back and the side buttons change tab. `[map]` keys go in front of `[menu]` while it is open.
- **Menu lists** (the pause menu's categories, the settings) move with `W` / `S` or the arrow keys. A controller moves them with the D-pad or the stick, through one list action that `[native]` can give to only one key, so `[menu]` makes `Up` / `Down` also press `W` / `S` (`Up = key:W`). Their own D-pad actions stay on the arrows. `Left` / `Right` are not aliased to `A` / `D`: that would add the stick's slider and shop actions to the arrows' own, a pair no controller sends at once, so a slider could move two steps; a widget that follows only the stick's left / right moves with `A` / `D`.
- **Capture and larp's own keys** behave as in `mnk`: a click captures, focus loss and F10 release, and the map and larp's menu hand the mouse over and back. F5-F10 and Alt stay larp's, so the default `controls.native.ini` binds none of them; `[` and `]` (sensitivity in the other modes) are the car's indicators here, and sensitivity is in `F10`. Keyboard driving and the flight keys of `controls.ini` are `mnk` features; with `native`, the vehicle sections bind the keys.
- **The title's menus** (pause menu, settings, shops, phone) work with the mouse: the item under the pointer gets the focus as the D-pad would move it there (`[mouse] menu_hover`), a left click accepts it, the right click goes back, the wheel moves one row per notch, and the side buttons change tab. With `menu_click_on_item` (on by default) a click on empty space does nothing, so it never accepts whatever happens to be selected; after a wheel notch a click accepts the selected row wherever the pointer is. With `menu_cursor = true` (the default) larp lets the capture go while a menu is up and the Windows cursor is the pointer; the capture comes back on the first move after the menu closes, as after the map, and only if larp had it before. With `menu_cursor = false` the capture stays and the mouse moves a hidden pointer of its own (`menu_pointer_speed`). The focus moves only once a menu has held still for a moment and the pointer moves, so a menu that opens under a resting pointer keeps its own selection. larp's F10 menu over a title menu keeps the mouse for itself.
  The menu mouse is a part of its own: if this game build's menu code is not what larp expects, it stays off (the log says why, once) and the rest of `native` works. Known gaps, as in truekeys: the tab bars of the pause menu, the map and the settings are not in the menus' focus trees, so hovering a tab does not select it (click the side buttons, `Q`, or `E`); in long settings lists the wheel can skip or miss a row; and in some shops the pointer and the selection can disagree (truekeys issue #11).
- **Key-cap prompts.** When `native` shows key caps (`LARP_PROMPTS=keys`, or `auto` with no controller connected at start), each cap is a key from `controls.native.ini`, never from `controls.ini` (that file's keys drive the pretend controller, which `native` does not use). The title draws a prompt as the picture of a controller button and larp redraws those pictures once, so a button can show only one key for every situation: larp draws a key only when it does that button's job everywhere (on foot, in menus and in every vehicle). With the default file that is `Space` (A), `Esc` (Menu), `M` (View), the arrow keys (D-pad up, left, right) and `A` / `D` (left stick left / right). Every other button keeps its controller picture, because its key changes with the situation (left click fires on foot, `W` accelerates in a car), and a single cap would be wrong somewhere. `logs\play.log` lists the caps drawn (search `key-cap prompts show`). A changed `controls.native.ini` is drawn the next time the title loads the prompt pictures again, which may not happen before a restart; `[native]` keys always show as read at start-up.
  - A controller works as in `auto`: the button style is chosen once at start, so with a controller connected at start its own prompts (Xbox, or PlayStation symbols) stay, and key caps are not drawn.
  - Mouse buttons show as `LMB`, `RMB`, `MMB`, `M4`, `M5`, a wheel notch as `MW↑` / `MW↓`. A key with no cap (numpad keys, `F13`-`F24`) leaves the controller picture.
  - Not handled yet: a key per prompt, prompts that stand for two keys (the scroll wheel with a button held, `Left` / `Right`), and following the situation as it changes. The game draws an action's prompt from its first binding, and only from a controller input. While the keys are in use (or always, with `pad_turn = off`), a prompt for an action that `[native]` binds therefore has no button picture at all; once the controller is in use it has its button again. With `keep_pad = on`, such an action keeps its controller picture wherever its first binding is kept. That picture becomes a key cap only where larp draws one for that button (above), so the cap can be another action's key.

#### Reporting a control that does not work
1. Set `trace_reads = on` under `[options]` in `controls.native.ini` and save it. It applies within a second and stays on until you set it back to `off`.
2. Press the key that does nothing (and, for comparison, one that works) a few times, in the situation where it fails.
3. Send `logs\play.log`. Search `trace:` for lines like `trace: JUMP (ID_3F) read 1.000 in state foot, from the title's own mappings`: the action the game read, its value, the player's state, and whether the game's own binding (a controller or a `[native]` key) or larp's stand-in value supplied it. Each action is logged at most once a second. An action missing from the trace was never read as pressed. The trace also names, once each, the threads that the frame step, the mouse look hook and the vehicle camera's auto-centre hook run on. Each weapon-key equip logs the item's slots, and each inventory change logs whether the game's equip check finds each item.
4. Set `trace_reads = off` again. With it off, the trace costs nothing measurable.

---

## 2. PlayStation DualSense / DualSense Edge / DualShock 4

Enhanced `larp.exe` includes **native HID support** over **both USB and Bluetooth** — no third-party remappers needed!

1. **Close DS4Windows and Steam completely** before launching! Both tools intercept or create virtual Xbox controllers that conflict with native HID polling.
2. Connect your DualSense or DualShock 4 via USB or Bluetooth and launch `series-s.cmd` or `series-x.cmd`.
3. **PlayStation Prompts** (`Cross`, `Circle`, `Square`, `Triangle`, `L1`–`R2`, `Touchpad`) activate **automatically** when `LARP_PROMPTS=auto` detects a PlayStation controller.
4. **Full PS5 DualSense Features** activate **automatically** whenever a PlayStation pad is connected — including pads woken from sleep or plugged in **after** `larp` starts (build `1.0.2.1`; Xbox controllers keep stock Xbox rumble and trigger behavior while no PlayStation pad is connected, and with `LARP_CONTROLS=auto`, `LARP_PROMPTS=auto` switches to PlayStation prompts once the pad is used):
   - **Adaptive Triggers** (`LARP_DS_TRIGGERS=1`, default auto): byte-accurate PS5 trigger effects (`Weapon`, `Feedback`, `MultiFeedback`, `Slope`, `Vibration`, `MultiVibration`) on L2 & R2 over USB and Bluetooth. Active triggers are automatically released (`0x05`) and rumble motors stopped when the game exits so triggers do not stay stiff.
   - **Full press at 95%**: 95% of a DualSense trigger's travel reads as fully pressed, with or without adaptive triggers. The Xbox build expects a full pull in places, and DualSense triggers often stop a few percent short of their end (wear, unit variation, or an adaptive-trigger effect's resistance).
   - **R2 Vehicle Throttle Notch** & **PS5 Rumble Curve**: authentic PS5 70% R2 car throttle bump and PS5 dual-motor rumble split.
   - **Dynamic Light Bar**: follows the title's live PS5 light bar effects (e.g. flashing red/blue police lights) unless overridden via `LARP_DS_LIGHTBAR`.
   - **USB Audio Haptics (`PadHaptics`)** (`LARP_DS_HAPTICS=1`, default auto): streams the title's `PadHaptics` submix to channels 3–4 (the actuators) of the 4-channel USB DualSense audio endpoint when connected over USB. Channels 1–2 are zeroed, so the **DualSense built-in speaker stays silent**.
   - **Capacitive Touchpad** (`LARP_DS_TOUCHPAD`, default `auto`/`on`, USB and Bluetooth): on the world map (build `1.0.2.1`), **1-finger drag** pans the map and **2-finger pinch** zooms smoothly around the center reticle; during gameplay, deliberate **4-direction 1-finger swipes** emit D-pad taps (up/down/left/right) with deadzone and duration filtering to ignore accidental thumb brushes. Set `LARP_DS_TOUCHPAD=map` for map pan/pinch only, `split` to also split right-half clicks to `Menu` (left half stays `View`), or `0`/`off` to disable capacitive gestures (physical click stays `View`).
   - **Not with `SDL3.dll`:** the trigger effects and the light bar are sent by larp's own HID reader, which only runs while pads are read through XInput. If `SDL3.dll` is in `Larp\bin\` (or in the folder `LARP_SDL_PATH` names) and starts, SDL becomes the pad source and reads the gamepads it recognizes, a DualSense included, and larp's HID reader is not started, so the triggers and light bar get nothing from the game. `play.log` tells which path is active: `host pads: from SDL <version> (<path>)` means SDL, while `PlayStation pad connected` and `PlayStation pad active: ...` mean the HID reader. To get them, remove or rename `SDL3.dll`, or point `$env:LARP_SDL_PATH` in `launch.ps1` at an empty folder. See #1083 for reading PlayStation pads over HID even with SDL present.
5. **Optional Customization** (live in **`F10 → Controls → Pad`**, or via `Larp\bin\launch.ps1`):
   - **DualSense trigger intensity** (`LARP_DS_TRIGGER_STRENGTH`): scale adaptive trigger strength live between `Strong` (default), `Medium`, `Weak`, or `Off`
   - **DualSense light bar** (`LARP_DS_LIGHTBAR`): switch live between `Dynamic (game)`, `Off`, `Blue`, `Red`, `Amber`, `Magenta`, `White` (or set any `#RRGGBB` hex color in env)
   - **DualSense USB haptics & gain** (`LARP_DS_HAPTICS`, `LARP_HAPTICS_GAIN_DB`): toggle USB actuator haptics and adjust gain (`0` to `+14 dB`, default `+8 dB`) live in `F10 → Controls`
   - `$env:LARP_DS_TRIGGER_RUMBLE = 'wall'` (use rigid wall instead of 28–80 Hz vibration for scalar trigger rumble fallback)
   - `$env:LARP_PROMPTS = 'xbox'` (if you prefer Xbox ABXY icons on a PlayStation pad)

---

## 3. Other Controllers via SDL3 (Switch Pro, 8BitDo, Generic Bluetooth/USB Pads)

Without extra files, `larp.exe` reads pads through **XInput**, which only sees Xbox controllers (and pads that pretend to be one). A Nintendo Switch Pro Controller, 8BitDo pads in Switch/Android mode, or a generic Bluetooth gamepad can work everywhere else in Windows and still do nothing in the game.

`larp.exe` can read those through **SDL3**'s gamepad API. It loads `SDL3.dll` at startup if the file is there; the package does not ship it.

1. Download the official Windows build from the [SDL releases](https://github.com/libsdl-org/SDL/releases): `SDL3-<version>-win32-x64.zip` (larp is built against SDL 3.4's headers; take a 3.4.x or newer release).
2. Extract **`SDL3.dll`** only, into **`Larp\bin\`** (next to `larp.exe`). To keep it somewhere else, set `$env:LARP_SDL_PATH` in `Larp\bin\launch.ps1` to that folder.
3. Start the game as usual. `Larp\logs\play.log` says which reader is in use:
   - without the DLL: `host pads: from XInput, and DualShock 4 / DualSense over HID: SDL3.dll not loaded from …` (with `LARP_DUALSENSE=0`: `host pads: from XInput only …`)
   - with it, when a pad connects: `host pads: connected: <pad name>`
4. As with the DualSense, close Steam (Steam Input) and remappers such as DS4Windows / BetterJoy, so the pad isn't seen twice.

Notes:
- **Button prompts follow the last device used** with `LARP_CONTROLS=native` (the default) or `auto`. A pad read through SDL cannot say it is a PlayStation pad, so it gets Xbox prompts unless a PlayStation pad was seen over HID at start; force the style you want in `launch.ps1`: `$env:LARP_PROMPTS = 'playstation'`. With `LARP_CONTROLS=mnk` or `pad`, prompts are chosen once at start.
- **Input starts once pipeline compilation reaches 100 %**, the same as for any pad.
- **A DualSense read by SDL gets no adaptive triggers or light bar effects** (see section 2). Leave `SDL3.dll` out if you only play with a PlayStation pad.

### Steam Controller (2026 / Gen 2) on Windows

If Steam's desktop layout sends keyboard or mouse input, you can use the controller directly through SDL for the sticks, d-pad and face buttons. Exit Steam, install the Windows x64 SDL3 DLL as described above, connect the controller and start your usual Series S or Series X launcher. SDL 3.4.22 was tested with the wireless puck.

In `Larp\logs\play.log`, `host pads: from SDL` identifies the SDL version and DLL path, and `host pads: connected: <pad name>` confirms LARP opened the controller. The messages can appear in either order.

### Nintendo Layout: Buttons by Printed Letter Instead of Position

SDL reports face buttons **by position**: the bottom button is Xbox **A**, which on a Nintendo pad is printed **B**. So when the game shows "A", you press the button labelled B (and X/Y are swapped the same way). The shoulders, triggers, `+`/`−` and stick clicks already line up (L/R = LB/RB, ZL/ZR = LT/RT, `+` = Menu, `−` = View).

To have the printed letters match the on-screen Xbox letters instead, give SDL a mapping with A↔B and X↔Y swapped. SDL reads `SDL_GAMECONTROLLERCONFIG` from the environment when it starts, and `launch.ps1` only clears `LARP_*` variables, so add this line to `Larp\bin\launch.ps1` next to the other `$env:` lines. It covers the **Nintendo Switch Pro Controller** over Bluetooth (`0500…`) and USB (`0300…`):

```powershell
$env:SDL_GAMECONTROLLERCONFIG = "0500b7e67e0500000920000000006803,Nintendo Switch Pro Controller,a:b1,b:b0,back:b4,dpdown:h0.4,dpleft:h0.8,dpright:h0.2,dpup:h0.1,guide:b5,leftshoulder:b9,leftstick:b7,lefttrigger:a4,leftx:a0,lefty:a1,rightshoulder:b10,rightstick:b8,righttrigger:a5,rightx:a2,righty:a3,start:b6,x:b3,y:b2,misc1:b11,`n0300b7e67e0500000920000000006803,Nintendo Switch Pro Controller,a:b1,b:b0,back:b4,dpdown:h0.4,dpleft:h0.8,dpright:h0.2,dpup:h0.1,guide:b5,leftshoulder:b9,leftstick:b7,lefttrigger:a4,leftx:a0,lefty:a1,rightshoulder:b10,rightstick:b8,righttrigger:a5,rightx:a2,righty:a3,start:b6,x:b3,y:b2,misc1:b11,"
```

- The mapping is SDL's own default for this pad with only `a`/`b` and `x`/`y` exchanged; `` `n `` separates the two lines.
- Other pads have their own GUID (the first field). Take that pad's default SDL mapping and swap the same four entries.
- Remove the line to go back to positional buttons. It is read only at startup.
- Updating larp replaces `launch.ps1`, so add the line again after an update.

---

## 4. Native `mods\` Loader & Trainers (WorldSmith / Z-ROX / Kerosene)

Enhanced `larp.exe` loads `.dll` and `.asi` mods natively at startup — no `xinput1_4.dll` proxy needed:

1. Create a **`mods`** folder inside your `Larp\` folder (`Larp\mods\`).
2. Drop your trainer `.dll` or `.asi` (e.g., `worldsmith.dll`) into `Larp\mods\`.
   - **ViceHook plugins:** a mods folder with `ViceHook.dll` in it is a ViceHook plugin folder. ViceHook loads **every** `.asi` beside it itself (its plugins, such as ViceMenu or Kerosene), from a copy in `%TEMP%` so that Insert can reload them. ViceHook hooks `GetModuleFileName` so that each copy still reports its path in the mods folder, and a plugin finds the files beside its `.asi` there. If that hook cannot be enabled, ViceHook loads the plugins in place instead. So once ViceHook has loaded, larp leaves those `.asi` files to it instead of loading them a second time. If `ViceHook.dll` fails to load, larp loads them itself, as without ViceHook. To have a standalone `.asi` trainer loaded by larp alone, put it in another mods folder, such as `%LOCALAPPDATA%\larp\mods`.
3. **Z-ROX Controller Hold (`LARP_TRAINER=1`):** When `LARP_TRAINER=1` is set, `larp.exe` maps the shared Z-ROX memory page (`0x5A52_4F58_0000`) so navigating the Z-ROX menu on a gamepad pauses D-Pad / A / B / LB / RB inputs in-game automatically.
4. Set `$env:LARP_NO_MODS = '1'` if you want to temporarily boot with all mods disabled.

### Sharing mods on Linux / Proton

LARP also searches `%LOCALAPPDATA%\larp\mods` after `<larp-root>\mods` and `<exe-dir>\mods`. Builds started with the Linux release's `linux/run.sh` use the same Wine/Proton prefix by default (`~/.local/share/larp/pfx`), so they already share this folder. Run `linux/run.sh --print-env` to see the actual `WINEPREFIX`.

For separate prefixes, such as those for different Steam shortcuts, link each prefix's mods folder to the same Linux directory. With the game stopped, set `shared` to your existing mods directory and `prefix` to the prefix used to launch LARP. This example requires GNU coreutils for `ln -sT`:

```bash
shared="/absolute/path/to/shared-mods"
prefix="/absolute/path/to/prefix"  # Steam compatdata's pfx directory, if using Steam
local="$prefix/drive_c/users/steamuser/AppData/Local/larp"
mkdir -p "$local"
ln -sT "$shared" "$local/mods"
```

Repeat for each prefix. `steamuser` is common in Proton; use the actual Windows user and `%LOCALAPPDATA%` path for your prefix if different. If `mods` already exists, preserve or move its contents before creating the link; the command fails rather than replacing an existing directory or link. All linked prefixes can load the same DLLs and ASIs, so only share mods you trust. `LARP_NO_MODS=1` disables LARP's directory-based mod loading.

The Proton container must be able to access the link's target. Keep the shared directory under your home directory if possible. If it is outside the directories the container can see, add its path to `PRESSURE_VESSEL_FILESYSTEMS_RW`. For example, to launch `linux/run.sh` while preserving any existing entries:

```bash
PRESSURE_VESSEL_FILESYSTEMS_RW="${PRESSURE_VESSEL_FILESYSTEMS_RW:+$PRESSURE_VESSEL_FILESYSTEMS_RW:}$shared" linux/run.sh
```

# Usage

**[English](#english)** | **[日本語](#japanese)**

---

<a name="english"></a>
## English

### 1. Prerequisites

- Razer Synapse must **not be running**. Right-click its tray icon and quit (its background services can stay running, that's fine). If Synapse is running at the same time, it independently injects its own key bindings for the same input, causing double input.
- To remap the D-pad, the Hyper Response thumb button, the wheel and the wheel click, turn WinUSB on once — on the Settings tab of the settings page (configui), or by running `winusb\setup-winusb.bat` (needs administrator rights; see "Extra setup step: WinUSB" in `README.md`). While it is on, Razer Synapse can't find the keypad, even with this driver stopped; turn it off there again to use Synapse. Without it, those keep their normal Windows behavior (arrows, Alt, scrolling) and everything else (the analog keys, layer switching from other keys) still works fine. Since v1.1.0 the Interception driver is no longer used.

### 1.5 Folder layout

Everything is resolved relative to wherever `tartarus_driver.exe` itself is — put it in any folder, and the rest lives alongside it:

```
your-folder\
├── tartarus_driver.exe          ← the driver: double-click to run it from the system tray (no console window)
├── tartarus_driver_console.exe  ← the same driver in a console window, showing the input log
├── winusb\                ← setup-winusb.bat / remove-winusb.bat (WinUSB on/off; also from configui's Settings tab, see README.md)
├── config.toml            ← optional; created by configui, or copy config.example.toml and edit it
├── config.example.toml
└── logs\
    └── run.log            ← created automatically the first time you run it
```

`config.toml` and `logs\run.log` don't need to exist beforehand — the driver creates/updates them on its own.

### 2. Running the driver

Since v1.1.0 there are two exes, built from the same code:

- **`tartarus_driver.exe`** — for everyday use. Double-click it: no console window opens, and it runs from a system tray icon (see "System tray mode" below).
- **`tartarus_driver_console.exe`** — opens a console window and shows every key press there, for checking how it behaves.

```powershell
.\tartarus_driver.exe                  # system tray, no console window (same as double-clicking)
.\tartarus_driver_console.exe          # no args: runs in the console until Ctrl+C
.\tartarus_driver_console.exe 30       # a number: runs that many seconds then exits (for testing)
```

Building from source instead, `cargo run` runs the console one:

```powershell
cd tartarus_driver
cargo run --release                          # tartarus_driver_console.exe
cargo run --release -- 30
cargo run --release --bin tartarus_driver    # the tray one
```

- The first line printed (and logged) at startup is always `tartarus_driver vX.Y.Z`, so you can confirm which version you're running (e.g. against the Releases page) without checking the exe's properties.
- On startup, it automatically sends the init command needed to stream analog data without Synapse.
- While running, pressing keys logs to the console of `tartarus_driver_console.exe` and to `logs/run.log` (only to `logs/run.log` for `tartarus_driver.exe`). The actual disk write happens on its own background thread — logging never adds latency to key presses, D-pad/wheel remapping, or Hypershift, no matter how fast you press. `run.log` is also capped at ~5 MiB (it truncates and keeps going rather than growing forever), since `tray` mode is meant to be left running for days.
- `tartarus_driver_console.exe` runs until Ctrl+C or the console window is closed. Unless force-killed (e.g. via Task Manager), any held key is automatically released on shutdown.
- Don't run both exes at once: each would send every key, so keys would come out twice. (Starting `tartarus_driver.exe` a second time is harmless: the second copy exits.)

#### System tray mode (`tray`)

```powershell
.\tartarus_driver.exe                # or double-click it
.\tartarus_driver_console.exe tray   # also works, and drops its console window
```

- Opens no console window, so it runs in the background.
- Also starts configui's web server automatically (no need to launch `configui` separately).
- Double-click the tray icon to open the settings (configui) right away. Right-click it for a menu: "Open settings (configui)", "Open the log folder" (opens `logs`, with `run.log`, in Explorer), a grayed-out "Version: vX.Y.Z" line, "Automatic updates (checked at start)", and "Quit". "Open settings" opens the browser where you can edit and save key assignments (applied automatically within about a second, same as normal mode — no restart needed). "Automatic updates" (ticked when on, the default) turns them on and off: when the tray driver starts, it checks GitHub for a newer release (not again within 6 hours of the last check) and, if there is one, downloads it, puts it in place (`config.toml`, `presets` and `logs` are left alone) and restarts, saying so in a notification. The files it replaced are kept in `update\backup`; configui's Settings tab can put them back ("Go back to it") if the new version has a bug or misbehaves, has a "Check now" button that checks at once (without waiting out the 6 hours), and has an "Open the GitHub page" link. "Quit" performs the same safe shutdown as Ctrl+C (releasing any held key, etc.) before exiting.
- No console output — check `logs/run.log` instead.
- To start it automatically when you sign in to Windows, tick "Start with Windows" on the Settings tab of the settings page (configui). It takes effect right away (no need to Save) and adds `tartarus_driver.exe tray` from the folder the settings page runs from to your account's startup list (no admin rights needed). Untick it to stop. If you move the folder, untick and tick it again so the new location is used — the page tells you when a copy in another folder is registered. It also shows in Task Manager's Startup apps tab as `TartarusDriver`; turning it off there unticks the box too.

#### Debug emulator (`emulate`), no hardware required

```powershell
.\tartarus_driver_console.exe emulate
```

Loads `config.toml` exactly like normal mode, but never touches HID, WinUSB, or the Razer control device — no Tartarus Pro needed at all. Useful for trying out a keymap/actuation change, or just poking at the hysteresis/Hypershift logic, when the device isn't at hand.

Type commands and press Enter:

| Command | Effect |
|---|---|
| `5` | tap key 5: DOWN then UP |
| `5 down` / `5 up` | hold / release key 5 |
| `5 140` | set key 5's raw depth directly to 140 (0-255) — handy for testing an exact `t_on`/`t_off` threshold |
| `hyper` | tap the Hyper Response button: press then release |
| `hyper down` / `hyper up` | hold / release the Hyper Response button |
| `help` | show the command list again |
| `quit` | exit (also releases any key still held) |

It sends real `SendInput` keystrokes just like normal mode, so whatever window has focus will actually receive them — keep focus on a scratch window (Notepad, etc.) while trying it out, not something you don't want to type into.

### 3. Changing key assignments

Key assignments live in `config.toml` (repo root). If it doesn't exist, the driver falls back to the built-in placeholder keymap (same content as `config.example.toml`).

Two ways to edit it:

#### Using the browser config UI (`configui`) — recommended

```powershell
cd tartarus_driver
cargo run --release -- configui
```

Open the URL shown in the console (`http://127.0.0.1:7878/`) in your browser. The menu on the left switches between "Keys", "Sensitivity", "Lighting" and "Settings"; below it are the language list and, at the bottom, the "Save" button, which saves every page at once and shows "Unsaved changes" while something isn't saved yet. The preset list is at the top right of every page. In a narrow window the menu becomes a bar at the top, with the language and "Save" still in it. Longer explanations are behind the small "?" buttons.

The theme is chosen on the "Settings" page, from small pictures drawn in each theme's colors: "Match Windows" (the default: light or dark as Windows is set), "Razer (black × green)", "Dark" and "Light". The browser remembers the choice.

On the "Keys" page, the 20 analog keys, the D-pad, the wheel, middle-click and the "Hyper" thumb button are drawn roughly as on the device, with Default/Layer1/Layer2 tabs above (the D-pad, wheel and Hyper are shared by every layer). Click a key and change it in the editor beside the picture (below it in a narrow window). The arrow keys move to the neighbouring key. A dot on a key marks a change not saved yet. The editor shows the assignment as key caps (`Ctrl` + `C`) and has:

- **Press a key to set** (the large button): click it, then press the key — or several keys at once, e.g. W+A+S+D or Ctrl+W+A — on your **regular keyboard** and let go of all of them, or click / scroll the **mouse**. The keys are sent in the order you pressed them; a × on a key cap removes that key (a Tartarus key would type its remapped key while the driver runs). While it waits, the driver holds on to the whole keyboard, so Alt+F4, Alt+Tab and Win-key combinations can be set too without acting on Windows (it lets go after 30 seconds at most, or as soon as the page stops asking). Win+L and Ctrl+Alt+Del still go to Windows; type `win l` or `ctrl alt delete` in the search box instead.
- **Choose keys**: every key is listed by group under the button. Picking a key adds it to the assignment and picking it again takes it out, so picking several makes a combination: Ctrl (under "Modifiers"), then C gives Ctrl+C. To start over with one key, use "No assignment" first. A layer switch or "No assignment" replaces the whole assignment. The groups are: letters, digits, symbols, modifiers, function keys, numpad, arrows / editing, other (Space, Enter, Tab, Esc, Backspace), media, mouse and layer switch. "Symbols" has every symbol a keyboard types (`` ! " # $ % & ' ( ) * + , - . / : ; < = > ? @ [ \ ] ^ _ ` { | } ~ ``): the driver types it with your keyboard layout, adding Shift when the layout needs it (`{` is Shift+`[`), so `@` works on a Japanese and on a US keyboard alike; "Press a key to set" takes a symbol key as the symbol it types. "Mouse" has the buttons (left/right/middle/back/forward) and the wheel (up/down/left/right — one notch per press). "Layer switch" makes the key switch layers (see section 6).
- **Search**: type `f13`, `volume`, `音量`, `numpad` or `ctrl c` and pick from the list (Enter takes the highlighted one, ↑ / ↓ move). Modifier words in front (`ctrl c`, `ctrl+shift+esc`) make a combination (always the left-hand modifier key); unlike the list, a search replaces the whole assignment. A layer switch or "No assignment" takes none.
- **No assignment** makes the key do nothing; **Undo (this key only)** puts back what is saved for that key.

"Hyper" is set the same way (by default it is "Layer1 while held"). Click "Save" when done.

Switching the language re-translates the page at once and is saved right away (independent of "Save") — it's remembered in `config.toml`'s `[configui]` section. Defaults to English.

To go back to the previous design of the page, write `ui = "classic"` under `[configui]` in `config.toml` and reload the page; delete the line (or write `ui = "new"`) to come back. Both pages edit the same settings, and saving from either keeps the choice.

**Notes**:
- `configui` is not the driver itself — it's only a config editor. It never reads HID data or sends keystrokes.
- Saving overwrites `config.toml` wholesale. If `tartarus_driver` is already running, it picks up the change automatically within about a second — no restart needed.
- It's easiest to close the config page (Ctrl+C) before running the normal driver (running both at once is harmless — `configui` just waits as a web server — but keeping them separate avoids confusion).

#### Presets, and importing from Razer Synapse 4

At the top right of every page is a "Preset" list with a "⋯" button (in the classic page, at the right of the tab row). A preset is a whole set of settings — keys, sensitivity and lighting — and the pulldown switches between them; picking one applies it at once. "Save" saves the page into the preset in use. The "⋯" menu has:

- **New preset…** — starts from the settings on screen and is applied right away.
- **Rename…** / **Delete** — the last preset can't be deleted.
- **Import…** — a profile exported from Razer Synapse 4 (`.synapse4`), or a preset file exported here (`.tartarus.json`). Every profile in a Synapse file becomes a preset and the first one is applied. From Synapse come the key assignments of the Standard layer (to Default) and the Hypershift layer (to Layer1), shortcuts with Ctrl/Shift/Alt/Win, mouse buttons, "Disable" (to No assignment), the D-pad and wheel, and the Hyper Response button (its Synapse name is `KEY_LEFT_ALT`; when the file doesn't assign it, it keeps your current setting), with symbol keys such as `SEMICOLON` / `HYPEN` (to `;` / `-`) and the numeric keypad; lighting, sensitivity and Layer2 keep your current settings. Anything that can't come across — macros, Caps Lock (key11's default in Synapse), Hypershift assignments of the D-pad / wheel, … — is listed after the import. The Synapse format isn't documented by Razer; this follows miko2756's fork and hasn't been checked against every Synapse version. Synapse 3 files aren't supported (export them again from Synapse 4).
- **Export…** — saves the settings on screen as `<name>.tartarus.json` in your Downloads folder, to back up or share. (Exporting to Synapse's own format isn't supported.)

Presets are kept as `presets\<name>.json` next to `config.toml` (`presets\active.txt` remembers which one is in use); the first time, one is made from your current `config.toml`. The driver itself still only reads `config.toml` — applying a preset writes it there. The display language isn't part of a preset.

#### Editing `config.toml` directly

Copy `config.example.toml` to `config.toml` and edit the values. Valid key names (case-insensitive):

- Single digits: `"0"`–`"9"`
- Single letters: `"A"`–`"Z"`
- Function keys: `"F1"`–`"F24"`
- D-pad directions: `"LEFT"` / `"UP"` / `"RIGHT"` / `"DOWN"`
- Others: `"SPACE"` `"ENTER"` `"TAB"` `"ESCAPE"` `"BACKSPACE"` `"LSHIFT"` `"RSHIFT"` `"LCTRL"` `"RCTRL"` `"LALT"` `"RALT"` `"LWIN"` `"RWIN"` `"HOME"` `"END"` `"PAGEUP"` `"PAGEDOWN"` `"INSERT"` `"DELETE"`
- Symbols (new in v1.1.0): the symbol itself, e.g. `"@"` `"["` `"{"` `"-"` `"~"` — any of ``! " # $ % & ' ( ) * , - . / : ; < = > ? @ [ \ ] ^ _ ` { | } ~``, and `"PLUS"` for `+` (since `+` joins a combination, e.g. `"LCTRL+PLUS"`). Typed with the keyboard layout of the window in front, with Shift added when needed. In TOML, `"` and `\` must be written `"\""` and `"\\"` (or `'"'` and `'\'`)
- Media: `"MEDIA_PLAY_PAUSE"` `"MEDIA_STOP"` `"MEDIA_NEXT"` `"MEDIA_PREV"` `"VOLUME_MUTE"` `"VOLUME_DOWN"` `"VOLUME_UP"`
- Mouse (new in v1.1.0): `"MOUSE_LEFT"` `"MOUSE_RIGHT"` `"MOUSE_MIDDLE"` `"MOUSE_BACK"` `"MOUSE_FORWARD"` (held while the key is held), `"WHEEL_UP"` `"WHEEL_DOWN"` `"WHEEL_LEFT"` `"WHEEL_RIGHT"` (one notch per press)
- Layer switch (new in v1.1.0): `"LAYER1_HOLD"` `"LAYER2_HOLD"` `"LAYER1_TOGGLE"` `"LAYER2_TOGGLE"` `"LAYER_NEXT"` — see section 6
- Numpad (new in v1.1.0): `"NUMPAD0"`–`"NUMPAD9"` `"NUMPAD_PLUS"` `"NUMPAD_MINUS"` `"NUMPAD_MULTIPLY"` `"NUMPAD_DIVIDE"` `"NUMPAD_DECIMAL"` — the keypad's own keys, which a game can tell apart from the main row
- No assignment (new in v1.1.0): `"NONE"` — the key does nothing (cannot take modifiers)

**Modifier combinations (every key, new in v1.1.0)**: join modifiers and a key with `+`, e.g. `key05 = "LCTRL+C"` or `key06 = "LCTRL+LSHIFT+ESCAPE"`, and in `[dpad]` / `[wheel]` / `[middle_click]` / `[hypershift]` e.g. `up = "LCTRL+UP"` (each wheel notch then sends Ctrl+↑) or `key = "LCTRL+F13"`. Modifiers are `LCTRL` `RCTRL` `LSHIFT` `RSHIFT` `LALT` `RALT` `LWIN` `RWIN`, each at most once (configui always writes the left-hand ones). Several ordinary keys can be combined too, e.g. `"W+A+S+D"` or `"LCTRL+W+A"` (up to 6 besides modifiers, none twice): the modifiers go down first, then the keys in the order written, and they come up in reverse. A `LAYER*` name combines with nothing.

An unrecognized key name falls back to the built-in default for that one key, with a warning in `logs/run.log` (the driver never crashes over this).

### 4. Adjusting sensitivity (actuation point)

Use configui's "Sensitivity" panel, or `config.toml`'s `[actuation]` section, to change the depth at which a key registers as pressed ("Actuation point" on the page, `t_on` in the file) and released ("Release point", `t_off`) — raw 0-255 values, default `t_on=100`/`t_off=80`. `t_off` must be less than `t_on`; a combination that violates this falls back to the built-in defaults for both. This has no effect on responsiveness (it's just a threshold — the cost of the comparison itself doesn't change).

### 5. Changing lighting (LED)

Configure via configui's "Lighting (LED)" panel, or `config.toml`'s `[lighting]` section.

```toml
[lighting]
effect = "static"       # none (don't change) | off | static | breathing | spectrum | wave | reactive
color = "FF6A00"         # RRGGBB hex, used by static/breathing/reactive
brightness = 255         # 0-255
wave_direction = "left"  # left | right, used by wave
reactive_speed = 2       # 1-4, used by reactive
```

With `effect = "none"` (the default, same as omitting the section), the driver never sends any lighting command, leaving the device's current state untouched (whatever effect was last set is stored on the device itself). Any other value gets (re-)sent once every time the driver starts (no effect on responsiveness — it's sent once or twice at startup, unrelated to the key-input main loop).

**Hardware verification status (2026-07-21)**: `off`/`static`/`spectrum` visually confirmed. `breathing`/`wave`/`reactive` use the same command shape so likely work, but aren't individually confirmed yet. If it doesn't light up as expected, check for a `Lighting: ...` line in `logs/run.log`, and whether `WARNING: failed to send lighting ...` appears. Per-key individual color control is not implemented.

**Layer indicator (v1.1.0)**: configui's "Layer Indicator" panel, or `[layer_indicator]` in `config.toml` (`enabled = true`, `mode = "lamp"`, `default_lamps = []`, `layer1_lamps = ["orange"]`, `layer2_lamps = ["blue"]`, `layer1_color = "FF6000"`, `layer2_color = "00A0FF"`). It shows on the keypad which layer is in use; `mode` says where: `"lamp"` (the default) lights the side lamps listed for the layer in use, Default included — the side of the keypad has three, `"orange"`, `"green"` and `"blue"`, any number of which can be listed — and they all go out when the driver quits; `"keys"` turns the key lighting static in that layer's color, and back on Default (and when the driver quits) it returns to the `[lighting]` effect, or to `spectrum` when that is `"none"`; `"both"` does both. The Tartarus V2 and V2 Pro (experimental) are assumed to work the same way (not tried on real ones). The `color` setting of earlier versions is no longer used and is ignored. Each switch logs `Layer indicator: ...` in `logs/run.log`, with the keypad's answer.

### 6. Layer switching and the "Hyper Response" thumb button

**Changed in v1.1.0**: switching between `[keys.default]` / `[keys.layer1]` / `[keys.layer2]` is no longer tied to the "Hyper Response" thumb button (next to the D-pad, labeled "D" in Razer's manual). Any key — an analog key, a D-pad direction, the wheel, middle click or the Hyper button — can be assigned one of these (configui's "Layer Switch" category):

| Name | configui | Effect |
|---|---|---|
| `"LAYER1_HOLD"` / `"LAYER2_HOLD"` | Layer1 / Layer2 while held | That layer while the key is held; released, back to the layer before |
| `"LAYER1_TOGGLE"` / `"LAYER2_TOGGLE"` | Toggle Layer1 / Layer2 on each press | Each press switches to that layer, or back to Default if already on it. Release does nothing |
| `"LAYER_NEXT"` | Next layer on each press | Each press: Default → Layer1 → Layer2 → Default → …. Release does nothing |

The Hyper button itself is set like any other key, in `config.toml`'s `[hypershift]` section:

```toml
[hypershift]
key = "LAYER1_HOLD"   # the default: Layer1 while held (the original behavior)
```

It can also be a normal key, a media key or a mouse action (e.g. `key = "LALT"`, which is what the old "modifier key" mode did). A `config.toml` from before v1.1.0 (`mode` / `switch_style` / `layer_count` / `modifier_key`) keeps working: it is read as the matching key — momentary → `LAYER1_HOLD`, toggle with 2 layers → `LAYER1_TOGGLE`, toggle with 3 layers → `LAYER_NEXT`, `modifier_key` mode → that key — and saving from `configui` rewrites it in the new form.

The button physically sends an Alt keycode. With WinUSB set up (section 1), the driver reads the button directly and Windows never sees that Alt, whatever the button is assigned — and a real keyboard's Alt (Alt+Tab, Alt+F4, …) is never touched. Without WinUSB, the button is just a plain Alt key and can't be reassigned. (Before v1.1.0 this went through Interception, or a `WH_KEYBOARD_LL` hook when Interception wasn't installed; both are gone.)

### 7. Anti-cheat-protected games

Some games ignore this driver's input entirely, or refuse to launch while it's running — **confirmed on real hardware**: Valorant (Riot Vanguard) works fine, Apex Legends (Easy Anti-Cheat) does not accept any input from this driver. Administrator privileges don't change this. The cause is intentional anti-cheat behavior, not a bug in this driver: `SendInput` (how this driver, and virtually every remapping/macro tool, sends keystrokes) carries an OS-level "synthetic input" signal that some anti-cheat engines specifically detect and discard; third-party kernel drivers like Interception (used before v1.1.0; the driver now uses Windows' own WinUSB instead) have also been reported to trigger some engines' launch-block checks. There is no reliable workaround for an EAC-protected title — this is deliberate anti-cheat design (see README's "Extra setup step" section for more detail, including an account-risk note). Don't reach for a hardware adapter or virtual-controller-based workaround instead — that's not a safe substitute either, and for some titles it's a bannable-by-policy device regardless of whether it's technically detected (e.g. Apex Legends' Respawn explicitly bans Cronus Zen/Titan Two-class adapters as of March 2026, permanently and without appeal). If a specific game doesn't respond to this driver, this is almost certainly why — it's not worth spending time debugging further.

### 8. Troubleshooting

| Symptom | Check |
|---|---|
| Analog keys do nothing | Confirm Synapse's GUI is really closed (`Get-Process \| Where ProcessName -match 'Razer\|Synapse'` should show no GUI-looking process). Unplugging/replugging the device can also help |
| Analog keys work in Notepad/most apps but not in one specific game | Likely that game's anti-cheat blocking synthetic input — see section 7 above. Not fixable from this driver's side |
| D-pad/thumb button/wheel act as plain arrow keys/Alt/scroll (not remapped) | Check the startup log for `WARNING: WinUSB isn't set up` or a `[winusb] not in use (...)` line. With the keypad plugged in, press "Turn WinUSB on" on configui's Settings tab (or run `winusb\setup-winusb.bat` as administrator, then restart the driver). Its log is `%TEMP%\tartarus-winusb-setup.log` |
| Razer Synapse doesn't find the Tartarus Pro, even with this driver stopped | WinUSB is on: while it is, Windows doesn't see the keypad's D-pad/wheel interfaces as a keyboard and mouse, and Synapse can't find it. Press "Turn WinUSB off" on configui's Settings tab (or run `winusb\remove-winusb.bat`). Turn it on again to remap the D-pad/thumb button/wheel with this driver |
| The keypad stops working after the PC wakes from sleep, or after unplugging it | In `tray` mode it reconnects on its own within a few seconds (`logs\run.log` shows `Reconnecting to the keypad: ...`; the log from before the reconnect is kept as `logs\run-before-restart.log`). When started from a console, start it again |
| Held keys repeat too fast/slow | Repeat follows Windows' keyboard settings (Control Panel > Keyboard: "Repeat delay" / "Repeat rate"), like a real keyboard |
| Saved in `configui` but nothing changed | Wait ~1s — the running driver picks up `config.toml` changes automatically. Check `logs/run.log` for `config.toml reloaded` (or a `WARNING: ... keeping the previous settings` if the file has a syntax error) |
| No tray icon in `tray` mode | Check `logs/run.log` for `[tray] WARNING: ...` (window class registration / window creation / icon add failure). Right after an Explorer restart, try relaunching `tray` |
| Some keys in `config.toml` stay at their default | Check `logs/run.log` for `WARNING: config.toml [...] is not a recognized key name`. See section 3 above for valid key names |
| A real keyboard/mouse started behaving oddly | WinUSB is only bound to the Tartarus Pro's own interfaces (VID 0x1532/PID 0x0244, interfaces 0 and 2), and the driver hooks nothing. If this still happens, it's a bug; please save `logs/run.log` for investigation |
| Lighting was configured but nothing changes | Check `logs/run.log` for a `Lighting: effect set to "..."` line (if missing, `[lighting]`'s `effect` is still `"none"`, or the config wasn't loaded). A `WARNING: failed to send lighting ...` means the HID write itself failed |

### 9. Tartarus V2 (experimental)

The driver also recognizes the Razer Tartarus V2 (PID `0x022B`); this support was built without a real V2 and has never been tried on one (see the README). In short:

- Turn WinUSB on (Settings tab of `configui`, or `winusb\setup-winusb.bat`): on the V2 **every key** is read through it, so without it nothing is remapped. While it is on, the V2 types nothing unless the driver is running.
- Keys are found by what they type out of the box (key01 = `1` … key20 = Space, thumb button = Left Alt), so undo any assignments stored in the keypad itself by Synapse first.
- Set keys, the D-pad, the wheel, the thumb button and layers as for the Pro. The Sensitivity tab is hidden and `[actuation]` doesn't apply; `configui` shows "Tartarus V2 · experimental" in its title bar.
- If the keys don't respond, turn WinUSB off. The startup log says `Tartarus V2 (PID 0x022b) found. Its support is EXPERIMENTAL ...`, followed by the first raw reports (`[winusb] raw keyboard report: ...`) and any of an unexpected shape (`... report of an unexpected shape ...`) — that log is what is needed to fix the support.

### 10. Tartarus V2 Pro (experimental)

The driver also recognizes the Razer Tartarus V2 Pro (PID `0x02EB`); this support was built without a real V2 Pro and has never been tried on one (see the README). In short:

- Turn WinUSB on (Settings tab of `configui`, or `winusb\setup-winusb.bat`): the V2 Pro's keys, stick and thumb buttons are all read through it, so without it nothing is remapped. While it is on, the V2 Pro types nothing unless the driver is running.
- Its 27 keys are key01–key27 (`[keys.*]`, rows of 6, 6, 6, 5 and 4 as on the picture in `configui`), with depths: the Sensitivity tab and `[actuation]` work as on the Pro. Measuring depths works from the tray driver's settings page only.
- The stick is the four directions of `[dpad]`; the top thumb button is `[hypershift]`; the middle and bottom thumb buttons and the stick press are `[thumb]` (`middle`, `bottom`, `stick_press`, nothing by default).
- The layer indicator shows the layer with the key lighting only.
- If the keys don't respond, turn WinUSB off. The startup log says `Tartarus V2 Pro (PID 0x02eb) found. Its support is EXPERIMENTAL ...`, then `[v2pro] driver mode set` and the first raw reports (`[winusb] raw V2 Pro input report: ...`); a key id the driver doesn't know is logged as `input id ... is not a known key`. That log is what is needed to fix the support.

---

<a name="japanese"></a>
## 日本語

### 1. 前提条件

- Razer Synapseは**起動していないこと**。タスクトレイのアイコンを右クリックして終了しておく(バックグラウンドサービス自体は残っていて問題ない)。同時に動いていると、Synapse自身も同じ入力に対して独自のキー割り当てを注入するため、二重入力になる。
- 十字キー・Hyper Response(親指ボタン)・ホイール・ホイールクリックの割り当てを変えるには、WinUSB を1回入れる。設定画面(configui)の「設定」タブから入れるか、`winusb\setup-winusb.bat` を実行する(管理者権限が必要。`README.md`の「追加のセットアップ: WinUSB」を参照)。入れている間は、このドライバーを止めていても Razer Synapse がキーパッドを認識しない。Synapse を使うときは同じところで外す。入れなくても、それらが Windows の普通の動き(矢印キー・Alt・スクロール)のままになるだけで、それ以外の機能(アナログキー、ほかのキーでのレイヤー切り替え)は問題なく動く。v1.1.0 から Interception ドライバーは使わない。

### 1.5 フォルダ構成

すべてのファイルは`tartarus_driver.exe`自身の場所を基準に解決される。どこのフォルダに置いてもよく、必要なものは全部その隣に並ぶ:

```
好きなフォルダ\
├── tartarus_driver.exe          ← 本体。ダブルクリックするとコンソール窓を出さずにタスクトレイで動く
├── tartarus_driver_console.exe  ← 同じ本体を、入力ログを表示するコンソール窓つきで動かす版
├── winusb\                ← setup-winusb.bat / remove-winusb.bat(WinUSB を入れる・外す。configui の「設定」タブからもできる。README.md参照)
├── config.toml            ← 任意。configuiで作成するか、config.example.tomlをコピーして編集
├── config.example.toml
└── logs\
    └── run.log            ← 初回起動時に自動作成
```

`config.toml`と`logs\run.log`は事前に用意しなくてよい(ドライバが自動で作成・更新する)。

### 2. ドライバを起動する

v1.1.0 から、同じ中身の exe が2つある:

- **`tartarus_driver.exe`** — ふだん使う版。ダブルクリックすると、コンソール窓を出さずにタスクトレイで動く(下の「タスクトレイモード」を参照)。
- **`tartarus_driver_console.exe`** — コンソール窓を開き、キーを押すたびのログをそこに表示する版。動作の確認用。

```powershell
.\tartarus_driver.exe                  # タスクトレイで動く(ダブルクリックと同じ)
.\tartarus_driver_console.exe          # 引数なし: Ctrl+Cを押すまでコンソールで動く
.\tartarus_driver_console.exe 30       # 数字を渡すとその秒数だけ動いて自動終了(テスト用)
```

ソースからビルドする場合、`cargo run` はコンソール版を動かす:

```powershell
cd tartarus_driver
cargo run --release                          # tartarus_driver_console.exe
cargo run --release -- 30
cargo run --release --bin tartarus_driver    # タスクトレイ版
```

- 起動時に最初に表示・記録される行は必ず`tartarus_driver vX.Y.Z`なので、exeのプロパティを確認しなくても、今動いているバージョンをReleasesページと照合できる。
- 起動直後に、Synapseなしでアナログデータを流すための初期化コマンドを自動送信する。
- 実行中はキーを押すと、`tartarus_driver_console.exe` ではコンソールと`logs/run.log`に、`tartarus_driver.exe` では`logs/run.log`だけにログが出る。実際のディスク書き込みは専用のバックグラウンドスレッドで行われるため、どれだけ速くキーを押しても、キー入力・十字キー/ホイールのリマップ・Hypershiftの反応速度にログ処理が影響することはない。`run.log`自体も約5MiBで頭出しして書き続ける仕組み(無限に肥大化しない)なので、`tray`モードで何日も動かし続けても問題ない。
- `tartarus_driver_console.exe` はCtrl+Cを押すか、コンソール窓を閉じるまで動き続ける。強制終了(タスクマネージャーでの「タスクの終了」など)でない限り、終了時に押しっぱなしのキーがあれば自動的に離す処理が入る。
- 2つの exe を同時に動かさないこと。両方がキーを送るので、キーが2回ずつ入る(`tartarus_driver.exe` を2回起動するのは問題ない。2つ目はすぐ終了する)。

#### タスクトレイモード (`tray`)

```powershell
.\tartarus_driver.exe                # ダブルクリックでもよい
.\tartarus_driver_console.exe tray   # これでも動く(コンソール窓は切り離す)
```

- コンソール窓を出さないので、バックグラウンドで動かせる。
- 同時に`configui`のWebサーバーも自動で起動している(別途`configui`を起動する必要はない)。
- タスクトレイのアイコンをダブルクリックすると、すぐに設定(configui)が開く。右クリックすると「設定を開く (configui)」「ログのフォルダーを開く」(`run.log` のある `logs` フォルダーをエクスプローラーで開く)「バージョン: vX.Y.Z」(グレー表示、クリック不可)「自動アップデート (起動時に確認)」「終了」のメニューが出る。「設定を開く」でブラウザが開き、そのままキー割り当てを編集・保存できる(通常起動時と同様、約1秒以内に自動反映される。再起動不要)。「自動アップデート」(オンのときはチェックが付く。既定はオン)で自動アップデートを切り替える。オンの間は、トレイのドライバーが起動したときに GitHub に新しいリリースがないかを確かめ(前に確かめてから 6 時間は確かめない)、あればダウンロードして入れ替え(`config.toml`・`presets`・`logs` には触れない)、起動し直して通知で知らせる。入れ替えたファイルは `update\backup` に残り、新しい版に不具合や誤作動があったときは configui の設定タブの「この版に戻す」で戻せる。設定タブには、6 時間の待ちに関係なくすぐに確かめる「今すぐ確認」と、「GitHub のページを開く」もある。「終了」を選ぶと、Ctrl+Cと同じ安全な終了処理(押しっぱなしキーの解放など)を行ってから終了する。
- ログはコンソールに出ないため`logs/run.log`を確認する。
- Windows にサインインしたときに自動で起動したいときは、設定画面(configui)の「設定」タブにある「Windows 起動時に開始」にチェックを付ける。すぐに反映され(「保存」は要らない)、設定画面を動かしているフォルダーの`tartarus_driver.exe tray`が、このアカウントのスタートアップに登録される(管理者権限は要らない)。やめるときはチェックを外す。フォルダーを移動したときは、チェックを外して付け直すと新しい場所に変わる(別のフォルダーの exe が登録されているときは画面に案内が出る)。タスク マネージャーの「スタートアップ アプリ」にも`TartarusDriver`として出て、そこで無効にするとチェックも外れた表示になる。

#### デバッグ用エミュレータ (`emulate`)、実機不要

```powershell
.\tartarus_driver_console.exe emulate
```

通常モードと同じく`config.toml`を読み込むが、HID・WinUSB・Razerコントロールデバイスには一切触れない — Tartarus Proが手元になくても動く。キーマップ/感度設定を変えて試したいときや、ヒステリシス・Hypershiftのロジックだけ触って確認したいときに使う。

コマンドを入力してEnter:

| コマンド | 効果 |
|---|---|
| `5` | key5をタップ(DOWN→UP) |
| `5 down` / `5 up` | key5を押しっぱなし/離す |
| `5 140` | key5の生の深度を直接140(0-255)に設定 — `t_on`/`t_off`のしきい値ちょうどをテストしたいときに便利 |
| `hyper` | Hyper Responseボタンをタップ(押して離す) |
| `hyper down` / `hyper up` | Hyper Responseボタンを押しっぱなし/離す |
| `help` | コマンド一覧を再表示 |
| `quit` | 終了(押しっぱなしのキーがあれば解放してから終了) |

通常モードと同じく本物の`SendInput`キー入力を送るため、その時フォーカスされているウィンドウに実際にキーが入力される。試す間はメモ帳など、打ち込まれても困らないウィンドウにフォーカスを置いておくこと。

### 3. キー割り当てを変える

`config.toml`(リポジトリルート)にキー割り当てが書かれている。存在しない場合はビルトインのプレースホルダーキーマップ(`config.example.toml`と同じ内容)にフォールバックする。

編集方法は2つ:

#### ブラウザ設定画面(`configui`)を使う — 推奨

```powershell
cd tartarus_driver
cargo run --release -- configui
```

コンソールに表示されるURL(`http://127.0.0.1:7878/`)をブラウザで開く。左のメニューで「キー割り当て」「キー感度」「ライティング」「設定」を切り替える。その下に言語の選択欄があり、いちばん下の「保存」ボタンで全ページの内容をまとめて保存する(保存していない変更があるあいだは「保存していない変更があります」と出る)。プリセットの選択欄は、どのページでも右上にある。ウィンドウが狭いときは、メニューが上の帯に移る(言語と「保存」もそこにある)。長い説明は小さな「?」を押したときだけ出る。

テーマは「設定」のページで、それぞれの色で描いた小さな見本から選ぶ。「Windows に合わせる」(既定。Windows のライト/ダークの設定に従う)、「Razer(黒×緑)」「ダーク」「ライト」の4つ。選んだテーマはブラウザーが覚えている。

「キー割り当て」のページには、20個のアナログキー・十字キー・ホイール・中クリック・親指の「Hyper」ボタンが実機におおよそ似せた配置で並び、上のタブで通常/Layer1/Layer2を切り替える(十字キー・ホイール・Hyper はどのレイヤーでも共通)。図のキーをクリックすると、図の横(狭いウィンドウでは下)の編集欄で変えられる。矢印キーで隣のキーに移れる。キーの右上の点は、まだ保存していない変更のしるし。編集欄には今の割り当てがキーの形(`Ctrl` + `C`)で大きく出て、次の操作ができる:

- **キーを押して設定**(大きなボタン): 押してから、**普通のキーボード**で割り当てたいキーを押して離すか、**マウス**をクリック/ホイール操作する。複数のキーを同時に押すと(例: W+A+S+D、Ctrl+W+A)、すべて離した時点でまとめて割り当て、押した順に送る。キーの形の × で、そのキーを外せる。ドライバ動作中に Tartarus のキーを押すと置き換え後のキーが入るので注意。待っている間はドライバーがキーボードの入力をすべて受け取るので、Alt+F4・Alt+Tab・Win キーとの組み合わせも、Windows に反応させずに設定できる(長くても30秒、またはページからの問い合わせが途切れたらすぐに受け付けを終える)。Win+L と Ctrl+Alt+Del は Windows が先に受け取るので、検索欄に `win l`・`ctrl alt delete` のように入れて設定する。
- **キーを選ぶ**: ボタンの下に、英字・数字・記号・修飾キー・ファンクションキー・テンキー・矢印・編集・その他(Space・Enter・Tab・Esc・BackSpace)・メディア操作・マウス・レイヤー切り替えの分類ごとにすべてのキーが並ぶ。キーを選ぶと割り当てに加わり、もう一度選ぶと外れるので、複数選ぶと組み合わせになる(「修飾キー」の左Ctrl、続けて C で Ctrl+C)。1つのキーから選び直すときは、先に「割り当てなし」を押す。レイヤー切り替えと「割り当てなし」は、割り当て全体を置き換える。「記号」にはキーボードで打てる記号がすべてある(`` ! " # $ % & ' ( ) * + , - . / : ; < = > ? @ [ \ ] ^ _ ` { | } ~ ``)。ドライバーが今のキーボード配列で打ち、配列で Shift が要る記号(`{` など)は Shift も押すので、日本語配列でも英語配列でも同じように使える。「キーを押して設定」で記号のキーを押すと、その記号として入る(Shift+`[` なら `{`)。「マウス」にはボタン(左・右・中・戻る・進む)とホイール(上・下・左・右。1回押すと1目盛り)がある。「レイヤー切り替え」を選ぶと、そのキーでレイヤーを切り替える(6. を参照)。
- **検索**: `f13`・`音量`・`volume`・`テンキー`・`ctrl c` のように入れると候補が出るので、選ぶ(Enter で選択中の候補、↑ / ↓ で移動)。前に修飾キーの名前を付けると(`ctrl c`、`ctrl+shift+esc`)、組み合わせになる(修飾キーは常に左側のキー)。一覧と違い、検索で選ぶと割り当て全体が置き換わる。レイヤー切り替えと「割り当てなし」には付けられない。
- **割り当てなし** でそのキーを何もしないキーにし、**元に戻す(このキーだけ)** で、そのキーだけ保存してある割り当てに戻す。

「Hyper」も同じように設定する(既定は「押している間 Layer1」)。終わったら「保存」を押す。

言語を切り替えると、その場でページ全体が翻訳され、すぐに保存される(「保存」ボタンとは別)。`config.toml`の`[configui]`セクションに記録される。既定は英語。

以前のデザインの画面に戻すには、`config.toml` の `[configui]` に `ui = "classic"` と書いて、ページを読み込み直す。その行を消す(または `ui = "new"` にする)と、新しい画面に戻る。どちらの画面でも設定の中身は同じで、どちらから保存してもこの選択はそのまま残る。

**注意点**:
- `configui`はドライバ本体ではない。設定画面を出すだけで、HID読み取りやキー送信は一切行わない。
- 保存すると`config.toml`を丸ごと書き換える。`tartarus_driver`が既に動いている場合、約1秒以内に自動で変更を反映する(再起動は不要)。
- 設定画面は終了(Ctrl+C)してから、通常起動のドライバを動かす、という順番が分かりやすい(同時に動かしても害はないが、`configui`側は単にWebサーバーとして待機するだけ)。

#### プリセットと、Razer Synapse 4 からの読み込み

どのページでも右上に、「プリセット」の選択欄と「⋯」ボタンがある(以前の画面ではタブの並びの右端)。プリセットは、キー割り当て・キー感度・ライティングをまとめた一式の設定で、選択欄で切り替えるとすぐに反映される。「保存」は、今使っているプリセットに画面の内容を保存する。「⋯」のメニューでは次のことができる。

- **新しいプリセット…** — 今の画面の設定をもとに作り、すぐに使い始める。
- **名前を変える…** / **削除** — 最後の1つは削除できない。
- **読み込む…** — Razer Synapse 4 で書き出したプロファイル(`.synapse4`)か、ここで書き出したプリセットのファイル(`.tartarus.json`)を読み込む。Synapse のファイルに入っているプロファイルはそれぞれプリセットになり、最初のものに切り替わる。Synapse から移せるのは、Standard レイヤー(→ 通常レイヤー)と Hypershift レイヤー(→ Layer1)のキーの割り当て、Ctrl/Shift/Alt/Win との組み合わせ、マウスのボタン、「無効」(→ 割り当てなし)、十字キーとホイール、Hyper Response ボタン(Synapse での名前は `KEY_LEFT_ALT`。ファイルで割り当てていなければ今の設定のまま)。`SEMICOLON` や `HYPEN` のような記号のキー(→ `;` や `-`)とテンキーも移せる。ライティング・キー感度・Layer2 は今の設定のまま。移せないもの(マクロ、key11 の Synapse での既定の Caps Lock、十字キーやホイールの Hypershift の割り当てなど)は、読み込んだあとに一覧で知らせる。Synapse のファイルの形は Razer が公開していないため、miko2756 さんのフォークの読み込み方に合わせており、すべての Synapse の版で確かめたものではない。Synapse 3 のファイルには対応していない(Synapse 4 で書き出し直す)。
- **書き出す…** — 今の画面の設定を`<名前>.tartarus.json`としてダウンロード フォルダーに保存する(控えや共有に)。Synapse の形式での書き出しには対応していない。

プリセットは`config.toml`の隣の`presets\<名前>.json`に保存される(使っているものは`presets\active.txt`に記録)。初めて開いたときに、今の`config.toml`から1つ作られる。ドライバー本体が読むのは今までどおり`config.toml`だけで、プリセットを使うとその内容が`config.toml`に書き込まれる。画面の表示言語はプリセットに含まれない。

#### `config.toml`を直接編集する

`config.example.toml`をコピーして`config.toml`にリネームし、値を書き換えてもよい。使える値(キー名)は以下のいずれか(大文字小文字は区別しない):

- 数字1文字: `"0"`〜`"9"`
- アルファベット1文字: `"A"`〜`"Z"`
- ファンクションキー: `"F1"`〜`"F24"`
- 十字キー用: `"LEFT"` / `"UP"` / `"RIGHT"` / `"DOWN"`
- その他: `"SPACE"` `"ENTER"` `"TAB"` `"ESCAPE"` `"BACKSPACE"` `"LSHIFT"` `"RSHIFT"` `"LCTRL"` `"RCTRL"` `"LALT"` `"RALT"` `"LWIN"` `"RWIN"` `"HOME"` `"END"` `"PAGEUP"` `"PAGEDOWN"` `"INSERT"` `"DELETE"`
- 記号(v1.1.0で追加): 記号そのもの。例: `"@"` `"["` `"{"` `"-"` `"~"`。``! " # $ % & ' ( ) * , - . / : ; < = > ? @ [ \ ] ^ _ ` { | } ~`` のどれでもよく、`+` だけは `"PLUS"` と書く(`+` は組み合わせのつなぎに使うため。例: `"LCTRL+PLUS"`)。前面のウィンドウのキーボード配列で打ち、要るときは Shift も押す。TOML では `"` と `\` は `"\""` と `"\\"`(または `'"'` と `'\'`)と書く
- メディア: `"MEDIA_PLAY_PAUSE"` `"MEDIA_STOP"` `"MEDIA_NEXT"` `"MEDIA_PREV"` `"VOLUME_MUTE"` `"VOLUME_DOWN"` `"VOLUME_UP"`
- マウス(v1.1.0で追加): `"MOUSE_LEFT"` `"MOUSE_RIGHT"` `"MOUSE_MIDDLE"` `"MOUSE_BACK"` `"MOUSE_FORWARD"`(キーを押している間ボタンも押したまま)、`"WHEEL_UP"` `"WHEEL_DOWN"` `"WHEEL_LEFT"` `"WHEEL_RIGHT"`(1回押すと1目盛り)
- レイヤー切り替え(v1.1.0で追加): `"LAYER1_HOLD"` `"LAYER2_HOLD"` `"LAYER1_TOGGLE"` `"LAYER2_TOGGLE"` `"LAYER_NEXT"` — 6. を参照
- テンキー(v1.1.0で追加): `"NUMPAD0"`〜`"NUMPAD9"` `"NUMPAD_PLUS"` `"NUMPAD_MINUS"` `"NUMPAD_MULTIPLY"` `"NUMPAD_DIVIDE"` `"NUMPAD_DECIMAL"` — テンキー側のキー(ゲームでは上の段の数字・記号と区別される)
- 割り当てなし(v1.1.0で追加): `"NONE"` — 押しても何も起きない(修飾キーは付けられない)

**修飾キーとの組み合わせ(すべてのキー、v1.1.0で追加)**: 修飾キーとキーを`+`でつなぐ。例: `key05 = "LCTRL+C"`、`key06 = "LCTRL+LSHIFT+ESCAPE"`。`[dpad]`・`[wheel]`・`[middle_click]`・`[hypershift]` でも、例えば `up = "LCTRL+UP"`(ホイールなら1目盛り回すごとに Ctrl+↑ を送る)や `key = "LCTRL+F13"` と書ける。修飾キーは`LCTRL` `RCTRL` `LSHIFT` `RSHIFT` `LALT` `RALT` `LWIN` `RWIN`で、それぞれ1回まで(`configui` は常に左側のキーで書く)。普通のキー同士も組み合わせられる。例: `"W+A+S+D"`、`"LCTRL+W+A"`(修飾キー以外は6個まで、同じキーは1回まで)。修飾キーを先に押し、次に書いた順にキーを押し、離すときは逆の順。`LAYER*` はほかのキーと組み合わせられない。

存在しないキー名を書いた場合、そのキーだけビルトインの既定値にフォールバックし、`logs/run.log`に警告が出る(ドライバが落ちることはない)。

### 4. 感度(アクチュエーションポイント)を変える

`configui`の「感度」パネル、または`config.toml`の`[actuation]`セクションで、キーを押したと判定する深さ(画面では「押したと判定する深さ」、ファイルでは`t_on`)と離したと判定する深さ(「離したと判定する深さ」、`t_off`)を変更できる(0-255の生値、既定は`t_on=100`/`t_off=80`)。`t_off`は`t_on`より小さい値にする必要があり、この制約に違反する組み合わせは両方ともビルトインの既定値にフォールバックする。反応速度には影響しない(この設定は「どのくらい押し込んだら反応するか」のしきい値であり、判定処理自体の負荷は変わらない)。

### 5. ライティング(LED)を変える

`configui`の「ライティング (LED)」パネル、または`config.toml`の`[lighting]`セクションで設定する。

```toml
[lighting]
effect = "static"       # none(変更しない) | off | static | breathing | spectrum | wave | reactive
color = "FF6A00"         # RRGGBB 16進数、static/breathing/reactiveで使用
brightness = 255         # 0-255
wave_direction = "left"  # left | right、waveで使用
reactive_speed = 2       # 1-4、reactiveで使用
```

`effect = "none"`(既定・セクション省略時も同じ)の場合、ドライバはライティングコマンドを一切送信せず、デバイス側の現在の状態(前回設定した効果は本体に保存されている)をそのまま維持する。それ以外を指定すると、ドライバ起動時に毎回そのコマンドを送信する(反応速度への影響なし — 起動時に1〜2回送るだけで、キー入力のメインループとは無関係)。

**実機検証状況(2026-07-21)**: `off`/`static`/`spectrum`は目視確認済み。`breathing`/`wave`/`reactive`は同じコマンド形状のため動作する可能性が高いが未個別確認。期待通りに光らない場合は`logs/run.log`の`Lighting: ...`行、および`WARNING: failed to send lighting ...`が出ていないか確認。per-key単位で1キーずつ違う色を指定する機能は未実装。

**レイヤー表示(v1.1.0)**: configui の「レイヤー表示」パネル、または `config.toml` の `[layer_indicator]`(`enabled = true`、`mode = "lamp"`、`default_lamps = []`、`layer1_lamps = ["orange"]`、`layer2_lamps = ["blue"]`、`layer1_color = "FF6000"`、`layer2_color = "00A0FF"`)で設定する。今どのレイヤーを使っているかがわかるように光らせる。どこで示すかは `mode` で決める。`"lamp"`(既定)は、今のレイヤー(通常レイヤーも)に書いた側面のランプが点き、ドライバーを終了するとすべて消える。側面のランプは `"orange"`・`"green"`・`"blue"` の 3 つで、いくつでも書ける。`"keys"` はキーの照明がそのレイヤーの色(static)になり、通常レイヤーに戻ると(ドライバーを終了したときも)`[lighting]` の光り方に戻る(`"none"` のときは `spectrum`)。`"both"` は両方。Tartarus V2・V2 Pro(試験的)も同じように動くものとしている(実機では試していない)。前の版の `color` はもう使わず、書いてあっても無視する。切り替えるたびに `logs/run.log` に `Layer indicator: ...` とキーパッドの返事が出る。

### 6. レイヤーの切り替えと「Hyper Response」ボタン

**v1.1.0で変更**: `[keys.default]` / `[keys.layer1]` / `[keys.layer2]` の切り替えは、本体左上の「Hyper Response」ボタン(D-padの隣、Razer公式の名称は"D")専用ではなくなった。アナログキー・十字キー・ホイール・中クリック・Hyper ボタンのどれにでも、次のどれかを割り当てられる(`configui`では「レイヤー切り替え」のカテゴリ):

| 名前 | `configui`での表示 | 動作 |
|---|---|---|
| `"LAYER1_HOLD"` / `"LAYER2_HOLD"` | 押している間 Layer1 / Layer2 | 押している間そのレイヤー。離すと前のレイヤーに戻る |
| `"LAYER1_TOGGLE"` / `"LAYER2_TOGGLE"` | 押すたびに Layer1 / Layer2 に切替 | 押すたびにそのレイヤーへ。すでにそのレイヤーなら通常レイヤーに戻る。離しても何も起きない |
| `"LAYER_NEXT"` | 押すたびに次のレイヤー | 押すたびに 通常→Layer1→Layer2→通常→…。離しても何も起きない |

Hyper ボタン自体も、ほかのキーと同じように`config.toml`の`[hypershift]`セクションで設定する:

```toml
[hypershift]
key = "LAYER1_HOLD"   # 既定: 押している間 Layer1(もとからの動き)
```

普通のキー・メディアキー・マウス操作も割り当てられる(例: `key = "LALT"`。前の「キーを送る」モードと同じ)。v1.1.0より前の`config.toml`(`mode` / `switch_style` / `layer_count` / `modifier_key`)もそのまま使える。対応するキーとして読み込み(押している間だけ → `LAYER1_HOLD`、2レイヤーの押すたびに切替 → `LAYER1_TOGGLE`、3レイヤーの押すたびに切替 → `LAYER_NEXT`、キーを送るモード → そのキー)、`configui`で保存すると新しい書き方に置き換わる。

ボタンは実際には Alt のキーコードを送る。WinUSB をセットアップしていれば(1. を参照)、ドライバーがボタンを直接読むので、何を割り当てていてもその Alt は Windows に届かず、実キーボードの Alt(Alt+Tab、Alt+F4 など)にも一切触れない。WinUSB が無いときは、ボタンはただの Alt キーのままで、割り当ては変えられない。(v1.1.0 より前は Interception、それが無いときは`WH_KEYBOARD_LL`フックを使っていたが、どちらもなくなった。)

### 7. アンチチート導入済みのゲームについて

一部のゲームでは本ドライバの入力が全く効かない、またはドライバを動かしたままだとゲーム自体が起動しないことがある — **実機で確認済み**: Valorant(Riot Vanguard)は問題なく動作するが、Apex Legends(Easy Anti-Cheat)は本ドライバからの入力を一切受け付けない。管理者権限にしても変わらない。これは本ドライバの不具合ではなく、意図的なアンチチートの仕様: `SendInput`(本ドライバ、および事実上全てのリマップ/マクロツールが使うキー送信の仕組み)にはOSレベルで「合成された入力」であることを示す情報が付随しており、一部のアンチチートエンジンはこれを検知して意図的に無視する。Interception(v1.1.0 より前に使っていた。今は Windows 標準の WinUSB を使う)のようなサードパーティ製カーネルドライバ自体が、一部のエンジンの起動ブロック判定のトリガーになったという報告もある。EAC保護下のタイトルに対する確実な回避策は無い(意図的なアンチチート設計のため。詳細とアカウントリスクについての注意はREADME.mdの「追加のセットアップ」参照)。ハードウェア変換アダプタや仮想コントローラー方式への切り替えも安全な代替にはならない — 技術的に検知されるかどうかとは別に、一部のタイトルでは検知有無を問わずポリシーとしてこの種のデバイスを禁止している(例: Apex LegendsはRespawnが2026年3月よりCronus Zen/Titan Two系アダプタを恒久・異議申し立て不可のBAN対象と明言)。特定のゲームだけ本ドライバに反応しない場合、ほぼ確実にこれが原因であり、それ以上デバッグしても解決しない。

### 8. トラブルシューティング

| 症状 | 確認すること |
|---|---|
| アナログキーが何も反応しない | Synapseのタスクトレイアイコンが本当に閉じているか確認(`Get-Process \| Where ProcessName -match 'Razer\|Synapse'`でGUIプロセスが出ないこと)。デバイスの抜き差しも有効な場合がある |
| メモ帳など大抵のアプリでは動くが特定のゲームだけ反応しない | そのゲームのアンチチートが合成入力をブロックしている可能性が高い — 上記7を参照。本ドライバ側での解決策は無い |
| 十字キー/親指ボタン/ホイールが普通の矢印キー・Alt・スクロールのまま(割り当てが効かない) | 起動時ログに`WARNING: WinUSB isn't set up`や`[winusb] not in use (...)`が出ていないか確認。キーパッドを接続した状態で、configui の「設定」タブの「WinUSB を入れる」を押す(または`winusb\setup-winusb.bat`を管理者で実行し、ドライバを起動し直す)。セットアップのログは`%TEMP%\tartarus-winusb-setup.log` |
| このドライバーを止めていても Razer Synapse が Tartarus Pro を認識しない | WinUSB が入っている。入れている間は、十字キー・ホイールのインターフェースを Windows がキーボード・マウスとして扱わないため、Synapse が見つけられない。configui の「設定」タブの「WinUSB を外す」を押す(または`winusb\remove-winusb.bat`を実行する)。このドライバーで十字キー・親指ボタン・ホイールの割り当てを変えるときは、また入れる |
| スリープからの復帰後や、キーパッドを抜き差ししたあとに効かなくなる | `tray`モードなら数秒で自動でつなぎ直す(`logs\run.log`に`Reconnecting to the keypad: ...`が出る。つなぎ直す前のログは`logs\run-before-restart.log`に残る)。コンソールから起動した場合は起動し直す |
| 押したままのキーのリピートが速すぎる/遅すぎる | リピートは普通のキーボードと同じく、Windows のキーボード設定(コントロールパネル > キーボード の「表示までの待ち時間」「表示の間隔」)に従う |
| `configui`で保存したのに反映されない | 約1秒待つ — 動作中のドライバは`config.toml`の変更を自動で拾う。`logs/run.log`に`config.toml reloaded`(構文エラーがある場合は`WARNING: ... keeping the previous settings`)が出ているか確認 |
| `tray`モードでタスクトレイにアイコンが出ない | `logs/run.log`に`[tray] WARNING: ...`が出ていないか確認(ウィンドウクラス登録・ウィンドウ作成・アイコン追加のいずれかの失敗)。Explorerの再起動直後などは再度`tray`を起動し直す |
| `config.toml`の一部のキーだけ既定値のままになる | `logs/run.log`に`WARNING: config.toml [...] は認識できないキー名です`が出ていないか確認。使えるキー名の一覧は本ファイルの3節を参照 |
| 実キーボード/実マウスの動きが変になった | WinUSB を割り当てるのは Tartarus Pro 自身のインターフェース(VID 0x1532/PID 0x0244 のインターフェース 0 と 2)だけで、ドライバーはフックも使わない。それでも問題が起きた場合はバグなので、`logs/run.log`を保存して調査する |
| ライティングを設定したのに光り方が変わらない | `logs/run.log`に`Lighting: effect set to "..."`が出ているか確認(出ていなければ`[lighting]`の`effect`が`"none"`のまま、または設定が読み込まれていない)。`WARNING: failed to send lighting ...`が出ていればHID書き込み自体が失敗している |

### 9. Tartarus V2(試験的)

Razer Tartarus V2(PID `0x022B`)も認識する。ただし実機なしで作った対応で、V2 の実機では一度も試していない(README を参照)。要点は次のとおり。

- WinUSB を入れる(`configui` の「設定」タブ、または `winusb\setup-winusb.bat`)。V2 では **すべてのキー**を WinUSB 経由で読むので、入れないと何も割り当てが変わらない。入れている間は、ドライバーが動いていないと V2 を押しても何も入力されない。
- キーは出荷時に入力する文字で見分ける(キー01 = `1` … キー20 = Space、親指ボタン = 左 Alt)。Synapse で本体に割り当てを書き込んでいる場合は、先に元に戻しておく。
- キー・十字キー・ホイール・親指ボタン・レイヤーは Pro と同じように設定する。「キー感度」タブは出ず、`[actuation]` は使われない。`configui` の見出しの横に「Tartarus V2・試験的」と出る。
- キーが反応しないときは WinUSB を外す。起動時のログに `Tartarus V2 (PID 0x022b) found. Its support is EXPERIMENTAL ...` と出て、そのあとにキーパッドから最初に届いたデータ(`[winusb] raw keyboard report: ...`)と、想定と違う形のデータ(`... report of an unexpected shape ...`)が続く。対応を直すにはこのログが必要になる。

### 10. Tartarus V2 Pro(試験的)

Razer Tartarus V2 Pro(PID `0x02EB`)も認識する。ただし実機なしで作った対応で、V2 Pro の実機では一度も試していない(README を参照)。要点は次のとおり。

- WinUSB を入れる(`configui` の「設定」タブ、または `winusb\setup-winusb.bat`)。V2 Pro のキー・スティック・親指ボタンはすべて WinUSB 経由で読むので、入れないと何も割り当てが変わらない。入れている間は、ドライバーが動いていないと V2 Pro を押しても何も入力されない。
- 27 個のキーはキー01〜キー27(`[keys.*]`。`configui` の図のとおり 6・6・6・5・4 個の段)で、押し込みの深さつき。「キー感度」タブと `[actuation]` は Pro と同じように使える。深さの測定は、トレイのドライバーの設定画面からだけ使える。
- スティックは `[dpad]` の 4 方向、上の親指ボタンは `[hypershift]`、中と下の親指ボタンとスティックの押し込みは `[thumb]`(`middle`・`bottom`・`stick_press`。既定は割り当てなし)。
- レイヤー表示は、キーの照明だけで示す。
- キーが反応しないときは WinUSB を外す。起動時のログに `Tartarus V2 Pro (PID 0x02eb) found. Its support is EXPERIMENTAL ...` と出て、`[v2pro] driver mode set` と、最初に届いたデータ(`[winusb] raw V2 Pro input report: ...`)が続く。ドライバーが知らないキーの番号は `input id ... is not a known key` と出る。対応を直すにはこのログが必要になる。

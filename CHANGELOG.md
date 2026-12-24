# Changelog

**[English](#english)** | **[日本語](#japanese)**

---

<a name="english"></a>
## English

### v1.1.0

- **Changed**: two exes are now built. `tartarus_driver.exe` opens no console window — double-click it and it runs from the system tray (started with no argument it goes to the tray). `tartarus_driver_console.exe` is the previous behavior: it runs in a console window and shows the input log there (`emulate` and the numbered test runs are for this one). `run-tray.bat` is no longer needed and was removed.
- **Added**: every key — the analog keys, the D-pad, the wheel's up / down / click and Hyper Response — can now send a modifier combination, e.g. `key05 = "LCTRL+C"`, `"LCTRL+LSHIFT+ESCAPE"`, `[dpad] up = "LCTRL+UP"`, `[wheel] up = "LCTRL+UP"` or `[hypershift] key = "LCTRL+F13"` (modifiers: `LCTRL` `RCTRL` `LSHIFT` `RSHIFT` `LALT` `RALT` `LWIN` `RWIN`) — or several ordinary keys at once, e.g. `"W+A+S+D"` or `"LCTRL+W+A"` (up to 6 besides modifiers). Modifiers are pressed first and released last, the keys in the order written (released in reverse); in `configui` the modifier checkboxes always use the left-hand key, and "Press to set" takes every key held together, once all are let go — while it waits, the driver holds on to the keyboard (a low-level hook, released after 30 s at most or as soon as the page stops asking), so Alt+F4, Alt+Tab and Win-key combinations can be set without closing the browser or acting on Windows (Win+L and Ctrl+Alt+Del can't be held back); two keys sharing a modifier keep it held until both are released. Existing single-key configs work unchanged. `LWIN`/`RWIN` are also new assignable keys.
- **Added**: mouse actions are assignable like keys — `MOUSE_LEFT` / `MOUSE_RIGHT` / `MOUSE_MIDDLE` / `MOUSE_BACK` / `MOUSE_FORWARD` (held while the key is held) and `WHEEL_UP` / `WHEEL_DOWN` / `WHEEL_LEFT` / `WHEEL_RIGHT` (one notch per press), as a new "Mouse" category in `configui`. They combine with modifiers too (e.g. `LCTRL+WHEEL_UP`).
- **Added**: `"NONE"` (No Assignment) makes a key do nothing. In `configui` it is the first item of the key category list. It takes no modifiers.
- **Changed**: layer switching is no longer a setting of the Hyper Response button. A new "Layer Switch" category can be assigned to any key — analog keys, D-pad, wheel, middle click and Hyper: `LAYER1_HOLD` / `LAYER2_HOLD` (that layer while held), `LAYER1_TOGGLE` / `LAYER2_TOGGLE` (each press switches to it, or back to Default) and `LAYER_NEXT` (each press: Default → Layer1 → Layer2 → Default). The Hyper button is now assigned like any other key (`[hypershift] key = "LAYER1_HOLD"`, the default, behaves as before), so `configui`'s Hyper Shift row (mode / switch style / layer count / modifier key) is gone. An existing `config.toml` with the old `[hypershift]` settings is read as the matching key automatically; saving from `configui` rewrites it in the new form.
- **Changed**: `configui` now shows the analog keys, D-pad, wheel and middle-click as one picture laid out like the device, with Default/Layer1/Layer2 tabs. Click a key to edit it below — including modifier checkboxes for analog keys — or use the new "Press to set" button and press the key (with modifiers) on your regular keyboard, or click / scroll the mouse. Button and column sizes no longer change with the display language, the live depth numbers in the Sensitivity table no longer shift its columns, the live depth bars update about 60 times a second instead of about 7 (and the observed max no longer misses a quick press between two updates), and several Japanese labels were reworded to read naturally. Key names are shown with friendly, per-language labels (e.g. `MEDIA_PLAY_PAUSE` → "Play / Pause" / 「再生 / 一時停止」; the config file format is unchanged), and long assignments shrink or wrap to stay inside the keys of the picture. In the picture, the D-pad (except "∧" on up), the wheel and the Hyper button (now round) carry no caption; the wheel area is titled "Wheel" with ▲ / ● / ▼ beside its up, click and down keys. The previous table view is still available via the "Layout / Table" switch; it now also uses the layer tabs, and modifiers can be set on each row the same way as in the layout view. The whole page now fits on one screen: the language switch and the Save button in a top bar, "Keys" / "Sensitivity" / "Lighting" tabs attached to the top of the settings panel, and longer explanations behind "?" buttons. In a narrow window the editor moves below the picture and the page scrolls, while the language switch and Save stay visible.
- **Added**: the Sensitivity tab of `configui` has a Layout / Table switch too. The layout view shows the 20 analog keys as on the device (key20 right after key19), each with its `t_on / t_off` (in color when the key has its own). While measuring, each key fills up as it is pressed, with lines for `t_on` (solid) and `t_off` (dashed), and while it counts as pressed its fill and edge turn green and the solid line dark green (so do the depth bars beside the picture and in the table). Click a key to change its thresholds beside the picture. The Layout / Table switch is in the same place on both tabs, even when only one of them needs a scrollbar.
- **Added**: closing or reloading the `configui` tab (or the whole browser) with changes not yet saved with "Save" now asks for confirmation first. Switching the language doesn't count, since it is saved on its own right away.
- **Changed**: in Japanese, an assignment that wraps inside a key of the `configui` picture now breaks between phrases (e.g. 「次の / レイヤー」) instead of in the middle of a word.
- **Changed**: tidied the keys around the 01–19 grid in the `configui` picture: the wheel box now lines up with the top and bottom of the bottom two rows, and Hyper Response, the D-pad and key20 sit in one row below the grid, centered on the same line with even gaps.
- **Changed**: on the Sensitivity tab of `configui`, the shared t_on / t_off fields now sit right after their labels instead of being spread out with large gaps (and wrap neatly in a narrow window).
- **Changed**: `configui` no longer shows the cryptic names `t_on` / `t_off`: the thresholds are called "Actuation point" / "Release point" (「押したと判定する深さ」/「離したと判定する深さ」) on the page, in its help texts and in the save error messages. `config.toml` still uses `t_on` / `t_off`.
- **Changed**: the tray menu's "Check for updates" now opens this fork's releases page (github.com/puripuriprintf/open-tartarus-driver/releases).
- **Added**: double-clicking the tray icon opens the settings (configui). A right-click shows the menu as before, where "Open settings" is now in bold; a single left click no longer opens it.
- **Added**: a "Start with Windows" checkbox on `configui`'s Settings tab starts the tray driver (`tartarus_driver.exe tray`) when you sign in to Windows. It uses your account's startup list (no admin rights) and takes effect right away, without Save. If a copy in another folder is registered, the page says so; ticking the box again points it at this folder.
- **Added**: presets in `configui`. A "Preset" pulldown at the right of the tab row switches between whole sets of settings (keys, sensitivity, lighting) and applies the one picked at once; "Save" saves into the preset in use. The "⋯" menu has New, Rename, Delete, Import and Export. Presets are kept in a `presets` folder next to `config.toml`; the first one is made from your current settings. Ported from miko2756's fork (commit 6826af6).
- **Added**: import from Razer Synapse 4. Import a profile exported from Synapse 4 (`.synapse4`): the Standard and Hypershift layers' key assignments (to Default and Layer1), shortcuts with Ctrl/Shift/Alt/Win, mouse buttons, "Disable", the D-pad and the wheel come across, each profile as a preset. Anything that can't (macros, Caps Lock, …) is listed afterwards; lighting, sensitivity and Layer2 keep your current settings. The Hyper Response button (`KEY_LEFT_ALT` in Synapse) comes across too, and keeps your current setting when the file doesn't assign it; symbol keys such as `SEMICOLON` / `HYPEN` and the numeric keypad come across as `;` / `-` and the new numpad keys. Export saves the settings on screen as a `.tartarus.json` file, which Import reads back. Exporting to Synapse's format isn't supported. Ported from the same commit.
- **Changed**: `configui` is easier to use: number fields with a wide range (the Actuation / Release points, also per key, and the lighting brightness) have a slider beside them, the page's text can no longer be selected by dragging (text boxes still can), "Press to set" lines up under the key category list, the "?" help texts are shorter and plainer and stay inside the window, the message after ticking "Start with Windows" is gone (the box shows the result), and messages (saved, imported, errors, …) now float at the bottom right in full instead of being cut off in the top bar — click one to close it; all but errors also close by themselves after a few seconds.
- **Changed**: while `configui` measures key depths, the Tartarus types nothing — analog keys, D-pad, wheel and the Hyper button are all paused (keys already held are let go first), so pressing keys to measure them can't set anything off. This works whether `configui` runs inside the tray driver or as its own process.
- **Changed (needs a one-time setup)**: the D-pad, the Hyper Response thumb button, the wheel and the wheel click are now read through **WinUSB**, the driver that ships with Windows, instead of the third-party Interception kernel filter, which kernel-level anti-cheat flags. Run `winusb\setup-winusb.bat` once (as administrator, with the keypad plugged in) to bind WinUSB to the keypad's two interfaces; `winusb\remove-winusb.bat` undoes it. Without it those inputs keep their normal Windows behavior (arrows, Alt, scrolling). Interception, its DLL and the Alt hook used without it are gone, so a regular keyboard's Alt (Alt+Tab, Alt+F4, …) is never touched any more; you can uninstall Interception. Read this way, the D-pad's switches chatter when let go (one release arrived as several quick release/press pairs, so one press typed the key several times), so a release of the D-pad, Hyper or the wheel click only counts once it has lasted 30 ms; presses are not delayed. Ported from miko2756's fork (commit 27d31f2). Not yet confirmed on real hardware with this fork.
- **Added**: a "Settings" tab in `configui` (after Keys / Sensitivity / Lighting) with "Start with Windows" (moved there from the tab row) and a WinUSB switch: it shows whether WinUSB is on and turns it on or off with the same scripts (Windows asks for administrator rights; the tray driver then reconnects by itself). While WinUSB is on, Razer Synapse can't find the Tartarus Pro even with this driver stopped, so the switch makes going back to Synapse easy.
- **Added**: keyboard symbols can be assigned: `"@"`, `"["`, `"{"`, `"-"`, `"~"` and every other symbol a keyboard types (`"PLUS"` for `+`), and the numeric keypad's own keys (`"NUMPAD0"`–`"NUMPAD9"`, `"NUMPAD_PLUS"`, `"NUMPAD_MINUS"`, `"NUMPAD_MULTIPLY"`, `"NUMPAD_DIVIDE"`, `"NUMPAD_DECIMAL"`). The driver types a symbol with the keyboard layout of the window in front and adds Shift when that layout needs it, so `"@"` works on a Japanese and a US keyboard alike. In `configui` the "Basic" category is now "Keyboard", with a second dropdown beside it for "Letters", "Digits", "Symbols", "Modifiers", "Function keys", "Numpad", "Arrows / editing" and "Other"; "Press to set" takes a symbol key as the symbol it types (Shift+`[` gives `{`).
- **Added**: in `tray` mode the keypad reconnects on its own after the PC wakes from sleep (Windows resets USB devices, which left the driver holding dead connections) or after it is unplugged and plugged back in: the driver notices, starts a fresh copy of itself and exits; the new copy waits for the keypad and sets everything up again within a few seconds. The previous run's log is kept as `logs\run-before-restart.log`. `tray` mode now also waits for the keypad if it isn't plugged in yet, instead of exiting, and only one copy runs at a time. Ported from miko2756's fork (commit d61846b).
- **Added**: key auto-repeat. Keys sent by the driver now repeat while held, at the Windows keyboard "Repeat delay" / "Repeat rate", like a real keyboard (before, a held key was typed only once). Modifiers don't repeat; for `LCTRL+Z` only the Z repeats. Mouse actions and layer switches don't repeat. Ported from the same commit.
- **Added (experimental)**: support for the Razer Tartarus V2 (PID `0x022B`), built from OpenRazer's driver without a real V2 and never tried on one. Its keys are plain keys that Windows sees as a keyboard, so on the V2 every key is read through WinUSB (the setup scripts now also bind the V2's interfaces 0 and 1, and only those of the keypad plugged in) and recognized by what it types out of the box. Key assignments, the D-pad, the wheel, the thumb button, layers, lighting and the layer indicator LED work as for the Pro. `configui` fits itself to the keypad plugged in: for the V2 it hides the Sensitivity tab, calls Hyper Response the thumb button and shows "Tartarus V2 · experimental". The V2's first raw reports go to the log, so a real one can show what it actually sends. Nothing changes for the Pro. (`research.md` had the V2's PID wrong as `0x0217`.)

### v1.0.7

- **Fixed**: mapping a key to `LSHIFT`/`RSHIFT`/`LCTRL`/`RCTRL`/`LALT`/`RALT` could be misread by games that read raw scan codes instead of virtual-key codes — confirmed on real hardware: `LSHIFT` arrived in Valorant as `RSHIFT`, and `RSHIFT` didn't register at all. These six keys now send the correct hardware scan code explicitly instead of relying on Windows' own (unreliable, for this specific left/right pair) translation. Every other key is unaffected.

### v1.0.6

- **Added**: `config.toml` hot-reload. A running `tartarus_driver` (normal or `tray` mode) now picks up changes saved via `configui` or made by hand within about a second — no restart needed. A missing or broken `config.toml` never resets you to hardcoded defaults; it keeps your last-known-good settings running and self-heals once the file is fixed. Verified on real hardware.
- **Changed**: the runtime log folder next to `tartarus_driver.exe` is now `logs\run.log` (was `tasks\run.log`) — same auto-created, auto-capped file, just a clearer name.
- **Added**: `configui`'s page now shows the running driver's version next to its title.
- **Added**: `research.md` — a write-up of the protocol reverse-engineering behind this driver (analog keys, the Synapse-free streaming handshake, RGB lighting, the still-unresolved profile-indicator LEDs) and the anti-cheat investigation from v1.0.5.1, for anyone curious how it works under the hood. Linked from README's "Documentation map"; not required reading to use the driver.

### v1.0.5.1

- **Documented**: anti-cheat-protected games may ignore this driver's input or refuse to launch while it's running (confirmed: Valorant/Vanguard works, Apex Legends/Easy Anti-Cheat does not, admin privileges don't change this) — added to README's "Known limitation" section and a new USAGE.md section, with an account-risk note. Docs-only patch release.
- **Documented (follow-up)**: no safe alternative was found either — switching to a virtual-controller-based output was tested and blocked the same as regular keyboard input, and hardware input adapters (Cronus Zen/Titan Two-class devices) aren't a safe substitute regardless of detection, since some publishers now ban that device class outright by policy (e.g. Apex Legends' Respawn, as of March 2026, permanently and without appeal). Added to the same README/USAGE sections.

### v1.0.5

- **Added**: Hyper Shift (the "Hyper Response" thumb button) is now fully configurable via `config.toml`'s new `[hypershift]` section (or `configui`'s new "Hyper Shift" panel). `mode` chooses between `"layer_switch"` (the button drives the analog keymap layers) or `"modifier_key"` (the button just sends a plain key, default Alt — no layer switching at all). When in `layer_switch` mode, `switch_style` chooses `"momentary"` (default, original behavior — held selects Layer1, released returns to Default) or `"toggle"` (every press advances one layer instead). `layer_count` (2 or 3, toggle mode only) adds a third layer, `[keys.layer2]`. The default config (`layer_switch` + `momentary`) behaves identically to every prior version.
- **Added**: 7 media/volume keys (Play/Pause, Stop, Next, Prev, Volume Up/Down/Mute) to the assignable key vocabulary, as their own "Media Control" category.
- **Changed**: `configui`'s key dropdowns are now a two-level picker — a small category selector ("Basic" / "Media Control") next to the key selector — instead of one long flat list, and the Analog Keys table gained a third "Layer2" column.
- **Changed**: `configui`'s "Hyper Shift" panel now sits above the Analog Keys table (it controls which of that table's columns are in play). Layer columns that aren't currently reachable given the selected mode/switch style/layer count (e.g. Layer2 while using momentary, or both Layer1/Layer2 in modifier-key mode) are shown hatched — still editable, just visually marked as inactive.
- **Fixed**: an already-held analog key would get force-released and immediately re-pressed under the new layer the instant Hyper Shift engaged (e.g. holding a key mapped to "1" on Default, then engaging Hyper Shift, would send "1" then immediately "6" if that key was "6" on Layer1) — both keys appeared in quick succession instead of a clean switch. The force-keyup-on-layer-change safety net now only fires on the transition back to Default (matching the original, hardware-verified momentary design), not on every transition.

### v1.0.4

- **Added**: a language switcher (English/日本語) to the `configui` web page, top right. Switching it re-translates the page immediately and saves right away, independent of the main "Save" button. The choice is remembered across restarts, in `config.toml`'s new `[configui]` section (defaults to English).
- **Added**: an `emulate` subcommand — a hardware-free debug mode for trying out the hysteresis/keymap/Hypershift-layer logic from a terminal, with no Tartarus Pro, Interception, or Razer control device needed. See `USAGE.md` for the command list.
- **Documented**: added `configui` screenshots to `README.md`.

### v1.0.3

- **Added**: a non-affiliation/trademark disclaimer to `README.md` ("Razer" and "Tartarus" are trademarks of Razer Inc.; this project is not affiliated with, endorsed by, or supported by Razer Inc.).

### v1.0.2

- **Fixed**: `config.toml` and `tasks/run.log` paths were resolved at compile time via `CARGO_MANIFEST_DIR`, which baked in the build machine's absolute path. A GitHub Actions-built release exe shipped with the CI runner's path hardcoded, so `config.toml` could never be found on a user's machine regardless of where the exe was placed. Both paths are now resolved at runtime relative to the running exe.
- **Fixed**: logging performance. Every analog key press/release and every D-pad/wheel event was doing a synchronous, locked file write on the same thread responsible for forwarding that same input as fast as possible. Logging now goes through a background thread via a channel — it can never add latency to key presses, D-pad/wheel remapping, or Hypershift, no matter how fast you press. `tasks/run.log` is also capped at ~5 MiB (it truncates and keeps going) since `tray` mode is meant to run for days at a time.
- **Documented**: the kernel driver installing successfully (`install-interception.exe /install`) doesn't mean `interception.dll` itself can be found — that's a separate userland DLL this project deliberately doesn't bundle (a licensing choice). Added the missing manual copy step to README's "Known limitation" section, and noted the exact Interception version (v1.0.1) this project links against.
- **Added**: `tartarus_driver vX.Y.Z` is now printed (and logged) as the first line at every startup, so the running version is always confirmable.
- **Added**: `run-tray.bat` — a double-clickable launcher for `tray` mode, since double-clicking the exe itself starts normal (console) mode.
- **Added**: the tray icon's right-click menu now shows the running version and a "Check for updates" item that opens the public repo's Releases page (just a URL shortcut — no automatic check, no background network calls).
- **Documented**: a folder-layout diagram in `USAGE.md` showing exactly what belongs next to `tartarus_driver.exe` (`config.toml`, `tasks/run.log`, `interception.dll`, etc.).

### v1.0.1

Initial public release.

---

<a name="japanese"></a>
## 日本語

### v1.1.0

- **変更**: exe を2つ作るようにした。`tartarus_driver.exe` はコンソール窓を出さず、ダブルクリックするとそのままタスクトレイで動く(引数なしで起動するとトレイに常駐する)。`tartarus_driver_console.exe` は今までどおり、コンソール窓で動いて入力ログを表示する(`emulate` や秒数を指定するテスト実行はこちらで行う)。`run-tray.bat` は不要になったので削除した。
- **追加**: すべてのキー(アナログキー・十字キー・ホイールの上/下/クリック・Hyper Response)に修飾キーとの組み合わせを割り当てられるようにした(例: `key05 = "LCTRL+C"`、`"LCTRL+LSHIFT+ESCAPE"`、`[dpad]` の `up = "LCTRL+UP"`、`[wheel]` の `up = "LCTRL+UP"`、`[hypershift]` の `key = "LCTRL+F13"`。修飾キーは `LCTRL` `RCTRL` `LSHIFT` `RSHIFT` `LALT` `RALT` `LWIN` `RWIN`)。普通のキー同士も組み合わせられる(例: `"W+A+S+D"`、`"LCTRL+W+A"`。修飾キー以外は6個まで)。修飾キーを先に押し、キーは書いた順に押して逆の順に離し、修飾キーは最後に離す。`configui` の修飾キーのチェックは常に左側のキーを使い、「押して設定」は同時に押したキーをすべて離した時点でまとめて割り当てる。待っている間はドライバーがキーボードの入力を受け取る(長くても30秒、ページからの問い合わせが途切れたらすぐに終える)ので、Alt+F4 でブラウザが閉じたり、Alt+Tab や Win キーの組み合わせが Windows に反応したりせずに設定できる(Win+L と Ctrl+Alt+Del は止められない)。同じ修飾キーを使う2つのキーを押したときは、両方離すまで修飾キーを押したままにする。今までの単独キーの設定はそのまま使える。`LWIN`/`RWIN` を単独のキーとしても割り当てられるようにした。
- **追加**: マウスの操作をキーと同じように割り当てられるようにした。`MOUSE_LEFT` / `MOUSE_RIGHT` / `MOUSE_MIDDLE` / `MOUSE_BACK` / `MOUSE_FORWARD`(キーを押している間ボタンも押したまま)と `WHEEL_UP` / `WHEEL_DOWN` / `WHEEL_LEFT` / `WHEEL_RIGHT`(1回押すと1目盛り)。`configui` では新しい「マウス」のカテゴリから選べる。修飾キーとも組み合わせられる(例: `LCTRL+WHEEL_UP`)。
- **追加**: `"NONE"`(割り当てなし)を割り当てると、そのキーを押しても何も起きない。`configui` ではキーのカテゴリの一覧の一番上から選べる。修飾キーは付けられない。
- **変更**: レイヤーの切り替えを Hyper Response ボタン専用の設定ではなくした。新しい「レイヤー切り替え」のカテゴリを、アナログキー・十字キー・ホイール・中クリック・Hyper のどれにでも割り当てられる: `LAYER1_HOLD` / `LAYER2_HOLD`(押している間そのレイヤー)、`LAYER1_TOGGLE` / `LAYER2_TOGGLE`(押すたびにそのレイヤーへ。すでにそのレイヤーなら通常に戻る)、`LAYER_NEXT`(押すたびに 通常→Layer1→Layer2→通常)。Hyper ボタンもほかのキーと同じように割り当てる形になり(`[hypershift] key = "LAYER1_HOLD"` が既定で、これまでと同じ動き)、`configui` のハイパーシフトの行(モード・切替方式・レイヤー数・送るキー)はなくなった。前の `[hypershift]` の設定が入った `config.toml` は、対応するキーとして自動で読み込む。`configui` で保存すると新しい書き方に置き換わる。
- **変更**: `configui` のアナログキー・十字キー・ホイール・中クリックを、実機の配置に似せた1枚の図にまとめ、通常/Layer1/Layer2 のタブで切り替えるようにした。図のキーをクリックすると下で設定を変えられる(アナログキーは修飾キーのチェックも可)。「押して設定」ボタンを押してから普通のキーボードでキー(修飾キー込み)を押すか、マウスをクリック/ホイール操作すると、そのまま割り当てられる。言語を切り替えてもボタンや欄の大きさが変わらないようにし、感度の表はキャリブレーション中に数値が変わっても列がずれないようにした。「いまの深さ」のゲージは1秒に約7回から約60回の更新にし、更新の合間の素早い押し込みも「最大値」に入るようにした。日本語の表記も直訳調のものを自然な言い方に直した。キーの名前は言語に合わせた表示名で出す(例: `MEDIA_PLAY_PAUSE` → 「再生 / 一時停止」、`WHEEL_UP` → 「ホイール上」。config.toml の書き方は変わらない)。長い割り当て名も図のキーからはみ出さないよう、文字を縮めたり折り返したりして収める。図の十字キー(上の「∧」を除く)・ホイール・Hyper(丸い形にした)にはキーの名前を出さず、ホイールの部分には「ホイール」の見出しと、上・クリック・下のキーの横に ▲ / ● / ▼ を付けた。前の表の表示も「レイアウト / テーブル」の切り替えで使える(テーブルでもレイヤーはタブで切り替え、修飾キーもレイアウトと同じように行ごとに設定できる)。画面全体を一画面に収め、上の帯に言語の切り替えと保存ボタン、設定の枠のすぐ上に「キー割り当て」「キー感度」「ライティング」のタブを置き、長い説明は「?」を押したときだけ出すようにした。ウィンドウを細くしても、設定欄が図の下に移ってページ全体がスクロールし、言語の切り替えと保存ボタンは常に見える。
- **追加**: `configui` のキー感度タブにも「レイアウト / テーブル」の切り替えを付けた。レイアウトでは 20 個のアナログキーを実機の並びで出し(key20 は key19 の隣)、各キーに `t_on / t_off` を表示する(そのキーだけ個別に設定しているものは色付き)。測っている間は押し込みの深さがキーの塗りで分かり、`t_on` を実線、`t_off` を点線で示し、押したと判定されている間は、キーの塗りと枠が緑、実線が濃い緑になる(図の横と表の深さのゲージも緑になる)。キーをクリックすると、図の横でそのキーのしきい値を変えられる。「レイアウト / テーブル」の切り替えボタンは、どちらのタブでも同じ位置に置いた(片方のタブだけスクロールバーが出るときもずれない)。
- **追加**: `configui` で変更したのに「保存」を押していないまま、タブやブラウザを閉じたり再読み込みしたりしようとすると、確認のポップアップを出すようにした(言語の切り替えはその場で保存されるので対象外)。
- **変更**: `configui` の配置図で、キーの中の日本語の割り当て名が折り返すとき、言葉の途中ではなく文節の切れ目で改行するようにした(例:「次のレイ / ヤー」→「次の / レイヤー」)。
- **変更**: `configui` の配置図で、01〜19 以外のキーを整頓した。ホイールの枠は下 2 段の上端・下端にそろえ、Hyper Response・十字キー・key20 は 01〜19 の下に横一列で、高さの中心をそろえて同じ間隔で並べた。
- **変更**: `configui` のキー感度タブで、共通の t_on / t_off の欄がラベルのすぐ横に並ぶようにした(前は間に大きな空白があり、ウィンドウが狭いとずれて見えた)。
- **変更**: `configui` で `t_on` / `t_off` という分かりにくい名前を出さないようにした。画面・「?」の説明・保存時のエラーでは「押したと判定する深さ」「離したと判定する深さ」(英語は "Actuation point" / "Release point")と呼ぶ。`config.toml` の項目名は `t_on` / `t_off` のまま。
- **変更**: タスクトレイの「アップデートを確認」で、このフォークのリリースのページ(github.com/puripuriprintf/open-tartarus-driver/releases)を開くようにした。
- **追加**: タスクトレイのアイコンをダブルクリックすると、設定(configui)が開くようにした。右クリックでは今までどおりメニューが出る(メニューの「設定を開く」は太字にした)。左クリック1回ではメニューを出さないようにした。
- **追加**: `configui` の「設定」タブに「Windows 起動時に開始」のチェック欄を追加した。チェックを付けると、Windows にサインインしたときにタスクトレイのドライバー(`tartarus_driver.exe tray`)が自動で起動する。このアカウントのスタートアップに登録するので管理者権限は要らず、「保存」を押さなくてもすぐに反映される。別のフォルダーの exe が登録されているときは画面で知らせ、チェックを付け直すとこのフォルダーの exe に変わる。
- **追加**: `configui` にプリセットを追加した。タブの並びの右にある「プリセット」の選択欄で、キー割り当て・キー感度・ライティングをまとめた一式の設定を切り替えられ、選ぶとすぐに反映される。「保存」は今使っているプリセットに保存する。「⋯」のメニューから、新しく作る・名前を変える・削除・読み込み・書き出しができる。プリセットは `config.toml` の隣の `presets` フォルダーに保存され、最初の1つは今の設定から作られる。miko2756 さんのフォーク(コミット 6826af6)から移植。
- **追加**: Razer Synapse 4 からの読み込み。Synapse 4 で書き出したプロファイル(`.synapse4`)を読み込むと、Standard と Hypershift のレイヤーのキーの割り当て(通常レイヤーと Layer1 へ)、Ctrl/Shift/Alt/Win との組み合わせ、マウスのボタン、「無効」、十字キーとホイールが、プロファイルごとにプリセットとして入る。移せないもの(マクロ、Caps Lock など)は読み込んだあとに一覧で知らせ、ライティング・キー感度・Layer2 は今の設定のままにする。Hyper Response ボタン(Synapse では `KEY_LEFT_ALT`)も移し、ファイルで割り当てていなければ今の設定のままにする。`SEMICOLON` や `HYPEN` のような記号のキーとテンキーは、`;` や `-` と新しいテンキーのキーとして入る。書き出しでは、今の画面の設定を `.tartarus.json` ファイルに保存でき、読み込みで元に戻せる。Synapse の形式での書き出しには対応していない。同じコミットから移植。
- **変更**: `configui` を使いやすくした。範囲の広い数値欄(押したと判定する深さ・離したと判定する深さ〈キーごとの設定も〉、ライティングの明るさ)の横にスライダーを付けた。画面の文字はドラッグで選択されないようにした(入力欄の中は選択できる)。「押して設定」ボタンをキーの種類の選択欄にそろえた。「?」のヒントを短くわかりやすくし、画面からはみ出さないようにした。「Windows 起動時に開始」を切り替えたときの文言は出さないようにした(結果はチェック欄でわかる)。保存・読み込み・エラーなどのお知らせは、上の帯の中で途中で切れていたのを、右下に全文を出すようにした(クリックで閉じる。エラー以外は数秒で自動で消える)。
- **変更**: `configui` で押し込みの深さを測っている間は、Tartarus から何も入力されないようにした(アナログキー・十字キー・ホイール・Hyper ボタンのすべて。押したままのキーは先に離す)。測るためにキーを押しても、文字が入ったりレイヤーが切り替わったりしない。トレイのドライバーの中で動く `configui` でも、単独で起動した `configui` でも効く。
- **変更(初回だけセットアップが必要)**: 十字キー・Hyper Response(親指ボタン)・ホイール・ホイールクリックを、サードパーティのカーネルフィルター Interception(カーネルレベルのアンチチートに検知される)ではなく、Windows に最初から入っている **WinUSB** ドライバー経由で読むようにした。キーパッドを接続した状態で `winusb\setup-winusb.bat` を1回(管理者で)実行すると、キーパッドの2つのインターフェースに WinUSB が割り当たる。`winusb\remove-winusb.bat` で元に戻せる。実行しない場合、それらは Windows の普通の動き(矢印キー・Alt・スクロール)のまま。Interception・その DLL・Interception が無いときに使っていた Alt のフックはなくなり、普通のキーボードの Alt(Alt+Tab、Alt+F4 など)には一切触れなくなった。Interception はアンインストールしてよい。この読み方だと十字キーのスイッチが離すときにチャタリングし(1回離しただけで、離す・押すが短い間隔で何度も届き、1回押しただけでキーが何回も入っていた)ため、十字キー・Hyper・ホイールクリックは離してから 30 ミリ秒たって初めて離したとみなすようにした(押したときは遅らせない)。miko2756 さんのフォーク(コミット 27d31f2)から取り込んだ。このフォークでの実機確認はまだ。
- **追加**: `configui` に「設定」タブ(「キー割り当て」「キー感度」「ライティング」の次)を加え、「Windows 起動時に開始」(タブの並びの右から移した)と WinUSB の切り替えを置いた。WinUSB が入っているかを表示し、同じスクリプトで入れる・外すができる(Windows の管理者の確認が出る。トレイのドライバーはそのあと自動でつなぎ直す)。WinUSB を入れている間は、このドライバーを止めていても Razer Synapse が Tartarus Pro を認識しないため、Synapse に戻すときに使える。
- **追加**: キーボードの記号を割り当てられるようにした。`"@"` `"["` `"{"` `"-"` `"~"` など、キーボードで打てる記号すべて(`+` は `"PLUS"`)と、テンキーのキー(`"NUMPAD0"`〜`"NUMPAD9"`、`"NUMPAD_PLUS"`、`"NUMPAD_MINUS"`、`"NUMPAD_MULTIPLY"`、`"NUMPAD_DIVIDE"`、`"NUMPAD_DECIMAL"`)。ドライバーは前面のウィンドウのキーボード配列で記号を打ち、その配列で Shift が要るときは Shift も押すので、`"@"` は日本語配列でも英語配列でも同じように使える。`configui` ではカテゴリの「基本」を「キーボード」にし、その右の選択欄で「英字」「数字」「記号」「修飾キー」「ファンクションキー」「テンキー」「矢印・編集」「その他」に分けた。「押して設定」で記号のキーを押すと、その記号として入る(Shift+`[` なら `{`)。
- **追加**: `tray` モードで、PC のスリープからの復帰後(Windows が USB 機器をリセットするため、前は接続が切れたままになっていた)や、キーパッドを抜き差ししたあとに、自動でつなぎ直すようにした。ドライバーが気づくと新しい自分を起動して終了し、新しい方がキーパッドを待って数秒で設定し直す。前の回のログは `logs\run-before-restart.log` に残る。また `tray` モードは、キーパッドがまだ接続されていなくても終了せずに待つようにし、同時に1つしか動かないようにした。miko2756 さんのフォーク(コミット d61846b)から取り込んだ。
- **追加**: キーリピート。ドライバーが送るキーを押したままにすると、普通のキーボードと同じく Windows のキーボード設定の「表示までの待ち時間」「表示の間隔」で繰り返し入力されるようにした(前は押したままでも1回しか入力されなかった)。修飾キーは繰り返さず、`LCTRL+Z` なら Z だけを繰り返す。マウス操作とレイヤー切り替えは繰り返さない。同じコミットから取り込んだ。
- **追加(試験的)**: Razer Tartarus V2(PID `0x022B`)に対応した。OpenRazer のドライバーをもとに実機なしで作ったもので、V2 の実機では試していない。V2 のキーは Windows から普通のキーボードに見える普通のキーなので、V2 ではすべてのキーを WinUSB 経由で読み(セットアップ用のスクリプトが V2 のインターフェース 0 と 1 にも割り当てるようにし、つながっているキーパッドの分だけを切り替えるようにした)、出荷時に入力する文字でキーを見分ける。キーの割り当て・十字キー・ホイール・親指ボタン・レイヤー・ライティング・レイヤー表示の LED は Pro と同じように使える。`configui` はつながっているキーパッドに合わせて表示を変え、V2 では「キー感度」タブを出さず、Hyper Response を「親指ボタン」と呼び、「Tartarus V2・試験的」と表示する。実機で何が届くかわかるよう、V2 から最初に届いたデータをログに残す。Pro の動きは変わらない。(`research.md` の V2 の PID が `0x0217` と誤っていたのも直した。)

### v1.0.7

- **修正**: `LSHIFT`/`RSHIFT`/`LCTRL`/`RCTRL`/`LALT`/`RALT`を割り当てたキーが、仮想キーコードではなく生のスキャンコードを見るタイプのゲームで誤認識されることがあった問題を修正。実機で確認済み: `LSHIFT`を送るとValorant側では`RSHIFT`として認識され、`RSHIFT`は全く認識されなかった。この6キーだけ、Windows側の変換に頼らず正しいハードウェアスキャンコードを明示的に送信するように変更。それ以外のキーへの影響はない。

### v1.0.6

- **追加**: `config.toml`のホットリロード。動作中の`tartarus_driver`(通常起動/`tray`モードとも)は、`configui`での保存や手動編集による変更を約1秒以内に自動で反映する(再起動不要)。`config.toml`が見つからない・壊れている場合でもハードコードされた既定値には戻らず、直前の正常な設定のまま動作を継続し、ファイルが修正され次第自動的に復帰する。実機検証済み。
- **変更**: `tartarus_driver.exe`の隣に作られる実行時ログのフォルダ名を`tasks\run.log`から`logs\run.log`に変更(中身・自動生成・自動キャップの挙動はそのまま、名前だけ分かりやすく)。
- **追加**: `configui`のページにも、動作中のドライバのバージョンをタイトル横に表示するようにした。
- **追加**: `research.md` — 本ドライバのプロトコルリバースエンジニアリング記録(アナログキー・Synapse不要のストリーミング有効化ハンドシェイク・RGBライティング・未解決のプロファイルインジケータLED)と、v1.0.5.1のアンチチート調査をまとめたドキュメント。内部の仕組みに興味がある方向け。READMEの「ドキュメント構成」からリンク、使うだけなら読む必要はない。

### v1.0.5.1

- **ドキュメント追加**: アンチチート導入済みのゲームでは本ドライバの入力が無視される、またはゲーム自体が起動しないことがある旨を明記(実機確認: Valorant/Vanguardは動作するが、Apex Legends/Easy Anti-Cheatは動作せず、管理者権限でも変わらない)。README「既知の制約」節とUSAGE.mdの新設セクションに、アカウント停止リスクの注意とあわせて追記。ドキュメントのみのパッチリリース。
- **ドキュメント追加(続報)**: 安全な代替策も見つからなかった — 仮想コントローラー方式の出力もテストしたが通常のキーボード入力と同様にブロックされ、ハードウェア入力アダプタ(Cronus Zen/Titan Two等)も検知の有無にかかわらず安全な代替にはならない(一部パブリッシャーはこの種のデバイスを検知有無を問わずポリシーとして禁止しており、例えばApex LegendsはRespawnが2026年3月より恒久・異議申し立て不可でBANすると明言)。同じREADME/USAGEの節に追記。

### v1.0.5

- **追加**: ハイパーシフト(「Hyper Response」サムボタン)の動作を`config.toml`の新セクション`[hypershift]`(または`configui`の新しい「ハイパーシフト」パネル)から設定できるようにした。`mode`で`"layer_switch"`(ボタンがアナログキーのレイヤーを切り替える)か`"modifier_key"`(ボタンは単に既定Altなどのキーを送るだけで、レイアウト切替は一切行わない)を選べる。`layer_switch`モードでは、さらに`switch_style`で`"momentary"`(既定・従来通りの挙動 — 押している間はLayer1、離すと通常レイヤーに戻る)か`"toggle"`(押すたびに1レイヤーずつ進む)を選べる。`layer_count`(2または3、トグル時のみ)で第3レイヤー`[keys.layer2]`も使えるようになる。既定設定(`layer_switch`+`momentary`)は従来バージョンと完全に同一の挙動。
- **追加**: 割り当て可能なキーの語彙に、メディア/音量キー7種(再生/一時停止・停止・次へ・前へ・音量上げ/下げ/ミュート)を「メディア操作」カテゴリとして追加。
- **変更**: `configui`のキー選択が、1つの長いフラットな一覧から、「基本」/「メディア操作」のカテゴリ選択+実際のキー選択という2段構成のピッカーに変更。アナログキー表にも「Layer2」列を追加。
- **変更**: `configui`の「ハイパーシフト」パネルを「アナログキー」表より上に配置(この表のどの列が使われるかを制御するパネルのため)。選択中のモード/切替方式/レイヤー数では到達できないレイヤー列(例: モーメンタリ時のLayer2、修飾キーモード時のLayer1・Layer2両方)は、グレー+斜線ハッチング表示になる(編集は引き続き可能、見た目だけ非アクティブを示す)。
- **修正**: 既に押している最中のアナログキーが、Hyper Shiftが作動した瞬間に強制解放されて新しいレイヤーの割り当てで即座に再押下されてしまい(例: Default側で"1"に割り当てたキーを押しっぱなしのままHyper Shiftを作動させると、"1"の直後に"6"(Layer1側の割り当て)も送信されてしまう)、切り替わりのはずが両方のキーが立て続けに入力される不具合を修正。レイヤー変化時の強制KeyUp安全策は、通常レイヤーへ戻る遷移でのみ発火するよう戻した(元のモーメンタリ設計と同じ挙動)。

### v1.0.4

- **追加**: `configui`のWebページ右上に言語切り替え(English/日本語)を追加。切り替えるとその場でページ全体が翻訳され、下の「保存」ボタンとは独立して即座に保存される。選択した言語は`config.toml`の新セクション`[configui]`に記録され、次回起動時も覚えている(既定は英語)。
- **追加**: `emulate`サブコマンド — Tartarus Pro本体・Interception・Razerコントロールデバイスを一切使わず、ターミナルからヒステリシス判定・キーマップ・Hypershiftレイヤー切替のロジックを試せるデバッグ用モード。コマンド一覧は`USAGE.md`参照。
- **ドキュメント追加**: `README.md`に`configui`のスクリーンショットを追加。

### v1.0.3

- **追加**: `README.md`にRazer社との無関係・商標に関する免責事項を追加(「Razer」「Tartarus」はRazer社の商標であり、本プロジェクトはRazer社とは無関係・非公認・非支援であることを明記)。

### v1.0.2

- **修正**: `config.toml`と`tasks/run.log`のパスが、コンパイル時に`CARGO_MANIFEST_DIR`で解決されており、ビルドしたマシンの絶対パスが埋め込まれていた。GitHub Actionsでビルドしたリリース版exeにはCIランナーのパスが固定されてしまい、ユーザーのPCではどこに置いても`config.toml`が見つからなかった。両方とも、実行中のexeの場所を基準に、実行時に解決するよう変更。
- **修正**: ログ出力の性能問題。アナログキーの押下/解放、十字キー・ホイールのイベントのたびに、その入力をできるだけ速く転送する処理を担当している同じスレッド上で、同期的なロック付きファイル書き込みが発生していた。ログ出力はチャネル経由のバックグラウンドスレッド方式に変更し、どれだけ速くキーを押しても、キー入力・十字キー/ホイールのリマップ・Hypershiftの反応速度に影響しなくなった。`tasks/run.log`自体も約5MiBで頭出しして書き続ける方式にし(`tray`モードで何日も動かし続けても肥大化しない)。
- **ドキュメント修正**: カーネルドライバのインストール(`install-interception.exe /install`)が成功しても、`interception.dll`自体が見つかるとは限らない。これはライセンス上の理由でこのプロジェクトが同梱していない別のユーザーランドDLLのため。README「既知の制約」に手動コピー手順を追記し、使用しているInterceptionのバージョン(v1.0.1)も明記。
- **追加**: 起動のたびに、最初の行として`tartarus_driver vX.Y.Z`を出力・ログ記録するようにした。動いているバージョンをいつでも確認できる。
- **追加**: `run-tray.bat` — trayモードをダブルクリックで起動するランチャー。exe自体をダブルクリックすると通常(コンソール)モードで起動するため。
- **追加**: タスクトレイの右クリックメニューに、動いているバージョンの表示と、公開リポジトリのReleasesページを開くだけの「アップデートを確認」項目を追加(自動チェックやバックグラウンド通信は一切なし)。
- **ドキュメント追加**: `tartarus_driver.exe`の隣に何が必要か(`config.toml`、`tasks/run.log`、`interception.dll`など)を示すフォルダ構成図を`USAGE.md`に追加。

### v1.0.1

初回公開リリース。

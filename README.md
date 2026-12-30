# Tartarus Pro Standalone Driver

**[English](#english)** | **[日本語](#japanese)**

[![License: GPL-3.0](https://img.shields.io/badge/license-GPL--3.0-blue.svg)](LICENSE)
![Version](https://img.shields.io/badge/version-1.1.0-informational.svg)
![Author](https://img.shields.io/badge/author-ultramonaka-lightgrey.svg)

---

<a name="english"></a>
## English

**`tartarus_driver`** is a from-scratch Rust driver for the Razer Tartarus Pro (the left-hand analog gaming keypad) that runs on Windows **without Razer Synapse at all** — no background service, no telemetry, no vendor software required.

> **Disclaimer**: This is an independent, community-developed project, not affiliated with, endorsed by, or supported by Razer Inc. "Razer" and "Tartarus" are trademarks of Razer Inc. Provided as-is, with no warranty (see the [License](#license) section).

### Features

- **Full analog key support** — reads the raw 0-255 depth of all 20 keys directly over HID and converts it to keystrokes with hysteresis-based actuation (no chattering)
- **Fully remappable, no recompiling** — every key, the D-pad, the wheel, and middle-click can be reassigned from a browser-based config page (`configui`), including a **live sensitivity calibration view**, **per-key actuation thresholds**, and **media/volume keys** as a separate picker category
- **D-pad / thumb button / wheel / middle-click remap** through Windows' own WinUSB driver (one-time setup script, no third-party kernel driver) — a real keyboard/mouse plugged in at the same time is never affected
- **Key auto-repeat** — held keys repeat at your Windows keyboard repeat delay/rate, like a real keyboard
- **Layer switching**: any key — an analog key, the D-pad, the wheel or the "Hyper Response" thumb button — can switch layers (while held, toggle on each press, or cycle through all 3). The Hyper button does "Layer1 while held" by default and can also be assigned a normal key, with no side effects on a real keyboard's Alt+Tab
- **LED lighting control** — static color, breathing, spectrum, wave, and reactive effects
- **Runs in the background indefinitely**, from a system tray icon with no console window (`tartarus_driver.exe`); `tartarus_driver_console.exe` shows the input log in a console instead

### Screenshots

`configui`, the browser-based config page — remap every analog key across up to 3 layers (Default/Layer1/Layer2), assign layer switching to any key, and pick media/volume keys from their own category:

![configui: key remap settings](img/configgui_1.png)

Live sensitivity calibration — watch each key's raw depth in real time while dialing in per-key `t_on`/`t_off` overrides:

![configui: live calibration](img/configgui_2.png)

Media/volume keys as their own category in the key picker — here the wheel and middle-click are remapped to Volume Up/Down and Play/Pause:

![configui: media control key picker](img/configgui_3.png)

### Requirements

- Windows 10/11
- A Razer Tartarus Pro
- One-time WinUSB setup (`winusb\setup-winusb.bat`, needs administrator rights) — optional, but required for D-pad/thumb button/wheel/middle-click remapping (see "Extra setup step" below)
- **Razer Synapse must be fully closed (task-killed) before running `tartarus_driver`, every time** — right-click its tray icon and quit, or end its GUI process (`RzSynapse`/`RazerCentral`-type process) via Task Manager; its background services can stay running, that's fine. If Synapse's GUI is still running at the same time, it independently injects its own key bindings for the exact same physical input, causing double input (see `USAGE.md`'s Troubleshooting section).

### Download

Pre-built executables are published on the repo's **Releases** page for every tagged version. Alternatively, build from source:

```powershell
cd tartarus_driver
cargo build --release
```

### Quick start

```powershell
cd tartarus_driver
cargo run --release          # runs until Ctrl+C
```

No Synapse required — the driver sends the analog-stream unlock command itself at startup. While running, everything is also logged to `logs/run.log` (in addition to stdout), independent of how the process was launched.

To change key assignments, run `cargo run --release -- configui` and open the URL it prints in your browser. See **[`USAGE.md`](USAGE.md)** for the full walkthrough (starting the driver, remapping keys, sensitivity, lighting, troubleshooting).

### Documentation map

- **[`USAGE.md`](USAGE.md)** — day-to-day usage
- **[`CHANGELOG.md`](CHANGELOG.md)** — what changed in each version
- **[`research.md`](research.md)** — protocol reverse-engineering notes (analog keys, RGB lighting, the anti-cheat investigation) — not required reading to use the driver, but may interest fellow tinkerers
- **`config.example.toml`** — documented schema/defaults for the key-remap config file (`config.toml`, gitignored — everyone's layout differs)

### Extra setup step: WinUSB (D-pad, thumb button, wheel)

The D-pad, the Hyper Response thumb button, the wheel and the wheel click don't come through the same interface as the analog keys: Windows treats them as a normal keyboard (arrow keys, Alt) and mouse. To remap them, since v1.1.0 the driver reads those two interfaces itself through **WinUSB, a driver that ships with Windows** — Windows then no longer sees them as a keyboard/mouse, so nothing has to be blocked and your real keyboard's Alt is never touched. (Before v1.1.0 this used the third-party kernel filter Interception, which kernel-level anti-cheat flags. Interception is no longer used; you can uninstall it.)

1. Plug in the Tartarus Pro
2. Run **`winusb\setup-winusb.bat`** (next to `tartarus_driver.exe`; Windows asks for administrator rights). It makes a one-off self-signed certificate, signs a small driver package that only points at Windows' own `winusb.sys`, trusts the certificate's public half on this PC, **deletes its private key** (so nothing else can ever be signed with it), and binds WinUSB to the Tartarus Pro's interfaces 0 and 2
3. Restart `tartarus_driver`

You can also do this from the Settings tab of the settings page (configui): "Turn WinUSB on" / "Turn WinUSB off" run the same scripts (Windows still asks for administrator rights), and the tray driver reconnects by itself. While WinUSB is on, **Razer Synapse can't find the Tartarus Pro, even with this driver stopped** — turn it off to use Synapse.

To undo it, run `winusb\remove-winusb.bat`: Windows puts its normal keyboard/mouse drivers back and the certificate is removed. Without the setup, `tartarus_driver` prints a warning and the D-pad, thumb button and wheel simply keep their normal Windows behavior (arrows, Alt, scrolling); everything else works normally.

**Anti-cheat-protected games may ignore this driver's input, or refuse to launch at all.** This driver sends keystrokes via Windows' `SendInput` API — the same mechanism virtually every keyboard remapping/macro tool uses — which carries an OS-level "synthetic input" signal that some anti-cheat engines specifically detect and discard, independent of administrator privileges (this is a deliberate anti-cheat policy decision, not a Windows permission issue admin rights can override). Third-party kernel drivers like Interception (used before v1.1.0) have also been reported to trigger some anti-cheat engines' launch-block checks. **Confirmed on real hardware**: Valorant (Riot Vanguard) accepts this driver's input normally; Apex Legends (Easy Anti-Cheat) does not. There is no reliable way around this for an EAC-protected title — it's intentional anti-cheat design, and reports even of stripping the OS-level injected-input flag before it reaches the game were still blocked. Because anti-cheat systems generally can't distinguish a legitimate hardware remapper from a macro/cheat tool at this level (the underlying technique is identical either way), using this driver with anti-cheat-protected competitive games may also carry account-suspension risk — use your own judgment per title. Switching to a hardware/virtual-controller-based workaround instead is **not** a safe alternative either: besides technical detection risk, some publishers now ban this class of device by policy regardless of detection — e.g. Respawn's March 2026 Apex Legends policy update classifies input adapters like Cronus Zen/Titan Two as cheating outright, with permanent, non-appealable bans.

### Tartarus V2 (experimental)

Since v1.1.0 the driver also recognizes the **Razer Tartarus V2** (PID `0x022B`). **This support was built from public information (OpenRazer's driver) without a real V2 and has never been tried on one**, so parts of it may not work.

- **Keys**: the V2's keys are plain on/off keys (no analog depth), and Windows sees them as an ordinary keyboard. To remap them the driver reads them through WinUSB, so on the V2 **WinUSB is needed for every key**, not only the D-pad, the thumb button and the wheel. Set it up as above (the scripts bind the V2's interfaces 0, 1 and 2). While WinUSB is on, the V2 types nothing unless this driver is running.
- Each key is recognized by what it types out of the box: key01–05 = 1–5, key06–10 = Tab Q W E R, key11–15 = Caps Lock A S D F, key16–19 = Left Shift Z X C, key20 = Space, the thumb button = Left Alt, the D-pad = the arrow keys. If the keys were rebound in the keypad's own memory with Synapse, reset them there first.
- Keys, the D-pad, the wheel, the thumb button and layers are set exactly as for the Pro (`[keys.*]` and so on). `configui` hides the Sensitivity tab, and `[actuation]` doesn't apply.
- Lighting uses the commands OpenRazer sends the V2. The layer indicator is assumed to work as on the Pro (side lamps and/or key lighting).
- If the keys don't respond, turn WinUSB off again (Settings tab, or `winusb\remove-winusb.bat`). `logs\run.log` records the first raw reports the keypad sent (`[winusb] raw ... report`); sharing them in an issue helps make the support work.

### Tartarus V2 Pro (experimental)

Since v1.1.0 the driver also recognizes the **Razer Tartarus V2 Pro** (PID `0x02EB`). **This support was built from public information (secbird's protocol notes, OpenRazer pull request #2980 and opentartarus) without a real V2 Pro and has never been tried on one**, so parts of it may not work.

- **Keys**: its 27 analog keys (rows of 6, 6, 6, 5 and 4: key01–key27) are read with their depth, so the Sensitivity tab and `[actuation]` work as on the Pro. The driver puts the keypad in Razer's "driver mode", where it sends each key's depth, the stick and the thumb buttons; it still types its factory keys then, so **WinUSB is needed for everything** (the scripts bind the V2 Pro's interfaces 1 and 2). While WinUSB is on, the V2 Pro types nothing unless this driver is running.
- **Stick**: used as four keys, set like the Pro's D-pad (`[dpad]`): a direction is pressed past 40% of the way and let go under 30%.
- **Thumb buttons**: the top one is set like Hyper Response (`[hypershift]`, Layer1 while held by default); the middle and bottom ones and the stick press are `[thumb]` (`middle`, `bottom`, `stick_press`).
- Lighting uses the Pro's commands (as OpenRazer does for the V2 Pro). The layer indicator is assumed to work as on the Pro (side lamps and/or key lighting).
- Measuring key depths works from the tray driver's settings page only (a `configui` started on its own can't read the V2 Pro).
- If the keys don't respond, turn WinUSB off again. `logs\run.log` records the first raw reports (`[winusb] raw V2 Pro input report`) and any key id it doesn't know; sharing them in an issue helps make the support work.

### License

Licensed under the **[GNU General Public License v3.0 (GPL-3.0)](LICENSE)**.

**Author**: [ultramonaka](https://github.com/ultramonaka)

---

<a name="japanese"></a>
## 日本語

**`tartarus_driver`** は、Razer Tartarus Pro(左手用アナログキースイッチ搭載デバイス)を、Razer Synapseを一切使わずに動かすための、Windows向け自作Rustドライバです。バックグラウンドサービスもテレメトリも、ベンダー製ソフトウェアも一切不要です。

> **免責事項**: 本プロジェクトはRazer社とは無関係の、個人・非公式のプロジェクトです。Razer社による公認・支援は受けていません。「Razer」「Tartarus」はRazer社の商標です。本ソフトウェアは無保証で提供されます(詳細は[ライセンス](#ライセンス)を参照)。

### 主な機能

- **アナログキー20個をフルサポート** — HID経由で各キーの押し込み深度(0-255)を直接読み取り、ヒステリシス判定でチャタリングなくキー入力に変換
- **再コンパイル不要のフルリマップ** — 全キー、十字キー、ホイール、中クリックをブラウザの設定画面(`configui`)から再割り当て可能。**リアルタイム感度キャリブレーション**、**キー個別の感度設定**、**メディア/音量キー**(専用カテゴリから選択)にも対応
- **十字キー・親指ボタン・ホイール・中クリックのリマップ** — Windows 標準の WinUSB ドライバー経由(初回だけセットアップ用のスクリプトを実行。サードパーティのカーネルドライバーは不要)。同時に接続している実キーボード・実マウスには一切影響しない
- **キーリピート** — 押したままのキーが、Windows のキーボード設定の「表示までの待ち時間」「表示の間隔」どおりに繰り返し入力される(普通のキーボードと同じ)
- **レイヤー切り替え** — アナログキー・十字キー・ホイール・「Hyper Response」サムボタンのどれでもレイヤーを切り替えられる(押している間だけ、押すたびに切替、3レイヤーを順送り)。Hyper ボタンの既定は「押している間 Layer1」で、普通のキーも割り当てられる。実キーボードのAlt+Tabに副作用なし
- **LEDライティング制御** — 単色・呼吸・スペクトラム・ウェーブ・リアクティブの各エフェクト
- **無期限のバックグラウンド実行**、`tartarus_driver.exe` はコンソール窓を出さずタスクトレイで動く。入力ログを見たいときは `tartarus_driver_console.exe`

### スクリーンショット

`configui`(ブラウザの設定画面)— 全アナログキーを最大3レイヤー(通常/Layer1/Layer2)分リマップし、どのキーにもレイヤー切り替えを割り当てられ、メディア/音量キーもカテゴリから選択できる:

![configui: キー割り当て設定](img/configgui_1.png)

リアルタイム感度キャリブレーション — 各キーの生の押し込み深度を見ながら、キーごとの`t_on`/`t_off`を調整できる:

![configui: ライブキャリブレーション](img/configgui_2.png)

キーピッカーの「メディア操作」カテゴリ — ここではホイールと中クリックを音量上げ/下げ・再生一時停止に割り当てている:

![configui: メディア操作キーピッカー](img/configgui_3.png)

### 動作環境

- Windows 10/11
- Razer Tartarus Pro本体
- WinUSB のセットアップ(初回のみ。`winusb\setup-winusb.bat`、管理者権限が必要) — 任意だが、十字キー/親指ボタン/ホイール/中クリックのリマップに必要(下記「追加のセットアップ」参照)
- **`tartarus_driver`を起動する前に、毎回必ずRazer Synapseを完全に終了(タスクキル)しておくこと** — タスクトレイのアイコンを右クリックして終了するか、タスクマネージャーでGUIプロセス(`RzSynapse`/`RazerCentral`系)を終了する(バックグラウンドサービス自体は残っていて問題ない)。Synapseのアプリ本体が起動したままだと、同じ物理入力に対してSynapse自身も独自のキー割り当てを注入してしまい、二重入力になる(詳細は`USAGE.md`のトラブルシューティング参照)。

### ダウンロード

タグ付きバージョンごとに、ビルド済み実行ファイルをリポジトリの**Releases**ページで配布しています。ソースからビルドする場合:

```powershell
cd tartarus_driver
cargo build --release
```

### クイックスタート

```powershell
cd tartarus_driver
cargo run --release          # Ctrl+Cを押すまで無期限に動く
```

Synapseは不要。起動時に自動でアナログストリームの有効化コマンドを送信する。実行中は必ず`logs/run.log`にもログが出力される(標準出力と同時、シェルのパイプに依存しない)。

キー割り当てを変更したい場合は`cargo run --release -- configui`を実行し、表示されたURLをブラウザで開く。起動方法・キー変更・感度・ライティング・トラブルシューティングの詳細は**[`USAGE.md`](USAGE.md)**を参照。

### ドキュメント構成

- **[`USAGE.md`](USAGE.md)** — 日常の使い方
- **[`CHANGELOG.md`](CHANGELOG.md)** — 各バージョンの変更点
- **[`research.md`](research.md)** — プロトコルのリバースエンジニアリング記録(アナログキー・RGBライティング・アンチチート調査)。使うだけなら読む必要はないが、興味がある方向けに
- **`config.example.toml`** — キー割り当てファイル(`config.toml`、gitignore対象)のスキーマとデフォルト値の例

### 追加のセットアップ: WinUSB(十字キー・親指ボタン・ホイール)

十字キー・Hyper Response(親指ボタン)・ホイール・ホイールクリックは、アナログキーとは別のインターフェースから届き、Windows からは普通のキーボード(矢印キー・Alt)とマウスに見える。これらの割り当てを変えるため、v1.1.0 からはその2つのインターフェースを **Windows に最初から入っている WinUSB ドライバー**経由でドライバー自身が読む。Windows からはキーボード・マウスとして見えなくなるので、何かを止める必要がなく、実キーボードの Alt にも一切触れない。(v1.1.0 より前はサードパーティのカーネルフィルター Interception を使っていたが、カーネルレベルのアンチチートに検知されるため使うのをやめた。Interception はアンインストールしてよい。)

1. Tartarus Pro を接続する
2. **`winusb\setup-winusb.bat`**(`tartarus_driver.exe` と同じ場所)を実行する(管理者権限を求められる)。使い捨ての自己署名証明書を作り、Windows 標準の `winusb.sys` を指すだけの小さなドライバーパッケージに署名し、証明書の公開鍵だけをこの PC で信頼させたうえで **秘密鍵を削除**し(ほかの物に署名できないようにするため)、Tartarus Pro のインターフェース 0 と 2 に WinUSB を割り当てる
3. `tartarus_driver` を起動し直す

設定画面(configui)の「設定」タブの「WinUSB を入れる」「WinUSB を外す」でも同じことができる(同じスクリプトを使うので Windows の管理者の確認は出る。トレイのドライバーは自動でつなぎ直す)。WinUSB を入れている間は、**このドライバーを止めていても Razer Synapse が Tartarus Pro を認識しない**。Synapse を使うときは外す。

元に戻すときは `winusb\remove-winusb.bat` を実行する(Windows の普通のキーボード・マウスのドライバーに戻り、証明書も削除される)。セットアップしていない場合、`tartarus_driver` は警告を出し、十字キー・親指ボタン・ホイールは Windows の普通の動き(矢印キー・Alt・スクロール)のままになる。それ以外は通常どおり動く。

**アンチチート導入済みのゲームでは、本ドライバの入力が無視される、またはゲーム自体が起動しないことがある。** 本ドライバはWindowsの`SendInput` API(キーボードリマップ・マクロツールのほぼ全てが使う仕組み)でキー入力を送信しているが、これにはOSレベルで「合成された入力である」ことを示す情報が付随しており、一部のアンチチートエンジンはこれを検知して意図的に無視する — これは管理者権限では回避できない(Windowsの権限問題ではなく、アンチチート側の意図的な設計判断のため)。サードパーティのカーネルドライバ(v1.1.0 より前に使っていた Interception 等)自体がアンチチートの起動ブロック判定のトリガーになったという報告もある。**実機で確認済み**: Valorant(Riot Vanguard)は本ドライバの入力を正常に受け付けるが、Apex Legends(Easy Anti-Cheat)は受け付けない。EAC保護下のタイトルに対する確実な回避策は無い(意図的なアンチチート設計であり、OSレベルの「注入フラグ」を剥がす試みですらブロックされ続けたという報告もある)。アンチチート側は「正規のハードウェアリマップツール」と「マクロ/チートツール」をこのレベルでは区別できないため(内部的に使う技術が同一のため)、アンチチート導入済みの競技性の高いゲームで本ドライバを使うことはアカウント停止のリスクも伴い得る — タイトルごとにご自身の判断で利用してください。ハードウェア変換アダプタや仮想コントローラー方式への切り替えも安全な代替策ではない — 検知リスクとは別に、一部のパブリッシャーは検知の有無にかかわらずポリシーとしてこの種のデバイスを禁止している。例えば2026年3月のRespawnのApex Legendsポリシー更新では、Cronus Zen/Titan Two等の入力アダプタを明確にチート行為として分類し、異議申し立て不可の恒久BAN対象としている。

### Tartarus V2(試験的)

v1.1.0 から **Razer Tartarus V2**(PID `0x022B`)も認識する。**この対応は、公開されている情報(OpenRazer のドライバー)をもとに、実機なしで作ったもので、V2 の実機では一度も試していない**。動かないところがあるかもしれない。

- **キー**: V2 のキーはアナログではない普通のオン/オフのキーで、Windows からは普通のキーボードに見える。割り当てを変えるためにドライバーが WinUSB 経由で読むので、V2 では十字キー・親指ボタン・ホイールだけでなく **すべてのキーに WinUSB が必要**。セットアップは上と同じ(スクリプトが V2 のインターフェース 0・1・2 に割り当てる)。WinUSB を入れている間は、このドライバーが動いていないと V2 を押しても何も入力されない。
- 各キーは、出荷時に入力する文字で見分ける: キー01〜05 = 1〜5、06〜10 = Tab Q W E R、11〜15 = Caps Lock A S D F、16〜19 = 左 Shift Z X C、キー20 = Space、親指ボタン = 左 Alt、十字キー = 矢印キー。Synapse で本体のメモリーに割り当てを書き込んでいる場合は、先に Synapse で元に戻しておく。
- キー・十字キー・ホイール・親指ボタン・レイヤーは Pro と同じように設定できる(`[keys.*]` など)。`configui` では「キー感度」タブが出ず、`[actuation]` は使われない。
- ライティングは、OpenRazer が V2 に送るのと同じ命令を使う。レイヤー表示は Pro と同じように動く(側面のランプ・キーの照明)ものとしている。
- キーが反応しないときは WinUSB を外す(「設定」タブ、または `winusb\remove-winusb.bat`)。`logs\run.log` に、キーパッドから最初に届いたデータ(`[winusb] raw ... report`)が残る。Issue で知らせてもらえると、対応を仕上げる助けになる。

### Tartarus V2 Pro(試験的)

v1.1.0 から **Razer Tartarus V2 Pro**(PID `0x02EB`)も認識する。**この対応は、公開されている情報(secbird のプロトコルのメモ、OpenRazer の pull request #2980、opentartarus)をもとに、実機なしで作ったもので、V2 Pro の実機では一度も試していない**。動かないところがあるかもしれない。

- **キー**: 27 個のアナログキー(6・6・6・5・4 個の段。キー01〜キー27)を押し込みの深さつきで読むので、「キー感度」タブと `[actuation]` は Pro と同じように使える。ドライバーはキーパッドを Razer の「ドライバーモード」にして、各キーの深さ・スティック・親指ボタンを受け取る。このモードでも出荷時のキーを入力し続けるので、**すべてに WinUSB が必要**(スクリプトが V2 Pro のインターフェース 1 と 2 に割り当てる)。WinUSB を入れている間は、このドライバーが動いていないと V2 Pro を押しても何も入力されない。
- **スティック**: 4 つのキーとして使い、Pro の十字キーと同じように設定する(`[dpad]`)。40% まで倒すと押したことになり、30% より戻すと離したことになる。
- **親指ボタン**: 上のボタンは Hyper Response と同じように設定する(`[hypershift]`。既定は押している間 Layer1)。中と下のボタン、スティックの押し込みは `[thumb]`(`middle`・`bottom`・`stick_press`)。
- ライティングは Pro と同じ命令を使う(OpenRazer が V2 Pro に使うのと同じ)。レイヤー表示は Pro と同じように動く(側面のランプ・キーの照明)ものとしている。
- 押し込みの深さの測定は、トレイのドライバーの設定画面からだけ使える(単独で起動した `configui` では V2 Pro を読めない)。
- キーが反応しないときは WinUSB を外す。`logs\run.log` に、最初に届いたデータ(`[winusb] raw V2 Pro input report`)と、知らないキーの番号が残る。Issue で知らせてもらえると、対応を仕上げる助けになる。

### ライセンス

**[GNU General Public License v3.0 (GPL-3.0)](LICENSE)** の下で公開しています。

**作者**: [ultramonaka](https://github.com/ultramonaka)

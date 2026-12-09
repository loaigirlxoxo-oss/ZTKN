# ZTKN

AIDA64 SensorPanel 風の、**サブモニタ常駐 PC ステータスダッシュボード**。
アプリ内エディタで、センサー値・ゲージ・グラフ・画像を自由に配置してオリジナルの
モニターパネルを作り、サブモニタへフルスクリーン常駐表示できます。

- **プレイヤー兼エディタ**: アプリ内で項目追加・ドラッグ配置・色/フォント編集まで完結
- **実センサー**: CPU / GPU / メモリ / ネットワーク / ストレージ の温度・負荷・クロック・電力等
- **機種非依存**: 別 PC でもセンサーを自動照合（型番が違っても同種センサーに合わせる）

技術: Tauri (Rust) + SvelteKit + TypeScript + Konva.js。
センサーは .NET サイドカー（LibreHardwareMonitorLib 0.9.7-pre + **PawnIO**）で取得。

---

## 動作環境

- Windows 10 / 11 (x64)
- **管理者権限**（CPU / マザボ温度・電圧・ファンをカーネルドライバ経由で読むため。起動時に UAC が出ます）
- 温度読取に **PawnIO**（署名済み・Memory Integrity 対応の ring0 ドライバ）を使用。**インストーラが自動導入**するため、
  Windows のコア分離（メモリ整合性）を無効化する必要はありません。

## インストール

1. [Releases](../../releases) から `ZTKN_x.x.x_x64-setup.exe` をダウンロードして実行
2. 途中で PawnIO ドライバが自動でサイレント導入されます
3. 起動（UAC を承認）

**インストーラは未署名です。** SmartScreen が「WindowsによってPCが保護されました」と
警告するので、「詳細情報」→「実行」で進めてください。気になる場合は、リリースに記載の
SHA256 とダウンロードしたファイルのハッシュを照合できます。

```powershell
Get-FileHash ZTKN_0.3.1_x64-setup.exe -Algorithm SHA256
```

## 使い方

- 起動するとエディタが開きます。左のパレットから部品を追加し、ドラッグで配置、右のプロパティで編集します。
- **部品**: ラベル / センサー値 / 丸ゲージ / 棒ゲージ / 折れ線グラフ / 画像 / 日時 / 枠線・区切り線
- **センサー割当**: 部品を選び、プロパティの「センサー」から割当（検索可）。合算値（例: CPU+GPU の Total Power）も選べます。
- **テンプレ/プリセット**: ツールバーの「読込」から内蔵テンプレや保存済みパネルを読み込み。
- **素材**: アプリの `Assets/`（背景・連番ゲージ・枠）と `image/`（1枚絵）にファイルを入れて「更新」。パックはフォルダ構成から自動分類。
- **表示（常駐）**: 「▶ 表示」でフルスクリーン表示（Esc またはダブルクリックで戻る）。表示モニタは選択可能。
- **常駐/自動起動**: ウィンドウの × はトレイ格納（終了はトレイメニュー）。「自動起動」で OS ログイン時にトレイ常駐で開始。
- **編集操作**: 複数選択（Shift / ラバーバンド）、整列・等間隔、PowerPoint 風スマートガイド、左右/上下反転、回転、Undo/Redo (Ctrl+Z / Y)。

保存パネルは実行ファイルの隣の `Panels/` に、素材は `Assets/` / `image/` に置かれます（ユーザーコンテンツ）。

---

## 素材の追加（フォルダ構成と自動分類）

`Assets/` にパックを入れると、アプリが**フォルダ名・ファイル名から自動でカテゴリ分け**します（リネーム不要）。
**画像を直接含むフォルダ = 1つの「セット」** で、その相対パス名（小文字化）で判定されます。

**分類ルール**（上から順に判定。名前に含まれるキーワードで決定）:

| 条件（セットのパス名に含む） | 分類 |
|-|-|
| `guide` / `proposal` / `live` | 取り込まない（説明・デモ・デザイン案） |
| `background` / `backdrop` | 背景（クリックでパネル背景に設定） |
| `line-graph` | 線グラフ（選択中の折れ線にスタイル＋色を適用） |
| `frame` | 枠（画像として配置） |
| （上記以外で）画像が **8枚以上** | ゲージ。名前に `horizontal` か `bar` を含めば**棒ゲージ**、なければ**丸ゲージ**。連番 `state-00.png`…`state-NN.png` を値で切替 |
| 画像 7 枚以下・カバー1枚など | 取り込まない |

**タブ = トップのフォルダ名（パック名）**。パックごとにタブが分かれます。

構成例:

```
Assets/
  my-pack/                              ← タブ名（パック）
    backgrounds/
      background-main-1920x480.png      → 背景（"background" を含む）
    custom-gauges-circle/
      cpu-temp/
        state-00.png … state-15.png     → 丸ゲージ（8枚以上・連番を値で切替）
    custom-gauges-horizontal/
      load-bar/
        state-00.png … state-15.png     → 棒ゲージ（"horizontal" を含む）
    frames/
      frame-panel-760x220.png           → 枠（"frame" を含む）
    line-graph-assets/
      net-line-graph.png                → 線グラフ（"line-graph" を含む）
```

- **1枚絵**は `Assets/` ではなく `image/` フォルダへ（分類せずそのまま配置に使える）。
- ファイルを入れたらアプリの「更新」ボタンで再スキャンされます。
- 透過 PNG 対応。ゲージの連番は値 0〜100% を state-00〜state-NN に割り当てて切り替わります。

---

## AI 連携（Claude Code / Codex の使用量・承認待ち・実行中）

Claude Code / Codex CLI の状態をサブモニタに出せます。値は**すべてローカルから取得**（プライバシー安全・別サーバへ送信しない）。

### 1. 使用量（プラン残量% ・ 5h/7d 枠）— セットアップ不要

- **Claude**: `~/.claude/.credentials.json` の OAuth トークンで Claude 自身の `/api/oauth/usage` を叩き、5時間枠 / 7日枠の使用率とリセット時刻を取得（Claude UI と同じ実値）。
- **Codex**: ローカルの `codex app-server` に JSON-RPC で問い合わせ（`account/rateLimits/read`）。プランにより 7日枠のみ等あり。
- **Antigravity**: Antigravity CLI（`agy`）の `agy usage --json` で、Gemini と Claude/GPT の各グループの 5時間枠 / 週枠の使用率とリセット時刻を取得。App・IDE を開いていなくても取れます。`agy` にログインしておく必要があります（場所は `%LOCALAPPDATA%\agy\bin\agy.exe`、環境変数 `AGY_BIN` で変更可）。
- **Muse**（任意）: muse.ai には公開の使用量 API が無いため、自作の Muse クライアントのログイン情報で、設定画面と同じ読み取り処理を呼びます。ツールバーの **「Muse」欄にそのクライアントのフォルダ**（`.venv` と `src/gateway_py` があるもの）を入れたときだけ動き、週枠の使用率・リセット時刻・トップアップの使用率を出します。muse.ai の非公開の処理なので、仕様が変わると取れなくなることがあります。
- センサーピッカーの **Claude / Codex グループ**に「5h 使用率」「7d 使用率」「リセット」等が出るので、ゲージ・バー・数値・カウントダウン（`残り %t`）に割り当てられます。
- 更新間隔: どれも約 5 分（Claude と Muse は、失敗が続くと間隔を最大 1 時間まで延ばします）。

### 2. 承認待ち / 実行中アラート — ツールバーの「AI連携」で有効化

セッションが「実行中」「承認待ち（コマンド許可ダイアログで停止中）」の状態を、フックが状態ファイルに書き、ZTKN が読んで表示します。**複数インスタンス並行対応**（session_id で個別管理・作業フォルダ名で識別）。

ツールバーの **「AI連携」チェックボックス** を入れると、Claude Code と Codex CLI の設定ファイルにフックが書き込まれます。外すと元に戻ります。ZTKN 側では「実行中 / 承認待ち」センサー（Claude / Codex グループ）や部品「**⚠ 承認待ち一覧**」を配置してください（内蔵の **Default テンプレ**には既に入っています）。

**有効化した後に必要な操作:**

| クライアント | 操作 |
|-|-|
| Claude Code | 再起動（設定を起動時に読むため） |
| **Codex CLI** | **TUI で `/hooks` を打ち、ZTKN のフックを承認する**。その後 Codex を再起動 |
| Codex アプリ | 不要（フックを使わないため。下記の制約あり） |

Codex はフックのコマンド文字列のハッシュを `config.toml` の `[hooks.state]` に保存しており、
内容が変わると**承認するまで実行しません**（設定を書き換えただけで任意のコマンドが走らないようにする仕組み）。
ZTKN はこの仕組みを迂回しません。承認は Codex 側で行ってください。

#### 対応状況（クライアント別）

| | 実行中 | 承認待ち |
|-|-|-|
| Claude Code | ○ | ○ |
| Codex CLI (`codex`) | ○ | ○ |
| **Codex アプリ（デスクトップ版）** | **○** | **× 表示されません** |

**Codex アプリはフックを実行しません。** アプリは CLI と違い `app-server` モードで動作し、
`config.toml` のフックが呼ばれません（プロセス起動ログにフック実行の記録が残らないことを実測で確認）。

そのためアプリについては、アプリ自身が書くセッション記録
（`~/.codex/sessions/YYYY/MM/DD/rollout-*.jsonl`）を読んで「実行中」だけを検出しています。
記録内の `task_started` が `task_complete` を上回っていれば実行中と判定します。

**承認待ちはアプリでは検出できません。** 承認要求はアプリと app-server の間の通信内で完結し、
ディスクに一切残らないためです（app-server の制御ソケットも外部に公開されていません）。
承認待ちも必要な場合は CLI 版の `codex` をお使いください。

なおこの方式は Codex の内部ファイル形式に依存するため、Codex の更新で動かなくなる可能性があります。

#### 既知の注意点（Codex）

- 未承認のフックは**警告なく黙ってスキップ**されます（起動時に警告は出ますが、実行時は何も出ません）
- Codex の更新で信頼レコードの形式が変わると、**既存のフックが黙って止まります**
  （`enabled` フィールドの追加で実際に発生しました）。その場合は `/hooks` で承認し直してください

#### 何が書き込まれるか

他人の設定ファイルを触る機能なので、内容を明示します。**既存のフックや設定には一切変更を加えません。**
書き換える前に元ファイルを `<元の名前>.ztkn-backup` として同じ場所に退避します。

**1. フック実行ファイル**

インストール先（既定 `C:\Program Files\ZTKN\ztkn-hook.exe`）のものをそのまま使います。**コピーは行いません。**

`C:\ProgramData\` に置く方式は採りません。ここは既定で一般ユーザーが書き込めるため、
実行ファイルを差し替えられると、他のユーザーが Claude/Codex を起動するたびに
その権限で任意コードが実行されます。同種の問題は
[CVE-2026-35603](https://cymulate.com/blog/cve-2026-35603-ai-coding-tools-privilege-escalation/)
として AI コーディングツール各種で報告されており、Anthropic は ProgramData を廃止して
書き込み保護された Program Files へ移しています。ZTKN も同じ方針です。

**2. `~/.claude/settings.json`**（環境変数 `CLAUDE_CONFIG_DIR` があればそちら）

`hooks` の下の各イベントに、それぞれ次の形のエントリを1つ追加します。

```json
{ "hooks": [{ "type": "command", "command": "bash -c '/c/Program Files/ZTKN/ztkn-hook.exe running'" }] }
```

| イベント | 引数 | 意味 |
|-|-|-|
| `UserPromptSubmit` | `running` | ターン開始 |
| `PreToolUse` | `running` | ツール実行直前 |
| `PermissionRequest` | `permission` | 承認の判断に入った（下記参照） |
| `Notification` | `notify` | 通知。`permission_prompt` なら承認待ち |
| `PostToolUse` | `running` | ツール成功 |
| `PostToolUseFailure` | `running` | ツール失敗（まだ動いている） |
| `Stop` | `clear` | ターン終了＝解除 |

`Notification` には `matcher` を付けていません。種別の判定はフック側が受け取った
`notification_type` を見て行います（`matcher` を指定すると発火しない事例があったため）。

#### 承認待ちの判定について（重要な制約）

**承認待ちは「30秒間動きが無ければそうみなす」という推測で判定しています。** 確実な検出ができないためです。

理由:

- **`Notification` フックは VS Code 拡張では発火しません。**
  本来これが「承認ダイアログが出た」ことを知る唯一の確実な手段ですが、
  未修正の不具合として繰り返し報告されています
  （[#11156](https://github.com/anthropics/claude-code/issues/11156) /
  [#16114](https://github.com/anthropics/claude-code/issues/16114) /
  [#26925](https://github.com/anthropics/claude-code/issues/26925) /
  [#59718](https://github.com/anthropics/claude-code/issues/59718)）。ターミナルの CLI では発火します。
- **`PermissionRequest` は実際にブロックしていなくても毎回発火します**
  （[#29212](https://github.com/anthropics/claude-code/issues/29212)）。
  これを承認待ちにすると、承認済みでツールを実行している間ずっと誤表示されます。
- セッションの記録（transcript）にも承認待ちの情報は残りません。

フックから見ると「承認待ちで停止中」と「承認済みで長いツールを実行中」は
**完全に同じ signature** になります。そのため経過時間で推測しています。

| | |
|-|-|
| 判定 | `PermissionRequest` から **30秒**更新が無ければ承認待ち |
| 誤検出 | **30秒以上かかるツール実行は承認待ちと表示されます**（ビルド・テスト等） |
| 遅延 | 承認待ちの表示は最大30秒遅れます |

CLI（ターミナルの `claude`）では `Notification` が発火するため、
承認ダイアログが出た時点で正確に承認待ちになります（30秒待つ必要はありません）。

`PostToolUseFailure` と `PreToolUse` を含めているのは、**ツールが失敗したり承認を拒否した場合に
`PostToolUse` が発火しない**ためです。これらを拾わないと「承認待ち」のまま固まります。

Claude Code は Windows でもフックを bash 経由で実行するため、Git Bash 形式のパス（`/c/...`）を使います。

**3. `~/.codex/config.toml`**（環境変数 `CODEX_HOME` があればそちら）

同じイベントに次を追加します。Windows では `command_windows` が使われます（指定しないと WSL 経由になる）。

```toml
[[hooks.PermissionRequest]]
[[hooks.PermissionRequest.hooks]]
type = "command"
command = '/c/Program Files/ZTKN/ztkn-hook.exe wait codex'
command_windows = 'C:\Program Files\ZTKN\ztkn-hook.exe wait codex'
```

Codex には `PostToolUseFailure` が無いため、Codex 側は残り5イベントのみ設定します。

第2引数の `codex` は、Claude と同じ実行ファイルを共用しつつ表示を分けるためのものです。
Codex TUI で `/hooks` を打つと有効化状態（Installed/Active）を確認できます。

#### フックが行うこと

`ztkn-hook.exe` はフック JSON を標準入力で受け取り、`~/.claude/ztkn-state/<session_id>.json` に
`{session_id, cwd, ts, pid, provider, status}` を書きます（`clear` はファイル削除）。
外部への通信は行いません。ZTKN はこのファイルを読むだけです。

**ztkn-hook はアプリ本体と別の独立クレート**なので tauri の `requireAdministrator` マニフェストを
継承せず、非昇格の Codex/Claude から呼ばれても **UAC が出ません**。GUIサブシステムなので**黒窓も出ません**。

#### 手で設定したい場合

上記の内容を自分で書いても同じです。ZTKN は `ztkn-hook.exe` を含むコマンド文字列を目印に
自分が入れたエントリを識別するので、手で書いたものも「AI連携」を外せば一緒に削除されます。

- **更新間隔: 2 秒**（フックは即時、ZTKN のポーリングが 2 秒）。
- **フォルダ検出**は決め打ちせず、各 CLI と同じ解決順（環境変数 → 実ホーム）を使うため、プロファイルや設定が D: 等の変則位置でも追従します。表示される作業フォルダはフックの `cwd` 実値です。

### 制限・注意

- **Codex の承認待ち/実行中も対応済み**（`config.toml` の hooks + `command_windows` でネイティブ実行）。Claude Code と同じ ztkn-hook を `provider=codex` で共有します。
- Claude Code / Codex を使っていない環境では何も起きません（エラーも出ません）。設定ファイルが無い場合は作成します。
- 「AI連携」を入れ直しても設定は重複しません（既存の ZTKN 分を消してから入れ直すため）。
- 設定ファイルの書き換えに失敗した場合はツールバーに理由を表示します。退避した `.ztkn-backup` から戻せます。
- **フックの反映には各 CLI の再起動が必要な場合があります**（設定を起動時に読むため）。

---

## 消費電力の推定（総消費電力）

Default テンプレートの「総消費電力」は、PC 全体をコンセント側で見た**推定値**です。実測ではありません。

- **CPU**：センサーの実測値（`CPU Package`）。管理者権限と PawnIO ドライバが必要です
- **GPU**：ドライバが電力を返せば実測値。返さない NVIDIA GPU（例：RTX 5080 + ドライバ 591.86）では、
  負荷・クロック・電圧から推定します（センサー名 `GPU Power (Estimated)`）
- **そのほかの部品**：電力センサーが無いので、部品の種類・数と典型値から足します
- **電源ユニットのロス**：上の合計を、80PLUS 等級の効率曲線で割ってコンセント側にします

内訳はセンサー一覧の `PC` に出ます（`System Power (Estimated)` が合計、ほかに電源ロス・ファン・メモリ・SSD・基板）。

### pc-profile.json（PC ごとの部品構成）

センサーで測れない部品は `pc-profile.json` に書きます。置き場所は `Panels` と同じ階層です
（インストール版は `ZTKN.exe` と同じフォルダ、開発時は `app/`）。ファイルが無い、
または書いていない項目は既定値になります。`//` のコメントが使えます。

```jsonc
{
  "psuWatts": 1000,    // 電源ユニットの容量（既定 850）
  "psuTier": "gold",   // 80PLUS 等級 bronze / silver / gold / platinum / titanium（既定 gold）
  "fanCount": 7,       // ケースと CPU クーラーのファンの合計。GPU と電源のファンは除く（既定 3）
  "fanRatedW": 2.64,   // ファン 1 個の定格電力（既定 2.0）
  "pumpW": 4.2,        // 水冷ポンプ。空冷なら 0（既定 0）
  "ledW": 10,          // LED の合計（既定 0）
  "ramModules": 2,     // メモリの枚数（既定 2）
  "ssdIdleW": 1.0,     // NVMe SSD 1 台のアイドル電力（既定 1.0）
  "ssdActiveW": 3.0,   // NVMe SSD 1 台の読み書き中の電力（既定 3.0）
  "chipsetW": 6,       // チップセット（既定 6 = Intel Z890）
  "otherW": 5          // LAN・Wi-Fi・音声・USB などの基板部品（既定 5）
}
```

外付けのストレージ（USB 接続）は、別電源のことが多いので数えません。NVMe SSD は自動で台数と稼働率を読みます。
ファンの回転数は多くのマザーボードで読めないため、CPU 温度から回転率を見積もります。
変更はサイドカーの再起動（ツールバーの ♻）で反映されます。

## ソースからビルド

**開発起動**: 前提（下記）が揃っていれば、リポジトリ直下の **`dev.vbs`** をダブルクリック → UAC 承認で開発モード起動。コンソール窓は出ず、ZTKN の窓だけが開きます。出力は `%TEMP%\ztkn-dev.log` に書かれ、起動に失敗したときはメッセージで知らせます（`dev.bat` でも同じですが、一瞬だけ黒い窓が出ます）。

**前提**: Node.js / Rust / .NET 9 SDK

```powershell
# 1. フロント依存
cd app
npm install

# 2. センサーサイドカー（.NET, 自己完結 exe を生成して binaries へ配置）
..\tools\build-sidecar.ps1

# 3. PawnIO インストーラを配置（インストーラ同梱用）
#    https://github.com/namazso/PawnIO.Setup/releases から PawnIO_setup.exe を取得し
#    app/src-tauri/installer-deps/PawnIO_setup.exe に置く

# 4. 開発起動（管理者必須。UAC を承認）※ dev.vbs ダブルクリックでも同じ
..\tools\dev-admin.ps1

# 5. 配布ビルド（NSIS インストーラを生成）
npm run tauri build
```

生成物: `app/src-tauri/target/release/bundle/nsis/ZTKN_x.x.x_x64-setup.exe`

**注意**:
- `Assets/`（素材2445枚）と `Panels/`（サンプルパネル8件）はリポジトリに含まれます。
  インストーラに同梱されるものなので、配布物の中身をソースから検証できるようにしています。
- リポジトリに含まれないもの（各自で用意する）:
  - サイドカー exe → 手順2で生成
  - `PawnIO_setup.exe` → 手順3で配置
  - `image/`（1枚絵置き場。アプリが起動時に作る）
- **clone 先のパスは短くしてください。** 素材のパスが最長162文字あり、Windows の
  260文字制限に掛かると `Filename too long` で clone が失敗します。
  深い場所に置く必要がある場合は `git config --global core.longpaths true` を設定してください。
- サイドカーのプレリリース版は WinRing0 を廃止しており、温度は PawnIO 導入 + 管理者実行が前提です。

## ライセンス / サードパーティ

**ZTKN 本体**: © 2026 Lo-Ai Voice. **All rights reserved.**（[LICENSE](LICENSE) 参照）
公式配布バイナリは個人利用可。ソース/アプリの複製・改変・再配布・再利用は無断では不可（オープンソースではありません）。

利用・同梱するサードパーティ製ソフトの一覧とライセンスは [THIRD-PARTY-NOTICES.md](THIRD-PARTY-NOTICES.md) を参照。
いずれも再配布が許諾されたライセンスです（要点）:

- センサー: [LibreHardwareMonitor](https://github.com/LibreHardwareMonitor/LibreHardwareMonitor)（**MPL-2.0**）
- ドライバ: [PawnIO](https://github.com/namazso/PawnIO)（**GPL-2.0**。IOControl 経由の分離＝リンク例外あり／単なる集合体として同梱）
- ランタイム: .NET 9（self-contained、再配布可）／ Tauri・Svelte・Konva 等は MIT / Apache-2.0

`Assets/` `image/` の素材とアイコンは利用者コンテンツで、上記ライセンスの対象外です（各自の出所に従う）。

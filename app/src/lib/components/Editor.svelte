<script lang="ts">
  import { onMount } from "svelte";
  import Palette from "./Palette.svelte";
  import CanvasStage from "./CanvasStage.svelte";
  import Properties from "./Properties.svelte";
  import AssetLibrary from "./AssetLibrary.svelte";
  import { editor } from "$lib/editor/editorState.svelte";
  import { sensors } from "$lib/sensors/live.svelte";
  import { savePanel, loadPanel, listPanels } from "$lib/editor/persist";
  import { invoke } from "@tauri-apps/api/core";
  import { templates } from "$lib/templates";
  import { view } from "$lib/editor/view.svelte";
  import { monitorStore, loadMonitors, selectMonitor, monitorLabel } from "$lib/editor/monitors.svelte";
  import { autostartStore, loadAutostart, toggleAutostart } from "$lib/editor/autostart.svelte";
  import { aiHookStore, loadAiHooks, setAiHooks, aiHookLabel } from "$lib/editor/aihooks.svelte";

  let msg = $state("");
  let showAssets = $state(true);
  let wrapEl: HTMLDivElement | undefined = $state();
  let panelName = $state("default");        // 保存/読込に使う名前
  let savedList = $state<string[]>([]);      // 保存済みパネル一覧

  // 単一の動的テキスト(SensorText/DateTime)を選択中か＝横整列ボタンを単体選択でも有効化する
  const singleDynText = $derived(
    editor.selectedItems.length === 1 &&
      (editor.selectedItems[0].kind === "SensorText" || editor.selectedItems[0].kind === "DateTime"),
  );

  async function refreshSavedList(): Promise<void> {
    try { savedList = await listPanels(); } catch { /* 一覧取得失敗時は空のまま */ }
  }
  refreshSavedList();

  // センサーの読み直し。サイドカーを終了させ、アプリ側の監視ループが起動し直す。
  // ドライバのリセットやスリープ復帰でハードウェアが読めなくなると値が0のまま戻らないため。
  // メモリ温度（SMBus）。他のRGB制御ソフトなどと取り合うとセンサーごと固まることがあるので既定はオフ。
  let memoryTemps = $state(false);
  invoke<{ memoryTemperature: boolean }>("get_sensor_options")
    .then((o) => { memoryTemps = o.memoryTemperature; })
    .catch(() => { /* 非Tauri実行時は無視 */ });
  async function toggleMemoryTemps(on: boolean): Promise<void> {
    msg = on ? "メモリ温度を読みます（センサーを起動し直しています…）" : "メモリ温度を読みません（センサーを起動し直しています…）";
    try {
      const o = await invoke<{ memoryTemperature: boolean }>("set_sensor_options", { memoryTemperature: on });
      memoryTemps = o.memoryTemperature;
    } catch (e) {
      msg = `設定を変えられませんでした: ${e}`;
    }
    setTimeout(() => { msg = ""; }, 4000);
  }

  // Muse の使用量。Muse アプリ（自作クライアント）のフォルダを指定したときだけ、そのログイン情報で取りに行く。
  let museDir = $state("");
  invoke<{ museDir: string }>("get_usage_options")
    .then((o) => { museDir = o.museDir; })
    .catch(() => { /* 非Tauri実行時は無視 */ });
  async function setMuseDir(dir: string): Promise<void> {
    try {
      const o = await invoke<{ museDir: string }>("set_usage_options", { museDir: dir });
      museDir = o.museDir;
      msg = museDir ? "Muse の使用量を取ります（数分以内に出ます）" : "Muse の使用量を取りません";
    } catch (e) {
      msg = `${e}`;
    }
    setTimeout(() => { msg = ""; }, 6000);
  }

  async function restartSensors(): Promise<void> {
    msg = "センサーを読み直しています…";
    try {
      await invoke("restart_sensor_sidecar");
      msg = "センサーを読み直しました";
    } catch (e) {
      msg = `センサーの読み直しに失敗: ${e}`;
    }
    setTimeout(() => { msg = ""; }, 4000);
  }

  function loadTemplate(i: number): void {
    const t = templates[i];
    if (!t) return;
    editor.replacePanel(t.build());
    fitZoom();
    msg = `テンプレ「${t.name}」を読み込みました`;
  }

  // 表示倍率をビューポートに合わせる
  function fitZoom(): void {
    if (!wrapEl) return;
    const zw = (wrapEl.clientWidth - 32) / editor.panel.size.w;
    const zh = (wrapEl.clientHeight - 32) / editor.panel.size.h;
    editor.zoom = Math.max(0.1, Math.min(zw, zh));
  }

  loadMonitors(); // 接続中ディスプレイ一覧を取得（表示モニタ選択用）
  loadAutostart(); // OS自動起動の現在状態を取得
  loadAiHooks(); // AI連携フックの導入状態を取得

  // 何をどこへ書き込むかをツールチップで事前に見せる（他アプリの設定を触るため）
  const aiHookTip = $derived(
    `Claude Code / Codex の「実行中・承認待ち」を取得するためのフックを設定します。\n` +
      `\n書き込み先:\n` +
      `  ${aiHookStore.status.claude_config || "(Claude 設定)"}\n` +
      `  ${aiHookStore.status.codex_config || "(Codex 設定)"}\n` +
      `フック本体: ${aiHookStore.status.hook_exe || "(未配置)"}\n` +
      `\n既存のフック・設定は変更しません。書き換え前に .ztkn-backup へ退避します。\n` +
      `\nCodex はフックの変更後、承認するまで実行しません。\n` +
      `Codex の TUI で /hooks を打ち、ZTKN のフックを信頼してください。\n` +
      `Claude Code は再起動すると反映されます。\n` +
      `\n現在: ${aiHookLabel(aiHookStore.status)}`,
  );

  // 起動時、パネルが空なら Default テンプレ(templates[0])を自動投入する。
  // センサーが揃ってから組む（実機バインドのため）。保存パネル読込時は items>0 なので上書きしない。
  sensors.whenReady(() => {
    if (editor.panel.items.length === 0) editor.replacePanel(templates[0].build());
  });

  // キーボードショートカット（フォーム入力中はネイティブに任せる）
  onMount(() => {
    const onKey = (e: KeyboardEvent) => {
      const t = e.target as HTMLElement | null;
      if (t && (t.tagName === "INPUT" || t.tagName === "SELECT" || t.tagName === "TEXTAREA")) return;
      if (e.key === "Escape") { e.preventDefault(); editor.clearSelection(); return; } // 選択解除（密なレイアウトでも確実に消せる）
      const ctrl = e.ctrlKey || e.metaKey;
      const k = e.key.toLowerCase();
      if (ctrl && k === "z") { e.preventDefault(); if (e.shiftKey) editor.redo(); else editor.undo(); return; }
      if (ctrl && k === "y") { e.preventDefault(); editor.redo(); return; }
      if (ctrl && k === "d") { e.preventDefault(); editor.duplicateSelected(); return; }
      if (ctrl && k === "c") { editor.copySelected(); return; }
      if (ctrl && k === "v") { editor.paste(); return; }
      if (e.key === "Delete" || e.key === "Backspace") { e.preventDefault(); editor.deleteSelected(); return; }
      const step = e.shiftKey ? 10 : 1;
      if (e.key === "ArrowLeft") { e.preventDefault(); editor.nudge(-step, 0); }
      else if (e.key === "ArrowRight") { e.preventDefault(); editor.nudge(step, 0); }
      else if (e.key === "ArrowUp") { e.preventDefault(); editor.nudge(0, -step); }
      else if (e.key === "ArrowDown") { e.preventDefault(); editor.nudge(0, step); }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  });

  async function doSave(): Promise<void> {
    const name = panelName.trim();
    if (!name) { msg = "名前を入力してください"; return; }
    try {
      await savePanel(name, editor.panel);
      await refreshSavedList();
      msg = `「${name}」を保存しました`;
    } catch (e) {
      msg = "保存失敗: " + e; // 握りつぶさず表示
    }
  }

  async function doLoad(name: string): Promise<void> {
    if (!name) return;
    try {
      const p = await loadPanel(name);
      editor.replacePanel(p);
      panelName = name; // 次の保存先を読み込んだ名前にそろえる
      fitZoom();
      msg = `「${name}」を読み込みました`;
    } catch (e) {
      msg = "読込失敗: " + e; // 破損時も空で上書きしない
    }
  }
</script>

<div class="column">
  <div class="toolbar">
    <div class="namecol">
      <input class="pname" type="text" bind:value={panelName} placeholder="パネル名" title="保存名" />
      <button onclick={doSave} title="この名前で保存（既存なら上書き）">保存</button>
    </div>
    <select class="ploadsel" title="保存済みパネル／テンプレを読み込む" value="" onchange={(e) => { const v = e.currentTarget.value; if (v.startsWith("t:")) loadTemplate(+v.slice(2)); else if (v.startsWith("s:")) doLoad(v.slice(2)); e.currentTarget.value = ""; }}>
      <option value="">読込…</option>
      {#if savedList.length}
        <optgroup label="保存済み">
          {#each savedList as n}<option value={"s:" + n}>{n}</option>{/each}
        </optgroup>
      {/if}
      <optgroup label="テンプレート">
        {#each templates as t, i}<option value={"t:" + i}>{t.name}</option>{/each}
      </optgroup>
    </select>
    <button onclick={() => editor.undo()} disabled={!editor.canUndo} title="元に戻す (Ctrl+Z)">↶</button>
    <button onclick={() => editor.redo()} disabled={!editor.canRedo} title="やり直し (Ctrl+Y)">↷</button>
    <div class="stack2">
      {#if monitorStore.list.length > 1}
        <select title="表示するモニタ" bind:value={monitorStore.selected} onchange={(e) => selectMonitor(+e.currentTarget.value)}>
          {#each monitorStore.list as m, i}<option value={i}>{monitorLabel(m, i)}</option>{/each}
        </select>
      {/if}
      <button onclick={() => (view.present = true)} title="フルスクリーン表示（Escで戻る）">▶ 表示</button>
    </div>
    <label class="auto" title="OSログイン時に自動起動（トレイ常駐で開始）">
      <input type="checkbox" checked={autostartStore.enabled} disabled={!autostartStore.ready}
        onchange={(e) => toggleAutostart(e.currentTarget.checked)} /> 自動起動
    </label>
    <label class="auto" title={aiHookTip}>
      <input type="checkbox"
        checked={aiHookStore.status.claude_enabled || aiHookStore.status.codex_enabled}
        disabled={!aiHookStore.ready || aiHookStore.busy}
        onchange={(e) => setAiHooks(e.currentTarget.checked)} /> AI連携
    </label>
    {#if aiHookStore.error}
      <span class="ai-err" title={aiHookStore.error}>⚠ AI連携: {aiHookStore.error}</span>
    {:else if aiHookStore.notice}
      <span class="ai-note" title={aiHookStore.notice}>ℹ {aiHookStore.notice}</span>
    {/if}
    <span class="sep">|</span>
    <div class="stack2">
      <label class="size">幅 <input type="number" min="100" bind:value={editor.panel.size.w} /></label>
      <label class="size">高さ <input type="number" min="100" bind:value={editor.panel.size.h} /></label>
    </div>
    <span class="sep">|</span>
    <div class="stack2">
      <label class="size">表示
        <select bind:value={editor.zoom}>
          <option value={0.25}>25%</option>
          <option value={0.5}>50%</option>
          <option value={0.75}>75%</option>
          <option value={1}>100%</option>
          <option value={1.5}>150%</option>
          <option value={2}>200%</option>
        </select>
      </label>
      <button onclick={fitZoom}>フィット</button>
    </div>
    <span class="sep">|</span>
    <span class="align" title="整列（2つ以上選択）/ 等間隔（3つ以上）。センサー値・時刻は1つでも左右中央で揃う">
      <button onclick={() => editor.align("left")} disabled={editor.selectedIds.length < 2 && !singleDynText} title="左揃え">⇤</button>
      <button onclick={() => editor.align("centerX")} disabled={editor.selectedIds.length < 2 && !singleDynText} title="左右中央">⇔</button>
      <button onclick={() => editor.align("right")} disabled={editor.selectedIds.length < 2 && !singleDynText} title="右揃え">⇥</button>
      <button onclick={() => editor.align("top")} disabled={editor.selectedIds.length < 2} title="上揃え">⤒</button>
      <button onclick={() => editor.align("centerY")} disabled={editor.selectedIds.length < 2} title="上下中央">↕</button>
      <button onclick={() => editor.align("bottom")} disabled={editor.selectedIds.length < 2} title="下揃え">⤓</button>
      <button onclick={() => editor.distribute("x")} disabled={editor.selectedIds.length < 3} title="横に等間隔">⋯</button>
      <button onclick={() => editor.distribute("y")} disabled={editor.selectedIds.length < 3} title="縦に等間隔">⋮</button>
    </span>
    <span class="sep">|</span>
    <span class="sensor-status">🌡 {sensors.status}</span>
    <button class="mini" title="センサーを読み直す（GPU等の値が0のまま戻らない時に使う。ドライバのリセットやスリープ復帰でハードウェアが読めなくなることがある）"
      onclick={restartSensors}>♻</button>
    <button class="mini" title="センサーカタログを掃除（旧センサーを消して作り直す）" onclick={() => sensors.clearCatalog()}>🗑</button>
    <label class="mini-check" title="メモリモジュールの温度を読む。SMBus を使うので、RGB 制御ソフトなど他のツールとぶつかると、センサーが固まって PC の再起動が必要になることがあります">
      <input type="checkbox" checked={memoryTemps} onchange={(e) => toggleMemoryTemps(e.currentTarget.checked)} /> メモリ温度
    </label>
    <label class="mini-check" title="Muse アプリのフォルダ（.venv と src\gateway_py があるフォルダ）。指定すると、そのログイン情報で muse.ai から使用量を5分おきに取ります。空にすると取りません">
      Muse <input class="muse-dir" type="text" placeholder="フォルダ" value={museDir} onchange={(e) => setMuseDir(e.currentTarget.value)} />
    </label>
    <span class="msg">{msg}</span>
  </div>

  <div class="editor">
    <Palette />
    <div class="canvas-wrap" bind:this={wrapEl}><CanvasStage /></div>
    <Properties />
  </div>

  <div class="drawer" class:collapsed={!showAssets}>
    <AssetLibrary open={showAssets} ontoggle={() => (showAssets = !showAssets)} />
  </div>
</div>

<style>
  .column { display: flex; flex-direction: column; height: 100vh; }
  .toolbar { display: flex; flex-wrap: wrap; gap: 8px; row-gap: 6px; align-items: center; padding: 6px 8px; background: #111; border-bottom: 1px solid #222; flex: 0 0 auto; }
  .toolbar button { padding: 4px 12px; background: #2a2a2a; color: #ddd; border: 1px solid #3a3a3a; cursor: pointer; }
  .toolbar select { max-width: 160px; }
  .namecol { display: flex; flex-direction: column; gap: 3px; }
  .namecol .pname { width: 110px; }
  .namecol button { padding: 3px 12px; }
  .stack2 { display: flex; flex-direction: column; gap: 3px; }
  .stack2 button { padding: 3px 12px; }
  .sep { color: #444; }
  .size { color: #aaa; font-size: 12px; display: flex; align-items: center; gap: 4px; }
  .size input { width: 70px; background: #222; color: #ddd; border: 1px solid #3a3a3a; }
  .auto { color: #aaa; font-size: 12px; display: flex; align-items: center; gap: 3px; }
  /* 設定ファイルの書き換え失敗は黙って消さず出す（原因が分からないと直せないため） */
  .ai-err { color: #e88; font-size: 12px; max-width: 260px; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .ai-note { color: #8ab; font-size: 12px; max-width: 320px; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .pname { width: 110px; background: #222; color: #ddd; border: 1px solid #3a3a3a; padding: 3px 6px; }
  .ploadsel { background: #2a2a2a; color: #ddd; border: 1px solid #3a3a3a; }
  .align { display: flex; align-items: center; gap: 2px; }
  .align button { padding: 2px 7px; font-size: 13px; line-height: 1; }
  .sensor-status { color: #8ab; font-size: 12px; margin-left: auto; }
  .mini { padding: 2px 6px; background: #2a2a2a; color: #ddd; border: 1px solid #3a3a3a; cursor: pointer; }
  .msg { color: #00ffcc; font-size: 12px; }
  .mini-check { display: inline-flex; align-items: center; gap: 4px; font-size: 12px; color: #aab; cursor: pointer; }
  .muse-dir { width: 140px; font-size: 12px; }
  .editor { display: flex; align-items: stretch; flex: 1 1 auto; min-height: 0; }
  .canvas-wrap { flex: 1; padding: 16px; overflow: auto; height: 100%; }
  .drawer { flex: 0 0 38vh; min-height: 0; }
  .drawer.collapsed { flex: 0 0 auto; }
</style>

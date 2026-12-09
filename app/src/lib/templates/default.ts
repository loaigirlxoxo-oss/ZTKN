import { createPanel, createItem, type Panel, type PanelItem } from "$lib/model/panel";
import { sensors } from "$lib/sensors/live.svelte";
import { pickLhm, pickNetwork, totalPowerIds, gpuPowerIsEstimated, systemPowerId } from "$lib/sensors/match";

// 標準テンプレ「Default」。CPU/GPU(丸ゲージ+中心%、温度・メモリ横バー)、ネットワーク線グラフ、
// 総消費電力(CPU+GPU合算。GPUが電力を返さない機種は推定値)、AI の使用量(Claude / Codex / Antigravity / Muse の4列。
// 横バー＋リセットまでのカウントダウン)を1画面に整列して並べる。
// ハードは実機(LHM)から解決、使用量は固定ID(usageイベント)を直接参照。
export function buildDefaultTemplate(): Panel {
  const panel = createPanel(1920, 520);
  const items: PanelItem[] = [];
  const add = <T extends PanelItem>(it: T): T => { items.push(it); return it; };
  const pick = (name: string, type: string, hwHas?: string) => pickLhm(sensors.list, name, type, hwHas)?.id;

  // パレット（色1→色2のグラデ）
  const WARM: [string, string] = ["#ffb14e", "#ff3b6b"];
  const COOL: [string, string] = ["#00d2c4", "#3aa0ff"];
  const TEMP: [string, string] = ["#36d399", "#ff3b6b"];
  const MEM: [string, string] = ["#b07cff", "#ff3484"];
  const PWR: [string, string] = ["#ffd23f", "#ff8a3b"]; // 電力（dense と同じ）
  const CLAUDE: [string, string] = ["#d97757", "#ffb14e"]; // Claudeオレンジ
  const CODEX: [string, string] = ["#10a37f", "#3ad2a0"];  // OpenAIグリーン
  const AGY: [string, string] = ["#4285f4", "#8ab4f8"];    // Googleブルー
  const MUSE: [string, string] = ["#a970ff", "#e3a6ff"];   // Muse パープル
  const WARMC = "#ffb14e", COOLC = "#00d2c4", INK = "#eee8d6";
  const FONT = "夜永オールド明朝 Bold"; // 夜永 Bold。ja-JP環境のピッカーが返す日本語ファミリ名（英名"Yonaga Old Mincho Bold"では一致しない）

  const label = (txt: string, x: number, y: number, size: number, color: string, w: number, align: "left" | "center" | "right" = "left") => {
    const it = createItem("Label", { x, y });
    it.format = txt; it.style.fontSize = size; it.style.color = color; it.style.align = align; it.rect.w = w; it.rect.h = size + 6;
    add(it);
  };

  // 丸ゲージ＋中心に%（負荷系）。title を上に添える。
  const gauge = (x: number, top: number, size: number, sensor: string | undefined, grad: [string, string], title: string, titleColor: string) => {
    label(title, x, top, 20, titleColor, size, "center");
    const gy = top + 26;
    const g = createItem("Gauge", { x, y: gy });
    g.rect.w = size; g.rect.h = size; g.sensorSrc = sensor; g.range = [0, 100]; g.format = "%d";
    g.style.color = grad[0]; g.useGradient = true; g.gradColor = grad[1]; // 2色ラジアルグラデ
    add(g);
    const t = createItem("SensorText", { x, y: Math.round(gy + size * 0.36) });
    t.sensorSrc = sensor; t.format = "%d%"; t.style.fontSize = Math.round(size * 0.26);
    t.style.color = INK; t.style.align = "center"; t.rect.w = size; t.rect.h = Math.round(size * 0.32);
    add(t);
  };

  // ラベル＋横バー＋右寄せ値。labelW でラベル欄幅を可変（使用量は長いので広め）。
  const bar = (x: number, y: number, w: number, title: string, sensor: string | undefined, range: [number, number], c: [string, string], valueFmt: string, titleColor = "#cbb8a6", labelW = 60) => {
    label(title, x, y + 3, 14, titleColor, labelW - 2, "left");
    const bx = x + labelW + 2;
    const b = createItem("BarH", { x: bx, y });
    b.rect.w = w - (labelW + 2) - 62; b.rect.h = 20; b.sensorSrc = sensor; b.range = range;
    b.style.color = c[0]; b.useGradient = true; b.gradColor = c[1];
    b.bgColor = "#161616"; b.bgOpacity = 1; b.frameColor = "#2a2a2a"; b.frameOpacity = 1;
    add(b);
    const v = createItem("SensorText", { x: x + w - 60, y: y + 3 });
    v.sensorSrc = sensor; v.format = valueFmt; v.style.fontSize = 14; v.style.color = INK; v.style.align = "right"; v.rect.w = 60; v.rect.h = 20;
    add(v);
  };

  // ラベル＋数値（バーにしない量。残りトークン数など）。
  const valueRow = (x: number, y: number, w: number, title: string, sensor: string, fmt: string, color: string, labelW = 60) => {
    label(title, x, y + 3, 14, color, labelW - 2, "left");
    const t = createItem("SensorText", { x: x + labelW + 2, y: y + 2 });
    t.sensorSrc = sensor; t.format = fmt; t.style.fontSize = 15; t.style.color = INK; t.style.align = "left"; t.rect.w = w - (labelW + 2); t.rect.h = 22;
    add(t);
  };

  // ラベル＋リセットまでの残り時間カウントダウン。
  const resetRow = (x: number, y: number, w: number, title: string, sensor: string, color: string, labelW = 60) => {
    label(title, x, y + 3, 14, color, labelW - 2, "left");
    const t = createItem("SensorText", { x: x + labelW + 2, y: y + 2 });
    t.sensorSrc = sensor; t.format = "残り %t"; t.style.fontSize = 15; t.style.color = INK; t.style.align = "left"; t.rect.w = w - (labelW + 2); t.rect.h = 22;
    add(t);
  };

  // --- センサー束縛（実機） ---
  const cpuLoad = pick("CPU Total", "Load");
  const cpuTemp = pick("CPU Package", "Temperature");
  const ram = pick("Memory", "Load", "Total Memory");
  const gpuLoad = pick("GPU Core", "Load", "NVIDIA");
  const gpuTemp = pick("GPU Core", "Temperature", "NVIDIA");
  const vram = pick("GPU Memory", "Load", "NVIDIA");
  const netDown = pickNetwork(sensors.list, ["Download Speed", "download", "ダウンロード"], ["イーサネット", "ethernet"])?.id;
  const netUp = pickNetwork(sensors.list, ["Upload Speed", "upload", "アップロード"], ["イーサネット", "ethernet"])?.id;
  // 使用量は固定ID（usageイベント）を直接参照
  const CU = (n: string) => `Claude|${n}|Usage`, CR = (n: string) => `Claude|${n}|Reset`;
  const XU = (n: string) => `Codex|${n}|Usage`, XR = (n: string) => `Codex|${n}|Reset`;
  const AU = (id: string) => `Antigravity|${id}|Usage`, AR = (id: string) => `Antigravity|${id}|Reset`; // id は枠の id（gemini-5h 等）
  const MU = (n: string) => `Muse|${n}|Usage`, MR = (n: string) => `Muse|${n}|Reset`;

  // --- 上段: CPU（左）/ ネットワーク（中）/ GPU（右） ---
  gauge(215, 24, 170, cpuLoad, WARM, "CPU", WARMC); // バー列(60..540)中心=300
  bar(60, 236, 480, "温度", cpuTemp, [0, 100], TEMP, "%d°C");
  bar(60, 268, 480, "RAM", ram, [0, 100], MEM, "%d%");

  gauge(1535, 24, 170, gpuLoad, COOL, "GPU", COOLC); // バー列(1380..1860)中心=1620
  bar(1380, 236, 480, "温度", gpuTemp, [0, 100], TEMP, "%d°C");
  bar(1380, 268, 480, "VRAM", vram, [0, 100], MEM, "%d%");

  label("NETWORK  ↓ / ↑", 600, 24, 17, COOLC, 720, "left");
  const graph = createItem("GraphLine", { x: 600, y: 50 });
  graph.rect.w = 720; graph.rect.h = 172; // 下に総電力を置くため、左右の温度行の手前(222)で止める graph.unit = "Kbps"; graph.autoUnit = true; graph.valueScale = 8; // KB/s→Kbps
  graph.graphStyle = "dual-basic"; graph.style.color = COOL[0]; graph.color2 = "#ff3484";
  graph.sensorSrc = netDown; graph.sensorSrc2 = netUp; graph.bgOpacity = 0.25;
  add(graph);

  // 総消費電力。CPU と GPU のあいだ＝中央列に置く。
  // 左右の2段（温度 y=236 / RAM・VRAM y=268）と高さをそろえ、上段に大きな数値、下段に全幅のバー。
  // サイドカーが PC 全体（コンセント側）の推定を出していればそれを使い、無ければ CPU+GPU の合算にする。
  const sysId = systemPowerId(sensors.list);
  const powerIds = totalPowerIds(sensors.list); // プロパティの「★ Total Power」と同じ解決
  // 推定値を表示するときは、実測と取り違えないよう明記する。
  const powerTitle = sysId ? "総消費電力（推定・コンセント側）"
    : gpuPowerIsEstimated(sensors.list) ? "総消費電力  CPU + GPU（GPUは推定）" : "総消費電力  CPU + GPU";
  const bindPower = (it: PanelItem) => { if (sysId) it.sensorSrc = sysId; else it.sensorSum = powerIds; };
  label(powerTitle, 600, 239, 14, PWR[0], 400, "left");
  const pv = createItem("SensorText", { x: 1120, y: 228 });
  bindPower(pv); pv.format = "%d W"; pv.style.fontSize = 26; pv.style.color = INK; pv.style.align = "right";
  pv.rect.w = 200; pv.rect.h = 32;
  add(pv);
  const pb = createItem("BarH", { x: 600, y: 268 });
  // 上限は PC 全体なら 800W（このクラスの構成で全負荷時に届く程度）、CPU+GPU だけなら 650W（dense の上限の合計）。
  pb.rect.w = 720; pb.rect.h = 20; bindPower(pb); pb.range = [0, sysId ? 800 : 650];
  pb.style.color = PWR[0]; pb.useGradient = true; pb.gradColor = PWR[1];
  pb.bgColor = "#161616"; pb.bgOpacity = 1; pb.frameColor = "#2a2a2a"; pb.frameOpacity = 1;
  add(pb);

  // 仕切り
  const div = createItem("Line", { x: 60, y: 302 });
  div.rect.w = 1800; div.rect.h = 2; div.style.color = "#333"; div.lineWidth = 1; add(div);

  // --- 下段: AI の使用量。4列（Claude / Codex / Antigravity / Muse）、各列は 見出し → 使用率のバー → リセット の順 ---
  // 列幅 420・間隔 40 で 60..1860 に収め、行は 34px 刻みで全列の高さをそろえる。
  const COL_W = 420, COL_X = [60, 520, 980, 1440], ROW0 = 346, ROW_H = 34, LABEL_W = 120;
  type Row = { kind: "bar" | "reset"; title: string; id: string } | { kind: "value"; title: string; id: string; fmt: string };
  const column = (i: number, name: string, c: [string, string], rows: Row[]) => {
    const x = COL_X[i];
    label(name, x, 312, 20, c[0], COL_W, "left");
    rows.forEach((r, k) => {
      const y = ROW0 + k * ROW_H;
      if (r.kind === "bar") bar(x, y, COL_W, r.title, r.id, [0, 100], c, "%d%", c[0], LABEL_W);
      else if (r.kind === "value") valueRow(x, y, COL_W, r.title, r.id, r.fmt, c[0], LABEL_W);
      else resetRow(x, y, COL_W, r.title, r.id, c[0], LABEL_W);
    });
  };
  column(0, "Claude", CLAUDE, [
    { kind: "bar", title: "5h 使用率", id: CU("5h 使用率") },
    { kind: "bar", title: "7d 使用率", id: CU("7d 使用率") },
    { kind: "reset", title: "5h リセット", id: CR("5h リセット") },
    { kind: "reset", title: "7d リセット", id: CR("7d リセット") },
  ]);
  // Codex の枠はプランで違う（plus は 5h と 7d、Go は 30d の1枠だけ。2026-12-10 実測）。センサー名も枠の長さで変わる。
  // いま値が届いている Codex の使用率から枠を拾う（カタログには前のプランの名前も残るので、値の有無で選ぶ）。
  // まだ何も届いていなければ plus の形（5h と 7d）で置く。並びは Claude 列と同じ。
  const codexWins = sensors.list
    .filter((s) => s.hw === "Codex" && s.type === "Usage" && sensors.usageIds.has(s.id))
    .map((s) => s.name.replace(" 使用率", ""));
  const codexHas5h = codexWins.length === 0 || codexWins.includes("5h");
  const codexLong = codexWins.find((w) => w !== "5h") ?? "7d";
  column(1, "Codex", CODEX, [
    ...(codexHas5h ? [{ kind: "bar" as const, title: "5h 使用率", id: XU("5h 使用率") }] : []),
    { kind: "bar", title: `${codexLong} 使用率`, id: XU(`${codexLong} 使用率`) },
    ...(codexHas5h ? [{ kind: "reset" as const, title: "5h リセット", id: XR("5h リセット") }] : []),
    { kind: "reset", title: `${codexLong} リセット`, id: XR(`${codexLong} リセット`) },
  ]);
  // Antigravity は Gemini と Claude/GPT の2グループ。使っていない枠はリセット時刻が来ないので、Gemini 5h だけ数える。
  column(2, "Antigravity", AGY, [
    { kind: "bar", title: "Gemini 5h", id: AU("gemini-5h") },
    { kind: "bar", title: "Gemini 週", id: AU("gemini-weekly") },
    { kind: "bar", title: "Claude/GPT 5h", id: AU("3p-5h") },
    { kind: "bar", title: "Claude/GPT 週", id: AU("3p-weekly") },
    { kind: "reset", title: "Gemini 5h", id: AR("gemini-5h") },
  ]);
  // Muse はツールバーで Muse アプリのフォルダを指定したときだけ値が来る。
  column(3, "Muse", MUSE, [
    { kind: "bar", title: "週 使用率", id: MU("週 使用率") },
    { kind: "bar", title: "トップアップ", id: MU("トップアップ使用率") },
    { kind: "value", title: "トップアップ残り", id: "Muse|トップアップ残り|Tokens", fmt: "%.1fB トークン" }, // 10億単位
    { kind: "reset", title: "週 リセット", id: MR("週 リセット") },
  ]);

  // 全テキストのフォントを夜永 Bold に統一（テキスト以外のitemに入っても無害）
  for (const it of items) it.style.fontFamily = FONT;
  panel.items = items;
  return panel;
}

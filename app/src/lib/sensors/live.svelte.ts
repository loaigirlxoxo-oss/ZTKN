import { listen } from "@tauri-apps/api/event";
import { invoke } from "@tauri-apps/api/core";
import { onLive } from "./livePoll";
import { editor } from "$lib/editor/editorState.svelte";

export interface LiveSensor { id: string; name: string; hw: string; type: string; unit: string; }
interface RawSensor extends LiveSensor { value: number; }

const CATALOG_KEY = "sensor-catalog-v4"; // v4=hw/name変更追跡（旧版の stale hw 値を一掃）
const OLD_KEYS = ["sensor-catalog-v1", "sensor-catalog-v2", "sensor-catalog-v3"]; // 旧版を掃除
const hasLS = typeof localStorage !== "undefined";

// サイドカー(LHM)からの実センサーをフロントへ取り込むハブ。
// "sensors" イベント(JSON)を受けて editor へ値を流し、センサーのカタログ（一度見たら消えない）を保持する。
class SensorHub {
  list = $state<LiveSensor[]>([]);
  status = $state<string>("起動中…");
  private started = false;
  private onReady: ((list: LiveSensor[]) => void) | null = null;
  // 一度でも観測したセンサーを残すカタログ。瞬間的に値が欠けても一覧から消えないようにする。
  private catalog = new Map<string, LiveSensor>();
  /** 直近の使用量イベントに入っていたセンサー ID。値の表（editor.usageValues）は古い ID も持ち続けるので、
   *  「いま届いているか」はこちらで見る（プラン変更で Codex の枠が 30d → 5h/7d に変わった等）。 */
  usageIds = new Set<string>();

  constructor() {
    // 前回のカタログを復元（emit前や欠落中でもピッカーに全件出す＝「見えるものだけ」を解消）
    if (hasLS) {
      for (const k of OLD_KEYS) { try { localStorage.removeItem(k); } catch { /* 無視 */ } } // 旧版を掃除
      try {
        const raw = localStorage.getItem(CATALOG_KEY);
        if (raw) {
          for (const s of JSON.parse(raw) as LiveSensor[]) this.catalog.set(s.id, s);
          if (this.catalog.size) this.list = this.sorted();
        }
      } catch { /* 壊れていたら無視して空から */ }
    }
  }

  private sorted(): LiveSensor[] {
    return [...this.catalog.values()].sort((a, b) => a.hw.localeCompare(b.hw) || a.name.localeCompare(b.name));
  }

  private persist(): void {
    if (!hasLS) return;
    try { localStorage.setItem(CATALOG_KEY, JSON.stringify([...this.catalog.values()])); } catch { /* 容量超過等は無視 */ }
  }

  // カタログを空にして次tickから作り直す（ハード変更や旧データ掃除用）
  clearCatalog(): void {
    this.catalog.clear();
    this.list = [];
    if (hasLS) { try { localStorage.removeItem(CATALOG_KEY); } catch { /* 無視 */ } }
  }

  // 最初に一覧が揃ったとき一度だけ呼ぶコールバック（サンプルの自動割当に使う）
  whenReady(cb: (list: LiveSensor[]) => void): void {
    if (this.list.length > 0) cb(this.list);
    else this.onReady = cb;
  }

  // 使用量イベント({source,sensors})を取り込む。値は usageValues へ、カタログはピッカー用に成長させる。
  private ingestUsage(raw: string): void {
    let payload: { sensors: RawSensor[] };
    try { payload = JSON.parse(raw); } catch { return; }
    const m = new Map<string, number>();
    let changed = false;
    for (const s of payload.sensors) {
      m.set(s.id, s.value);
      const existing = this.catalog.get(s.id);
      // hw/name/type が変わった場合も更新（コードバージョンアップ追従）
      if (!existing || existing.hw !== s.hw || existing.name !== s.name || existing.type !== s.type) {
        this.catalog.set(s.id, { id: s.id, name: s.name, hw: s.hw, type: s.type, unit: s.unit });
        changed = true;
      }
    }
    editor.setUsageValues(m);
    this.usageIds = new Set(m.keys());
    if (changed) { this.list = this.sorted(); this.persist(); }
  }

  async start(): Promise<void> {
    if (this.started) return;
    this.started = true;
    // センサー値はイベントでなく Rust の最新値置き場から取りに行く（livePoll.ts の説明）。
    onLive("sensors", (raw) => {
      let payload: { source: string; sensors: RawSensor[] };
      try {
        payload = JSON.parse(raw);
      } catch {
        return;
      }
      const m = new Map<string, number>();
      let grew = false;
      for (const s of payload.sensors) {
        m.set(s.id, s.value);
        if (!this.catalog.has(s.id)) {
          this.catalog.set(s.id, { id: s.id, name: s.name, hw: s.hw, type: s.type, unit: s.unit });
          grew = true;
        }
      }
      editor.setValues(m);
      // カタログに新顔が増えたときだけ一覧を作り直して保存（毎tickの再構築を避ける）
      if (grew) { this.list = this.sorted(); this.persist(); }
      this.status = `${payload.source ?? "?"} / ${payload.sensors.length} 値 / カタログ ${this.catalog.size}`;
      if (this.onReady && this.list.length > 0) {
        const cb = this.onReady;
        this.onReady = null;
        cb(this.list);
      }
    });
    await listen<string>("sensor-status", (e) => {
      if (e.payload === "connected") this.status = "接続済み";
      else if (e.payload === "disconnected") this.status = "切断（再接続中…）";
      // サイドカーが固まって出力が止まった。Rust 側が止めて起動し直す。
      else if (e.payload === "stalled") this.status = "応答なし（再起動中…）";
      // サイドカーがドライバの中で止まり、強制終了しても消えない。PC の再起動でしか戻らない。
      else if (e.payload === "driver-hung") this.status = "センサーのドライバが応答しません（PCの再起動が必要です）";
      else this.status = e.payload;
    });
    // AI使用量。実センサーとは別スロットへ入れ、カタログに載せてピッカーに出す。
    // "usage" はプラン残量、"agent-usage" は実行中・承認待ちの件数。
    onLive("usage", (raw) => this.ingestUsage(raw));
    onLive("agent-usage", (raw) => this.ingestUsage(raw));
    // 起動直後は poller の初回emitを取り逃す可能性があるので、一度だけ即取得して種にする。
    invoke<string>("get_claude_usage_event").then((j) => this.ingestUsage(j)).catch(() => { /* 未ログイン等は無視 */ });
  }
}

export const sensors = new SensorHub();

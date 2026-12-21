export type ToastKind = 'ok' | 'err' | 'info';

export interface Toast {
  id: number;
  msg: string;
  kind: ToastKind;
  count: number;
}

const MAX_VISIBLE = 5;

// Errors stay long enough to be read; longer messages stay longer.
function lifetime(kind: ToastKind, msg: string) {
  const base = kind === 'err' ? 12000 : kind === 'info' ? 6000 : 4500;
  return Math.min(30000, base + msg.length * 30);
}

type Hold = 'pointer' | 'focus';
interface Timer { handle: ReturnType<typeof setTimeout> | null; left: number; since: number }

export class ToastStore {
  items = $state.raw<Toast[]>([]);
  private nextId = 1;
  private timers = new Map<number, Timer>();
  private held = new Map<number, Set<Hold>>();

  /** Show a notice. The same message shown again only bumps a counter and restarts the timer. */
  add = (msg: string, kind: ToastKind = 'info') => {
    const same = this.items.find((t) => t.msg === msg && t.kind === kind);
    if (same) {
      this.items = this.items.map((t) => (t.id === same.id ? { ...t, count: t.count + 1 } : t));
      this.arm(same.id, lifetime(kind, msg));
      return;
    }
    const id = this.nextId++;
    const next = [...this.items, { id, msg, kind, count: 1 }];
    if (next.length > MAX_VISIBLE) {
      // Preserve errors when lower-priority notices arrive in a burst.
      let index = next.findIndex(t => t.kind !== 'err' && !this.held.has(t.id));
      if (index < 0) index = next.findIndex(t => !this.held.has(t.id));
      const [removed] = next.splice(index, 1);
      if (removed.id === id) return;
      this.forget(removed.id);
    }
    this.items = next;
    this.arm(id, lifetime(kind, msg));
  };

  dismiss = (id: number) => {
    this.forget(id);
    this.items = this.items.filter((t) => t.id !== id);
  };

  /** Keep a notice on screen while the pointer or keyboard focus is on it. */
  pause = (id: number, reason: Hold) => {
    if (!this.timers.has(id)) return;
    const holds = this.held.get(id) ?? new Set<Hold>();
    this.held.set(id, holds.add(reason));
    const t = this.timers.get(id);
    if (!t || t.handle === null) return;
    clearTimeout(t.handle);
    t.handle = null;
    t.left = Math.max(2000, t.left - (Date.now() - t.since));
  };

  resume = (id: number, reason: Hold) => {
    const holds = this.held.get(id);
    if (!holds?.delete(reason) || holds.size) return;
    this.held.delete(id);
    const t = this.timers.get(id);
    if (t && t.handle === null) this.run(id, t.left);
  };

  private arm(id: number, ms: number) {
    const old = this.timers.get(id);
    if (old?.handle != null) clearTimeout(old.handle);
    this.timers.set(id, { handle: null, left: ms, since: Date.now() });
    if (!this.held.has(id)) this.run(id, ms);
  }

  private run(id: number, ms: number) {
    const t = this.timers.get(id);
    if (!t) return;
    t.left = ms;
    t.since = Date.now();
    t.handle = setTimeout(() => this.dismiss(id), ms);
  }

  private forget(id: number) {
    const t = this.timers.get(id);
    if (t?.handle != null) clearTimeout(t.handle);
    this.timers.delete(id);
    this.held.delete(id);
  }
}

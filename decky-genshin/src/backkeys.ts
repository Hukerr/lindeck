// Steam button codes also identify bindings in old saves. The independent
// bit values are the four-button mask sent by _deck_grip_mask in main.py.
export type BackButton = "L4" | "R4" | "L5" | "R5";
export type BackAction =
  | "none" | "previous" | "collect" | "confirm" | "pause" | "visit"
  | "undoRecent" | "confirmRecent";
export type BackBindings = Record<BackButton, BackAction>;

type Context = { game: number; id: number; recent: number; now: number };
type Action = Exclude<BackAction, "none">;

export const BACK_BUTTONS: readonly {id: BackButton; key: number; bit: number; label: string}[] = [
  {id:"L4", key:44, bit:1, label:"左上 L4"},
  {id:"R4", key:45, bit:2, label:"右上 R4"},
  {id:"L5", key:32, bit:4, label:"左下 L5"},
  {id:"R5", key:33, bit:8, label:"右下 R5"},
];

export const BACK_ACTION_OPTIONS: readonly {data: BackAction; label: string}[] = [
  {data:"none", label:"不使用"},
  {data:"previous", label:"上一点"},
  {data:"collect", label:"确认当前点"},
  {data:"confirm", label:"确认完成"},
  {data:"pause", label:"暂停 / 继续切点"},
  {data:"visit", label:"跳过，留待复核"},
  {data:"undoRecent", label:"撤回最近切点"},
  {data:"confirmRecent", label:"补记上一站"},
];

export const defaultBackBindings: BackBindings = {
  L4:"previous", R4:"confirm", L5:"pause", R5:"visit",
};

const ACTIONS = new Set<BackAction>(BACK_ACTION_OPTIONS.map(option => option.data));
const BUTTON_BY_KEY: Record<number, BackButton> = Object.fromEntries(
  BACK_BUTTONS.map(button => [button.key, button.id]),
) as Record<number, BackButton>;
const STALE_MS = 5000;

function validAction(value: unknown): BackAction {
  return typeof value === "string" && ACTIONS.has(value as BackAction) ? value as BackAction : "none";
}

// Accept named keys and numeric Steam button codes so a hand-edited old save
// can still be normalized without enabling an unknown action.
export function normalizeBackBindings(value: unknown, migrateOldDefault = false): BackBindings {
  const source = value && typeof value === "object" && !Array.isArray(value)
    ? value as Record<string, unknown> : {};
  const legacyDefault = migrateOldDefault && source.L4 === "previous" && source.R4 === "collect" &&
    source.L5 === "pause" && source.R5 === "visit";
  return Object.fromEntries(BACK_BUTTONS.map(button => {
    const value = source[button.id] ?? source[String(button.key)] ?? defaultBackBindings[button.id];
    return [button.id, legacyDefault && button.id === "R4" ? "confirm" : validAction(value)];
  })) as BackBindings;
}

export class BackKeys {
  private held = new Map<string, Context>();
  private game = 0;
  private bindings: BackBindings = {...defaultBackBindings};
  private received = new Set<BackButton>();

  // Verification belongs to the physical button that completed a stroke.
  get verified() { return this.received.size > 0; }
  verifiedButton(button: BackButton) { return this.received.has(button); }

  setBindings(bindings: BackBindings) {
    const next = normalizeBackBindings(bindings);
    if (BACK_BUTTONS.every(button => next[button.id] === this.bindings[button.id])) return;
    this.reset();
    this.bindings = next;
  }

  clear() { this.held.clear(); }

  reset() {
    this.clear();
    this.received.clear();
    this.game = 0;
  }

  pressing(now: number) {
    for (const down of this.held.values()) {
      const elapsed = now - down.now;
      if (elapsed >= 0 && elapsed < STALE_MS) return true;
    }
    return false;
  }

  event(controller: number, key: number, pressed: boolean, context: Context): Action | null {
    const { game, id, recent, now } = context;
    if (game !== this.game) {
      this.reset();
      this.game = game;
    }
    if (!Number.isSafeInteger(controller) || controller < 0 || typeof pressed !== "boolean" ||
        !Number.isSafeInteger(key) || !Number.isSafeInteger(game) || game <= 0 ||
        !Number.isSafeInteger(id) || id <= 0 || !Number.isSafeInteger(recent) ||
        recent < -1 || !Number.isFinite(now)) return null;

    const button = BUTTON_BY_KEY[key];
    const binding = button && this.bindings[button];
    if (!button || !binding || binding === "none") return null;
    const slot = controller + "/" + key;
    const down = this.held.get(slot);
    if (pressed) {
      if (!down) this.held.set(slot, { ...context }); // Ignore repeat events.
      return null;
    }

    this.held.delete(slot);
    if (!down || down.id !== id || now < down.now || now - down.now >= STALE_MS) return null;
    // A release after a target/context change must never operate on the new
    // target. The context captured at press time remains authoritative.
    if (down.recent !== recent) return null;
    this.received.add(button);
    return binding;
  }
}

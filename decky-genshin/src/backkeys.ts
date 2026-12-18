// SteamClient.Input.RegisterForControllerInputMessages delivers controller index,
// ControllerInputGamepadButton and a pressed flag. No device access or remapping.
export type BackPair = "lower" | "upper";
type Context = { pair: BackPair; game: number; id: number; recent: number; now: number };
type Action = "previous" | "collect" | "pause" | "visit" | "undoRecent" | "confirmRecent";
const LONG_MS = 700;
const STALE_MS = 5000;

export class BackKeys {
  private held = new Map<string, Context>();
  private game = 0;
  private pair: BackPair = "lower";
  private received = false;

  // Registration alone says nothing about whether Steam delivers in-game input.
  get verified() { return this.received; }

  clear() { this.held.clear(); }

  reset() {
    this.clear();
    this.received = false;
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
    const { pair, game, id, recent, now } = context;
    if (pair !== this.pair || game !== this.game) {
      this.reset();
      this.pair = pair;
      this.game = game;
    }
    if (!Number.isSafeInteger(controller) || controller < 0 || typeof pressed !== "boolean" ||
        !Number.isSafeInteger(game) || game <= 0 || !Number.isSafeInteger(id) || id <= 0 ||
        !Number.isSafeInteger(recent) || recent < -1 || !Number.isFinite(now)) return null;

    // LBACK/RBACK = 32/33, LBACK_UPPER/RBACK_UPPER = 44/45.
    const left = pair === "upper" ? 44 : 32;
    if (key !== left && key !== left + 1) return null;
    const slot = controller + "/" + key;
    const down = this.held.get(slot);
    if (pressed) {
      if (!down) this.held.set(slot, { ...context }); // Ignore repeat events.
      return null;
    }

    this.held.delete(slot);
    if (!down || down.id !== id || now < down.now || now - down.now >= STALE_MS) return null;
    const long = now - down.now >= LONG_MS;
    // A short release must never silently change from correcting a previous
    // arrival into confirming the next one as the correction window expires.
    if (!long && down.recent !== recent) return null;
    this.received = true;
    if (long) return key === left ? "pause" : "visit";
    if (recent >= 0) return key === left ? "undoRecent" : "confirmRecent";
    return key === left ? "previous" : "collect";
  }
}

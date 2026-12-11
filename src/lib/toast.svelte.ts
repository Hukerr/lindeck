export type ToastKind = "ok" | "warn" | "error" | "info";

export interface ToastItem {
  id: number;
  kind: ToastKind;
  message: string;
}

let seq = 1;

class ToastStore {
  items = $state<ToastItem[]>([]);

  push(kind: ToastKind, message: string, durationMs = 3400) {
    const id = seq++;
    this.items = [...this.items.slice(-3), { id, kind, message }];
    setTimeout(() => {
      this.dismiss(id);
    }, durationMs);
  }

  ok(message: string) {
    this.push("ok", message);
  }

  warn(message: string) {
    this.push("warn", message, 4200);
  }

  error(message: string) {
    this.push("error", message, 5200);
  }

  info(message: string) {
    this.push("info", message);
  }

  dismiss(id: number) {
    this.items = this.items.filter((t) => t.id !== id);
  }
}

export const toast = new ToastStore();

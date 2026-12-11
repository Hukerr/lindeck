export function formatBytes(bytes: number | null | undefined, digits = 1): string {
  if (bytes == null || !Number.isFinite(bytes) || bytes <= 0) return "0 B";
  const units = ["B", "KB", "MB", "GB", "TB"];
  let value = bytes;
  let idx = 0;
  while (value >= 1024 && idx < units.length - 1) {
    value /= 1024;
    idx += 1;
  }
  const precision = idx <= 1 ? 0 : digits;
  return `${value.toFixed(precision)} ${units[idx]}`;
}

export function formatUptime(secs: number | null | undefined): string {
  if (!secs || secs <= 0) return "—";
  const d = Math.floor(secs / 86400);
  const h = Math.floor((secs % 86400) / 3600);
  const m = Math.floor((secs % 3600) / 60);
  if (d > 0) return `${d}天 ${h}小时 ${m}分`;
  if (h > 0) return `${h}小时 ${m}分`;
  return `${m} 分钟`;
}

export function formatTemp(c: number | null | undefined): string {
  if (c == null || !Number.isFinite(c)) return "—";
  return `${c.toFixed(1)} °C`;
}

export function formatWatts(w: number | null | undefined): string {
  if (w == null || !Number.isFinite(w)) return "—";
  return `${w.toFixed(1)} W`;
}

export function formatTimeShort(iso: string): string {
  try {
    const d = new Date(iso);
    if (Number.isNaN(d.getTime())) return iso;
    const pad = (n: number) => String(n).padStart(2, "0");
    return `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())} ${pad(d.getHours())}:${pad(d.getMinutes())}:${pad(d.getSeconds())}`;
  } catch {
    return iso;
  }
}

export function clampPct(val: number | null | undefined): number {
  if (val == null || !Number.isFinite(val)) return 0;
  return Math.max(0, Math.min(100, val));
}

import { invoke } from "@tauri-apps/api/core";
import { isTauriRuntime } from "./api";
import type { BlockDeviceInfo } from "./types";

export interface SystemBoardSpec {
  device_model: string;
  manufacturer: string;
  board_name: string;
  board_version: string;
  bios_vendor: string;
  bios_version: string;
  bios_date: string;
  os_pretty: string;
  kernel_version: string;
  arch: string;
  desktop_env: string;
  display_server: string;
}

export interface CpuHardwareSpec {
  model: string;
  vendor: string;
  physical_cores: number;
  logical_threads: number;
  base_mhz: number | null;
  max_mhz: number | null;
  current_mhz: number | null;
  cache_summary: string;
  governor: string;
  isa_highlights: string[];
}

export interface GpuHardwareSpec {
  name: string;
  vendor: string;
  driver: string;
  vram_total_bytes: number | null;
  vram_used_bytes: number | null;
  mesa_or_gl_version: string;
  vulkan_driver: string;
  pci_slot: string;
}

export interface MemoryHardwareSpec {
  total_bytes: number;
  available_bytes: number;
  swap_total_bytes: number;
  detail_note: string;
}

export interface DisplayHardwareSpec {
  name: string;
  friendly_name: string;
  resolution: string;
  refresh_hz: number | null;
  scale: number | null;
  primary: boolean;
  connected: boolean;
}

export interface NetworkHardwareSpec {
  kind: "wifi" | "ethernet" | "bluetooth" | string;
  name: string;
  interface: string;
  driver: string;
}

export interface PowerHardwareSpec {
  battery_present: boolean;
  battery_model: string;
  battery_technology: string;
  status: string;
  capacity_pct: number | null;
  health_pct: number | null;
  energy_full_wh: number | null;
  energy_design_wh: number | null;
  power_now_w: number | null;
  ac_online: boolean | null;
  ac_label: string;
}

export interface HardwareSpecReport {
  generated_at: string;
  summary_title: string;
  platform_badge: string;
  system: SystemBoardSpec;
  cpu: CpuHardwareSpec;
  gpus: GpuHardwareSpec[];
  memory: MemoryHardwareSpec;
  storage: BlockDeviceInfo[];
  displays: DisplayHardwareSpec[];
  network_devices: NetworkHardwareSpec[];
  power: PowerHardwareSpec;
  plain_text_sheet: string;
}

export interface HardwareExportResult {
  path: string;
  filename: string;
  bytes_written: number;
}

const MOCK_HARDWARE_SPEC: HardwareSpecReport = {
  generated_at: new Date().toISOString(),
  summary_title: "Valve Steam Deck OLED (Galileo)",
  platform_badge: "SteamOS 3.6.20 · Linux 6.5.0-valve22-1-neptune-65",
  system: {
    device_model: "Valve Steam Deck OLED (Galileo)",
    manufacturer: "Valve",
    board_name: "Galileo",
    board_version: "1",
    bios_vendor: "Insyde Corp.",
    bios_version: "F7G0112",
    bios_date: "08/14/2024",
    os_pretty: "SteamOS 3.6.20",
    kernel_version: "6.5.0-valve22-1-neptune-65",
    arch: "x86_64",
    desktop_env: "KDE Plasma",
    display_server: "Wayland",
  },
  cpu: {
    model: "AMD Custom APU 0932 (Zen 2 · 6nm)",
    vendor: "AMD",
    physical_cores: 4,
    logical_threads: 8,
    base_mhz: 2400,
    max_mhz: 3500,
    current_mhz: 2800,
    cache_summary: "L1 256 KB · L2 2 MB · L3 4 MB",
    governor: "schedutil",
    isa_highlights: ["AVX2", "FMA", "AES-NI", "SSE4.2", "SHA", "AMD-V"],
  },
  gpus: [
    {
      name: "AMD Custom GPU 0405 (RADV VANGOGH · RDNA 2 8 CU)",
      vendor: "AMD",
      driver: "amdgpu",
      vram_total_bytes: 1073741824,
      vram_used_bytes: 468000000,
      mesa_or_gl_version: "4.6 (Core Profile) Mesa 24.1.4",
      vulkan_driver: "radv · Vulkan 1.3.289",
      pci_slot: "0000:04:00.0",
    },
  ],
  memory: {
    total_bytes: 16_008_000_000,
    available_bytes: 10_640_000_000,
    swap_total_bytes: 1_073_741_824,
    detail_note: "LPDDR5 板载统一内存（与 APU 共享显存）",
  },
  storage: [
    {
      name: "nvme0n1",
      model: "KIOXIA BG5 512GB NVMe",
      size_bytes: 512_110_190_592,
      transport: "nvme",
      removable: false,
      rotational: false,
      media_kind: "nvme",
      mount_points: ["/", "/home"],
    },
    {
      name: "mmcblk0",
      model: "SanDisk Extreme 512GB A2",
      size_bytes: 511_800_000_000,
      transport: "mmc",
      removable: true,
      rotational: false,
      media_kind: "microsd",
      mount_points: ["/run/media/mmcblk0p1"],
    },
  ],
  displays: [
    {
      name: "eDP-1",
      friendly_name: "内置屏幕 (eDP-1)",
      resolution: "1280×800",
      refresh_hz: 90,
      scale: 1.0,
      primary: true,
      connected: true,
    },
  ],
  network_devices: [
    {
      kind: "wifi",
      name: "Qualcomm QCNFA765 Wi-Fi 6E",
      interface: "wlan0",
      driver: "ath11k_pci",
    },
    {
      kind: "bluetooth",
      name: "Qualcomm Bluetooth 5.3 Adapter (hci0)",
      interface: "hci0",
      driver: "btusb",
    },
  ],
  power: {
    battery_present: true,
    battery_model: "Valve Galileo 50Wh",
    battery_technology: "Li-ion",
    status: "Discharging",
    capacity_pct: 82,
    health_pct: 97.6,
    energy_full_wh: 48.8,
    energy_design_wh: 50.0,
    power_now_w: 11.4,
    ac_online: false,
    ac_label: "未接通外接电源",
  },
  plain_text_sheet: [
    "================ LinDeck 硬件配置单 ================",
    "设备型号：Valve Steam Deck OLED (Galileo)",
    "操作系统：SteamOS 3.6.20 (x86_64) · 内核 6.5.0-valve22-1-neptune-65",
    "桌面环境：KDE Plasma (Wayland)",
    "主板/BIOS：Valve Galileo | BIOS F7G0112 (08/14/2024)",
    "",
    "处理器  ：AMD Custom APU 0932 (Zen 2 · 6nm) (4 核 8 线程 · 最高 3.50 GHz)",
    "缓存    ：L1 256 KB · L2 2 MB · L3 4 MB",
    "显卡    ：AMD Custom GPU 0405 (RADV VANGOGH · RDNA 2 8 CU) · 显存 1.0 GiB · 驱动 amdgpu",
    "图形栈  ：4.6 (Core Profile) Mesa 24.1.4",
    "Vulkan  ：radv · Vulkan 1.3.289",
    "内存    ：14.9 GiB (可用 9.9 GiB · Swap 1.0 GiB)",
    "存储    ：[NVMe SSD] KIOXIA BG5 512GB NVMe (512 GB)",
    "        ：[microSD 卡] SanDisk Extreme 512GB A2 (512 GB)",
    "显示器  ：内置屏幕 (eDP-1) · 1280×800 @ 90Hz · 缩放 100% [主屏]",
    "网络无线：[Wi-Fi] Qualcomm QCNFA765 Wi-Fi 6E [ath11k_pci]",
    "        ：[蓝牙] Qualcomm Bluetooth 5.3 Adapter (hci0) [btusb]",
    "电池电源：满充 48.8 / 设计 50.0 Wh · 健康度 97.6%",
    "----------------------------------------------------",
    "由 LinDeck 本地采集生成（已自动隐藏序列号、IP 与本机路径）",
  ].join("\n"),
};

export async function getHardwareSpec(): Promise<HardwareSpecReport> {
  if (isTauriRuntime()) {
    return invoke("get_hardware_spec");
  }
  return structuredClone(MOCK_HARDWARE_SPEC);
}

export async function exportHardwareSpecTxt(): Promise<HardwareExportResult> {
  if (isTauriRuntime()) {
    return invoke("export_hardware_spec_txt");
  }
  const filename = `LinDeck-硬件配置单-${new Date().toISOString().slice(0, 10).replace(/-/g, "")}.txt`;
  return {
    path: `/home/deck/Downloads/${filename}`,
    filename,
    bytes_written: new TextEncoder().encode(MOCK_HARDWARE_SPEC.plain_text_sheet).length,
  };
}

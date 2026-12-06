import { PREFERENCE_KEYS, readJson, writeJson } from '../../services/preferences';

export interface CpuProfile {
  name: string;
  threads: number;
  ram: number;
}

export interface GpuProfile {
  name: string;
  vendor: string;
  renderer: string;
}

export interface BrowserFingerprintConfig {
  enabled: boolean;
  webrtcShield: boolean;
  cpu: string;
  gpu: string;
  threads: number;
  ram: number;
  gpuVendor: string;
  gpuRenderer: string;
}

export const CPU_POOL: CpuProfile[] = [
  { name: 'Intel Core i3-10100', threads: 8, ram: 8 },
  { name: 'Intel Core i3-12100', threads: 8, ram: 16 },
  { name: 'Intel Core i5-10400F', threads: 12, ram: 16 },
  { name: 'Intel Core i5-11400', threads: 12, ram: 16 },
  { name: 'Intel Core i5-1135G7', threads: 8, ram: 8 },
  { name: 'Intel Core i7-1165G7', threads: 8, ram: 16 },
  { name: 'Intel Core i5-8250U', threads: 8, ram: 8 },
  { name: 'Intel Core i7-8550U', threads: 8, ram: 8 },
  { name: 'Intel Core i3-1115G4', threads: 4, ram: 8 },
  { name: 'AMD Ryzen 3 3200G', threads: 4, ram: 8 },
  { name: 'AMD Ryzen 3 4300G', threads: 8, ram: 8 },
  { name: 'AMD Ryzen 5 3500X', threads: 6, ram: 16 },
  { name: 'AMD Ryzen 5 2600', threads: 12, ram: 16 },
  { name: 'AMD Ryzen 5 1600', threads: 12, ram: 16 },
  { name: 'AMD Ryzen 5 3600', threads: 12, ram: 16 },
  { name: 'AMD Ryzen 5 5600X', threads: 12, ram: 16 },
  { name: 'AMD Ryzen 5 5600G', threads: 12, ram: 16 },
  { name: 'AMD Ryzen 7 3700X', threads: 16, ram: 16 },
  { name: 'AMD Ryzen 7 5700X', threads: 16, ram: 32 },
  { name: 'AMD Ryzen 7 5800X', threads: 16, ram: 32 },
  { name: 'Intel Core i5-12400F', threads: 12, ram: 16 },
  { name: 'Intel Core i5-12600K', threads: 16, ram: 32 },
  { name: 'Intel Core i5-13400F', threads: 16, ram: 16 },
  { name: 'Intel Core i5-13600K', threads: 20, ram: 32 },
  { name: 'Intel Core i5-14400F', threads: 16, ram: 32 },
  { name: 'Intel Core i5-14600K', threads: 20, ram: 32 },
  { name: 'Intel Core i7-10700K', threads: 16, ram: 16 },
  { name: 'Intel Core i7-11700K', threads: 16, ram: 32 },
  { name: 'AMD Ryzen 7 7700X', threads: 16, ram: 32 },
  { name: 'AMD Ryzen 7 7800X3D', threads: 16, ram: 32 },
  { name: 'AMD Ryzen 9 5900X', threads: 24, ram: 32 },
  { name: 'AMD Ryzen 9 5950X', threads: 32, ram: 64 },
  { name: 'AMD Ryzen 9 7900X', threads: 24, ram: 32 },
  { name: 'AMD Ryzen 9 7950X', threads: 32, ram: 64 },
  { name: 'Intel Core i7-12700K', threads: 20, ram: 32 },
  { name: 'Intel Core i7-13700K', threads: 24, ram: 32 },
  { name: 'Intel Core i7-14700K', threads: 28, ram: 32 },
  { name: 'Intel Core i9-12900K', threads: 24, ram: 32 },
  { name: 'Intel Core i9-13900K', threads: 32, ram: 64 },
  { name: 'Intel Core i9-14900K', threads: 32, ram: 64 },
];

export const GPU_POOL: GpuProfile[] = [
  { name: 'Intel HD Graphics 630', vendor: 'Google Inc. (Intel)', renderer: 'ANGLE (Intel, Intel(R) HD Graphics 630 Direct3D11 vs_5_0 ps_5_0, D3D11)' },
  { name: 'Intel UHD Graphics 620', vendor: 'Google Inc. (Intel)', renderer: 'ANGLE (Intel, Intel(R) UHD Graphics 620 Direct3D11 vs_5_0 ps_5_0, D3D11)' },
  { name: 'Intel UHD Graphics 730', vendor: 'Google Inc. (Intel)', renderer: 'ANGLE (Intel, Intel(R) UHD Graphics 730 Direct3D11 vs_5_0 ps_5_0, D3D11)' },
  { name: 'Intel UHD Graphics 770', vendor: 'Google Inc. (Intel)', renderer: 'ANGLE (Intel, Intel(R) UHD Graphics 770 Direct3D11 vs_5_0 ps_5_0, D3D11)' },
  { name: 'Intel Iris Xe Graphics', vendor: 'Google Inc. (Intel)', renderer: 'ANGLE (Intel, Intel(R) Iris(R) Xe Graphics Direct3D11 vs_5_0 ps_5_0, D3D11)' },
  { name: 'AMD Radeon Vega 8', vendor: 'Google Inc. (AMD)', renderer: 'ANGLE (AMD, AMD Radeon(TM) Vega 8 Graphics Direct3D11 vs_5_0 ps_5_0, D3D11)' },
  { name: 'AMD Radeon RX Vega 11', vendor: 'Google Inc. (AMD)', renderer: 'ANGLE (AMD, AMD Radeon(TM) RX Vega 11 Graphics Direct3D11 vs_5_0 ps_5_0, D3D11)' },
  { name: 'AMD Radeon 680M', vendor: 'Google Inc. (AMD)', renderer: 'ANGLE (AMD, AMD Radeon 680M Direct3D11 vs_5_0 ps_5_0, D3D11)' },
  { name: 'AMD Radeon 780M', vendor: 'Google Inc. (AMD)', renderer: 'ANGLE (AMD, AMD Radeon 780M Direct3D11 vs_5_0 ps_5_0, D3D11)' },
  { name: 'NVIDIA GeForce GTX 1050 Ti', vendor: 'Google Inc. (NVIDIA)', renderer: 'ANGLE (NVIDIA, NVIDIA GeForce GTX 1050 Ti Direct3D11 vs_5_0 ps_5_0, D3D11)' },
  { name: 'NVIDIA GeForce GTX 1060 6GB', vendor: 'Google Inc. (NVIDIA)', renderer: 'ANGLE (NVIDIA, NVIDIA GeForce GTX 1060 6GB Direct3D11 vs_5_0 ps_5_0, D3D11)' },
  { name: 'NVIDIA GeForce GTX 1650', vendor: 'Google Inc. (NVIDIA)', renderer: 'ANGLE (NVIDIA, NVIDIA GeForce GTX 1650 Direct3D11 vs_5_0 ps_5_0, D3D11)' },
  { name: 'NVIDIA GeForce GTX 1660 Super', vendor: 'Google Inc. (NVIDIA)', renderer: 'ANGLE (NVIDIA, NVIDIA GeForce GTX 1660 SUPER Direct3D11 vs_5_0 ps_5_0, D3D11)' },
  { name: 'NVIDIA GeForce GTX 1660 Ti', vendor: 'Google Inc. (NVIDIA)', renderer: 'ANGLE (NVIDIA, NVIDIA GeForce GTX 1660 Ti Direct3D11 vs_5_0 ps_5_0, D3D11)' },
  { name: 'AMD Radeon RX 570', vendor: 'Google Inc. (AMD)', renderer: 'ANGLE (AMD, Radeon RX 570 Series Direct3D11 vs_5_0 ps_5_0, D3D11)' },
  { name: 'AMD Radeon RX 580', vendor: 'Google Inc. (AMD)', renderer: 'ANGLE (AMD, Radeon RX 580 Series Direct3D11 vs_5_0 ps_5_0, D3D11)' },
  { name: 'AMD Radeon RX 6500 XT', vendor: 'Google Inc. (AMD)', renderer: 'ANGLE (AMD, AMD Radeon RX 6500 XT Direct3D11 vs_5_0 ps_5_0, D3D11)' },
  { name: 'NVIDIA GeForce RTX 2060', vendor: 'Google Inc. (NVIDIA)', renderer: 'ANGLE (NVIDIA, NVIDIA GeForce RTX 2060 Direct3D11 vs_5_0 ps_5_0, D3D11)' },
  { name: 'NVIDIA GeForce RTX 2060 Super', vendor: 'Google Inc. (NVIDIA)', renderer: 'ANGLE (NVIDIA, NVIDIA GeForce RTX 2060 SUPER Direct3D11 vs_5_0 ps_5_0, D3D11)' },
  { name: 'NVIDIA GeForce RTX 2070', vendor: 'Google Inc. (NVIDIA)', renderer: 'ANGLE (NVIDIA, NVIDIA GeForce RTX 2070 Direct3D11 vs_5_0 ps_5_0, D3D11)' },
  { name: 'NVIDIA GeForce RTX 2070 Super', vendor: 'Google Inc. (NVIDIA)', renderer: 'ANGLE (NVIDIA, NVIDIA GeForce RTX 2070 SUPER Direct3D11 vs_5_0 ps_5_0, D3D11)' },
  { name: 'NVIDIA GeForce RTX 2080 Super', vendor: 'Google Inc. (NVIDIA)', renderer: 'ANGLE (NVIDIA, NVIDIA GeForce RTX 2080 SUPER Direct3D11 vs_5_0 ps_5_0, D3D11)' },
  { name: 'NVIDIA GeForce RTX 3050', vendor: 'Google Inc. (NVIDIA)', renderer: 'ANGLE (NVIDIA, NVIDIA GeForce RTX 3050 Direct3D11 vs_5_0 ps_5_0, D3D11)' },
  { name: 'NVIDIA GeForce RTX 3060', vendor: 'Google Inc. (NVIDIA)', renderer: 'ANGLE (NVIDIA, NVIDIA GeForce RTX 3060 Direct3D11 vs_5_0 ps_5_0, D3D11)' },
  { name: 'NVIDIA GeForce RTX 3060 Ti', vendor: 'Google Inc. (NVIDIA)', renderer: 'ANGLE (NVIDIA, NVIDIA GeForce RTX 3060 Ti Direct3D11 vs_5_0 ps_5_0, D3D11)' },
  { name: 'NVIDIA GeForce RTX 3070', vendor: 'Google Inc. (NVIDIA)', renderer: 'ANGLE (NVIDIA, NVIDIA GeForce RTX 3070 Direct3D11 vs_5_0 ps_5_0, D3D11)' },
  { name: 'NVIDIA GeForce RTX 3070 Ti', vendor: 'Google Inc. (NVIDIA)', renderer: 'ANGLE (NVIDIA, NVIDIA GeForce RTX 3070 Ti Direct3D11 vs_5_0 ps_5_0, D3D11)' },
  { name: 'NVIDIA GeForce RTX 4060', vendor: 'Google Inc. (NVIDIA)', renderer: 'ANGLE (NVIDIA, NVIDIA GeForce RTX 4060 Direct3D11 vs_5_0 ps_5_0, D3D11)' },
  { name: 'NVIDIA GeForce RTX 4060 Ti', vendor: 'Google Inc. (NVIDIA)', renderer: 'ANGLE (NVIDIA, NVIDIA GeForce RTX 4060 Ti Direct3D11 vs_5_0 ps_5_0, D3D11)' },
  { name: 'AMD Radeon RX 6600', vendor: 'Google Inc. (AMD)', renderer: 'ANGLE (AMD, AMD Radeon RX 6600 Direct3D11 vs_5_0 ps_5_0, D3D11)' },
  { name: 'AMD Radeon RX 6600 XT', vendor: 'Google Inc. (AMD)', renderer: 'ANGLE (AMD, AMD Radeon RX 6600 XT Direct3D11 vs_5_0 ps_5_0, D3D11)' },
  { name: 'AMD Radeon RX 6700 XT', vendor: 'Google Inc. (AMD)', renderer: 'ANGLE (AMD, AMD Radeon RX 6700 XT Direct3D11 vs_5_0 ps_5_0, D3D11)' },
  { name: 'AMD Radeon RX 7600', vendor: 'Google Inc. (AMD)', renderer: 'ANGLE (AMD, AMD Radeon RX 7600 Direct3D11 vs_5_0 ps_5_0, D3D11)' },
  { name: 'NVIDIA GeForce RTX 3080', vendor: 'Google Inc. (NVIDIA)', renderer: 'ANGLE (NVIDIA, NVIDIA GeForce RTX 3080 Direct3D11 vs_5_0 ps_5_0, D3D11)' },
  { name: 'NVIDIA GeForce RTX 3080 Ti', vendor: 'Google Inc. (NVIDIA)', renderer: 'ANGLE (NVIDIA, NVIDIA GeForce RTX 3080 Ti Direct3D11 vs_5_0 ps_5_0, D3D11)' },
  { name: 'NVIDIA GeForce RTX 3090', vendor: 'Google Inc. (NVIDIA)', renderer: 'ANGLE (NVIDIA, NVIDIA GeForce RTX 3090 Direct3D11 vs_5_0 ps_5_0, D3D11)' },
  { name: 'NVIDIA GeForce RTX 4070', vendor: 'Google Inc. (NVIDIA)', renderer: 'ANGLE (NVIDIA, NVIDIA GeForce RTX 4070 Direct3D11 vs_5_0 ps_5_0, D3D11)' },
  { name: 'NVIDIA GeForce RTX 4070 Ti', vendor: 'Google Inc. (NVIDIA)', renderer: 'ANGLE (NVIDIA, NVIDIA GeForce RTX 4070 Ti Direct3D11 vs_5_0 ps_5_0, D3D11)' },
  { name: 'NVIDIA GeForce RTX 4080', vendor: 'Google Inc. (NVIDIA)', renderer: 'ANGLE (NVIDIA, NVIDIA GeForce RTX 4080 Direct3D11 vs_5_0 ps_5_0, D3D11)' },
  { name: 'NVIDIA GeForce RTX 4090', vendor: 'Google Inc. (NVIDIA)', renderer: 'ANGLE (NVIDIA, NVIDIA GeForce RTX 4090 Direct3D11 vs_5_0 ps_5_0, D3D11)' },
];

export function getRandomHardwareSetup(): { cpu: CpuProfile; gpu: GpuProfile } {
  const cpu = CPU_POOL[Math.floor(Math.random() * CPU_POOL.length)];
  const gpu = GPU_POOL[Math.floor(Math.random() * GPU_POOL.length)];
  return { cpu, gpu };
}

export const DEFAULT_FINGERPRINT_CONFIG: BrowserFingerprintConfig = {
  enabled: true,
  webrtcShield: true,
  cpu: 'Intel Core i5-12400F',
  gpu: 'NVIDIA GeForce RTX 3060',
  threads: 12,
  ram: 16,
  gpuVendor: 'Google Inc. (NVIDIA)',
  gpuRenderer: 'ANGLE (NVIDIA, NVIDIA GeForce RTX 3060 Direct3D11 vs_5_0 ps_5_0, D3D11)',
};

const STORAGE_KEY = PREFERENCE_KEYS.browserFingerprint;

export function getSavedFingerprintConfig(): BrowserFingerprintConfig {
  const parsed = readJson<Partial<BrowserFingerprintConfig>>(STORAGE_KEY, {});
  return {
    enabled: parsed.enabled !== false,
    webrtcShield: parsed.webrtcShield !== false,
    cpu: parsed.cpu || DEFAULT_FINGERPRINT_CONFIG.cpu,
    gpu: parsed.gpu || DEFAULT_FINGERPRINT_CONFIG.gpu,
    threads: typeof parsed.threads === 'number' ? parsed.threads : DEFAULT_FINGERPRINT_CONFIG.threads,
    ram: typeof parsed.ram === 'number' ? parsed.ram : DEFAULT_FINGERPRINT_CONFIG.ram,
    gpuVendor: parsed.gpuVendor || DEFAULT_FINGERPRINT_CONFIG.gpuVendor,
    gpuRenderer: parsed.gpuRenderer || DEFAULT_FINGERPRINT_CONFIG.gpuRenderer,
  };
}

export function saveFingerprintConfig(cfg: BrowserFingerprintConfig): void {
  writeJson(STORAGE_KEY, cfg);
}

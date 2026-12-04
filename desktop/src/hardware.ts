import { invoke } from '@tauri-apps/api/core';

export type HardwareSettings = {
  printer: string;
  print_mode: 'dialog' | 'escpos';
  paper_width_mm: 58 | 80;
  auto_print: boolean;
  auto_open_drawer: boolean;
  drawer_pin: 0 | 1;
  scanner_enabled: boolean;
  scanner_min_length: number;
  scanner_max_interval_ms: number;
  processed_auto_drawer_sales: string[];
  processed_auto_print_sales: string[];
};

export type AutoHardwareResult = {
  printed: boolean;
  drawer_requested: boolean;
  messages: string[];
};

export const hardware = {
  get: (): Promise<HardwareSettings> => invoke('get_hardware_settings'),
  save: (settings: HardwareSettings): Promise<HardwareSettings> => invoke('save_hardware_settings', { settings }),
  printers: (): Promise<string[]> => invoke('list_windows_printers'),
  test: (): Promise<string> => invoke('test_receipt_printer'),
  print: (saleId: number): Promise<string> => invoke('print_verified_receipt', { saleId }),
  afterSale: (saleId: number): Promise<AutoHardwareResult> =>
    invoke('process_completed_sale_hardware', { saleId }),
  manualDrawer: (shiftId: number, reason: string): Promise<string> =>
    invoke('manually_open_cash_drawer', { shiftId, reason }),
};

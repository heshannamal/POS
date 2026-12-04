import { useEffect, useRef } from 'react';

type ScannerOptions = {
  enabled: boolean;
  minLength: number;
  intervalMs: number;
  paused: boolean;
  onScan: (code: string) => void;
};

const isEditing = (target: EventTarget | null): boolean => {
  if (!(target instanceof HTMLElement)) return false;
  return !!target.closest('input, textarea, select, [contenteditable="true"], [role="textbox"]');
};

/**
 * Keyboard-wedge USB scanners generally type 6-20 characters rapidly then Enter.
 * Ignore input controls, shortcuts and slow manual typing to prevent accidental scans.
 * The search input has its own Enter-driven exact SKU/barcode lookup.
 */
export function useBarcodeScanner({
  enabled, minLength, intervalMs, paused, onScan,
}: ScannerOptions): void {
  const callback = useRef(onScan);
  callback.current = onScan;

  useEffect(() => {
    if (!enabled || paused) return;
    let buffer = '';
    let lastKeyAt = 0;
    let startedAt = 0;
    const onKey = (event: globalThis.KeyboardEvent) => {
      if (isEditing(event.target) || event.ctrlKey || event.altKey || event.metaKey ||
        event.isComposing || event.repeat) {
        buffer = '';
        return;
      }
      const now = performance.now();
      if (event.key === 'Enter') {
        const valid = buffer.length >= minLength &&
          buffer.length <= 64 &&
          lastKeyAt - startedAt <= (buffer.length - 1) * intervalMs + 30 &&
          now - lastKeyAt <= Math.max(150, intervalMs * 2);
        const value = buffer;
        buffer = '';
        if (valid) {
          event.preventDefault();
          callback.current(value);
        }
        return;
      }
      if (event.key.length !== 1 || !/^[\x21-\x7e]$/.test(event.key)) {
        buffer = '';
        return;
      }
      if (now - lastKeyAt > intervalMs) {
        buffer = '';
        startedAt = now;
      }
      buffer += event.key;
      lastKeyAt = now;
      if (buffer.length > 64) buffer = '';
    };
    window.addEventListener('keydown', onKey, { capture: true });
    return () => window.removeEventListener('keydown', onKey, { capture: true });
  }, [enabled, minLength, intervalMs, paused]);
}

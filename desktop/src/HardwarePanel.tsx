import { useEffect, useState } from 'react';
import { Barcode, Check, CircleAlert, Loader2, Printer, RefreshCw, Settings2, Wallet } from 'lucide-react';
import { hardware, type HardwareSettings } from './hardware';
import { friendlyError } from './bridge';

type Props = {
  settings: HardwareSettings | null;
  onSaved: (settings: HardwareSettings) => void;
  shiftId: number | null;
  onNotice: (message: string, kind: 'success' | 'error' | 'info') => void;
};

export default function HardwarePanel({ settings, onSaved, shiftId, onNotice }: Props) {
  const [draft, setDraft] = useState<HardwareSettings | null>(settings);
  const [printers, setPrinters] = useState<string[]>([]);
  const [busy, setBusy] = useState(false);
  const [reason, setReason] = useState('');

  useEffect(() => setDraft(settings), [settings]);
  useEffect(() => {
    void hardware.printers()
      .then(setPrinters)
      .catch(error => onNotice(friendlyError(error), 'error'));
  }, []); // Only enumerate once; Refresh button does an explicit reload.

  function set<K extends keyof HardwareSettings>(field: K, value: HardwareSettings[K]) {
    setDraft(existing => existing ? { ...existing, [field]: value } : existing);
  }
  async function perform(action: 'save' | 'refresh' | 'test' | 'drawer') {
    if (!draft) return;
    setBusy(true);
    try {
      if (action === 'save') {
        const result = await hardware.save(draft);
        onSaved(result);
        onNotice('Hardware settings saved for this Windows workstation.', 'success');
      } else if (action === 'refresh') {
        setPrinters(await hardware.printers());
        onNotice('Installed printers refreshed.', 'info');
      } else if (action === 'test') {
        onNotice(await hardware.test(), 'success');
      } else {
        if (!shiftId) throw new Error('Open your cashier shift before requesting the drawer.');
        if (reason.trim().length < 5) throw new Error('Enter a reason with at least five characters.');
        if (!window.confirm('Request an audited manual cash drawer opening?')) return;
        onNotice(await hardware.manualDrawer(shiftId, reason.trim()), 'success');
        setReason('');
      }
    } catch (error) {
      onNotice(friendlyError(error), 'error');
    } finally {
      setBusy(false);
    }
  }

  if (!draft) return <section className="screen-card settings-card"><Loader2 size={18} className="spin"/> Loading local hardware configuration...</section>;

  return <>
    <section className="screen-card settings-card">
      <div className="screen-card-head"><div><h2><Printer size={19}/> Receipt Printer</h2>
        <p>Choose an installed Windows printer. ESC/POS works only on compatible receipt printers.</p></div>
        <button className="outline-action" onClick={() => void perform('refresh')} disabled={busy}><RefreshCw size={16}/> Refresh</button></div>
      <div className="hardware-grid">
        <label className="field">Printing mode
          <select value={draft.print_mode} onChange={event => set('print_mode', event.target.value as 'dialog' | 'escpos')}>
            <option value="dialog">Windows print dialog (safe fallback)</option>
            <option value="escpos">Native RAW ESC/POS printer</option>
          </select></label>
        <label className="field">Installed printer
          <select value={draft.printer} onChange={event => set('printer', event.target.value)}>
            <option value="">Select printer</option>
            {printers.map(printer => <option value={printer} key={printer}>{printer}</option>)}
          </select></label>
        <label className="field">Receipt paper width
          <select value={draft.paper_width_mm} onChange={event => set('paper_width_mm', Number(event.target.value) as 58 | 80)}>
            <option value={58}>58 mm (32 characters)</option>
            <option value={80}>80 mm (48 characters)</option>
          </select></label>
        <label className="field">Cash drawer port
          <select value={draft.drawer_pin} onChange={event => set('drawer_pin', Number(event.target.value) as 0 | 1)}>
            <option value={0}>Printer drawer pin 2 (ESC p 0)</option>
            <option value={1}>Printer drawer pin 5 (ESC p 1)</option>
          </select></label>
      </div>
      <label className="hardware-check"><input type="checkbox" checked={draft.auto_print}
        onChange={event => set('auto_print', event.target.checked)}/>
        Automatically print confirmed sales (native ESC/POS only)</label>
      <label className="hardware-check"><input type="checkbox" checked={draft.auto_open_drawer}
        onChange={event => set('auto_open_drawer', event.target.checked)}/>
        Open cash drawer automatically after confirmed cash sale</label>
      <p className="hardware-warning"><CircleAlert size={16}/>
        RAW printing sends control commands directly to the selected printer. Use only an ESC/POS model with an appropriate driver.
        Physical paper output and cash drawer opening must be verified on the device. Non-ASCII text uses a basic fallback.</p>
      <div className="hardware-actions">
        <button className="primary-small" onClick={() => void perform('save')} disabled={busy}>
          {busy ? <Loader2 size={16} className="spin"/> : <Check size={16}/>} Save hardware settings</button>
        <button className="outline-action" onClick={() => void perform('test')}
          disabled={busy || draft.print_mode !== 'escpos' || !draft.printer}><Printer size={16}/> Test print</button>
      </div>
    </section>

    <section className="screen-card settings-card">
      <div className="screen-card-head"><div><h2><Barcode size={19}/> Barcode Scanner</h2>
        <p>Keyboard-wedge USB barcode scanners. A rapid scan ending with Enter adds an exact matching SKU or barcode.</p></div></div>
      <label className="hardware-check"><input type="checkbox" checked={draft.scanner_enabled}
        onChange={event => set('scanner_enabled', event.target.checked)}/> Recognize rapid scans outside editable fields</label>
      <div className="hardware-grid">
        <label className="field">Minimum barcode length
          <input type="number" min={4} max={20} value={draft.scanner_min_length}
            onChange={event => set('scanner_min_length', Number(event.target.value))}/></label>
        <label className="field">Maximum interval between keys (ms)
          <input type="number" min={30} max={250} value={draft.scanner_max_interval_ms}
            onChange={event => set('scanner_max_interval_ms', Number(event.target.value))}/></label>
      </div>
      <p className="hardware-caption">Barcode input from the search field also works with Enter, even if global scanning is disabled.</p>
      <button className="primary-small" onClick={() => void perform('save')} disabled={busy}>
        <Settings2 size={16}/> Save scanner settings</button>
    </section>

    <section className="screen-card settings-card">
      <div className="screen-card-head"><div><h2><Wallet size={19}/> Manual Cash Drawer</h2>
        <p>A current cashier shift and the separate pos.drawer.open permission are required.</p></div></div>
      <label className="field">Reason for manual opening
        <input type="text" maxLength={300} value={reason} onChange={event => setReason(event.target.value)}
          placeholder="Example: Giving change without a sale"/></label>
      <button className="outline-action" onClick={() => void perform('drawer')}
        disabled={busy || !draft.printer || !shiftId || reason.trim().length < 5}><Wallet size={17}/> Request audited drawer opening</button>
      <p className="hardware-caption">The server records the authorized request, not confirmation that a drawer physically opened. Hardware faults never create a sale.</p>
    </section>
  </>;
}

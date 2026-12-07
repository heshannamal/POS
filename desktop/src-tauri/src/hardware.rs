use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{fs, path::PathBuf};
use tauri::{AppHandle, Manager};

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct HardwareSettings {
    pub printer: String,
    pub print_mode: String,
    pub paper_width_mm: u16,
    pub auto_print: bool,
    pub auto_open_drawer: bool,
    pub drawer_pin: u8,
    pub scanner_enabled: bool,
    pub scanner_min_length: usize,
    pub scanner_max_interval_ms: u64,
    pub processed_auto_drawer_sales: Vec<String>,
    pub processed_auto_print_sales: Vec<String>,
}

impl Default for HardwareSettings {
    fn default() -> Self {
        Self {
            printer: String::new(),
            print_mode: "dialog".to_string(),
            paper_width_mm: 80,
            auto_print: false,
            auto_open_drawer: false,
            drawer_pin: 0,
            scanner_enabled: true,
            scanner_min_length: 6,
            scanner_max_interval_ms: 90,
            processed_auto_drawer_sales: Vec::new(),
            processed_auto_print_sales: Vec::new(),
        }
    }
}

fn settings_path(app: &AppHandle) -> Result<PathBuf, String> {
    let dir = app.path().app_config_dir().map_err(|e| e.to_string())?;
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    Ok(dir.join("hardware-settings.json"))
}

pub fn settings(app: &AppHandle) -> Result<HardwareSettings, String> {
    let path = settings_path(app)?;
    if !path.exists() {
        return Ok(HardwareSettings::default());
    }
    let bytes = fs::read(path).map_err(|e| e.to_string())?;
    serde_json::from_slice(&bytes)
        .map_err(|_| "Hardware settings file is invalid. Restore it or reinstall the app.".into())
}

pub fn save(app: &AppHandle, value: HardwareSettings) -> Result<HardwareSettings, String> {
    if !["dialog", "escpos"].contains(&value.print_mode.as_str())
        || ![58, 80].contains(&value.paper_width_mm)
        || value.drawer_pin > 1
        || !(4..=20).contains(&value.scanner_min_length)
        || !(30..=250).contains(&value.scanner_max_interval_ms)
        || value.printer.len() > 220
    {
        return Err("Unsupported hardware configuration.".into());
    }
    if (value.print_mode == "escpos" || value.auto_open_drawer)
        && (value.printer.is_empty() || !printers()?.contains(&value.printer))
    {
        return Err("Select an installed Windows printer before enabling ESC/POS or the cash drawer.".into());
    }
    let previous = settings(app)?;
    // Internal idempotency field is not user-controlled.
    let current = HardwareSettings {
        processed_auto_drawer_sales: previous.processed_auto_drawer_sales,
        processed_auto_print_sales: previous.processed_auto_print_sales,
        ..value
    };
    let path = settings_path(app)?;
    let tmp = path.with_extension("tmp");
    fs::write(&tmp, serde_json::to_vec_pretty(&current).map_err(|e| e.to_string())?)
        .map_err(|e| e.to_string())?;
    fs::rename(&tmp, &path).map_err(|e| e.to_string())?;
    Ok(current)
}

fn safe_line(text: &str, columns: usize) -> String {
    let sanitized: String = text.chars().map(|c| {
        if c.is_ascii_graphic() || c == ' ' { c } else { '?' }
    }).collect();
    sanitized.chars().take(columns).collect()
}

fn amount(amount: &Value, currency: &str) -> String {
    let minor = amount.as_i64().unwrap_or(0);
    let neg = if minor < 0 { "-" } else { "" };
    format!("{neg}{} {}.{:02}", safe_line(currency, 3),
        minor.unsigned_abs() / 100, minor.unsigned_abs() % 100)
}

fn split_row(left: &str, right: &str, columns: usize) -> String {
    let right = safe_line(right, columns / 2);
    let available = columns.saturating_sub(right.len()).max(1);
    let left = safe_line(left, available);
    format!("{left}{:>width$}\n", right, width = columns.saturating_sub(left.len()))
}

fn receipt_bytes(sale: &Value, business: &str, branch: &str, columns: usize) -> Result<Vec<u8>, String> {
    let id = sale.get("id").and_then(Value::as_u64).ok_or("Receipt sale ID is missing.")?;
    let lines = sale.get("items").and_then(Value::as_array).ok_or("Receipt has no sale lines.")?;
    if lines.len() > 200 { return Err("Receipt has too many items.".into()); }
    let currency = sale.get("currency").and_then(Value::as_str).unwrap_or("LKR");

    // ESC/POS: reset, center heading, left text, line feed, partial cut.
    // All server-supplied content is stripped of controls before encoding.
    let mut out = vec![0x1b, b'@', 0x1b, b'a', 1];
    out.extend_from_slice(format!("{}\n{}\n", safe_line(business, columns),
        safe_line(branch, columns)).as_bytes());
    out.extend_from_slice(&[0x1b, b'a', 0]);
    out.extend_from_slice(format!("SALE #{}\n", id).as_bytes());
    out.extend_from_slice(format!("{}\n", "-".repeat(columns)).as_bytes());
    for item in lines {
        let name = item.get("name").and_then(Value::as_str).unwrap_or("Item");
        let qty = item.get("quantity").and_then(Value::as_i64).unwrap_or(0);
        let price = amount(&item["line_total_minor"], currency);
        out.extend_from_slice(split_row(&format!("{} x {}", qty, name), &price, columns).as_bytes());
    }
    out.extend_from_slice(format!("{}\n", "-".repeat(columns)).as_bytes());
    out.extend_from_slice(split_row("Subtotal", &amount(&sale["subtotal_minor"], currency), columns).as_bytes());
    out.extend_from_slice(split_row("Discount", &amount(&sale["discount_minor"], currency), columns).as_bytes());
    out.extend_from_slice(&[0x1b, b'E', 1]);
    out.extend_from_slice(split_row("TOTAL", &amount(&sale["total_minor"], currency), columns).as_bytes());
    out.extend_from_slice(&[0x1b, b'E', 0, 0x1b, b'a', 1]);
    out.extend_from_slice(b"Thank you!\nPOS Cloud\n\n\n");
    out.extend_from_slice(&[0x1d, b'V', 1]);
    Ok(out)
}

pub fn print_receipt(app: &AppHandle, sale: &Value, business: &str, branch: &str) -> Result<(), String> {
    let cfg = settings(app)?;
    if cfg.print_mode != "escpos" {
        return Err("Native printing is disabled. Use the Windows print dialog.".into());
    }
    let cols = if cfg.paper_width_mm == 58 { 32 } else { 48 };
    let bytes = receipt_bytes(sale, business, branch, cols)?;
    raw_print(&cfg.printer, &bytes, "POS Cloud Sale Receipt")
}

pub fn print_test(app: &AppHandle) -> Result<(), String> {
    let cfg = settings(app)?;
    if cfg.print_mode != "escpos" { return Err("Select ESC/POS printing first.".into()); }
    let width = if cfg.paper_width_mm == 58 { 32 } else { 48 };
    let mut data = vec![0x1b, b'@', 0x1b, b'a', 1];
    data.extend_from_slice(b"POS CLOUD\nPRINTER TEST\n");
    data.extend_from_slice(format!("{}\n", "-".repeat(width)).as_bytes());
    data.extend_from_slice(b"Connection OK (spooler queued)\nNo cash drawer pulse sent.\n\n\n");
    data.extend_from_slice(&[0x1d, b'V', 1]);
    raw_print(&cfg.printer, &data, "POS Cloud Printer Test")
}

pub fn pulse_drawer(app: &AppHandle) -> Result<(), String> {
    let cfg = settings(app)?;
    if cfg.printer.is_empty() {
        return Err("Choose a compatible receipt printer with a drawer connector.".into());
    }
    if !printers()?.contains(&cfg.printer) {
        return Err("The configured cash-drawer printer is no longer installed.".into());
    }
    let bytes = [0x1b, b'p', cfg.drawer_pin, 25, 250];
    raw_print(&cfg.printer, &bytes, "POS Cloud Authorized Drawer Pulse")
}

static HARDWARE_WRITE_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

pub fn mark_auto_action(app: &AppHandle, identity: &str, kind: &str) -> Result<bool, String> {
    if identity.len() > 220 || !["print", "drawer"].contains(&kind) {
        return Err("Invalid hardware action.".into());
    }
    let _guard = HARDWARE_WRITE_LOCK.lock().map_err(|_| "Hardware settings are busy.")?;
    let mut cfg = settings(app)?;
    let ledger = if kind == "print" {
        &mut cfg.processed_auto_print_sales
    } else {
        &mut cfg.processed_auto_drawer_sales
    };
    if ledger.iter().any(|entry| entry == identity) { return Ok(false); }
    // Record BEFORE action: crashes or uncertain spooler results never
    // automatically repeat a drawer kick or duplicate a printed receipt.
    ledger.push(identity.to_owned());
    if ledger.len() > 500 { ledger.drain(..ledger.len() - 500); }
    let path = settings_path(app)?;
    let tmp = path.with_extension("tmp");
    fs::write(&tmp, serde_json::to_vec_pretty(&cfg).map_err(|e| e.to_string())?)
        .map_err(|e| e.to_string())?;
    fs::rename(&tmp, path).map_err(|e| e.to_string())?;
    Ok(true)
}

pub fn printers() -> Result<Vec<String>, String> {
    os_print::list()
}

fn raw_print(printer: &str, data: &[u8], title: &str) -> Result<(), String> {
    if printer.trim().is_empty() || data.is_empty() || data.len() > 65536 {
        return Err("Invalid printer or print job.".into());
    }
    if !printers()?.iter().any(|installed| installed == printer) {
        return Err("The selected printer is not installed.".into());
    }
    os_print::write(printer, data, title)
}

#[cfg(not(windows))]
mod os_print {
    pub fn list() -> Result<Vec<String>, String> {
        Err("Native ESC/POS printing is available only on Windows.".into())
    }
    pub fn write(_printer: &str, _data: &[u8], _title: &str) -> Result<(), String> {
        Err("Native ESC/POS printing is available only on Windows.".into())
    }
}

#[cfg(windows)]
mod os_print {
    use std::{ffi::c_void, iter::once, ptr};
    use windows_sys::Win32::Graphics::Printing::{
        ClosePrinter, DOC_INFO_1W, EndDocPrinter, EndPagePrinter, EnumPrintersW,
        OpenPrinterW, PRINTER_ENUM_CONNECTIONS, PRINTER_ENUM_LOCAL, PRINTER_INFO_4W,
        StartDocPrinterW, StartPagePrinter, WritePrinter, PRINTER_HANDLE,
    };

    fn wide(value: &str) -> Vec<u16> {
        value.encode_utf16().chain(once(0)).collect()
    }

    unsafe fn read_wide(ptr: *const u16) -> String {
        if ptr.is_null() { return String::new(); }
        let mut len = 0usize;
        while len < 1024 && *ptr.add(len) != 0 { len += 1; }
        String::from_utf16_lossy(std::slice::from_raw_parts(ptr, len))
    }

    pub fn list() -> Result<Vec<String>, String> {
        unsafe {
            let flags = PRINTER_ENUM_LOCAL | PRINTER_ENUM_CONNECTIONS;
            let mut needed = 0u32;
            let mut returned = 0u32;
            EnumPrintersW(flags, ptr::null(), 4, ptr::null_mut(), 0,
                &mut needed, &mut returned);
            if needed == 0 { return Ok(Vec::new()); }
            // Allocate in pointer-sized cells: PRINTER_INFO_4W requires alignment.
            let cells = (needed as usize + std::mem::size_of::<usize>() - 1)
                / std::mem::size_of::<usize>();
            let mut buffer = vec![0usize; cells];
            if EnumPrintersW(flags, ptr::null(), 4,
                buffer.as_mut_ptr() as *mut u8, needed, &mut needed, &mut returned) == 0 {
                return Err(format!("Unable to enumerate printers: {}", std::io::Error::last_os_error()));
            }
            let items = std::slice::from_raw_parts(
                buffer.as_ptr() as *const PRINTER_INFO_4W, returned as usize);
            let mut names: Vec<String> = items.iter()
                .map(|p| read_wide(p.pPrinterName)).filter(|p| !p.is_empty()).collect();
            names.sort();
            names.dedup();
            Ok(names)
        }
    }

    struct PrinterHandle(PRINTER_HANDLE);
    impl Drop for PrinterHandle {
        fn drop(&mut self) {
            if !self.0.Value.is_null() { unsafe { ClosePrinter(self.0); } }
        }
    }

    pub fn write(name: &str, bytes: &[u8], title: &str) -> Result<(), String> {
        unsafe {
            let mut handle = PRINTER_HANDLE { Value: ptr::null_mut() };
            let printer = wide(name);
            if OpenPrinterW(printer.as_ptr(), &mut handle, ptr::null()) == 0 {
                return Err(format!("Unable to open printer: {}", std::io::Error::last_os_error()));
            }
            let handle = PrinterHandle(handle);
            let doc_name = wide(title);
            let datatype = wide("RAW");
            let doc = DOC_INFO_1W {
                pDocName: doc_name.as_ptr() as *mut u16,
                pOutputFile: ptr::null_mut(),
                pDatatype: datatype.as_ptr() as *mut u16,
            };
            let job = StartDocPrinterW(handle.0, 1, &doc);
            if job == 0 {
                return Err(format!("Unable to start RAW print job: {}", std::io::Error::last_os_error()));
            }
            let started = StartPagePrinter(handle.0) != 0;
            let mut written = 0u32;
            let ok = started && WritePrinter(handle.0,
                bytes.as_ptr() as *const c_void, bytes.len() as u32, &mut written) != 0
                && written as usize == bytes.len();
            if started { EndPagePrinter(handle.0); }
            EndDocPrinter(handle.0);
            if !ok { return Err(format!("Windows spooler rejected data: {}", std::io::Error::last_os_error())); }
            Ok(())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{receipt_bytes, safe_line, split_row};
    use serde_json::json;

    #[test]
    fn removes_control_bytes_from_escpos_lines() {
        assert_eq!(safe_line("A\u{1b}B\r\n", 20), "A?B??");
        assert_eq!(split_row("A", "10.00", 10).len(), 11);
    }

    #[test]
    fn receipt_escapes_untrusted_text_and_contains_no_drawer_pulse() {
        let sale = json!({
            "id": 17, "currency": "LKR", "subtotal_minor": 500,
            "discount_minor": 0, "total_minor": 500,
            "items": [{"name": "Rice\u{1b}p", "quantity": 1, "line_total_minor": 500}]
        });
        let bytes = receipt_bytes(&sale, "Test", "Branch", 32).unwrap();
        assert!(!bytes.windows(3).any(|w| w == [0x1b, b'p', 0]));
        assert!(bytes.windows(6).any(|w| w == b"Rice?p"));
    }
}

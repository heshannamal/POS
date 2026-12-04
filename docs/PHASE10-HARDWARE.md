# Phase 10.5–10.8 — Windows POS Hardware Integration

Phase scope: Windows cashier hardware on the existing Tauri 2 + React desktop client. This is **an additional desktop release**, not a new web POS backend and not an offline POS.

## Delivered code

- **Scanner:** fast keyboard-wedge recognition with configurable minimum code length and inter-keystroke interval, exact SKU/barcode search on the server, stock-aware add-to-cart. Manual scanner entry into the main product search field + Enter remains supported. No native camera, Bluetooth SPP, or USB HID driver integration is claimed.
- **Printers:** Windows installed-printer discovery through Win32 spooler, explicit selection of RAW ESC/POS printer or normal WebView print dialog, 58mm (32-column) and 80mm (48-column) ASCII receipt formats, print-test job, manual receipt reprinting by server-confirmed sale ID, configurable auto-print on newly confirmed sale.
- **Cash drawer:** configurable printer-connected drawer pulse on pin 2 or 5 (`ESC p m 25 250`), disabled by default. Automatic pulse is allowed only for recent verified cash sales by the current cashier and is recorded in a local bounded attempted-actions ledger **before** the pulse. Replayed sales do not auto-kick the drawer again. Manual opening requires an active shift, an explicit `pos.drawer.open` business permission, a reason, active tenant/device access and server-side audit before the local hardware command.
- **Settings:** local Windows workstation settings for selected printer, ESC/POS versus dialog mode, paper size, auto print, auto-open drawer, scanner options, and test functions. Hardware settings are NOT authentication secrets and contain no bearer tokens.
- **Safety:** printer or drawer errors can never undo an already-successful POS sale. The React UI separates confirmed server sale from optional local printer/drawer actions. Printer data is stripped of control bytes from user/server text; raw commands are generated only in native Rust.

## Installation

```powershell
cd C:\wamp64\www\POS
git checkout main
git pull origin main
php artisan migrate
php artisan test
cd desktop
npm install
npx tauri icon src-tauri/icons/app-icon.svg
npm run dev:desktop
# To build the installer:
npm run build:desktop
```

Windows prerequisites: Rust MSVC, Visual Studio C++ Build Tools, WebView2 and Node 24. The Windows installer is created by the GitHub Actions `Windows POS Desktop Installer` workflow after a successful build.

## Configuration and QA checklist

1. Deploy the updated Laravel API and **add** the new `pos.drawer.open` permission only to explicitly trusted roles; business owners already pass owner authorization.
2. Sign in to the desktop as a real assigned business member. Confirm tenant, branch and active register.
3. Select **Settings → Receipt Printer**. Choose the installed printer and correct mode. Only select **Native RAW ESC/POS** if the receipt printer accepts ESC/POS commands and Windows is configured to pass raw print jobs through.
4. Select 58mm or 80mm. Click **Save hardware settings** then **Test print**. Check actual printout, layout, character set and paper cut.
5. With **both automatic options disabled**, create an online cash sale. Confirm a single sale/stock movement in Laravel. Print/reprint its receipt and verify no drawer command is sent.
6. Enable **auto print** and make a new sale; verify exactly one receipt even if the server's idempotent checkout response is retried. Do not treat successful Windows spooling as proof of physical print.
7. Connect a compatible cash drawer to the printer's **RJ11/RJ12 drawer-kick port** (not directly to a PC port). Check the printer/drawer voltage, wiring and pulse limits before enabling auto-open. Choose pin 2/5 per the hardware manual. Test automatic opening with a new confirmed cash sale; reprinting must not open the drawer.
8. To test manual opening, open a cashier shift and provide a reason in **Settings → Manual Cash Drawer**. Confirm the request is logged as `pos.drawer.manual_open_requested` with `device_not_yet_confirmed`. Confirm unauthorized staff get HTTP 403 and closed shifts are rejected.
9. Scan a real SKU/barcode in the POS screen with a keyboard-wedge scanner and its Enter suffix; verify quantity increments only on one exact matching product, not on input fields or dialogs.
10. Test printer disconnected/uninstalled, no configured printer, unplugged drawer, no open shift, suspended tenant, revocation, application restart, and checkout retries. Verify no duplicate sale is created because hardware fails.
11. Test Windows 11 printer/driver variations (USB, Ethernet-installed, shared), cash drawer hardware and installation/uninstallation on the customer machine before rollout.

## Limitations

- **Only Windows RAW ESC/POS** is implemented for native receipts; other printer command languages or XPS-only devices require Windows dialog printing or a future driver integration.
- Receipt text sent through the basic RAW formatter is ASCII-oriented. Sinhala, Tamil and other non-ASCII labels are replaced with `?`; use browser print mode, compatible code pages or future raster printing if localized receipts are required.
- The 58mm/80mm layout uses fixed columns; unsupported features such as full logos, QR codes and hardware-specific cutters require further printer-specific work.
- Windows spooler success only means the job was queued/accepted. It does not guarantee paper printing or drawer actuation.
- A manual drawer audit records the **authorized attempt**, not hardware success. Printer/drawer hardware outcomes are not uploaded to the server; that needs a separate telemetry workflow.
- Keyboard-wedge scanners are supported. Serial/Bluetooth scanners that do not emulate keyboard keys are not yet supported.
- Hardware is disabled by default until explicitly configured and tested; there is no automatic card transaction, refund, booking, direct cash-drawer USB integration or offline stock change.
- The application is not code-signed. Do not distribute at scale until Windows installer signing, antivirus acceptance and real hardware QA are complete.

## Security and technical reference

The cash drawer pulse uses the printer manufacturer's ESC/POS specifications; ensure the configured model actually supports this command. Windows RAW printing uses the Win32 spooler rather than JavaScript network access. A manual drawer request requires the authenticated Laravel device token, active cashier shift, business role and branch authorization. No credentials or arbitrary raw printer command bytes are exposed to React.

Do not use `migrate:fresh` on an existing database; the permission migration is additive.

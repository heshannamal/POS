mod hardware;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{fs, path::PathBuf, time::Duration};
use tauri::{AppHandle, Manager};

const SECRET_SERVICE: &str = "com.web7softwares.poscloud.desktop";
const SECRET_ACCOUNT: &str = "current-device-token";

#[derive(Clone, Debug, Serialize, Deserialize)]
struct Settings {
    api_base: String,
    tenant_slug: String,
    device_uuid: String,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            api_base: "https://pos.web7softwares.com/api/v1".into(),
            tenant_slug: String::new(),
            device_uuid: uuid::Uuid::new_v4().to_string(),
        }
    }
}

fn settings_path(app: &AppHandle) -> Result<PathBuf, String> {
    let directory = app.path().app_config_dir().map_err(|e| e.to_string())?;
    fs::create_dir_all(&directory).map_err(|e| e.to_string())?;
    Ok(directory.join("desktop-settings.json"))
}

fn settings(app: &AppHandle) -> Result<Settings, String> {
    let file = settings_path(app)?;
    if !file.exists() {
        return Ok(Settings::default());
    }
    let content = fs::read_to_string(file).map_err(|e| e.to_string())?;
    serde_json::from_str::<Settings>(&content)
        .map_err(|_| "Desktop configuration is invalid. Sign in again after restoring settings.".into())
}

fn write_settings(app: &AppHandle, data: &Settings) -> Result<(), String> {
    let path = settings_path(app)?;
    // This file stores NON-sensitive settings only. Bearer tokens are in Windows Credential Manager.
    fs::write(path, serde_json::to_vec(data).map_err(|e| e.to_string())?)
        .map_err(|e| e.to_string())
}

fn credential() -> Result<keyring::Entry, String> {
    keyring::Entry::new(SECRET_SERVICE, SECRET_ACCOUNT)
        .map_err(|e| format!("Windows credential store is unavailable: {e}"))
}

fn current_token() -> Result<Option<String>, String> {
    let entry = credential()?;
    match entry.get_password() {
        Ok(token) => Ok(Some(token)),
        Err(keyring::Error::NoEntry) => Ok(None),
        Err(e) => Err(format!("Unable to access Windows credentials: {e}")),
    }
}

fn delete_token() -> Result<(), String> {
    let entry = credential()?;
    match entry.delete_credential() {
        Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
        Err(e) => Err(format!("Unable to clear device credentials: {e}")),
    }
}

fn normalized_api_base(text: &str) -> Result<String, String> {
    let mut parsed = url::Url::parse(text.trim())
        .map_err(|_| "Enter a valid API base address.".to_string())?;
    let local = matches!(parsed.host_str(), Some("localhost") | Some("127.0.0.1"));
    if parsed.scheme() != "https" && !(local && parsed.scheme() == "http") {
        return Err("HTTPS is required (except for localhost development).".into());
    }
    if parsed.username() != "" || parsed.password().is_some() || parsed.query().is_some()
        || parsed.fragment().is_some() {
        return Err("Remove credentials, query strings and fragments from the API URL.".into());
    }
    let path = parsed.path().trim_end_matches('/');
    if path != "/api/v1" {
        return Err("The API address must end with /api/v1.".into());
    }
    parsed.set_query(None);
    parsed.set_fragment(None);
    Ok(parsed.as_str().trim_end_matches('/').to_string())
}

fn http() -> Result<reqwest::Client, String> {
    reqwest::Client::builder()
        .timeout(Duration::from_secs(20))
        .connect_timeout(Duration::from_secs(10))
        .build()
        .map_err(|e| e.to_string())
}

fn response_error(body: &Value, status: reqwest::StatusCode) -> String {
    if let Some(errors) = body.get("errors").and_then(Value::as_object) {
        if let Some(message) = errors.values().flat_map(|v| v.as_array().into_iter().flatten())
            .find_map(Value::as_str) {
            return message.to_owned();
        }
    }
    body.get("message").and_then(Value::as_str)
        .unwrap_or(status.canonical_reason().unwrap_or("Server error"))
        .to_owned()
}

async fn unpack(response: reqwest::Response) -> Result<Value, String> {
    let status = response.status();
    let body = response.json::<Value>().await
        .map_err(|_| format!("Unexpected server response ({status})."))?;
    if !status.is_success() {
        return Err(format!("{} ({})", response_error(&body, status), status.as_u16()));
    }
    Ok(body)
}

#[tauri::command]
fn get_session(app: AppHandle) -> Result<Value, String> {
    let config = settings(&app)?;
    let has_token = current_token()?.is_some();
    Ok(json!({
        "api_base": config.api_base,
        "tenant_slug": config.tenant_slug,
        "authenticated": has_token && !config.tenant_slug.is_empty()
    }))
}

#[tauri::command]
async fn device_login(
    app: AppHandle,
    api_base: String,
    tenant_slug: String,
    email: String,
    password: String,
    device_name: String,
) -> Result<Value, String> {
    let base = normalized_api_base(&api_base)?;
    let slug = tenant_slug.trim();
    if slug.is_empty() || slug.len() > 190 || !slug.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_') {
        return Err("Enter a valid business slug.".into());
    }
    let mut config = settings(&app)?;
    if config.tenant_slug != slug || config.api_base != base {
        config.device_uuid = uuid::Uuid::new_v4().to_string();
    }
    let payload = json!({
        "tenant_slug": slug,
        "email": email.trim(),
        "password": password,
        "device_uuid": config.device_uuid,
        "device_name": device_name.trim(),
        "platform": "desktop",
        "app_version": env!("CARGO_PKG_VERSION")
    });
    let response = http()?.post(format!("{base}/auth/device-login"))
        .header("Accept", "application/json")
        .json(&payload)
        .send().await.map_err(|e| format!("Could not connect to POS Cloud: {e}"))?;
    let mut body = unpack(response).await?;
    let token = body.get_mut("data").and_then(Value::as_object_mut)
        .and_then(|data| data.remove("access_token"))
        .and_then(|value| value.as_str().map(str::to_owned))
        .ok_or("Server did not provide an access token.")?;
    credential()?.set_password(&token)
        .map_err(|e| format!("Failed to protect the token in Windows Credential Manager: {e}"))?;
    config.api_base = base;
    config.tenant_slug = slug.to_owned();
    write_settings(&app, &config)?;
    // Never return bearer tokens to the JavaScript renderer.
    Ok(body)
}

#[tauri::command]
async fn api_request(
    app: AppHandle,
    method: String,
    path: String,
    payload: Option<Value>,
) -> Result<Value, String> {
    let config = settings(&app)?;
    let token = current_token()?.ok_or("Your session is not active. Sign in again.")?;
    if config.tenant_slug.is_empty() {
        return Err("Select a business first.".into());
    }
    let root = format!("/tenants/{}/", config.tenant_slug);
    if !path.starts_with(&root) || path.contains("..") || path.contains('\\')
        || path.contains('#') || path.starts_with("//") {
        return Err("Invalid API route.".into());
    }
    let mut request = match method.as_str() {
        "GET" => http()?.get(format!("{}{}", config.api_base, path)),
        "POST" => http()?.post(format!("{}{}", config.api_base, path)),
        _ => return Err("Unsupported request method.".into()),
    };
    request = request.header("Accept", "application/json").bearer_auth(token);
    if let Some(body) = payload {
        request = request.json(&body);
    }
    let response = request.send().await
        .map_err(|e| format!("Unable to reach the server. No offline transaction was submitted: {e}"))?;
    if response.status() == reqwest::StatusCode::UNAUTHORIZED {
        let _ = delete_token();
        return Err("Your device session expired or was revoked. Sign in again.".into());
    }
    unpack(response).await
}

#[tauri::command]
async fn device_logout(app: AppHandle) -> Result<(), String> {
    let config = settings(&app)?;
    if let Some(token) = current_token()? {
        // A server-side revoke is attempted; local token removal is mandatory even if offline.
        if !config.tenant_slug.is_empty() {
            let uri = format!("{}/tenants/{}/auth/logout", config.api_base, config.tenant_slug);
            if let Ok(client) = http() {
                let _ = client.post(uri).header("Accept", "application/json")
                    .bearer_auth(token).send().await;
            }
        }
    }
    delete_token()
}

// Hardware commands only accept safe settings or server-confirmed sale IDs.
// The renderer never receives the bearer token and cannot send arbitrary ESC/POS bytes.
#[tauri::command]
fn get_hardware_settings(app: AppHandle) -> Result<hardware::HardwareSettings, String> {
    hardware::settings(&app)
}

#[tauri::command]
fn save_hardware_settings(
    app: AppHandle,
    settings: hardware::HardwareSettings,
) -> Result<hardware::HardwareSettings, String> {
    current_token()?.ok_or("Sign in before configuring printer hardware.")?;
    hardware::save(&app, settings)
}

#[tauri::command]
fn list_windows_printers() -> Result<Vec<String>, String> {
    hardware::printers()
}

#[tauri::command]
fn test_receipt_printer(app: AppHandle) -> Result<String, String> {
    current_token()?.ok_or("Sign in before testing the printer.")?;
    hardware::print_test(&app)?;
    Ok("Windows accepted the test job into the print spooler. Verify the physical output.".into())
}

async fn server_get(app: &AppHandle, relative: &str) -> Result<Value, String> {
    let config = settings(app)?;
    let token = current_token()?.ok_or("Sign in to access your sale.")?;
    let url = format!("{}/tenants/{}/{}", config.api_base, config.tenant_slug, relative);
    let response = http()?.get(url).header("Accept", "application/json")
        .bearer_auth(token).send().await.map_err(|e| e.to_string())?;
    if response.status() == reqwest::StatusCode::UNAUTHORIZED {
        let _ = delete_token();
        return Err("Your desktop session was revoked or expired.".into());
    }
    unpack(response).await
}

async fn verified_sale(app: &AppHandle, sale_id: u64) -> Result<(Value, Value, String), String> {
    if sale_id == 0 { return Err("Invalid sale ID.".into()); }
    let sale_body = server_get(app, &format!("sales/{sale_id}")).await?;
    let sale = sale_body.get("data").ok_or("Sale was not found.")?.clone();
    if sale.get("id").and_then(Value::as_u64) != Some(sale_id)
        || sale.get("status").and_then(Value::as_str) != Some("completed") {
        return Err("Only a confirmed completed sale may be printed.".into());
    }
    let profile = server_get(app, "me").await?;
    let profile_data = profile.get("data").ok_or("Business profile is unavailable.")?;
    let branch_id = sale.get("branch_id").and_then(Value::as_u64).ok_or("Sale branch is missing.")?;
    let branch_list = server_get(app, "branches").await?;
    let branch = branch_list.get("data").and_then(Value::as_array)
        .and_then(|list| list.iter().find(|b| b["id"].as_u64() == Some(branch_id)))
        .and_then(|b| b["name"].as_str())
        .ok_or("Sale's branch is not assigned to this device.")?.to_owned();
    Ok((sale, profile_data.clone(), branch))
}

#[tauri::command]
async fn print_verified_receipt(app: AppHandle, sale_id: u64) -> Result<String, String> {
    let (sale, profile, branch) = verified_sale(&app, sale_id).await?;
    let business = profile["tenant"]["name"].as_str().unwrap_or("POS Cloud");
    let business = business.to_owned();
    let app_copy = app.clone();
    let result = tauri::async_runtime::spawn_blocking(move || {
        hardware::print_receipt(&app_copy, &sale, &business, &branch)
    }).await.map_err(|e| e.to_string())?;
    result?;
    Ok("Receipt queued. Verify it printed correctly.".into())
}

#[tauri::command]
async fn process_completed_sale_hardware(app: AppHandle, sale_id: u64) -> Result<Value, String> {
    let cfg = hardware::settings(&app)?;
    if !(cfg.auto_print && cfg.print_mode == "escpos") && !cfg.auto_open_drawer {
        return Ok(json!({"printed": false, "drawer_requested": false, "messages": []}));
    }

    let (sale, profile, branch) = verified_sale(&app, sale_id).await?;
    let cashier = profile["user"]["id"].as_u64().ok_or("Missing cashier identity.")?;
    if sale["cashier_id"].as_u64() != Some(cashier) {
        return Err("Only the originating cashier may run automatic receipt hardware.".into());
    }

    // A cash sale must be recent. Reprinting an old receipt never kicks the drawer.
    let timestamp = sale["completed_at"].as_str().ok_or("Sale completion time missing.")?;
    let completed = time::OffsetDateTime::parse(
        timestamp, &time::format_description::well_known::Rfc3339
    ).map_err(|_| "Invalid server sale timestamp.")?;
    let age = (time::OffsetDateTime::now_utc() - completed).whole_seconds();
    if !(0..=180).contains(&age) {
        return Err("Automatic hardware actions are allowed only immediately after a confirmed sale.".into());
    }
    let cash = sale["payments"].as_array().map(|items|
        items.iter().any(|p| p["method"].as_str() == Some("cash"))).unwrap_or(false);
    if !cash { return Err("Cash-drawer automation requires a confirmed cash payment.".into()); }

    let config = settings(&app)?;
    let identity = format!("{}:{}:{}", config.api_base, config.tenant_slug, sale_id);
    let mut messages = Vec::<String>::new();
    let mut printed = false;
    let mut drawer_requested = false;

    if cfg.auto_print && cfg.print_mode == "escpos"
        && hardware::mark_auto_action(&app, &identity, "print")? {
        let business = profile["tenant"]["name"].as_str().unwrap_or("POS Cloud");
        match hardware::print_receipt(&app, &sale, business, &branch) {
            Ok(()) => printed = true,
            Err(error) => messages.push(format!("Receipt was not queued: {error}")),
        }
    }
    if cfg.auto_open_drawer
        && hardware::mark_auto_action(&app, &identity, "drawer")? {
        match hardware::pulse_drawer(&app) {
            Ok(()) => drawer_requested = true,
            Err(error) => messages.push(format!("Cash drawer pulse failed: {error}")),
        }
    }
    Ok(json!({
        "printed": printed,
        "drawer_requested": drawer_requested,
        "messages": messages
    }))
}

#[tauri::command]
async fn manually_open_cash_drawer(
    app: AppHandle,
    shift_id: u64,
    reason: String,
) -> Result<String, String> {
    if shift_id == 0 || reason.trim().chars().count() < 5 || reason.len() > 300 {
        return Err("A valid shift and a reason of at least five characters are required.".into());
    }
    let cfg = hardware::settings(&app)?;
    if cfg.printer.is_empty() || !hardware::printers()?.contains(&cfg.printer) {
        return Err("Configure a connected ESC/POS printer before requesting the drawer.".into());
    }
    let config = settings(&app)?;
    let token = current_token()?.ok_or("Sign in before opening the cash drawer.")?;
    let url = format!("{}/tenants/{}/shifts/{}/drawer/manual",
        config.api_base, config.tenant_slug, shift_id);
    let response = http()?.post(url)
        .header("Accept", "application/json")
        .bearer_auth(token)
        .json(&json!({"reason": reason.trim()}))
        .send().await.map_err(|e| format!("Unable to authorize drawer opening: {e}"))?;
    unpack(response).await?;
    // The backend audits an authorization/attempt, NOT proof of physical opening.
    let app_copy = app.clone();
    tauri::async_runtime::spawn_blocking(move || hardware::pulse_drawer(&app_copy))
        .await.map_err(|e| e.to_string())??;
    Ok("Drawer command queued. Verify the drawer physically opened.".into())
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .invoke_handler(tauri::generate_handler![
            get_session,
            device_login,
            api_request,
            device_logout,
            get_hardware_settings,
            save_hardware_settings,
            list_windows_printers,
            test_receipt_printer,
            print_verified_receipt,
            process_completed_sale_hardware,
            manually_open_cash_drawer
        ])
        .run(tauri::generate_context!())
        .expect("Failed to launch POS Cloud Desktop");
}

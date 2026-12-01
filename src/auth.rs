use crate::api::{parse_error, ApiError, Client};
use crate::config::{self, Credentials};
use anyhow::{bail, Result};
use serde_json::json;
use std::time::{Duration, Instant};

pub fn client_from_credentials() -> Result<Client> {
    match config::load_credentials()? {
        Some(c) => Ok(Client::new(config::base_url(), Some(c.token))),
        None => bail!("ยังไม่ได้ล็อกอิน — รัน `minnix login` (not logged in)"),
    }
}

pub async fn login() -> Result<()> {
    let client = Client::new(config::base_url(), None);
    let label = format!("MinNix CLI ({})", std::env::consts::OS);
    let (status, v) = client.post_raw("/api/cli/auth/start", &json!({ "label": label })).await?;
    if !status.is_success() {
        return Err(parse_error(status.as_u16(), &v.to_string()).into());
    }
    let device_code = v["device_code"].as_str().unwrap_or_default().to_string();
    let user_code = v["user_code"].as_str().unwrap_or_default();
    let verify_url = v["verify_url"].as_str().unwrap_or_default();
    if device_code.is_empty() || verify_url.is_empty() {
        bail!("เซิร์ฟเวอร์ตอบรูปแบบที่ไม่คาดคิด (unexpected start response)");
    }
    let mut interval = v["interval"].as_u64().unwrap_or(3).max(1);
    let deadline = Instant::now() + Duration::from_secs(v["expires_in"].as_u64().unwrap_or(600));

    println!("เปิดลิงก์นี้ในเบราว์เซอร์เพื่ออนุมัติ / open this link to approve:");
    println!("  {verify_url}");
    println!("รหัสยืนยัน / code: {user_code}");
    if open::that(verify_url).is_err() {
        println!("(เปิดเบราว์เซอร์อัตโนมัติไม่ได้ กรุณาเปิดลิงก์เอง)");
    }
    println!("รออนุมัติ...");

    loop {
        tokio::time::sleep(Duration::from_secs(interval)).await;
        if Instant::now() > deadline {
            bail!("หมดเวลา รัน `minnix login` ใหม่ (login expired)");
        }
        let (status, r) = client.post_raw("/api/cli/auth/poll", &json!({ "device_code": device_code })).await?;
        let state = r["status"].as_str();
        match (status.as_u16(), state) {
            (200, Some("approved")) => {
                let token = r["token"].as_str().unwrap_or_default().to_string();
                if token.is_empty() {
                    bail!("เซิร์ฟเวอร์ไม่ส่ง token (missing token)");
                }
                let email = r["email"].as_str().map(str::to_string);
                config::save_credentials(&Credentials { token, email: email.clone() })?;
                println!("ล็อกอินสำเร็จ: {}", email.unwrap_or_default());
                return Ok(());
            }
            (200, _) => {}
            (403, Some("denied")) => bail!("คุณปฏิเสธการอนุมัติ (denied)"),
            (410, _) => bail!("รหัสหมดอายุ รัน `minnix login` ใหม่ (expired)"),
            (429, _) => interval += 5,
            (s, _) => return Err(parse_error(s, &r.to_string()).into()),
        }
    }
}

pub async fn logout() -> Result<()> {
    if config::load_credentials()?.is_none() {
        println!("ยังไม่ได้ล็อกอิน");
        return Ok(());
    }
    let client = client_from_credentials()?;
    match client.revoke_token().await {
        Ok(()) | Err(ApiError::Unauthorized) => {}
        Err(e) => crate::ui::info(&format!("เพิกถอน token บนเซิร์ฟเวอร์ไม่สำเร็จ ({e}) จะลบไฟล์ในเครื่องต่อ")),
    }
    config::delete_credentials()?;
    println!("ออกจากระบบแล้ว");
    Ok(())
}

pub async fn whoami() -> Result<()> {
    let client = client_from_credentials()?;
    let email = client.me().await?;
    println!("{email}  ({})", config::base_url());
    Ok(())
}

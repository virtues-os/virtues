//! Transactional email via Resend.
//!
//! Atlas sends one email: the sign-in link a box asks for when it joins an
//! existing account. It calls the Resend REST API directly with `reqwest`
//! rather than pull in an SDK.

use anyhow::{anyhow, Context, Result};

const RESEND_API: &str = "https://api.resend.com/emails";

/// Send the box-claim magic link for `[1] Log in to existing account`.
///
/// Atlas mints a one-shot token and sends this email containing the
/// verification link. The link opens a confirmation page; its button POSTs
/// the token, atlas attaches the box to that address's account (creating it
/// for a new address), and the calling box's poll picks up its key.
///
/// `link` is the full URL the user clicks. We never expose the raw token
/// in logs; only sha256(token) hits the database.
pub async fn send_login_magic_link(
    api_key: &str,
    from: &str,
    to: &str,
    link: &str,
    user_code: &str,
) -> Result<()> {
    if api_key.is_empty() {
        return Err(anyhow!("RESEND_API_KEY not set"));
    }
    let client = reqwest::Client::new();
    let text = format!(
        "A box with link code {user_code} asked to join the Virtues account for this \
         address. Open this link to review it and attach the box:\n\n\
         {link}\n\n\
         Only attach it if you started linking a box just now. If the place where you \
         started shows a link code, check that it matches this one. Attaching lets that box \
         use your account, including its AI credit and any mail and calendar accounts you \
         connected through Virtues. If you didn't start this, ignore this email. Nothing \
         changes.\n\n\
         The link is good for 15 minutes and can only be used once."
    );
    let html = format!(
        r#"<div style="font-family: -apple-system, BlinkMacSystemFont, 'Segoe UI', sans-serif; max-width: 480px; margin: 0 auto; padding: 32px 24px; color: #14283d; line-height: 1.5; font-size: 15px;">
  <p style="font-size: 18px; margin: 0 0 16px;">A box asked to join your Virtues account</p>
  <p style="margin: 0 0 16px; color: #57534e;">The box's link code is <span style="font-family: ui-monospace, Menlo, monospace; letter-spacing: 0.08em; color: #14283d;">{user_code}</span>. Open the link to review it and attach the box. Attaching lets that box use your account, including its AI credit and any mail and calendar accounts you connected through Virtues.</p>
  <p style="margin: 0 0 24px; color: #57534e;"><b>Only attach it if you started linking a box just now.</b> If the place where you started shows a link code, check that it matches this one. If you didn't start this, ignore this email. Nothing changes.</p>
  <p style="margin: 0 0 24px;">
    <a href="{link}" style="display: inline-block; background: #14283d; color: white; text-decoration: none; padding: 12px 20px; border-radius: 8px; font-weight: 600;">Review the box</a>
  </p>
  <p style="margin: 0 0 8px; font-size: 13px; color: #78716c;">Or paste this URL into your browser:</p>
  <p style="margin: 0 0 24px; font-size: 13px; color: #78716c; word-break: break-all;">{link}</p>
  <hr style="border: none; border-top: 1px solid #e5e5e5; margin: 24px 0;" />
  <p style="margin: 0; font-size: 13px; color: #78716c;">The link expires in 15 minutes and works once.</p>
</div>"#
    );
    let resp = client
        .post(RESEND_API)
        .header("Authorization", format!("Bearer {api_key}"))
        .json(&serde_json::json!({
            "from": from,
            "to": to,
            "subject": "A box asked to join your Virtues account",
            "text": text,
            "html": html,
        }))
        .send()
        .await
        .context("POST resend magic link")?;
    if !resp.status().is_success() {
        let status = resp.status();
        let body = resp.text().await.unwrap_or_default();
        return Err(anyhow!("resend api error: {status} — {body}"));
    }
    Ok(())
}

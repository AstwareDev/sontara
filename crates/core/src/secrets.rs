//! API keys, kept in the operating system's keyring.
//!
//! - Linux: the Secret Service (GNOME Keyring, KWallet, KeePassXC)
//! - Windows: Credential Manager
//!
//! Environment variables win over the keyring, for scripts and servers:
//! ALPACA_KEY_ID, ALPACA_SECRET, FINNHUB_KEY (Alpaca's own APCA_API_KEY_ID
//! and APCA_API_SECRET_KEY work too). Keys are never written to config.toml.

use keyring::Entry;

const SERVICE: &str = "sontara";

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
pub enum KeyName {
    AlpacaId,
    AlpacaSecret,
    Finnhub,
}

impl KeyName {
    pub const ALL: [KeyName; 3] = [KeyName::AlpacaId, KeyName::AlpacaSecret, KeyName::Finnhub];

    pub fn label(self) -> &'static str {
        match self {
            KeyName::AlpacaId => "Alpaca Key ID",
            KeyName::AlpacaSecret => "Alpaca Secret Key",
            KeyName::Finnhub => "Finnhub API key",
        }
    }

    /// Where to find it, shown under the field.
    pub fn hint(self) -> &'static str {
        match self {
            KeyName::AlpacaId | KeyName::AlpacaSecret => "app.alpaca.markets, Paper Trading, API Keys panel",
            KeyName::Finnhub => "finnhub.io/dashboard, shown after you sign in",
        }
    }

    fn account(self) -> &'static str {
        match self {
            KeyName::AlpacaId => "alpaca-key-id",
            KeyName::AlpacaSecret => "alpaca-secret",
            KeyName::Finnhub => "finnhub",
        }
    }

    pub fn env_vars(self) -> &'static [&'static str] {
        match self {
            KeyName::AlpacaId => &["ALPACA_KEY_ID", "APCA_API_KEY_ID"],
            KeyName::AlpacaSecret => &["ALPACA_SECRET", "APCA_API_SECRET_KEY"],
            KeyName::Finnhub => &["FINNHUB_KEY"],
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
pub enum Origin {
    Keyring,
    Env,
}

/// The stored value for a key, if any. Errors are worded for the person.
pub fn load(name: KeyName) -> Result<Option<(String, Origin)>, String> {
    for var in name.env_vars() {
        if let Ok(v) = std::env::var(var)
            && !v.trim().is_empty()
        {
            return Ok(Some((v.trim().to_string(), Origin::Env)));
        }
    }
    match entry(name)?.get_password() {
        Ok(v) => Ok(Some((v, Origin::Keyring))),
        Err(keyring::Error::NoEntry) => Ok(None),
        Err(e) => Err(friendly(e)),
    }
}

pub fn save(name: KeyName, value: &str) -> Result<(), String> {
    entry(name)?.set_password(value.trim()).map_err(friendly)
}

fn entry(name: KeyName) -> Result<Entry, String> {
    Entry::new(SERVICE, name.account()).map_err(friendly)
}

fn friendly(e: keyring::Error) -> String {
    match e {
        keyring::Error::NoDefaultStore | keyring::Error::NoStorageAccess(_) | keyring::Error::PlatformFailure(_) => {
            if cfg!(target_os = "linux") {
                format!(
                    "No keyring found ({e}). Install and unlock GNOME Keyring, KWallet or KeePassXC, \
                     or set ALPACA_KEY_ID, ALPACA_SECRET and FINNHUB_KEY as environment variables."
                )
            } else {
                format!("The system keyring is not available ({e}). You can set the keys as environment variables.")
            }
        }
        other => format!("Keyring error: {other}"),
    }
}

/// Shows the last 4 characters only, e.g. "••••••••3F9K".
pub fn mask(value: &str) -> String {
    let chars: Vec<char> = value.chars().collect();
    let tail: String = chars.iter().skip(chars.len().saturating_sub(4)).collect();
    format!("{}{}", "•".repeat(chars.len().saturating_sub(4).min(12)), tail)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn masks_all_but_last_four() {
        assert_eq!(mask("PKABCDEF1234"), "••••••••1234");
        assert_eq!(mask("abc"), "abc");
    }
}

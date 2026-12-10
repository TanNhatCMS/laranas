use std::fmt;
use std::str::FromStr;

use laravel::config::Section;

pub const MIN_KEY_CHARS: usize = 32;

/// `URL_SIGNER_KEY` rejected at parse time: fewer than 32 characters.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeyTooShort;

impl fmt::Display for KeyTooShort {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "URL_SIGNER_KEY must be at least {MIN_KEY_CHARS} characters")
    }
}

impl std::error::Error for KeyTooShort {}

/// Signing key of at least 32 characters. `Debug` never prints the value.
/// `Default` (empty) only satisfies `Env::require`; an unset or short value stops startup.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct SigningKey(String);

impl SigningKey {
    pub fn expose(&self) -> &str {
        &self.0
    }
}

impl FromStr for SigningKey {
    type Err = KeyTooShort;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        if value.chars().count() < MIN_KEY_CHARS {
            return Err(KeyTooShort);
        }
        Ok(Self(value.to_string()))
    }
}

impl fmt::Debug for SigningKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("SigningKey([REDACTED])")
    }
}

#[derive(Debug, Clone, Section)]
pub struct UrlSigningConfig {
    #[env("URL_SIGNER_KEY", required)]
    pub key: SigningKey,
    #[env("APP_URL", required)]
    pub app_url: String,
}

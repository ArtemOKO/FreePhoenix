use std::fmt;

use zeroize::Zeroizing;

/// An access token that cannot reach logs by accident.
///
/// It has no `Display`, `Debug` hides the value, and the memory is cleared on
/// drop. Do not add `Serialize`: tokens belong in the system keyring only.
#[derive(Clone)]
pub struct SecretToken(Zeroizing<String>);

impl SecretToken {
    /// Wraps a token typed by the user. Surrounding whitespace and the `Bot `
    /// prefix from documentation examples are dropped.
    ///
    /// Returns `None` if the rest is empty or has characters that no token
    /// has, such as a space or a line break in the middle.
    pub fn new(value: String) -> Option<Self> {
        let value = Zeroizing::new(value);
        let token = value.trim();
        let token = token.strip_prefix("Bot ").unwrap_or(token).trim_start();
        // "Bot" alone is the prefix without a token.
        let valid =
            !matches!(token, "" | "Bot") && token.bytes().all(|byte| byte.is_ascii_graphic());
        valid.then(|| Self(Zeroizing::new(token.to_owned())))
    }

    /// The token itself. Pass it straight to the request or the keyring and
    /// never store, log or format the result.
    pub fn expose(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for SecretToken {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("SecretToken([redacted])")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn debug_output_hides_the_value() {
        let token = SecretToken::new("not-a-real-token".into()).unwrap();
        assert_eq!(format!("{token:?}"), "SecretToken([redacted])");
        assert!(!format!("{:#?}", Some(&token)).contains("not-a-real"));
    }

    #[test]
    fn cleans_typed_input() {
        for text in [
            "not-a-real-token",
            "  not-a-real-token\n",
            "Bot not-a-real-token",
        ] {
            let token = SecretToken::new(text.into()).unwrap();
            assert_eq!(token.expose(), "not-a-real-token");
        }
    }

    #[test]
    fn rejects_text_that_is_not_a_token() {
        for text in ["", " \n\t", "Bot ", "two words", "line\nbreak", "токен"] {
            assert!(SecretToken::new(text.into()).is_none(), "{text:?}");
        }
    }
}

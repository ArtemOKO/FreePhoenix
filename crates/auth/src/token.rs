use std::fmt;

use zeroize::Zeroizing;

/// An access token that cannot reach logs by accident.
///
/// It has no `Display`, `Debug` hides the value, and the memory is cleared on
/// drop. Do not add `Serialize`: tokens belong in the system keyring only.
#[derive(Clone)]
pub struct SecretToken(Zeroizing<String>);

impl SecretToken {
    /// Wraps a token typed by the user. Returns `None` if nothing is left
    /// after trimming surrounding whitespace.
    pub fn new(value: String) -> Option<Self> {
        let value = Zeroizing::new(value);
        let trimmed = value.trim();
        (!trimmed.is_empty()).then(|| Self(Zeroizing::new(trimmed.to_owned())))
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
    fn trims_input_and_rejects_empty() {
        let token = SecretToken::new("  not-a-real-token\n".into()).unwrap();
        assert_eq!(token.expose(), "not-a-real-token");
        assert!(SecretToken::new(" \n\t".into()).is_none());
    }
}

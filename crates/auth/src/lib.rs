//! Sign-in methods and secret handling.
//!
//! Only the secret wrapper exists so far. Bot sign-in and keyring storage
//! arrive in stage 1, see `docs/ROADMAP.md`.

mod token;

pub use token::SecretToken;

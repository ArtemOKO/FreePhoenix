use freephoenix_api::{ApiError, Endpoints, Session, bot};

use crate::SecretToken;

/// A way to sign in. The rest of the client does not know which one is used.
pub trait SignIn: Send + Sync {
    /// A short name that never changes: the keyring entry is stored under it.
    fn id(&self) -> &'static str;

    /// Must run inside a tokio runtime.
    fn connect(
        &self,
        token: &SecretToken,
    ) -> impl Future<Output = Result<Session, ApiError>> + Send;
}

/// Signs in with the token of a bot application.
///
/// A personal account cannot get in this way: the token is sent as a bot token
/// and Discord refuses it.
#[derive(Clone, Debug, Default)]
pub struct BotSignIn {
    /// Empty for the real Discord.
    pub endpoints: Endpoints,
}

impl SignIn for BotSignIn {
    fn id(&self) -> &'static str {
        "bot"
    }

    async fn connect(&self, token: &SecretToken) -> Result<Session, ApiError> {
        bot::connect(token.expose(), &self.endpoints).await
    }
}

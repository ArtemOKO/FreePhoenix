use twilight_http::error::ErrorType;

/// Why a request or the connection failed, in words for the user.
///
/// It never contains message texts or tokens, so it is safe to log.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum ApiError {
    #[error("Discord did not accept the token")]
    Unauthorized,
    #[error("the account has no permission for this")]
    Forbidden,
    #[error("Discord cannot be reached, check the network connection")]
    Network,
    /// Discord understood the request and refused it.
    #[error("Discord refused the request: {0}")]
    Refused(String),
    #[error("the bot is on too many servers for this client")]
    TooManyServers,
    #[error("unexpected answer from Discord: {0}")]
    Unexpected(String),
}

impl From<twilight_http::Error> for ApiError {
    fn from(error: twilight_http::Error) -> Self {
        match error.kind() {
            ErrorType::Unauthorized => Self::Unauthorized,
            ErrorType::Response { status, error, .. } => match status.get() {
                401 => Self::Unauthorized,
                403 => Self::Forbidden,
                500.. => Self::Unexpected(format!("server error {}", status.get())),
                _ => match error {
                    twilight_http::api_error::ApiError::General(error) => {
                        Self::Refused(error.message.clone())
                    }
                    // These can quote parts of the request.
                    _ => Self::Refused(format!("status {}", status.get())),
                },
            },
            ErrorType::RequestCanceled | ErrorType::RequestError | ErrorType::RequestTimedOut => {
                Self::Network
            }
            ErrorType::Validation => Self::Refused("the message is too long or empty".to_owned()),
            _ => Self::Unexpected("the request could not be made".to_owned()),
        }
    }
}

impl From<twilight_http::response::DeserializeBodyError> for ApiError {
    fn from(_: twilight_http::response::DeserializeBodyError) -> Self {
        Self::Unexpected("the data has an unknown format".to_owned())
    }
}

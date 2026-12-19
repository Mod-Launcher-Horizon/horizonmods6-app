//! Turns core errors into the one user-readable string the UI shows in a toast.
use hz_kernel::{AppError, ErrorCode};

pub fn user_message(e: &AppError) -> String {
    let m = &e.message;
    match e.code {
        ErrorCode::Unsafe => format!("Blocked for your safety: {m}"),
        ErrorCode::LimitExceeded => format!("Too big or too many files: {m}"),
        ErrorCode::Signature => format!("Could not verify the signature: {m}"),
        ErrorCode::Cancelled => "Cancelled.".to_owned(),
        ErrorCode::Unsupported => format!("Not supported by this version: {m}"),
        ErrorCode::Cycle => format!("These mods depend on each other in a loop: {m}"),
        // Network messages are already whole sentences ("Can't reach the HorizonMods server", or what the server said).
        ErrorCode::Io if is_offline(e) => m.clone(),
        ErrorCode::Io => format!("A file or network operation failed: {m}"),
        ErrorCode::Invalid | ErrorCode::NotFound | ErrorCode::Dependency | ErrorCode::Clash | ErrorCode::Internal => m.clone(),
    }
}

pub fn invalid(msg: impl Into<String>) -> AppError {
    AppError::new(ErrorCode::Invalid, msg)
}

pub fn not_found(msg: impl Into<String>) -> AppError {
    AppError::new(ErrorCode::NotFound, msg)
}

/// A request that failed because the network (or the server) is unreachable, as opposed to being refused.
pub fn offline(msg: impl Into<String>) -> AppError {
    AppError::new(ErrorCode::Io, msg).with("kind", "network")
}

pub fn is_offline(e: &AppError) -> bool {
    e.context.get("kind").is_some_and(|k| k == "network")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn messages_are_readable() {
        assert_eq!(user_message(&invalid("Pick a name.")), "Pick a name.");
        assert!(user_message(&AppError::new(ErrorCode::Unsafe, "../x")).starts_with("Blocked"));
        assert_eq!(user_message(&AppError::new(ErrorCode::Cancelled, "x")), "Cancelled.");
    }

    #[test]
    fn network_messages_are_shown_as_they_are() {
        assert_eq!(user_message(&offline("GitHub did not start the checks; try again in a minute.")), "GitHub did not start the checks; try again in a minute.");
        assert!(user_message(&AppError::new(ErrorCode::Io, "disk full")).starts_with("A file or network operation failed"));
    }

    #[test]
    fn offline_is_tagged() {
        assert!(is_offline(&offline("down")));
        assert!(!is_offline(&invalid("nope")));
    }
}

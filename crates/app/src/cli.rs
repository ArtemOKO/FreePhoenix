use std::{ffi::OsString, fmt};

pub const HELP: &str = "\
FreePhoenix, an unofficial native Discord client. Not affiliated with Discord.

Usage: freephoenix [OPTION]

Options:
  --version     Print the version and exit
  --help        Print this help and exit
  --smoke-test  Open the window, print the time to the first frame and exit

Environment:
  FREEPHOENIX_LOG  Log filter, for example: debug or freephoenix=trace";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Command {
    Run,
    Version,
    Help,
    SmokeTest,
}

/// The first argument that is not understood.
///
/// The text is shown to the user but never logged: someone may paste a token
/// here by mistake.
#[derive(Debug, PartialEq, Eq)]
pub struct UnknownArgument(OsString);

impl fmt::Display for UnknownArgument {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "unknown argument: {}", self.0.display())
    }
}

pub fn parse(args: impl IntoIterator<Item = OsString>) -> Result<Command, UnknownArgument> {
    let mut command = Command::Run;
    for arg in args {
        command = match arg.to_str() {
            Some("--version" | "-V") => Command::Version,
            Some("--help" | "-h") => Command::Help,
            Some("--smoke-test") => Command::SmokeTest,
            _ => return Err(UnknownArgument(arg)),
        };
    }
    Ok(command)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse_text(args: &[&str]) -> Result<Command, UnknownArgument> {
        parse(args.iter().map(OsString::from))
    }

    #[test]
    fn known_arguments() {
        assert_eq!(parse_text(&[]), Ok(Command::Run));
        assert_eq!(parse_text(&["--version"]), Ok(Command::Version));
        assert_eq!(parse_text(&["-h"]), Ok(Command::Help));
        assert_eq!(parse_text(&["--smoke-test"]), Ok(Command::SmokeTest));
    }

    #[test]
    fn unknown_arguments_are_errors() {
        assert!(parse_text(&["--versoin"]).is_err());
        assert!(parse_text(&["--version", "extra"]).is_err());
    }
}

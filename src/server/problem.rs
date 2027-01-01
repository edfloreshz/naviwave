use std::{error::Error, fmt};

use reqwest::StatusCode;

const TRIES: usize = 5;

#[derive(Debug)]
pub enum Problem {
    Unreachable(&'static str),
    Rejected(&'static str),
    Refused(StatusCode),
}

#[derive(Default)]
pub struct Tries(usize);

impl Tries {
    pub fn may_retry(&mut self, error: &anyhow::Error) -> bool {
        let Some(Problem::Refused(status)) = error.downcast_ref() else {
            return true;
        };
        self.0 += 1;
        let wrong = status.is_client_error() && *status != StatusCode::REQUEST_TIMEOUT;
        !wrong && self.0 < TRIES
    }
}

impl Problem {
    pub fn is_unreachable(error: &anyhow::Error) -> bool {
        matches!(error.downcast_ref(), Some(Self::Unreachable(_)))
    }

    pub fn is_rejected(error: &anyhow::Error) -> bool {
        matches!(error.downcast_ref(), Some(Self::Rejected(_)))
    }

    pub fn is_refused(error: &anyhow::Error) -> bool {
        matches!(error.downcast_ref(), Some(Self::Refused(_)))
    }
}

impl fmt::Display for Problem {
    fn fmt(&self, formatter: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Self::Unreachable(message) | Self::Rejected(message) => formatter.write_str(message),
            Self::Refused(StatusCode::FORBIDDEN) => {
                formatter.write_str("your account isn't allowed to do that")
            }
            Self::Refused(status) => write!(formatter, "the server answered with {status}"),
        }
    }
}

impl Error for Problem {}

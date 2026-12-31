use std::{error::Error, fmt};

#[derive(Debug)]
pub enum Problem {
    Unreachable(&'static str),
    Rejected(&'static str),
}

impl Problem {
    pub fn is_unreachable(error: &anyhow::Error) -> bool {
        matches!(error.downcast_ref(), Some(Self::Unreachable(_)))
    }

    pub fn is_rejected(error: &anyhow::Error) -> bool {
        matches!(error.downcast_ref(), Some(Self::Rejected(_)))
    }
}

impl fmt::Display for Problem {
    fn fmt(&self, formatter: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Self::Unreachable(message) | Self::Rejected(message) => formatter.write_str(message),
        }
    }
}

impl Error for Problem {}

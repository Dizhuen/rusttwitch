#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EventApiOpCode {
    Dispatch = 0,
    Hello = 1,
    Heartbeat = 2,
    Reconnect = 4,
    Ack = 5,
    Error = 6,
    EndOfStream = 7,
    Identify = 33,
    Resume = 34,
    Subscribe = 35,
    Unsubscribe = 36,
    Unknown = 1001,
}

impl From<u16> for EventApiOpCode {
    fn from(code: u16) -> Self {
        match code {
            0 => Self::Dispatch,
            1 => Self::Hello,
            2 => Self::Heartbeat,
            4 => Self::Reconnect,
            5 => Self::Ack,
            6 => Self::Error,
            7 => Self::EndOfStream,
            33 => Self::Identify,
            34 => Self::Resume,
            35 => Self::Subscribe,
            36 => Self::Unsubscribe,
            _ => Self::Unknown,
        }
    }
}

pub fn is_fatal_event_api_error(code: u16) -> bool {
    matches!(code, 4000 | 4003)
}

use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct EventApiFrame {
    pub op: u16,
    pub d: Value,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct WireChangeField {
    pub key: String,
    #[serde(default)]
    pub index: Option<usize>,
    #[serde(default)]
    pub nested: bool,
    #[serde(rename = "type", default)]
    pub ty: String,
    #[serde(default)]
    pub old_value: Option<Value>,
    #[serde(default)]
    pub value: Value,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct WireChangeMap {
    pub id: String,
    pub kind: u16,
    #[serde(default)]
    pub contextual: bool,
    #[serde(default)]
    pub added: Vec<WireChangeField>,
    #[serde(default)]
    pub updated: Vec<WireChangeField>,
    #[serde(default)]
    pub removed: Vec<WireChangeField>,
    #[serde(default)]
    pub pushed: Vec<WireChangeField>,
    #[serde(default)]
    pub pulled: Vec<WireChangeField>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WireEventApiHello {
    pub session_id: String,
    pub heartbeat_interval: u64,
    #[serde(default)]
    pub subscription_limit: Option<u32>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct WireEventApiDispatch {
    #[serde(rename = "type")]
    pub event_type: String,
    pub body: WireChangeMap,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct WireEventApiAck {
    #[serde(default)]
    pub command: String,
    #[serde(default)]
    pub data: Value,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WireEventApiError {
    pub code: u16,
    pub message: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct WireEventApiSubscribe {
    #[serde(rename = "type")]
    pub sub_type: String,
    pub condition: Value,
}

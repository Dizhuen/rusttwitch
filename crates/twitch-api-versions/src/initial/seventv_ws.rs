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

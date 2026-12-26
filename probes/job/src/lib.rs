use riverqueue::JobArgs;
use serde::{Deserialize, Serialize};

#[derive(Deserialize, Serialize, JobArgs)]
#[river(kind = "probe_v1")]
pub struct Delivery {
    pub id: i64,
    pub action: Action,
}

#[derive(Clone, Copy, Deserialize, Serialize, PartialEq, Eq)]
pub enum Action {
    Confirm,
    Cancel,
    Fail,
}

impl Action {
    pub fn name(self) -> &'static str {
        match self {
            Self::Confirm => "confirm",
            Self::Cancel => "cancel",
            Self::Fail => "fail",
        }
    }
}

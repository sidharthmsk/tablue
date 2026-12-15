//! Apps: one TypeScript or JavaScript file each, run by the workspace in a
//! sandboxed iframe and limited to the tables and fields they were granted.

pub mod access;
pub mod check;
pub mod compile;
pub mod frame;
pub mod prompt;
pub mod scope;
pub mod store;

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// The language an app's source is written in. `.jsx` uploads are `js`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "lowercase")]
#[ts(export, rename = "AppLang")]
pub enum Lang {
    Ts,
    Tsx,
    Js,
}

impl Lang {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Ts => "ts",
            Self::Tsx => "tsx",
            Self::Js => "js",
        }
    }
}

impl From<String> for Lang {
    fn from(s: String) -> Self {
        match s.as_str() {
            "ts" => Self::Ts,
            "js" => Self::Js,
            _ => Self::Tsx,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "lowercase")]
#[ts(export)]
pub enum GrantLevel {
    Read,
    Write,
}

impl GrantLevel {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Read => "read",
            Self::Write => "write",
        }
    }
}

impl From<String> for GrantLevel {
    fn from(s: String) -> Self {
        if s == "write" {
            Self::Write
        } else {
            Self::Read
        }
    }
}

/// What an app may do with one table.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct TableGrant {
    pub level: GrantLevel,
    /// Field IDs, in the table's field order. Always includes the primary field.
    pub fields: Vec<String>,
}

/// An app's grants, by table ID.
pub type Access = BTreeMap<String, TableGrant>;

/// One finding of the upload check. Lines and columns start at 1.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct Issue {
    pub line: u32,
    pub col: u32,
    pub message: String,
}

/// What the upload check found. Errors block saving; warnings don't.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct CheckReport {
    pub ok: bool,
    pub errors: Vec<Issue>,
    pub warnings: Vec<Issue>,
    /// "Exports mount · uses 2 tables, 9 fields · imports react"
    pub summary: String,
}

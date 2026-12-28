//! Table and CAD exchange for TongCai projects. Importers never evaluate formulas.
#![forbid(unsafe_code)]

mod cad;
mod drawing;
mod equipment_list;
mod import;
mod report;
mod value;
mod workbook;

pub use cad::{directory_dxf, dxf, dxf_tags, legacy_text};
pub use equipment_list::{
    equipment_headers, equipment_list_dxf, equipment_list_text, read_equipment_list,
};
pub use import::{decode, read_equipment, read_rows};
pub use report::schedules;
pub use workbook::{csv, xlsx};

use serde_json::Value;

/// A report with an unnumbered title and subtitle above the column headers.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Sheet {
    pub name: String,
    pub subtitle: String,
    pub header: Vec<String>,
    pub rows: Vec<Vec<Value>>,
}

impl Sheet {
    pub fn new(name: &str, header: Vec<String>, rows: Vec<Vec<Value>>) -> Self {
        Self {
            name: name.into(),
            header,
            rows,
            ..Self::default()
        }
    }
}

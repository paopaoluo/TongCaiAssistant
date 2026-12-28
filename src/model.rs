//! Project exchange primitives shared across the desktop, QA and file adapters.
use serde_json::{Value, json};
use std::sync::LazyLock;
use time::{OffsetDateTime, format_description::well_known::Rfc3339};

pub type V = Value;
pub type Result<T> = std::result::Result<T, String>;
pub type Menus = Vec<(String, Vec<(String, String)>)>;
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
pub const DEFAULT_ORDER: [&str; 5] = ["media", "seq", "dn", "grade", "ins"];
pub const CATEGORIES: [(&str, &str); 12] = [
    ("AGZ", "管道"),
    ("BFM", "阀门"),
    ("CWT", "弯头"),
    ("DGJ", "大小头及三通"),
    ("EQT", "其他管件"),
    ("FFL", "法兰"),
    ("GSK", "垫片"),
    ("BLT", "螺栓及螺柱"),
    ("NUT", "螺母"),
    ("PINS", "管道绝热"),
    ("EINS", "设备绝热"),
    ("COAT", "管道防腐"),
];
pub const AUX: [&str; 3] = ["PINS", "EINS", "COAT"];
pub const LIBRARIES: [&str; 7] = [
    "media",
    "valves",
    "conditions",
    "grades",
    "pipes",
    "bolts",
    "gaskets",
];
pub static MENUS: LazyLock<Menus> = LazyLock::new(|| {
    serde_json::from_str(include_str!("../data/menus.json")).expect("compiled menu data")
});
pub static COLUMNS: LazyLock<V> = LazyLock::new(|| {
    serde_json::from_str(include_str!("../data/columns.json")).expect("compiled field definitions")
});
pub static PROOF: LazyLock<V> = LazyLock::new(|| {
    serde_json::from_str(include_str!("../data/provenance.json")).expect("compiled menu references")
});
pub fn now() -> String {
    OffsetDateTime::now_utc()
        .format(&Rfc3339)
        .unwrap_or_default()
}
pub fn txt(v: &V) -> String {
    match v {
        V::String(s) => s.trim().to_owned(),
        V::Bool(x) => x.to_string(),
        V::Number(n) => {
            if n.is_f64() {
                n.as_f64().unwrap_or(0.).to_string()
            } else {
                n.to_string()
            }
        }
        _ => String::new(),
    }
}
pub fn s(v: &V) -> &str {
    v.as_str().unwrap_or("").trim()
}
pub fn arr(v: &V) -> &[V] {
    v.as_array().map(Vec::as_slice).unwrap_or(&[])
}
pub fn num(v: &V) -> f64 {
    v.as_f64()
        .or_else(|| s(v).parse().ok())
        .filter(|x| x.is_finite())
        .unwrap_or_default()
}
pub fn flag(v: &V) -> bool {
    v.as_bool().unwrap_or_default()
}
pub fn cat_title(id: &str) -> &str {
    CATEGORIES
        .iter()
        .find(|(k, _)| *k == id)
        .map_or(id, |x| x.1)
}
pub fn menu_title(id: &str) -> &str {
    MENUS
        .iter()
        .flat_map(|(_, sub)| sub)
        .find(|(k, _)| k == id)
        .map_or(id, |x| x.1.as_str())
}
pub fn columns(k: &str) -> Vec<String> {
    arr(&COLUMNS[k]).iter().map(txt).collect()
}
pub fn table<'a>(p: &'a V, k: &str) -> &'a V {
    if matches!(
        k,
        "media" | "valves" | "conditions" | "equipment" | "lines" | "extra" | "manual"
    ) {
        &p[k]
    } else {
        &p["db"][k]
    }
}
pub fn table_mut<'a>(p: &'a mut V, k: &str) -> Result<&'a mut Vec<V>> {
    let t = if matches!(
        k,
        "media" | "valves" | "conditions" | "equipment" | "lines" | "extra" | "manual"
    ) {
        &mut p[k]
    } else {
        &mut p["db"][k]
    };
    if t.is_null() {
        *t = json!([]);
    }
    t.as_array_mut().ok_or_else(|| format!("无法编辑表 {k}"))
}
pub fn normalized(p: &mut V) {
    if !p.is_object() {
        return;
    }
    for k in ["equipment", "disabledTags", "manual", "extra"] {
        if p[k].is_null() {
            p[k] = json!([])
        }
    }
    for k in [
        "thermal",
        "paint",
        "adjust",
        "features",
        "formal",
        "catalog",
        "specTrace",
        "factors",
        "auxSources",
        "auxAudit",
    ] {
        if p[k].is_null() {
            p[k] = json!({})
        }
    }
}
pub fn order(p: &V) -> Vec<String> {
    arr(&p["order"]).iter().map(txt).collect()
}
pub fn find_line(p: &V, id: &str) -> Option<usize> {
    arr(&p["lines"]).iter().position(|l| s(&l["id"]) == id)
}
pub fn locate_item(p: &V, id: &str) -> Option<(usize, usize)> {
    arr(&p["lines"]).iter().enumerate().find_map(|(i, l)| {
        arr(&l["items"])
            .iter()
            .position(|it| s(&it["id"]) == id)
            .map(|j| (i, j))
    })
}
pub fn first_item(p: &V) -> String {
    txt(&p["lines"][0]["items"][0]["id"])
}
pub fn clone_item(x: &V) -> V {
    let mut item = x.clone();
    item["id"] = json!(tc_mto::uid());
    item["fitChecked"] = json!(false);
    if let Some(o) = item.as_object_mut() {
        for k in [
            "sourceRow",
            "sourceStage",
            "checkedKey",
            "originalQty",
            "originalName",
            "originalSpec",
        ] {
            o.remove(k);
        }
    }
    item
}
pub fn positive_number(raw: &str, zero: bool, decimals: usize) -> bool {
    let a = raw.trim();
    let (whole, fraction) = a.split_once('.').unwrap_or((a, ""));
    !whole.is_empty()
        && whole.len() <= 7
        && !a.ends_with('.')
        && fraction.len() <= decimals
        && whole
            .bytes()
            .chain(fraction.bytes())
            .all(|x| x.is_ascii_digit())
        && a.parse::<f64>()
            .is_ok_and(|v| v.is_finite() && (zero || v > 0.))
}
pub fn amount(v: &str, unit: &str, aux: bool) -> bool {
    let discrete = matches!(
        unit.trim(),
        "根" | "套" | "个" | "片" | "只" | "台" | "件" | "组" | "支" | "对" | "副" | "块"
    );
    positive_number(
        v,
        true,
        if discrete {
            0
        } else if aux {
            4
        } else {
            3
        },
    )
}
pub fn valid_key(id: &str) -> bool {
    id.len() == 24
        && id
            .bytes()
            .all(|x| x.is_ascii_digit() || (b'a'..=b'f').contains(&x))
}

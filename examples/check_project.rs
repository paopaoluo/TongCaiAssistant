//! Repeatable, non-interactive take-off for the bundled demo or user-selected data.
use serde_json::json;
use std::{
    env,
    path::{Path, PathBuf},
};
use tc_catalog::Catalog;
use tongcai_assistant::{model::*, store, thermal};

fn run() -> Result<()> {
    let args: Vec<_> = env::args_os().skip(1).collect();
    let get = |flag: &str| {
        args.windows(2)
            .find(|x| x[0] == flag)
            .map(|x| PathBuf::from(&x[1]))
    };
    let out = get("--out").ok_or("必须指定全新输出目录 --out")?;
    if out.exists() {
        return Err("输出目录已存在，未覆盖".into());
    }
    let lib = match get("--catalog") {
        Some(f) => Catalog::load(&f)?,
        None => Catalog::public(),
    };
    let mut doc = if let Some(f) = get("--project") {
        store::import(&f)?
    } else if let Some(f) = get("--dbf") {
        let b = tc_catalog::open_business(&[f])?;
        let stage = args
            .windows(2)
            .find(|x| x[0] == "--stage")
            .and_then(|x| x[1].to_str())
            .unwrap_or("formal");
        b.import(
            stage,
            &lib.edition("installed")?,
            "旧表核对",
            true,
            if lib.is_public() {
                "explicit"
            } else {
                "observed"
            },
            true,
        )?
    } else {
        lib.demo()
    };
    normalized(&mut doc);
    if args.iter().any(|x| x == "--refresh") {
        for k in AUX {
            let r = thermal::calculate(&doc)?;
            let b = thermal::preview(&doc, &r, k);
            thermal::apply(&mut doc, k, b)?;
        }
    }
    let r = thermal::calculate(&doc)?;
    let sheets = tc_exchange::schedules(&doc, &r);
    let write = |name: &str, b: &[u8]| store::atomic_write(&out.join(Path::new(name)), b);
    let info = json!({"version":VERSION,"lines":arr(&doc["lines"]).len(),"draft":arr(&r["draft"]).len(),"held":arr(&r["held"]).len(),
 "details":arr(&r["usable"]).iter().filter(|x|!s(&x["lineId"]).is_empty()).count(),"summary":arr(&r["totals"]).len(),
 "same":r["archive"]["sameTotals"],"ends":r["archive"]["endpointConflicts"],"pressure":r["archive"]["pressureConflicts"],
 "before":arr(&r["archive"]["baseChanges"]).len(),"missing":arr(&r["archive"]["missing"]).len(),
 "stale":r["stale"],"sheets":sheets.len(),"insulation":arr(&doc["auxAudit"]["PINS"]).len(),"coating":arr(&doc["auxAudit"]["COAT"]).len(),
 "fits":arr(&r["fits"]).len()});
    println!("{}", info);
    write("summary.json", &serde_json::to_vec_pretty(&info).unwrap())?;
    write("project.tcproj", &store::project_bytes(&doc)?)?;
    write("report.xlsx", &tc_exchange::xlsx(&sheets)?)?;
    write("report.csv", &tc_exchange::csv(&sheets[0]))?;
    write("report.dxf", &tc_exchange::dxf(&doc, &r, "总材料表")?)?;
    for key in ["ZCL", "FCL", "GDTXB", "GDGRCL", "SBGRCL"] {
        let b = tc_exchange::legacy_text(&doc, &r, key)?;
        if !b.is_empty() {
            write(&format!("{key}.txt"), &b)?;
        }
    }
    Ok(())
}
fn main() {
    if let Err(e) = run() {
        eprintln!("{e}");
        std::process::exit(1)
    }
}

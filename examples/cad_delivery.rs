//! Non-interactive CAD integration fixture. All inputs are invented and independent of the user's projects.
use serde_json::json;
use std::{
    env,
    path::{Path, PathBuf},
};
use tongcai_assistant::{
    cad_bundle::{Plan, export_pack},
    model::*,
    thermal,
};
fn run() -> Result<()> {
    let dir = env::args_os()
        .nth(1)
        .map(PathBuf::from)
        .ok_or("请指定输出目录")?;
    let dwg = env::args().any(|x| x == "--dwg");
    let mut p = tc_catalog::Catalog::public().demo();
    normalized(&mut p);
    p["name"] = json!("图表交换验证");
    p["no"] = json!("DEMO-03");
    p["paint"] = json!({"primer":"演示底漆","primerRate":"125","primerLayers":"2","rateUnit":"g","allPaint":true,"skipInsulatedFinish":true});
    p["thermal"]["pcover"] = json!("防护材料");
    p["thermal"]["pcoat"] = json!("0.6");
    p["thermal"]["ehot"] = json!("演示设备保温");
    p["thermal"]["ecover"] = json!("演示设备保护");
    p["equipment"] = json!([{"设备位号":"EX-V01","设备名称":"教学设备","直径":"1200","直筒高度":"2400","台数":"2","保温代号":"H","保温厚度":"50"}]);
    for mode in ["api", "formulation"] {
        let mut rows = vec![];
        for i in 1..=62 {
            let mut row = vec![json!(""); 18];
            row[0] = json!(i.to_string());
            let pos = if mode == "api" { 1 } else { 3 };
            row[pos] = json!(format!("EX-{i:03}"));
            row[pos + 1] = json!("教学设备");
            row[pos + 2] = json!("DN25");
            row[8] = json!("1");
            row[9] = json!("台");
            if mode == "formulation" {
                row[1] = json!("A01");
                row[2] = json!("教学间");
                row[14] = json!("示例")
            } else {
                row[17] = json!("示例")
            }
            rows.push(row);
        }
        p["equipmentLists"][mode] = json!(rows);
    }
    for k in AUX {
        let b = thermal::preview(&p, &thermal::calculate(&p)?, k);
        if !b.missing.is_empty() {
            return Err(format!("演示条件不全：{:?}", b.missing));
        }
        thermal::apply(&mut p, k, b)?;
    }
    let report = thermal::calculate(&p)?;
    let plan = Plan {
        include: [true; 6],
        index: true,
        texts: true,
        workbook: true,
        dwg,
        equipment: true,
    };
    let (path, count, warnings) = export_pack(&p, &report, &plan, &dir, Path::new(""))?;
    println!(
        "{} 文件，{} 项提示。{}",
        count,
        warnings.len(),
        path.display()
    );
    for w in warnings {
        println!("{w}")
    }
    Ok(())
}
fn main() {
    if let Err(e) = run() {
        eprintln!("{e}");
        std::process::exit(1)
    }
}

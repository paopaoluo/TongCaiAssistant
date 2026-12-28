//! 从标准输入读取工程 JSON，将计算结果写至标准输出。
//! 命令行可附加由上游判定已过期的附表类别，如 PINS、EINS、COAT。
use std::io::{self, Read, Write};

fn main() -> Result<(), String> {
    let mut input = String::new();
    io::stdin()
        .take(60_000_001)
        .read_to_string(&mut input)
        .map_err(|e| e.to_string())?;
    let p = tc_mto::restore(&input)?;
    let cats: Vec<_> = std::env::args().skip(1).collect();
    let stale: Vec<_> = cats.iter().map(String::as_str).collect();
    let report = tc_mto::build_with_stale(&p, &stale)?;
    let mut out = io::BufWriter::new(io::stdout().lock());
    serde_json::to_writer(&mut out, &report).map_err(|e| e.to_string())?;
    out.flush().map_err(|e| e.to_string())
}

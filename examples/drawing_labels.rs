//! Inspect a drawing's text candidates locally without opening CAD.
fn main() {
    let Some(path) = std::env::args_os().nth(1) else {
        eprintln!("usage: drawing_labels <drawing.dwg or drawing.dxf>");
        std::process::exit(2)
    };
    match tongcai_assistant::files::tags(std::path::Path::new(&path)) {
        Ok((lines, notice)) => {
            println!("{notice}");
            for t in lines.lines() {
                println!("{t}")
            }
        }
        Err(e) => {
            eprintln!("{e}");
            std::process::exit(1)
        }
    }
}

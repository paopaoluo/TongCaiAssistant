//! Built-in offscreen verification uses an isolated project store and exits by itself.
use crate::{app::App, model::*};
use egui::{Context, ViewportCommand};
use serde_json::json;
use std::{path::PathBuf, time::Duration};
pub fn fit_viewport(ctx: &Context, test: bool) {
    let bounds = ctx.screen_rect().size() * ctx.zoom_factor();
    let limit = if test {
        std::env::var("TC_QA_SCALE")
            .ok()
            .and_then(|s| s.parse::<f32>().ok())
            .filter(|x| (1.0..=2.).contains(x))
            .unwrap_or(1.)
    } else {
        1.
    };
    if bounds.x > 1. && bounds.y > 1. {
        let next = (bounds.x / 1056.).min(bounds.y / 622.).clamp(0.65, limit);
        if (ctx.zoom_factor() - next).abs() > 0.004 {
            ctx.set_zoom_factor(next)
        }
    }
}
pub fn viewport_size(test: bool) -> [f32; 2] {
    if test && let Ok(raw) = std::env::var("TC_QA_SIZE") {
        let v: Vec<_> = raw
            .split('x')
            .filter_map(|s| s.parse::<u32>().ok())
            .collect();
        if v.len() == 2 {
            return [v[0].clamp(730, 2400) as f32, v[1].clamp(438, 1440) as f32];
        }
    }
    [1376., 866.]
}
pub struct Capture {
    root: PathBuf,
    stage: usize,
    frames: u32,
    requested: bool,
    shots: Vec<String>,
    all: bool,
    hold: bool,
}
impl Capture {
    pub fn new(root: PathBuf) -> Self {
        let all = std::env::var_os("TC_QA_ALL").is_some();
        let hold = std::env::var_os("TC_QA_HOLD").is_some();
        Self {
            root,
            stage: 0,
            frames: 0,
            requested: false,
            shots: vec![],
            all,
            hold,
        }
    }
    fn drive_step(&mut self, app: &mut App, ctx: &Context) -> Result<bool> {
        let mut pages = if self.all {
            vec![
                "entry",
                "about",
                "general",
                "log",
                "workbench",
                "assistant",
                "mcp",
                "parts",
                "total",
                "fits",
                "issues",
                "grades",
                "thermal",
                "equipment",
                "editions",
                "excel",
                "cad-center",
                "cad",
                "cad-pack",
                "cad-equipment",
                "cad-directory",
                "import",
                "item",
                "help",
            ]
        } else {
            vec!["entry", "about", "general"]
        };
        if self.hold
            && let Ok(last) = std::env::var("TC_QA_PAGE")
            && let Some(i) = pages.iter().position(|&page| page == last)
        {
            pages.truncate(i + 1);
        }
        if self.stage >= pages.len() {
            if !self.root.join("verified.json").exists() {
                let j = json!({"version":VERSION,"menuCount":MENUS.len(),"commands":MENUS.iter().map(|x|x.1.len()).sum::<usize>(),"shots":self.shots,
     "lines":arr(&app.document()["lines"]).len(),"issues":arr(&app.report()["issues"]).len(),"release":app.catalog.is_public(),"startup":app.prefs.prefs.startup,
     "autoUpdate":app.prefs.prefs.auto_update,"memoryMiB":tc_desktop::memory_mib(),"size":viewport_size(true),"scale":ctx.pixels_per_point(),"installed":tc_desktop::uninstaller_for(true).is_some(),"lastError":app.recent_error,
     "totals":arr(&app.report()["totals"]).len(),"same":app.report()["archive"]["sameTotals"]});
                std::fs::write(
                    self.root.join("verified.json"),
                    serde_json::to_vec_pretty(&j).unwrap(),
                )
                .map_err(|e| e.to_string())?;
            }
            return Ok(!self.hold);
        }
        let page = pages[self.stage];
        self.frames += 1;
        if self.frames == 1 {
            app.modal = None;
            app.prefs.visible = false;
            if app.studio.visible {
                app.studio.leave();
            }
            match page {
                "about" => app.prefs.enter(1),
                "general" => app.prefs.enter(0),
                "assistant" | "mcp" => {
                    app.dispatch("workbench")?;
                    app.studio
                        .test_page(if page == "assistant" { 1 } else { 2 });
                }
                "log" => app.prefs.enter(2),
                "entry" => {}
                key => app.dispatch(key)?,
            }
        }
        let shot = ctx.input(|i| {
            i.events.iter().find_map(|e| {
                if let egui::Event::Screenshot { image, .. } = e {
                    Some(image.clone())
                } else {
                    None
                }
            })
        });
        if let Some(image) = shot {
            let f = std::fs::File::create(self.root.join(format!("{page}.png")))
                .map_err(|e| e.to_string())?;
            let mut out = png::Encoder::new(f, image.width() as u32, image.height() as u32);
            out.set_color(png::ColorType::Rgba);
            out.set_depth(png::BitDepth::Eight);
            let mut stream = out.write_header().map_err(|e| e.to_string())?;
            let rgba: Vec<u8> = image
                .pixels
                .iter()
                .flat_map(|c| c.to_srgba_unmultiplied())
                .collect();
            stream.write_image_data(&rgba).map_err(|e| e.to_string())?;
            self.shots.push(page.into());
            self.requested = false;
            self.frames = 0;
            self.stage += 1;
        } else if self.frames > 110 {
            return Err("离屏绘制没有响应".into());
        } else if !self.requested && self.frames >= 5 {
            self.requested = true;
            ctx.send_viewport_cmd(ViewportCommand::Screenshot(Default::default()));
        }
        Ok(false)
    }
    pub fn drive(&mut self, app: &mut App, ctx: &Context) {
        match self.drive_step(app, ctx) {
            Err(error) => {
                let _ = std::fs::write(self.root.join("error.txt"), error);
                app.safe_close = true;
                ctx.send_viewport_cmd(ViewportCommand::Close);
            }
            Ok(true) => {
                app.safe_close = true;
                ctx.send_viewport_cmd(ViewportCommand::Close);
            }
            Ok(false) => {
                if !self.hold || !self.root.join("verified.json").exists() {
                    ctx.request_repaint_after(Duration::from_millis(25));
                }
            }
        }
    }
}

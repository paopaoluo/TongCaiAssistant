use crate::model::{COLUMNS, Index, QTY};
use egui::{Pos2, Rect, Vec2, pos2, vec2};

#[derive(Clone, Copy)]
pub(super) struct Metrics {
    pub row: f32,
    pub gap: f32,
    pub heading: f32,
    pub font: f32,
    pub marker: f32,
    pub scale: f32,
}

impl Metrics {
    pub fn new(compact: bool, classic: bool) -> Self {
        match (classic, compact) {
            (false, false) => Self {
                row: 30.,
                gap: 6.,
                heading: 33.,
                font: 13.5,
                marker: 16.,
                scale: 1.,
            },
            (false, true) => Self {
                row: 24.,
                gap: 4.,
                heading: 27.,
                font: 13.,
                marker: 14.,
                scale: 0.93,
            },
            (true, false) => Self {
                row: 23.,
                gap: 5.,
                heading: 25.,
                font: 13.,
                marker: 13.,
                scale: 0.93,
            },
            (true, true) => Self {
                row: 20.,
                gap: 4.,
                heading: 22.,
                font: 12.,
                marker: 12.,
                scale: 0.89,
            },
        }
    }
}

/// All coordinates are logical points; scrolling moves body rows vertically
/// and only the columns after the tag horizontally. Header and body use the
/// same edges for painting, hit testing, clipping and keyboard reveal.
#[derive(Clone)]
pub(super) struct Layout {
    pub metrics: Metrics,
    pub view: Rect,
    pub body: Rect,
    pub offset: Vec2,
    pub size: Vec2,
    pub frozen: f32,
    edges: [f32; COLUMNS.len() + 1],
}

impl Layout {
    pub fn new(view: Rect, metrics: Metrics, index: &Index, offset: Vec2) -> Self {
        let mut body = view;
        body.min.y = (body.min.y + metrics.heading).min(view.bottom());
        let mut edges = [0.; COLUMNS.len() + 1];
        edges[0] = metrics.marker;
        for (col, def) in COLUMNS.iter().enumerate() {
            let mut width = (metrics.scale * def.width).round();
            if col == 0 {
                // Keep space for the moving columns even in a narrow split pane.
                width = width.min((view.width() * 0.43 - metrics.marker).round().max(16.));
            } else if col == 1 {
                // Keep a legible name alongside the quantity after a jump to
                // a narrow pane. Only truncate the name, never the numeric cell.
                let qty = (COLUMNS[QTY].width * metrics.scale).round();
                let room = (view.width() - edges[1] - qty).floor().max(66.);
                width = width
                    .min((view.width() * 0.216).round().max(136.))
                    .min(room);
            } else if col == 3 {
                width = width.min((view.width() * 0.215).round().max(128.));
            }
            edges[col + 1] = edges[col] + width;
        }
        let size = vec2(edges[COLUMNS.len()], index.height + metrics.heading);
        let mut layout = Self {
            metrics,
            view,
            body,
            offset,
            size,
            edges,
            frozen: view.left() + edges[1],
        };
        layout.clamp();
        layout
    }

    fn clamp(&mut self) {
        self.offset = self
            .offset
            .max(Vec2::ZERO)
            .min((self.size - self.view.size()).max(Vec2::ZERO));
    }

    pub fn reveal(&mut self, top: f32, col: Option<usize>) {
        self.offset.y = fit(self.offset.y, self.body.height(), top, self.metrics.row);
        if let Some(c) = col.filter(|&c| c > 0) {
            self.offset.x = fit(
                self.offset.x,
                self.view.width() - self.edges[1],
                self.edges[c] - self.edges[1],
                self.edges[c + 1] - self.edges[c],
            );
        }
        self.clamp();
    }

    pub fn heading(&self, col: usize) -> Rect {
        let x = self.view.left() + self.edges[col] - if col == 0 { 0. } else { self.offset.x };
        Rect::from_min_size(
            pos2(x, self.view.top()),
            vec2(self.edges[col + 1] - self.edges[col], self.metrics.heading),
        )
    }

    pub fn row(&self, top: f32) -> Rect {
        Rect::from_min_size(
            pos2(self.body.left(), self.body.top() + (top - self.offset.y)),
            vec2(self.body.width(), self.metrics.row),
        )
    }

    pub fn cell(&self, top: f32, col: usize) -> Rect {
        let h = self.heading(col);
        let y = self.body.top() + (top - self.offset.y);
        Rect::from_min_size(pos2(h.left(), y), vec2(h.width(), self.metrics.row))
    }

    pub fn clip(&self, col: usize, heading: bool) -> Rect {
        let mut clip = if heading { self.view } else { self.body };
        if col != 0 {
            clip.min.x = self.frozen;
        }
        clip
    }

    /// The left record selector and the frozen tag both select column 0.
    pub fn hit(&self, pos: Pos2, index: &Index) -> Option<(usize, usize)> {
        if !self.body.contains(pos) {
            return None;
        }
        let n = index.hit(pos.y - self.body.top() + self.offset.y)?;
        let col = if pos.x < self.frozen {
            0
        } else {
            let x = pos.x - self.view.left() + self.offset.x;
            self.edges
                .partition_point(|&edge| edge <= x)
                .checked_sub(1)?
        };
        (col < COLUMNS.len()).then_some((n, col))
    }
}

fn fit(offset: f32, extent: f32, start: f32, length: f32) -> f32 {
    if length >= extent || start < offset {
        start
    } else {
        offset.max(start + length - extent)
    }
}

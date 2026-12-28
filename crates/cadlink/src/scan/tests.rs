//! Synthetic drawing data only. No installed CAD application is needed.
use super::*;

fn locate(doc: &impl Document, tag: &str) -> CadResult<usize> {
    let order = tc_mto::ORDER.map(String::from);
    let key = tag_key(tag, &order).ok_or("invalid")?;
    super::locate(doc, &key, &order)
}

#[test]
fn custom_order_normalizes_the_project_dn_and_preserves_numeric_sequence() {
    let doc = Drawing {
        data: vec![
            sample("AcDbText", "P-DN025-001-X", 0.),
            sample("AcDbText", "P-25-1-X", 20.),
            sample("AcDbText", "P-H-25-001-X", 40.),
            sample("AcDbText", "P--025-001-X", 60.),
        ],
        ..Drawing::default()
    };
    let custom = ["media", "ins", "dn", "seq", "grade"].map(String::from);
    let key = tag_key("P-25-001-X", &custom).unwrap();
    assert_eq!(super::locate(&doc, &key, &custom).unwrap(), 2);
    let key = tag_key("P-H-DN25-001-X", &custom).unwrap();
    assert_eq!(super::locate(&doc, &key, &custom).unwrap(), 1);
    assert!(tag_key("P-XX-001-X", &custom).is_none());
    assert_ne!(tag_key("P-25-1-X", &custom), tag_key("P-25-001-X", &custom));
}

#[test]
fn selection_preserves_reverse_order_and_deduplicates_whole_lines_only() {
    let mut capture = Candidates::default();
    for line in ["A-B-C-D", "Q-02-25-X", "Q-02-25-X", "短-文-本", "q-02-25-x"]
        .into_iter()
        .rev()
    {
        capture.add(line).unwrap();
    }
    assert_eq!(capture.lines, ["q-02-25-x", "Q-02-25-X", "A-B-C-D"]);
}

#[test]
fn retains_distinct_source_spacing_until_project_preview() {
    let doc = Drawing {
        data: vec![
            sample("AcDbText", " Q-12-25-X ", 0.),
            sample("AcDbText", "Q-12-25-X", 0.),
            sample("AcDbText", " Q-12-25-X ", 0.),
        ],
        ..Drawing::default()
    };
    assert_eq!(
        read_drawing(&doc).unwrap().candidates,
        [" Q-12-25-X ", "Q-12-25-X"]
    );
    assert_eq!(locate(&doc, "Q-12-25-X").unwrap(), 3);
}

#[test]
fn mtext_handles_unicode_font_runs_and_paragraphs_without_joining_short_lines() {
    let doc = Drawing {
        data: vec![sample(
            "AcDbMText",
            r"{\fExample|b0;X-02-25-{\H0.8x;G}}\P短-A\PB-C\P\L\U+6C34－03—20‑K\l",
            0.,
        )],
        ..Drawing::default()
    };
    assert_eq!(
        read_drawing(&doc).unwrap().candidates,
        ["X-02-25-G", "水－03—20‑K"]
    );
}

#[test]
fn bulk_capture_never_returns_a_silently_truncated_import() {
    let mut capture = Candidates::default();
    for i in 0..30_000 {
        capture.add(&format!("Q-{i}-25-Z")).unwrap();
    }
    capture.add("Q-0-25-Z").unwrap();
    assert_eq!(capture.lines.len(), 30_000);
    assert!(capture.add("Q-30000-25-Z").unwrap_err().contains("30,000"));
}

#[derive(Clone)]
struct Sample {
    kind: &'static str,
    value: &'static str,
    attrs: Vec<Sample>,
    constants: Vec<Sample>,
    x: f64,
}
fn sample(kind: &'static str, value: &'static str, x: f64) -> Sample {
    Sample {
        kind,
        value,
        attrs: vec![],
        constants: vec![],
        x,
    }
}
impl Entity for Sample {
    fn kind(&self) -> CadResult<String> {
        Ok(self.kind.into())
    }
    fn text(&self) -> CadResult<String> {
        Ok(self.value.into())
    }
    fn attribute_text(&self) -> CadResult<Annotation> {
        match self.kind {
            "MTextAttribute" => Ok(Annotation::MText(self.text()?)),
            _ => Ok(Annotation::Plain(self.text()?)),
        }
    }
    fn has_attributes(&self) -> CadResult<bool> {
        Ok(!self.attrs.is_empty() || !self.constants.is_empty())
    }
    fn attributes(&self, constant: bool, _: usize) -> CadResult<Vec<Self>> {
        Ok(if constant {
            &self.constants
        } else {
            &self.attrs
        }
        .clone())
    }
    fn bounds(&self) -> CadResult<Bounds> {
        Ok(Bounds([self.x, 2., 0.], [self.x + 4., 3., 0.]))
    }
}

#[derive(Default)]
struct Drawing {
    data: Vec<Sample>,
    selection: bool,
    switched: bool,
    count_override: Option<usize>,
    checks: std::cell::Cell<usize>,
    switch_at: Option<usize>,
    zoomed: std::cell::Cell<Option<Bounds>>,
}
impl Document for Drawing {
    type Object = Sample;
    fn name(&self) -> CadResult<String> {
        Ok("示例.dwg".into())
    }
    fn selected(&self) -> bool {
        self.selection
    }
    fn count(&self) -> CadResult<usize> {
        Ok(self.count_override.unwrap_or(self.data.len()))
    }
    fn item(&self, index: usize) -> CadResult<Self::Object> {
        Ok(self.data[index].clone())
    }
    fn check_current(&self) -> CadResult<()> {
        self.checks.set(self.checks.get() + 1);
        if self.switched || self.switch_at == Some(self.checks.get()) {
            Err("当前图纸已切换".into())
        } else {
            Ok(())
        }
    }
    fn zoom(&self, b: Bounds) -> CadResult<()> {
        self.zoomed.set(Some(b));
        Ok(())
    }
}

#[test]
fn reads_selection_in_reverse_including_both_kinds_of_block_attributes() {
    let doc = Drawing {
        selection: true,
        data: vec![
            sample("AcDbText", "P-03-25-A", 0.),
            sample("AcDbLine", "P-04-25-A", 0.),
            Sample {
                attrs: vec![sample("AcDbAttribute", "B-11-25-A", 0.)],
                constants: vec![sample("AcDbAttributeDefinition", "C-12-25-A", 0.)],
                ..sample("AcDbBlockReference", "", 0.)
            },
            sample("AcDbMText", r"P-03-25-A\PX-01-25-Z", 0.),
        ],
        ..Drawing::default()
    };
    let got = read_drawing(&doc).unwrap();
    assert_eq!(
        got.candidates,
        ["P-03-25-A", "X-01-25-Z", "B-11-25-A", "C-12-25-A"]
    );
    assert!(got.selection);
    assert_eq!(got.inspected, 4);
    assert_eq!(got.name, "示例.dwg");
    assert!(got.warnings.is_empty());
    assert!(doc.zoomed.get().is_none());
}

#[test]
fn plain_text_is_literal_and_cannot_supply_hidden_import_columns() {
    let doc = Drawing {
        data: vec![
            sample("AcDbText", r"Q-02-25-{G}", 0.),
            sample("AcDbText", r"A-002-20-A\PB-002-25-X", 0.),
            sample("AcDbText", "P-001-25-X\t起点\t终点", 0.),
            sample("AcDbText", "P-001-25-X,非管号", 0.),
        ],
        ..Drawing::default()
    };
    let rows = read_drawing(&doc).unwrap();
    assert_eq!(rows.candidates, ["Q-02-25-{G}", r"A-002-20-A\PB-002-25-X"]);
    assert_eq!(rows.warnings.len(), 1);
    assert_eq!(locate(&doc, "Q-02-25-G").unwrap(), 0);
}

#[test]
fn never_collapses_sequence_or_grade_that_looks_like_a_diameter() {
    let doc = Drawing {
        data: vec![
            sample("AcDbText", "P-DN01-25-X", 0.),
            sample("AcDbText", "P-1-25-DN02", 0.),
            sample("AcDbText", "P--1-25-X", 0.),
        ],
        ..Drawing::default()
    };
    assert_eq!(locate(&doc, "P-1-25-X").unwrap(), 0);
    assert_eq!(locate(&doc, "P-1-25-2").unwrap(), 0);
    assert_eq!(locate(&doc, "P-1-25-DN02").unwrap(), 1);
}

#[test]
fn empty_pickfirst_never_falls_back_to_model_space() {
    let doc = Drawing {
        selection: true,
        ..Drawing::default()
    };
    assert!(read_drawing(&doc).unwrap_err().contains("选"));
}

#[test]
fn locate_matches_full_normalized_tags_and_frames_all_hits_just_once_per_entity() {
    let doc = Drawing {
        data: vec![
            sample("AcDbText", "P-002-25-G-HT", 99.),
            sample("AcDbText", "P-02-25-G", 100.),
            sample("AcDbText", "标注 P-002-25-G", 101.),
            sample("AcDbMText", r"{\C3;p－002—DN025‑g}\PP-002-25-G", 1.),
            Sample {
                constants: vec![sample("AcDbAttributeDefinition", "P-002-25-G", 200.)],
                ..sample("AcDbBlockReference", "", 8.)
            },
        ],
        ..Drawing::default()
    };
    let found = locate(&doc, " P-002-25-G ").unwrap();
    assert_eq!(found, 2);
    let Bounds(lo, hi) = doc.zoomed.get().unwrap();
    assert!(lo[0] < 1. && hi[0] > 12. && hi[0] < 90.);
    assert!(lo[1] < 2. && hi[1] > 3.);
}
#[test]
fn no_match_changed_document_or_invalid_coordinates_never_zoom() {
    let mut doc = Drawing {
        data: vec![sample("AcDbText", "A-001-15-N", 0.)],
        ..Drawing::default()
    };
    assert_eq!(locate(&doc, "A-002-15-N").unwrap(), 0);
    assert!(locate(&doc, "").is_err());
    assert!(locate(&doc, "A-001-15-N\nQ-01-25-T").is_err());
    doc.switched = true;
    assert!(locate(&doc, "A-001-15-N").is_err());
    doc.switched = false;
    doc.data[0].x = f64::NAN;
    assert!(locate(&doc, "A-001-15-N").is_err());
    assert!(doc.zoomed.get().is_none());
}

#[test]
fn multiline_block_attributes_respect_formatting_and_zoom_the_reference() {
    let doc = Drawing {
        data: vec![Sample {
            attrs: vec![sample("MTextAttribute", r"{\C1;Q-07-25-Y}\PQ-08-25-Y", 3.)],
            ..sample("AcDbMInsertBlock", "", 200.)
        }],
        ..Drawing::default()
    };
    let got = read_drawing(&doc).unwrap();
    assert!(!got.selection);
    assert_eq!(got.candidates, ["Q-07-25-Y", "Q-08-25-Y"]);
    assert_eq!(locate(&doc, "Q-08-25-Y").unwrap(), 1);
    let Bounds(lo, hi) = doc.zoomed.get().unwrap();
    assert!(lo[0] < 3. && hi[0] > 7. && hi[0] < 100.);
}

#[test]
fn stops_on_large_collections_or_large_attribute_arrays_before_zooming() {
    let whole = Drawing {
        count_override: Some(100_001),
        ..Drawing::default()
    };
    assert!(read_drawing(&whole).unwrap_err().contains("100,000"));
    let doc = Drawing {
        data: vec![Sample {
            attrs: vec![sample("AcDbAttribute", "P-01-25-T", 0.); 4097],
            ..sample("AcDbBlockReference", "", 0.)
        }],
        ..Drawing::default()
    };
    assert!(locate(&doc, "P-01-25-T").unwrap_err().contains("块属性"));
    assert!(doc.zoomed.get().is_none());
}

#[test]
fn changed_drawing_discards_a_match_found_earlier() {
    let doc = Drawing {
        data: vec![sample("AcDbText", "Q-09-40-Z", 4.)],
        switch_at: Some(2),
        ..Drawing::default()
    };
    assert!(locate(&doc, "Q-09-40-Z").unwrap_err().contains("切换"));
    assert!(doc.zoomed.get().is_none());
}

#[test]
fn invalid_or_malformed_formatting_does_not_join_adjacent_paragraphs() {
    let doc = Drawing {
        data: vec![
            sample(
                "AcDbMText",
                r"\Hbad\P{\C2;X-01-15-甲}\P\U+4F60\U+597D-03-15-乙",
                0.,
            ),
            sample("AcDbMText", r"{\C3;\U+D83D\U+DE80-05-25-A}", 0.),
        ],
        ..Drawing::default()
    };
    let got = read_drawing(&doc).unwrap();
    assert_eq!(
        got.candidates,
        ["X-01-15-甲", "你好-03-15-乙", "🚀-05-25-A"]
    );
}

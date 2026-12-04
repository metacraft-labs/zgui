//! A deterministic shaper with no font files behind it.
//!
//! Every character is one cluster of a fixed width, so the contract can be exercised — and the
//! counters it is supposed to move can be asserted on — without a font engine, a font file or a
//! machine-dependent answer anywhere.

use smallvec::SmallVec;
use zgui_geom::{Css, CssPx, Point, Size};
use zgui_text::{
    BreakRequest, BrokenParagraph, ContentWidths, InlineBoxGeometry, InlineBoxPlacement,
    LineGeometry, ParagraphContent, ParagraphKey, ParagraphShaper, ShapedGlyph, ShapedParagraph,
    ShapedRun, StrutMetrics, TextGeometry,
};
use zgui_text_style::{TextAlign, TextStyle, WrapMode};

/// Width of one character, as a fraction of the font size.
pub(crate) const ADVANCE_RATIO: f32 = 0.5;
/// Ascent, as a fraction of the font size.
pub(crate) const ASCENT_RATIO: f32 = 0.8;
/// Descent, as a fraction of the font size.
pub(crate) const DESCENT_RATIO: f32 = 0.2;

/// One shaped cluster.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Cluster {
    /// Byte offset of the character in the generated string.
    pub(crate) offset: usize,
    /// Its advance.
    pub(crate) advance: CssPx,
    /// Whether a soft break may be taken before it.
    pub(crate) breakable: bool,
}

/// What this shaper keeps between shaping and breaking.
#[derive(Clone, Debug, Default)]
pub(crate) struct MonoLayout {
    /// The clusters, in logical order.
    pub(crate) clusters: Vec<Cluster>,
    /// The last break's line ranges, as cluster indices.
    pub(crate) lines: Vec<(usize, usize)>,
    /// The inline boxes each of those lines holds: an index into the paragraph's boxes, and the
    /// advance before the box on its line.
    pub(crate) placed: Vec<Vec<(usize, f32)>>,
}

/// The shaper.
#[derive(Debug, Default)]
pub(crate) struct MonoShaper {
    /// How many times a paragraph was shaped, counted here as well so a test can check the
    /// framework's own counter against the shaper's own view of what it did.
    pub(crate) shapes: u32,
    /// How many breaking passes actually ran.
    pub(crate) breaks: u32,
}

impl ParagraphShaper for MonoShaper {
    type Engine = MonoLayout;

    fn shape(&mut self, content: &ParagraphContent<'_>) -> ShapedParagraph<Self::Engine> {
        self.shapes += 1;
        let size = content
            .runs
            .first()
            .map_or(CssPx(16.0), |run| run.style.size);

        let mut clusters = Vec::new();
        for (offset, character) in content.text.char_indices() {
            clusters.push(Cluster {
                offset,
                advance: CssPx(size.0 * ADVANCE_RATIO),
                breakable: character == ' ',
            });
        }

        let widths = ContentWidths {
            min: longest_word(&clusters, content.boxes),
            max: CssPx(
                clusters.len() as f32 * size.0 * ADVANCE_RATIO
                    + content
                        .boxes
                        .iter()
                        .map(|geometry| geometry.width.0)
                        .sum::<f32>(),
            ),
        };
        ShapedParagraph::new(
            ParagraphKey::of(content),
            content.text.to_owned(),
            content.map.clone(),
            widths,
            self.strut(content.runs.first().map_or(&FALLBACK, |run| &run.style)),
            content.boxes.iter().copied(),
            MonoLayout {
                clusters,
                lines: Vec::new(),
                placed: Vec::new(),
            },
        )
    }

    fn break_lines(
        &mut self,
        shaped: &mut ShapedParagraph<Self::Engine>,
        request: &BreakRequest<'_>,
    ) -> BrokenParagraph {
        match shaped.plan_break(request) {
            zgui_text::Plan::Reflected => return assemble(shaped, request),
            zgui_text::Plan::Recalled(broken) => return broken.clone(),
            zgui_text::Plan::Owed => {}
        }
        self.breaks += 1;
        let (lines, placed) = break_into_lines(&shaped.engine.clusters, request);
        shaped.engine.lines = lines;
        shaped.engine.placed = placed;
        let broken = assemble(shaped, request);
        shaped.remember(request.key(), broken.clone());
        broken
    }

    /// One glyph per cluster of the line, laid end to end from the line box's left edge.
    fn visit_line(
        &self,
        shaped: &ShapedParagraph<Self::Engine>,
        line: u16,
        visit: &mut dyn FnMut(ShapedRun<'_>),
    ) {
        let Some((start, end)) = shaped.engine.lines.get(line as usize).copied() else {
            return;
        };
        let baseline = shaped.strut().ascent().0;
        let mut pen = 0.0;
        let mut glyphs = Vec::new();
        for (index, cluster) in shaped.engine.clusters[start..end].iter().enumerate() {
            glyphs.push(ShapedGlyph {
                glyph: (start + index) as u16,
                x: pen,
                y: baseline,
            });
            pen += cluster.advance.0;
        }
        if glyphs.is_empty() {
            return;
        }
        visit(ShapedRun {
            face: zgui_text::FaceId(0),
            size: shaped.strut().font_size.0,
            instance: zgui_text::VariationInstance::DEFAULT,
            synthetic_bold: 0.0,
            synthetic_slant: 0.0,
            has_color: false,
            brush: zgui_scene::PaintSlot(0),
            glyphs: &glyphs,
            text_start: 0,
        });
    }

    /// One cluster per character of the line, laid end to end from the line box's start edge.
    fn visit_clusters(
        &self,
        shaped: &ShapedParagraph<Self::Engine>,
        line: u16,
        visit: &mut dyn FnMut(zgui_text::ClusterRun<'_>),
    ) {
        let Some((start, end)) = shaped.engine.lines.get(line as usize).copied() else {
            return;
        };
        let mut pen = 0.0;
        let mut clusters = Vec::new();
        for (index, cluster) in shaped.engine.clusters[start..end].iter().enumerate() {
            let next = shaped
                .engine
                .clusters
                .get(start + index + 1)
                .map_or(shaped.text().len(), |next| next.offset);
            clusters.push(zgui_text::ClusterGeometry {
                text: cluster.offset..next,
                offset: CssPx(pen),
                advance: cluster.advance,
            });
            pen += cluster.advance.0;
        }
        if clusters.is_empty() {
            return;
        }
        visit(zgui_text::ClusterRun {
            direction: zgui_text::TextDirection::LeftToRight,
            start: CssPx(0.0),
            clusters: &clusters,
        });
    }

    fn strut(&mut self, style: &TextStyle) -> StrutMetrics {
        let ascent = CssPx(style.size.0 * ASCENT_RATIO);
        let descent = CssPx(style.size.0 * DESCENT_RATIO);
        StrutMetrics {
            font_ascent: ascent,
            font_descent: descent,
            line_height: style
                .line_height
                .resolve(style.size, CssPx(ascent.0 + descent.0)),
            x_height: CssPx(style.size.0 * 0.5),
            font_size: style.size,
        }
    }
}

/// The style used when a paragraph holds no text runs at all.
static FALLBACK: std::sync::LazyLock<TextStyle> = std::sync::LazyLock::new(TextStyle::initial);

/// One thing on a line, in logical order: a character's cluster or an inline box.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Item {
    /// An index into the clusters.
    Cluster(usize),
    /// An index into the paragraph's boxes.
    Box(usize),
}

/// The clusters and the boxes in the order a line holds them. A box sits before the character at
/// its offset, after every character and box before it; boxes at one offset keep their order.
fn items(clusters: &[Cluster], boxes: &[InlineBoxGeometry]) -> Vec<Item> {
    let mut order: Vec<usize> = (0..boxes.len()).collect();
    order.sort_by_key(|&index| boxes[index].offset);
    let mut out = Vec::with_capacity(clusters.len() + boxes.len());
    let mut next = 0;
    for (index, cluster) in clusters.iter().enumerate() {
        while next < order.len() && boxes[order[next]].offset <= cluster.offset {
            out.push(Item::Box(order[next]));
            next += 1;
        }
        out.push(Item::Cluster(index));
    }
    out.extend(order[next..].iter().map(|&index| Item::Box(index)));
    out
}

/// The widest run between two break opportunities, which is the narrowest the paragraph can be: a
/// word, or an atomic inline, which a line may break either side of. An edge of an inline box
/// widens the word it sits in.
fn longest_word(clusters: &[Cluster], boxes: &[InlineBoxGeometry]) -> CssPx {
    let mut widest: f32 = 0.0;
    let mut word: f32 = 0.0;
    for item in items(clusters, boxes) {
        match item {
            Item::Box(index) if boxes[index].glued => word += boxes[index].width.0,
            Item::Box(index) => {
                widest = widest.max(word).max(boxes[index].width.0);
                word = 0.0;
            }
            Item::Cluster(index) if clusters[index].breakable => {
                widest = widest.max(word);
                word = 0.0;
            }
            Item::Cluster(index) => word += clusters[index].advance.0,
        }
    }
    CssPx(widest.max(word))
}

/// Greedy line breaking: take a break at the last opportunity that still fits, and overflow the
/// line where there is none rather than split a word.
///
/// The opportunities are the engine's: after a space, and before and after an atomic inline, which
/// CSS Text 3 §5.1 treats like an ideographic character. An edge of a nested inline box is glued:
/// a start edge goes with what follows it and an end edge with what precedes it, and one of no
/// width never breaks a line. A space hangs at the end of the line it ends (CSS Text 3 §4.1.2), so
/// a wrapped line starts at its first word.
///
/// Returns each line's clusters as a range, and the boxes on it with the advance before each.
fn break_into_lines(clusters: &[Cluster], request: &BreakRequest<'_>) -> Lines {
    let boxes = request.boxes;
    let items = items(clusters, boxes);
    let wrapping = request
        .runs
        .first()
        .is_none_or(|run| run.style.wrap_mode == WrapMode::Wrap);
    let limit = request.max_advance.filter(|_| wrapping);
    let width = |item: Item| match item {
        Item::Cluster(index) => clusters[index].advance.0,
        Item::Box(index) => boxes[index].width.0,
    };
    let atomic = |at: usize| matches!(items[at], Item::Box(index) if !boxes[index].glued);
    let edge = |at: usize, opening: bool| matches!(items[at], Item::Box(index) if boxes[index].glued && boxes[index].opens == opening);
    let space = |at: usize| matches!(items[at], Item::Cluster(index) if clusters[index].breakable);
    let opportunity_before = |at: usize| {
        if at == 0 || edge(at - 1, true) || edge(at, false) {
            return false;
        }
        let mut left = at - 1;
        while edge(left, false) {
            if left == 0 {
                return false;
            }
            left -= 1;
        }
        let mut right = at;
        while right < items.len() && edge(right, true) {
            right += 1;
        }
        space(left) || atomic(left) || (right < items.len() && atomic(right))
    };

    let mut ranges = Vec::new();
    let mut start = 0;
    let mut advance = request.indent().0;
    let mut last_opportunity = None;
    // The advance of the spaces that end the line so far, which hang.
    let mut hung = 0.0;
    if let Some(limit) = limit {
        for (at, &item) in items.iter().enumerate() {
            if at > start && opportunity_before(at) {
                last_opportunity = Some(at);
            }
            let glued = matches!(item, Item::Box(index) if boxes[index].glued);
            let measured = if glued { advance - hung } else { advance };
            let fits =
                space(at) || (glued && width(item) == 0.0) || measured + width(item) <= limit.0;
            if space(at) {
                hung += width(item);
            } else if !glued {
                hung = 0.0;
            }
            if let Some(split) = last_opportunity.filter(|_| !fits && at > start) {
                ranges.push((start, split));
                start = split;
                advance = items[start..=at].iter().map(|&held| width(held)).sum();
                hung = 0.0;
                last_opportunity = None;
            } else {
                advance += width(item);
            }
        }
    }
    ranges.push((start, items.len()));

    // The clusters before each item, which turns an item range into a cluster range.
    let mut before = Vec::with_capacity(items.len() + 1);
    let mut count = 0;
    for item in &items {
        before.push(count);
        if matches!(item, Item::Cluster(_)) {
            count += 1;
        }
    }
    before.push(count);
    let mut lines = Vec::with_capacity(ranges.len());
    let mut placed = Vec::with_capacity(ranges.len());
    for (start, end) in ranges {
        lines.push((before[start], before[end]));
        let mut pen = 0.0;
        let mut on_line = Vec::new();
        for &item in &items[start..end] {
            if let Item::Box(index) = item {
                on_line.push((index, pen));
            }
            pen += width(item);
        }
        placed.push(on_line);
    }
    (lines, placed)
}

/// Each line's clusters as a half-open range, and the boxes on each line with the advance before
/// each box on it.
type Lines = (Vec<(usize, usize)>, Vec<Vec<(usize, f32)>>);

/// Builds the geometry the caller reads, from the line ranges the last break produced.
fn assemble(shaped: &ShapedParagraph<MonoLayout>, request: &BreakRequest<'_>) -> BrokenParagraph {
    let strut = shaped.strut();
    let clusters = &shaped.engine.clusters;
    let mut lines = Vec::new();
    let mut boxes: SmallVec<[InlineBoxPlacement; 2]> = SmallVec::new();
    let mut top = CssPx::ZERO;
    let mut widest: f32 = 0.0;

    for (index, (start, end)) in shaped.engine.lines.iter().copied().enumerate() {
        let on_line: Vec<(&InlineBoxGeometry, f32)> = shaped.engine.placed[index]
            .iter()
            .map(|&(at, before)| (&shaped.boxes()[at], before))
            .collect();

        let ascent = on_line
            .iter()
            .fold(strut.ascent(), |tallest, (geometry, _)| {
                CssPx(tallest.0.max(geometry.shaper_height().0))
            });
        let descent = on_line
            .iter()
            .fold(strut.descent(), |deepest, (geometry, _)| {
                CssPx(deepest.0.max(geometry.below_baseline().0))
            });
        let text_advance: f32 = clusters[start..end].iter().map(|c| c.advance.0).sum();
        let box_advance: f32 = on_line.iter().map(|(geometry, _)| geometry.width.0).sum();
        let width = text_advance + box_advance;
        let indent = if index == 0 { request.indent().0 } else { 0.0 };
        // The spaces that end the line hang: they count in its width, as the engine counts them,
        // and alignment places the line without them, as the engine does.
        let spaces: f32 = clusters[start..end]
            .iter()
            .rev()
            .take_while(|cluster| cluster.breakable)
            .map(|cluster| cluster.advance.0)
            .sum();
        let hanging = if on_line.iter().any(|(geometry, before)| {
            !geometry.glued && *before + geometry.width.0 > width - spaces
        }) {
            0.0
        } else {
            spaces
        };
        let align = align_offset(request, CssPx(width - hanging + indent)).0;
        let offset = align + indent;

        let baseline = CssPx(top.0 + ascent.0);
        for (geometry, before) in on_line {
            boxes.push(InlineBoxPlacement {
                id: geometry.id,
                origin: Point::new(
                    CssPx(offset + before),
                    CssPx(baseline.0 - geometry.shaper_height().0),
                ),
                line: index,
            });
        }

        widest = widest.max(width + indent);
        lines.push(LineGeometry {
            text: clusters.get(start).map_or(0, |c| c.offset)
                ..clusters.get(end).map_or(shaped.text().len(), |c| c.offset),
            top,
            baseline,
            height: CssPx(ascent.0 + descent.0),
            width: CssPx(width),
            offset: CssPx(offset),
            align: CssPx(align),
        });
        top = CssPx(top.0 + ascent.0 + descent.0);
    }

    BrokenParagraph {
        geometry: std::sync::Arc::new(TextGeometry {
            size: Size::<CssPx, Css>::new(CssPx(widest), top),
            lines,
            is_rtl: false,
        }),
        boxes,
    }
}

/// How far one line is pushed in by alignment.
fn align_offset(request: &BreakRequest<'_>, width: CssPx) -> CssPx {
    let Some(limit) = request.max_advance else {
        return CssPx::ZERO;
    };
    let free = (limit.0 - width.0).max(0.0);
    match request.paragraph.align {
        TextAlign::Center => CssPx(free / 2.0),
        TextAlign::End | TextAlign::Right => CssPx(free),
        _ => CssPx::ZERO,
    }
}

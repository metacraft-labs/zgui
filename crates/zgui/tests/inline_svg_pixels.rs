//! An inline SVG written as child elements, painted by a style sheet's SVG paint rule and drawn
//! again after each change, read back as pixels from a real device.
//!
//! The document is CodeTracer's Call Trace guide line: `<svg viewBox="0 0 10 10"><line x1="0"
//! y1="5" x2="10" y2="5" stroke-width="2"/></svg>` in a 40 px box, with its colour from
//! `.calltrace-view line { stroke: … }`. SVG 2 makes `stroke` a CSS property (§13) and a
//! presentation attribute a declaration of specificity zero (§6.6). Headless Chromium
//! 147.0.7727.137 computes `stroke: rgb(255, 0, 0)` for the line and draws it as an 8 px band
//! through the middle of the box; moved to `y="1"` it is a band at the top.
//!
//! The pixels are what is asserted, not the display list: after a few changes a drawing may be
//! composited through a cached layer covering its whole box, so a rectangle in the list says
//! nothing about where the line is.

use std::sync::{Arc, Mutex};

use zgui::platform::{Surface, SurfaceEvent};
use zgui::prelude::*;
use zgui::render::{RenderTarget, Renderer};
use zgui::view::{AttrName, ClassName, Dom, ElementName};
use zgui_platform_headless::Harness;
use zgui_render_wgpu::{Builder, Pixels, WgpuRenderer, wgpu};

const SHEET: &str = "root { display: block; width: 100px; height: 60px; background-color: #ffffff }
                     column { display: block }
                     vector { display: block; width: 40px; height: 40px }
                     .calltrace-view line { stroke: rgb(255, 0, 0) }";

/// The real renderer, keeping the last frame it presented.
struct Recording {
    /// The renderer.
    renderer: WgpuRenderer,
    /// The last frame, read back.
    last: Arc<Mutex<Option<Pixels>>>,
}

impl Renderer for Recording {
    fn capabilities(&self) -> zgui::render::RenderCapabilities {
        self.renderer.capabilities()
    }

    fn configure(&mut self, target: RenderTarget) {
        Renderer::configure(&mut self.renderer, target);
    }

    fn target(&self) -> Option<RenderTarget> {
        self.renderer.target()
    }

    fn draw(
        &mut self,
        scene: &zgui::scene::Scene,
        damage: &zgui::bits::DamageSet,
    ) -> zgui::render::FrameOutcome {
        let outcome = self.renderer.draw(scene, damage);
        let pixels = self
            .renderer
            .read_presented()
            .expect("a texture target can be read back");
        *self.last.lock().unwrap_or_else(|held| held.into_inner()) = Some(pixels);
        outcome
    }

    fn register_external(
        &mut self,
        texture: zgui::render::ExternalTexture,
    ) -> zgui::render::TextureHandle {
        self.renderer.register_external(texture)
    }

    fn release_external(&mut self, handle: zgui::render::TextureHandle) {
        self.renderer.release_external(handle);
    }

    fn memory(&self) -> zgui::render::MemoryReport {
        self.renderer.memory()
    }

    fn texture_sink(&mut self) -> &mut dyn zgui::atlas::TextureSink {
        self.renderer.texture_sink()
    }
}

/// Returns `true` where this machine has a device the test can draw on.
fn available() -> bool {
    let target = RenderTarget::new(zgui::geom::Size::new(8, 8), zgui::geom::Scale::new(1.0));
    match Builder::new().offscreen(target, wgpu::TextureFormat::Rgba8Unorm, false) {
        Ok(_) => true,
        Err(failure) => {
            eprintln!("skipped: no usable graphics device ({failure})");
            false
        }
    }
}

/// The colour at `(x, y)` of the last frame.
fn at(last: &Mutex<Option<Pixels>>, x: i32, y: i32) -> [u8; 3] {
    let held = last.lock().unwrap_or_else(|held| held.into_inner());
    let rgba = held.as_ref().expect("a frame was drawn").rgba(x, y);
    [rgba[0], rgba[1], rgba[2]]
}

/// Whether `colour` is within a few steps of `expected`.
fn is(colour: [u8; 3], expected: [u8; 3]) -> bool {
    colour
        .iter()
        .zip(expected)
        .all(|(channel, want)| channel.abs_diff(want) <= 8)
}

const RED: [u8; 3] = [255, 0, 0];
const BLUE: [u8; 3] = [0, 0, 255];
const WHITE: [u8; 3] = [255, 255, 255];

#[test]
fn a_rule_strokes_a_line_part_and_every_change_draws_it_where_it_now_is() {
    if !available() {
        return;
    }
    let last: Arc<Mutex<Option<Pixels>>> = Arc::default();
    let into = Arc::clone(&last);
    let handler = app()
        .with_title("inline svg")
        .with_size(100.0, 60.0)
        .with_stylesheet(SHEET)
        .with_renderer(Box::new(
            move |_surface: &Arc<dyn Surface>, target: RenderTarget| {
                let mut renderer = Builder::new()
                    .offscreen(target, wgpu::TextureFormat::Rgba8Unorm, false)
                    .map_err(zgui::runtime::AppError::GpuUnavailable)?;
                zgui_render_vector_vello::attach(&mut renderer, target.size);
                Ok(Box::new(Recording {
                    renderer,
                    last: Arc::clone(&into),
                }) as Box<dyn Renderer>)
            },
        ))
        .into_handler(|| view! { column(class = "root") {} })
        .expect("the reactive runtime installs")
        .into_runtime();
    let mut harness = Harness::new(handler);
    harness.deliver_to_first(SurfaceEvent::ScaleFactorChanged {
        scale_factor: 1.0,
        size: zgui::geom::Size::new(zgui::geom::DevicePx(100.0), zgui::geom::DevicePx(60.0)),
    });
    harness.settle(16);

    let dom = std::rc::Rc::clone(harness.app().windows()[0].dom());
    let root = dom.root_node();
    let view = dom.create_element(ElementName::new("column"));
    dom.set_classes(view, &[ClassName::new("calltrace-view")]);
    let vector = dom.create_element(ElementName::new("vector"));
    dom.set_attribute(vector, AttrName::new("viewBox"), Some("0 0 10 10"));
    let line = dom.create_element(ElementName::new("line"));
    for (name, value) in [
        ("x1", "0"),
        ("y1", "5"),
        ("x2", "10"),
        ("y2", "5"),
        ("stroke-width", "2"),
    ] {
        dom.set_attribute(line, AttrName::new(name), Some(value));
    }
    dom.insert(vector, line, None);
    dom.insert(view, vector, None);
    dom.insert(root, view, None);
    harness.settle(16);
    assert!(
        is(at(&last, 20, 20), RED),
        "the rule strokes the line: {:?}",
        at(&last, 20, 20)
    );
    assert!(is(at(&last, 20, 4), WHITE), "{:?}", at(&last, 20, 4));

    dom.set_classes(view, &[]);
    harness.settle(16);
    assert!(
        is(at(&last, 20, 20), WHITE),
        "out of the rule's reach the line has no stroke: {:?}",
        at(&last, 20, 20)
    );

    dom.set_attribute(line, AttrName::new("stroke"), Some("blue"));
    harness.settle(16);
    assert!(
        is(at(&last, 20, 20), BLUE),
        "the presentation attribute strokes it: {:?}",
        at(&last, 20, 20)
    );

    for (name, value) in [("y1", "1"), ("y2", "1")] {
        dom.set_attribute(line, AttrName::new(name), Some(value));
    }
    harness.settle(16);
    assert!(
        is(at(&last, 20, 4), BLUE),
        "the moved line is at the top: {:?}",
        at(&last, 20, 4)
    );
    assert!(
        is(at(&last, 20, 20), WHITE),
        "and gone from the middle: {:?}",
        at(&last, 20, 20)
    );

    dom.detach(line);
    harness.settle(16);
    assert!(
        is(at(&last, 20, 4), WHITE),
        "a drawing with no parts draws nothing: {:?}",
        at(&last, 20, 4)
    );
}

//! Registration, resolution, and the mode that makes a rendering reproducible.

mod support;

use std::sync::Arc;

use zgui_geom::CssPx;
use zgui_interned::Ident;
use zgui_text::{FaceId, FaceQuery, FontSource};
use zgui_text_parley::{ColorSupport, Enumeration, FontSystem, FontSystemOptions};
use zgui_text_style::{
    FamilyName, FontFamilyList, FontSlant, GenericFamily, LineHeight, TextStyle,
};

/// A style asking for one named family and nothing else.
fn asking_for(family: &str) -> TextStyle {
    TextStyle {
        family: FontFamilyList::from_iter([FamilyName::Named(Ident::new(family))]),
        line_height: LineHeight::Normal,
        ..TextStyle::initial()
    }
}

/// With enumeration off, nothing resolves until something is registered.
///
/// This is the property every reference image and every measured advance rests on: what the
/// machine happens to have installed cannot reach the collection at all, so the same registrations
/// produce the same answers anywhere.
#[test]
fn nothing_resolves_before_registration() {
    let fonts = FontSystem::new(FontSystemOptions::registered_only());
    let style = TextStyle::initial();
    assert_eq!(fonts.resolve(&FaceQuery::of(&style)), None);

    // A family the running machine almost certainly has installed is equally invisible.
    let installed = asking_for("DejaVu Sans");
    assert_eq!(fonts.resolve(&FaceQuery::of(&installed)), None);

    fonts
        .register(support::face("NotoSans-Regular.ttf"), None)
        .expect("registers");
    assert!(fonts.resolve(&FaceQuery::of(&style)).is_some());
    assert_eq!(
        fonts.resolve(&FaceQuery::of(&installed)),
        None,
        "and registering one family does not conjure another"
    );
}

/// A registered family fills every generic role nothing is bound to.
///
/// A collection with no system behind it starts with no generic bindings, so `font-family: serif`
/// — which is what an unstyled document resolves to — would find nothing and every font-relative
/// unit in the document would take its fallback branch.
#[test]
fn registration_binds_the_empty_generic_roles() {
    let fonts = FontSystem::new(FontSystemOptions::registered_only());
    assert_eq!(fonts.generic_family(GenericFamily::SansSerif), None);

    fonts
        .register(support::face("NotoSans-Regular.ttf"), None)
        .expect("registers");
    assert_eq!(
        fonts.generic_family(GenericFamily::SansSerif),
        Some(Ident::new(support::LATIN))
    );
    assert_eq!(
        fonts.generic_family(GenericFamily::Serif),
        Some(Ident::new(support::LATIN)),
        "every empty role, not only the obvious one"
    );

    // A second family does not displace the first.
    fonts
        .register(support::face("NotoSansArabic-Regular.ttf"), None)
        .expect("registers");
    assert_eq!(
        fonts.generic_family(GenericFamily::SansSerif),
        Some(Ident::new(support::LATIN))
    );
}

/// A face can be registered under a name of the caller's choosing, which `@font-face` needs.
#[test]
fn a_face_can_be_registered_under_another_name() {
    let fonts = FontSystem::new(FontSystemOptions::registered_only());
    fonts
        .register(
            support::face("NotoSans-Regular.ttf"),
            Some(Ident::new("Brand")),
        )
        .expect("registers");

    let branded = asking_for("Brand");
    let face = fonts
        .resolve(&FaceQuery::of(&branded))
        .expect("the family answers to the name it was given");
    let record = fonts.face(face).expect("the handle describes a face");
    assert_eq!(record.family, Ident::new("Brand"));
    assert_eq!(record.weight, 400.0);
    assert_eq!(record.slant, FontSlant::Upright);
    assert!(!record.has_color);
}

/// Bytes that are not a font are refused rather than registered as an empty family.
#[test]
fn unreadable_bytes_are_refused() {
    let fonts = FontSystem::new(FontSystemOptions::registered_only());
    let rubbish: Arc<dyn AsRef<[u8]> + Send + Sync> = Arc::new(vec![0u8; 64]);
    assert!(fonts.register(rubbish, None).is_err());
    let empty: Arc<dyn AsRef<[u8]> + Send + Sync> = Arc::new(Vec::new());
    assert!(fonts.register(empty, None).is_err());
}

/// Fallback is per character: an Arabic word finds the Arabic face even when the run asks for the
/// Latin one.
#[test]
fn fallback_is_per_character() {
    let fonts = support::fonts();
    let latin_only = asking_for(support::LATIN);
    let query = FaceQuery::of(&latin_only);

    let for_latin = fonts
        .resolve_for(&query, 'a')
        .expect("the Latin face draws Latin");
    let for_arabic = fonts
        .resolve_for(&query, 'م')
        .expect("something in the collection draws Arabic");
    assert_ne!(
        for_latin, for_arabic,
        "a run of Latin with one Arabic word in it resolves to two faces"
    );
    assert_eq!(
        fonts.face(for_arabic).expect("described").family,
        Ident::new(support::ARABIC)
    );
}

/// The colour probe reads the face's tables rather than its name.
#[test]
fn colour_support_is_probed_from_the_tables() {
    let text = support::face("NotoSans-Regular.ttf");
    let colour = support::face("NotoZnamennyMusicalNotation-Regular.ttf");
    assert_eq!(
        ColorSupport::probe((*text).as_ref(), 0),
        ColorSupport::NONE,
        "an ordinary text face carries no colour glyphs"
    );
    let support = ColorSupport::probe((*colour).as_ref(), 0);
    assert!(
        support.outlines,
        "the shipped colour face carries layered colour outlines"
    );
    assert!(support.any());

    let fonts = FontSystem::new(FontSystemOptions::registered_only());
    fonts.register(colour, None).expect("registers");
    let style = asking_for(support::COLOR);
    let face = fonts.resolve(&FaceQuery::of(&style)).expect("resolves");
    assert!(
        fonts.face(face).expect("described").has_color,
        "and the record says so, which is what decides the rasterisation path"
    );
}

/// A face registered after a shaper was built is visible to it, because the collection is shared.
#[test]
fn a_face_registered_later_reaches_the_shaper() {
    use zgui_text::ParagraphShaper;
    use zgui_text_parley::Shaper;

    let fonts = Arc::new(FontSystem::new(FontSystemOptions::registered_only()));
    let mut shaper = Shaper::new(fonts.clone());
    let style = asking_for(support::LATIN);
    let before = shaper.strut(&style);
    assert_eq!(before.font_ascent, CssPx(0.0), "no face yet");

    fonts
        .register(support::face("NotoSans-Regular.ttf"), None)
        .expect("registers");
    shaper.forget_measurements();
    let after = shaper.strut(&style);
    assert!(
        after.font_ascent.0 > 0.0,
        "the shaper's view of the collection must include what was registered after it was built"
    );
}

/// A face unregistered after a shaper drew with it is not drawn with again.
///
/// The collection's query keeps the faces it loaded from one paragraph to the next, so this is
/// what pins that a change to the collection drops them: the family stays bound to `sans-serif`,
/// and only the face is gone.
#[test]
fn a_face_unregistered_after_shaping_is_not_drawn_with_again() {
    use zgui_scene::PaintSlot;
    use zgui_text::{ParagraphContent, ParagraphShaper, StyledRun, TextMap};
    use zgui_text_parley::Shaper;
    use zgui_text_style::ParagraphStyle;

    let fonts = Arc::new(FontSystem::new(FontSystemOptions::registered_only()));
    fonts
        .register(support::face("NotoSans-Regular.ttf"), None)
        .expect("registers");
    let mut shaper = Shaper::new(fonts.clone());
    let style = Arc::new(TextStyle {
        family: FontFamilyList::from_iter([FamilyName::Generic(GenericFamily::SansSerif)]),
        ..TextStyle::initial()
    });
    let paragraph = ParagraphStyle::initial();
    let glyphs = |shaper: &mut Shaper| {
        let text = "-0.25";
        let mut map = TextMap::new();
        map.push(0..text.len(), 0, 0);
        let runs = [StyledRun {
            text: 0..text.len(),
            style: Arc::clone(&style),
            brush: PaintSlot(0),
        }];
        let content = ParagraphContent {
            text,
            map: &map,
            runs: &runs,
            boxes: &[],
            paragraph: &paragraph,
            scale: 1.0,
        };
        let mut shaped = shaper.shape(&content);
        let _ = shaper.break_lines(&mut shaped, &zgui_text::BreakRequest::new(&content, None));
        let mut count = 0;
        shaper.visit_line(&shaped, 0, &mut |run| count += run.glyphs.len());
        count
    };

    assert!(glyphs(&mut shaper) > 0, "the text is drawn from the face");
    fonts.unregister(Ident::new(support::LATIN));
    assert_eq!(
        glyphs(&mut shaper),
        0,
        "the query must not keep drawing with a face the collection no longer holds"
    );
}

/// The two constructors select the two modes, and they disagree about reading the machine.
///
/// This is the plumbing half of the choice and it is the only half that can be asserted from a
/// test at all: what [`Enumeration::System`] finds is whatever the running machine has installed,
/// so a test that asserted it found anything would be asserting a property of the machine. What is
/// ours, and what this pins, is that the constructor a caller names decides the flag the
/// collection is built with — a `with_system_fonts` that silently produced a registered-only
/// collection would leave every application with no fonts and no test anywhere would notice.
#[test]
fn the_constructors_select_the_two_enumeration_modes() {
    assert_eq!(
        FontSystemOptions::registered_only().enumeration,
        Enumeration::Registered
    );
    assert_eq!(
        FontSystemOptions::with_system_fonts().enumeration,
        Enumeration::System
    );

    assert!(
        !FontSystemOptions::registered_only()
            .enumeration
            .reads_the_system()
    );
    assert!(
        FontSystemOptions::with_system_fonts()
            .enumeration
            .reads_the_system()
    );

    // The default is the reproducible mode, so a caller who names nothing gets no machine in the
    // answer. Everything else in this file depends on that and would otherwise pass by luck.
    assert_eq!(
        FontSystemOptions::default(),
        FontSystemOptions::registered_only()
    );
}

/// The faces of the runs a one-line paragraph of `text` in `style` is drawn with, in order.
fn drawn_faces(fonts: &Arc<FontSystem>, style: &TextStyle, text: &str) -> Vec<FaceId> {
    use zgui_scene::PaintSlot;
    use zgui_text::{BreakRequest, ParagraphContent, ParagraphShaper, StyledRun, TextMap};
    use zgui_text_parley::Shaper;
    use zgui_text_style::ParagraphStyle;

    let mut shaper = Shaper::new(fonts.clone());
    let paragraph = ParagraphStyle::initial();
    let mut map = TextMap::new();
    map.push(0..text.len(), 0, 0);
    let runs = [StyledRun {
        text: 0..text.len(),
        style: Arc::new(style.clone()),
        brush: PaintSlot(0),
    }];
    let content = ParagraphContent {
        text,
        map: &map,
        runs: &runs,
        boxes: &[],
        paragraph: &paragraph,
        scale: 1.0,
    };
    let mut shaped = shaper.shape(&content);
    let _ = shaper.break_lines(&mut shaped, &BreakRequest::new(&content, None));
    let mut faces = Vec::new();
    shaper.visit_line(&shaped, 0, &mut |run| {
        if !run.glyphs.is_empty() {
            faces.push(run.face);
        }
    });
    faces
}

/// The faces of [`with_an_emoji_family`]: the Latin text face and the Arabic face bound to
/// `emoji`.
struct EmojiFixture {
    fonts: Arc<FontSystem>,
    latin: FaceId,
    emoji: FaceId,
}

/// A font system where the Latin face is the text fallback and the Arabic face, which draws the
/// digits and no Latin letters, is bound to the `emoji` generic family.
///
/// This is the arrangement of a Linux host with a colour emoji face installed: its fontconfig
/// binds `emoji` to that face, and the face also has glyphs for the digits, `#` and `*`.
fn with_an_emoji_family() -> EmojiFixture {
    let fonts = Arc::new(FontSystem::new(FontSystemOptions::registered_only()));
    fonts
        .register(support::face("NotoSans-Regular.ttf"), None)
        .expect("the Latin face registers");
    fonts
        .register(support::face("NotoSansArabic-Regular.ttf"), None)
        .expect("the Arabic face registers");
    // Resolving each family by name gives the handles a shaped run reports for its faces.
    let latin = fonts
        .resolve(&FaceQuery::of(&asking_for(support::LATIN)))
        .expect("the Latin face resolves");
    let emoji = fonts
        .resolve(&FaceQuery::of(&asking_for(support::ARABIC)))
        .expect("the Arabic face resolves");
    // The context shares the system's collection, so the bindings reach every later query.
    let mut context = fonts.font_context();
    let collection = &mut context.collection;
    let latin_family = collection.family_id(support::LATIN).expect("registered");
    let emoji_family = collection.family_id(support::ARABIC).expect("registered");
    collection.set_generic_families(
        fontique::GenericFamily::Emoji,
        std::iter::once(emoji_family),
    );
    for script in [*b"Latn", *b"Zyyy"] {
        collection.set_fallbacks(
            fontique::FallbackKey::new(fontique::Script::from_bytes(script), None),
            std::iter::once(latin_family),
        );
    }
    EmojiFixture {
        fonts,
        latin,
        emoji,
    }
}

/// A plain digit in a family nobody provides is drawn in the face its letters fall back to.
///
/// The digits, `#` and `*` have the Unicode `Emoji` property, but their default presentation is
/// text (UTS #51, <https://www.unicode.org/reports/tr51/#Presentation_Style>), and a browser
/// draws them as text. When the shaper selected their font as an emoji, a family list that
/// matched nothing drew the digits in the face bound to `emoji`, and `ch`, measured in the text
/// fallback face, was not the width of a zero on the line.
#[test]
fn a_plain_digit_is_drawn_in_the_text_fallback_face() {
    let EmojiFixture {
        fonts,
        latin,
        emoji: _,
    } = with_an_emoji_family();
    let unavailable = asking_for("NoSuchFace");

    assert_eq!(
        fonts.resolve_for(&FaceQuery::of(&unavailable), '0'),
        Some(latin),
        "`ch` is measured in the text fallback face"
    );
    for text in ["nn00", "0000", "#1*", "n1\u{FE0E}"] {
        assert_eq!(
            drawn_faces(&fonts, &unavailable, text),
            vec![latin],
            "{text:?} is drawn in one run, in the face `ch` is measured in"
        );
    }
}

/// A digit followed by VS16 asks for emoji presentation, and it is drawn in the `emoji` family.
///
/// This is the control for the case above: the same digit selects the emoji face when the text
/// asks for it.
#[test]
fn a_digit_with_an_emoji_variation_selector_is_drawn_as_an_emoji() {
    let EmojiFixture {
        fonts,
        latin,
        emoji,
    } = with_an_emoji_family();
    let unavailable = asking_for("NoSuchFace");
    assert_eq!(
        drawn_faces(&fonts, &unavailable, "n1\u{FE0F}"),
        vec![latin, emoji],
        "the letter as text, the digit and its selector as an emoji"
    );
}

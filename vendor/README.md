# Vendored crates

## fontique 0.11.1 (crates.io)

The font collection under parley, patched in through `[patch.crates-io]` so that parley resolves
against the same copy. Without the examples. Every local change is marked `ZGUI-PATCH:` in the
source. The source of 0.11.1 is the same as that of 0.11.0 (upstream commit 033e0b0); only its
manifest differs, and it takes read-fonts 0.41.

### Published crates

`[patch.crates-io]` applies only to a build of this workspace. An application that depends on
zgui from crates.io builds against the released fontique: it gets the same fonts and resolves them
more slowly. It can use this copy with the same patch, because cargo finds a package anywhere in a
git repository:

```toml
[patch.crates-io]
fontique = { git = "https://github.com/zortax/zgui", tag = "v0.1.0" }
```

### Query state kept across queries (`collection/query.rs`)

Upstream clears a collection's query state when a query starts and again when it ends, and parley
starts one query per paragraph. For a generic family such as `sans-serif`, which a system
collection resolves to some two hundred families, every paragraph then rebuilt that list, and
every emoji rebuilt it again with the emoji families appended. Upstream parley also selects the
font of every digit as an emoji (see "Emoji presentation" under parley below). The state now
outlives the query:

- the current family list and the last three are kept with the families and faces they loaded,
  and a `set_families` call that repeats one of them reuses it;
- the fallback list is rebuilt only when its script and locale change;
- loaded faces are dropped in `matches_with` when the attributes changed since they were matched;
- a query that sets no families or fallbacks still matches none.

`Collection` counts a generation, raised by every mutating method and by a sync that copies a
shared clone's changes; a query that finds the state built against another generation clears it.
`crates/zgui-text-parley/tests/fonts.rs`
(`a_face_unregistered_after_shaping_is_not_drawn_with_again`) pins the invalidation.

### System font cache (`backend/fontconfig.rs`, `backend/fontconfig_cache.rs`, `system_cache.rs`)

On Linux, a system collection spent about 27 ms of a cold start in fontconfig: it loaded the
configuration and sorted all installed faces once for each of the eight generic families. Each
family a document named then cost one more sort of all faces (about 1.5 ms each). The backend now
keeps the results in a file:

- the file holds the family names, the generic family lists, and each family and fallback that a
  process resolved (a record is appended when a process resolves a new one);
- a process that finds the file valid builds the collection from it and loads fontconfig only for
  a question the file cannot answer;
- the file is valid while every font directory and configuration file that fontconfig reported (and
  the directories that hold the configuration files) has the same identity, size and modification
  time, and while the fontconfig version and the environment variables that fontconfig reads are
  the same; a font install or removal changes its directory, so the next process writes a new file;
- a stamp that changed after the scan started, or less than two seconds before it, can hold a
  change the scan did not see, so no file is written then;
- the file is written again only when a stamp changes, so processes that run at the same time can
  append the same record twice;
- `ZGUI_FONT_CACHE=off` disables the file, `ZGUI_FONT_CACHE=<absolute dir>` moves it, and the
  default is `$XDG_CACHE_HOME/zgui` or `$HOME/.cache/zgui`.

`fontique::system_cache_counts` reports hits, misses, writes and configuration loads.
`crates/zgui-text-parley/tests/font_cache.rs` compares names, generic lists, families and fallbacks
with the cache off, on a miss and on a hit, and pins the invalidation on install and removal.

### Script samples (`script.rs`)

The sample table builds each `Script` with `Script::from_bytes`. Upstream calls
`from_str_unchecked`, which parlance 0.1.1 deprecates, and every build that compiles this copy as a
path dependency printed 161 warnings.

### Synthetic bold only for a bold request (`font.rs`)

`FontInfo::synthesis` emboldened a face whenever the requested weight was heavier than the face
and it had no weight axis, so `font-weight: 500` on a family with only regular and bold faces (the
matcher rightly picks regular) was drawn thickened. Browsers synthesise bold only for a request of
600 or more met by a face lighter than 600; the patch does the same.
`crates/zgui-text-parley/tests/line.rs` (`a_medium_request_on_a_regular_face_is_not_emboldened`)
pins it.

### The Nix store's top directory is not stamped (`backend/fontconfig_cache.rs`)

The cache stamps the directory of every configuration file it loaded, so that a file added beside
them invalidates it. A configuration file directly in the Nix store (`FONTCONFIG_FILE` in a Nix
shell) made it stamp the store's top directory, whose modification time moves with every build on
the machine: on a busy machine the stamp was younger than the settle margin at almost every scan,
the file was refused as unsettled, and the cache was never written
(`a_cached_collection_resolves_what_fontconfig_resolves` failed or passed by the second). A file in
the store is immutable and nothing is ever added beside it, so the store's top directory is not
stamped. `a_configuration_file_in_the_nix_store_does_not_stamp_the_store` pins it.

## parley 0.11.1 (crates.io)

The line breaker, patched in through `[patch.crates-io]` beside fontique. Without the crate's
`Cargo.toml.orig` and lock file. Every local change is marked `ZGUI-PATCH:` in the source.

### Glued inline boxes (`inline_box.rs`, `layout/line_break.rs`, `layout/data.rs`)

Upstream treats every inline box as a line break opportunity: a line may break before a box that
does not fit, and always after one. That is CSS for an atomic inline (CSS Text 3 §5.1). zgui also
hands the margin, border and padding at each edge of a nested inline box to the breaker as a box
of that width, and an element boundary inside a word is no opportunity: `word<b>word</b>word` in a
narrow block broke into three lines where Chromium keeps one.

`InlineBox` has a `glued` field. A glued box offers no opportunity of its own; one that does not fit
takes the last opportunity before it, or the last emergency one, or overflows the line, as a
cluster of text does. In the content widths it widens the word it sits in instead of ending it.
`zgui-text-parley`'s `reach` models a glued box the same way when it keeps a pass's lines, and its
`rebreak` property test draws glued boxes. `crates/zgui-text-parley/tests/atomic_wrap.rs` pins
the breaks against Chromium.

### Which side of a break an edge goes to (`inline_box.rs`, `layout/line_break.rs`)

`InlineBox` also has `opens`, for a glued box that is the start edge of its inline box. CSS Text 3
§5.1 puts a break between two pieces of content, and an edge belongs to the content it bounds, so:

- an opportunity at the cluster after a run of start edges is taken before the run, and a break
  before an atomic inline is taken before the start edges that open into it: `ab <span>word` broken
  at the space starts the next line with the span's padding, as Chromium does;
- an opportunity just before an end edge is taken after it, so the end edge stays with what it
  closes.

### An overflowing box keeps its line open (`layout/line_break.rs`)

Upstream ends the line at once after an inline box too wide for an empty line. The space after it
then started the next line, where CSS Text 3 §4.1.2 hangs it at the end of this one: `[24] [100]
[24]` put the last box 4px in. The line now stays open after such a box, with a break opportunity
there as after any box.

### A hanging space keeps the end edges after it (`layout/line_break.rs`)

Upstream ended the line at a space that overflowed it. The space hangs at the end of the line (CSS
Text 3 §4.1.2), and so should the end edges after it: the line now ends at the next content, and
more spaces and end edges join the hanging space. A glued box of no width never breaks a line,
and a line that holds nothing but start edges so far takes no opportunity at the next cluster, as
at the start of a line.

`zgui-text-parley`'s `reach` does not model the edge sides: a paragraph where a start edge leads
into a word or a box, or an end edge follows a box, breaks in the engine on each pass.
`crates/zgui-text-parley/tests/line_ends.rs` pins these against Chromium.

### Emoji presentation (`shape/mod.rs`)

Upstream selects the font of a cluster as an emoji, with the `emoji` generic family after the
cluster's own families, when one of its characters has the Unicode `Emoji` or
`Extended_Pictographic` property. `Emoji` also holds the digits, `#` and `*`, and characters such
as `©` and `™`, whose default presentation is text. On a host where `emoji` resolves to a colour
emoji face, a digit in a family list that matched nothing was drawn in that face, and `ch`, which
is measured in the text fallback face, was not the width of a zero on the line.

A cluster now selects its font as an emoji only when it has emoji presentation, as UTS #51
defines it (<https://www.unicode.org/reports/tr51/#Presentation_Style>): it holds an
`Emoji_Presentation` character with no VS15 after it, VS16 after an emoji character (this
includes a keycap sequence), or a ZWJ between an emoji character and an `Extended_Pictographic`
character. A regional indicator pair and an emoji modifier sequence hold `Emoji_Presentation`
characters. Browsers draw a plain digit as text too. The variation selector is still left out of
the font's coverage check as upstream does. `crates/zgui-text-parley/tests/fonts.rs`
(`a_plain_digit_is_drawn_in_the_text_fallback_face`,
`a_digit_with_an_emoji_variation_selector_is_drawn_as_an_emoji`) pins both sides.

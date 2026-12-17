# Bisim's GPUI Kit fork

This is GPUI Kit as Bisim (bisim.gg) uses it: upstream's `v0.11.0`, the
version Bisim's desktop app takes from crates.io, with a few patches on
branch `bisim`. The fork is public on GitHub at
[bisim-gg/gpui-kit](https://github.com/bisim-gg/gpui-kit) (`origin`, branch
`bisim`) and mirrored on Bisim's GitLab; upstream is
[longbridge/gpui-kit](https://github.com/longbridge/gpui-kit).

## Why it exists

Bisim's desktop app runs GPUI Kit on Bisim's GPUI fork (gpui-fast with
Persian and right-to-left support; its `docs/bisim.md` has the detail). That
fork owns direction: it mirrors layouts the way rtlcss mirrors a
stylesheet, gives each paragraph its own base direction (`dir="auto"`), and
maps carets and clicks through bidi text. GPUI Kit's own right-to-left model
would mirror a second time, so the app keeps GPUI Kit's direction
(`LayoutDirection::global`) left to right. Most of GPUI Kit then works as it
is. What does not, because GPUI Kit decides it itself, is patched here:

- the textarea shapes each visual row as a line of its own, so a row took
  its own base direction instead of its paragraph's;
- a row holding inline elements (a mention, an emoji) was laid out piece
  by piece left to right in the text's order, so a Persian sentence with a
  mention read backwards and lost the space beside it;
- a selection was one rectangle per row, wrong where a row mixes
  directions;
- Left and Right followed the application's direction, not the paragraph's;
- a scrollbar sat on the right whatever the interface's direction;
- tabs were widened as if a row ran left to right, so a Persian row with a
  tab drew its words over each other;
- an arrow key put the caret on the paragraph's side of a selection, and
  Home and End went to the ends of a wrapped paragraph, where Bisim's web
  composer (the browser) does otherwise;
- a Persian menu by the window's right edge opened its submenu on top of
  itself, and a submenu's row could not be drawn as the app draws its own
  rows.

Every change carries a `Bisim:` comment, so `git grep -n "Bisim:"` lists
them all.

## The patches

One commit each, plus tests and follow-ups: B's selected newline on the
left of a right-to-left paragraph, C's arrow keys test, and D in the Base
layer, the component layer and a clippy allowance.

| | Commit | Needs Bisim's GPUI fork |
|---|---|---|
| A | `input: Shape every row of a wrapped paragraph with its base direction` | yes |
| B | `input: Paint a selection in pieces where a row mixes directions`, `input: Put a selected newline on a right-to-left paragraph's left` | yes |
| C | `input: Mirror Left and Right by the caret's paragraph`, `input: Test arrow keys by the caret's paragraph` | no: could go upstream as it is |
| D | `scrollbar: Take a default placement from the theme`, `message_scroller: Take a scrollbar placement, and the theme's by default`, `input: Allow the scrollbar snapshot its placement argument` | no: could go upstream as it is |
| E | `input: Widen the tabs of a right-to-left row on screen, from its start` | yes |
| F | `styled: Float popups, dialogs, sheets, notifications and tooltips in an app's glass` | yes |
| G | `input: Arrow keys, Home and End as the browser moves them in Bisim's composer` | no: could go upstream as it is |
| H | `menu: Open a submenu on the left of a menu in a window Bisim's GPUI fork mirrors`, `menu: Let an application draw a submenu's row` | the first yes, the second no |
| I | `root: Turn GPUI Kit's own right-to-left off in a window Bisim's GPUI fork mirrors` | yes |
| J | `slider: Grow from the right in a window Bisim's GPUI fork mirrors`, `slider: Read the arrow keys by the direction the bar was drawn in` | yes |
| K | `message_scroller: Let the list glide the fork's smooth wheel, and notify the state only for what it shows`, `message_scroller: Draw the scrollbar, the jump button and the bottom fade in views of their own` | yes |
| L | `menu: Draw rows and separators as Bisim's web app does under an app's glass` | yes (F's `SurfaceGlass` turns it on) |
| M | `button: Dim a disabled button to half as Bisim's web app does under an app's glass`, `button: Draw a disabled button's label as the web's faded one` | yes (F's `SurfaceGlass` turns it on) |
| N | `slider: Draw the track and thumb as Bisim's web app does under an app's glass`, `slider: Draw the web thumb as one disc with its ring as a border`, `slider: Draw nothing under a disabled web slider's thumb`, `slider: Ring a web slider's thumb for the keys, not after a press` | yes (F's `SurfaceGlass` turns it on) |
| O | `title_bar: Place what sits under the title bar by the height it was drawn at` | no: could go upstream as it is |
| P | `menu: Draw a context menu's frame, its rows' corners and its submenus as Bisim's web app does under an app's glass`, `menu: Work out where a submenu opens under an app's glass in a function of its own, and test it` | yes (F's `SurfaceGlass` turns it on) |
| Q | `menu: Turn a context menu to the pointer's other side as Bisim's web app does under an app's glass`, `menu: Keep a context menu with no room above or below the pointer at the window's foot, as Bisim's web app does under an app's glass (Q, second commit)` | yes (F's `SurfaceGlass` turns it on) |
| R | `input: Wrap a row holding inline elements by the width it is drawn at, as a row without them` | no: could go upstream as it is |
| S | `text_selection: Write the window's selection state in the layer's prepaint only the first time` | no: could go upstream as it is |
| T | `input: Let an application give a field's placeholder its own colour` | no: could go upstream as it is |
| U | `menu: Let an application draw a button's menu with a context menu's frame under an app's glass` | yes (F's `SurfaceGlass` turns it on) |
| V | `button: Light a ghost button in the whole accent as Bisim's web app does under an app's glass` | yes (F's `SurfaceGlass` turns it on) |
| W | `input: Lay out a row holding inline elements in the order the bidi algorithm reads it, each element a neutral`, `input: Keep runs_for_range's doc comment on it, not on W's layout_token_row` | yes |
| X | `input: Arrow keys in a masked field go the way its bullets do` | no: could go upstream as it is |
| Y | `input: Indent a right-to-left paragraph's continuation rows from the right, by its spaces' width` | no: could go upstream as it is |
| Z | `input: Lay out a row without inline elements as a row of a text without them, once any line holds one` | yes (A's direction) |
| AA | `input: Read a line's direction without its inline elements' text` | no for the arrows; the shaping of Z's rows yes |

**A.** `crates/base/src/input/base/element.rs`, `layout_lines`. The textarea
wraps a paragraph itself and shapes each visual row with `shape_line`. With
the base direction taken per row, a row of a Persian paragraph that starts
with a Latin word ("Bisim desktop ...") was laid out left to right, its
words out of order. Every row is now shaped with its paragraph's direction,
the one `LineLayout::start_align` already aligns it by, through
`Window::with_text_style` and the fork's `TextStyleRefinement::text_direction`.
Upstream GPUI has no way to give a line its base direction, so this patch
compiles only against Bisim's fork.

**B.** `element.rs`, `layout_range_corners`, `layout_match_range` and the
frame decorations; `crates/base/src/input/editor/display_map/inline_line.rs`.
A selection was painted from the caret position of its start to that of its
end on each row. In a row that mixes directions the selected characters can
lie apart ("Dis" of "Discord" in a Persian row is on the word's left, its
"cord" between it and the Persian text), and other characters were
highlighted. Each row now gets a rectangle for each piece, from the fork's
`ShapedLine::x_ranges_for_range`; rows in one piece keep upstream's outline,
and a frame decoration keeps one rectangle per row around the pieces. A
selected newline's one-space cell goes on the left of a right-to-left
paragraph, where it ends, instead of past the row's right edge.

**C.** `crates/base/src/input/base/movement.rs`, `arrows_mirrored`. Left and
Right were mirrored by `LayoutDirection::global` alone: with it left to
right, Left moved the caret right in a Persian paragraph; with it right to
left, an English paragraph's arrows were reversed. Now the paragraph the
caret is in decides, by its first strong character, as `start_align` aligns
it; a paragraph with no strong character follows the layout direction as
before. Code editors stay unmirrored. The arrow keys test follows the new
rule. This mirrors the logical move: inside a Latin word in a Persian
paragraph, Right moves the caret one character back, which is to the left
on screen. The browser, and so Bisim's web composer, does exactly the same:
it moves the caret in the order of the text too, not visually (G has how
that was measured), so C stays as it is.

**D.** `crates/base/src/theme.rs`, `scrollbar.rs`, `input/base/state.rs` and
`element.rs`; `crates/component/src/theme/mod.rs`, `message_scroller.rs`.
A scrollbar sat bottom right unless placed itself. `ScrollbarTheme` now
carries a placement as it carries a mode, and every scrollbar not placed
itself takes it, the textarea's own included (`scrollbar_placement` on its
state still overrides). The component `Theme` has `scrollbar_placement`,
carried to the Base theme with the mode so `sync_base` keeps it, and
`MessageScroller::scrollbar_placement` places one scroller's scrollbar
itself. An interface that reads right to left sets
`ScrollbarPlacement::BottomLeft`, as Discord does in Persian and a browser
does for `dir="rtl"`:

```rust
gpui_kit::component::Theme::update(cx, |theme| {
    theme.scrollbar_placement = gpui_kit::component::scroll::ScrollbarPlacement::BottomLeft;
});
```

**E.** `crates/base/src/input/base/tab_stops.rs`, `expand_tabs` and
`expanded_width`. Tabs were widened by moving every glyph after a tab in
the text to the right. In a row of right-to-left text those glyphs are on
the tab's left, so they moved over the text before it, and a Persian
textarea row with a tab drew its words on top of each other or out of
sight; the wrapper measured rows the same way, and wrapped them wrong. A
row whose glyphs are not in text order (the fork put them in visual order)
now widens its tabs on screen, each to the next stop counted from the
row's start edge, the right for a right-to-left paragraph
(`ShapedLine::paragraph_direction`, the fork's), and the wrapper measures
a piece of a paragraph by its own first strong character. Rows in text
order keep upstream's code. A row of a Persian paragraph that starts with
a Latin word is measured left to right but drawn right to left, so its
tabs can come out a little narrower or wider than the wrapper measured.

**F.** `crates/component/src/styled.rs` (`SurfaceGlass`,
`surface_background`, `popover_style`), `dialog/dialog.rs`, `sheet.rs`,
`notification.rs`, `tooltip.rs`. Bisim's desktop app is drawn in glass
(the GPUI fork's `gpui::Glass`, a blur of what is painted behind an
element): its popups, dialogs and toasts float over the content in it.
GPUI Kit paints those surfaces in the theme's popover or background colour
in five places, so an app could not reach them. `SurfaceGlass` is a global
an app may set, with the material and the tint over it; each of the five
places then draws those in place of its theme colour, and draws as
upstream does while it is unset. `gpui::Glass` exists only in Bisim's
fork, so this patch compiles only against it.

**G.** `crates/base/src/input/base/movement.rs` (`left`, `right`,
`collapsed_by_arrow` and the two functions it reads directions with,
`home`, `end`), `state.rs` (`home_target`, `end_target`, `row_of`,
`select_to_start_of_line`, `select_to_end_of_line`). Arrow keys as
Bisim's web composer has them. The composer is a contenteditable with
`unicode-bidi: plaintext` in a page whose `dir` is the interface's; its key
handler leaves Left, Right, Home and End to the browser. What the browser
does was measured with real key events over the DevTools protocol in
headless Chrome 158 and in Electron 43 (the web app's desktop
shell), each started for it with a profile of its own, in a `dir="auto"`
textarea and in that contenteditable in a Persian and an English page,
with ten mixed Persian and Latin texts, from every offset: both gave the
same answer in every one of 530 series. What it found:

- Left and Right with nothing selected move one character (a grapheme) in
  the order of the text, Left forward in a right-to-left paragraph: inside
  a Latin word of a Persian paragraph Left moves the caret right on screen,
  in the browser too. The paragraph is the line the caret is on, read by
  its first strong character; one with none (digits, an empty line) reads
  left to right. Between a Persian and an English line the caret goes back
  and forth (from the end of the Persian line Left goes down, from the
  start of the English one up). That is patch C's rule already, so nothing
  changes there; word moves are mirrored the same way.
- Left and Right with a selection put the caret on one of its ends:
  its start for Left if the selection reads left to right, else its end,
  and the other end for Right. A selection reads as both of its ends do,
  or, where they differ, as the element does (the first strong character
  of the whole text, in a `dir="auto"` textarea). An end reads as the
  character after it in a right-to-left paragraph and as the one before it
  in a left-to-right one, the paragraph itself at its edge. So "isi" of
  "Bisim" in a Persian line collapses to its left end on Left, as on
  screen. This rule gives the browser's answer for every selection of up to
  six characters in every text measured but those ending inside a ZWNJ's
  cluster, which GPUI Kit cannot select, and one wrapped English row in
  the Persian page; GPUI Kit put the caret on the paragraph's side. G
  does it as the browser does.
- Home and End go to the start and the end of the wrapped row the caret is
  on, and stay there when pressed again; with Shift they select to there.
  GPUI Kit's textarea went to the ends of the whole paragraph. G does it
  for a soft-wrapped textarea, in Home, End and Shift with them alone;
  deleting to a line's start or end and the indentation of a new line
  still read the whole line (`start_of_line_at`, `end_of_line_at`), and a
  code editor still goes on to the line's ends on a second press. Left as it is: the browser's End stops
  before the last space of a row when that space ends a Latin run inside a
  Persian paragraph, in the middle of the row on screen.
- Not copied, on purpose: the browser extends a selection with Shift+Left and
  Shift+Right by the element's direction, not the line's (the page's `dir`
  in the composer, the whole text's first strong character in a textarea),
  so in a line of the other direction Shift+Left selects the opposite way
  to where Left moves. GPUI Kit keeps Shift with the plain arrows, by the
  line (patch C). That is the browser's answer wherever the line reads as the
  element does: in a `dir="auto"` textarea, every message of one
  paragraph. The web composer's element is the page, so there, in the
  Persian interface, Shift+Left on an English line selects to the right
  and Shift+Right to the left; GPUI Kit's select the way Left and Right
  move. To copy the composer exactly, `select_left` and `select_right`
  would take their direction from the window instead of
  `arrows_mirrored`. Where a selection's two ends read differently, the
  composer also falls back to the page's direction rather than the
  text's, as `text_reads_rtl` does here.
- Not changed: on Windows, the browser's Ctrl+Right goes to the start of the
  next word, GPUI Kit's (like VS Code's) to the end of the word.
- Up and Down go by the caret's x in both.

Tests: `test_arrows_collapse_a_selection_as_the_browser_does` (the browser's
answer for every selection of up to six characters of seven texts, Left
and Right), `test_arrows_walk_as_the_browser_does` (a key held from an end,
across a Latin word and across a Persian and an English line) and
`test_home_and_end_go_to_the_ends_of_a_wrapped_row`. G needs nothing from
Bisim's GPUI fork.

**I.** `crates/base/src/layout_direction.rs` (`yield_to_mirrored_window`)
and `crates/base/src/root.rs`. GPUI Kit's own right-to-left and the GPUI
fork's mirrored window must never be on together (the window is mirrored
twice and comes out left to right), and GPUI Kit turns its own on by itself
on a right-to-left system (`init` reads the system's language). Bisim's app
turned it off by hand after `gpui_kit::init`; an app that did not would have
looked fine on an English Windows and broken on a Persian one. `Root` now
checks at every render: in a window the fork lays out right to left
(`Window::layout_direction`), GPUI Kit's direction goes back to left to
right, once, with a warning in the log. A window the fork leaves left to
right keeps GPUI Kit's own right-to-left, so an app can still use GPUI Kit's
model alone. Test: `a_mirrored_window_turns_gpui_kits_right_to_left_off`.

**J.** `crates/base/src/slider.rs` (`offset_along`, the keys, the bar's
prepaint). A slider takes a pointer's place, and the arrow keys' sense,
from GPUI Kit's own direction. In a window the GPUI fork mirrors, GPUI
Kit's direction is left to right while the fork draws the slider with its
minimum on the right, so a click near the left end gave the minimum. The
bar now notes at prepaint whether its window is mirrored
(`Window::layout_direction`), and a mirrored slider reads the pointer and
the arrow keys as a right-to-left one does. Test:
`a_slider_in_a_mirrored_window_grows_from_the_right`. The second commit
(2026-12-10): the keys read the window's direction where they are handled,
outside drawing, where `Window::layout_direction` is the window's own, not
the bar's. A slider in a part of a mirrored window kept left to right
(`Styled::ltr`, as Bisim's app keeps its volume sliders, as its web app
does with `dir="ltr"`) was drawn and read by the pointer left to right but
stepped down by Right; the app took Right and Left itself first
(`ltr_slider_arrows`). The keys now read what the bar noted at its
prepaint, as the pointer does. Test:
`arrow_keys_follow_the_direction_the_slider_was_drawn_in` (Right in a
mirrored window and in an `ltr` part of one; the second fails without the
change).

**L, M and N: Bisim's web look under an app's glass.** Bisim's desktop app
draws its controls as its web app's (shadcn/ui on Tailwind CSS, Radix for
the slider), and GPUI Kit's own menu rows, disabled buttons and sliders
were measured against it on 2026-12-10 (headless Chrome at the app's size,
Persian and English, dark and light). Each change is drawn only where the
app has set F's `SurfaceGlass`, which only Bisim's desktop app does
(`styled::web_look`); everywhere else GPUI Kit draws as upstream does. A
switch of their own would add to GPUI Kit's public API, which the fork
leaves to its owner, so they follow the one switch the app already sets.
Lengths are CSS pixels, as the web's are (`px`, not `rems`).

**L.** `crates/component/src/menu/popup_menu.rs` (`render_item`, `render`,
`RenderOptions::web_look`, the `WEB_*` lengths). The web's menus (its
`ContextMenu`, its server menu, its `Select` list) have rows that touch,
each `px-2.5`, inside `p-1` (the `ContextMenu`'s own is `p-1.5`), and a
separator `mx-1 my-1 h-px` in the border colour. GPUI Kit put 0.125rem
between rows, so 32px rows stood 34px apart, and drew a 2px separator
across the whole menu with 0.125rem round it; its rows were 0.5rem from
their sides inside 0.25rem. Under the glass the rows touch inside 4px,
10px from their sides, and a separator is a 1px line 4px from the rows and
the sides; a submenu stands 4px up (it stood 0.25rem up) so its first row
is level with the row that opened it. The `ContextMenu`'s 6px cannot be
told from the other menus' 4px here, so a context menu's rows stand 2px
nearer its edge than the web's. Tests:
`rows_and_separators_are_the_webs_under_an_apps_glass` and
`rows_keep_gpui_kits_own_look_without_an_apps_glass`.

**M.** `crates/component/src/button/button.rs` (`disabled_look`,
`web_faded`, `web_dimmed`). The web's `Button` is `disabled:opacity-50`:
its own colours at half. GPUI Kit's disabled style is a colour of its own,
a primary button's at 15% with a muted grey label, fully opaque (on
Bisim's dark theme 49,57,35 where the web shows 111,135,45). Under the
glass a disabled button keeps its variant's colours at half. The browser
fades the button as one picture, so its label ends up half its colour and
half the page's; GPUI has no such fade (an element's `opacity` reaches
each thing drawn in it on its own), and the first commit's `opacity(0.5)`
drew a primary button's dark label at half over the half lime, olive
(63,76,33 where the web shows 18,21,25). The second commit draws the
background and the border at half and the label, solid, in the colour the
web's ends up as over the theme's `background`; the colours an app set on
the button itself (`bg`, `border_color`, `text_color`) fade the same way.
Measured in Bisim's Change Password dialog: 111,134,45 and 20,22,27 against
the web's 111,135,45 and 18,21,25. What an app puts inside a disabled
button in a colour of its own (an icon given its own colour, a picture) is
not faded. Test:
`a_disabled_button_is_its_own_colours_at_half_under_an_apps_glass`.

**N.** `crates/component/src/slider.rs` (`render`, `ThumbRing::new`,
`web_track`, `web_thumb_offset`, `web_thumb_shadow`). The web's slider is
an 18px box (`py-1.5`) round a 6px track in its `overlay-5` (white at 16%
on a dark theme, black on a light one) with the filled part in
`primary-ink`, and a 16px thumb on the page's colour with a 2px
`primary-ink` ring and Tailwind's `shadow-sm`, which Radix keeps inside the
track (flush with its start at the minimum, with its end at the maximum),
`hover:ring-4 ring-ring/20` and `focus-visible:ring-4 ring-ring/40`, and
the whole slider at half opacity while disabled. GPUI Kit's track was the
slider's colour at 20% (darker while pressed), its thumb 1rem with a 1px
ring at half the slider's colour, centred on the value (half outside the
track at either end), its hover ring 3px at half the theme's ring, and a
disabled slider had no thumb. Under the glass the slider is the web's, its
colours still the theme's `slider.background` and `slider.thumb.background`
(Bisim's app sets them to the web's `primary-ink` and page colour). The
thumb is one disc with its ring as a border (the second commit): drawn as a
disc in the ring's colour with a smaller one inside, a dimmed thumb's inner
disc took the ring's colour from under it (GPUI fades each thing drawn in a
dimmed element on its own, the browser the whole thumb at once), 53,62,36
against the web's 21,23,28 in Bisim's muted Notifications volume at 0,
26,28,32 after it and 21,23,27 since the third commit. The ring the
pointer lights stands outside that border, as `ring-4` does: an absolute
child is placed inside its parent's border. The
track and the thumb's shadow are as faint as those two colours are: an app
that draws a slider see-through over a bar of its own (Bisim's voice
activity threshold) sees no track or shadow come back. A disabled single
value draws nothing under its thumb (the third commit, from a review the
same day): its fill runs up to the thumb's start edge and its track from
the thumb's end edge on (`web_thumb_edges`). With the fill and the track
under it, the half thumb let them through, as GPUI fades each thing on its
own and so does any fade the app puts round the slider: Bisim's muted
Notifications volume at 61 showed 52,62,36 on the thumb's fill side and
25,27,32 on its track side where the web's is 21,23,28 across, and is
21,23,27 across now, its fill 58,69,36 as the web's (63,75,42 over the
track before). A range or a reversed fill, which the app has none of
disabled, is still drawn whole under its thumbs. The focus ring comes from
the keys only (the fourth commit, from a review of 2026-12-10): the web's
`focus-visible` ring is not drawn after a pointer press, since Radix
focuses the thumb from the pointer with `focusVisible` off, but GPUI Kit
rang the focused end thumb however it was focused, and a press on the
track focuses the slider (`track_focus`), so after a click on Bisim's
volume track the 4px ring at 40% stayed on the thumb once the pointer had
left it, until the focus moved. Under the glass the end thumb now takes
the focus ring only while the last input was the keyboard
(`Window::last_input_was_keyboard`, as `speech/button.rs` does), and
hover and a press still light its 20% ring; GPUI Kit's own look keeps
ringing a focused thumb. One difference stays: GPUI calls any mouse move
pointer input, so a thumb focused from the keys loses its ring when the
pointer moves, where the browser keeps it. And a key pressed while the
thumb holds the focus a press gave it rings it here, where Chrome settles
`focus-visible` as the focus comes and keeps the ring off until the focus
moves by the keys (measured on Bisim's web on 2026-12-10: Right after a
press on the volume track moved the value with no ring, and Tab then
Shift+Tab back to it brought the ring). Tests:
`the_thumb_stays_inside_the_track_under_an_apps_glass`,
`the_webs_track_is_overlay_5_as_faint_as_the_sliders_colour`,
`a_disabled_slider_draws_nothing_under_its_thumb_under_an_apps_glass` and
`the_focus_ring_comes_from_the_keys_not_a_press_under_an_apps_glass`.

Measured beside the web on 2026-12-10 in Bisim's app (profile
`n3-kitlook`): the server menu in Persian, dark and light, and in English,
light, rows 32 px apart and separators 9 px from row to row on both sides;
a channel's menu in Persian, dark, and English, light; Change Password's
disabled button in Persian, dark and light; the volumes' sliders in Persian,
dark and light, every edge within a pixel, and the release delay in
Persian, dark, growing from the right as the web's; the muted Notifications
volume and the pointer's ring on a volume in Persian, dark.

**O.** `crates/component/src/title_bar.rs` (`DrawnTitleBars`,
`drawn_height`, `under_drawn_bar`), `dialog/dialog.rs`, `sheet.rs`,
`notification.rs`. A dialog's backdrop took no press above
`TITLE_BAR_HEIGHT` (34px), and a sheet's top and a notification's top
defaulted to it, whatever height an app drew its `TitleBar` at. Bisim's
app draws it at 32px (the Electron app's strip), so a press just under the
bar beside a dialog did nothing and a sheet or a notification would stand
2px low. A `TitleBar` now notes, per window, the height its style gives it
(pixels or rems; anything else counts as 34px), and the dialog's line, the
sheet's top and the notification's top follow it. A sheet's or a
notification's top the app set itself stays where it set it; a window with
no `TitleBar` keeps 34px. This needs nothing of Bisim's GPUI fork, and a
34px bar changes nothing. Tests:
`what_sits_under_the_bar_follows_the_height_it_was_drawn_at` and
`the_backdrop_takes_presses_from_under_the_bar_as_drawn` (a press at y 33
beside a dialog closes it under a 32px bar, not under GPUI Kit's own).

**P.** `crates/component/src/menu/popup_menu.rs` (`WebFrame`,
`PopupMenu::context_menu`, `set_context_menu`, `render`,
`update_submenu_menu_anchor`) and `context_menu.rs`. The web's
`ContextMenu` (every right click's menu, and the menus its buttons open)
keeps `p-1.5` round its rows and `rounded-xl` corners, its server menu and
`Select` list `p-1` and `rounded-lg`, and every row is `rounded-md`. L
drew them all inside 4px, at the theme's radius with rows at the radius up
to 8px. Under the glass a menu GPUI Kit's `ContextMenu` opened, and every
submenu under it (noted as it opens, and for a submenu wired in as its
menu draws), stands inside 6px with its corners the theme's radius and
4px; any other menu (a dropdown's) keeps 4px and the theme's radius; a
row's corners are the radius less 2px. These are Tailwind's own sums on
the theme's radius, as the web's are on its `--radius`: Bisim's app gives
the theme 8px, so 12, 8 and 6 (its scale for the web's three, whose 12px
`--radius` makes them 16, 12 and 10; a decision of the app's). A submenu
stands up by its menu's padding, so its first row is level with the row
that opened it, and 4px past that row's end edge as the web's (it stood
14px off the row in a context menu, 0.5rem less the panel's side). A
button's menu of the web's (a channel's bell, the message box's +) is a
`ContextMenu` too, but GPUI Kit's `DropdownMenu` cannot be told one from
a `Select` without a switch of its own on its public API, so a dropdown's
stays 4px. Tests: `a_context_menus_rows_are_inside_the_webs_6px_under_an_apps_glass`,
`a_context_menu_keeps_gpui_kits_own_look_without_an_apps_glass`,
`the_corners_are_the_webs_on_the_themes_radius`,
`a_context_menus_submenus_are_drawn_as_it_is`,
`a_submenu_wired_in_at_render_is_drawn_as_its_context_menu` and (the
second commit, `web_submenu_offsets`)
`a_submenu_opens_4px_past_its_row_under_an_apps_glass`. The side a
submenu turns to near the window's edge was seen running at the review the
same day, in a window left to right and in one the fork mirrors: 4px past
the row toward its start and level with it, as the web's.

**Q.** `crates/component/src/menu/context_menu.rs` (`DeferredMenu`,
`web_menu_top`) and `PopupMenu::drawn_height` in `popup_menu.rs`. The
web's `ContextMenu` opens toward the reading direction's end and down from
the pointer, turns to the pointer's other side where that side has no room
(above it near the window's foot, toward the start near the end edge), and
keeps 8px inside the window: up and down it goes under the pointer where it
fits 8px inside, else above it where that fits, else at the window's foot,
8px inside it and over the pointer. GPUI Kit's slid it along the window's
edge over the pointer, so a message's menu near the bottom of a chat
covered the line it was opened on, and a person's menu by the start edge in
Persian opened away from the pointer. Under the glass the menu's top is the
web's (`web_menu_top`, from the height the menu was last drawn at: on the
frame it opens on it is laid out unseen, and shown on the next), and across
it hangs from the pointer's far side (GPUI's `anchored().attach`, which
turns it where that leaves it less outside the window), then keeps 8px
from the edges as before. The first commit turned it up and down with
`attach` too, so a tall menu opened a little under the window's middle (a
message's menu in a chat) went up to the window's top, away from the
pointer, where the web's stays at the foot; the second, from the review of
2026-12-10, works the top out as the web does. Tests:
`a_menu_turns_to_the_pointers_other_side_under_an_apps_glass`,
`a_menu_slides_inside_the_window_without_an_apps_glass`,
`a_menu_with_no_room_above_or_below_stays_at_the_windows_foot_under_an_apps_glass`
and `a_menus_top_is_the_webs` (the first commit's
`a_menu_hangs_from_the_pointers_far_corner` went with its `pointer_corner`).

Measured beside the web on 2026-12-10 in Bisim's app (profile
`n5-kitmenus`, 1264 by 792, headless Chrome at the same size): a channel's
menu in Persian and English, dark, its rows 6px inside and 7px from the
frame's outside edge as the web's, and its Notification Settings submenu
4px past the row's end and level with it on both sides; the server menu,
4px inside as the web's; a message's menu by the chat's foot opening above
the pointer and a person's menu by the start edge in Persian opening
toward the end, each where the web's opens. At the review the same day
(profile `r5-kitmenus`) the same again, with a message's menu by the
chat's foot and a person's menu by the end edge in English, each turned
where the web's turns. After Q's second commit, the same day, in Persian,
dark: a message's menu opened a little under the chat's middle, which the
first commit had sent up to the window's top, ends at the window's foot
over the pointer as the web's (its frame's foot at 784 of 792 on both, its
top 8px lower than the web's for its shorter rows); a message's menu by the
chat's foot, a person's menu by the start edge and a channel's menu open
where they did and where the web's do.

**K.** `crates/component/src/message_scroller.rs` (`MessageScrollerState::new`
and its scroll handler, `set_notify_near_start`, `MessageScroller::render`,
and `MessageScrollerChrome`, the views the scroller's chrome is drawn in).
Bisim's desktop app turns on the GPUI fork's smooth wheel, Bisim Glide, with
the fork's global `gpui::WheelScrolling::Smooth`: a notch moves 100 px
(three lines of 100/3 px) over a few frames instead of at once, on the
fork's own motion model (the fork's `docs/bisim.md`, "Smooth wheel
scrolling" and "Bisim Glide"). K does not depend on how that glide is
shaped. The fork glides a div and a GPUI `list` from their own wheel
listeners, but a `MessageScroller`'s wheel was `ScrollBounce`'s: it claims
the wheel in capture, moves the list at once and stops propagation, so the
transcript never glided. Both changes act only under that global, and only
where `ScrollBounce::enabled_by_default()` is false (Windows, Linux); where
the bounce bounces (macOS, iOS, Android) nothing changes, and without the
global everything is upstream's.

- The bounce is built with `scroll_wheel(false)`. Disabled there, it then
  registers no wheel listener at all, so the list's own listener, the
  fork's, takes a notch and glides it, and takes a touchpad's pixels 1:1 as
  before.
- A glide scrolls the list on every frame, and the list's scroll handler
  notified the state on every scroll. The view that renders the scroller
  reads the state, so every frame of a glide rendered the transcript's rows
  again. The handler now notifies only when `is_scrolled_up` differs from
  what the scroller last showed, or while the row at the top is within
  `set_notify_near_start(Some(rows))` rows of the start: an app that loads
  older rows when it observes the state near the start passes the row it
  loads at (`None`, the default, notifies on the change alone). It reads
  the state and never updates it. The trap: a scroll only stops following
  the tail; the list resumes it in its next layout, after the scroll was
  told, back within a pixel of its end. So the scroller looks again at the
  start of each of the next two frames (`Window::on_next_frame`, no
  animation frame and no refresh) and notifies once if `is_scrolled_up`
  changed; without that the jump button stayed up after a glide back to
  the live end.

What stays instant under the global: every other GPUI Kit scroller that
goes through `ScrollBounce` (menus, Command, Table, the Settings page,
GPUI Kit's List and Sidebar), the Input and Textarea's own scrolling and
the `ScrollableMask` strips; gliding those needs a gpui-base change, a later
phase and the user's call. Scrollbar drags, `scroll_to_item`,
`scroll_to_end` and the jump button stay instant and end a glide.

The scroller's chrome is drawn in views of its own (the fourth commit):

- As a glide leaves the live end, the scrollbar fades in (in the theme's
  Hover mode, over 300 ms) and the jump button and the bottom fade come in
  (200 ms each). Each asks for animation frames, and a frame asked for
  renders the view that asked again. Drawn in the view holding the
  scroller, they rendered that view, and the fork takes a list off its
  scroll layer when the view holding it asks for frames from outside it:
  measured in Bisim's desktop app, a glide leaving the live end was drawn
  without its layer for its first 310 to 318 ms, and one that only brought
  the jump button in for about 213 ms.
- They are now drawn in two views `MessageScrollerState` owns
  (`MessageScrollerChrome`): one over the viewport, with the bottom fade
  and the scrollbar, where those were (D's placement, the theme's or the
  scroller's own, and the side it takes in a mirrored window are
  unchanged), and one over the scroller, with the jump button. A frame of
  theirs renders that view alone, and the view holding the list is drawn
  from last frame around it.
- What the scroller was built with reaches them through the state,
  written only when it changed, so the view holding the list never reads
  the chrome's views. That view's render reads nothing of the list's
  scroll any more. The jump button's view is what records `is_scrolled_up`
  as shown (above), and it is drawn for that even with the button off.
- The trap: a scrollbar that sets the list's offset (a thumb dragged, a
  click on its track) notifies the view it is drawn in, and the fork takes
  an offset set by code for a scroll of the list only from the view
  holding the list. With only the scrollbar's view notified, the view
  holding the list was drawn from last frame around it: on a frame of a
  drag drawn on its own, the thumb moved and the rows stayed where they
  were. The scrollbar there scrolls the list through a handle that notes
  the offset it set, and its view, notified after one, notifies the view
  holding the list, as the scrollbar did when it was drawn there.
- An app's `with_jump_button_renderer` is called once a build, so a button
  it adjusts cannot live in a view that renders on its own: with a
  renderer, the scroller draws the jump button where it did before, and
  that button's frames render the view holding the list again, as before.
  Bisim's desktop app passes none.

K needs Bisim's GPUI fork: `gpui::WheelScrolling` exists only there. Tests:
`a_notch_glides_the_transcript_under_the_smooth_wheel` (without the global
the bounce moves the transcript at once and tells the state; with it nothing
moves as the notch is dispatched, the first frame moves part of the notch,
the transcript lands 100 px on within fourteen frames at 60 Hz, and nothing
is told mid-list; it pins no shape of the glide) and
`a_glide_notifies_the_state_only_when_what_it_shows_changes` (once leaving
the live end, once back at it after a glide and after a touchpad's scroll,
nothing mid-list, one notification a frame inside the band and none without
one).

The chrome's tests, under the smooth wheel and drawn as the platform
delivers frames: `the_chrome_animates_in_views_of_its_own` (Hover mode, a
notch up from the live end: every frame of the glide after the two that
promote the list composites it, and on the frames after it, while the
chrome still comes in, neither the view holding the list nor a row
renders; before the change no frame composited, and that view and six or
seven rows rendered on every one),
`the_scrollbar_stands_on_its_placements_side_in_a_mirrored_window` (the
theme's placement or the scroller's, in a mirrored window or not, and a
scroller built again with another placement moving its scrollbar),
`the_jump_button_jumps_to_the_latest_row` (the built-in button, and one
with a renderer) and `a_thumb_drag_moves_the_rows_and_ends_a_glide` (the
thumb follows a glide; dragged during it, on each frame of the drag drawn
on its own the rows stand where the thumb put them, and the glide ends).
All but the first pass without the change too; the drag test fails with
the chrome's views but without the forwarding.

With L to O and J's second commit, run on Windows on 2026-12-10 against
the fork at `ed3d133`: `gpui-component`'s `menu::`, `slider`, `button`,
`title_bar`, `dialog`, `theme`, `scroll` and `message_scroller` tests pass
(262, the eight new ones included); `gpui-base` with the filter of
"Testing against Bisim's GPUI fork" and `slider` added gives 588 tests with
the same nine failing and nothing else (J's new test passes, and fails
without its change: Right gave 45 for 55 in a part kept left to right).
`cargo clippy -p gpui-component --features gpui-fast,test-support --lib
--tests` with the patches is clean, and so is `-p gpui-base --lib`;
`-p gpui-base --lib --tests` stops at two redundant clones in upstream's
test code (`resizable/mod.rs:817`, `text/inline.rs:2171`), which none of
these touch.

At the review of 2026-12-10, with N's third commit, against the same
fork: the same `gpui-component` tests pass (263, the new one included),
`gpui-base` with the filter and `slider` gives 588 tests with the same nine
failing and nothing else, and `cargo clippy -p gpui-component --features
gpui-fast,test-support --lib --tests` is clean.

With N's fourth commit, run on Windows on 2026-12-10 against the fork at
`2aa517e`: all of `gpui-component`'s lib tests pass (868, the new one
included, which fails without the change: the ring was still on after
the press), and `gpui-base` with the filter, `scroll_bounce` and `slider`
gives 616 tests with the same thirteen failing (the nine and the four
`scroll_bounce` list tests) and nothing else; `cargo clippy -p
gpui-component --features gpui-fast,test-support --lib --tests` is clean.

With P and Q, run on Windows on 2026-12-10 against the fork at `ced4a28`:
`gpui-component`'s tests pass, all 875 of them (P's first five new ones
and Q's three included; P's sixth, from its second commit, passes with the
other `menu::` tests, 35; Q's turn is seen against the slide GPUI Kit keeps without
the glass), and `cargo clippy -p gpui-component --features
gpui-fast,test-support --lib --tests` with the patches is clean. P and Q
do not touch `gpui-base`. With Q's second commit, at the review the same
day: all 877 pass (Q's two new ones included, its first commit's
`a_menu_hangs_from_the_pointers_far_corner` gone), and the same clippy run
is clean.

**R.** `crates/base/src/input/editor/display_map/text_wrapper.rs`,
`token_wrap` (2026-12-11). A paragraph holding an inline element (Bisim's
emoji, mentions and server emoji are tokens) was wrapped by gpui's
`LineWrapper`, which adds up characters shaped one at a time, while a
paragraph without one is wrapped by the measured search, which shapes the
row's text whole, and `layout_token_lines` draws a token row's text in
whole stretches between its elements. Since Bisim's fork kerns Latin, the
per character sum is about 1 % wider than the drawn row, so typing an emoji
into an English line that just fit moved its last word to the next row
(the web's box wraps by real widths). The token row now goes through the
same measured search, each stretch between elements measured whole as it
is drawn and each element at its width, on the text with each element's
bytes as letters (as `wrap_line` did, so an element stays attached to the
words beside it and offers no break of its own); a break the oversized
word search puts inside an element wider than a row moves to its end.
Continuation rows keep `SameIndent`, as before. Tests:
`a_row_with_an_inline_element_wraps_by_its_kerned_width` (91 px of text
and a 20 px element in 115 px stay one row, where the old sum, 120 px,
broke it) and
`a_row_with_inline_elements_breaks_at_words_and_never_inside_one`. Run on
Windows on 2026-12-11 against the fork at `c4df2ab`: `gpui-base` with the
filter and `scroll_bounce` gives the same thirteen failing as before and
nothing else, the two new tests passing.

**S.** `crates/base/src/text_selection.rs`, `retain_text_selection_state`
(2026-12-12). `TextSelectionLayer` prepaints whenever anything inside an
app's `Root` draws, and its prepaint updated `WindowSelectionState` every
time, only to fill its mouse lifecycle (the window's bounds and activation
observed) the first time. Under Bisim's GPUI fork an update is a change:
every view that read the state was built again with it, so in Bisim's
desktop app a caret blinking or a timer ticking built the channel and its
message rows again on each frame (measured on 2026-12-10 in a local copy:
a frame under load 7.6 to 1.6 ms, the main thread's busy share with the
caret blinking 0.9 to 0.6%; the app's README, "What drawing only what
changed saves while idle"). The state is read first now and updated only
while the lifecycle is empty. Test:
`the_layer_drawn_again_writes_the_state_only_once` (the root drawn five
times writes it once; six times without the change), and a selection
across two texts still works after it. Run on Windows on 2026-12-12
against the fork at `c4df2ab`: `gpui-base` with the filter of "Testing
against Bisim's GPUI fork" and `scroll_bounce` and `text_selection` added
gives the thirteen failing as before and
`selectable_text::tests::a_press_on_an_element_marked_keep_text_selection_keeps_it`,
which fails the same without S (its uncached control is replayed, not
drawn, on the fork), and nothing else.

**T.** `crates/component/src/input/input.rs`, `textarea.rs`, `state.rs`;
`crates/base/src/input/base/state.rs`, `element.rs` (2026-12-12). A
field's placeholder was always the theme's muted foreground. Bisim's web
app draws some lighter: its message box at `text-muted-foreground/60`, a
dialog's own fields at `/70`, a bare `<textarea>` at half the text colour
(Tailwind's preflight). `Input::placeholder_color(color)` and
`Textarea::placeholder_color(color)` (public, additive, opt-in) paint it in
that colour; a field not given one keeps the muted foreground. The colour
is projected onto the state at every render in the update that projects
the editor style (no second update a frame), so a build without it goes
back to the muted foreground, and Base's
`InputBaseState::set_placeholder_color(Option<Hsla>)` and
`placeholder_color()` carry it to the paint, where a disabled field still
dims it to half. `InputEditorStyle` keeps its shape (a field added to it
would break a consumer that builds one whole). Test:
`a_placeholder_colour_is_projected_at_every_render` (an Input and a
Textarea, none, then 60% of the muted colour, then none again). Run on
Windows on 2026-12-12 against the fork at `c4df2ab`: all of
`gpui-component`'s lib tests pass (882, the four of T, U and V
included), and `gpui-base` gives the failures listed under S and nothing
else.

**U.** `crates/component/src/menu/popup_menu.rs` (2026-12-12). Under P a
menu takes the web's `ContextMenu` frame (`p-1.5`, `rounded-xl`, its
submenus 6px in) only when GPUI Kit's `ContextMenu` opened it; a menu a
button opens through `DropdownMenu` keeps a select list's (`p-1`,
`rounded-lg`). Bisim's web app opens a button's menu (a channel's bell,
the message box's +, a role's More) with its `ContextMenu`, so those stood
2px tighter and with smaller corners than the web's.
`PopupMenu::context_menu_frame(bool)` (public, additive, opt-in) asks for
a context menu's frame; the submenus follow it as they follow a context
menu's (P). A menu `ContextMenu` opens has it whatever the switch says,
and without the glass nothing changes. Tests:
`a_menu_asked_for_a_context_menus_frame_is_drawn_as_one` (its row 6px in
from the frame's top and 16px from its side, its submenu marked) and
`a_menu_not_asked_for_a_context_menus_frame_keeps_a_lists` (4px and 14px).
Run with T (above).

**V.** `crates/component/src/button/button.rs`, `hovered` and `active`
(2026-12-12). GPUI Kit's ghost button takes half the accent under the
pointer in dark (shadcn/ui's `dark:hover:bg-accent/50`) and the button's
active colour while pressed. Bisim's web app's `ghost` is
`hover:bg-accent` in both modes and has no pressed colour of its own, so
in dark its hover was darker than the web's (Report a bug's Cancel over
the dialog: 30,33,40 against the web's 38,42,51, the accent itself). Under
an app's glass (`styled::web_look`, as M) the hover is the whole accent in
dark too, and a press keeps it; without the glass nothing changes. Test:
`a_ghost_button_takes_the_whole_accent_under_an_apps_glass` (dark: half
and the active colour without the glass, the accent for both with it).
Run with T (above).

**W.** `crates/base/src/input/base/element.rs` (`layout_token_lines`,
the new `layout_token_row`, `prepaint_tokens`), `state.rs`
(`range_to_bounds`), `movement.rs` (`bidi_line`, used by
`arrows_mirrored`, `reads_rtl_at` and `text_reads_rtl`; since the merge
with AA, `inline_tokens.rs`'s `line_for_direction`),
`crates/base/src/input/editor/display_map/inline_line.rs` (`masked_line`,
`masked_bidi`, `row_pieces`, and `InputLine`'s caret, click and selection)
and `text_wrapper.rs` (`start_align`, `token_position`) (2026-12-12). A
row holding inline elements (Bisim's mentions, channels, emoji and server
emoji are tokens) was shaped stretch by stretch between its elements, each
stretch on its own, and the pieces laid left to right in the text's order.
A Persian line was fine without an element, but with one,
«سلام @Apple Tester خوبی؟ 😄 و #general» read «خوبی؟ 😄 و #general @Apple
Tester سلام», the space between «سلام» and the mention gone, and with two
it was scrambled further (the screen pass of 2026-12-10, its worst Persian
finding). Bisim's web composer, a contenteditable with `unicode-bidi:
plaintext`, has the browser read a mention chip (a span with
`dir="auto"`, an isolate) and an emoji (an image) as one neutral each.
Now the line's bytes go through UAX #9 once, with each element's bytes as
"!" (`masked_line`: a neutral, at the same offsets, as R's wrap puts
letters there), its paragraph level from its first strong character as
`layout_lines` takes it; each visual row is reordered on its own (L1, L2,
`ParagraphBidiInfo::visual_runs`) and each run of one level cut at the
elements' edges (`row_pieces`): its pieces go left to right, or right to
left at an odd level, and each text piece is shaped in its run's
direction through the fork's `TextStyleRefinement::text_direction`. So
the sentence above reads from the right with its spaces kept and its «؟»
on the left of «خوبی», Latin words around a mention in a Persian line keep
the mention between them, and a Persian stretch in an English line reads
from its right. The rows' pieces are then in visual order, so
`InputLine` looks a caret's piece up by its bytes (an element's start is
on its right at an odd level, and the row's end is the end of the piece
the text ends in, on the left in Persian), finds the piece under a click
by x (an element gives the side nearer the pointer), and paints a
selection as one stretch per piece touched, joined where they meet; the
row's width is its rightmost piece's end. `prepaint_tokens` draws an
element from its left edge (`LineLayout::token_position`), not from its
start's caret, which is its right edge at an odd level, and
`range_to_bounds` runs from the leftmost end to the rightmost (it gave a
negative width for a range read right to left). A server emoji's
`<:name:id>` holds Latin letters, so a Persian line it opened read left
to right; the paragraph's direction is read from the masked line too, for
its alignment (`start_align`, through `InputLine::direction`) and for the
arrow keys (`bidi_line`, C and G). Rows of text alone, and inputs that
draw no elements, are laid out as before (since the merge, a line's rows
with no element are Z's text rows). No public API is added or
changed in shape, but one answers differently for every input:
`InputBaseState::range_to_bounds` gives a box from a range's leftmost end
to its rightmost, where a range whose start lies right of its end (one
read right to left, or one over two rows) gave a negative width. Tests
(`inline_line.rs`):
`a_persian_line_reads_from_the_right_around_its_chips_with_its_spaces`,
`latin_words_keep_a_mention_between_them_in_a_persian_line`,
`a_persian_stretch_in_an_english_line_reads_from_its_right` (and an
English line with chips as before),
`an_element_is_a_neutral_whatever_its_text`,
`each_wrapped_row_is_ordered_on_its_own`,
`a_caret_beside_elements_stands_where_the_row_draws_them`,
`a_click_on_an_element_takes_the_side_of_it_nearer_the_pointer`,
`a_selection_over_elements_is_painted_where_they_are_drawn`; on Windows'
own shaper (its headless platform shapes with no-op fonts, so these
borrow its real text system, as R's native tests do):
`test_a_persian_line_with_chips_reads_from_the_right` (`state.rs`: the
sentence above with three elements in a textarea, drawn: the chips placed
where the row puts them, right to left, the space after «سلام» a few
pixels wide, the carets on each side of the mention on its edges, a
selection up to the mention one stretch, a click on either half of the
space putting the caret on that side, Left going over the mention whole,
a copy giving the text and Backspace after the mention taking it) and
`a_row_with_chips_is_as_wide_as_the_wrapper_measures_it` (`element.rs`:
the pieces of four lines, Persian, mixed and English, add up to within
half a pixel of what R measures, so a row breaks where it is drawn to
fit). Run on Windows on 2026-12-12 against the fork at `c4df2ab`:
`gpui-base` with the filter of S gives 661 passing and the fourteen
failing listed under S, and nothing else; `gpui-component`'s lib tests
pass (882); `cargo clippy -p gpui-base --features gpui-fast,test-support
--lib --tests` reports only two `redundant_clone` errors in files W does
not touch (`resizable/mod.rs` and `text/inline.rs`, upstream's since
`v0.11.0`), and is clean with that lint allowed.

**X.** `crates/base/src/input/base/movement.rs`, `arrows_mirrored`,
`reads_rtl_at` and `text_reads_rtl` (2026-12-10, on `kit/n12-bugs`, which
ran beside `kit/n11-api` and called X to AA W to Z; they took these
letters when the two met on 2026-12-14). A masked field (a
password) draws bullets, laid out left to right, but C read the arrows'
direction from the hidden text: a Persian password mirrored them, so Left
moved the caret right on screen (from the end it did not move at all)
and Shift with an arrow selected the other way. While masked, the arrows
follow the layout direction, as an all-neutral line under C does, and a
selection collapses as a left-to-right one; revealed, C reads the text
again. Test: `test_masked_field_arrows_follow_the_bullets` (it failed
before, Left leaving the caret at the end). Run on Windows on 2026-12-12
against the fork at `f9e7878`: `gpui-base -- input::` 499 pass, and the
eight input tests of the known thirteen fail, as before.

**Y.** `crates/base/src/input/base/element.rs` (`leading_width`, used by
`layout_lines` and `layout_token_lines`) and
`crates/base/src/input/editor/display_map/text_wrapper.rs`
(`LineLayout::row_x`), 2026-12-10. Under `WrappingIndent::Same` (the
textarea's default) a paragraph that starts with spaces indents its
continuation rows by them. The indent was row 0's x after the spaces,
which on a right-to-left row, where the spaces sit at the right end, is
nearly the row's whole width, and `row_x` added it on the left of a
right-aligned row: a Persian paragraph typed after a space drew its
second row on past the box's right edge, with the caret, out of sight.
The indent is now the spaces' width wherever the row draws them, and a
right-aligned row takes it from its right end; left-aligned and centred
rows are as before. Tests: `a_right_aligned_rows_indent_is_on_its_right`,
`leading_spaces_are_as_wide_as_they_are_drawn_on_either_side` and
`a_right_to_left_paragraph_with_leading_spaces_wraps_inside_the_box`
(each failed with the old code: a 40 px row start for 0, an indent of
85 px for 15, and of 182 px for the three spaces' 29). Bisim's web box
has no hanging indent at all (its continuation rows start at the edge);
an app that wants that sets `WrappingIndent::None`. Run on Windows on
2026-12-12 against the fork at `f9e7878`: `gpui-base -- input::` 502
pass and the same eight fail. W took the token site's indent the same
way; since the merge (2026-12-14) both sites call `leading_width`.

**Z.** `crates/base/src/input/base/element.rs`, `layout_token_lines`
(2026-12-10). Once any line held an inline element (Bisim's mention
chips and emoji are tokens), every line went through the token layout:
each row shaped bare, with no paragraph direction, one rectangle for a
selection and no tab widening, so A, B and E were lost on lines with no
token at all. A Persian paragraph's row that started with a Latin word
read left to right, its words out of order, and a selection in a mixed
row lit characters not selected. A row no element overlaps is now shaped
as `layout_lines` shapes it (its paragraph's direction,
`paragraph_direction`; `expand_tabs`; a text row, so B's pieces), and a
row that holds an element is laid out as before (its order in a
right-to-left paragraph is W's). Test:
`lines_without_a_token_keep_their_layout_when_another_line_holds_one`:
lines 1 and 2 of a box laid out row for row as without the token on
line 0 (a tab's row and every caret x; the test platform's shaper keeps
glyphs in text order, so the direction itself was seen in Bisim's app).
It failed before (the last caret of a row at the row's width, the tab
not widened). Run on Windows on 2026-12-12 against the fork at
`f9e7878`: `gpui-base -- input::` 503 pass and the same eight fail.
Since the merge with W (2026-12-14), a row of such a line that no
element overlaps is still this text row, and a row holding one is laid
out by W's bidi pieces (`layout_token_row`); W alone laid out every row
of the line by its pieces, with no tab widened. A text row of a line in
an input that draws elements carries its paragraph's direction
(`InputLine::direction`, read from W's masked line), as W's rows do, so
`start_align` reads every row of the line alike.

**AA.** `crates/base/src/input/base/inline_tokens.rs`
(`line_for_direction`), `movement.rs` (`arrows_mirrored`, `reads_rtl_at`,
`text_reads_rtl`) and `element.rs` (`layout_token_lines`), 2026-12-10.
An inline element's text is what the box holds, not what it draws: Bisim's server emoji is `<:name:id>` drawn as a picture. C, G and
`start_align` read a line's direction from its text, so a Persian line
that started with a server emoji read left to right: aligned left, its
arrows not mirrored, a selection collapsing as in an English line, where
the web's box (a picture, no text) reads it right to left. A line's
direction is now read with each shown element's bytes as a neutral, the
same length so offsets hold, for the arrows, the selection's collapse,
the alignment (`layout_token_lines` gives it to the line's rows) and
the direction Z shapes the line's other rows with. A mention chip's text
(`<@id>`) holds no letter and read the same either way; elements that
are not shown (a masked field, a secret presentation) read as text, as
they are drawn. Tests: `test_a_line_reads_without_its_tokens_text` and
`a_line_starting_with_a_token_is_aligned_by_its_own_text` (each failed
before: not mirrored, aligned left). Run on Windows on 2026-12-12 against
the fork at `f9e7878`: `gpui-base -- input::` 505 pass and the same eight
fail. W read a line's direction the same way (`bidi_line`, each element
"!"), and the merge of 2026-12-14 keeps one reading:
`line_for_direction` gives W's `masked_line` (an element and a paragraph
separator as "!", where this patch blanked an element to spaces; both
are neutrals, so every direction read is the same), the arrows and the
selection's collapse read it, and `layout_token_lines` reads the
paragraph's direction from the masked line it lays the rows out with.
The alignment comes from each row's `direction` (W's); this patch's
`LineLayout::reads_rtl`, which carried it before, is gone.

Merged on 2026-12-14 (`night/2026-12-14`, W with X to AA as above), run
on Windows against the fork's `night/2026-12-14` (`f9e7878` with the
baseline lane's commits): `gpui-base` with the filter of S and
`selectable_text` added gives 668 passing (W's 661 and the seven of X to
AA) and the fourteen failing listed under S, and nothing else; every test
of both branches is there by name. `gpui-component`'s lib tests pass
(882), and `cargo clippy -p gpui-base --features gpui-fast,test-support
--lib --tests` reports only W's two upstream `redundant_clone` errors.

**AB.** `crates/component/src/message_scroller.rs`, 2026-12-16.
`MessageScrollerState::scroll_by` forwards a signed pixel step to
`ListState::scroll_by` so a reader can scroll a transcript with the
keyboard. A step up pauses following. At the end the list resumes
following during layout. As for the smooth wheel, the scroller checks
again after that layout to update the jump button. The test
`a_pixel_step_leaves_the_tail_and_a_page_back_to_the_end_follows_it_again`
uses a 400 px viewport and steps of different sizes in both directions.

**AC.** `crates/base/src/input/base/state.rs` and `element.rs`, 2026-12-16.
A textarea may opt in to `caret_on_token_click(true)`. Its click keeps the
caret already placed by the row's hit test on mouse down. This avoids a
second guess at the midpoint on a mixed-direction row. Activation listeners
still run. A double click still selects the whole token. Other inputs and
the default retain single-click selection. Tested both edges of a rendered
token in the textarea beside the default selection test.

**AD.** Single-line text direction, 2026-12-16. In `crates/component/src/input/`,
`Input` forwards an explicit `text_direction` with the alignment. The engine in
`crates/base/src/input/base/` uses it for plain text and neutral inline tokens,
selection, arrows and tab measurement. Resetting to `Auto` restores natural
direction. Code editors, text areas and masked movement keep their own rules.
Expanding tabs uses the fork's `ShapedLine::reposition_glyphs` so the new
layout retains its base and hit testing follows the new glyph positions.

**AE.** Keyboard context menus, 2026-12-16. With `SurfaceGlass`, the focused
`ContextMenu` trigger (`crates/component/src/menu/context_menu.rs`) accepts
Menu or Shift+F10. A nested row handles the key before its list. The menu
opens beside the caret in an input or at the bottom start of the trigger
elsewhere. The pointer and keyboard paths share the dismissal and focus
restoration behavior.

**AF.** Focus rings inside dialogs, 2026-12-16. In
`crates/component/src/dialog/dialog.rs`, the last row of a scrolling body
was clipped exactly at its bottom. With `SurfaceGlass` and no separate
footer, up to one focus ring's width of the existing bottom padding is
now inside the scrolling body's clip. A paint-mask test checks both the
clip and the overall bottom inset. Separate footers sit outside this clip.

**AG.** Centered popup motion, 2026-12-17. With the Bisim surface theme
and the GPUI Fast feature, dialogs, alerts, menus, popovers and tooltips
fade in and scale from 97.8% to full size over 165 ms. A dialog can reverse
into a 95 ms exit. Menus and tooltips still unmount on dismissal. Reduced
motion skips the transition. For a custom panel use
`popover::soft_zoom(id, panel)` inside its positioner. Keep the backdrop
outside it. The fork's `Window::with_center_scale` paints around the final
center while preserving layout and hit targets. See `popup_zoom.rs` and
the dialog, menu and tooltip tests.

## Not patched

Left to the app, or still open:

- Popovers and dropdown menus are placed by GPUI Kit's `Positioner` from
  its own direction, so they open from the trigger's left edge. The app
  passes the corner by its own direction (`Popover::anchor(Anchor::TopRight)`,
  `dropdown_menu_with_anchor(Anchor::TopRight, ..)` when right to left).
- A submenu's chevron points by GPUI Kit's direction, and the key that
  enters a submenu is the one for the side GPUI Kit chose, which can differ
  from where the fork's mirroring draws it.
- Tooltips, `Select`, date pickers, sheets and notifications were not
  checked for right to left.
- `DropdownMenu` takes no gap, so a dropdown hangs 0.25rem under its
  trigger's corner with its frame outside that corner (U gives a button's
  menu the web's frame, not its place).
- A menu's hover colour (GPUI Kit's accent, a grey in Bisim's app, where
  the web lights a row in its primary colour) and a button's sizes stay
  GPUI Kit's: decisions of the app's, not the fork's.

## Using it from the app

The app (`desktop-native`, beside this repo) patches every GPUI Kit crate in
its graph to this checkout, next to the GPUI fork's. Its whole
`[patch.crates-io]` block becomes:

```toml
[patch.crates-io]
gpui-pre = { path = "../gpui-fast/compat/gpui-pre" }
gpui-pre-platform = { path = "../gpui-fast/compat/gpui-pre-platform" }
gpui-pre-macros = { path = "../gpui-fast/compat/gpui-pre-macros" }
gpui-pre-sum-tree = { path = "../gpui-fast/compat/gpui-pre-sum-tree" }
gpui-pre-web = { path = "../gpui-fast/compat/gpui-pre-web" }
gpui-pre-reqwest-client = { path = "../gpui-fast/compat/gpui-pre-reqwest-client" }
# GPUI Kit 0.11.0 compiles its GPUI Fast code paths only under its `gpui-fast`
# feature, which names these crates.io packages; the fork stands in for them
# too (its compat/README.md).
gpui-fast = { path = "../gpui-fast/compat/gpui-fast" }
gpui-fast-platform = { path = "../gpui-fast/compat/gpui-fast-platform" }
gpui-fast-web = { path = "../gpui-fast/compat/gpui-fast-web" }
# Bisim's GPUI Kit fork (branch bisim from v0.11.0, its BISIM.md): every GPUI
# Kit crate the graph uses, at the version the app asks for.
gpui-kit = { path = "../gpui-kit/crates/kit" }
gpui-base = { path = "../gpui-kit/crates/base" }
gpui-component = { path = "../gpui-kit/crates/component" }
gpui-component-macros = { path = "../gpui-kit/crates/component-macros" }
gpui-kit-assets = { path = "../gpui-kit/crates/assets" }
# The fork's own workspace patches these crates.io packages (its root
# Cargo.toml); a patch only applies inside the workspace that declares it, so
# they are carried over here.
async-process = { git = "https://github.com/zed-industries/async-process.git", rev = "0b6d6713570af61806e1e5cb40e0f757cb93fd9d" }
async-task = { git = "https://github.com/zed-industries/async-task.git", rev = "015845a19fc31752c02367567d3b8900a406f9da" }
calloop = { git = "https://github.com/zed-industries/calloop" }
```

The app's dependency stays `gpui-kit = { version = "0.11.0", features =
["gpui-fast"] }`: the path crates are 0.11.0, so the patch matches.
`cargo tree` then shows `gpui-kit`, `gpui-base`, `gpui-component`,
`gpui-component-macros` and `gpui-kit-assets` from `../gpui-kit/crates`. On
Windows Cargo says the `calloop` patch was not used (it is for Linux), and
in a graph with no HTTP client it says the same of `gpui-pre-reqwest-client`;
both are harmless.

### From git, in another app

The same block with git sources instead of paths: the GPUI fork's crates from
`https://github.com/bisim-gg/gpui-fast` and this fork's from
`https://github.com/bisim-gg/gpui-kit`, both on branch `bisim`:

```toml
[dependencies]
gpui-kit = { version = "0.11.0", features = ["gpui-fast"] }

[patch.crates-io]
gpui-pre = { git = "https://github.com/bisim-gg/gpui-fast", branch = "bisim" }
gpui-pre-platform = { git = "https://github.com/bisim-gg/gpui-fast", branch = "bisim" }
gpui-pre-macros = { git = "https://github.com/bisim-gg/gpui-fast", branch = "bisim" }
gpui-pre-sum-tree = { git = "https://github.com/bisim-gg/gpui-fast", branch = "bisim" }
gpui-pre-web = { git = "https://github.com/bisim-gg/gpui-fast", branch = "bisim" }
gpui-fast = { git = "https://github.com/bisim-gg/gpui-fast", branch = "bisim" }
gpui-fast-platform = { git = "https://github.com/bisim-gg/gpui-fast", branch = "bisim" }
gpui-fast-web = { git = "https://github.com/bisim-gg/gpui-fast", branch = "bisim" }
gpui-kit = { git = "https://github.com/bisim-gg/gpui-kit", branch = "bisim" }
gpui-base = { git = "https://github.com/bisim-gg/gpui-kit", branch = "bisim" }
gpui-component = { git = "https://github.com/bisim-gg/gpui-kit", branch = "bisim" }
gpui-component-macros = { git = "https://github.com/bisim-gg/gpui-kit", branch = "bisim" }
gpui-kit-assets = { git = "https://github.com/bisim-gg/gpui-kit", branch = "bisim" }
async-process = { git = "https://github.com/zed-industries/async-process.git", rev = "0b6d6713570af61806e1e5cb40e0f757cb93fd9d" }
async-task = { git = "https://github.com/zed-industries/async-task.git", rev = "015845a19fc31752c02367567d3b8900a406f9da" }
calloop = { git = "https://github.com/zed-industries/calloop" }
```

Then choose one right-to-left model per window. Either the GPUI fork's, for
an app written with physical styles (`pl`, `left`, `flex_row`), as Bisim's:
`window.set_layout_direction(gpui::LayoutDirection::Rtl)`, which mirrors the
whole window; patch I keeps GPUI Kit's own off there. Or GPUI Kit's
(`gpui_base::LayoutDirection::Rtl.set_global(cx)`, or a right-to-left
system), for an app written with GPUI Kit's logical helpers (`ps`, `me`,
`border_s`), leaving the window left to right. In both, every paragraph
still takes its own direction, and Persian text is shaped, selected and
edited correctly.

## Syncing with a new GPUI Kit release

1. `git fetch upstream --tags` (`upstream` is longbridge/gpui-kit; in a
   fresh clone of the fork, add it first with
   `git remote add upstream https://github.com/longbridge/gpui-kit.git`).
2. Start the new branch from the release's tag and replay the patches on it:
   `git rebase --onto v<new> v0.11.0 bisim` (or a new branch from the tag
   and `git cherry-pick v0.11.0..bisim`). Each patch is one small commit, and
   `git grep -n "Bisim:"` shows where they sit.
3. Drop a patch upstream has taken in some form; C and D are the likely
   ones. Re-read A and B against the new `layout_lines` and
   `layout_range_corners`.
4. Match the GPUI pins: GPUI Kit pins its GPUI snapshots exactly (root
   `Cargo.toml`, `gpui-pre`, `gpui-fast`); Bisim's GPUI fork's `compat/`
   crates must carry those versions, or the app's patch is not used.
5. Bump the app's `gpui-kit` version to the release, so the path crates
   match it, and update this page's table and block.
6. Build the app, check `cargo tree` for the path crates and no unused GPUI
   Kit patch, and run GPUI Kit's tests against the fork (below).

## Testing against Bisim's GPUI fork

GPUI Kit's own workspace builds against crates.io GPUI, where A and B do not
compile. Its tests run against the fork with the patches given on the
command line, which leaves the repo's files alone (`Cargo.lock` aside:
`git checkout Cargo.lock` after):

```sh
F=../gpui-fast/compat
cargo test -p gpui-base --features gpui-fast,test-support --lib \
  --config "patch.crates-io.gpui-pre.path=\"$F/gpui-pre\"" \
  --config "patch.crates-io.gpui-pre-platform.path=\"$F/gpui-pre-platform\"" \
  --config "patch.crates-io.gpui-pre-macros.path=\"$F/gpui-pre-macros\"" \
  --config "patch.crates-io.gpui-pre-sum-tree.path=\"$F/gpui-pre-sum-tree\"" \
  --config "patch.crates-io.gpui-pre-web.path=\"$F/gpui-pre-web\"" \
  --config "patch.crates-io.gpui-pre-reqwest-client.path=\"$F/gpui-pre-reqwest-client\"" \
  --config "patch.crates-io.gpui-fast.path=\"$F/gpui-fast\"" \
  --config "patch.crates-io.gpui-fast-platform.path=\"$F/gpui-fast-platform\"" \
  --config "patch.crates-io.gpui-fast-web.path=\"$F/gpui-fast-web\"" \
  --config 'patch.crates-io.async-process.git="https://github.com/zed-industries/async-process.git"' \
  --config 'patch.crates-io.async-process.rev="0b6d6713570af61806e1e5cb40e0f757cb93fd9d"' \
  --config 'patch.crates-io.async-task.git="https://github.com/zed-industries/async-task.git"' \
  --config 'patch.crates-io.async-task.rev="015845a19fc31752c02367567d3b8900a406f9da"' \
  -- input:: scrollbar theme
```

Run on Windows on 2026-11-30 against the fork, `v0.11.0` itself fails nine
of these 557 tests (folding, the active line, gutter typography, the left
scrollbar's overview ruler, an inline token hover, a cached parent, two
scroll bounce tests and a scrollbar drag); with the patches the same nine
fail and nothing else. Unpatched `v0.11.0` against crates.io `gpui-fast`
0.1.19 (no `--config`) fails the same nine on Windows, so they are neither
these patches' nor Bisim's GPUI fork's. `gpui-component`'s `theme`, `scroll` and
`message_scroller` tests pass (126). `cargo clippy -p gpui-base -p
gpui-component` with the `gpui-fast` features and the same patches is
clean. Neither GPUI Kit's default configuration nor C and D alone against
crates.io GPUI was compiled, and D has no test of its own.

With G, run on 2026-12-01 against the fork's `text` branch
(`F=../gpui-fast-text/compat`): 560 tests, the same nine fail and nothing
else.

With K, run on 2026-12-03 against the fork's smooth wheel before Bisim
Glide (`F` the `compat` of a worktree at it; that state now lies inside the
fork's `a1d4d0f`, which folds its first smooth wheel commits into one):
`gpui-component`'s `theme`, `scroll` and
`message_scroller` tests pass (128, K's two included), and `cargo clippy
-p gpui-component --features gpui-fast,test-support --lib --tests` is clean.
`gpui-base`, which K does not touch, run with `scroll_bounce` added to the
filter: 588 tests, the same nine fail, and four list tests of
`scroll_bounce::tests` that the filter above never ran
(`list_stretches_only_the_distance_past_either_edge`,
`phaseless_wheel_scrolls_back_right_after_bouncing` and the two
`trackpad_..._between_frames_does_not_bounce_in_the_middle`). They fail the
same without K, and they fail on unpatched `v0.11.0` against crates.io
`gpui-fast` 0.1.19 too (run on Windows on 2026-12-07, `-- scroll_bounce`, no
`--config`: 32 pass, these four and the nine's two input scroll bounce tests
fail), so they are upstream's, not K's or Bisim's GPUI fork's.

With K's tests made independent of the glide's shape, run on 2026-12-04
against the fork with Bisim Glide written but the wheel still on the curve
before it (also inside `a1d4d0f`): `gpui-component`'s `theme`, `scroll` and
`message_scroller` tests pass (128), and clippy as above is clean.

With K's chrome in views of its own, run on 2026-12-04 against the fork at
`5a34aa1`, where Bisim Glide drives the wheel: `gpui-component`'s `theme`,
`scroll` and `message_scroller` tests pass (132, the chrome's four
included), and clippy as above is clean. Run again on 2026-12-04 against
the fork at `6320357`, after its review fixes: the same 132 pass,
`gpui-shell`'s integration tests pass (9), and `gpui-base` with the filter
above gives 588 tests with the same thirteen failing (the nine and the four
`scroll_bounce` list tests).

**H.** `crates/component/src/menu/popup_menu.rs`. Two things a Persian
context menu showed. A submenu's `anchored` element is placed where it is
laid out, and in a window Bisim's GPUI fork lays out right to left the
fork mirrors where it sits (the row's right end) and its child's left
offset, but keeps its anchor. GPUI Kit's own direction stays left to right
there, so a menu by the window's right edge, where a Persian menu usually
is, took the flip meant for a left-to-right one (no room on the right) and
its submenu landed on top of it. `update_submenu_menu_anchor` now asks the
window (`Window::layout_direction`, the fork's): mirrored, a submenu opens
on the left and flips to the right only without room there.
`submenu_placement` holds what the element gets, the pair that lands on
that side once mirrored; `submenu_anchor` keeps the physical side, which
Left and Right and the parent's side read, so Left opens a submenu on the
left. The flip to the right in a mirrored window was worked out, not seen:
no menu of Bisim's app with a submenu sits near the left edge in Persian.

The second commit adds `PopupMenu::submenu_element(label, render, ...)`, a
submenu whose row the application draws whole, the chevron included, as
`PopupMenuItem::element` draws an item's; `label` still names it. Bisim's
menus draw every row themselves (14 px, medium, 32 px tall, the icon at
the end, as Discord's), and GPUI Kit's submenu row was shorter and
lighter beside them. The rows are kept by the submenu's entity, so
`PopupMenuItem::Submenu` keeps its shape.

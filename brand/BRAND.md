# Rustbeam

**Forged for speed.**

A keyboard launcher for Windows, written in Rust. One keystroke, a beam of light, and you're there.

## Name

*Rust* — the language it's built in: metal, made fast.
*Beam* — a straight, instant line from thought to app.

Write it as **Rustbeam**: one word, capital R only. Never "RustBeam" or "Rust Beam".

## Logo

![Rustbeam logo](logo.svg)

**Ember crystal**: a gem cut from rusted copper, in four facets. Light falls from the top left,
so the facets run from bright ember down to deep oxide. Rust, literally, made into something sharp.

- Source: [`logo.svg`](logo.svg). In the app it is drawn in code by `logo()` in `src/main.rs`, with the same points.
- Inside the launcher the mark is drawn at about 85% strength, so it never competes with the search field.
- No tile behind it: the mark sits straight on the dark window.
- Clear space: at least a quarter of the mark's width on every side.
- Don't recolour the facets, change where the light comes from, or put it on light backgrounds.

## Colour

Copper for the mark, greys for everything else. App icons carry the colour in the list.

| Name     | Hex       | Use                                   |
|----------|-----------|---------------------------------------|
| Ember    | `#F4A26B` | Logo, top-left facet                  |
| Rust     | `#E8613A` | Logo, top-right facet; the accent     |
| Copper   | `#B8432A` | Logo, bottom-left facet               |
| Oxide    | `#7E2A1A` | Logo, bottom-right facet              |
| Graphite | `#1C1C1E` | Window background (with frosted blur) |
| Steel    | `#323236` | Selected row, raised surfaces         |
| Ash      | `#8C8C92` | Secondary text, section labels        |
| Chalk    | `#F0F0F2` | Primary text                          |

## Type

Segoe UI on Windows: Semibold for names and labels, Regular for everything else.
Sentence case everywhere ("Add to Favorites" is the exception: action names use title case).

## Voice

Short, plain, quick. Say what happens: "Open Application", not "Launch your app now!".
No exclamation marks, no jargon.

# Rustbeam

**Forged for speed.**

A keyboard launcher for Windows, written in Rust. One keystroke, a beam of light, and you're there.

## Name

*Rust* — the language it's built in: metal, made fast.
*Beam* — a straight, instant line from thought to app.

Write it as **Rustbeam**: one word, capital R only. Never "RustBeam" or "Rust Beam".

## Logo

![Rustbeam logo](logo.svg)

A hex nut, the most basic piece of metal hardware, split diagonally by a beam of light.
The upper-left facet catches the light; the lower-right falls into shade. No tile, no colour:
the mark sits straight on the dark window, in greys.

- Source: [`logo.svg`](logo.svg). In the app it is drawn in code by `logo()` in `src/main.rs`, with the same points.
- Inside the launcher the mark is shown dimmed (about 55% opacity), so it never competes with the search field.
- The beam gap is 8% of the mark's width and always runs bottom-left to top-right.
- Clear space: at least a quarter of the mark's width on every side.
- Don't colour the mark, swap the light and dark facets, or put it on light backgrounds.

## Colour

All grey. App icons are the only colour on screen.

| Name     | Hex       | Use                                   |
|----------|-----------|---------------------------------------|
| Silver   | `#D6D6DB` | Logo light facet                      |
| Iron     | `#84848A` | Logo dark facet                       |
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

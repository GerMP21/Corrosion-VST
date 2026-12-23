# Design


## Context

`industrial_vfader` centres the thumb on the end of the fill (`thumb_y = track_bottom − fill_height`), so at either end half the thumb hangs outside the track, over the text painted just beyond it. The drag maps the pointer over the whole track height. The header's vertical faders (`vfader_global`) draw a fill and no thumb, so they aren't affected.

## Goals / Non-Goals

**Goals:** label and value readable at every value; the thumb under the pointer while dragging.

**Non-Goals:** moving labels, resizing faders or the panels; the horizontal faders and the knobs.

## Decisions

1. **Shorten the travel, not the track.** The thumb's centre moves between `track_top + thumb/2` and `track_bottom − thumb/2`. The layout doesn't change, so no panel moves. Moving the text away instead would make every vertical fader taller.
2. **One mapping for drawing, dragging and clicking**: a pair of functions, value to y and y to value, shared by the three. Today the drag and click code is written twice.
3. **The fill still ends at the thumb's centre**, so an empty fader shows a sliver of fill behind the thumb instead of none.

## Risks / Trade-offs

- [A drag moves the value slightly faster per pixel, as the travel is shorter by one thumb height, about 13 % of the track] → accepted; the ends are still reached because the pointer is clamped.
- [Every image with a vertical fader changes a little] → retake them in one go, and check that nothing but the thumbs moved.

## Measurements

Before the change: see Context. After: filled in during apply.

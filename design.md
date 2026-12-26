# Phonaris desktop design

[Original board](design.svg) · 2400 × 3430 px. Each 800 px column describes one complete identity. The white page, dates and hardware photographs present the collection. Use the player samples in the lower half for app surfaces.

| Theme | Surface | Text | Active | Secondary |
| --- | --- | --- | --- | --- |
| 01 Contemporary Hi-Fi · 2026 | #151918 | #F5F7F5 | #96D9BD | #B7C0BD |
| 02 Vintage Hi-Fi · 1976 | #EFE9DC | #241F19 | #AE300F needle | #FFDC96 dial |
| 03 Millennium Hi-Fi · 2001 | #0B141B | #E1F2FE | #A4DBF9 | #B5CBD8 |

Contemporary is the initial selection. Let people preview all three during setup. Remember the choice independently of the Spotify account. A future settings page can use the same selector.

## Identity and type

Use the supplied vector lockups and emblems in [assets](assets/). At small sizes use a 24 px high emblem with at least 12 px clearance. Keep the artwork proportional. The panel, dial and key assets contain only the fixed hardware. Draw text, playback position and key state at runtime.

Entries give family, weight, size/line height and tracking in desktop pixels.

| Role | Contemporary | Vintage | Millennium |
| --- | --- | --- | --- |
| Current title | Manrope 500 32/40 −1 | Fraunces 600 34/40 −0.5 | PH-7 Regular 28/36 0 |
| Artist and album | Manrope 500 16/24 0 | Archivo 400 16/24 +0.2 | Michroma Regular 17/24 +0.2 |
| Controls | Manrope 600 14/20 0 | Archivo Narrow 600 13/20 +1.4 | Michroma Regular 12/20 +0.8 |
| Time and index | Saira 500 16/24 0 | Barlow Condensed 600 18/24 +0.45 | M PLUS 1 Code Medium 16/24 0 |

[Font files and licenses](assets/fonts/) come from [Google Fonts](https://github.com/google/fonts/tree/main/ofl). The board supplies PH-7 as outlined samples only. Use a 5 × 7 grid for supported display characters and Michroma for the entire title when a character is missing. Preserve original case in lists.

## Compact player

The reference is 704 × 264 px. Keep a single-line title. Truncate the album before the artist. Align Queue left, transport centrally and output right. Give every control at least 40 × 40 px and leave 4 px between targets.

- **Contemporary** uses 28 px side insets. Center a continuous ruler at y = 123 with a mint playhead, times below and a hairline at y = 187. Extend the seek target 20 px on either side of the ruler center.
- **Vintage** uses a brushed face, spaced uppercase labels, a 652 × 86 amber dial at (26, 95) and beveled keys. Align each minute with a long tick. Reserve Fraunces for the current title.
- **Millennium** places an inset display at (8, 8), a seven-segment elapsed clock on the right, a segmented position bar below and a dark key strip starting at y = 185. Use uppercase control labels.

At 360 × 80 px keep the emblem, title, clock, play/pause and next. Use 16 px semibold titles for Contemporary and Vintage, 17 px Michroma for Millennium and 14 px clocks.

## Open queue

Use 48 px rows with fixed index and duration columns. Leave at least 24 px between title and artist. Ellipsize long text. Distinguish the playing marker from the 2 px keyboard focus outline. Match the marker to the active color. Vintage uses Archivo 500 for rows and 600 for the playing track. Arrow keys move focus, Enter starts the focused track and Space toggles playback.

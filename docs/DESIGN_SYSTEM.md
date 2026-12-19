# TokTock display guide

The compact view puts today's total, the week so far, and the month so far in one frame. The last row of content shows the top two models for the week and the remaining share. Press `Enter` to open **Overview**.

## The two logos

At the default size of 76 columns by 5 rows, the two initial letters take three rows beside the totals. In **Overview**, the full wordmark uses a 61-column, eight-pixel-high pattern. A one-column, half-row offset creates its shadow. The block characters `▀`, `▄`, and `█` fit both layers into five text rows.

Version 0.1.2 adds a violet, blue, and cyan gradient that moves to the right. One cycle takes eight seconds. The shading rises and falls every four seconds. The gradient scales to each logo's width so both initial letters see the full range of colors. Truecolor varies the shadow as well. In 256 colors the face uses five shades and the shadow stays still.

- To stop the effect, press `4` and choose **Animate logo** below **Color depth**. Press `Space` and then `s` to save. You can also set `animate_logo = false` under `[ui]`.
- ASCII borders, `TERM=dumb`, monochrome, `NO_COLOR`, and 16-color modes keep the logo still. ASCII uses `#` for the letters. Monochrome drops the shadow and keeps bold text, brackets, underlines, and selection marks.
- When the logo is visible, the event loop schedules one frame every 125 ms. It uses the existing terminal event poll. Ratatui compares successive buffers and writes changed cells. Animation never requests a scan, reads the database, changes the mouse area, or resets the idle timer.
- Hidden logos, other views, and disabled animation have no animation deadline. Focus loss pauses the clock on terminals that report it. Returning to the window resumes the effect. Ordinary status, scan, and input updates still work.

## How the layout adapts

| Columns × rows | Default layout |
|---|---|
| 76 × 5 | TT, three totals, model shares, last scan time, and key hints |
| 60 × 5 | TT if the values fit beside it |
| 47 × 5 | Three columns with a single row of shares |
| 46 × 8 | Three columns with a separate bar for each share |
| 30 × 8 | One period per row, values aligned to the right, short bars for shares |
| 19 × 8 | Three totals, three shares, `Enter` and `q` |
| 35 × 4 | One line of totals and one line of shares |
| 12 × 5 | Short period labels and three totals with units |
| 12 × 3 | A resize prompt if the totals cannot fit |

The short labels **D**, **W**, and **M** stand for **Today**, **Week**, and **Month**. When a value would lose digits or its unit, TokTock first tries an automatic unit. If it still cannot fit, the dashboard asks for more space. Below 12 columns or 3 rows, even the prompt can be cut off.

Detail views use at most 96 columns and 26 rows. **Overview** needs at least 70 columns and 23 rows for the full logo. Smaller windows keep more room for data. The application preserves both ends of a long model name and marks the omitted middle with `~`.

## Color and reading order

| Meaning | Dark theme | Light theme |
|---|---|---|
| Background | #151329 | #F8F7FF |
| Period background | #231E44 | #EAE7FE |
| Text and exact counts | #F3F1FF | #1A1434 |
| Time and axis labels | #B2AFD3 | #4D4868 |
| Frame and empty bar | #7268CB | #7566B0 |
| Today and selected interval | #C2F677 | #385D03 |
| Week | #7BB1FF | #204DA3 |
| Month | #BC9BFF | #5834A7 |
| Hints and tall peaks | #A9EBFF | #075269 |
| Keys and warnings | #FFD372 | #8C3E02 |
| Errors | #FF8980 | #AB222C |

Period colors stay with their labels when you reorder them. Models and providers use blue, violet, lime, and cyan in rank order. Match a bar to a name by position or by the percentage. Small positive shares under 0.5% appear as `<1%`. Independently rounded percentages can sum to 99% or 101%.

The history chart uses violet, blue, and cyan in order of height. **Overview** uses up to four rows and **Trend** up to five. When columns run out, adjacent time buckets share a column. The arrow keys still select individual buckets. An underline marks the selection and `>` identifies the value row.

In the 0.1.2 Linux terminal tests, the lowest measured contrast ratios on alphanumeric cells were 6.92 to 1 in dark truecolor and 6.35 to 1 in light truecolor. With the test terminal's 256-color palette the minima were 6.92 and 4.94 to 1. These results exclude decorative blocks and borders. The user's terminal defines the 16-color palette.

## Interaction

On terminals that report mouse movement, the pointer opens **Overview** when it enters the compact frame. The keyboard works independently of hover. Unpinned details close after eight idle seconds by default. Editing settings, entering dates, pinning the view, or losing focus suspends that countdown. In **Settings**, use the arrow keys or `Tab` to move. A failed save keeps your edits visible so you can correct them.

## Design and verification

The 0.1.0 dashboard used similar gray text for labels and controls. Trend bars and model shares also looked alike. Version 0.1.1 introduced period colors, TT beside the counts, and the large wordmark in **Overview**. It reserved space for names and percentages before adding bars. The same measurements and lettering carry over to 0.1.2.

We used [UI/UX Pro Max 2.15.0](https://github.com/nextlevelbuilder/ui-ux-pro-max-skill/tree/0e3b53b6ee21e4c5e7c2b8a0a2daf55238f98eb2) in a separate development folder. The pixel typography, contrast, and chart searches informed the stepped letters and the single-row share bar. The reduced and continuous motion guidance led to one moving element, a stop control, and static fallbacks.

```sh
s=.agents/skills/ui-ux-pro-max/scripts/search.py
python3 "$s" "playful developer analytics dashboard" --design-system -p TokTock
python3 "$s" "playful data visualization monitoring" --design-system -p TokTock
python3 "$s" "retro pixel typography" --domain style -n 2
python3 "$s" "vibrant playful color contrast" --domain style -n 2
python3 "$s" "color independent identification" --domain ux -n 2
python3 "$s" "proportions stacked percentage" --domain chart -n 2
python3 "$s" "motion accessibility reduced continuous animation" --domain ux -n 3
```

See the [acceptance tests](ACCEPTANCE.md) for the terminal checks and [resource measurements](PERFORMANCE.md) for the cost of idle animation.

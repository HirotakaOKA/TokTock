# TokTock display guide

The compact view puts today's total, the week so far, and the month so far in one frame. The last row of content shows the top two models for the week and the remaining share. Press `Enter` to open **Overview**.

## Reading the Codex meter

Version 0.2.0 uses the top edge of the compact frame for a single meter. The title, calendar totals, weekly model shares and right-hand scan time retain their roles. **Codex 7d** identifies the source and the length of the official window. **Week** below it remains a local calendar total. The meter stays independent of the filters.

- One percentage drives both the number and the filled length. At a width of 25 cells the 68% reading fills exactly 17. Unicode uses eighths of a cell. ASCII uses `#` and `.` rounded to whole cells. Read the number for the exact percentage.
- Below the warning threshold the meter uses the hint color. It turns amber with `!` at 70% and coral with `!!` at 90% by default. On light backgrounds the existing darker cyan, orange and red fills keep contrast. The marks and numbers work without color. Warnings never imply permission or denial.
- Missing values have `--` and no fill. `OFF`, `UNKNOWN` and `STALE` are distinct. On narrow screens the scan time, long label, bar and lettering can give way to the percentage and state. The token rows are still present at 12 × 5 for the test totals.
- **Overview** puts the account reading between totals and trend. Each supplied window has its own time and countdown. Narrow layouts wrap the time onto extra rows. `l` and the clickable **l Refresh** label request a fresh reading. The mouse target follows the current title after every resize.
- The existing logo remains the only moving graphic. A visible countdown updates from the local clock while focused. An off-screen countdown needs no timer-driven redraw. Crossing a reset or age threshold updates freshness even in compact mode.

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

For 0.2.0 we measured the percentage digits at 68%, 74% and 100% in the running compact view. Minimum contrast on the dark and light backgrounds was 7.90 to 1 and 6.59 to 1 in truecolor. It was 7.36 to 1 and 4.94 to 1 in the emulated 256-color palette. Monochrome ASCII kept all three number and punctuation states with default foreground and background.

## Interaction

On terminals that report mouse movement, the pointer opens **Overview** when it enters the compact frame. The keyboard works independently of hover. Unpinned details close after eight idle seconds by default. Editing settings, entering dates, pinning the view, or losing focus suspends that countdown. In **Settings**, use the arrow keys or `Tab` to move. A failed save keeps your edits visible so you can correct them.

## Design and verification

The 0.1.0 dashboard used similar gray text for labels and controls. Trend bars and model shares also looked alike. Version 0.1.1 introduced period colors, TT beside the counts, and the large wordmark in **Overview**. It reserved space for names and percentages before adding bars. The same measurements and lettering carry over to 0.1.2 and 0.2.0.

We used [UI/UX Pro Max 2.15.0](https://github.com/nextlevelbuilder/ui-ux-pro-max-skill/tree/0e3b53b6ee21e4c5e7c2b8a0a2daf55238f98eb2) in a separate development folder. The pixel typography, contrast, and chart searches informed the stepped letters and the single-row share bar. The reduced and continuous motion guidance led to one moving element, a stop control, and static fallbacks.

For 0.2.0 we searched the chart and UX catalogs again. The proportional chart guidance led to a single filled track with the percentage printed alongside it. The color-only accessibility check led to numeric and punctuation cues. The live badge guidance kept the summary in context while details stay one action away.

```sh
s=.agents/skills/ui-ux-pro-max/scripts/search.py
python3 "$s" "playful developer analytics dashboard" --design-system -p TokTock
python3 "$s" "playful data visualization monitoring" --design-system -p TokTock
python3 "$s" "retro pixel typography" --domain style -n 2
python3 "$s" "vibrant playful color contrast" --domain style -n 2
python3 "$s" "color independent identification" --domain ux -n 2
python3 "$s" "proportions stacked percentage" --domain chart -n 2
python3 "$s" "motion accessibility reduced continuous animation" --domain ux -n 3
python3 "$s" "progress to goal percentage" --domain chart -n 2
python3 "$s" "color not only" --domain ux -n 1
python3 "$s" "live badge count" --domain ux -n 1
```

See the [acceptance tests](ACCEPTANCE.md) for the terminal checks and [resource measurements](PERFORMANCE.md) for the cost of idle animation.

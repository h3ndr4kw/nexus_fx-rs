# Places sidebar of the File Explorer: visual ledger

The owner's picture of 2026-12-26 (the sidebar of Arke) against the File Explorer, looked at in the real app with a
throwaway home: Herdr (sans serif, standard rows) in a window 1180 x 720, and Light (monospace, large rows) in
windows 800 x 500 and 1180 x 720, at 125%; and Herdr at exactly 100% (the zoom of the app at 0.8).

## 1. As in the picture

- `Home`, `Favorites` and `This PC`, in this order, each with its icon.
- The folders of the user as tiles, three to a row, the icon above the name; pinned folders as rows below them.
- A drive: its name, what is free at the right edge, and a thin bar under the name.
- The sidebar lies on what is behind the pane, with no card.

## 2. Not as in the picture

- No `Network`, no arrows that open a folder in place, no icons at the bottom, no row for the user's own folder
  (`Home` is that folder): agreed with the owner before it was built.
- No Paste button, sort menu or grid in the pane: agreed too.
- The colours are those of the theme.

## 3. Seen working

- A click on `Downloads` opened it in the pane and lit the tile.
- The menu of a pinned folder: `Open`, `Unpin from Sidebar`.
- The tooltip of a drive: `C:\ · 10 GB free of 149 GB`.
- The bar of C, 93% full, is red; the one of D is not.
- A OneDrive folder made while nobody touched the window came by itself within 11.5 s. The first build did not do
  that: the timer rang a little before the numbers were due, and nothing asked again.
- At 100% the tiles stand three to a row. The first build put two in a row there, as the review found.
- In the smallest window the sidebar scrolls and the pane keeps Name, Modified and Size.

## 4. Measured and not tried

`Music` and `Videos`, made while the app ran, had not come after 11.5 s, and were there after a restart. The likely
reason is that Windows remembers a missing standard folder for as long as a program runs; this was not looked into.

**Not tried on screen:** a drive that does not answer (a test has one), a network drive, dragging the edge (a test
does it), and Linux.

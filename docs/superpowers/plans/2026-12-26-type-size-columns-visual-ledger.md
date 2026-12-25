# Type and Size columns: visual ledger

The owner's picture of 2026-12-25 (the list of Arke) against the File Explorer, looked at in the real app with a
throwaway home: Herdr and Light, both fonts, two panes in windows 946, 1166 and 1536 wide.

## 1. As in the picture

- Name, the date, Type, Size, in this order; the date and the type from the left, the size at the right edge.
- `Folder`, `Application`, `Application extension`.
- The size of a folder is what it holds; `38 MB`, `4.1 MB`, `96 B`.
- The size is as large as a name and brighter than the date.

## 2. Not as in the picture

- The date keeps its form (`Dec 25 23:55`) and its head `Modified`: they were not asked for.
- No lines between the heads: the columns cannot be dragged.
- A type that is too long ends in an ellipsis. `Application extension` fits in two panes of a window 1536 wide
  in the monospace font; in one 1166 wide it is cut there.
- Two panes in a window 946 wide have no Type column.

## 3. Not in Dart

The Type column, the order of the columns, the form of the sizes (`39 KB` for `39.1 KB`), and the size of
folders, where Dart writes `[DIR]`. Status bar and messages keep Dart's form.

## 4. Measured and not tried

Three folders of projects, about 60 GB, were counted in 1.3 s on the owner's computer, most likely with their
lists in memory from the builds before. **Not tried:** a real node, a network drive, and a slow disk.

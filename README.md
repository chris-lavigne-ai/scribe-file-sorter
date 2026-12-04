# Scribe File Sorter

Tidies a folder by moving its loose files into the right sub folders, by file type.
**It only moves files. It never deletes or overwrites anything.**

## How to use

1. Open `Scribe File Sorter.exe`.
2. Pick the folder to tidy (e.g. `G:\Shared drives\Scribe Workspace\Scribe Master Folder\Scribe Nurture`) and press **Look at folder**.
3. Each file type found (`.bin`, `.pdf`, `.xlsx`, …) gets a row with a suggested destination:
   - **Suggested** means that sub folder already holds the most files of that type (it looks two levels down).
     In Scribe Nurture this gives `.bin` → *Nurture Chip Splitting*, `.pdf` → *Scribe Intellicut Design Files*,
     `.xlsx` → *Scribe Nurture Lists*.
   - **Your choice from last time** is used once you have moved that type in that folder before.
   - Types with no obvious home (e.g. `.saf`) start unticked. Pick a folder or name a new one to move them.
   This section folds away once every type has a folder.
4. Under **Jobs**, tick the jobs that are finished. Files are grouped by their name up to the job
   number, so every `Nurture 2372 …` file (its `.bin`, `.saf`, `.xlsx`, `.pdf`) is one job.
   - **Select jobs not changed in N days** ticks every job whose files have all been left alone that long.
   - Jobs changed more recently show their date in amber, as they may still be in use.
   - **Search for many jobs at once:** type or paste job numbers separated by spaces, commas or new lines
     (a column pasted from Excel works), e.g. `2300 2302 2307`. `2300-2320` lists a range, and words like
     `FF` search the file names. Numbers with no matching job are listed as *Not found*.
     Then **Tick all shown** ticks just those jobs. Jobs ticked earlier stay ticked while hidden.
   - Shift-click ticks a range of rows.
   - A file whose type has no folder stays where it is.
5. Press **Move N files**, check the summary, and confirm.
6. Changed your mind? **Undo this move** puts everything back.

## Safety

- Only files sitting directly in the chosen folder are touched. Files already in sub folders are left alone.
- If a file of the same name is already in the destination, the moved file is saved as `name (2).ext`.
  The existing file is never replaced (Windows `MoveFileEx` without the replace flag).
- Office lock files (`~$…`), `desktop.ini` and `Thumbs.db` are ignored.
- Every move and undo is logged to `%APPDATA%\Scribe File Sorter\move-log.csv`.

## Building

```powershell
cargo test
cargo build --release
```

Branding: `assets/logo.svg` (header wordmark), `assets/scribe-logo-square.png` (window icon),
`assets/scribe.ico` (built from both PNGs; embedded as the .exe icon by `build.rs`).

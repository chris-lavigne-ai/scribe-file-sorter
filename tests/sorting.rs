use sorter::*;
use std::fs;
use std::path::Path;

fn put(p: &Path, body: &str) {
    fs::create_dir_all(p.parent().unwrap()).unwrap();
    fs::write(p, body).unwrap();
}

/// A small copy of the Nurture folder's shape.
fn nurture() -> tempfile::TempDir {
    let t = tempfile::tempdir().unwrap();
    let r = t.path();
    put(&r.join("Nurture 2328 Top Letters-1-250.bin"), "bin1");
    put(&r.join("Nurture 2328 Top Letters-251-500.BIN"), "bin2");
    put(&r.join("Design A.pdf"), "pdf1");
    put(&r.join("List.xlsx"), "xl1");
    put(&r.join("sig.saf"), "saf");
    put(&r.join("~$List.xlsx"), "lock");
    put(&r.join("desktop.ini"), "ini");
    put(&r.join("Nurture Chip Splitting/Nurture Cards/old.bin"), "x");
    put(&r.join("Nurture Chip Splitting/old2.bin"), "x");
    put(&r.join("Scribe Intellicut Design Files/Used 4 Card Designs/a.pdf"), "x");
    put(&r.join("Scribe Nurture Lists/Step 1/a.xlsx"), "x");
    put(&r.join("Scribe Nurture Lists/Step 1/b.xlsx"), "x");
    put(&r.join("Scribe Nurture Lists/Step 1/c.pdf"), "x");
    fs::create_dir_all(r.join("Autograph Sig files")).unwrap();
    t
}

#[test]
fn scan_groups_loose_files_and_learns_homes() {
    let t = nurture();
    let s = scan(t.path()).unwrap();
    let exts: Vec<_> = s.groups.iter().map(|g| (g.ext.as_str(), g.files.len())).collect();
    assert_eq!(exts, vec![("bin", 2), ("pdf", 1), ("saf", 1), ("xlsx", 1)]);
    assert_eq!(s.subfolders.len(), 4);
    assert_eq!(s.learned_home("bin").unwrap().0, "Nurture Chip Splitting");
    assert_eq!(s.learned_home("xlsx").unwrap().0, "Scribe Nurture Lists");
    // Lists has 1 pdf, Intellicut has 1 pdf: tie goes A to Z... both 1, Scribe Intellicut < Scribe Nurture
    assert_eq!(s.learned_home("pdf").unwrap().0, "Scribe Intellicut Design Files");
    assert!(s.learned_home("saf").is_none());
}

#[test]
fn move_never_overwrites() {
    let t = nurture();
    let r = t.path();
    let dest = r.join("Nurture Chip Splitting");
    put(&dest.join("Nurture 2328 Top Letters-1-250.bin"), "already here");
    let to = move_into(&r.join("Nurture 2328 Top Letters-1-250.bin"), &dest).unwrap();
    assert_eq!(to, dest.join("Nurture 2328 Top Letters-1-250 (2).bin"));
    assert_eq!(fs::read_to_string(dest.join("Nurture 2328 Top Letters-1-250.bin")).unwrap(), "already here");
    assert_eq!(fs::read_to_string(&to).unwrap(), "bin1");
    assert!(!r.join("Nurture 2328 Top Letters-1-250.bin").exists());
}

#[test]
fn move_makes_new_folder_and_undo_puts_back() {
    let t = nurture();
    let r = t.path();
    let src = r.join("sig.saf");
    let to = move_into(&src, &r.join("SAF")).unwrap();
    assert!(to.exists() && !src.exists());
    let (back, failed) = undo(&[Moved { from: src.clone(), to: to.clone() }]);
    assert!(failed.is_empty());
    assert_eq!(back[0].to, src);
    assert_eq!(fs::read_to_string(&src).unwrap(), "saf");
    assert!(!to.exists());
}

#[test]
fn folder_names_are_checked() {
    assert!(folder_name_problem("PDF").is_none());
    assert!(folder_name_problem("Scribe Nurture Lists").is_none());
    assert!(folder_name_problem("").is_some());
    assert!(folder_name_problem("a/b").is_some());
    assert!(folder_name_problem("..").is_some());
    assert!(folder_name_problem("bad.").is_some());
}

#[test]
fn rules_are_remembered_per_folder() {
    let t = tempfile::tempdir().unwrap();
    let p = t.path().join("settings.json");
    let mut c = config::Config::default();
    c.set_rule(Path::new(r"G:\Work\Nurture\"), "bin", "Chips");
    c.save_to(&p).unwrap();
    let c = config::Config::load_from(&p);
    assert_eq!(c.rule(Path::new(r"g:\work\nurture"), "bin").map(String::as_str), Some("Chips"));
}

#[test]
fn job_key_from_real_names() {
    let k = |n: &str| batch_key(n).0;
    assert_eq!(k("Nurture 2372 FF Top Letters-1-250.bin"), "Nurture 2372");
    assert_eq!(k("Nurture 2372 FF - PERSONALIZED_OPENING filled v2.xlsx"), "Nurture 2372");
    assert_eq!(k("Nurture 2372 REDO NEW Letters.saf"), "Nurture 2372");
    assert_eq!(k("Nurture 2366 - 4 Card_Reordered.pdf"), "Nurture 2366");
    assert_eq!(k("Nurture 2313 Bin 2 REDO Top Letters-1-117.bin"), "Nurture 2313");
    assert_eq!(batch_key("Nurture 2313 Bin 2.bin").1, Some(2313));
    // No job number: the file is its own job.
    assert_eq!(batch_key("Signature.saf"), ("Signature".to_string(), None));
}

#[test]
fn scan_groups_files_into_jobs() {
    let t = tempfile::tempdir().unwrap();
    let r = t.path();
    for n in ["Nurture 2372 FF Top Letters-1-250.bin", "Nurture 2372 FF NEW Letters_250-001.saf", "Nurture 2372 FF - filled.xlsx",
              "Nurture 2300 Top Letters-1-250.bin", "Nurture 2300 Return Envelopes-1-250.bin", "notes.pdf"] {
        put(&r.join(n), "x");
    }
    let s = scan(r).unwrap();
    let jobs: Vec<_> = s.batches.iter().map(|b| (b.key.as_str(), b.files.len())).collect();
    assert_eq!(jobs, vec![("Nurture 2300", 2), ("Nurture 2372", 3), ("notes", 1)]);
    let counts = s.batches[1].type_counts();
    assert_eq!(counts.len(), 3);
    assert!(s.batches[1].newest.is_some());
}

#[test]
fn search_by_many_job_numbers_and_ranges() {
    let t = tempfile::tempdir().unwrap();
    let r = t.path();
    for n in ["Nurture 2300 Top Letters-1-250.bin", "Nurture 2302 Top Letters-1-250.bin", "Nurture 2307 FF Top Letters-1-250.bin",
              "Nurture 2372 FF NEW Letters_250-001.saf", "Nurture 2373 Top Letters-1-250.bin", "notes.pdf"] {
        put(&r.join(n), "x");
    }
    let s = scan(r).unwrap();
    let shown = |q: &str| s.batches.iter().filter(|b| job_matches(b, q)).map(|b| b.key.as_str()).collect::<Vec<_>>();
    assert_eq!(shown("").len(), 6);
    // Spaces, commas and a pasted spreadsheet column all work.
    assert_eq!(shown("2300 2307"), vec!["Nurture 2300", "Nurture 2307"]);
    assert_eq!(shown("2300, 2372;2302"), vec!["Nurture 2300", "Nurture 2302", "Nurture 2372"]);
    assert_eq!(shown("2300\r\n2373\r\n"), vec!["Nurture 2300", "Nurture 2373"]);
    // Ranges, either way round. "1-250" in file names is not a range.
    assert_eq!(shown("2301-2372"), vec!["Nurture 2302", "Nurture 2307", "Nurture 2372"]);
    assert_eq!(shown("2373-2370"), vec!["Nurture 2372", "Nurture 2373"]);
    // A whole number is that job only; a part-typed one is every job starting with it.
    assert_eq!(shown("237"), vec!["Nurture 2372", "Nurture 2373"]);
    assert_eq!(shown("ff"), vec!["Nurture 2307", "Nurture 2372"]);
    assert_eq!(shown("notes"), vec!["notes"]);
    assert_eq!(numbers_not_found(&s.batches, "2300 2401 2500-2600 ff 12"), vec!["2401", "2500-2600"]);
}

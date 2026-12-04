#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
//! Scribe File Sorter: move finished jobs' files out of a folder into its sub folders.
mod theme;

use eframe::egui::{self, Color32, RichText, Ui};
use sorter::config::{self, Config};
use sorter::{human_size, Batch, Moved, Scan};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Receiver};
use std::time::SystemTime;
use theme::*;

/// The folder this app was first made for; offered on first run if this PC can see it.
const EXAMPLE: &str = r"G:\Shared drives\Scribe Workspace\Scribe Master Folder\Scribe Nurture";

fn main() -> eframe::Result {
    let mut vp = egui::ViewportBuilder::default()
        .with_title("Scribe File Sorter")
        .with_inner_size([1000.0, 720.0])
        .with_min_inner_size([760.0, 520.0]);
    if let Some(i) = theme::icon() {
        vp = vp.with_icon(i);
    }
    let start = std::env::args().nth(1);
    eframe::run_native(
        "Scribe File Sorter",
        eframe::NativeOptions { viewport: vp, ..Default::default() },
        Box::new(|cc| Ok(Box::new(App::new(cc, start)))),
    )
}

#[derive(Clone, Copy, PartialEq)]
enum Why {
    /// Chosen by the person last time in this folder.
    Remembered,
    /// That sub folder already holds this many files of the type.
    Learned(usize),
    /// Nothing to go on.
    Unknown,
}

/// Where one file type goes.
struct Rule {
    ext: String,
    count: usize,
    include: bool,
    target: String,
    new_folder: bool,
    why: Why,
}

impl Rule {
    fn usable(&self) -> bool {
        self.include && sorter::folder_name_problem(&self.target).is_none()
    }
}

enum Msg {
    Scanned(Result<Scan, String>),
    Progress(usize),
    Done { moved: Vec<Moved>, failed: Vec<(PathBuf, String)>, undo: bool },
}

struct Busy {
    what: &'static str,
    done: usize,
    total: usize,
}

struct LastRun {
    moved: Vec<Moved>,
    failed: Vec<(PathBuf, String)>,
    undo: bool,
}

struct App {
    cfg: Config,
    cfg_path: PathBuf,
    folder: String,
    scan: Option<Scan>,
    rules: Vec<Rule>,
    rule_of: HashMap<String, usize>,
    /// Chosen jobs, by lower-case key.
    selected: HashSet<String>,
    expanded: HashSet<String>,
    filter: String,
    idle_days: u32,
    /// Last job ticked, for shift-click ranges (index into the job list).
    anchor: Option<usize>,
    rx: Option<Receiver<Msg>>,
    busy: Option<Busy>,
    confirm: bool,
    last: Option<LastRun>,
    error: Option<String>,
}

fn ext_label(ext: &str) -> String {
    if ext.is_empty() { "No type".into() } else { format!(".{ext}") }
}

fn plural(n: usize, one: &str) -> String {
    format!("{n} {one}{}", if n == 1 { "" } else { "s" })
}

fn days_since(t: Option<SystemTime>) -> Option<u64> {
    let d = SystemTime::now().duration_since(t?).unwrap_or_default();
    Some(d.as_secs() / 86_400)
}

fn age_text(t: Option<SystemTime>) -> String {
    let Some(t) = t else { return "date unknown".into() };
    let date = chrono::DateTime::<chrono::Local>::from(t).format("%-d %b");
    match days_since(Some(t)).unwrap_or(0) {
        0 => format!("changed today · {date}"),
        1 => format!("changed yesterday · {date}"),
        n => format!("changed {n} days ago · {date}"),
    }
}

impl App {
    fn new(cc: &eframe::CreationContext, start: Option<String>) -> App {
        egui_extras::install_image_loaders(&cc.egui_ctx);
        theme::apply(&cc.egui_ctx);
        let cfg_path = config::data_dir().join("settings.json");
        let cfg = Config::load_from(&cfg_path);
        let folder = start.unwrap_or_else(|| {
            if !cfg.last_folder.is_empty() {
                cfg.last_folder.clone()
            } else if Path::new(EXAMPLE).is_dir() {
                EXAMPLE.into()
            } else {
                String::new()
            }
        });
        let mut app = App {
            cfg,
            cfg_path,
            folder,
            scan: None,
            rules: vec![],
            rule_of: HashMap::new(),
            selected: HashSet::new(),
            expanded: HashSet::new(),
            filter: String::new(),
            idle_days: 7,
            anchor: None,
            rx: None,
            busy: None,
            confirm: false,
            last: None,
            error: None,
        };
        if !app.folder.is_empty() && Path::new(&app.folder).is_dir() {
            app.start_scan(&cc.egui_ctx);
        }
        app
    }

    fn start_scan(&mut self, ctx: &egui::Context) {
        let root = PathBuf::from(self.folder.trim());
        if !root.is_dir() {
            self.error = Some(format!("Cannot find the folder \"{}\"", root.display()));
            return;
        }
        self.error = None;
        let (tx, rx) = channel();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let r = sorter::scan(&root).map_err(|e| format!("Cannot read \"{}\": {e}", root.display()));
            let _ = tx.send(Msg::Scanned(r));
            ctx.request_repaint();
        });
        self.rx = Some(rx);
        self.busy = Some(Busy { what: "Looking at the folder", done: 0, total: 0 });
    }

    fn take_scan(&mut self, scan: Scan) {
        let same_folder = self.scan.as_ref().is_some_and(|s| s.root == scan.root);
        self.cfg.last_folder = scan.root.to_string_lossy().into_owned();
        let _ = self.cfg.save_to(&self.cfg_path);
        // Keep the choices made on screen when the same folder is looked at again.
        let old: HashMap<String, Rule> = if same_folder { self.rules.drain(..).map(|r| (r.ext.clone(), r)).collect() } else { HashMap::new() };
        self.rules = scan
            .groups
            .iter()
            .map(|g| {
                if let Some(mut r) = old.get(&g.ext).map(|r| Rule { ext: r.ext.clone(), count: 0, include: r.include, target: r.target.clone(), new_folder: r.new_folder, why: r.why }) {
                    r.count = g.files.len();
                    return r;
                }
                let remembered = self.cfg.rule(&scan.root, &g.ext).cloned();
                let (target, why) = match (remembered, scan.learned_home(&g.ext)) {
                    (Some(r), _) => (r, Why::Remembered),
                    (None, Some((home, n))) => (home.to_string(), Why::Learned(n)),
                    (None, None) => (g.ext.to_uppercase(), Why::Unknown),
                };
                let exists = scan.subfolders.iter().any(|s| s.eq_ignore_ascii_case(&target));
                Rule { ext: g.ext.clone(), count: g.files.len(), include: why != Why::Unknown, new_folder: !exists, target, why }
            })
            .collect();
        self.rule_of = self.rules.iter().enumerate().map(|(i, r)| (r.ext.clone(), i)).collect();
        let keys: HashSet<String> = scan.batches.iter().map(|b| b.key.to_lowercase()).collect();
        if !same_folder {
            self.selected.clear();
            self.expanded.clear();
            self.filter.clear();
        }
        self.selected.retain(|k| keys.contains(k));
        self.anchor = None;
        self.scan = Some(scan);
    }

    fn rule(&self, ext: &str) -> Option<&Rule> {
        self.rule_of.get(ext).map(|&i| &self.rules[i])
    }

    /// (source file, destination folder) for every file of the chosen jobs whose type has a folder,
    /// and how many chosen files are skipped because their type has none.
    fn jobs(&self) -> (Vec<(PathBuf, PathBuf)>, usize) {
        let Some(scan) = &self.scan else { return (vec![], 0) };
        let mut out = vec![];
        let mut skipped = 0;
        for b in scan.batches.iter().filter(|b| self.selected.contains(&b.key.to_lowercase())) {
            for f in &b.files {
                match self.rule(&f.ext) {
                    Some(r) if r.usable() => out.push((f.path.clone(), scan.root.join(r.target.trim()))),
                    _ => skipped += 1,
                }
            }
        }
        (out, skipped)
    }

    fn visible(&self, b: &Batch) -> bool {
        sorter::job_matches(b, &self.filter)
    }

    fn start_move(&mut self, ctx: &egui::Context) {
        let (jobs, _) = self.jobs();
        if jobs.is_empty() {
            return;
        }
        if let Some(scan) = &self.scan {
            for r in self.rules.iter().filter(|r| r.usable()) {
                self.cfg.set_rule(&scan.root, &r.ext, r.target.trim());
            }
            let _ = self.cfg.save_to(&self.cfg_path);
        }
        let (tx, rx) = channel();
        let ctx = ctx.clone();
        let total = jobs.len();
        std::thread::spawn(move || {
            let (mut moved, mut failed) = (vec![], vec![]);
            for (i, (src, dir)) in jobs.into_iter().enumerate() {
                match sorter::move_into(&src, &dir) {
                    Ok(to) => moved.push(Moved { from: src, to }),
                    Err(e) => failed.push((src, e.to_string())),
                }
                let _ = tx.send(Msg::Progress(i + 1));
                ctx.request_repaint();
            }
            config::log_moves(&config::data_dir().join("move-log.csv"), "move", &moved);
            let _ = tx.send(Msg::Done { moved, failed, undo: false });
            ctx.request_repaint();
        });
        self.rx = Some(rx);
        self.busy = Some(Busy { what: "Moving files", done: 0, total });
        self.last = None;
    }

    fn start_undo(&mut self, ctx: &egui::Context) {
        let Some(last) = self.last.take() else { return };
        let (tx, rx) = channel();
        let ctx = ctx.clone();
        let total = last.moved.len();
        std::thread::spawn(move || {
            let (moved, failed) = sorter::undo(&last.moved);
            config::log_moves(&config::data_dir().join("move-log.csv"), "undo", &moved);
            let _ = tx.send(Msg::Done { moved, failed, undo: true });
            ctx.request_repaint();
        });
        self.rx = Some(rx);
        self.busy = Some(Busy { what: "Putting files back", done: 0, total });
    }

    fn poll(&mut self, ctx: &egui::Context) {
        let Some(rx) = &self.rx else { return };
        let mut finished = None;
        let mut scanned = None;
        while let Ok(m) = rx.try_recv() {
            match m {
                Msg::Progress(n) => {
                    if let Some(b) = &mut self.busy {
                        b.done = n;
                    }
                }
                Msg::Scanned(r) => scanned = Some(r),
                Msg::Done { moved, failed, undo } => finished = Some(LastRun { moved, failed, undo }),
            }
        }
        if let Some(r) = scanned {
            self.rx = None;
            self.busy = None;
            match r {
                Ok(s) => self.take_scan(s),
                Err(e) => self.error = Some(e),
            }
        }
        if let Some(run) = finished {
            self.rx = None;
            self.busy = None;
            self.last = Some(run);
            self.start_scan(ctx);
        }
    }

    // ------------------------------------------------------------------ drawing

    fn top(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            ui.add(theme::logo().fit_to_exact_size(egui::vec2(82.0, 34.0)))
                .on_hover_text(concat!("Version ", env!("CARGO_PKG_VERSION")));
            ui.add_space(6.0);
            ui.label(RichText::new("File Sorter").size(18.0).color(MUTED));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                pill(ui, "Moves files only. Never deletes or overwrites.", GREEN, GREEN_SOFT);
            });
        });
    }

    fn folder_card(&mut self, ui: &mut Ui, ctx: &egui::Context) {
        let idle = self.busy.is_none();
        card().show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(RichText::new("Folder to tidy").family(bold()));
            ui.add_space(2.0);
            ui.horizontal(|ui| {
                let w = ui.available_width() - 210.0;
                let r = ui.add_enabled(
                    idle,
                    egui::TextEdit::singleline(&mut self.folder).desired_width(w).hint_text(r"e.g. G:\Shared drives\...\Scribe Nurture"),
                );
                let enter = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                if ui.add_enabled(idle, egui::Button::new("Browse…").corner_radius(8)).clicked() {
                    let mut d = rfd::FileDialog::new().set_title("Choose the folder to tidy");
                    if Path::new(self.folder.trim()).is_dir() {
                        d = d.set_directory(self.folder.trim());
                    }
                    if let Some(p) = d.pick_folder() {
                        self.folder = p.to_string_lossy().into_owned();
                        self.last = None;
                        self.start_scan(ctx);
                    }
                }
                if ui.add_enabled(idle, primary("Look at folder")).clicked() || (enter && idle) {
                    self.last = None;
                    self.start_scan(ctx);
                }
            });
            ui.label(
                RichText::new("Only the loose files sitting directly in this folder are moved. Files already in sub folders are left alone.")
                    .small()
                    .color(MUTED),
            );
        });
    }

    fn result_banner(&mut self, ui: &mut Ui, ctx: &egui::Context) {
        let Some(last) = &self.last else { return };
        let n = last.moved.len();
        let (text, fg, bg) = if last.undo {
            (format!("Put {} back where they were.", plural(n, "file")), NAVY, NAVY_SOFT)
        } else if last.failed.is_empty() {
            (format!("Moved {}. Nothing was deleted.", plural(n, "file")), GREEN, GREEN_SOFT)
        } else {
            (format!("Moved {}. {} could not be moved and were left where they were.", plural(n, "file"), last.failed.len()), AMBER, AMBER_SOFT)
        };
        let can_undo = !last.undo && n > 0 && self.busy.is_none();
        let mut undo = false;
        egui::Frame::new().fill(bg).corner_radius(8).inner_margin(egui::Margin::symmetric(12, 8)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.label(RichText::new(text).color(fg).family(bold()));
                if can_undo {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        undo = ui.add(egui::Button::new("Undo this move").corner_radius(8)).on_hover_text("Move these files back out of the sub folders").clicked();
                    });
                }
            });
            if !last.failed.is_empty() {
                egui::CollapsingHeader::new(RichText::new("Show the files that were not moved").color(fg)).show(ui, |ui| {
                    for (p, e) in &last.failed {
                        let name = p.file_name().unwrap_or_default().to_string_lossy();
                        ui.label(RichText::new(format!("{name} — {e}")).small().color(INK));
                    }
                });
            }
        });
        if undo {
            self.start_undo(ctx);
        }
        ui.add_space(6.0);
    }

    /// Where each file type goes.
    fn rules_card(&mut self, ui: &mut Ui) {
        let Some(scan) = &self.scan else { return };
        if scan.groups.is_empty() {
            return;
        }
        let idle = self.busy.is_none();
        let needs_folder = self.rules.iter().filter(|r| !r.usable()).count();
        let summary = if needs_folder > 0 {
            format!("Where each type goes  ·  {} without a folder", plural(needs_folder, "type"))
        } else {
            format!("Where each type goes  ·  all {} types set", self.rules.len())
        };
        card().show(ui, |ui| {
            ui.set_width(ui.available_width());
            egui::CollapsingHeader::new(RichText::new(summary).family(bold()).color(if needs_folder > 0 { AMBER } else { INK }))
                .id_salt("rules")
                .default_open(needs_folder > 0)
                .show(ui, |ui| {
            ui.label(RichText::new("Untick a type to leave those files where they are.").small().color(MUTED));
            ui.add_enabled_ui(idle, |ui| {
                for row in self.rules.iter_mut() {
                    ui.horizontal(|ui| {
                        ui.checkbox(&mut row.include, "");
                        ui.add_sized([64.0, 24.0], egui::Label::new(RichText::new(ext_label(&row.ext)).family(bold()).color(NAVY)));
                        ui.add_sized([80.0, 24.0], egui::Label::new(RichText::new(plural(row.count, "file")).color(MUTED)));
                        ui.label(RichText::new("→").size(18.0).color(MUTED));
                        let shown = if row.new_folder { "New folder…".to_string() } else { row.target.clone() };
                        let before = (row.target.clone(), row.new_folder);
                        egui::ComboBox::from_id_salt(("target", &row.ext)).width(260.0).selected_text(shown).show_ui(ui, |ui| {
                            for s in &scan.subfolders {
                                if ui.selectable_label(!row.new_folder && row.target.eq_ignore_ascii_case(s), s).clicked() {
                                    row.target = s.clone();
                                    row.new_folder = false;
                                }
                            }
                            if !scan.subfolders.is_empty() {
                                ui.separator();
                            }
                            if ui.selectable_label(row.new_folder, "New folder…").clicked() && !row.new_folder {
                                row.new_folder = true;
                                row.target = row.ext.to_uppercase();
                            }
                        });
                        if row.new_folder {
                            ui.add(egui::TextEdit::singleline(&mut row.target).desired_width(150.0).hint_text("Folder name"));
                        }
                        if (row.target.clone(), row.new_folder) != before {
                            row.include = true;
                        }
                        let (note, color) = if row.why == Why::Unknown && !row.include {
                            (format!("No sub folder holds {} files yet: choose one and tick to move them", ext_label(&row.ext)), AMBER)
                        } else if let Some(p) = sorter::folder_name_problem(&row.target) {
                            (p.to_string(), RED)
                        } else if row.new_folder {
                            (format!("A new folder \"{}\" will be made", row.target.trim()), ORANGE_TEXT)
                        } else {
                            match row.why {
                                Why::Remembered => ("Your choice from last time".to_string(), MUTED),
                                Why::Learned(n) => (format!("Suggested: already holds {}", plural(n, &format!("{} file", ext_label(&row.ext)))), MUTED),
                                Why::Unknown => (String::new(), MUTED),
                            }
                        };
                        ui.label(RichText::new(note).small().color(color));
                    });
                }
            });
                });
        });
    }

    fn jobs_card(&mut self, ui: &mut Ui) {
        let Some(scan) = self.scan.take() else { return };
        let idle = self.busy.is_none();
        card().show(ui, |ui| {
            ui.set_width(ui.available_width());
            if scan.groups.is_empty() {
                ui.label(RichText::new("All tidy — there are no loose files in this folder.").color(GREEN).family(bold()));
                return;
            }
            let files: usize = scan.batches.iter().map(|b| b.files.len()).sum();
            ui.horizontal(|ui| {
                ui.label(RichText::new("Jobs").family(bold()));
                ui.label(RichText::new(format!("{} · {}. Tick the jobs that are finished.", plural(scan.batches.len(), "job"), plural(files, "file"))).color(MUTED));
            });
            ui.label(
                RichText::new("Files are grouped by the name up to the job number, e.g. every \"Nurture 2372 …\" file. Shift-click to tick a range.")
                    .small()
                    .color(MUTED),
            );
            ui.add_space(4.0);
            let visible: Vec<usize> = (0..scan.batches.len()).filter(|&i| self.visible(&scan.batches[i])).collect();
            ui.add_enabled_ui(idle, |ui| {
                let searching = !self.filter.trim().is_empty();
                ui.horizontal(|ui| {
                    ui.add(
                        egui::TextEdit::singleline(&mut self.filter)
                            .desired_width(360.0)
                            .hint_text("🔍 Job numbers, e.g. 2300 2302 2307 or 2300-2320"),
                    )
                    .on_hover_text(
                        "Type or paste several job numbers to list just those jobs.\n\
                         Separate them with spaces, commas or new lines (a column pasted from Excel works).\n\
                         2300-2320 lists a range. Words like FF search the file names.",
                    );
                    if searching && ui.add(egui::Button::new("✕").frame(false)).on_hover_text("Clear the search").clicked() {
                        self.filter.clear();
                    }
                });
                if searching {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(format!("Showing {} of {}", visible.len(), plural(scan.batches.len(), "job"))).small().color(MUTED));
                        let missing = sorter::numbers_not_found(&scan.batches, &self.filter);
                        if !missing.is_empty() {
                            ui.label(RichText::new(format!("Not found: {}", missing.join(", "))).small().color(AMBER));
                        }
                        let shown: HashSet<String> = visible.iter().map(|&i| scan.batches[i].key.to_lowercase()).collect();
                        let hidden = self.selected.iter().filter(|k| !shown.contains(*k)).count();
                        if hidden > 0 {
                            ui.label(RichText::new(format!("+ {} ticked but not shown (still moved)", plural(hidden, "job"))).small().color(NAVY));
                        }
                    });
                }
                ui.horizontal(|ui| {
                    let all = if searching { format!("Tick all shown ({})", visible.len()) } else { "Select all".into() };
                    if ui.add(egui::Button::new(all).corner_radius(8)).clicked() {
                        self.selected.extend(visible.iter().map(|&i| scan.batches[i].key.to_lowercase()));
                    }
                    let none = if searching { "Untick shown" } else { "Clear" };
                    if ui.add(egui::Button::new(none).corner_radius(8)).clicked() {
                        for &i in &visible {
                            self.selected.remove(&scan.batches[i].key.to_lowercase());
                        }
                    }
                    ui.separator();
                    let pick = ui
                        .add(egui::Button::new("Select jobs not changed in").corner_radius(8))
                        .on_hover_text("Ticks every job (of those shown) whose files have all been left alone for this many days");
                    ui.add(egui::DragValue::new(&mut self.idle_days).range(0..=365).speed(0.2));
                    ui.label("days");
                    if pick.clicked() {
                        for &i in &visible {
                            let b = &scan.batches[i];
                            if days_since(b.newest).is_some_and(|d| d >= self.idle_days as u64) {
                                self.selected.insert(b.key.to_lowercase());
                            }
                        }
                    }
                });
                ui.add_space(4.0);
                if visible.is_empty() {
                    ui.label(RichText::new("No jobs match the search.").color(MUTED));
                }
                let shift = ui.input(|i| i.modifiers.shift);
                for (pos, &i) in visible.iter().enumerate() {
                    let b = &scan.batches[i];
                    let key = b.key.to_lowercase();
                    ui.separator();
                    let mut on = self.selected.contains(&key);
                    let mut toggled = false;
                    ui.horizontal(|ui| {
                        toggled |= ui.checkbox(&mut on, "").changed();
                        let name = ui.add_sized([150.0, 24.0], egui::Label::new(RichText::new(&b.key).family(bold()).color(NAVY)).sense(egui::Sense::click()));
                        if name.clicked() {
                            on = !on;
                            toggled = true;
                        }
                        for (ext, n) in b.type_counts() {
                            let ok = self.rule_of.get(&ext).is_some_and(|&r| self.rules[r].usable());
                            let (fg, bg) = if ok { (NAVY, NAVY_SOFT) } else { (AMBER, AMBER_SOFT) };
                            pill(ui, &format!("{} ×{n}", ext_label(&ext)), fg, bg);
                        }
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            let open = self.expanded.contains(&key);
                            if ui.add(egui::Button::new(RichText::new(if open { "Hide files" } else { "Show files" }).small()).frame(false)).clicked() {
                                if open {
                                    self.expanded.remove(&key);
                                } else {
                                    self.expanded.insert(key.clone());
                                }
                            }
                            let recent = days_since(b.newest).is_some_and(|d| d < self.idle_days as u64);
                            let r = ui.label(RichText::new(age_text(b.newest)).small().color(if recent { AMBER } else { MUTED }));
                            if recent {
                                r.on_hover_text("Changed recently: this job may still be in use");
                            }
                        });
                    });
                    if toggled {
                        // Shift-click: give every job between the last one ticked and this one the same state.
                        let range = match (shift, self.anchor) {
                            (true, Some(a)) if a < visible.len() => a.min(pos)..=a.max(pos),
                            _ => pos..=pos,
                        };
                        for &j in &visible[range] {
                            let k = scan.batches[j].key.to_lowercase();
                            if on {
                                self.selected.insert(k);
                            } else {
                                self.selected.remove(&k);
                            }
                        }
                        self.anchor = Some(pos);
                    }
                    if self.expanded.contains(&key) {
                        egui::Frame::new().fill(PAGE).corner_radius(6).inner_margin(8).show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            for f in &b.files {
                                ui.horizontal(|ui| {
                                    ui.label(RichText::new(&f.name).small());
                                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                        ui.label(RichText::new(human_size(f.size)).small().color(MUTED));
                                        let dest = match self.rule_of.get(&f.ext).map(|&r| &self.rules[r]) {
                                            Some(r) if r.usable() => format!("→ {}", r.target.trim()),
                                            _ => "stays here (no folder for this type)".into(),
                                        };
                                        ui.label(RichText::new(dest).small().color(MUTED));
                                    });
                                });
                            }
                        });
                    }
                }
            });
        });
        self.scan = Some(scan);
    }

    fn bottom(&mut self, ui: &mut Ui) {
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            if let Some(b) = &self.busy {
                ui.spinner();
                if b.total > 0 {
                    ui.add(egui::ProgressBar::new(b.done as f32 / b.total as f32).desired_width(320.0).text(format!("{} {} of {}", b.what, b.done, b.total)));
                } else {
                    ui.label(format!("{}…", b.what));
                }
                return;
            }
            let (jobs, skipped) = self.jobs();
            let n = jobs.len();
            let label = if self.selected.is_empty() {
                "Tick the finished jobs".to_string()
            } else if n == 0 {
                "Nothing to move".to_string()
            } else {
                format!("Move {} ({})", plural(n, "file"), plural(self.selected.len(), "job"))
            };
            if ui.add_enabled(n > 0, primary(&label)).clicked() {
                self.confirm = true;
            }
            if skipped > 0 {
                ui.label(RichText::new(format!("{} stay because their type has no folder", plural(skipped, "file"))).small().color(AMBER));
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.label(RichText::new("Log: %APPDATA%\\Scribe File Sorter\\move-log.csv").small().color(MUTED))
                    .on_hover_text(config::data_dir().join("move-log.csv").display().to_string());
            });
        });
        ui.add_space(6.0);
    }

    fn confirm_dialog(&mut self, ctx: &egui::Context) {
        if !self.confirm {
            return;
        }
        let Some(scan) = &self.scan else { return };
        let (jobs, skipped) = self.jobs();
        let mut per_dir: Vec<(PathBuf, usize)> = vec![];
        for (_, d) in &jobs {
            match per_dir.iter_mut().find(|(p, _)| p == d) {
                Some(e) => e.1 += 1,
                None => per_dir.push((d.clone(), 1)),
            }
        }
        let chosen: Vec<&str> = scan.batches.iter().filter(|b| self.selected.contains(&b.key.to_lowercase())).map(|b| b.key.as_str()).collect();
        let mut go = false;
        let mut cancel = false;
        let res = egui::Modal::new(egui::Id::new("confirm")).show(ctx, |ui| {
            ui.set_width(500.0);
            ui.heading(format!("Move {}?", plural(jobs.len(), "file")));
            ui.add_space(4.0);
            let shown: Vec<&str> = chosen.iter().take(10).copied().collect();
            let more = chosen.len().saturating_sub(shown.len());
            let mut jobs_line = format!("From {}: {}", plural(chosen.len(), "job"), shown.join(", "));
            if more > 0 {
                jobs_line += &format!(" and {more} more");
            }
            ui.label(RichText::new(jobs_line).color(MUTED));
            ui.add_space(4.0);
            for (d, n) in &per_dir {
                let name = d.file_name().unwrap_or_default().to_string_lossy();
                let new = if d.is_dir() { "" } else { "  (new folder)" };
                ui.label(format!("{}  →  {name}{new}", plural(*n, "file")));
            }
            if skipped > 0 {
                ui.label(RichText::new(format!("{} stay put: their type has no folder.", plural(skipped, "file"))).color(AMBER));
            }
            ui.add_space(4.0);
            ui.label(
                RichText::new("Nothing is deleted. If a file of the same name is already in a folder, the moved file is saved as \"name (2)\".")
                    .small()
                    .color(MUTED),
            );
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                go = ui.add(primary("Move files")).clicked();
                cancel = ui.add(egui::Button::new("Cancel").corner_radius(8)).clicked();
            });
        });
        if cancel || res.should_close() {
            self.confirm = false;
        }
        if go {
            self.confirm = false;
            self.start_move(ctx);
        }
    }
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.poll(ctx);
        egui::TopBottomPanel::top("top")
            .frame(egui::Frame::new().fill(Color32::WHITE).inner_margin(egui::Margin::symmetric(18, 10)).stroke(egui::Stroke::new(1.0_f32, LINE)))
            .show(ctx, |ui| self.top(ui));
        egui::TopBottomPanel::bottom("bottom")
            .frame(egui::Frame::new().fill(Color32::WHITE).inner_margin(egui::Margin::symmetric(18, 6)).stroke(egui::Stroke::new(1.0_f32, LINE)))
            .show(ctx, |ui| self.bottom(ui));
        egui::CentralPanel::default().frame(egui::Frame::new().fill(PAGE).inner_margin(18)).show(ctx, |ui| {
            egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
                self.folder_card(ui, ctx);
                ui.add_space(10.0);
                if let Some(e) = &self.error {
                    banner(ui, e, RED, RED_SOFT);
                    ui.add_space(6.0);
                }
                self.result_banner(ui, ctx);
                self.rules_card(ui);
                ui.add_space(10.0);
                self.jobs_card(ui);
            });
        });
        self.confirm_dialog(ctx);
    }
}

//! Download a timetable in the app: the list of sources and one download
//! at a time, on worker threads. Also remembers the files used last.
use super::GisCraftApp;
use crate::{tr, trf};
use eframe::egui;
use giscraft_core::feeds::{self, Source};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{channel, Receiver, TryRecvError};
use std::sync::Arc;

struct Job {
    city: String,
    bytes: Arc<AtomicU64>,
    rx: Receiver<Result<PathBuf, String>>,
}

/// Sources and the running download.
#[derive(Default)]
pub(crate) struct Fetch {
    sources: Vec<Source>,
    list_rx: Option<Receiver<Vec<Source>>>,
    asked: bool,
    picked: usize,
    job: Option<Job>,
    error: Option<String>,
}

fn title(s: &Source) -> String {
    let name = if s.agency.is_empty() {
        s.city.clone()
    } else {
        format!("{}: {}", s.city, s.agency)
    };
    if s.verified {
        name
    } else {
        trf("{name} (link not checked)", &[("name", name.as_str())])
    }
}

impl GisCraftApp {
    /// Pick a source and download it. Returns true when a new timetable has
    /// just arrived (and is set as the one in use).
    pub(crate) fn timetable_download(&mut self, ui: &mut egui::Ui) -> bool {
        let arrived = self.poll_fetch();
        let f = &mut self.fetch;
        if f.sources.is_empty() {
            f.sources = feeds::builtin();
        }
        if !f.asked && !cfg!(test) {
            f.asked = true;
            let (tx, rx) = channel();
            f.list_rx = Some(rx);
            std::thread::spawn(move || {
                let _ = tx.send(feeds::sources().0);
            });
        }
        if let Some(job) = &f.job {
            let mb = job.bytes.load(Ordering::Relaxed) / 1_000_000;
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(trf(
                    "Downloading {city}: {mb} MB",
                    &[("city", job.city.as_str()), ("mb", mb.to_string().as_str())],
                ));
            });
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(250));
            return arrived;
        }
        let mut go = false;
        let l = ui.label(tr("Or download one:"));
        ui.horizontal_wrapped(|ui| {
            let shown = f.sources.get(f.picked).map(title).unwrap_or_default();
            egui::ComboBox::from_id_salt("timetable_source")
                .selected_text(shown)
                .width(260.0)
                .show_ui(ui, |ui| {
                    for (i, s) in f.sources.iter().enumerate() {
                        ui.selectable_value(&mut f.picked, i, title(s));
                    }
                })
                .response
                .labelled_by(l.id);
            go = ui.button(tr("Download")).clicked();
        });
        if let Some(e) = &f.error {
            ui.colored_label(ui.visuals().error_fg_color, e);
        }
        if go {
            if let Some(s) = f.sources.get(f.picked).cloned() {
                f.error = None;
                let bytes = Arc::new(AtomicU64::new(0));
                let (tx, rx) = channel();
                f.job = Some(Job {
                    city: s.city.clone(),
                    bytes: bytes.clone(),
                    rx,
                });
                std::thread::spawn(move || {
                    let done = feeds::download(&s, |n, _| bytes.store(n, Ordering::Relaxed));
                    let _ = tx.send(done.map_err(|e| e.to_string()));
                });
            }
        }
        arrived
    }

    fn poll_fetch(&mut self) -> bool {
        let f = &mut self.fetch;
        if let Some(list) = f.list_rx.as_ref().and_then(|rx| rx.try_recv().ok()) {
            // Ours come first in both lists, so the choice stays valid.
            f.sources = list;
            f.list_rx = None;
        }
        let done = f.job.as_ref().and_then(|j| match j.rx.try_recv() {
            Ok(r) => Some(r),
            Err(TryRecvError::Empty) => None,
            Err(e) => Some(Err(e.to_string())),
        });
        match done {
            None => false,
            Some(Err(e)) => {
                f.job = None;
                f.error = Some(e);
                false
            }
            Some(Ok(path)) => {
                f.job = None;
                self.transit_gtfs = path.to_string_lossy().to_string();
                // The same path may hold a newer timetable now.
                if let Ok(mut held) = self.transit_net.lock() {
                    *held = None;
                }
                self.push_log(format!("timetable downloaded: {}", path.display()));
                self.remember_files();
                true
            }
        }
    }

    /// Keep the timetable and map extract in use for the next start.
    pub(crate) fn remember_files(&mut self) {
        let set = |t: &str| Some(t.trim().to_string()).filter(|t| !t.is_empty());
        let (gtfs, pbf) = (set(&self.transit_gtfs), set(&self.routing_pbf));
        if self.setup.transit_gtfs != gtfs || self.setup.routing_pbf != pbf {
            self.setup.transit_gtfs = gtfs;
            self.setup.routing_pbf = pbf;
            self.save_choices();
        }
    }

    /// Fill in the files of the last time, unless the environment names some
    /// or they are gone.
    pub(crate) fn recall_files(&mut self) {
        let there = |t: &Option<String>| {
            t.clone().filter(|t| {
                let files = giscraft_core::transit::split_feeds(t);
                !files.is_empty() && files.iter().all(|f| f.exists())
            })
        };
        if self.transit_gtfs.trim().is_empty() {
            self.transit_gtfs = there(&self.setup.transit_gtfs).unwrap_or_default();
        }
        if self.routing_pbf.trim().is_empty() {
            self.routing_pbf = there(&self.setup.routing_pbf).unwrap_or_default();
        }
    }
}

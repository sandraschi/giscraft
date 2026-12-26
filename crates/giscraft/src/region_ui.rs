//! Offer the map data for offline routes: pick a region, see its size and
//! where it comes from, then decide. Nothing is downloaded before that.
use super::GisCraftApp;
use crate::{tr, trf};
use eframe::egui;
use giscraft_core::regions::{self, REGIONS};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{channel, Receiver, TryRecvError};
use std::sync::Arc;

struct Job {
    bytes: Arc<AtomicU64>,
    stop: Arc<AtomicBool>,
    rx: Receiver<Result<PathBuf, String>>,
}

#[derive(Default)]
pub(crate) struct RegionFetch {
    picked: Option<usize>,
    asking: Option<Receiver<Result<u64, String>>>,
    /// Size in bytes, once the server has told it: now the user decides.
    pub(crate) offer: Option<u64>,
    job: Option<Job>,
    error: Option<String>,
}

/// The message of a worker, or that it is gone.
fn answer<T>(rx: &Receiver<Result<T, String>>) -> Option<Result<T, String>> {
    match rx.try_recv() {
        Ok(r) => Some(r),
        Err(TryRecvError::Empty) => None,
        Err(e) => Some(Err(e.to_string())),
    }
}

fn mb(bytes: u64) -> String {
    bytes.div_ceil(1_000_000).to_string()
}

impl GisCraftApp {
    /// The offer below the map data field. Returns the file when a download
    /// has just finished.
    pub(crate) fn region_download(&mut self, ui: &mut egui::Ui) -> Option<String> {
        let arrived = self.poll_region();
        let (lng, lat) = match &self.here {
            Some(h) => (h.lng, h.lat),
            None => (self.center_lng, self.center_lat),
        };
        let f = &mut self.region_fetch;
        let picked = f
            .picked
            .unwrap_or_else(|| regions::suggest(lng, lat).unwrap_or_default());
        let region = REGIONS.get(picked)?;
        if let Some(job) = &f.job {
            let total = f.offer.map(mb).unwrap_or_default();
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(trf(
                    "Downloading {name}: {done} of {total} MB",
                    &[
                        ("name", region.name),
                        ("done", mb(job.bytes.load(Ordering::Relaxed)).as_str()),
                        ("total", total.as_str()),
                    ],
                ));
                if ui.button(tr("Stop")).clicked() {
                    job.stop.store(true, Ordering::Relaxed);
                }
            });
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(250));
            return arrived;
        }
        let l = ui.label(tr("No map data yet? Get it once for your region:"));
        let mut ask = false;
        let mut choice = picked;
        ui.horizontal_wrapped(|ui| {
            egui::ComboBox::from_id_salt("map_region")
                .selected_text(region.name)
                .width(260.0)
                .show_ui(ui, |ui| {
                    for (i, r) in REGIONS.iter().enumerate() {
                        ui.selectable_value(&mut choice, i, r.name);
                    }
                })
                .response
                .labelled_by(l.id);
            if f.asking.is_some() {
                ui.spinner();
            } else if f.offer.is_none() {
                ask = ui.button(tr("Show size")).clicked();
            }
        });
        if choice != picked {
            f.picked = Some(choice);
            f.offer = None;
            f.asking = None;
            f.error = None;
        }
        if let Some(e) = &f.error {
            ui.colored_label(ui.visuals().error_fg_color, e);
        }
        if ask {
            f.picked = Some(picked);
            f.error = None;
            let (tx, rx) = channel();
            f.asking = Some(rx);
            std::thread::spawn(move || {
                let _ = tx.send(region.size().map_err(|e| e.to_string()));
            });
        }
        if f.asking.is_some() {
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(250));
        }
        if let Some(size) = f.offer {
            ui.label(trf(
                "{name}: {mb} MB from {source} (OpenStreetMap data, ODbL). It is kept in {folder}.",
                &[
                    ("name", region.name),
                    ("mb", mb(size).as_str()),
                    ("source", regions::SOURCE),
                    ("folder", regions::folder().display().to_string().as_str()),
                ],
            ));
            ui.horizontal(|ui| {
                if ui.button(tr("Download")).clicked() {
                    let (bytes, stop) = (Arc::<AtomicU64>::default(), Arc::<AtomicBool>::default());
                    let (tx, rx) = channel();
                    f.job = Some(Job {
                        bytes: bytes.clone(),
                        stop: stop.clone(),
                        rx,
                    });
                    std::thread::spawn(move || {
                        let done = region.download(|n| {
                            bytes.store(n, Ordering::Relaxed);
                            !stop.load(Ordering::Relaxed)
                        });
                        let _ = tx.send(done.map_err(|e| e.to_string()));
                    });
                }
                if ui.button(tr("Not now")).clicked() {
                    f.offer = None;
                }
            });
        }
        arrived
    }

    fn poll_region(&mut self) -> Option<String> {
        let f = &mut self.region_fetch;
        match f.asking.as_ref().and_then(answer) {
            None => {}
            Some(r) => {
                f.asking = None;
                match r {
                    Ok(size) => f.offer = Some(size),
                    Err(e) => f.error = Some(e),
                }
            }
        }
        let done = f.job.as_ref().and_then(|j| answer(&j.rx))?;
        f.job = None;
        f.offer = None;
        match done {
            Err(e) => {
                f.error = Some(e);
                None
            }
            Ok(path) => {
                let path = path.to_string_lossy().to_string();
                self.routing_pbf = path.clone();
                // The same path may hold newer data now.
                if let Ok(mut held) = self.walk_graph.lock() {
                    *held = None;
                }
                self.push_log(format!("map data downloaded: {path}"));
                self.remember_files();
                Some(path)
            }
        }
    }
}

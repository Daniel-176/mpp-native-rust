//! Inline chat thumbnails: HTTPS only, allowlisted hosts, bounded downloads, decodes and cache.

use eframe::egui::{self, ColorImage, TextureHandle, TextureId, Vec2};
use std::collections::HashMap;
use std::io::{Cursor, Read};
use std::sync::mpsc::{channel, sync_channel, Receiver, Sender, SyncSender};
use std::sync::{Arc, Mutex};
use std::time::Duration;

const HOSTS: &[&str] = &[
    "i.imgur.com",
    "cdn.discordapp.com",
    "media.discordapp.net",
    "i.redd.it",
    "raw.githubusercontent.com",
    "upload.wikimedia.org",
];
const MAX_BYTES: u64 = 4 * 1024 * 1024;
const MAX_SIDE: u32 = 4096;
const MAX_DECODE_BYTES: u64 = 64 * 1024 * 1024;
const THUMB_W: u32 = 240;
const THUMB_H: u32 = 120;
const CACHE_CAP: usize = 32;

/// The first link in `text` that points directly at an image on an allowed host.
pub fn image_url(text: &str) -> Option<String> {
    crate::ui::chat_urls(text)
        .into_iter()
        .map(|(_, _, url)| url)
        .find(|url| allowed(url))
}

fn allowed(url: &str) -> bool {
    let Some(rest) = url.strip_prefix("https://") else {
        return false;
    };
    let Some((host, path)) = rest.split_once('/') else {
        return false;
    };
    let path = path
        .split(['?', '#'])
        .next()
        .unwrap_or("")
        .to_ascii_lowercase();
    // exact host match, so ports, userinfo and look-alike domains are all rejected
    HOSTS.contains(&host)
        && [".png", ".jpg", ".jpeg", ".gif", ".webp"]
            .iter()
            .any(|e| path.ends_with(e))
}

fn fetch(agent: &ureq::Agent, url: &str) -> Option<ColorImage> {
    let response = agent.get(url).call().ok()?;
    // redirects are disabled, so a 3xx arrives here and is refused
    let kind = response.content_type().to_ascii_lowercase();
    if response.status() != 200
        || !["image/png", "image/jpeg", "image/gif", "image/webp"].contains(&kind.as_str())
    {
        return None;
    }
    let mut bytes = Vec::new();
    response
        .into_reader()
        .take(MAX_BYTES + 1)
        .read_to_end(&mut bytes)
        .ok()?;
    if bytes.len() as u64 > MAX_BYTES {
        return None;
    }
    let mut reader = image::ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .ok()?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(MAX_SIDE);
    limits.max_image_height = Some(MAX_SIDE);
    limits.max_alloc = Some(MAX_DECODE_BYTES);
    reader.limits(limits);
    // animated formats show their first frame
    let mut img = reader.decode().ok()?;
    if img.width() > THUMB_W || img.height() > THUMB_H {
        img = img.thumbnail(THUMB_W, THUMB_H);
    }
    let rgba = img.to_rgba8();
    let size = [rgba.width() as usize, rgba.height() as usize];
    Some(ColorImage::from_rgba_unmultiplied(size, rgba.as_raw()))
}

enum State {
    Loading,
    Ready(TextureHandle),
    Failed,
}

struct Entry {
    state: State,
    used: u64,
}

pub struct ImageCache {
    entries: HashMap<String, Entry>,
    jobs: SyncSender<String>,
    done: Receiver<(String, Option<ColorImage>)>,
    frame: u64,
}

impl ImageCache {
    pub fn new(ctx: egui::Context) -> Self {
        let (jobs, job_rx) = sync_channel::<String>(8);
        let (done_tx, done) = channel();
        let job_rx = Arc::new(Mutex::new(job_rx));
        for _ in 0..2 {
            worker(job_rx.clone(), done_tx.clone(), ctx.clone());
        }
        Self {
            entries: HashMap::new(),
            jobs,
            done,
            frame: 0,
        }
    }

    /// Call once per frame, before layout.
    pub fn poll(&mut self, ctx: &egui::Context) {
        self.frame += 1;
        while let Ok((url, image)) = self.done.try_recv() {
            if let Some(entry) = self.entries.get_mut(&url) {
                entry.state = match image {
                    Some(image) => {
                        State::Ready(ctx.load_texture(url, image, egui::TextureOptions::LINEAR))
                    }
                    None => State::Failed,
                };
            }
        }
    }

    /// Thumbnail size if already loaded. Never starts a download.
    pub fn size(&self, url: &str) -> Option<Vec2> {
        match &self.entries.get(url)?.state {
            State::Ready(t) => Some(t.size_vec2()),
            _ => None,
        }
    }

    /// For rows on screen: returns the thumbnail, or queues the download.
    pub fn show(&mut self, url: &str) -> Option<(TextureId, Vec2)> {
        let frame = self.frame;
        if let Some(entry) = self.entries.get_mut(url) {
            entry.used = frame;
            return match &entry.state {
                State::Ready(t) => Some((t.id(), t.size_vec2())),
                _ => None,
            };
        }
        if self.entries.len() >= CACHE_CAP {
            // Evict the stalest entry, but never one that was just on screen,
            // otherwise a screen full of images would download in a loop.
            let oldest = self
                .entries
                .iter()
                .filter(|(_, e)| e.used + 1 < frame && !matches!(e.state, State::Loading))
                .min_by_key(|(_, e)| e.used)
                .map(|(k, _)| k.clone())?;
            self.entries.remove(&oldest);
        }
        // a full queue is retried on a later frame
        if self.jobs.try_send(url.to_owned()).is_ok() {
            self.entries.insert(
                url.to_owned(),
                Entry {
                    state: State::Loading,
                    used: frame,
                },
            );
        }
        None
    }
}

fn worker(
    jobs: Arc<Mutex<Receiver<String>>>,
    done: Sender<(String, Option<ColorImage>)>,
    ctx: egui::Context,
) {
    std::thread::spawn(move || {
        let agent = ureq::AgentBuilder::new()
            .https_only(true)
            .redirects(0)
            .timeout(Duration::from_secs(8))
            .build();
        loop {
            // the lock is released before the download starts
            let job = match jobs.lock() {
                Ok(rx) => rx.recv(),
                Err(_) => return,
            };
            let Ok(url) = job else { return };
            let image =
                std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| fetch(&agent, &url)))
                    .ok()
                    .flatten();
            if done.send((url, image)).is_err() {
                return;
            }
            ctx.request_repaint();
        }
    });
}

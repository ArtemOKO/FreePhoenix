//! Finds pictures in the cache or downloads them, a few at a time.

use std::{
    collections::VecDeque,
    path::Path,
    sync::{Arc, Mutex, MutexGuard, PoisonError},
};

use async_channel::Sender;
use freephoenix_api::Files;
use freephoenix_media::{Bitmap, DiskCache, PictureKey, decode};
use freephoenix_ui::{PictureError, PictureId, Update};

/// Downloads and decodings at the same time.
const WORKERS: usize = 6;

/// Requests that may wait. Fast scrolling asks for more than can be loaded;
/// the interface repeats the request if the picture is still visible.
const MAX_WAITING: usize = 64;

const DISK_LIMIT: u64 = 256 * 1024 * 1024;

#[derive(Clone)]
pub struct Pictures {
    shared: Arc<Shared>,
}

struct Shared {
    files: Files,
    cache: DiskCache,
    queue: Mutex<Queue>,
    updates: Sender<Update>,
}

#[derive(Default)]
struct Queue {
    waiting: VecDeque<PictureId>,
    workers: usize,
}

impl Pictures {
    pub fn new(files: Files, cache_directory: &Path, updates: Sender<Update>) -> Self {
        Self {
            shared: Arc::new(Shared {
                files,
                cache: DiskCache::new(cache_directory, DISK_LIMIT),
                queue: Mutex::default(),
                updates,
            }),
        }
    }

    /// Returns a request that has to be given up for this one. Must run inside
    /// a tokio runtime.
    pub fn load(&self, id: PictureId) -> Option<PictureId> {
        let mut queue = self.shared.queue();
        queue.waiting.push_back(id);
        if queue.workers < WORKERS {
            queue.workers += 1;
            tokio::spawn(work(self.shared.clone()));
        }
        (queue.waiting.len() > MAX_WAITING)
            .then(|| queue.waiting.pop_front())
            .flatten()
    }

    /// Deletes everything from the disk. Blocks.
    pub fn clear(&self) {
        self.shared.queue().waiting.clear();
        if let Err(error) = self.shared.cache.clear() {
            tracing::warn!(%error, "cannot delete the cached pictures");
        }
    }
}

impl Shared {
    fn queue(&self) -> MutexGuard<'_, Queue> {
        self.queue.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// Runs until nothing is waiting.
async fn work(shared: Arc<Shared>) {
    loop {
        let id = {
            let mut queue = shared.queue();
            // The newest request is the one the user is looking at.
            match queue.waiting.pop_back() {
                Some(id) => id,
                None => {
                    queue.workers -= 1;
                    return;
                }
            }
        };
        let result = load(&shared, &id).await;
        if shared
            .updates
            .send(Update::Picture { id, result })
            .await
            .is_err()
        {
            return;
        }
    }
}

async fn load(shared: &Arc<Shared>, id: &PictureId) -> Result<Bitmap, PictureError> {
    let generation = shared.cache.generation();
    let (width, height) = (id.width, id.height);
    let key = PictureKey::new(&id.url, width, height);

    let cached = {
        let (shared, key) = (shared.clone(), key.clone());
        blocking(move || {
            let bytes = shared.cache.load(&key)?;
            decode(&bytes, width, height)
                .inspect_err(|_| shared.cache.remove(&key))
                .ok()
        })
        .await
    };
    if let Some(picture) = cached {
        return Ok(picture);
    }

    let bytes = shared
        .files
        .picture(&id.url, width, height)
        .await
        .map_err(|error| {
            tracing::debug!(%error, "a picture was not loaded");
            PictureError::Failed
        })?;
    let shared = shared.clone();
    blocking(move || {
        let picture = decode(&bytes, width, height)
            .inspect_err(|error| tracing::debug!(%error, "a picture is broken"))
            .ok()?;
        if let Err(error) = shared.cache.store(&key, &bytes, generation) {
            tracing::warn!(%error, "cannot store a picture");
        }
        Some(picture)
    })
    .await
    .ok_or(PictureError::Failed)
}

async fn blocking<T: Send + 'static>(
    work: impl FnOnce() -> Option<T> + Send + 'static,
) -> Option<T> {
    tokio::task::spawn_blocking(work)
        .await
        // A decoder that panics costs only its picture.
        .inspect_err(|error| tracing::error!(%error, "decoding failed"))
        .ok()
        .flatten()
}

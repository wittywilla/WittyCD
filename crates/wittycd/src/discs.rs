// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 WittyWilla and contributors

//! Discs open on demand, kept in a small cache: a sheet is quick to read, but a CHD's map isn't,
//! and a player asks for several ranges in a row. At most [`MAX_OPEN`] stay open, each let go of
//! after [`IDLE`] unused, and a disc whose files changed is read afresh. A disc in use stays alive
//! however the cache changes, as each user holds its own reference.

use crate::itemfs::{File, ItemFs, ReadFile};
use std::{
    collections::HashMap,
    path::PathBuf,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};
use witty::host::Item;
use witty_disc_image::{Disc, Error, ErrorKind, is_image_name, may_be_raw};

/// The most discs kept open.
pub const MAX_OPEN: usize = 4;
/// How long an unused disc stays open.
pub const IDLE: Duration = Duration::from_secs(5 * 60);

struct Open {
    disc: Arc<Disc>,
    files: Vec<File>,
    used: Instant,
}

/// The open discs, by item.
#[derive(Default)]
pub struct Discs {
    open: Mutex<HashMap<String, Open>>,
}

/// An item's files as the engine sees them.
pub fn files_of(item: &Item) -> Vec<File> {
    item.files
        .iter()
        // The path relative to the item (a sheet's files in a folder of their own), else the name.
        .map(|f| File {
            index: f.index,
            name: if f.path.is_empty() { f.name.clone() } else { f.path.clone() },
            size: u64::try_from(f.size).unwrap_or(0),
        })
        .collect()
}

/// Which of an item's files the disc is opened by: its sheet or container, else a raw image, else
/// the first.
pub fn image_of(files: &[File]) -> Option<&File> {
    files.iter().find(|f| is_image_name(&f.name)).or_else(|| files.iter().find(|f| may_be_raw(&f.name))).or_else(|| files.first())
}

impl Discs {
    /// The disc of an item, opened now or kept from before. It runs the engine, so call it on a
    /// worker thread (`spawn_blocking`).
    pub fn open(
        &self,
        item: &Item,
        reader: Arc<dyn ReadFile>,
        foreign: Option<Arc<dyn crate::itemfs::Foreign>>,
        data: Option<PathBuf>,
    ) -> Result<Arc<Disc>, Error> {
        let files = files_of(item);
        let now = Instant::now();
        {
            let mut m = self.open.lock().unwrap_or_else(|e| e.into_inner());
            m.retain(|_, o| now.duration_since(o.used) < IDLE);
            if let Some(o) = m.get_mut(&item.id) {
                if o.files == files {
                    o.used = now;
                    return Ok(o.disc.clone());
                }
                m.remove(&item.id);
            }
        }
        let image = image_of(&files).ok_or_else(|| Error::missing("the item has no disc image among its files"))?.name.clone();
        let fs = Arc::new(ItemFs::new(files.clone(), reader, foreign, data));
        let disc = Arc::new(Disc::open_audio(fs, &ItemFs::path_of(&image))?);
        let mut m = self.open.lock().unwrap_or_else(|e| e.into_inner());
        while m.len() >= MAX_OPEN {
            let Some(oldest) = m.iter().min_by_key(|(_, o)| o.used).map(|(k, _)| k.clone()) else { break };
            m.remove(&oldest);
        }
        m.insert(item.id.clone(), Open { disc: disc.clone(), files, used: Instant::now() });
        Ok(disc)
    }

    /// Lets go of what nobody used for [`IDLE`]. Answers how many stay open.
    pub fn sweep(&self) -> usize {
        let now = Instant::now();
        let mut m = self.open.lock().unwrap_or_else(|e| e.into_inner());
        m.retain(|_, o| now.duration_since(o.used) < IDLE);
        m.len()
    }

    /// The discs open now, for the administrator's check.
    pub fn all(&self) -> Vec<(String, Arc<Disc>)> {
        let m = self.open.lock().unwrap_or_else(|e| e.into_inner());
        let mut v: Vec<_> = m.iter().map(|(k, o)| (k.clone(), o.disc.clone())).collect();
        v.sort_by(|a, b| a.0.cmp(&b.0));
        v
    }

    /// How many are open.
    pub fn len(&self) -> usize {
        self.open.lock().unwrap_or_else(|e| e.into_inner()).len()
    }

    /// Whether none is.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

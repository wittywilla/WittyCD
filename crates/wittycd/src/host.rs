// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 WittyWilla and contributors

//! What the module asks of the server. Items, settings and changes go as the person asking, so the
//! server's own checks decide what they may see and do; the bytes of a disc's files are read as the
//! module (capability `media.read`), and only after the person's own `getItem` has answered.

use crate::itemfs::{Foreign, ReadFile};
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    future::Future,
    io,
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, Instant},
};
use witty::{
    Cx, Problem,
    host::{HostClient, Item, ItemPatch, PersonSettings},
    module::Person,
    web::{HeaderMap, header},
};

/// The server, as the person who is asking.
pub trait Server: Send + Sync {
    /// Who is asking.
    fn person(&self) -> Option<Person>;
    /// An item, if the person may see it.
    fn item(&self, id: &str) -> impl Future<Output = Result<Item, Problem>> + Send;
    /// Changes an item's names and the module's fields on it.
    fn update_item(&self, id: &str, patch: ItemPatch) -> impl Future<Output = Result<Item, Problem>> + Send;
    /// What the person has set for themselves, with the defaults filled in.
    fn my_settings(&self) -> impl Future<Output = Result<BTreeMap<String, Value>, Problem>> + Send;
    /// Sets the person's own settings.
    fn put_my_settings(&self, values: BTreeMap<String, Value>) -> impl Future<Output = Result<(), Problem>> + Send;
    /// Asks the host for a stream (the Host API's `transcode`), as JSON both ways.
    fn transcode(&self, request: Value) -> impl Future<Output = Result<Value, Problem>> + Send;
    /// Whether the module was granted a capability.
    fn granted(&self, capability: &str) -> impl Future<Output = bool> + Send;
    /// Reads an item's files, as the module.
    fn reader(&self, item: &str) -> Arc<dyn ReadFile>;
    /// Makes FLAC of a sheet's sound file the engine can't read, when the module can.
    fn foreign(&self, item: &str) -> Option<Arc<dyn Foreign>>;
}

/// The server, from inside a route.
pub struct CxServer<'a>(pub &'a Cx);

impl Server for CxServer<'_> {
    fn person(&self) -> Option<Person> {
        self.0.person().cloned()
    }

    async fn item(&self, id: &str) -> Result<Item, Problem> {
        self.0.host().get_item(id, &Default::default()).await
    }

    async fn update_item(&self, id: &str, patch: ItemPatch) -> Result<Item, Problem> {
        self.0.host().update_item(id, &patch).await
    }

    async fn my_settings(&self) -> Result<BTreeMap<String, Value>, Problem> {
        Ok(self.0.host().get_settings().await?.person)
    }

    async fn put_my_settings(&self, values: BTreeMap<String, Value>) -> Result<(), Problem> {
        self.0.host().put_my_settings(&PersonSettings { values }).await
    }

    async fn transcode(&self, request: Value) -> Result<Value, Problem> {
        transcode(self.0.host(), request).await
    }

    async fn granted(&self, capability: &str) -> bool {
        match self.0.host_as_module().grants().await {
            Ok(g) => g.grants.iter().any(|x| x.capability == capability && x.granted),
            Err(_) => false,
        }
    }

    fn reader(&self, item: &str) -> Arc<dyn ReadFile> {
        Arc::new(HostReader { host: self.0.host_as_module().clone(), item: item.into(), rt: tokio::runtime::Handle::current() })
    }

    fn foreign(&self, item: &str) -> Option<Arc<dyn Foreign>> {
        let data = witty::data()?;
        Some(Arc::new(HostForeign {
            host: self.0.host_as_module().clone(),
            item: item.into(),
            data,
            rt: tokio::runtime::Handle::current(),
        }))
    }
}

/// The Host API's `transcode`. Requests are built as the SDK's typed [`TranscodeRequest`]
/// (`witty::host`), so their shape is checked when the module is built, and sent as JSON so the answer
/// can be passed on as the host gave it.
pub async fn transcode(host: &HostClient, request: Value) -> Result<Value, Problem> {
    host.0.call(&witty::host::TRANSCODE, &[]).json(Some(&request)).await
}

/// Reads an item's files through `readItemFile`. It runs on the engine's worker threads (in
/// `spawn_blocking`), so it waits on the runtime with `Handle::block_on`.
struct HostReader {
    host: HostClient,
    item: String,
    rt: tokio::runtime::Handle,
}

impl ReadFile for HostReader {
    fn read(&self, index: i64, off: u64, len: u64) -> io::Result<Vec<u8>> {
        if len == 0 {
            return Ok(vec![]);
        }
        let mut h = HeaderMap::new();
        let range = format!("bytes={off}-{}", off + len - 1);
        h.insert(header::RANGE, range.parse().map_err(io::Error::other)?);
        self.rt.block_on(async {
            let r = self.host.read_item_file(&self.item, index, &Default::default(), h).await.map_err(|p| {
                let kind = match p.status {
                    404 => io::ErrorKind::NotFound,
                    401 | 403 => io::ErrorKind::PermissionDenied,
                    _ => io::ErrorKind::Other,
                };
                io::Error::new(kind, p.to_string())
            })?;
            // A host that ignores Range answers 200 with the whole file: take only what was asked.
            let whole = r.status().as_u16() == 200;
            let limit = if whole { usize::try_from(off + len).unwrap_or(usize::MAX) } else { usize::try_from(len).unwrap_or(usize::MAX) };
            let b = read_limited(r.into_body(), limit).await?;
            Ok(if whole { b.get(usize::try_from(off).unwrap_or(usize::MAX)..).map(<[u8]>::to_vec).unwrap_or_default() } else { b })
        })
    }
}

/// Reads the file a scan asked about through `readScanFile`, from the engine's worker thread.
pub struct HostScanReader {
    pub host: HostClient,
    pub library: String,
    pub path: String,
    pub rt: tokio::runtime::Handle,
}

impl crate::scan::ScanRead for HostScanReader {
    fn read(&self, off: u64, len: u64) -> io::Result<Vec<u8>> {
        let len = len.min(crate::scan::SCAN_READ_MAX);
        if len == 0 {
            return Ok(vec![]);
        }
        let q = witty::host::ReadScanFileParams {
            library: self.library.clone(),
            path: self.path.clone(),
            range: format!("bytes={off}-{}", off + len - 1),
        };
        self.rt.block_on(async {
            let r = match self.host.read_scan_file(&q, HeaderMap::new()).await {
                Ok(r) => r,
                // Past the end: nothing more to read.
                Err(p) if p.status == 416 => return Ok(vec![]),
                Err(p) => return Err(io::Error::other(p.to_string())),
            };
            let limit = usize::try_from(len).unwrap_or(usize::MAX);
            read_limited(r.into_body(), limit).await
        })
    }
}

/// Reads at most `limit` bytes of a body, stopping there.
async fn read_limited(body: axum::body::Body, limit: usize) -> io::Result<Vec<u8>> {
    use tokio_stream::StreamExt;
    let mut s = body.into_data_stream();
    let mut out = Vec::with_capacity(limit.min(crate::itemfs::BLOCK as usize));
    while let Some(c) = s.next().await {
        let c = c.map_err(io::Error::other)?;
        let take = c.len().min(limit - out.len());
        out.extend_from_slice(&c[..take]);
        if out.len() >= limit {
            break;
        }
    }
    Ok(out)
}

/// Makes FLAC of a sheet's sound file through the host's `transcode`, into the data folder, once:
/// the file stays there and is used again.
struct HostForeign {
    host: HostClient,
    item: String,
    data: PathBuf,
    rt: tokio::runtime::Handle,
}

/// The name of the FLAC made for an item's file.
pub fn foreign_name(item: &str, index: i64, name: &str) -> String {
    let safe: String = item.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '-').take(40).collect();
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in name.bytes() {
        h = (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3);
    }
    format!("cuesheets/{safe}-{index}-{h:016x}.flac")
}

impl Foreign for HostForeign {
    fn flac(&self, index: i64, name: &str) -> Result<PathBuf, String> {
        let rel = foreign_name(&self.item, index, name);
        let out = self.data.join(&rel);
        if std::fs::metadata(&out).is_ok_and(|m| m.len() > 0) {
            return Ok(out);
        }
        let _ = std::fs::create_dir_all(out.parent().unwrap_or(Path::new(".")));
        let req = serde_json::to_value(foreign_request(&self.item, index, &rel)).map_err(|e| e.to_string())?;
        self.rt.block_on(transcode(&self.host, req)).map_err(|p| p.to_string())?;
        // The host writes the file; it is done when its size stops changing.
        let until = Instant::now() + Duration::from_secs(15 * 60);
        let mut last = u64::MAX;
        while Instant::now() < until {
            let size = std::fs::metadata(&out).map(|m| m.len()).unwrap_or(0);
            if size > 0 && size == last {
                return Ok(out);
            }
            last = size;
            std::thread::sleep(Duration::from_millis(500));
        }
        Err("making FLAC of this sound file took too long".into())
    }
}

/// The request that makes FLAC of CD audio (44.1 kHz, 16-bit stereo) from one of an item's files,
/// into the module's data folder at `rel`.
pub fn foreign_request(item: &str, index: i64, rel: &str) -> witty::host::TranscodeRequest {
    use witty::host::{TranscodeOutput, TranscodeOutputFormat, TranscodeRequest, TranscodeRequestProfile};
    TranscodeRequest {
        item: Some(item.into()),
        file: Some(json!(index)),
        profile: TranscodeRequestProfile::AudioFile,
        output: Some(TranscodeOutput {
            format: TranscodeOutputFormat::Flac,
            sample_rate: Some(44100),
            bits: Some(16),
            channels: Some(2),
            to: Some(format!("data:{rel}")),
            append: None,
        }),
        ..Default::default()
    }
}

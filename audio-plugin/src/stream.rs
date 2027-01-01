//! Non-blocking HTTP/HTTPS ICY live audio streamer backed by `ureq` (TLS via `rustls`)
//! and `symphonia` (MP3 / AAC / OGG).
//!
//! Feeds stereo `48 kHz` `f32` PCM samples into a bounded lock-protected ring buffer so the
//! audio thread never blocks on network I/O and emits soft FM tuning static while connecting
//! or reconnecting. Stops its network worker cleanly on drop.

use rodio::Source;
use std::collections::VecDeque;
use std::io::{self, Read};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;
use symphonia::core::audio::SampleBuffer;
use symphonia::core::codecs::{DecoderOptions, CODEC_TYPE_NULL};
use symphonia::core::errors::Error as SymphError;
use symphonia::core::formats::FormatOptions;
use symphonia::core::io::{MediaSourceStream, ReadOnlySource};
use symphonia::core::meta::MetadataOptions;
use symphonia::core::probe::Hint;

pub const LIVE_SAMPLE_RATE: u32 = 48_000;
pub const LIVE_CHANNELS: u16 = 2;
const MAX_RING_SAMPLES: usize = 240_000; // 2.5s @ 48 kHz stereo
const HIGH_WATER_SAMPLES: usize = 200_000;
const START_BUFFER_SAMPLES: usize = 43_200; // 0.45s @ 48 kHz stereo
/// Quanto a thread de audio tira do `ring` por vez (~10 ms): uma trava curta por bloco.
const LOCAL_BLOCK_SAMPLES: usize = 960;
const MAX_PLAYLIST_BYTES: usize = 64 * 1024;
const USER_AGENT: &str = concat!("ViceWaves/", env!("CARGO_PKG_VERSION"));

#[derive(Debug, Clone, Default)]
pub struct LiveStreamMeta {
    pub artist: String,
    pub title: String,
    pub status: String,
    pub connected: bool,
    pub seq: u64,
}

impl LiveStreamMeta {
    fn set_status(&mut self, status: &str, connected: bool) {
        if self.status != status || self.connected != connected {
            self.status = status.to_string();
            self.connected = connected;
            self.seq = self.seq.wrapping_add(1).max(1);
        }
    }

    fn set_now_playing(&mut self, artist: String, title: String) {
        if self.artist != artist || self.title != title {
            self.artist = artist;
            self.title = title;
            self.seq = self.seq.wrapping_add(1).max(1);
        }
    }
}

/// Decodes ICY metadata text, using UTF-8 when valid and falling back to ISO-8859-1 so
/// Portuguese/Latin accents never turn into replacement characters.
pub fn decode_icy_text(raw: &[u8]) -> String {
    let trimmed = raw
        .iter()
        .position(|&b| b == 0)
        .map(|i| &raw[..i])
        .unwrap_or(raw);
    match std::str::from_utf8(trimmed) {
        Ok(s) => s.to_string(),
        Err(_) => trimmed.iter().map(|&b| b as char).collect(),
    }
}

/// Extracts `(artist, title)` from an ICY metadata chunk (`StreamTitle='Artist - Song';`).
pub fn parse_icy_stream_title(raw: &[u8]) -> Option<(String, String)> {
    let text = decode_icy_text(raw);
    let lower = text.to_ascii_lowercase();
    let idx = lower.find("streamtitle=")?;
    let after = &text[idx + "streamtitle=".len()..];
    let after = after.trim_start();
    let inner = if let Some(rest) = after.strip_prefix('\'') {
        if let Some(end) = rest.find("';") {
            &rest[..end]
        } else if let Some(end) = rest.rfind('\'') {
            &rest[..end]
        } else {
            rest
        }
    } else if let Some(rest) = after.strip_prefix('"') {
        if let Some(end) = rest.find("\";") {
            &rest[..end]
        } else if let Some(end) = rest.rfind('"') {
            &rest[..end]
        } else {
            rest
        }
    } else {
        after.split(';').next().unwrap_or(after)
    };

    let clean = inner.trim();
    if clean.is_empty() {
        return None;
    }
    for sep in [" - ", " — ", " – "] {
        if let Some((a, t)) = clean.split_once(sep) {
            let artist = a.trim().to_string();
            let title = t.trim().to_string();
            if !title.is_empty() {
                return Some((artist, title));
            }
        }
    }
    Some((String::new(), clean.to_string()))
}

/// Extracts direct `http://` / `https://` stream URLs from `.pls` or `.m3u` playlist bodies.
pub fn extract_playlist_urls(body: &str) -> Vec<String> {
    let mut out = Vec::new();
    for raw_line in body.lines() {
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with('#') || line.starts_with(';') {
            continue;
        }
        let candidate = if line.len() > 5 && line[..4].eq_ignore_ascii_case("file") {
            line.split_once('=').map(|(_, v)| v.trim()).unwrap_or("")
        } else {
            line
        };
        if (candidate.starts_with("http://") || candidate.starts_with("https://"))
            && !out.iter().any(|u| u == candidate)
        {
            out.push(candidate.to_string());
        }
    }
    out
}

/// Smooth RMS automatic gain control that equalizes quiet and loud live radio stations.
pub struct LiveAgc {
    gain: f32,
    rms_sq: f32,
}

impl Default for LiveAgc {
    fn default() -> Self {
        Self::new()
    }
}

impl LiveAgc {
    pub fn new() -> Self {
        Self {
            gain: 1.0,
            rms_sq: 0.16 * 0.16,
        }
    }

    pub fn process_block(&mut self, stereo: &mut [f32]) {
        if stereo.is_empty() {
            return;
        }
        let mut sum_sq = 0.0f32;
        for &s in stereo.iter() {
            sum_sq += s * s;
        }
        let block_sq = sum_sq / (stereo.len() as f32);
        let alpha = if block_sq > self.rms_sq { 0.08 } else { 0.015 };
        self.rms_sq += (block_sq - self.rms_sq) * alpha;
        let rms = self.rms_sq.sqrt();
        let target_gain = if rms > 0.008 {
            (0.16 / rms).clamp(0.35, 2.4)
        } else {
            1.0
        };
        let g_step = if target_gain < self.gain { 0.12 } else { 0.03 };
        self.gain += (target_gain - self.gain) * g_step;
        let g = self.gain;
        for s in stereo.iter_mut() {
            *s = (*s * g).clamp(-0.98, 0.98);
        }
    }
}

/// Reader wrapper that aborts cleanly when `stop` is raised.
///
/// O erro NAO pode ser `ErrorKind::Interrupted`: `Read::read_exact` e o
/// `MediaSourceStream::read_buf_exact` do symphonia tratam `Interrupted` como "tente de novo".
/// Com ele, trocar de radio no meio de uma leitura deixava a thread antiga girando para sempre
/// a 100% de um nucleo.
struct StoppableReader<R: Read> {
    inner: R,
    stop: Arc<AtomicBool>,
}

impl<R: Read> Read for StoppableReader<R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if self.stop.load(Ordering::Acquire) {
            return Err(io::Error::new(io::ErrorKind::ConnectionAborted, "stopped"));
        }
        self.inner.read(buf)
    }
}

/// Strips inline ICY metadata frames every `metaint` bytes so metadata never reaches the decoder.
struct IcyStripperReader<R: Read> {
    inner: R,
    metaint: usize,
    until_meta: usize,
    meta: Arc<Mutex<LiveStreamMeta>>,
}

impl<R: Read> IcyStripperReader<R> {
    fn new(inner: R, metaint: usize, meta: Arc<Mutex<LiveStreamMeta>>) -> Self {
        Self {
            inner,
            metaint,
            until_meta: metaint,
            meta,
        }
    }

    fn read_meta_block(&mut self) -> io::Result<bool> {
        let mut len_byte = [0u8; 1];
        if self.inner.read(&mut len_byte)? == 0 {
            return Ok(false);
        }
        let meta_len = (len_byte[0] as usize) * 16;
        if meta_len > 0 {
            let mut raw = vec![0u8; meta_len];
            self.inner.read_exact(&mut raw)?;
            if let Some((artist, title)) = parse_icy_stream_title(&raw) {
                if let Ok(mut m) = self.meta.lock() {
                    m.set_now_playing(artist, title);
                }
            }
        }
        Ok(true)
    }
}

impl<R: Read> Read for IcyStripperReader<R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if self.metaint == 0 {
            return self.inner.read(buf);
        }
        if buf.is_empty() {
            return Ok(0);
        }
        if self.until_meta == 0 {
            if !self.read_meta_block()? {
                return Ok(0);
            }
            self.until_meta = self.metaint;
        }
        let max_read = buf.len().min(self.until_meta);
        let n = self.inner.read(&mut buf[..max_read])?;
        if n > 0 {
            self.until_meta -= n;
        }
        Ok(n)
    }
}

/// Poe todo quadro AAC no unico cabecalho que o symphonia 0.5 aceita (`FF F1`).
///
/// Metropolitana, PopAsia e varias FMs mandam `FF F9` (MPEG-2): o leitor nunca achava o comeco do
/// som e a radio ficava so no chiado. Tambem tira o CRC (`FF F0`/`FF F8`) e pula lixo entre quadros.
struct AdtsFixReader<R: Read> {
    inner: R,
    raw: Vec<u8>,
    out: Vec<u8>,
    out_pos: usize,
    synced: bool,
    skipped: usize,
}

/// Bytes sem nenhum quadro AAC antes de desistir (nao e ADTS).
const MAX_ADTS_SKIP: usize = 64 * 1024;

/// `(tamanho do quadro, tamanho do cabecalho)` se `b` comeca com um cabecalho ADTS possivel.
fn adts_frame(b: &[u8]) -> Option<(usize, usize)> {
    if b.len() < 7 || b[0] != 0xFF || b[1] & 0xF6 != 0xF0 || (b[2] >> 2) & 15 > 12 {
        return None;
    }
    let len = ((b[3] as usize & 3) << 11) | ((b[4] as usize) << 3) | (b[5] as usize >> 5);
    let head = if b[1] & 1 == 1 { 7 } else { 9 };
    (len > head).then_some((len, head))
}

impl<R: Read> AdtsFixReader<R> {
    fn new(inner: R) -> Self {
        Self { inner, raw: Vec::new(), out: Vec::new(), out_pos: 0, synced: false, skipped: 0 }
    }

    fn fill(&mut self, want: usize) -> io::Result<bool> {
        let mut tmp = [0u8; 2048];
        while self.raw.len() < want {
            let n = self.inner.read(&mut tmp)?;
            if n == 0 {
                return Ok(false);
            }
            self.raw.extend_from_slice(&tmp[..n]);
        }
        Ok(true)
    }

    /// Deixa em `out` o proximo quadro ja convertido. `false` = acabou.
    fn next_frame(&mut self) -> io::Result<bool> {
        loop {
            if !self.fill(7)? {
                return Ok(false);
            }
            if let Some((len, head)) = adts_frame(&self.raw) {
                // Fora de sincronia, so confia se o quadro seguinte tambem comecar no lugar certo.
                let sure = self.synced || {
                    if !self.fill(len + 7)? {
                        return Ok(false);
                    }
                    adts_frame(&self.raw[len..]).is_some()
                };
                if sure {
                    if !self.fill(len)? {
                        return Ok(false);
                    }
                    let new_len = len - head + 7;
                    self.out.clear();
                    self.out_pos = 0;
                    self.out.extend_from_slice(&self.raw[..7]);
                    self.out[1] = 0xF1;
                    self.out[3] = (self.out[3] & !3) | (new_len >> 11) as u8;
                    self.out[4] = (new_len >> 3) as u8;
                    self.out[5] = (self.out[5] & 0x1F) | ((new_len & 7) << 5) as u8;
                    self.out.extend_from_slice(&self.raw[head..len]);
                    self.raw.drain(..len);
                    self.synced = true;
                    self.skipped = 0;
                    return Ok(true);
                }
            }
            self.synced = false;
            let skip = self.raw[1..].iter().position(|&b| b == 0xFF).map_or(self.raw.len(), |i| i + 1);
            self.raw.drain(..skip);
            self.skipped += skip;
            if self.skipped > MAX_ADTS_SKIP {
                return Err(io::Error::new(io::ErrorKind::InvalidData, "sem quadros AAC"));
            }
        }
    }
}

impl<R: Read> Read for AdtsFixReader<R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if buf.is_empty() {
            return Ok(0);
        }
        if self.out_pos >= self.out.len() && !self.next_frame()? {
            return Ok(0);
        }
        let n = buf.len().min(self.out.len() - self.out_pos);
        buf[..n].copy_from_slice(&self.out[self.out_pos..self.out_pos + n]);
        self.out_pos += n;
        Ok(n)
    }
}

fn lock_meta(meta: &Arc<Mutex<LiveStreamMeta>>, f: impl FnOnce(&mut LiveStreamMeta)) {
    let mut guard = meta.lock().unwrap_or_else(|p| {
        meta.clear_poison();
        p.into_inner()
    });
    f(&mut guard);
}

fn sleep_check_stop(stop: &AtomicBool, dur: Duration) -> bool {
    let mut left = dur;
    let slice = Duration::from_millis(80);
    while !left.is_zero() {
        if stop.load(Ordering::Acquire) {
            return true;
        }
        let step = left.min(slice);
        thread::sleep(step);
        left = left.saturating_sub(step);
    }
    stop.load(Ordering::Acquire)
}

fn is_playlist_url(url: &str) -> bool {
    let lower = url.split('?').next().unwrap_or(url).to_ascii_lowercase();
    lower.ends_with(".pls") || lower.ends_with(".m3u")
}

fn content_type_hint(content_type: &str, url: &str) -> Option<&'static str> {
    let ct = content_type.to_ascii_lowercase();
    if ct.contains("mpeg") || ct.contains("mp3") {
        Some("mp3")
    } else if ct.contains("aac") || ct.contains("mp4") {
        Some("aac")
    } else if ct.contains("ogg") || ct.contains("vorbis") || ct.contains("opus") {
        Some("ogg")
    } else if ct.contains("flac") {
        Some("flac")
    } else {
        let lower = url.split('?').next().unwrap_or(url).to_ascii_lowercase();
        if lower.ends_with(".mp3") {
            Some("mp3")
        } else if lower.ends_with(".aac") || lower.ends_with(".m4a") {
            Some("aac")
        } else if lower.ends_with(".ogg") {
            Some("ogg")
        } else {
            None
        }
    }
}

fn is_playlist_content_type(ct: &str) -> bool {
    let lower = ct.to_ascii_lowercase();
    lower.contains("scpls")
        || lower.contains("mpegurl")
        || lower.contains("x-ms-wax")
        || lower.starts_with("text/")
}

fn resolve_radio_browser_uuid(agent: &ureq::Agent, uuid: &str) -> Option<String> {
    for host in ["de1.api.radio-browser.info", "at1.api.radio-browser.info"] {
        let url = format!("https://{host}/json/stations/byuuid?uuids={uuid}");
        let Ok(resp) = agent.get(&url).set("User-Agent", USER_AGENT).call() else {
            continue;
        };
        let Ok(text) = resp.into_string() else {
            continue;
        };
        let Ok(rows) = serde_json::from_str::<Vec<serde_json::Value>>(&text) else {
            continue;
        };
        if let Some(first) = rows.first() {
            let resolved = first
                .get("url_resolved")
                .and_then(|v| v.as_str())
                .filter(|s| s.starts_with("http"))
                .or_else(|| {
                    first
                        .get("url")
                        .and_then(|v| v.as_str())
                        .filter(|s| s.starts_with("http"))
                });
            if let Some(u) = resolved {
                return Some(u.to_string());
            }
        }
    }
    None
}

fn downmix_to_stereo(src: &[f32], src_ch: usize, out: &mut Vec<f32>) {
    out.clear();
    if src_ch == 0 {
        return;
    }
    let frames = src.len() / src_ch;
    out.reserve(frames * 2);
    for f in 0..frames {
        let base = f * src_ch;
        let (l, r) = match src_ch {
            1 => (src[base], src[base]),
            2 => (src[base], src[base + 1]),
            _ => {
                let c = src[base + 2] * 0.707;
                (src[base] + c, src[base + 1] + c)
            }
        };
        out.push(l);
        out.push(r);
    }
}

fn resample_stereo_linear(
    src: &[f32],
    src_sr: u32,
    dst_sr: u32,
    pos: &mut f64,
    prev: &mut [f32; 2],
    out: &mut Vec<f32>,
) {
    out.clear();
    let frames = src.len() / 2;
    if frames == 0 || src_sr == 0 || dst_sr == 0 {
        return;
    }
    if src_sr == dst_sr {
        out.extend_from_slice(src);
        prev[0] = src[(frames - 1) * 2];
        prev[1] = src[(frames - 1) * 2 + 1];
        *pos = 0.0;
        return;
    }
    let step = (src_sr as f64) / (dst_sr as f64);
    let mut p = *pos;
    let limit = frames as f64;
    while p < limit {
        let idx = p.floor() as isize;
        let frac = (p - idx as f64) as f32;
        let (l0, r0) = if idx <= 0 {
            (prev[0], prev[1])
        } else {
            let k = (idx - 1) as usize;
            (src[k * 2], src[k * 2 + 1])
        };
        let k1 = idx.clamp(0, frames as isize - 1) as usize;
        let (l1, r1) = (src[k1 * 2], src[k1 * 2 + 1]);
        out.push(l0 + (l1 - l0) * frac);
        out.push(r0 + (r1 - r0) * frac);
        p += step;
    }
    *pos = p - limit;
    prev[0] = src[(frames - 1) * 2];
    prev[1] = src[(frames - 1) * 2 + 1];
}

/// Sessao mais curta que isto nao conta como "radio pegando": tenta o proximo endereco.
const MIN_GOOD_SECS: f32 = 15.0;
/// Quadros seguidos sem virar som (~3 s) antes de desistir deste endereco.
const MAX_BAD_PACKETS: u32 = 130;

/// Como terminou uma conexao: quanto som saiu dela e por que parou.
#[derive(Debug, Clone, Default)]
struct StreamEnd {
    heard_secs: f32,
    rate: u32,
    why: String,
}

impl StreamEnd {
    fn fail(why: impl Into<String>) -> Self {
        Self { why: why.into(), ..Self::default() }
    }
    fn good(&self) -> bool {
        self.heard_secs >= MIN_GOOD_SECS
    }
}

/// Falhas de radio ao vivo esperando para ir ao `vise.log` (a thread de rede nao fala com o host).
static LIVE_LOG: Mutex<Vec<String>> = Mutex::new(Vec::new());

fn note_live(msg: String) {
    let mut q = LIVE_LOG.lock().unwrap_or_else(|p| p.into_inner());
    if q.len() < 32 {
        q.push(msg);
    }
}

pub fn take_live_log() -> Vec<String> {
    LIVE_LOG.try_lock().map(|mut q| std::mem::take(&mut *q)).unwrap_or_default()
}

/// Ordem das tentativas: comeca no endereco que tocou por ultimo.
fn try_order(count: usize, start: usize) -> Vec<usize> {
    (0..count).map(|i| (start + i) % count.max(1)).collect()
}

/// [`run_single_stream`] a prova de panic: um quadro corrompido que derrube o decodificador vira
/// "conexao caiu" (reconecta) em vez de matar a thread e deixar so chiado para sempre.
fn run_stream_guarded(
    agent: &ureq::Agent,
    url: &str,
    stop: &Arc<AtomicBool>,
    ring: &Arc<Mutex<VecDeque<f32>>>,
    buffering: &Arc<AtomicBool>,
    meta: &Arc<Mutex<LiveStreamMeta>>,
) -> StreamEnd {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        run_single_stream(agent, url, stop, ring, buffering, meta, 0)
    }))
    .unwrap_or_else(|_| StreamEnd::fail("decodificador quebrou"))
}

fn run_single_stream(
    agent: &ureq::Agent,
    url: &str,
    stop: &Arc<AtomicBool>,
    ring: &Arc<Mutex<VecDeque<f32>>>,
    buffering: &Arc<AtomicBool>,
    meta: &Arc<Mutex<LiveStreamMeta>>,
    depth: u8,
) -> StreamEnd {
    if stop.load(Ordering::Acquire) || depth > 2 {
        return StreamEnd::fail("parado");
    }

    let resp = match agent
        .get(url)
        .set("User-Agent", USER_AGENT)
        .set("Icy-MetaData", "1")
        .call()
    {
        Ok(r) => r,
        Err(e) => {
            return StreamEnd::fail(match e {
                ureq::Error::Status(code, _) => format!("servidor respondeu {code}"),
                ureq::Error::Transport(t) => format!("sem conexao ({:?})", t.kind()),
            })
        }
    };

    let content_type = resp.header("Content-Type").unwrap_or("").to_string();
    if is_playlist_url(url) || is_playlist_content_type(&content_type) {
        let mut body = Vec::new();
        let mut limited = resp.into_reader().take(MAX_PLAYLIST_BYTES as u64);
        if limited.read_to_end(&mut body).is_err() {
            return StreamEnd::fail("lista nao abriu");
        }
        let text = String::from_utf8_lossy(&body);
        let urls = extract_playlist_urls(&text);
        let mut last = StreamEnd::fail("lista vazia");
        for sub in urls {
            last = run_single_stream(agent, &sub, stop, ring, buffering, meta, depth + 1);
            if last.good() || stop.load(Ordering::Acquire) {
                break;
            }
        }
        return last;
    }

    let metaint = resp
        .header("icy-metaint")
        .and_then(|v| v.trim().parse::<usize>().ok())
        .unwrap_or(0);
    let hint_ext = content_type_hint(&content_type, url);

    let stoppable = StoppableReader {
        inner: resp.into_reader(),
        stop: Arc::clone(stop),
    };
    let stripper = IcyStripperReader::new(stoppable, metaint, Arc::clone(meta));
    let is_adts = hint_ext == Some("aac") && !content_type.to_ascii_lowercase().contains("mp4");
    let source: Box<dyn symphonia::core::io::MediaSource> = if is_adts {
        Box::new(ReadOnlySource::new(AdtsFixReader::new(stripper)))
    } else {
        Box::new(ReadOnlySource::new(stripper))
    };
    let mss = MediaSourceStream::new(source, Default::default());
    let mut hint = Hint::new();
    if let Some(ext) = hint_ext {
        hint.with_extension(ext);
    }

    let probed = match symphonia::default::get_probe().format(
        &hint,
        mss,
        &FormatOptions::default(),
        &MetadataOptions::default(),
    ) {
        Ok(p) => p,
        Err(e) => return StreamEnd::fail(format!("formato nao reconhecido ({content_type}): {e}")),
    };
    let mut format = probed.format;
    let Some(track) = format
        .tracks()
        .iter()
        .find(|t| t.codec_params.codec != CODEC_TYPE_NULL)
    else {
        return StreamEnd::fail("sem faixa de audio");
    };
    let track_id = track.id;
    let mut decoder =
        match symphonia::default::get_codecs().make(&track.codec_params, &DecoderOptions::default())
        {
            Ok(d) => d,
            Err(e) => return StreamEnd::fail(format!("sem decodificador: {e}")),
        };

    let mut sample_buf: Option<SampleBuffer<f32>> = None;
    let mut stereo_buf = Vec::<f32>::new();
    let mut out_buf = Vec::<f32>::new();
    let mut resample_pos = 0.0f64;
    let mut resample_prev = [0.0f32; 2];
    let mut agc = LiveAgc::new();
    let mut connected_once = false;
    let mut end = StreamEnd::default();
    let mut bad_packets = 0u32;

    while !stop.load(Ordering::Acquire) {
        let packet = match format.next_packet() {
            Ok(p) => p,
            // ResetRequired: comecou outro fluxo (OGG encadeado, comum em Icecast) com faixa e
            // decodificador novos. Seguir com os antigos descartava todos os pacotes (mudo para
            // sempre); sair do laco reconecta em ~1 s e a radio volta.
            Err(e) => {
                end.why = format!("conexao caiu: {e}");
                break;
            }
        };
        if packet.track_id() != track_id {
            continue;
        }
        let decoded = match decoder.decode(&packet) {
            Ok(d) => d,
            // Um quadro ruim passa batido; so quadro ruim e chiado para sempre: troca de endereco.
            Err(SymphError::DecodeError(e)) => {
                bad_packets += 1;
                if bad_packets > MAX_BAD_PACKETS {
                    end.why = format!("som ilegivel: {e}");
                    break;
                }
                continue;
            }
            Err(e) => {
                end.why = format!("decodificador parou: {e}");
                break;
            }
        };
        let spec = *decoded.spec();
        let ch = spec.channels.count();
        let sr = spec.rate;
        let frames = decoded.frames();
        if ch == 0 || sr == 0 || frames == 0 {
            continue;
        }
        bad_packets = 0;
        end.rate = sr;
        end.heard_secs += frames as f32 / sr as f32;
        let needed = (frames as u64) * (ch as u64);
        let recreate = sample_buf
            .as_ref()
            .map(|b| b.capacity() < needed as usize)
            .unwrap_or(true);
        if recreate {
            sample_buf = Some(SampleBuffer::new(frames as u64, spec));
        }
        let buf = sample_buf.as_mut().unwrap();
        buf.copy_interleaved_ref(decoded);

        downmix_to_stereo(buf.samples(), ch, &mut stereo_buf);
        resample_stereo_linear(
            &stereo_buf,
            sr,
            LIVE_SAMPLE_RATE,
            &mut resample_pos,
            &mut resample_prev,
            &mut out_buf,
        );
        agc.process_block(&mut out_buf);

        if !out_buf.is_empty() {
            if !connected_once {
                connected_once = true;
                lock_meta(meta, |m| m.set_status("Ao Vivo", true));
            }
            loop {
                if stop.load(Ordering::Acquire) {
                    return end;
                }
                let len = {
                    let guard = ring.lock().unwrap_or_else(|p| {
                        ring.clear_poison();
                        p.into_inner()
                    });
                    guard.len()
                };
                if len <= HIGH_WATER_SAMPLES {
                    break;
                }
                if sleep_check_stop(stop, Duration::from_millis(15)) {
                    return end;
                }
            }
            let mut guard = ring.lock().unwrap_or_else(|p| {
                ring.clear_poison();
                p.into_inner()
            });
            for &s in &out_buf {
                if guard.len() >= MAX_RING_SAMPLES {
                    guard.pop_front();
                }
                guard.push_back(s);
            }
            if guard.len() >= START_BUFFER_SAMPLES {
                buffering.store(false, Ordering::Release);
            }
        }
    }

    end
}

/// Rodio `Source` that pulls decoded live radio PCM from a background HTTP/ICY thread.
pub struct LiveStreamSource {
    ring: Arc<Mutex<VecDeque<f32>>>,
    /// Bloco ja retirado do `ring` (sempre pares L/R), consumido sem trava amostra a amostra.
    local: Vec<f32>,
    local_pos: usize,
    stop: Arc<AtomicBool>,
    buffering: Arc<AtomicBool>,
    noise_state: u32,
    noise_lp: f32,
    noise_ch: bool,
    noise_last: f32,
}

impl LiveStreamSource {
    pub fn spawn(
        primary_url: String,
        fallback_urls: Vec<String>,
        radio_browser_uuid: Option<String>,
        station_name: String,
    ) -> (Self, Arc<Mutex<LiveStreamMeta>>) {
        let ring = Arc::new(Mutex::new(VecDeque::with_capacity(START_BUFFER_SAMPLES * 2)));
        let stop = Arc::new(AtomicBool::new(false));
        let buffering = Arc::new(AtomicBool::new(true));
        let meta = Arc::new(Mutex::new(LiveStreamMeta {
            artist: String::new(),
            title: String::new(),
            status: "Conectando ao vivo...".to_string(),
            connected: false,
            seq: 1,
        }));

        let w_ring = Arc::clone(&ring);
        let w_stop = Arc::clone(&stop);
        let w_buffering = Arc::clone(&buffering);
        let w_meta = Arc::clone(&meta);

        let _ = thread::Builder::new()
            .name("vw-live-stream".to_string())
            .spawn(move || {
                let agent = ureq::AgentBuilder::new()
                    .timeout_connect(Duration::from_secs(5))
                    .timeout_read(Duration::from_secs(8))
                    .redirects(6)
                    .build();

                let mut backoff_secs = 1u64;
                let mut start = 0usize;
                while !w_stop.load(Ordering::Acquire) {
                    let mut candidates = Vec::with_capacity(1 + fallback_urls.len());
                    candidates.push(primary_url.clone());
                    for fb in &fallback_urls {
                        if !fb.trim().is_empty() && !candidates.iter().any(|u| u == fb) {
                            candidates.push(fb.clone());
                        }
                    }

                    let mut connected = false;
                    for idx in try_order(candidates.len(), start) {
                        if w_stop.load(Ordering::Acquire) {
                            return;
                        }
                        let url = &candidates[idx];
                        let end =
                            run_stream_guarded(&agent, url, &w_stop, &w_ring, &w_buffering, &w_meta);
                        if w_stop.load(Ordering::Acquire) {
                            return;
                        }
                        note_live(format!(
                            "{station_name}: endereco {} de {} parou depois de {:.0}s ({})",
                            idx + 1,
                            candidates.len(),
                            end.heard_secs,
                            end.why
                        ));
                        if end.good() {
                            start = idx;
                            connected = true;
                            break;
                        }
                    }

                    if !connected {
                        if let Some(uuid) = radio_browser_uuid.as_deref() {
                            if let Some(fresh) = resolve_radio_browser_uuid(&agent, uuid)
                                .filter(|u| !candidates.contains(u))
                            {
                                connected = run_stream_guarded(
                                    &agent, &fresh, &w_stop, &w_ring, &w_buffering, &w_meta,
                                )
                                .good();
                            }
                        }
                    }

                    if w_stop.load(Ordering::Acquire) {
                        return;
                    }

                    // Nao forca o chiado aqui: ainda ha ate ~2 s de musica no `ring`. Quem toca liga
                    // `buffering` sozinho se o `ring` secar; reconectou antes disso, nem se nota.
                    if connected {
                        backoff_secs = 1;
                    } else {
                        lock_meta(&w_meta, |m| m.set_status("Reconectando...", false));
                    }
                    if sleep_check_stop(&w_stop, Duration::from_secs(backoff_secs)) {
                        return;
                    }
                    backoff_secs = (backoff_secs * 2).min(8);
                }
            });

        (
            Self {
                ring,
                local: Vec::with_capacity(LOCAL_BLOCK_SAMPLES),
                local_pos: 0,
                stop,
                buffering,
                noise_state: 0x1234_5678,
                noise_lp: 0.0,
                noise_ch: false,
                noise_last: 0.0,
            },
            meta,
        )
    }

    /// Puxa o proximo bloco do `ring`, sempre em quadros estereo inteiros.
    fn refill_local(&mut self) -> bool {
        self.local.clear();
        self.local_pos = 0;
        let mut guard = self.ring.lock().unwrap_or_else(|p| {
            self.ring.clear_poison();
            p.into_inner()
        });
        let n = guard.len().min(LOCAL_BLOCK_SAMPLES) & !1;
        self.local.extend(guard.drain(..n));
        n > 0
    }

    fn next_static_sample(&mut self) -> f32 {
        // Soft low-pass FM tuning static emitted only during connect/reconnect buffering.
        self.noise_ch = !self.noise_ch;
        if self.noise_ch {
            let mut x = self.noise_state;
            x ^= x << 13;
            x ^= x >> 17;
            x ^= x << 5;
            self.noise_state = x;
            let white = ((x as f32) / (u32::MAX as f32)) * 2.0 - 1.0;
            self.noise_lp += (white - self.noise_lp) * 0.14;
            self.noise_last = self.noise_lp * 0.022;
        }
        self.noise_last
    }
}

impl Drop for LiveStreamSource {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
    }
}

impl Iterator for LiveStreamSource {
    type Item = f32;

    fn next(&mut self) -> Option<f32> {
        // Termina o quadro de chiado antes de voltar para a musica: trocar no meio do par
        // invertia os canais esquerdo/direito dali em diante.
        if self.noise_ch {
            return Some(self.next_static_sample());
        }
        // Antes, cada amostra tentava a trava e, se a thread de rede estivesse gravando, saia uma
        // amostra de chiado no meio da musica (estalo + canais trocados).
        if self.local_pos >= self.local.len() {
            if self.buffering.load(Ordering::Acquire) {
                return Some(self.next_static_sample());
            }
            if !self.refill_local() {
                self.buffering.store(true, Ordering::Release);
                return Some(self.next_static_sample());
            }
        }
        let s = self.local[self.local_pos];
        self.local_pos += 1;
        Some(s)
    }
}

impl Source for LiveStreamSource {
    fn current_frame_len(&self) -> Option<usize> {
        None
    }

    fn channels(&self) -> u16 {
        LIVE_CHANNELS
    }

    fn sample_rate(&self) -> u32 {
        LIVE_SAMPLE_RATE
    }

    fn total_duration(&self) -> Option<Duration> {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    #[test]
    fn parse_icy_stream_title_handles_separators_and_latin1() {
        let utf8 = b"StreamTitle='Legi\xc3\xa3o Urbana - Tempo Perdido';";
        assert_eq!(
            parse_icy_stream_title(utf8),
            Some(("Legião Urbana".to_string(), "Tempo Perdido".to_string()))
        );

        let latin1 = b"StreamTitle='Chit\xe3ozinho & Xoror\xf3 \x96 Evid\xeancias';";
        let parsed = parse_icy_stream_title(latin1).unwrap();
        assert!(parsed.1.contains("Evidências"));

        let no_sep = b"StreamTitle='Jovem Pan Ao Vivo';\0\0\0";
        assert_eq!(
            parse_icy_stream_title(no_sep),
            Some((String::new(), "Jovem Pan Ao Vivo".to_string()))
        );
        assert_eq!(parse_icy_stream_title(b"StreamTitle='';"), None);
    }

    #[test]
    fn icy_stripper_extracts_metadata_without_corrupting_audio() {
        let mut raw = Vec::new();
        raw.extend_from_slice(b"ABCD");
        let meta_txt = b"StreamTitle='Queen - Radio Ga Ga';";
        let blocks = (meta_txt.len() + 15) / 16;
        raw.push(blocks as u8);
        raw.extend_from_slice(meta_txt);
        raw.resize(raw.len() + (blocks * 16 - meta_txt.len()), 0);
        raw.extend_from_slice(b"EFGH");

        let meta = Arc::new(Mutex::new(LiveStreamMeta::default()));
        let mut reader = IcyStripperReader::new(Cursor::new(raw), 4, Arc::clone(&meta));
        let mut audio = Vec::new();
        reader.read_to_end(&mut audio).unwrap();

        assert_eq!(audio, b"ABCDEFGH");
        let m = meta.lock().unwrap();
        assert_eq!(m.artist, "Queen");
        assert_eq!(m.title, "Radio Ga Ga");
        assert!(m.seq >= 1);
    }

    /// Regressao: com `Interrupted`, `read_exact` repetia a leitura para sempre depois do stop.
    #[test]
    fn stopped_reader_ends_read_exact_instead_of_spinning() {
        let stop = Arc::new(AtomicBool::new(true));
        let mut reader = StoppableReader {
            inner: Cursor::new(vec![0u8; 64]),
            stop,
        };
        let err = reader.read(&mut [0u8; 4]).unwrap_err();
        assert_ne!(err.kind(), io::ErrorKind::Interrupted);
        assert!(reader.read_exact(&mut [0u8; 16]).is_err());
    }

    fn source_with(samples: &[f32]) -> LiveStreamSource {
        LiveStreamSource {
            ring: Arc::new(Mutex::new(samples.iter().copied().collect())),
            local: Vec::new(),
            local_pos: 0,
            stop: Arc::new(AtomicBool::new(false)),
            buffering: Arc::new(AtomicBool::new(false)),
            noise_state: 0x1234_5678,
            noise_lp: 0.0,
            noise_ch: false,
            noise_last: 0.0,
        }
    }

    #[test]
    fn live_source_keeps_left_right_order_across_underrun() {
        let music: Vec<f32> = (0..3000).map(|i| if i % 2 == 0 { 0.5 } else { -0.5 }).collect();
        let mut src = source_with(&music);
        for i in 0..music.len() {
            assert_eq!(src.next(), Some(music[i]), "amostra {i}");
        }
        // Secou: chiado. Pega so a metade esquerda de um quadro e entao a musica volta.
        assert!(src.next().unwrap().abs() < 0.1);
        src.ring.lock().unwrap().extend([0.5, -0.5]);
        src.buffering.store(false, Ordering::Release);
        assert!(src.next().unwrap().abs() < 0.1, "completa o quadro de chiado");
        assert_eq!(src.next(), Some(0.5));
        assert_eq!(src.next(), Some(-0.5));
    }

    #[test]
    fn extract_playlist_urls_parses_pls_and_m3u() {
        let pls = "[playlist]\nFile1=https://example.com/a.mp3\nTitle1=Test\nFile2=http://example.com/b.aac\nFile3=https://example.com/a.mp3\n";
        assert_eq!(
            extract_playlist_urls(pls),
            vec!["https://example.com/a.mp3", "http://example.com/b.aac"]
        );

        let m3u = "#EXTM3U\n#EXTINF:-1,Station\nhttps://example.com/live.ogg\n";
        assert_eq!(
            extract_playlist_urls(m3u),
            vec!["https://example.com/live.ogg"]
        );
    }

    #[test]
    fn live_agc_levels_quiet_and_loud_signals_within_bounds() {
        let mut agc = LiveAgc::new();
        let mut last_quiet = 0.0f32;
        for _ in 0..160 {
            let mut quiet = vec![0.04f32; 2048];
            agc.process_block(&mut quiet);
            last_quiet = quiet[0];
        }
        assert!(last_quiet > 0.04 && last_quiet <= 0.11, "quiet={last_quiet}");

        let mut last_loud = 0.0f32;
        for _ in 0..160 {
            let mut loud = vec![0.8f32; 2048];
            agc.process_block(&mut loud);
            last_loud = loud[0];
        }
        assert!(last_loud < 0.8 && last_loud >= 0.25, "loud={last_loud}");
    }

    fn adts(b1: u8, body: &[u8]) -> Vec<u8> {
        let head = if b1 & 1 == 1 { 7 } else { 9 };
        let len = head + body.len();
        let mut f = vec![0xFF, b1, 0x5C, 0x80 | (len >> 11) as u8, (len >> 3) as u8, ((len & 7) << 5) as u8 | 0x1F, 0xFC];
        f.resize(head, 0xAA);
        f.extend_from_slice(body);
        f
    }

    /// Regressao: Metropolitana e PopAsia mandam `FF F9` e ficavam so no chiado.
    #[test]
    fn every_aac_header_becomes_the_one_the_decoder_knows() {
        for b1 in [0xF1u8, 0xF9, 0xF0, 0xF8] {
            let mut raw = vec![1, 0xFF, 2, 3];
            let mut want = Vec::new();
            for i in 0..5u8 {
                let body = vec![i; 300 + i as usize];
                raw.extend(adts(b1, &body));
                want.extend(adts(0xF1, &body));
                if i == 2 {
                    raw.extend([9, 9, 0xFF, 9]);
                }
            }
            raw.extend(adts(b1, &[7; 20]));
            want.extend(adts(0xF1, &[7; 20]));
            let mut got = Vec::new();
            AdtsFixReader::new(Cursor::new(raw)).read_to_end(&mut got).unwrap();
            assert_eq!(got, want, "cabecalho {b1:02X}");
        }
        let junk = AdtsFixReader::new(Cursor::new(vec![0u8; MAX_ADTS_SKIP * 2])).read_to_end(&mut Vec::new());
        assert!(junk.is_err(), "sem quadro AAC vai para o endereco reserva");
    }

    #[test]
    fn retry_starts_at_the_address_that_worked() {
        assert_eq!(try_order(3, 0), vec![0, 1, 2]);
        assert_eq!(try_order(3, 2), vec![2, 0, 1]);
        assert!(try_order(0, 0).is_empty());
        assert!(!StreamEnd { heard_secs: 3.0, ..Default::default() }.good(), "tocou 3 s e caiu");
    }

    /// Toca de verdade cada radio ao vivo com o decodificador do mod. Precisa de internet:
    /// `cargo test --lib radios_ao_vivo -- --ignored --nocapture`. `RADIOS_EXTRA` = linhas `nome|url`.
    #[test]
    #[ignore]
    fn radios_ao_vivo_tocam_de_verdade() {
        let mut list: Vec<(String, String)> = Vec::new();
        for e in crate::world_radio::default_world_radios() {
            list.push((e.id.clone(), e.url.clone()));
            for f in e.fallback_urls {
                list.push((format!("{} (reserva)", e.id), f));
            }
        }
        for l in std::env::var("RADIOS_EXTRA").unwrap_or_default().lines() {
            if let Some((n, u)) = l.trim().split_once('|') {
                list.push((n.to_string(), u.to_string()));
            }
        }
        let jobs: Vec<_> = list
            .into_iter()
            .map(|(name, url)| {
                thread::spawn(move || {
                    let agent = ureq::AgentBuilder::new()
                        .timeout_connect(Duration::from_secs(5))
                        .timeout_read(Duration::from_secs(8))
                        .redirects(6)
                        .build();
                    let stop = Arc::new(AtomicBool::new(false));
                    let ring = Arc::new(Mutex::new(VecDeque::new()));
                    let (s2, r2) = (Arc::clone(&stop), Arc::clone(&ring));
                    let eater = thread::spawn(move || {
                        let (mut all, mut n, mut late) = (0f64, 0u64, 0u64);
                        let t0 = std::time::Instant::now();
                        let mut mark = None;
                        while t0.elapsed() < Duration::from_secs(40) {
                            thread::sleep(Duration::from_millis(50));
                            let got: Vec<f32> = r2.lock().unwrap().drain(..).collect();
                            let pairs = (got.len() / 2) as u64;
                            all += got.iter().map(|x| (x * x) as f64).sum::<f64>() * 0.5;
                            n += pairs;
                            // Depois de 15 s a rajada inicial ja passou: sobra a velocidade real.
                            if t0.elapsed() > Duration::from_secs(15) {
                                if mark.is_some() {
                                    late += pairs;
                                }
                                mark.get_or_insert_with(std::time::Instant::now);
                            }
                        }
                        let speed = late as f64 / 48_000.0 / mark.map_or(1.0, |m| m.elapsed().as_secs_f64());
                        s2.store(true, Ordering::Release);
                        (n as f64 / 48_000.0, (all / n.max(1) as f64).sqrt(), speed)
                    });
                    let end = run_stream_guarded(
                        &agent,
                        &url,
                        &stop,
                        &ring,
                        &Arc::new(AtomicBool::new(true)),
                        &Arc::new(Mutex::new(LiveStreamMeta::default())),
                    );
                    stop.store(true, Ordering::Release);
                    let (secs, rms, speed) = eater.join().unwrap();
                    format!(
                        "RADIO {name:34} {} som={secs:5.1}s taxa={:5} volume={rms:.3} velocidade={speed:.2} {} {url}",
                        if secs > 8.0 && rms > 0.005 { "OK  " } else { "RUIM" },
                        end.rate,
                        end.why
                    )
                })
            })
            .collect();
        for j in jobs {
            println!("{}", j.join().unwrap());
        }
    }
}

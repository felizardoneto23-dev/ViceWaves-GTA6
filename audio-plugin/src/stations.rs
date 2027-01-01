//! Station folder scanner, `station.ini` parser, cover lookup, and audio duration probing.

use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Component, Path, PathBuf};
use symphonia::core::formats::FormatOptions;
use symphonia::core::io::MediaSourceStream;
use symphonia::core::meta::{MetadataOptions, StandardTagKey};
use symphonia::core::probe::Hint;
use zip::ZipArchive;

pub const AUDIO_EXTS: &[&str] = &["mp3", "wav", "ogg", "flac", "m4a", "aac"];
pub const IMAGE_EXTS: &[&str] = &["png", "jpg", "jpeg", "bmp"];
pub const VINHETA_DIRS: &[&str] = &["vinhetas", "dj", "intros", "jingles"];
pub const HITS_DIRS: &[&str] = &["hits", "destaques", "primeira_fileira", "top"];
const PACK_EXTS: &[&str] = &["zip", "vwpack"];
const MAX_PACK_FILE_BYTES: u64 = 512 * 1024 * 1024;
const MAX_PACK_TOTAL_BYTES: u64 = 2 * 1024 * 1024 * 1024;
const MAX_PACK_DEPTH: usize = 5;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum StationMode {
    Radio,
    Podcast,
}

#[derive(Debug, Clone)]
pub struct TrackInfo {
    pub path: PathBuf,
    pub title: String,
    pub artist: String,
    pub duration_secs: f64,
    pub is_hit: bool,
}

impl TrackInfo {
    pub fn display_line(&self) -> String {
        if self.artist.is_empty() {
            self.title.clone()
        } else {
            format!("{} — {}", self.title, self.artist)
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VinhetaContext {
    General,
    Morning,
    Afternoon,
    Night,
    /// Madrugada de verdade (23h-4h): "tres da manha" as 19h soa errado.
    LateNight,
    Rain,
    HighSpeed,
    Wanted,
    Club,
    Driving,
    Speaker,
    Headphones,
    RareCar,
    ChaseEscaped,
    AirJump,
    Crash,
    PodcastIntro,
    PodcastOutro,
}

#[derive(Debug, Clone)]
pub struct VinhetaClip {
    pub track: TrackInfo,
    pub contexts: Vec<VinhetaContext>,
    pub target_track_query: Option<String>,
}

#[derive(Debug, Clone)]
pub struct Station {
    pub id: String,
    pub name: String,
    pub subtitle: String,
    pub badge: String,
    pub category: String,
    pub club: bool,
    pub wheel: Option<bool>,
    pub mode: StationMode,
    pub accent: String,
    pub shuffle: bool,
    pub vinheta_every: usize,
    /// Absolute path to cover image (decoded into static RGBA8 canvas slots on background thread).
    pub cover_path: Option<PathBuf>,
    /// Assigned static RGBA8 cover slot index (`0..15`), if decoded successfully.
    pub cover_slot: Option<usize>,
    pub is_live: bool,
    pub stream_url: Option<String>,
    pub fallback_urls: Vec<String>,
    pub radio_browser_uuid: Option<String>,
    pub tracks: Vec<TrackInfo>,
    pub vinhetas: Vec<VinhetaClip>,
}

#[derive(Debug, Clone, Serialize)]
pub struct StationSummary {
    pub id: String,
    pub name: String,
    pub subtitle: String,
    pub badge: String,
    pub category: String,
    pub club: bool,
    pub wheel: Option<bool>,
    pub mode: StationMode,
    pub accent: String,
    pub cover_slot: Option<usize>,
    pub is_live: bool,
    pub track_count: usize,
    pub vinheta_count: usize,
    pub saved_track: usize,
    pub saved_pos: f64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct SavedStationProgress {
    pub track_index: usize,
    pub position_secs: f64,
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PersistedState {
    pub volume: Option<f32>,
    /// Volume do carrossel (vale para todas as radios). Vazio = 100%, o som de sempre.
    #[serde(default)]
    pub wheel_volume: Option<f32>,
    pub last_station: Option<String>,
    pub progress: HashMap<String, SavedStationProgress>,
    #[serde(default)]
    pub recent_tracks: HashMap<String, Vec<String>>,
    #[serde(default)]
    pub recent_vinhetas: HashMap<String, Vec<String>>,
    #[serde(default = "default_true")]
    pub smart_radio_enabled: bool,
    /// "DJ entre as músicas" no F3: false deixa so a musica (nenhuma vinheta).
    #[serde(default = "default_true")]
    pub dj_enabled: bool,
    /// Diario do ouvinte: segundos de radio tocando somados entre sessoes (nao conta pausa nem menu).
    #[serde(default)]
    pub listen_secs: f64,
    /// Caminho da vinheta -> `listen_secs` de quando ela tocou. Faz a piada lembrar que ja tocou
    /// mesmo depois de fechar e abrir o jogo.
    #[serde(default)]
    pub vinheta_heard_at: HashMap<String, f64>,
    /// Musicas de perseguicao/corrida ja forcadas, para nao abrir toda sessao com a mesma.
    #[serde(default)]
    pub recent_smart_tracks: Vec<String>,
}

impl Default for PersistedState {
    fn default() -> Self {
        Self {
            volume: None,
            wheel_volume: None,
            last_station: None,
            progress: HashMap::new(),
            recent_tracks: HashMap::new(),
            recent_vinhetas: HashMap::new(),
            smart_radio_enabled: true,
            dj_enabled: true,
            listen_secs: 0.0,
            vinheta_heard_at: HashMap::new(),
            recent_smart_tracks: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SmartRadioConfig {
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default)]
    pub rare_vehicle_models: Vec<String>,
    #[serde(default)]
    pub race_track_queries: Vec<String>,
    #[serde(default)]
    pub chase_track_queries: Vec<String>,
    #[serde(default = "default_scene_cooldown_secs")]
    pub scene_cooldown_secs: f64,
    #[serde(default = "default_reaction_cooldown_secs")]
    pub reaction_cooldown_secs: f64,
}

fn default_scene_cooldown_secs() -> f64 {
    480.0
}

fn default_reaction_cooldown_secs() -> f64 {
    180.0
}

impl Default for SmartRadioConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            rare_vehicle_models: Vec::new(),
            race_track_queries: vec![
                "Tokyo Drift".to_string(),
                "Six Days".to_string(),
                "Gasolina".to_string(),
                "Danza Kuduro".to_string(),
                "Bandolero".to_string(),
                "See You Again".to_string(),
                "Sandstorm".to_string(),
                "Numb Encore".to_string(),
            ],
            chase_track_queries: vec![
                "Six Days".to_string(),
                "Tokyo Drift".to_string(),
                "Highway to Hell".to_string(),
                "Smells Like Teen Spirit".to_string(),
                "In The End".to_string(),
                "Rock The House".to_string(),
                "Levels".to_string(),
                "Animals".to_string(),
            ],
            scene_cooldown_secs: 480.0,
            reaction_cooldown_secs: 180.0,
        }
    }
}

impl SmartRadioConfig {
    pub fn is_rare_model(&self, model: &str) -> bool {
        let trimmed = model.trim();
        !trimmed.is_empty()
            && self
                .rare_vehicle_models
                .iter()
                .any(|m| m.eq_ignore_ascii_case(trimmed))
    }
}

#[derive(Debug, Clone, Default)]
pub struct SmartRadioPool {
    pub race_tracks: Vec<TrackInfo>,
    pub chase_tracks: Vec<TrackInfo>,
    pub vinhetas: Vec<VinhetaClip>,
}

/// Grava ao lado e renomeia: se o jogo cair no meio da gravacao, o arquivo antigo continua inteiro.
pub(crate) fn write_atomic(path: &Path, bytes: impl AsRef<[u8]>) -> std::io::Result<()> {
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(".tmp");
    let tmp = path.with_file_name(name);
    let res = fs::write(&tmp, bytes).and_then(|()| fs::rename(&tmp, path));
    if res.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    res
}

/// Le um arquivo de texto editavel pelo jogador, sem o BOM que o Bloco de Notas e o PowerShell
/// colocam no inicio (o `serde_json` recusa o arquivo inteiro por causa dele).
pub(crate) fn read_user_text(path: &Path) -> std::io::Result<String> {
    let raw = fs::read_to_string(path)?;
    Ok(match raw.strip_prefix('\u{feff}') {
        Some(rest) => rest.to_string(),
        None => raw,
    })
}

/// Guarda uma copia (`<arquivo>.invalido.bak`) antes de um JSON com erro de digitacao ser
/// substituido pelo padrao, para o jogador nao perder o que editou.
pub(crate) fn backup_invalid(path: &Path) {
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(".invalido.bak");
    let _ = fs::copy(path, path.with_file_name(name));
}

fn smart_dir_path(stations_dir: &Path) -> PathBuf {
    stations_dir.join("_smart")
}

pub fn load_smart_radio_config(stations_dir: &Path) -> SmartRadioConfig {
    let smart_dir = smart_dir_path(stations_dir);
    for sub in ["corrida", "fuga", "vinhetas"] {
        let _ = fs::create_dir_all(smart_dir.join(sub));
    }
    let cfg_path = smart_dir.join("smart_radio.json");
    match read_user_text(&cfg_path) {
        Ok(raw) => {
            if let Ok(parsed) = serde_json::from_str::<SmartRadioConfig>(&raw) {
                return parsed;
            }
            backup_invalid(&cfg_path);
        }
        // Arquivo existe mas esta em uso/bloqueado: usa o padrao so nesta sessao, sem sobrescrever.
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => return SmartRadioConfig::default(),
        Err(_) => {}
    }
    let def = SmartRadioConfig::default();
    save_smart_radio_config(stations_dir, &def);
    def
}

pub fn save_smart_radio_config(stations_dir: &Path, cfg: &SmartRadioConfig) {
    let smart_dir = smart_dir_path(stations_dir);
    let _ = fs::create_dir_all(&smart_dir);
    let cfg_path = smart_dir.join("smart_radio.json");
    if let Ok(json) = serde_json::to_string_pretty(cfg) {
        let _ = write_atomic(&cfg_path, json);
    }
}

pub fn toggle_rare_vehicle_model(cfg: &mut SmartRadioConfig, model: &str) -> bool {
    let normalized = model.trim().to_ascii_uppercase();
    if normalized.is_empty() {
        return false;
    }
    if let Some(pos) = cfg
        .rare_vehicle_models
        .iter()
        .position(|m| m.eq_ignore_ascii_case(&normalized))
    {
        cfg.rare_vehicle_models.remove(pos);
        false
    } else {
        cfg.rare_vehicle_models.push(normalized);
        true
    }
}

fn build_track_info_from_path(path: PathBuf, is_hit: bool) -> TrackInfo {
    let stem = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("Faixa");
    let (fb_title, fb_artist) = split_filename_artist_title(stem);
    let (tag_title, tag_artist, duration_secs) = probe_track_meta(&path);
    let (title, artist) = normalize_title_artist(tag_title, tag_artist, fb_title, fb_artist);
    TrackInfo {
        path,
        title,
        artist,
        duration_secs,
        is_hit,
    }
}

pub fn scan_smart_radio_pool(stations_dir: &Path) -> SmartRadioPool {
    let smart_dir = smart_dir_path(stations_dir);
    let race_tracks = collect_sorted_audio_paths(&smart_dir.join("corrida"))
        .into_iter()
        .map(|p| build_track_info_from_path(p, true))
        .collect();
    let chase_tracks = collect_sorted_audio_paths(&smart_dir.join("fuga"))
        .into_iter()
        .map(|p| build_track_info_from_path(p, true))
        .collect();
    let v_dir = smart_dir.join("vinhetas");
    let mut vinhetas = scan_vinheta_dir(&v_dir, &[]);
    if let Ok(rd) = fs::read_dir(&v_dir) {
        let mut child_dirs: Vec<PathBuf> = rd
            .filter_map(|e| e.ok())
            .map(|e| e.path())
            .filter(|p| p.is_dir())
            .collect();
        child_dirs.sort_by(|a, b| {
            let an = a.file_name().and_then(|s| s.to_str()).unwrap_or("");
            let bn = b.file_name().and_then(|s| s.to_str()).unwrap_or("");
            natural_cmp(an, bn)
        });
        for child in child_dirs {
            let cname = child.file_name().and_then(|s| s.to_str()).unwrap_or("");
            let ctxs = parse_context_folder(cname);
            vinhetas.extend(scan_vinheta_dir(&child, &ctxs));
        }
    }
    SmartRadioPool {
        race_tracks,
        chase_tracks,
        vinhetas,
    }
}

fn resolve_stations_from_roots(roots: &[PathBuf]) -> Option<PathBuf> {
    // 1) Primeiro onde ja existe `scripts/vicewaves_stations` ou `scripts/vicewaves.luau`
    for root in roots {
        let candidate = root.join("scripts").join("vicewaves_stations");
        let marker = root.join("scripts").join("vicewaves.luau");
        if candidate.is_dir() || marker.is_file() {
            return Some(candidate);
        }
    }
    // 2) Depois qualquer raiz que ja tenha a pasta `scripts`
    for root in roots {
        if root.join("scripts").is_dir() {
            return Some(root.join("scripts").join("vicewaves_stations"));
        }
    }
    None
}

/// Resolves `<runner>/scripts/vicewaves_stations` reliably even under shadow-copy plugin loading
/// or Tequila Native (where `exe` lives inside `<root>/native/tequila.exe`).
pub fn resolve_stations_dir() -> PathBuf {
    if let Ok(env_dir) = std::env::var("VICEWAVES_STATIONS_DIR") {
        let p = PathBuf::from(env_dir);
        if !p.as_os_str().is_empty() {
            return p;
        }
    }
    let mut roots: Vec<PathBuf> = Vec::new();
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            roots.push(dir.to_path_buf());
            if let Some(parent) = dir.parent() {
                roots.push(parent.to_path_buf());
            }
        }
    }
    if let Ok(cwd) = std::env::current_dir() {
        roots.push(cwd.clone());
        if let Some(parent) = cwd.parent() {
            roots.push(parent.to_path_buf());
        }
    }
    if let Some(found) = resolve_stations_from_roots(&roots) {
        return found;
    }
    if let Some(first) = roots.first() {
        return first.join("scripts").join("vicewaves_stations");
    }
    PathBuf::from("scripts").join("vicewaves_stations")
}

pub fn load_persisted_state(stations_dir: &Path) -> PersistedState {
    let path = stations_dir.join(".vicewaves_state.json");
    fs::read_to_string(path)
        .ok()
        .and_then(|raw| serde_json::from_str(&raw).ok())
        .unwrap_or_default()
}

pub fn save_persisted_state(stations_dir: &Path, state: &PersistedState) {
    let path = stations_dir.join(".vicewaves_state.json");
    if let Ok(json) = serde_json::to_string_pretty(state) {
        // Grava ao lado e renomeia: se o jogo cair no meio, o arquivo antigo continua inteiro
        // (um JSON cortado faria o load voltar ao padrao e apagar o diario do ouvinte).
        let tmp = stations_dir.join(".vicewaves_state.json.tmp");
        if fs::write(&tmp, json).is_ok() && fs::rename(&tmp, &path).is_err() {
            let _ = fs::remove_file(&tmp);
        }
    }
}

pub fn scan_stations(stations_dir: &Path) -> Vec<Station> {
    let mut dirs: Vec<PathBuf> = match fs::read_dir(stations_dir) {
        Ok(rd) => rd
            .filter_map(|e| e.ok())
            .map(|e| e.path())
            .filter(|p| {
                if !p.is_dir() {
                    return false;
                }
                let name = p.file_name().and_then(|n| n.to_str()).unwrap_or("");
                !name.is_empty()
                    && !name.starts_with('.')
                    && !name.starts_with('_')
                    && !name.eq_ignore_ascii_case("packs")
            })
            .collect(),
        Err(_) => return Vec::new(),
    };

    dirs.sort_by(|a, b| {
        let an = a.file_name().and_then(|s| s.to_str()).unwrap_or("");
        let bn = b.file_name().and_then(|s| s.to_str()).unwrap_or("");
        natural_cmp(an, bn)
    });

    let palette = [
        "#ff4d94", "#ff7a1a", "#38bdf8", "#a855f7", "#22c55e", "#facc15", "#f43f5e", "#14b8a6",
    ];

    let mut stations = Vec::new();
    for (idx, dir) in dirs.into_iter().enumerate() {
        let folder_name = match dir.file_name().and_then(|s| s.to_str()) {
            Some(n) if !n.is_empty() => n.to_string(),
            _ => continue,
        };
        let ini = parse_station_ini(&dir.join("station.ini"));
        let lower_folder = folder_name.to_lowercase();
        let default_mode = if lower_folder.contains("podcast")
            || lower_folder.contains("novidade")
            || lower_folder.contains("fala")
            || lower_folder.contains("talk")
        {
            StationMode::Podcast
        } else {
            StationMode::Radio
        };

        let mode = match ini.get("mode").map(|s| s.to_lowercase()).as_deref() {
            Some("podcast") | Some("talk") | Some("episodio") => StationMode::Podcast,
            Some("radio") | Some("music") | Some("musica") => StationMode::Radio,
            _ => default_mode,
        };

        let name = ini
            .get("name")
            .cloned()
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| prettify_name(&folder_name));

        let subtitle = ini
            .get("subtitle")
            .cloned()
            .unwrap_or_else(|| match mode {
                StationMode::Podcast => "Podcast".to_string(),
                StationMode::Radio => "Estação FM".to_string(),
            });

        let badge = ini
            .get("badge")
            .cloned()
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| match mode {
                StationMode::Podcast => "PODCAST".to_string(),
                StationMode::Radio => "RÁDIO".to_string(),
            });

        let category = ini
            .get("category")
            .cloned()
            .map(|s| s.trim().to_string())
            .unwrap_or_default();

        let club = matches!(
            ini.get("club").map(|s| s.to_lowercase()).as_deref(),
            Some("true") | Some("1") | Some("yes") | Some("sim")
        );

        let wheel = match ini.get("wheel").map(|s| s.to_lowercase()).as_deref() {
            Some("true") | Some("1") | Some("yes") | Some("sim") => Some(true),
            Some("false") | Some("0") | Some("no") | Some("nao") => Some(false),
            _ => None,
        };

        let accent = ini
            .get("accent")
            .cloned()
            .filter(|s| s.starts_with('#') && s.len() == 7)
            .unwrap_or_else(|| palette[idx % palette.len()].to_string());

        let shuffle = match ini.get("shuffle").map(|s| s.to_lowercase()).as_deref() {
            Some("true") | Some("1") | Some("yes") | Some("sim") => true,
            Some("false") | Some("0") | Some("no") | Some("nao") => false,
            _ => mode == StationMode::Radio,
        };

        let vinheta_every = ini
            .get("vinheta_every")
            .and_then(|s| s.parse::<usize>().ok())
            .unwrap_or(2)
            .clamp(1, 20);

        let cover_path = find_cover_image(&dir).map(|fname| dir.join(fname));

        let mut tracks = Vec::new();
        let mut seen_names: std::collections::HashSet<String> = std::collections::HashSet::new();
        for sub in HITS_DIRS {
            let sub_path = dir.join(sub);
            if sub_path.is_dir() {
                for tr in scan_audio_files(&sub_path, true) {
                    let key = tr
                        .path
                        .file_name()
                        .and_then(|s| s.to_str())
                        .unwrap_or("")
                        .to_lowercase();
                    if seen_names.insert(key) {
                        tracks.push(tr);
                    }
                }
            }
        }
        for tr in scan_audio_files(&dir, false) {
            let key = tr
                .path
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or("")
                .to_lowercase();
            if seen_names.insert(key) {
                tracks.push(tr);
            }
        }

        let vinhetas = scan_vinhetas(&dir);
        let stream_url = ini
            .get("stream_url")
            .map(|s| s.trim().to_string())
            .filter(|s| s.starts_with("http://") || s.starts_with("https://"));
        let fallback_urls: Vec<String> = ini
            .get("fallback_url")
            .map(|s| {
                s.split('|')
                    .map(|p| p.trim().to_string())
                    .filter(|p| p.starts_with("http://") || p.starts_with("https://"))
                    .collect()
            })
            .unwrap_or_default();
        let radio_browser_uuid = ini
            .get("radio_browser_uuid")
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());
        let is_live = stream_url.is_some();

        stations.push(Station {
            id: folder_name,
            name,
            subtitle,
            badge,
            category,
            club,
            wheel,
            mode,
            accent,
            shuffle,
            vinheta_every,
            cover_path,
            cover_slot: None,
            is_live,
            stream_url,
            fallback_urls,
            radio_browser_uuid,
            tracks,
            vinhetas,
        });
    }

    stations
}

/// Appends curated live stations from `<stations_dir>/world_radio.json` (seeding defaults on
/// first run), skipping any duplicate station IDs already provided by local `station.ini` folders.
pub fn append_world_radios(stations_dir: &Path, stations: &mut Vec<Station>) {
    let live_entries = crate::world_radio::load_or_seed_world_radios(stations_dir);
    for entry in live_entries {
        if stations.iter().any(|s| s.id == entry.id) {
            continue;
        }
        let subtitle = if crate::world_radio::has_host(&entry.id) {
            format!("{} • Com locutor", entry.subtitle)
        } else {
            entry.subtitle
        };
        stations.push(Station {
            id: entry.id,
            name: entry.name,
            subtitle,
            badge: entry.badge,
            category: "Ao Vivo".to_string(),
            club: false,
            wheel: None,
            mode: StationMode::Radio,
            accent: entry.accent,
            shuffle: false,
            vinheta_every: 99,
            cover_path: None,
            cover_slot: None,
            is_live: true,
            stream_url: Some(entry.url),
            fallback_urls: entry.fallback_urls,
            radio_browser_uuid: entry.radio_browser_uuid,
            tracks: Vec::new(),
            vinhetas: Vec::new(),
        });
    }
}

fn parse_station_ini(path: &Path) -> HashMap<String, String> {
    let mut map = HashMap::new();
    let Ok(text) = read_user_text(path) else {
        return map;
    };
    for raw_line in text.lines() {
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with('#') || line.starts_with(';') || line.starts_with('[')
        {
            continue;
        }
        if let Some((k, v)) = line.split_once('=') {
            let key = k.trim().to_lowercase();
            let val = v.trim().trim_matches('"').to_string();
            if !key.is_empty() {
                map.insert(key, val);
            }
        }
    }
    map
}

fn find_cover_image(dir: &Path) -> Option<String> {
    for preferred in &["cover.png", "cover.jpg", "cover.jpeg", "capa.png", "capa.jpg"] {
        if dir.join(preferred).is_file() {
            return Some((*preferred).to_string());
        }
    }
    let mut imgs: Vec<String> = fs::read_dir(dir)
        .ok()?
        .filter_map(|e| e.ok())
        .filter(|e| e.path().is_file())
        .filter_map(|e| {
            let p = e.path();
            let ext = p.extension()?.to_str()?.to_lowercase();
            if IMAGE_EXTS.contains(&ext.as_str()) {
                p.file_name()?.to_str().map(|s| s.to_string())
            } else {
                None
            }
        })
        .collect();
    imgs.sort();
    imgs.into_iter().next()
}

fn fold_context_token(raw: &str) -> String {
    raw.trim()
        .to_lowercase()
        .chars()
        .map(|ch| match ch {
            'á' | 'à' | 'â' | 'ã' | 'ä' | 'å' => 'a',
            'é' | 'è' | 'ê' | 'ë' => 'e',
            'í' | 'ì' | 'î' | 'ï' => 'i',
            'ó' | 'ò' | 'ô' | 'õ' | 'ö' => 'o',
            'ú' | 'ù' | 'û' | 'ü' => 'u',
            'ç' => 'c',
            'ñ' => 'n',
            'ý' | 'ÿ' => 'y',
            other => other,
        })
        .filter(|c| c.is_alphanumeric())
        .collect()
}

pub fn parse_vinheta_context_token(raw: &str) -> Option<VinhetaContext> {
    let tok = fold_context_token(raw);
    match tok.as_str() {
        "manha" | "morning" | "bomdia" | "dia" | "amanhecer" => Some(VinhetaContext::Morning),
        "tarde" | "afternoon" | "boatarde" | "pordosol" | "sunset" => {
            Some(VinhetaContext::Afternoon)
        }
        "noite" | "night" | "boanoite" | "noturno" | "noturna" => Some(VinhetaContext::Night),
        "madrugada" | "latenight" | "meianoite" => Some(VinhetaContext::LateNight),
        "chuva" | "rain" | "tempestade" | "storm" | "chovendo" => Some(VinhetaContext::Rain),
        "velocidade" | "speed" | "altavelocidade" | "corrida" | "rapido" | "acelerando" => {
            Some(VinhetaContext::HighSpeed)
        }
        "policia" | "wanted" | "fuga" | "procurado" | "perseguicao" | "cops" => {
            Some(VinhetaContext::Wanted)
        }
        "balada" | "club" | "boate" | "pista" | "festa" | "vip" => Some(VinhetaContext::Club),
        "carro" | "driving" | "dirigindo" | "estrada" | "volante" | "role" => {
            Some(VinhetaContext::Driving)
        }
        "caixinha" | "speaker" | "boombox" => Some(VinhetaContext::Speaker),
        "fone" | "fones" | "ape" | "headphones" => Some(VinhetaContext::Headphones),
        "raro" | "supercarro" | "nave" | "velozes" => Some(VinhetaContext::RareCar),
        "escapou" | "despistou" | "alivio" => Some(VinhetaContext::ChaseEscaped),
        "salto" | "rampa" | "voo" => Some(VinhetaContext::AirJump),
        "batida" | "colisao" | "pancada" => Some(VinhetaContext::Crash),
        "abertura" | "intro" | "inicio" | "comeco" | "opening" => {
            Some(VinhetaContext::PodcastIntro)
        }
        "encerramento" | "outro" | "fechamento" | "intervalo" | "transicao" => {
            Some(VinhetaContext::PodcastOutro)
        }
        "geral" | "general" | "padrao" | "default" => Some(VinhetaContext::General),
        _ => None,
    }
}

pub fn parse_context_folder(name: &str) -> Vec<VinhetaContext> {
    if let Some(single) = parse_vinheta_context_token(name) {
        return vec![single];
    }
    let mut out = Vec::new();
    for part in name.split(['_', '-', ' ']) {
        if let Some(ctx) = parse_vinheta_context_token(part) {
            if !out.contains(&ctx) {
                out.push(ctx);
            }
        }
    }
    out
}

pub fn parse_vinheta_stem(
    stem: &str,
    folder_contexts: &[VinhetaContext],
) -> (Vec<VinhetaContext>, Option<String>, String) {
    let (left_raw, target_track_query) = if let Some((l, r)) = stem.split_once("__") {
        let q = r
            .trim()
            .replace('_', " ")
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");
        (l, if q.is_empty() { None } else { Some(q) })
    } else {
        (stem, None)
    };

    let mut contexts: Vec<VinhetaContext> = Vec::new();
    for &c in folder_contexts {
        if !contexts.contains(&c) {
            contexts.push(c);
        }
    }

    let tokens: Vec<&str> = left_raw
        .split(['_', '-', ' '])
        .filter(|t| !t.trim().is_empty())
        .collect();
    let mut i = 0usize;
    while i < tokens.len() {
        let tok = tokens[i].trim();
        if tok.chars().all(|c| c.is_ascii_digit()) {
            i += 1;
            continue;
        }
        if i + 1 < tokens.len() {
            let joined = format!("{tok}{}", tokens[i + 1].trim());
            if let Some(ctx2) = parse_vinheta_context_token(&joined) {
                if !contexts.contains(&ctx2) {
                    contexts.push(ctx2);
                }
                i += 2;
                continue;
            }
        }
        if let Some(ctx) = parse_vinheta_context_token(tok) {
            if !contexts.contains(&ctx) {
                contexts.push(ctx);
            }
            i += 1;
        } else {
            break;
        }
    }

    add_moment_from_words(stem, &mut contexts);

    if contexts.iter().any(|&c| c != VinhetaContext::General) {
        contexts.retain(|&c| c != VinhetaContext::General);
    }
    if contexts.is_empty() {
        contexts.push(VinhetaContext::General);
    }

    let clean_base = prettify_name(left_raw);
    let clean_title = if clean_base.is_empty() {
        "Vinheta".to_string()
    } else {
        clean_base
    };

    (contexts, target_track_query, clean_title)
}

/// A fala diz no proprio nome de que momento e ("04_story_madrugada_sem_rumo",
/// "noite__06_cena_videoclipe_chuva"), mesmo sem a etiqueta no comeco: sem isso ela virava fala
/// comum e tocava ao meio-dia ou com sol. O lado direito do `__` so conta quando e descricao
/// numerada; `fala__Lagrimas e Chuva` e nome de musica.
fn add_moment_from_words(stem: &str, contexts: &mut Vec<VinhetaContext>) {
    if contexts
        .iter()
        .any(|c| matches!(c, VinhetaContext::PodcastIntro | VinhetaContext::PodcastOutro))
    {
        return;
    }
    let (left, right) = stem.split_once("__").unwrap_or((stem, ""));
    let numbered = right
        .split(['_', '-', ' '])
        .next()
        .map(|t| !t.is_empty() && t.chars().all(|c| c.is_ascii_digit()))
        .unwrap_or(false);
    let text = if numbered { format!("{left}_{right}") } else { left.to_string() };
    let words: Vec<String> = text.split(['_', '-', ' ']).map(fold_context_token).collect();
    let has = |list: &[&str]| words.iter().any(|w| list.contains(&w.as_str()));

    if has(&["chuva", "chovendo", "tempestade", "temporal"]) && !contexts.contains(&VinhetaContext::Rain) {
        contexts.push(VinhetaContext::Rain);
    }
    let daytime = contexts
        .iter()
        .any(|c| matches!(c, VinhetaContext::Morning | VinhetaContext::Afternoon));
    let joined = words.concat();
    let late = has(&["madrugada", "meianoite"])
        || ["duasdamanha", "tresdamanha", "quatrodamanha"].iter().any(|p| joined.contains(p));
    if !daytime && late {
        contexts.retain(|c| *c != VinhetaContext::Night);
        if !contexts.contains(&VinhetaContext::LateNight) {
            contexts.push(VinhetaContext::LateNight);
        }
    } else if !daytime
        && has(&["noturno", "noturna"])
        && !contexts.iter().any(|c| matches!(c, VinhetaContext::Night | VinhetaContext::LateNight))
    {
        contexts.push(VinhetaContext::Night);
    }
}

fn collect_sorted_audio_paths(dir: &Path) -> Vec<PathBuf> {
    let mut paths: Vec<PathBuf> = match fs::read_dir(dir) {
        Ok(rd) => rd
            .filter_map(|e| e.ok())
            .map(|e| e.path())
            .filter(|p| {
                p.is_file()
                    && p.extension()
                        .and_then(|e| e.to_str())
                        .map(|e| AUDIO_EXTS.contains(&e.to_lowercase().as_str()))
                        .unwrap_or(false)
            })
            .collect(),
        Err(_) => return Vec::new(),
    };

    paths.sort_by(|a, b| {
        let an = a.file_name().and_then(|s| s.to_str()).unwrap_or("");
        let bn = b.file_name().and_then(|s| s.to_str()).unwrap_or("");
        natural_cmp(an, bn)
    });
    paths
}

fn scan_vinheta_dir(dir: &Path, folder_contexts: &[VinhetaContext]) -> Vec<VinhetaClip> {
    collect_sorted_audio_paths(dir)
        .into_iter()
        .map(|path| {
            let stem = path
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("Vinheta");
            let (contexts, target_track_query, clean_left) =
                parse_vinheta_stem(stem, folder_contexts);
            let left_stem = stem.split_once("__").map(|(l, _)| l).unwrap_or(stem);
            let (mut fb_title, fb_artist) = split_filename_artist_title(left_stem);
            if fb_title.is_empty() {
                fb_title = clean_left;
            }
            let (tag_title, tag_artist, duration_secs) = probe_track_meta(&path);
            let (title, artist) = normalize_title_artist(tag_title, tag_artist, fb_title, fb_artist);
            VinhetaClip {
                track: TrackInfo {
                    path,
                    title,
                    artist,
                    duration_secs,
                    is_hit: false,
                },
                contexts,
                target_track_query,
            }
        })
        .collect()
}

fn scan_vinhetas(station_dir: &Path) -> Vec<VinhetaClip> {
    let mut clips = Vec::new();
    for sub in VINHETA_DIRS {
        let sub_path = station_dir.join(sub);
        if !sub_path.is_dir() {
            continue;
        }
        clips.extend(scan_vinheta_dir(&sub_path, &[]));

        let mut child_dirs: Vec<PathBuf> = match fs::read_dir(&sub_path) {
            Ok(rd) => rd
                .filter_map(|e| e.ok())
                .map(|e| e.path())
                .filter(|p| p.is_dir())
                .collect(),
            Err(_) => continue,
        };
        child_dirs.sort_by(|a, b| {
            let an = a.file_name().and_then(|s| s.to_str()).unwrap_or("");
            let bn = b.file_name().and_then(|s| s.to_str()).unwrap_or("");
            natural_cmp(an, bn)
        });
        for child in child_dirs {
            let dir_name = child.file_name().and_then(|s| s.to_str()).unwrap_or("");
            let ctxs = parse_context_folder(dir_name);
            clips.extend(scan_vinheta_dir(&child, &ctxs));
        }
    }
    clips
}

fn scan_audio_files(dir: &Path, is_hit: bool) -> Vec<TrackInfo> {
    collect_sorted_audio_paths(dir)
        .into_iter()
        .map(|path| {
            let stem = path
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("Faixa");
            let (fb_title, fb_artist) = split_filename_artist_title(stem);
            let (tag_title, tag_artist, duration_secs) = probe_track_meta(&path);
            let (title, artist) = normalize_title_artist(tag_title, tag_artist, fb_title, fb_artist);
            TrackInfo {
                path,
                title,
                artist,
                duration_secs,
                is_hit,
            }
        })
        .collect()
}

/// Cleans and deduplicates `(title, artist)` so MP3 rips that put `"Artist - Title"` inside
/// BOTH ID3 Title and ID3 Artist tags render cleanly as Song Title on line 1 and Artist on line 2.
fn normalize_title_artist(
    tag_title: Option<String>,
    tag_artist: Option<String>,
    fb_title: String,
    fb_artist: String,
) -> (String, String) {
    let mut title = tag_title
        .map(|s| clean_noisy_suffixes(&s))
        .filter(|s| !s.is_empty())
        .unwrap_or(fb_title);
    let mut artist = tag_artist
        .map(|s| clean_noisy_suffixes(&s))
        .filter(|s| !s.is_empty() && !looks_like_spam_url(s))
        .unwrap_or_else(|| fb_artist.clone());

    // If `title` still contains `"Artist - Song"` and artist is empty, identical, or matches the prefix -> split!
    for sep in [" - ", " – ", " — "] {
        if let Some((left, right)) = title.split_once(sep) {
            let l = left.trim().trim_matches('\'').trim();
            let r = right.trim().trim_matches('\'').trim();
            if !l.is_empty() && !r.is_empty() {
                let same_as_title = artist.eq_ignore_ascii_case(&title);
                let artist_empty = artist.is_empty();
                let artist_matches_left = artist.eq_ignore_ascii_case(l)
                    || l.to_lowercase().contains(&artist.to_lowercase())
                    || artist.to_lowercase().contains(&l.to_lowercase());
                if artist_empty || same_as_title || artist_matches_left {
                    artist = l.to_string();
                    title = r.to_string();
                    break;
                }
            }
        }
    }

    // Never leave `artist` identical to `title` (causes duplicate lines on GTA VI's radio wheel)
    if !artist.is_empty() && artist.eq_ignore_ascii_case(&title) {
        if !fb_artist.is_empty() && !fb_artist.eq_ignore_ascii_case(&title) {
            artist = fb_artist;
        } else {
            artist.clear();
        }
    }

    (title, artist)
}

fn looks_like_spam_url(s: &str) -> bool {
    let low = s.to_lowercase();
    low.contains("www.")
        || low.contains("http")
        || low.contains(".com")
        || low.contains(".net")
        || low.contains(".org")
        || low.contains(".lt")
}

/// Splits common `"Artist - Song Title"` filenames cleanly when embedded ID3 tags are missing,
/// stripping noisy download suffixes (`- YouTube`, `- www.musicasparabaixar.org`, `(1)`, etc.).
fn split_filename_artist_title(stem: &str) -> (String, String) {
    let clean = clean_noisy_suffixes(&prettify_name(stem));
    for sep in [" - ", " – ", " — "] {
        if let Some((left, right)) = clean.split_once(sep) {
            let a = left.trim().trim_matches('\'').trim();
            let t = right.trim().trim_matches('\'').trim();
            if !a.is_empty() && !t.is_empty() {
                return (t.to_string(), a.to_string());
            }
        }
    }
    (clean, String::new())
}

fn clean_noisy_suffixes(raw: &str) -> String {
    let mut s = raw.trim().to_string();
    for junk in [
        " - www.musicasparabaixar.org",
        " - YouTube",
        " [FREE DL]",
        " - EDM.com Exclusive",
        " [Audio]",
        " HD",
    ] {
        if let Some(pos) = s.to_lowercase().find(&junk.to_lowercase()) {
            s.truncate(pos);
            s = s.trim().to_string();
        }
    }
    // Strip trailing duplicate copy markers like `(1)`, `(2)`, `(2)(3)`
    loop {
        let trimmed = s.trim_end();
        if trimmed.ends_with(')') {
            if let Some(open) = trimmed.rfind('(') {
                let inside = &trimmed[open + 1..trimmed.len() - 1];
                if !inside.is_empty() && inside.chars().all(|c| c.is_ascii_digit()) && open > 2 {
                    s = trimmed[..open].trim_end().to_string();
                    continue;
                }
            }
        }
        break;
    }
    s
}

/// Probes embedded ID3/Vorbis/MP4 metadata `(title, artist)` and duration via Symphonia.
pub fn probe_track_meta(path: &Path) -> (Option<String>, Option<String>, f64) {
    let Ok(file) = File::open(path) else {
        return (None, None, 0.0);
    };
    let mss = MediaSourceStream::new(Box::new(file), Default::default());
    let mut hint = Hint::new();
    if let Some(ext) = path.extension().and_then(|e| e.to_str()) {
        hint.with_extension(ext);
    }
    let Ok(mut probed) = symphonia::default::get_probe().format(
        &hint,
        mss,
        &FormatOptions::default(),
        &MetadataOptions::default(),
    ) else {
        return (None, None, 0.0);
    };

    let mut tag_title: Option<String> = None;
    let mut tag_artist: Option<String> = None;

    fn collect_rev(
        rev: &symphonia::core::meta::MetadataRevision,
        tag_title: &mut Option<String>,
        tag_artist: &mut Option<String>,
    ) {
        for tag in rev.tags() {
            match tag.std_key {
                Some(StandardTagKey::TrackTitle) if tag_title.is_none() => {
                    let v = tag.value.to_string().trim().to_string();
                    if !v.is_empty() {
                        *tag_title = Some(v);
                    }
                }
                Some(StandardTagKey::Artist) | Some(StandardTagKey::AlbumArtist)
                    if tag_artist.is_none() =>
                {
                    let v = tag.value.to_string().trim().to_string();
                    if !v.is_empty() {
                        *tag_artist = Some(v);
                    }
                }
                _ => {}
            }
        }
    }

    if let Some(mut m) = probed.metadata.get() {
        if let Some(rev) = m.skip_to_latest() {
            collect_rev(rev, &mut tag_title, &mut tag_artist);
        }
    }
    if tag_title.is_none() || tag_artist.is_none() {
        if let Some(rev) = probed.format.metadata().current() {
            collect_rev(rev, &mut tag_title, &mut tag_artist);
        }
    }

    let mut duration = 0.0;
    let mut sample_rate_opt: Option<u32> = None;
    if let Some(track) = probed.format.default_track() {
        let params = &track.codec_params;
        sample_rate_opt = params.sample_rate;
        if let (Some(n_frames), Some(sample_rate)) = (params.n_frames, params.sample_rate) {
            if sample_rate > 0 {
                duration = n_frames as f64 / sample_rate as f64;
            }
        } else if let (Some(n_frames), Some(tb)) = (params.n_frames, params.time_base) {
            let t = tb.calc_time(n_frames);
            duration = t.seconds as f64 + t.frac;
        }
    }

    // Fast CBR fallback for older MP3s without Xing/VBRI frame-count headers:
    // read a few packet headers (zero PCM decode) to measure stream bitrate vs file byte size.
    if duration <= 0.1 {
        let file_bytes = fs::metadata(path).map(|m| m.len()).unwrap_or(0);
        if file_bytes > 2048 {
            let sr = sample_rate_opt.unwrap_or(44_100).max(8_000) as f64;
            let mut pkt_bytes: usize = 0;
            let mut pkt_frames: u64 = 0;
            for _ in 0..10 {
                match probed.format.next_packet() {
                    Ok(pkt) => {
                        if pkt.dur > 0 && !pkt.buf().is_empty() {
                            pkt_bytes += pkt.buf().len();
                            pkt_frames += pkt.dur;
                        }
                    }
                    Err(_) => break,
                }
            }
            if pkt_bytes > 0 && pkt_frames > 0 {
                let pkt_secs = pkt_frames as f64 / sr;
                if pkt_secs > 0.01 {
                    let bytes_per_sec = pkt_bytes as f64 / pkt_secs;
                    if bytes_per_sec > 2_000.0 {
                        duration = (file_bytes as f64 / bytes_per_sec).max(1.0);
                    }
                }
            }
        }
    }

    (tag_title, tag_artist, duration)
}

pub fn probe_duration_secs(path: &Path) -> f64 {
    probe_track_meta(path).2
}

pub fn prettify_name(raw: &str) -> String {
    let trimmed = raw.trim();
    // Strip leading numeric prefix like "01_", "02 - ", "03."
    let mut rest = trimmed;
    let bytes = trimmed.as_bytes();
    let mut i = 0;
    while i < bytes.len() && bytes[i].is_ascii_digit() {
        i += 1;
    }
    if i > 0 && i < bytes.len() {
        let sep = &trimmed[i..];
        let cleaned = sep.trim_start_matches(['_', '-', '.', ' ']);
        if !cleaned.is_empty() {
            rest = cleaned;
        }
    }
    rest.replace('_', " ").trim().to_string()
}

fn natural_cmp(a: &str, b: &str) -> std::cmp::Ordering {
    a.to_lowercase().cmp(&b.to_lowercase())
}

const DEFAULT_CLUBS_JSON: &str = r#"[
  {
    "name": "NINE1NINE",
    "interior_id": 217089,
    "room_key": 199779901,
    "x": -676.77,
    "y": 499.45,
    "z": 2.86,
    "station_id": "09_Balada_VIP",
    "station_name": "Balada & Club",
    "range": 54.0,
    "door_range": 0.0,
    "reverb": 0.25,
    "entry_trigger": "interior",
    "entry_track": "",
    "entry_start_secs": 0.0,
    "mission_script": "",
    "mission_entry_track": "",
    "mission_entry_start_secs": 0.0,
    "mission_station_id": "",
    "schedule": [],
    "rotation": []
  }
]
"#;

fn club_matches_coords(
    entry: &serde_json::Value,
    cx: f64,
    cy: f64,
    cz: f64,
    c_int: i64,
) -> bool {
    let ex = entry.get("x").and_then(|v| v.as_f64()).unwrap_or(1e9);
    let ey = entry.get("y").and_then(|v| v.as_f64()).unwrap_or(1e9);
    let ez = entry.get("z").and_then(|v| v.as_f64()).unwrap_or(1e9);
    let dx = ex - cx;
    let dy = ey - cy;
    let dz = ez - cz;
    let dist = (dx * dx + dy * dy + dz * dz).sqrt();
    let e_int = entry.get("interior_id").and_then(|v| v.as_i64()).unwrap_or(0);
    (c_int > 0 && e_int == c_int && dist <= 55.0) || dist <= 25.0
}

fn merge_club_entries(
    saved: &mut Vec<serde_json::Value>,
    incoming: Vec<serde_json::Value>,
    overwrite_existing: bool,
) -> bool {
    let mut changed = false;
    for club in incoming {
        let Some(cx) = club.get("x").and_then(|v| v.as_f64()) else {
            continue;
        };
        let Some(cy) = club.get("y").and_then(|v| v.as_f64()) else {
            continue;
        };
        let Some(cz) = club.get("z").and_then(|v| v.as_f64()) else {
            continue;
        };
        if club.get("station_id").and_then(|v| v.as_str()).is_none() {
            continue;
        }
        let c_int = club.get("interior_id").and_then(|v| v.as_i64()).unwrap_or(0);

        let match_idx = saved
            .iter()
            .position(|existing| club_matches_coords(existing, cx, cy, cz, c_int));

        match match_idx {
            Some(idx) => {
                if overwrite_existing && saved[idx] != club {
                    saved[idx] = club;
                    changed = true;
                }
            }
            None => {
                saved.push(club);
                changed = true;
            }
        }
    }
    changed
}

fn sanitize_pack_folder_name(stem: &str) -> String {
    let mut out = String::with_capacity(stem.len());
    for ch in stem.trim().chars() {
        if ch.is_ascii_alphanumeric() || ch == '_' || ch == '-' {
            out.push(ch);
        } else if ch.is_whitespace() {
            out.push('_');
        }
    }
    let clean = out.trim_matches(['.', '_', '-']);
    if clean.is_empty() {
        "Pack_Custom".to_string()
    } else {
        clean.to_string()
    }
}

fn normalized_entry_parts(path: &Path) -> Option<Vec<String>> {
    let mut parts = Vec::new();
    for comp in path.components() {
        match comp {
            Component::Normal(os) => {
                let s = os.to_str()?.trim();
                if s.is_empty() || s.starts_with('.') || s.contains(':') {
                    return None;
                }
                parts.push(s.to_string());
            }
            Component::CurDir => {}
            _ => return None,
        }
    }
    if parts.is_empty() || parts.len() > MAX_PACK_DEPTH {
        return None;
    }
    Some(parts)
}

fn is_allowed_pack_file(fname: &str) -> bool {
    let lower = fname.to_ascii_lowercase();
    if lower == "station.ini" || lower == "clubs.json" {
        return true;
    }
    let ext = Path::new(&lower)
        .extension()
        .and_then(|s| s.to_str())
        .unwrap_or("");
    AUDIO_EXTS.contains(&ext) || IMAGE_EXTS.contains(&ext)
}

fn collect_pack_archives(stations_dir: &Path) -> Vec<PathBuf> {
    let mut archives = Vec::new();
    for dir in [stations_dir.to_path_buf(), stations_dir.join("packs")] {
        let Ok(rd) = fs::read_dir(&dir) else {
            continue;
        };
        for entry in rd.filter_map(|e| e.ok()) {
            let p = entry.path();
            if !p.is_file() {
                continue;
            }
            let fname = p.file_name().and_then(|n| n.to_str()).unwrap_or("");
            if fname.starts_with('.') {
                continue;
            }
            let ext = p
                .extension()
                .and_then(|e| e.to_str())
                .unwrap_or("")
                .to_ascii_lowercase();
            if PACK_EXTS.contains(&ext.as_str()) {
                archives.push(p);
            }
        }
    }
    archives.sort();
    archives
}

fn extract_single_pack(archive_path: &Path, stations_dir: &Path) -> Option<usize> {
    let file = File::open(archive_path).ok()?;
    let mut archive = ZipArchive::new(file).ok()?;

    let mut entries: Vec<(usize, Vec<String>)> = Vec::new();
    for idx in 0..archive.len() {
        let Ok(entry) = archive.by_index(idx) else {
            continue;
        };
        if entry.is_dir() {
            continue;
        }
        let Some(safe_rel) = entry.enclosed_name() else {
            continue;
        };
        let Some(parts) = normalized_entry_parts(&safe_rel) else {
            continue;
        };
        if !parts.last().map(|f| is_allowed_pack_file(f)).unwrap_or(false) {
            continue;
        }
        entries.push((idx, parts));
    }

    if entries.is_empty() {
        return None;
    }

    // Strip a single top-level `"stations"` or `"vicewaves_stations"` wrapper if all entries share it
    let strip_wrapper = entries.iter().all(|(_, parts)| {
        parts.len() >= 2
            && matches!(
                parts[0].to_ascii_lowercase().as_str(),
                "stations" | "vicewaves_stations"
            )
    });
    if strip_wrapper {
        for (_, parts) in &mut entries {
            parts.remove(0);
        }
    }

    // Treat archive as a flat single-station pack if media/config files sit at root or in hits/vinhetas
    let is_flat_pack = entries.iter().any(|(_, parts)| {
        parts.len() == 1 && parts[0].to_ascii_lowercase() != "clubs.json"
            || (parts.len() >= 2
                && (VINHETA_DIRS.contains(&parts[0].to_ascii_lowercase().as_str())
                    || HITS_DIRS.contains(&parts[0].to_ascii_lowercase().as_str())))
    });

    let pack_stem = archive_path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("Pack_Custom");
    let flat_dir = sanitize_pack_folder_name(pack_stem);

    let mut total_written: u64 = 0;
    let mut extracted_files: usize = 0;

    for (idx, parts) in entries {
        let Ok(entry) = archive.by_index(idx) else {
            continue;
        };
        if entry.size() > MAX_PACK_FILE_BYTES {
            continue;
        }
        let remaining_budget = MAX_PACK_TOTAL_BYTES.saturating_sub(total_written);
        if remaining_budget == 0 {
            break;
        }

        let is_clubs = parts.last().map(|f| f.eq_ignore_ascii_case("clubs.json")).unwrap_or(false)
            && parts.len() <= 2;

        if is_clubs {
            let mut raw = Vec::new();
            let cap = remaining_budget.min(4 * 1024 * 1024);
            if entry.take(cap).read_to_end(&mut raw).is_ok() {
                total_written = total_written.saturating_add(raw.len() as u64);
                if let Ok(incoming) = serde_json::from_slice::<Vec<serde_json::Value>>(&raw) {
                    let clubs_path = stations_dir.join("clubs.json");
                    let mut current: Vec<serde_json::Value> = fs::read_to_string(&clubs_path)
                        .ok()
                        .and_then(|s| serde_json::from_str(&s).ok())
                        .unwrap_or_default();
                    if merge_club_entries(&mut current, incoming, false) || !clubs_path.exists() {
                        if let Ok(txt) = serde_json::to_string_pretty(&current) {
                            let _ = fs::write(&clubs_path, txt);
                            extracted_files += 1;
                        }
                    }
                }
            }
            continue;
        }

        let mut dst = stations_dir.to_path_buf();
        if is_flat_pack {
            dst.push(&flat_dir);
        }
        for p in &parts {
            dst.push(p);
        }
        if dst.exists() {
            extracted_files += 1;
            continue;
        }
        if let Some(parent) = dst.parent() {
            let _ = fs::create_dir_all(parent);
        }

        let limit = MAX_PACK_FILE_BYTES.min(remaining_budget);
        let mut reader = entry.take(limit + 1);
        let Ok(mut out_file) = File::create(&dst) else {
            continue;
        };
        let mut buf = [0u8; 32 * 1024];
        let mut written_here: u64 = 0;
        let mut failed = false;
        loop {
            match reader.read(&mut buf) {
                Ok(0) => break,
                Ok(n) => {
                    written_here = written_here.saturating_add(n as u64);
                    if written_here > limit || out_file.write_all(&buf[..n]).is_err() {
                        failed = true;
                        break;
                    }
                }
                Err(_) => {
                    failed = true;
                    break;
                }
            }
        }
        drop(out_file);
        if failed {
            let _ = fs::remove_file(&dst);
            continue;
        }
        total_written = total_written.saturating_add(written_here);
        extracted_files += 1;
    }

    if extracted_files > 0 {
        Some(extracted_files)
    } else {
        None
    }
}

/// Scans `stations_dir` and `stations_dir/packs` for dropped `.zip` / `.vwpack` radio packs,
/// safely unpacks allowlisted audio, covers, `station.ini`, and `clubs.json` (with Zip-Slip
/// and Zip-Bomb protection), and archives processed packs under `.packs_installed/`.
pub fn unpack_dropped_packs(stations_dir: &Path) -> usize {
    let archives = collect_pack_archives(stations_dir);
    if archives.is_empty() {
        return 0;
    }

    let installed_dir = stations_dir.join(".packs_installed");
    let mut installed_packs = 0usize;

    for archive_path in archives {
        if extract_single_pack(&archive_path, stations_dir).is_none() {
            continue;
        }
        let _ = fs::create_dir_all(&installed_dir);
        let fname = archive_path
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("pack.vwpack");
        let mut archive_dst = installed_dir.join(fname);
        if archive_dst.exists() {
            let stem = archive_path
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("pack");
            let ext = archive_path
                .extension()
                .and_then(|s| s.to_str())
                .unwrap_or("vwpack");
            for n in 1..=999usize {
                let candidate = installed_dir.join(format!("{stem}_{n}.{ext}"));
                if !candidate.exists() {
                    archive_dst = candidate;
                    break;
                }
            }
        }
        if fs::rename(&archive_path, &archive_dst).is_err() {
            if fs::copy(&archive_path, &archive_dst).is_ok() {
                let _ = fs::remove_file(&archive_path);
            }
        }
        installed_packs += 1;
    }

    installed_packs
}

/// Rotacoes que sairam erradas no Pack Completo: (boate, rotacao antiga exata, rotacao nova).
/// So troca se a rotacao ainda for exatamente a que o pack instalou; rotacao editada pelo
/// jogador fica como esta.
const SHIPPED_ROTATION_FIXES: &[(&str, &[(&str, f64)], &[(&str, f64)])] = &[(
    // Cabare tocando Forro & Sertanejo (Ze Ramalho) no meio de missao destoava da cena.
    "Delights Cabaret",
    &[("01_CDR_2000", 12.0), ("10_Forro_e_Sertanejo", 10.0), ("06_Baile_da_Rua", 8.0)],
    &[("01_CDR_2000", 12.0), ("09_Balada_VIP", 10.0), ("04_Afterhours", 8.0)],
)];

fn rotation_matches(rot: &serde_json::Value, want: &[(&str, f64)]) -> bool {
    let Some(arr) = rot.as_array() else {
        return false;
    };
    arr.len() == want.len()
        && arr.iter().zip(want).all(|(blk, (sid, mins))| {
            blk.get("station_id").and_then(|v| v.as_str()) == Some(*sid)
                && blk
                    .get("mins")
                    .and_then(|v| v.as_f64())
                    .map(|m| (m - mins).abs() < 0.01)
                    .unwrap_or(false)
        })
}

fn migrate_shipped_club_rotations(entries: &mut [serde_json::Value]) -> bool {
    let mut changed = false;
    for club in entries.iter_mut() {
        let Some(name) = club.get("name").and_then(|v| v.as_str()).map(str::to_owned) else {
            continue;
        };
        for (fix_name, old_rot, new_rot) in SHIPPED_ROTATION_FIXES {
            if name != *fix_name {
                continue;
            }
            let is_old = club.get("rotation").map(|r| rotation_matches(r, old_rot)).unwrap_or(false);
            if !is_old {
                continue;
            }
            let fresh: Vec<serde_json::Value> = new_rot
                .iter()
                .map(|(sid, mins)| serde_json::json!({ "station_id": sid, "mins": mins }))
                .collect();
            if let Some(obj) = club.as_object_mut() {
                obj.insert("rotation".to_string(), serde_json::Value::Array(fresh));
                changed = true;
            }
        }
    }
    changed
}

/// Migra automaticamente as duas casas de strip padrao para `20_Velvet_VIP` somente quando
/// a estacao existir em disco e a entrada ainda for exatamente a que o pack instalou.
fn migrate_strip_clubs_to_velvet(
    entries: &mut [serde_json::Value],
    stations_dir: &Path,
) -> bool {
    if !stations_dir.join("20_Velvet_VIP").is_dir() {
        return false;
    }
    const JACK_OLD_ROT: &[(&str, f64)] = &[("06_Baile_da_Rua", 14.0), ("09_Balada_VIP", 8.0)];
    const DELIGHTS_NEW_ROT: &[(&str, f64)] = &[
        ("01_CDR_2000", 12.0),
        ("09_Balada_VIP", 10.0),
        ("04_Afterhours", 8.0),
    ];
    const DELIGHTS_OLD_ROT: &[(&str, f64)] = &[
        ("01_CDR_2000", 12.0),
        ("10_Forro_e_Sertanejo", 10.0),
        ("06_Baile_da_Rua", 8.0),
    ];

    let mut changed = false;
    for club in entries.iter_mut() {
        let Some(name) = club.get("name").and_then(|v| v.as_str()).map(str::to_owned) else {
            continue;
        };
        let sid = club
            .get("station_id")
            .and_then(|v| v.as_str())
            .unwrap_or("");
        let target_mission_track = if name == "Jack of Hearts"
            && sid == "06_Baile_da_Rua"
            && club
                .get("rotation")
                .map(|r| rotation_matches(r, JACK_OLD_ROT))
                .unwrap_or(false)
        {
            Some("One of the Girls|The Hills|I Wanna Be Yours")
        } else if name == "Delights Cabaret"
            && sid == "01_CDR_2000"
            && club
                .get("rotation")
                .map(|r| rotation_matches(r, DELIGHTS_NEW_ROT) || rotation_matches(r, DELIGHTS_OLD_ROT))
                .unwrap_or(false)
        {
            Some("One of the Girls|I Wanna Be Yours|Careless Whisper")
        } else {
            None
        };

        if let Some(mission_track) = target_mission_track {
            if let Some(obj) = club.as_object_mut() {
                obj.insert(
                    "station_id".to_string(),
                    serde_json::Value::String("20_Velvet_VIP".to_string()),
                );
                obj.insert(
                    "station_name".to_string(),
                    serde_json::Value::String("Velvet VIP".to_string()),
                );
                obj.insert("rotation".to_string(), serde_json::Value::Array(Vec::new()));
                obj.insert(
                    "mission_entry_track".to_string(),
                    serde_json::Value::String(mission_track.to_string()),
                );
                changed = true;
            }
        }
    }
    changed
}

/// Ensures `<stations_dir>/clubs.json` exists (pre-seeded with NINE1NINE) and merges its
/// entries into `<scripts_dir>/.data/vicewaves.json` (`saved_clubs`) without overwriting
/// existing `car_only`, `mod_enabled`, `cmd`, or other in-game marked clubs.
pub fn sync_clubs_json(scripts_dir: &Path, stations_dir: &Path) {
    let clubs_path = stations_dir.join("clubs.json");
    if !clubs_path.exists() {
        let _ = fs::write(&clubs_path, DEFAULT_CLUBS_JSON);
    }

    let Ok(clubs_raw) = read_user_text(&clubs_path) else {
        return;
    };
    let Ok(mut club_entries) = serde_json::from_str::<Vec<serde_json::Value>>(&clubs_raw) else {
        return;
    };
    if club_entries.is_empty() {
        return;
    }
    let migrated = migrate_shipped_club_rotations(&mut club_entries)
        | migrate_strip_clubs_to_velvet(&mut club_entries, stations_dir);
    if migrated {
        if let Ok(fixed) = serde_json::to_string_pretty(&club_entries) {
            let _ = write_atomic(&clubs_path, fixed);
        }
    }

    let data_dir = scripts_dir.join(".data");
    let _ = fs::create_dir_all(&data_dir);
    let data_path = data_dir.join("vicewaves.json");

    let mut root = match read_user_text(&data_path) {
        Ok(raw) => match serde_json::from_str::<serde_json::Value>(&raw) {
            Ok(v) if v.is_object() => v,
            _ => {
                backup_invalid(&data_path);
                serde_json::json!({})
            }
        },
        // Em uso por outro processo: melhor nao mexer do que gravar por cima de tudo que o
        // jogador configurou (roda, baladas, modos).
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => return,
        Err(_) => serde_json::json!({}),
    };

    let Some(root_obj) = root.as_object_mut() else {
        return;
    };
    let mut saved: Vec<serde_json::Value> = root_obj
        .get("saved_clubs")
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default();

    let changed = merge_club_entries(&mut saved, club_entries, true);

    if changed || !data_path.exists() {
        root_obj.insert("saved_clubs".to_string(), serde_json::Value::Array(saved));
        if let Ok(json_out) = serde_json::to_string(&root) {
            let _ = write_atomic(&data_path, json_out);
        }
    }
}

/// Inserts or updates a nightclub entry in `<stations_dir>/clubs.json` and syncs `.data/vicewaves.json`.
pub fn upsert_club_in_json(scripts_dir: &Path, stations_dir: &Path, club: serde_json::Value) {
    let _ = fs::create_dir_all(stations_dir);
    let clubs_path = stations_dir.join("clubs.json");
    if !clubs_path.exists() {
        let _ = fs::write(&clubs_path, DEFAULT_CLUBS_JSON);
    }

    let mut current: Vec<serde_json::Value> = match read_user_text(&clubs_path) {
        Ok(raw) => serde_json::from_str(&raw).unwrap_or_else(|_| {
            // Antes, um `clubs.json` com erro virava uma lista so com a balada nova.
            backup_invalid(&clubs_path);
            Vec::new()
        }),
        Err(_) => return,
    };

    if merge_club_entries(&mut current, vec![club], true) {
        if let Ok(txt) = serde_json::to_string_pretty(&current) {
            let _ = write_atomic(&clubs_path, txt);
        }
    }
    sync_clubs_json(scripts_dir, stations_dir);
}

/// Removes matching nightclub entries from both `<stations_dir>/clubs.json` and `.data/vicewaves.json`.
pub fn remove_club_in_json(
    scripts_dir: &Path,
    stations_dir: &Path,
    x: f64,
    y: f64,
    z: f64,
    interior_id: i32,
) {
    let target_int = interior_id as i64;
    let clubs_path = stations_dir.join("clubs.json");
    if clubs_path.exists() {
        if let Ok(raw) = read_user_text(&clubs_path) {
            if let Ok(mut current) = serde_json::from_str::<Vec<serde_json::Value>>(&raw) {
                let prev_len = current.len();
                current.retain(|entry| !club_matches_coords(entry, x, y, z, target_int));
                if current.len() != prev_len {
                    // Remover apaga tambem os horarios e a rotacao: guarda a lista anterior.
                    let _ = fs::write(stations_dir.join("clubs.json.antes-de-remover.bak"), &raw);
                    if let Ok(txt) = serde_json::to_string_pretty(&current) {
                        let _ = write_atomic(&clubs_path, txt);
                    }
                }
            }
        }
    }

    let data_path = scripts_dir.join(".data").join("vicewaves.json");
    if let Ok(raw) = fs::read_to_string(&data_path) {
        if let Ok(mut root) = serde_json::from_str::<serde_json::Value>(&raw) {
            if let Some(root_obj) = root.as_object_mut() {
                if let Some(saved_val) = root_obj.get_mut("saved_clubs") {
                    if let Some(saved_arr) = saved_val.as_array_mut() {
                        let prev_len = saved_arr.len();
                        saved_arr.retain(|entry| !club_matches_coords(entry, x, y, z, target_int));
                        if saved_arr.len() != prev_len {
                            if let Ok(json_out) = serde_json::to_string(&root) {
                                let _ = write_atomic(&data_path, json_out);
                            }
                        }
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn broken_user_files_are_backed_up_and_bom_is_accepted() {
        let dir = std::env::temp_dir().join(format!("vw_robusto_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let (scripts, st) = (dir.join("scripts"), dir.join("scripts").join("vicewaves_stations"));
        fs::create_dir_all(&st).unwrap();

        // JSON quebrado do jogador: a copia guarda exatamente o que ele escreveu.
        let broken = r#"[{"name":"Minha Balada","x":1.0,}]"#;
        fs::write(st.join("clubs.json"), broken).unwrap();
        let club = serde_json::json!({"name":"Nova","x":5.0,"y":6.0,"z":7.0,"interior_id":0,"station_id":"01"});
        upsert_club_in_json(&scripts, &st, club);
        assert_eq!(fs::read_to_string(st.join("clubs.json.invalido.bak")).unwrap(), broken);
        assert!(serde_json::from_str::<Vec<serde_json::Value>>(
            &fs::read_to_string(st.join("clubs.json")).unwrap()
        )
        .is_ok());

        // BOM do Bloco de Notas nao pode esconder a primeira chave do station.ini.
        let ini = dir.join("station.ini");
        fs::write(&ini, "\u{feff}name = Teste\nmode = radio\n").unwrap();
        let map = parse_station_ini(&ini);
        assert_eq!(map.get("name").map(String::as_str), Some("Teste"));

        // Gravacao atomica substitui o conteudo e nao deixa sobra.
        let p = dir.join("a.json");
        write_atomic(&p, "1").unwrap();
        write_atomic(&p, "2").unwrap();
        assert_eq!(fs::read_to_string(&p).unwrap(), "2");
        assert!(!dir.join("a.json.tmp").exists());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn prettify_strips_numeric_prefix() {
        assert_eq!(prettify_name("01_Minhas_Novidades"), "Minhas Novidades");
        assert_eq!(prettify_name("02 - Treino_Academia"), "Treino Academia");
        assert_eq!(prettify_name("03.Rock_Classico"), "Rock Classico");
        assert_eq!(prettify_name("Podcast_Ep1"), "Podcast Ep1");
    }

    #[test]
    fn scans_stations_and_vinhetas() {
        let tmp = std::env::temp_dir().join(format!(
            "vicewaves_test_{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&tmp);
        let s1 = tmp.join("01_Minhas_Novidades");
        let s2 = tmp.join("02_Treino_Academia");
        let h2 = s2.join("hits");
        let v2 = s2.join("vinhetas");
        fs::create_dir_all(&s1).unwrap();
        fs::create_dir_all(&h2).unwrap();
        fs::create_dir_all(&v2).unwrap();
        fs::write(
            s2.join("station.ini"),
            "name = Treino Pesado\nsubtitle = Academia\nmode = radio\naccent = #ff7a1a\n",
        )
        .unwrap();
        fs::write(s2.join("cover.png"), b"fakepng").unwrap();
        fs::write(h2.join("00_hit.wav"), b"notwav").unwrap();
        fs::write(s2.join("01_track.wav"), b"notwav").unwrap();
        fs::write(v2.join("01_fala.wav"), b"notwav").unwrap();

        let stations = scan_stations(&tmp);
        assert_eq!(stations.len(), 2);
        assert_eq!(stations[0].id, "01_Minhas_Novidades");
        assert_eq!(stations[0].mode, StationMode::Podcast);
        assert_eq!(stations[1].name, "Treino Pesado");
        assert_eq!(stations[1].mode, StationMode::Radio);
        assert!(stations[1].cover_path.as_ref().unwrap().ends_with("cover.png"));
        assert_eq!(stations[1].tracks.len(), 2);
        assert!(stations[1].tracks[0].is_hit);
        assert!(!stations[1].tracks[1].is_hit);
        assert_eq!(stations[1].vinhetas.len(), 1);
        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn delights_rotation_from_pack_drops_forro_but_keeps_player_edits() {
        let mut entries = vec![
            serde_json::json!({
                "name": "Delights Cabaret",
                "rotation": [
                    { "station_id": "01_CDR_2000", "mins": 12.0 },
                    { "station_id": "10_Forro_e_Sertanejo", "mins": 10.0 },
                    { "station_id": "06_Baile_da_Rua", "mins": 8.0 }
                ]
            }),
            serde_json::json!({
                "name": "Delights Cabaret",
                "rotation": [{ "station_id": "10_Forro_e_Sertanejo", "mins": 30.0 }]
            }),
        ];
        assert!(migrate_shipped_club_rotations(&mut entries));
        let ids: Vec<&str> = entries[0]["rotation"]
            .as_array()
            .unwrap()
            .iter()
            .map(|b| b["station_id"].as_str().unwrap())
            .collect();
        assert_eq!(ids, ["01_CDR_2000", "09_Balada_VIP", "04_Afterhours"]);
        // rotacao que o jogador mudou a mao nao e tocada
        assert_eq!(entries[1]["rotation"][0]["station_id"], "10_Forro_e_Sertanejo");
        // segunda passada nao muda mais nada
        assert!(!migrate_shipped_club_rotations(&mut entries));
    }

    #[test]
    fn strip_clubs_migrate_to_velvet_vip_only_when_installed_and_unmodified() {
        let tmp = std::env::temp_dir().join(format!(
            "vicewaves_velvet_migration_test_{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&tmp);
        fs::create_dir_all(&tmp).unwrap();

        let mk_entries = || {
            vec![
                serde_json::json!({
                    "name": "Jack of Hearts",
                    "station_id": "06_Baile_da_Rua",
                    "station_name": "Baile da Rua",
                    "mission_entry_track": "FE!N|FEIN|The Hills",
                    "rotation": [
                        { "station_id": "06_Baile_da_Rua", "mins": 14.0 },
                        { "station_id": "09_Balada_VIP", "mins": 8.0 }
                    ]
                }),
                serde_json::json!({
                    "name": "Delights Cabaret",
                    "station_id": "01_CDR_2000",
                    "station_name": "CD-R 2000",
                    "mission_entry_track": "",
                    "rotation": [
                        { "station_id": "01_CDR_2000", "mins": 12.0 },
                        { "station_id": "09_Balada_VIP", "mins": 10.0 },
                        { "station_id": "04_Afterhours", "mins": 8.0 }
                    ]
                }),
                serde_json::json!({
                    "name": "Delights Cabaret",
                    "station_id": "01_CDR_2000",
                    "station_name": "CD-R 2000",
                    "mission_entry_track": "Custom",
                    "rotation": [{ "station_id": "05_Brasilidades_FM", "mins": 20.0 }]
                }),
            ]
        };

        // 1. Sem a pasta 20_Velvet_VIP, nao migra nada.
        let mut entries = mk_entries();
        assert!(!migrate_strip_clubs_to_velvet(&mut entries, &tmp));
        assert_eq!(entries[0]["station_id"], "06_Baile_da_Rua");
        assert_eq!(entries[1]["station_id"], "01_CDR_2000");

        // 2. Com 20_Velvet_VIP instalada, migra apenas as entradas padrao e preserva edicao manual.
        fs::create_dir_all(tmp.join("20_Velvet_VIP")).unwrap();
        assert!(migrate_strip_clubs_to_velvet(&mut entries, &tmp));
        assert_eq!(entries[0]["station_id"], "20_Velvet_VIP");
        assert_eq!(entries[0]["station_name"], "Velvet VIP");
        assert_eq!(entries[0]["rotation"].as_array().unwrap().len(), 0);
        assert_eq!(
            entries[0]["mission_entry_track"],
            "One of the Girls|The Hills|I Wanna Be Yours"
        );
        assert_eq!(entries[1]["station_id"], "20_Velvet_VIP");
        assert_eq!(entries[1]["station_name"], "Velvet VIP");
        assert_eq!(entries[1]["rotation"].as_array().unwrap().len(), 0);
        assert_eq!(
            entries[1]["mission_entry_track"],
            "One of the Girls|I Wanna Be Yours|Careless Whisper"
        );
        // Edicao customizada do jogador permanece intacta.
        assert_eq!(entries[2]["station_id"], "01_CDR_2000");
        assert_eq!(entries[2]["mission_entry_track"], "Custom");
        assert_eq!(entries[2]["rotation"][0]["station_id"], "05_Brasilidades_FM");

        // 3. Segunda passada nao altera nada.
        assert!(!migrate_strip_clubs_to_velvet(&mut entries, &tmp));

        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn sync_clubs_json_seeds_and_merges_without_clobbering() {
        let tmp = std::env::temp_dir().join(format!(
            "vicewaves_clubs_test_{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&tmp);
        let scripts_dir = tmp.join("scripts");
        let stations_dir = scripts_dir.join("vicewaves_stations");
        let data_dir = scripts_dir.join(".data");
        fs::create_dir_all(&stations_dir).unwrap();
        fs::create_dir_all(&data_dir).unwrap();
        fs::write(
            data_dir.join("vicewaves.json"),
            r#"{"car_only":false,"mod_enabled":true,"saved_clubs":[{"interior_id":99,"x":10.0,"y":20.0,"z":3.0,"station_id":"06_Baile_da_Rua","station_name":"Baile da Rua"}]}"#,
        )
        .unwrap();

        sync_clubs_json(&scripts_dir, &stations_dir);
        assert!(stations_dir.join("clubs.json").exists());
        let merged: serde_json::Value =
            serde_json::from_str(&fs::read_to_string(data_dir.join("vicewaves.json")).unwrap())
                .unwrap();
        assert_eq!(merged["car_only"], false);
        assert_eq!(merged["saved_clubs"].as_array().unwrap().len(), 2);
        assert_eq!(merged["saved_clubs"][1]["name"], "NINE1NINE");
        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn upsert_and_remove_club_in_json_roundtrip() {
        let tmp = std::env::temp_dir().join(format!(
            "vicewaves_club_upsert_test_{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&tmp);
        let scripts_dir = tmp.join("scripts");
        let stations_dir = scripts_dir.join("vicewaves_stations");
        let data_dir = scripts_dir.join(".data");
        fs::create_dir_all(&stations_dir).unwrap();
        fs::create_dir_all(&data_dir).unwrap();
        fs::write(data_dir.join("vicewaves.json"), r#"{"car_only":true}"#).unwrap();

        upsert_club_in_json(
            &scripts_dir,
            &stations_dir,
            serde_json::json!({
                "name": "Club_Teste",
                "interior_id": 555111,
                "x": 120.0,
                "y": 240.0,
                "z": 5.0,
                "station_id": "06_Baile_da_Rua",
                "station_name": "Baile da Rua",
                "entry_track": "Lá no Camarote"
            }),
        );

        let clubs_raw = fs::read_to_string(stations_dir.join("clubs.json")).unwrap();
        let clubs: Vec<serde_json::Value> = serde_json::from_str(&clubs_raw).unwrap();
        assert_eq!(clubs.len(), 2);
        assert_eq!(clubs[1]["name"], "Club_Teste");

        let data_raw = fs::read_to_string(data_dir.join("vicewaves.json")).unwrap();
        let data_val: serde_json::Value = serde_json::from_str(&data_raw).unwrap();
        assert_eq!(data_val["car_only"], true);
        assert_eq!(data_val["saved_clubs"].as_array().unwrap().len(), 2);

        remove_club_in_json(&scripts_dir, &stations_dir, 122.0, 241.0, 5.0, 555111);
        let clubs_after: Vec<serde_json::Value> =
            serde_json::from_str(&fs::read_to_string(stations_dir.join("clubs.json")).unwrap())
                .unwrap();
        assert_eq!(clubs_after.len(), 1);
        assert_eq!(clubs_after[0]["name"], "NINE1NINE");

        let data_after: serde_json::Value =
            serde_json::from_str(&fs::read_to_string(data_dir.join("vicewaves.json")).unwrap())
                .unwrap();
        assert_eq!(data_after["saved_clubs"].as_array().unwrap().len(), 1);
        assert_eq!(data_after["car_only"], true);

        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn unpacks_flat_and_folder_packs_safely() {
        use zip::write::SimpleFileOptions;
        use zip::ZipWriter;

        let tmp = std::env::temp_dir().join(format!(
            "vicewaves_packs_test_{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&tmp);
        fs::create_dir_all(tmp.join("packs")).unwrap();

        // 1. Flat single-station .vwpack dropped directly in stations_dir
        {
            let f = File::create(tmp.join("12_Trap_BR.vwpack")).unwrap();
            let mut zw = ZipWriter::new(f);
            let opts = SimpleFileOptions::default();
            zw.start_file("station.ini", opts).unwrap();
            zw.write_all(b"name = Trap BR\nmode = radio\n").unwrap();
            zw.start_file("01_Hit_BR.wav", opts).unwrap();
            zw.write_all(b"riffwav").unwrap();
            zw.finish().unwrap();
        }

        // 2. Folder-wrapped .zip in packs/ containing hits + disallowed entries
        {
            let f = File::create(tmp.join("packs").join("rock_pack.zip")).unwrap();
            let mut zw = ZipWriter::new(f);
            let opts = SimpleFileOptions::default();
            zw.start_file("stations/11_Rock_FM/station.ini", opts).unwrap();
            zw.write_all(b"name = Rock FM\nmode = radio\n").unwrap();
            zw.start_file("stations/11_Rock_FM/hits/classic.wav", opts).unwrap();
            zw.write_all(b"riffwav").unwrap();
            zw.start_file("stations/11_Rock_FM/malware.exe", opts).unwrap();
            zw.write_all(b"MZ").unwrap();
            zw.start_file("../escape.txt", opts).unwrap();
            zw.write_all(b"bad").unwrap();
            zw.finish().unwrap();
        }

        let unpacked = unpack_dropped_packs(&tmp);
        assert_eq!(unpacked, 2);
        assert!(tmp.join("12_Trap_BR").join("station.ini").exists());
        assert!(tmp.join("12_Trap_BR").join("01_Hit_BR.wav").exists());
        assert!(tmp.join("11_Rock_FM").join("hits").join("classic.wav").exists());
        assert!(!tmp.join("11_Rock_FM").join("malware.exe").exists());
        assert!(!tmp.join("escape.txt").exists());
        assert!(tmp.join(".packs_installed").join("12_Trap_BR.vwpack").exists());
        assert!(tmp.join(".packs_installed").join("rock_pack.zip").exists());

        // Second pass finds zero remaining packs
        assert_eq!(unpack_dropped_packs(&tmp), 0);
        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn scans_contextual_vinhetas_subfolders_prefixes_and_track_links() {
        let tmp = std::env::temp_dir().join(format!(
            "vicewaves_ctx_vinhetas_test_{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&tmp);
        let st = tmp.join("01_CDR_2000");
        let v_root = st.join("vinhetas");
        let v_noite = v_root.join("noite");
        let v_chuva = v_root.join("chuva");
        let v_vel = v_root.join("alta_velocidade");
        let v_pol = v_root.join("policia");
        let v_abr = v_root.join("abertura");
        let v_enc = v_root.join("encerramento");
        for d in [&v_root, &v_noite, &v_chuva, &v_vel, &v_pol, &v_abr, &v_enc] {
            fs::create_dir_all(d).unwrap();
        }
        fs::write(st.join("01_song.wav"), b"notwav").unwrap();
        fs::write(v_root.join("01_fala_padrao.wav"), b"notwav").unwrap();
        fs::write(v_noite.join("01_noite_receba__Starboy.wav"), b"notwav").unwrap();
        fs::write(v_noite.join("chuva_fala.wav"), b"notwav").unwrap();
        fs::write(v_chuva.join("clima_frio.wav"), b"notwav").unwrap();
        fs::write(v_vel.join("turbo.wav"), b"notwav").unwrap();
        fs::write(v_pol.join("sirene.wav"), b"notwav").unwrap();
        fs::write(v_abr.join("inicio_ep.wav"), b"notwav").unwrap();
        fs::write(v_enc.join("fim_ep.wav"), b"notwav").unwrap();

        let stations = scan_stations(&tmp);
        assert_eq!(stations.len(), 1);
        let clips = &stations[0].vinhetas;
        assert_eq!(clips.len(), 8);

        let by_name = |needle: &str| -> &VinhetaClip {
            clips
                .iter()
                .find(|c| {
                    c.track
                        .path
                        .file_name()
                        .and_then(|s| s.to_str())
                        .map(|s| s.contains(needle))
                        .unwrap_or(false)
                })
                .unwrap()
        };

        assert_eq!(by_name("fala_padrao").contexts, vec![VinhetaContext::General]);
        assert_eq!(by_name("fala_padrao").target_track_query, None);

        let linked = by_name("noite_receba");
        assert_eq!(linked.contexts, vec![VinhetaContext::Night]);
        assert_eq!(linked.target_track_query.as_deref(), Some("Starboy"));
        assert!(!linked.track.title.contains("__"));
        assert!(!linked.track.title.contains("Starboy"));

        assert_eq!(
            by_name("chuva_fala").contexts,
            vec![VinhetaContext::Night, VinhetaContext::Rain]
        );
        assert_eq!(by_name("clima_frio").contexts, vec![VinhetaContext::Rain]);
        assert_eq!(by_name("turbo").contexts, vec![VinhetaContext::HighSpeed]);
        assert_eq!(by_name("sirene").contexts, vec![VinhetaContext::Wanted]);
        assert_eq!(by_name("inicio_ep").contexts, vec![VinhetaContext::PodcastIntro]);
        assert_eq!(by_name("fim_ep").contexts, vec![VinhetaContext::PodcastOutro]);

        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn vinheta_moment_comes_from_words_in_the_name() {
        use VinhetaContext::*;
        let ctx = |stem: &str| parse_vinheta_stem(stem, &[]).0;
        // Nomes reais do pack que tocavam na hora errada
        assert_eq!(ctx("04_story_madrugada_sem_rumo"), vec![LateNight]);
        assert_eq!(ctx("01_dupla_energia_meianoite"), vec![LateNight]);
        assert_eq!(ctx("noite__06_cena_videoclipe_chuva"), vec![Night, Rain]);
        assert_eq!(ctx("noite__06_noite_tres_da_manha"), vec![LateNight]);
        assert_eq!(ctx("02_story_cinema_noturno"), vec![Night]);
        // Os que ja estavam certos continuam iguais
        assert_eq!(ctx("chuva__05_dupla_chuva_avenida"), vec![Rain]);
        assert_eq!(ctx("manha__07_batebola_acordar_lanhouse"), vec![Morning]);
        assert_eq!(ctx("tarde__07_tarde_estrada_conversivel"), vec![Afternoon]);
        assert_eq!(ctx("01_ligacao_seta_esquerda"), vec![General]);
        // Nome de musica anunciada nao vira momento
        assert_eq!(ctx("fala_receba__L\u{e1}grimas e chuva"), vec![General]);
    }

    #[test]
    fn scan_stations_ignores_smart_and_packs_directories() {
        let tmp = std::env::temp_dir().join(format!(
            "vicewaves_smart_ignore_test_{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&tmp);
        fs::create_dir_all(tmp.join("01_CDR_2000")).unwrap();
        fs::create_dir_all(tmp.join("_smart").join("corrida")).unwrap();
        fs::create_dir_all(tmp.join("packs")).unwrap();
        fs::write(tmp.join("01_CDR_2000").join("song.wav"), b"notwav").unwrap();
        fs::write(tmp.join("_smart").join("corrida").join("race.wav"), b"notwav").unwrap();

        let stations = scan_stations(&tmp);
        assert_eq!(stations.len(), 1);
        assert_eq!(stations[0].id, "01_CDR_2000");

        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn listener_diary_survives_restart_and_old_state_files_still_load() {
        let tmp = std::env::temp_dir().join(format!(
            "vicewaves_diary_test_{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&tmp);
        fs::create_dir_all(&tmp).unwrap();

        // Arquivo da v0.4.4 (sem diario) continua carregando, com diario vazio.
        fs::write(
            tmp.join(".vicewaves_state.json"),
            r#"{"volume":0.8,"last_station":"01_CDR_2000","progress":{},"recent_tracks":{},"recent_vinhetas":{},"smart_radio_enabled":true}"#,
        )
        .unwrap();
        let mut st = load_persisted_state(&tmp);
        assert_eq!(st.last_station.as_deref(), Some("01_CDR_2000"));
        assert_eq!(st.listen_secs, 0.0);
        assert!(st.vinheta_heard_at.is_empty());

        // Fecha o jogo com o diario preenchido e abre de novo: tudo volta.
        st.listen_secs = 5400.0;
        st.vinheta_heard_at.insert("C:/x/vinhetas/piada.mp3".into(), 5000.0);
        st.recent_smart_tracks.push("C:/x/Tokyo Drift.mp3".into());
        save_persisted_state(&tmp, &st);
        assert!(!tmp.join(".vicewaves_state.json.tmp").exists());
        let back = load_persisted_state(&tmp);
        assert_eq!(back.listen_secs, 5400.0);
        assert_eq!(back.vinheta_heard_at.get("C:/x/vinhetas/piada.mp3"), Some(&5000.0));
        assert_eq!(back.recent_smart_tracks, vec!["C:/x/Tokyo Drift.mp3".to_string()]);
        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn smart_radio_toggle_rare_model_persists_roundtrip() {
        let tmp = std::env::temp_dir().join(format!(
            "vicewaves_smart_cfg_test_{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&tmp);
        let mut cfg = load_smart_radio_config(&tmp);
        assert!(cfg.enabled);
        assert!(toggle_rare_vehicle_model(&mut cfg, "0x1a2b3c"));
        assert!(cfg.is_rare_model("0x1A2B3C"));
        save_smart_radio_config(&tmp, &cfg);

        let reloaded = load_smart_radio_config(&tmp);
        assert!(reloaded.is_rare_model("0x1a2b3c"));
        assert!(!toggle_rare_vehicle_model(&mut cfg, "0X1A2B3C"));
        assert!(!cfg.is_rare_model("0x1A2B3C"));

        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn resolve_stations_finds_parent_root_for_tequila_native() {
        let root = std::env::temp_dir().join(format!(
            "vw_tequila_layout_{}_{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let native_dir = root.join("native");
        let real_scripts = root.join("scripts");
        let real_stations = real_scripts.join("vicewaves_stations");
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&native_dir).unwrap();
        fs::create_dir_all(&real_stations).unwrap();
        // Mesmo se `native/scripts` vazio existir por engano, prefere a raiz real com `vicewaves_stations`
        fs::create_dir_all(native_dir.join("scripts")).unwrap();

        let got = resolve_stations_from_roots(&[native_dir.clone(), root.clone()]);
        assert_eq!(got, Some(real_stations));

        let _ = fs::remove_dir_all(&root);
    }
}

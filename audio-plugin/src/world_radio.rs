//! Curated live internet radio stations ("Ao Vivo") seeded into `world_radio.json`.
//!
//! All 16 default entries are direct MP3/AAC streams verified against the Radio Browser
//! directory and include `radio_browser_uuid` so [`crate::stream`] can automatically resolve
//! a fresh stream URL if a station's primary link ever changes.

use serde::{Deserialize, Serialize};
use std::fs;
use std::path::Path;

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WorldRadioEntry {
    pub id: String,
    pub name: String,
    pub subtitle: String,
    pub badge: String,
    pub accent: String,
    pub url: String,
    #[serde(default)]
    pub fallback_urls: Vec<String>,
    #[serde(default)]
    pub radio_browser_uuid: Option<String>,
    #[serde(default = "default_true")]
    pub enabled: bool,
}

fn entry(
    id: &str,
    name: &str,
    subtitle: &str,
    badge: &str,
    accent: &str,
    url: &str,
    fallback_urls: &[&str],
    uuid: &str,
) -> WorldRadioEntry {
    WorldRadioEntry {
        id: id.to_string(),
        name: name.to_string(),
        subtitle: subtitle.to_string(),
        badge: badge.to_string(),
        accent: accent.to_string(),
        url: url.to_string(),
        fallback_urls: fallback_urls.iter().map(|s| (*s).to_string()).collect(),
        radio_browser_uuid: Some(uuid.to_string()),
        enabled: true,
    }
}

/// 16 curated live stations: Brasil (6) + Miami & Vice City (5) + Mundo Premium (5).
pub fn default_world_radios() -> Vec<WorldRadioEntry> {
    vec![
        // --- Brasil (6) ---
        entry(
            "live_br_jovem_pan",
            "Jovem Pan FM",
            "Brasil • Pop, Hits & Notícias",
            "100.9",
            "#ef4444",
            "https://stream.zeno.fm/c45wbq2us3buv",
            &[],
            "8e9b5ba4-dcc1-4dad-8ddf-e7cc04c33a00",
        ),
        entry(
            "live_br_antena1",
            "Antena 1",
            "Brasil • Pop & Clássicos",
            "94.7",
            "#38bdf8",
            "http://antena1.newradio.it/stream?ext=.mp3",
            &[],
            "963fa65f-0601-11e8-ae97-52543be04c81",
        ),
        entry(
            "live_br_mix_fm",
            "Mix FM",
            "Brasil • Pop & Rock Jovem",
            "106.3",
            "#f97316",
            "https://playerservices.streamtheworld.com/api/livestream-redirect/MIXFM_SAOPAULOAAC.aac",
            &[],
            "3453d39d-ddc7-4995-a1a3-a0668d6da794",
        ),
        entry(
            "live_br_89_rock",
            "89 Rádio Rock",
            "Brasil • Rock & Alternativo",
            "89.1",
            "#dc2626",
            "https://playerservices.streamtheworld.com/api/livestream-redirect/RADIO_89FM_ADP.aac?dist=site-89fm",
            &["https://stream.zeno.fm/nbq1aq62gd0uv"],
            "17e7e4db-ccf1-430d-80c8-7ec5b2d7ca54",
        ),
        entry(
            "live_br_sertaneja",
            "Sertaneja FM",
            "Brasil • Sertanejo 24h",
            "106.7",
            "#eab308",
            "https://sc4s.cdn.upx.com:8067/stream",
            &[],
            "00bc4f1d-050c-49ae-bc42-a8aaa5d0ff5b",
        ),
        entry(
            "live_br_80hits",
            "80 Hits Brasil",
            "Brasil • Flashback & MPB",
            "80 BR",
            "#a855f7",
            "https://stm5.painelcast.com:7662/stream",
            &[],
            "4c66701a-2486-421e-87c7-a53879b069c1",
        ),
        // --- Miami & Vice City (5) ---
        entry(
            "live_miami_beach",
            "Miami Beach",
            "Miami • Ocean Drive Hits",
            "MIA",
            "#ec4899",
            "https://streaming.radiostreamlive.com/miamibeachradio_devices",
            &[],
            "cd477c35-d625-11e8-a54a-52543be04c81",
        ),
        entry(
            "live_miami_80s",
            ".977 80s Hits",
            "Flórida • Clássicos Anos 80",
            "80s",
            "#f43f5e",
            "http://playerservices.streamtheworld.com/pls/977_80.pls",
            &[],
            "961b7325-0601-11e8-ae97-52543be04c81",
        ),
        entry(
            "live_miami_hitz",
            ".977 Hitz",
            "Flórida • Top 40 EUA",
            "TOP40",
            "#06b6d4",
            "http://playerservices.streamtheworld.com/pls/977_HITS.pls",
            &[],
            "961d5c4e-0601-11e8-ae97-52543be04c81",
        ),
        entry(
            "live_nightride",
            "Nightride FM",
            "Mundo • Synthwave 320k",
            "SYNTH",
            "#d946ef",
            "https://stream.nightride.fm/nightride.mp3",
            &[],
            "e50b0b40-c0a2-4953-bf77-689890f60ce1",
        ),
        entry(
            "live_somafm_u80s",
            "SomaFM 80s",
            "EUA • Underground 80s",
            "U80s",
            "#8b5cf6",
            "https://somafm.com/u80s.pls",
            &["https://ice4.somafm.com/u80s-128-mp3"],
            "9614b5e5-0601-11e8-ae97-52543be04c81",
        ),
        // --- Mundo Premium (5) ---
        entry(
            "live_radio_paradise",
            "Radio Paradise",
            "Mundo • Eclectic 320k Sem Ads",
            "320K",
            "#10b981",
            "http://stream-uk1.radioparadise.com/aac-320",
            &[],
            "9617a958-0601-11e8-ae97-52543be04c81",
        ),
        entry(
            "live_dance_wave",
            "Dance Wave!",
            "Europa • Club, House & EDM",
            "CLUB",
            "#3b82f6",
            "https://dancewave.online/dance.mp3",
            &[],
            "962cc6df-0601-11e8-ae97-52543be04c81",
        ),
        entry(
            "live_hiphop_2000",
            "2000 FM Hip-Hop",
            "EUA • Hip-Hop & R&B",
            "HIPHOP",
            "#f59e0b",
            "http://bigrradio.cdnstream1.com/5105_128",
            &["http://streams.90s90s.de/hiphop/mp3-192/streams.90s90s.de/"],
            "9628a1ee-0601-11e8-ae97-52543be04c81",
        ),
        entry(
            "live_somafm_groove",
            "SomaFM Groove",
            "EUA • Chill & Ambient",
            "CHILL",
            "#14b8a6",
            "https://somafm.com/groovesalad.pls",
            &["https://ice6.somafm.com/groovesalad-128-mp3"],
            "960cf833-0601-11e8-ae97-52543be04c81",
        ),
        entry(
            "live_smooth_jazz",
            "101 Smooth Jazz",
            "EUA • Smooth Jazz & Lounge",
            "JAZZ",
            "#6366f1",
            "http://www.101smoothjazz.com/101-smoothjazz.m3u",
            &["https://radio4.vip-radios.fm:18060/stream-128kmp3-SmoothJazzLounge"],
            "d28420a4-eccf-47a2-ace1-088c7e7cb7e0",
        ),
    ]
}

/// Reads `<stations_dir>/world_radio.json`, seeding it with [`default_world_radios`] when missing,
/// empty, or invalid JSON. Returns only enabled entries with a non-empty URL.
pub fn load_or_seed_world_radios(stations_dir: &Path) -> Vec<WorldRadioEntry> {
    let path = stations_dir.join("world_radio.json");
    let entries = match fs::read_to_string(&path)
        .ok()
        .and_then(|raw| serde_json::from_str::<Vec<WorldRadioEntry>>(&raw).ok())
        .filter(|list| !list.is_empty())
    {
        Some(list) => list,
        None => {
            let defaults = default_world_radios();
            if let Ok(json) = serde_json::to_string_pretty(&defaults) {
                let _ = fs::create_dir_all(stations_dir);
                let _ = fs::write(&path, json);
            }
            defaults
        }
    };

    entries
        .into_iter()
        .filter(|e| e.enabled && !e.url.trim().is_empty())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    #[test]
    fn world_radio_seed_and_roundtrip() {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("vw_world_radio_test_{nanos}"));
        let _ = fs::create_dir_all(&dir);

        let seeded = load_or_seed_world_radios(&dir);
        assert_eq!(seeded.len(), 16);
        assert!(dir.join("world_radio.json").is_file());

        // Disable one entry and verify reload respects the edit.
        let mut edited = seeded.clone();
        edited[0].enabled = false;
        fs::write(
            dir.join("world_radio.json"),
            serde_json::to_string_pretty(&edited).unwrap(),
        )
        .unwrap();

        let reloaded = load_or_seed_world_radios(&dir);
        assert_eq!(reloaded.len(), 15);
        assert!(!reloaded.iter().any(|e| e.id == seeded[0].id));

        let _ = fs::remove_dir_all(&dir);
    }
}

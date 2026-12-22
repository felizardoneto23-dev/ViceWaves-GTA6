//! Curated live internet radio stations ("Ao Vivo") seeded into `world_radio.json`.
//!
//! All 29 default entries are direct MP3/AAC streams verified against the Radio Browser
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

/// 29 curated live stations ordered so the top 16 fill the native car wheel with maximum
/// genre variety (Brasil, Miami, Latina, K-Pop, Clássica, Synthwave, Club, Hip-Hop, Lo-Fi,
/// Reggae, Jazz & Metal) while all 29 appear in the F3 menu.
pub fn default_world_radios() -> Vec<WorldRadioEntry> {
    vec![
        // --- Top 16 (Roda do carro: 1 de cada estilo) ---
        entry(
            "live_br_fm_o_dia",
            "FM O Dia",
            "Brasil • Hits, Pop & Pagode",
            "100.5",
            "#ef4444",
            "http://streaming.livespanel.com:20000/live",
            &["https://wz7.servidoresbrasil.com:8274/stream"],
            "b443a768-fca4-42cb-8b4a-6a3437399c27",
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
            "live_bossa_brazil",
            "Allzic Bossa Nova",
            "Brasil • Bossa Nova & MPB",
            "BOSSA",
            "#10b981",
            "http://allzic19.ice.infomaniak.ch/allzic19.mp3",
            &[],
            "bd8ae54e-3b65-11e8-b74d-52543be04c81",
        ),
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
            "live_latin_reggaeton",
            "Latina Reggaeton",
            "Latino • Reggaeton & Perreo 24h",
            "LATIN",
            "#f97316",
            "http://latinareggaeton.ice.infomaniak.ch/latinareggaeton.mp3",
            &["http://streaming5.elitecomunicacion.es:8082/live.mp3"],
            "9617b9cb-0601-11e8-ae97-52543be04c81",
        ),
        entry(
            "live_latin_salsa",
            "Latina Salsa",
            "Latino • Salsa & Ritmos Quentes",
            "SALSA",
            "#ef4444",
            "http://latinasalsa.ice.infomaniak.ch/latinasalsa.mp3",
            &["http://playerservices.streamtheworld.com/api/livestream-redirect/TR_CALI.mp3"],
            "9617ba77-0601-11e8-ae97-52543be04c81",
        ),
        entry(
            "live_kpop_reyfm",
            "REYFM #kpop",
            "Coreia • K-Pop 320k 24h",
            "KPOP",
            "#ec4899",
            "https://listen.reyfm.de/kpop_320kbps.mp3",
            &["https://streaming.exclusive.radio/er/bts/icecast.audio"],
            "7ad3b3f3-802d-4ae4-bc62-dc82881c3a43",
        ),
        entry(
            "live_classical_relax",
            "Your Classical Relax",
            "EUA • Clássica & Piano Relax",
            "CLÁSS",
            "#cbd5e1",
            "http://relax.stream.publicradio.org/relax.mp3",
            &["http://direct.francemusique.fr/live/francemusique-midfi.mp3"],
            "960ac54b-0601-11e8-ae97-52543be04c81",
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
            "live_lofi_chillhop",
            "I Love Chillhop",
            "Mundo • Lo-Fi & Chillhop 192k",
            "LOFI",
            "#22d3ee",
            "https://streams.ilovemusic.de/iloveradio17.mp3",
            &["http://radio.plaza.one/mp3"],
            "c1484aa5-b758-47a1-b098-69db58d6fb78",
        ),
        entry(
            "live_reggae_grosse",
            "La Grosse Reggae",
            "França • Reggae & Dub 192k",
            "DUB",
            "#22c55e",
            "http://hd.lagrosseradio.info/lagrosseradio-reggae-192.mp3",
            &[],
            "960ebcf5-0601-11e8-ae97-52543be04c81",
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
        // --- Extras no menu F3 (17..29) ---
        entry(
            "live_br_metropolitana",
            "Metropolitana FM",
            "Brasil • Pop & Hits SP",
            "98.5",
            "#f43f5e",
            "https://ice.fabricahost.com.br/metrosppop",
            &[],
            "644f8c79-4b7f-4c22-9f5f-4152525d4e30",
        ),
        entry(
            "live_metal_grosse",
            "La Grosse Metal",
            "França • Metal & Hard Rock 192k",
            "METAL",
            "#b91c1c",
            "http://hd.lagrosseradio.info/lagrosseradio-metal-192.mp3",
            &[],
            "961291f5-0601-11e8-ae97-52543be04c81",
        ),
        entry(
            "live_kpop_popasia",
            "SBS PopAsia",
            "Ásia • K-Pop, J-Pop & Asian Hits",
            "ASIA",
            "#f472b6",
            "https://sbs-ice.streamguys1.com/sbs-popasia-sbs-web",
            &["https://listen.reyfm.de/kpop_320kbps.mp3"],
            "7078d270-62b8-49c3-a729-ad325d60d29c",
        ),
        entry(
            "live_classical_walm",
            "WALM 2 Classical HD",
            "EUA • Orquestra & Clássica 320k",
            "ORQ",
            "#94a3b8",
            "https://icecast.walmradio.com:8443/walm2",
            &["http://direct.francemusique.fr/live/francemusique-midfi.mp3"],
            "64bb1467-2585-4454-a96f-34cfbc864d41",
        ),
        entry(
            "live_latin_los40",
            "Los 40 México",
            "México • Pop Latino & Hits",
            "LOS40",
            "#fb923c",
            "http://14843.live.streamtheworld.com/LOS40_MEXICO_SC",
            &["http://streaming5.elitecomunicacion.es:8082/live.mp3"],
            "86fb3b9a-2b61-11e8-91bf-52543be04c81",
        ),
        entry(
            "live_blues_1fm",
            "1.FM Blues Radio",
            "Suíça • Blues & Soul 256k",
            "BLUES",
            "#2563eb",
            "http://strm112.1.fm/blues_mobile_mp3",
            &["https://listen.181fm.com/181-blues_128k.mp3"],
            "9617ccb4-0601-11e8-ae97-52543be04c81",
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
            "live_somafm_u80s",
            "SomaFM 80s",
            "EUA • Underground 80s",
            "U80s",
            "#8b5cf6",
            "https://somafm.com/u80s.pls",
            &["https://ice4.somafm.com/u80s-128-mp3"],
            "9614b5e5-0601-11e8-ae97-52543be04c81",
        ),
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
            "live_br_antena1",
            "Antena 1",
            "Brasil • Pop & Clássicos",
            "94.7",
            "#38bdf8",
            "http://antena1.newradio.it/stream?ext=.mp3",
            &[],
            "963fa65f-0601-11e8-ae97-52543be04c81",
        ),
    ]
}

/// Reads `<stations_dir>/world_radio.json`, seeding it with [`default_world_radios`] when missing,
/// empty, or invalid JSON. Returns only enabled entries with a non-empty URL.
pub fn load_or_seed_world_radios(stations_dir: &Path) -> Vec<WorldRadioEntry> {
    let path = stations_dir.join("world_radio.json");
    let raw = match crate::stations::read_user_text(&path) {
        Ok(raw) => Some(raw),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
        // Existe mas nao deu para ler (em uso): usa a lista padrao sem gravar por cima.
        Err(_) => return default_world_radios(),
    };
    let parsed = raw
        .as_deref()
        .and_then(|r| serde_json::from_str::<Vec<WorldRadioEntry>>(r).ok());
    if raw.is_some() && parsed.is_none() {
        // Uma virgula a mais no arquivo apagava todas as edicoes do jogador.
        crate::stations::backup_invalid(&path);
    }
    let entries = match parsed.filter(|list| !list.is_empty()) {
        Some(mut list) => {
            let defaults = default_world_radios();
            let mut changed = false;
            for d in defaults {
                if !list.iter().any(|e| e.id == d.id) {
                    list.push(d);
                    changed = true;
                }
            }
            if changed {
                if let Ok(json) = serde_json::to_string_pretty(&list) {
                    let _ = crate::stations::write_atomic(&path, json);
                }
            }
            list
        }
        None => {
            let defaults = default_world_radios();
            if let Ok(json) = serde_json::to_string_pretty(&defaults) {
                let _ = fs::create_dir_all(stations_dir);
                let _ = crate::stations::write_atomic(&path, json);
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
        assert_eq!(seeded.len(), 29);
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
        assert_eq!(reloaded.len(), 28);
        assert!(!reloaded.iter().any(|e| e.id == seeded[0].id));

        let _ = fs::remove_dir_all(&dir);
    }
}

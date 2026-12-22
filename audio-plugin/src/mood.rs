//! Clima da radio: escolhe, entre as proximas musicas da MESMA estacao, a que combina com a
//! hora e o tempo do jogo. Nunca troca de estacao nem de genero: so reordena a fila.
//!
//! A "energia" de cada faixa (quao agitada ela e) e medida uma vez em segundo plano e guardada
//! em `.vicewaves_energia.json`. A comparacao e sempre DENTRO da estacao (percentil), entao numa
//! radio de eletronica "calma" quer dizer a eletronica mais calma, nunca uma musica triste.

use rodio::{Decoder, Source};
use std::collections::HashMap;
use std::fs::File;
use std::io::BufReader;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

pub type EnergyMap = Arc<Mutex<HashMap<PathBuf, f32>>>;

const CACHE_FILE: &str = ".vicewaves_energia.json";
/// Marca no cache "ja tentei e nao da para medir" (ilegivel, mudo ou curto demais). Energia de
/// verdade nunca e negativa. Sem a marca, o mesmo arquivo era decodificado de novo, com o mesmo
/// panic no log, em toda abertura do jogo.
const UNMEASURABLE: f32 = -1.0;
/// Cada varredura nova (ou o encerramento) muda o numero e faz a anterior parar sozinha.
static SCAN_GEN: AtomicU64 = AtomicU64::new(0);

/// Pede para a varredura em andamento parar.
pub fn stop_energy_scan() {
    SCAN_GEN.fetch_add(1, Ordering::AcqRel);
}
/// Quantas musicas a frente o clima pode olhar. Pequeno de proposito: a fila continua a mesma.
pub const MOOD_LOOKAHEAD: usize = 3;

/// Mede quao agitada e uma faixa: variacao de volume entre blocos de ~23 ms (batidas, ataques)
/// dividida pelo volume medio. Musica lisa e calma da numero baixo; batida marcada, alto.
pub fn measure_energy(path: &Path) -> Option<f32> {
    let file = File::open(path).ok()?;
    let dec = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        Decoder::new(BufReader::new(file)).ok()
    }))
    .ok()
    .flatten()?;
    let (ch, sr) = (dec.channels().max(1) as usize, dec.sample_rate().max(1) as usize);
    let total = dec.total_duration().map(|d| d.as_secs_f64()).unwrap_or(0.0);
    // Pula a introducao (25% ou ate 40 s) e mede 30 s do corpo da musica.
    let skip_secs = if total > 0.0 { (total * 0.25).min(40.0) } else { 20.0 };
    let skip = (skip_secs * sr as f64) as usize * ch;
    let take = 30 * sr * ch;
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(move || {
        let frame = 1024usize;
        let mut hf_rms: Vec<f32> = Vec::new();
        let (mut all, mut hf_all) = (0.0f64, 0.0f64);
        let (mut acc, mut n, mut c, mut mono, mut prev) = (0.0f32, 0usize, 0usize, 0.0f32, 0.0f32);
        for s in dec.convert_samples::<f32>().skip(skip).take(take) {
            mono += s;
            c += 1;
            if c == ch {
                let m = mono / ch as f32;
                // Diferenca entre amostras = parte aguda (pratos, chimbal, ataques).
                let d = m - prev;
                prev = m;
                all += (m * m) as f64;
                hf_all += (d * d) as f64;
                acc += d * d;
                n += 1;
                c = 0;
                mono = 0.0;
                if n == frame {
                    hf_rms.push((acc / frame as f32).sqrt());
                    acc = 0.0;
                    n = 0;
                }
            }
        }
        if all < 1e-6 {
            return None;
        }
        energy_score((hf_all / all) as f32, onset_rate(&hf_rms)?)
    }))
    .ok()
    .flatten()
}

/// Fracao de blocos em que a parte aguda salta acima da media recente (batidas por bloco).
pub fn onset_rate(hf_rms: &[f32]) -> Option<f32> {
    const WIN: usize = 8;
    if hf_rms.len() < 40 {
        return None;
    }
    let mut hits = 0usize;
    for i in WIN..hf_rms.len() {
        let avg = hf_rms[i - WIN..i].iter().sum::<f32>() / WIN as f32;
        if avg > 1e-5 && hf_rms[i] > avg * 1.35 && hf_rms[i] > hf_rms[i - 1] {
            hits += 1;
        }
    }
    Some(hits as f32 / (hf_rms.len() - WIN) as f32)
}

/// Junta brilho (quanto do som e agudo) e densidade de batidas num numero so.
pub fn energy_score(brightness: f32, onsets: f32) -> Option<f32> {
    if !brightness.is_finite() || !onsets.is_finite() {
        return None;
    }
    Some(brightness.sqrt() * (0.4 + onsets * 4.0))
}

/// Que clima a hora e o tempo pedem: `Some(0..1)` = alvo de energia dentro da estacao
/// (0 = a mais calma, 1 = a mais agitada); `None` = deixa a ordem normal.
pub fn mood_target(hour: i32, raining: bool, speed_kmh: f32) -> Option<f32> {
    if hour < 0 {
        return None;
    }
    let late_night = (0..=5).contains(&hour);
    let night = hour >= 20 || hour <= 5;
    if speed_kmh >= 140.0 {
        return Some(0.85);
    }
    if late_night && raining {
        return Some(0.10);
    }
    if late_night || (night && raining) {
        return Some(0.25);
    }
    if (9..=18).contains(&hour) && !raining {
        return Some(0.70);
    }
    None
}

/// Percentil (0..1) da energia `e` entre as energias da estacao.
pub fn percentile(e: f32, station: &[f32]) -> f32 {
    if station.len() < 2 {
        return 0.5;
    }
    let below = station.iter().filter(|&&x| x < e).count() as f32;
    below / (station.len() - 1) as f32
}

/// Entre os candidatos (energias ja em percentil), o indice que mais se aproxima do alvo.
/// O primeiro (o que tocaria de qualquer jeito) ganha empates e diferencas pequenas,
/// para a fila so mudar quando faz diferenca de verdade.
pub fn pick_candidate(target: f32, candidates: &[Option<f32>]) -> usize {
    let dist = |p: Option<f32>| p.map(|v| (v - target).abs()).unwrap_or(f32::MAX);
    let base = dist(candidates.first().copied().flatten());
    let mut best = (0usize, base);
    for (i, c) in candidates.iter().enumerate().skip(1) {
        let d = dist(*c);
        if d + 0.15 < best.1 {
            best = (i, d);
        }
    }
    best.0
}

fn cache_path(stations_dir: &Path) -> PathBuf {
    stations_dir.join(CACHE_FILE)
}

fn load_cache(stations_dir: &Path) -> HashMap<String, f32> {
    std::fs::read_to_string(cache_path(stations_dir))
        .ok()
        .and_then(|raw| serde_json::from_str(&raw).ok())
        .unwrap_or_default()
}

fn save_cache(stations_dir: &Path, map: &HashMap<String, f32>) {
    if let Ok(json) = serde_json::to_string(map) {
        let _ = crate::stations::write_atomic(&cache_path(stations_dir), json);
    }
}

/// Chave estavel: caminho relativo a pasta de estacoes (sobrevive a mover a pasta do jogo).
fn cache_key(stations_dir: &Path, p: &Path) -> String {
    p.strip_prefix(stations_dir)
        .unwrap_or(p)
        .to_string_lossy()
        .replace('\\', "/")
}

/// Carrega o que ja foi medido e mede o resto numa thread de baixa prioridade.
pub fn start_energy_scan(stations_dir: PathBuf, paths: Vec<PathBuf>) -> EnergyMap {
    let my_gen = SCAN_GEN.fetch_add(1, Ordering::AcqRel) + 1;
    let map: EnergyMap = Arc::new(Mutex::new(HashMap::new()));
    let cache = load_cache(&stations_dir);
    let mut missing = Vec::new();
    if let Ok(mut m) = map.lock() {
        for p in &paths {
            match cache.get(&cache_key(&stations_dir, p)) {
                Some(&e) if e >= 0.0 => {
                    m.insert(p.clone(), e);
                }
                Some(_) => {} // ja marcado como UNMEASURABLE
                None => missing.push(p.clone()),
            }
        }
    }
    if missing.is_empty() {
        return map;
    }
    let shared = Arc::clone(&map);
    let _ = std::thread::Builder::new()
        .name("vicewaves-energia".into())
        .spawn(move || {
            let mut cache = cache;
            for (i, p) in missing.iter().enumerate() {
                if SCAN_GEN.load(Ordering::Acquire) != my_gen {
                    return; // o cache desta rodada ja foi salvo a cada 20 faixas
                }
                let key = cache_key(&stations_dir, p);
                match measure_energy(p) {
                    Some(e) => {
                        cache.insert(key, e);
                        if let Ok(mut m) = shared.lock() {
                            m.insert(p.clone(), e);
                        }
                    }
                    // Sumiu (F11, pack trocado) nao e defeito do arquivo: nao marca.
                    None if !p.exists() => {}
                    None => {
                        crate::queue_error(format!(
                            "ViceWaves energia: nao consegui medir '{key}' (ilegivel, muda ou curta demais); \
                             ela segue na radio, so fica fora da escolha por clima"
                        ));
                        cache.insert(key, UNMEASURABLE);
                    }
                }
                if i % 20 == 19 {
                    save_cache(&stations_dir, &cache);
                }
                // Devagar de proposito: nao disputa CPU com o jogo.
                std::thread::sleep(Duration::from_millis(150));
            }
            save_cache(&stations_dir, &cache);
        });
    map
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn steady_signal_is_calmer_than_beats() {
        let calm: Vec<f32> = (0..200).map(|i| 0.3 + 0.01 * ((i as f32) * 0.1).sin()).collect();
        let beats: Vec<f32> = (0..200).map(|i| if i % 20 < 3 { 0.6 } else { 0.1 }).collect();
        let (oc, ob) = (onset_rate(&calm).unwrap(), onset_rate(&beats).unwrap());
        assert!(oc < ob);
        assert!(energy_score(0.05, oc).unwrap() < energy_score(0.05, ob).unwrap());
        assert!(energy_score(0.02, ob).unwrap() < energy_score(0.20, ob).unwrap());
        assert!(onset_rate(&[0.0; 10]).is_none());
    }

    #[test]
    fn unreadable_track_is_marked_once_and_never_enters_the_map() {
        let _s = crate::tests::serial(); // a fila de erros e global
        let dir = std::env::temp_dir().join(format!("vw_energia_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let bad = dir.join("quebrada.mp3");
        std::fs::write(&bad, b"isto nao e audio").unwrap();

        // Outros testes tambem iniciam varreduras (e param esta): tenta de novo se preciso.
        let mut marked = false;
        for _ in 0..20 {
            let map = start_energy_scan(dir.clone(), vec![bad.clone()]);
            std::thread::sleep(Duration::from_millis(400));
            assert!(map.lock().unwrap().is_empty());
            if load_cache(&dir).get("quebrada.mp3") == Some(&UNMEASURABLE) {
                marked = true;
                break;
            }
        }
        assert!(marked, "falha precisa ir para o cache");
        assert!(start_energy_scan(dir.clone(), vec![bad]).lock().unwrap().is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn mood_follows_hour_and_rain() {
        assert_eq!(mood_target(-1, true, 0.0), None);
        assert_eq!(mood_target(3, true, 0.0), Some(0.10));
        assert_eq!(mood_target(2, false, 0.0), Some(0.25));
        assert_eq!(mood_target(22, true, 0.0), Some(0.25));
        assert_eq!(mood_target(22, false, 0.0), None);
        assert_eq!(mood_target(14, false, 0.0), Some(0.70));
        assert_eq!(mood_target(14, true, 0.0), None);
        assert_eq!(mood_target(3, true, 160.0), Some(0.85));
    }

    #[test]
    fn keeps_the_queue_unless_clearly_better() {
        // Primeiro ja serve: nao mexe.
        assert_eq!(pick_candidate(0.2, &[Some(0.3), Some(0.2), Some(0.9)]), 0);
        // Primeiro e agitado e a noite pede calma: pega a calma.
        assert_eq!(pick_candidate(0.1, &[Some(0.9), Some(0.5), Some(0.1)]), 2);
        // Sem medida: fica a ordem normal.
        assert_eq!(pick_candidate(0.1, &[None, None]), 0);
        assert_eq!(pick_candidate(0.1, &[Some(0.8), None]), 0);
    }

    #[test]
    fn percentile_is_relative_to_station() {
        let st = [0.1, 0.2, 0.3, 0.4, 0.5];
        assert_eq!(percentile(0.1, &st), 0.0);
        assert_eq!(percentile(0.5, &st), 1.0);
        assert_eq!(percentile(0.3, &st), 0.5);
    }
}

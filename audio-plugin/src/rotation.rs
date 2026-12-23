//! Rodizio das musicas: conhecidas o tempo todo, descobertas no meio, e o acervo inteiro tocando ao
//! longo dos dias.
//!
//! Antes, cada abertura do jogo embaralhava tudo de novo (so as 8 ultimas eram lembradas) e as de
//! `hits/` saiam todas no comeco, deixando uma fila longa so de desconhecidas. Agora:
//!   * o diario (`.vicewaves_ouvidas.json`) guarda quantas vezes cada musica foi ouvida de verdade;
//!     a proxima fila comeca pelas menos ouvidas, mesmo dias depois;
//!   * as conhecidas ficam espalhadas pela fila inteira e podem voltar antes das outras, nunca com
//!     menos de `KNOWN_MIN_GAP` musicas de distancia;
//!   * as "raras" (free step dentro da radio de house, por exemplo) tocam metade das vezes;
//!   * as calmas fora de lugar so entram de madrugada ou com chuva.
use crate::player::{build_smart_radio_order, fold_query_text, primary_artist_key, xorshift64};
use crate::stations::TrackInfo;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

/// Uma conhecida so volta depois de pelo menos tantas outras musicas.
const KNOWN_MIN_GAP: f32 = 24.0;
/// No maximo 2 conhecidas para cada descoberta (a nao ser que a radio quase so tenha conhecidas).
const KNOWN_MAX_SHARE: f32 = 0.67;
/// Ouvida ha menos tempo que isto (segundos de radio tocando) = conta como uma audicao a mais.
const RECENT_SECS: f64 = 9000.0;
const ARTIST_GAP: usize = 9;
const HEARD_FILE: &str = ".vicewaves_ouvidas.json";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Tag {
    pub known: bool,
    pub rare: bool,
    pub calm: bool,
}

fn fnv(s: &str) -> u64 {
    s.bytes().fold(0xcbf2_9ce4_8422_2325, |h, b| (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3))
}

/// Identidade de uma musica: o nome do arquivo sem extensao nem acento (mp3 e ogg sao a mesma).
pub fn track_key(path: &Path) -> u64 {
    fnv(&fold_query_text(path.file_stem().and_then(|s| s.to_str()).unwrap_or("")))
}

/// Etiquetas do acervo. O arquivo so tem numeros: nenhum nome de musica vai para o repositorio.
fn tags() -> &'static HashMap<u64, Tag> {
    static TAGS: OnceLock<HashMap<u64, Tag>> = OnceLock::new();
    TAGS.get_or_init(|| {
        include_str!("acervo_tags.txt")
            .lines()
            .filter_map(|l| {
                let (h, t) = l.trim().split_once(' ')?;
                let tag = Tag { known: t.contains('K'), rare: t.contains('R'), calm: t.contains('C') };
                Some((u64::from_str_radix(h, 16).ok()?, tag))
            })
            .collect()
    })
}

pub fn tag_of(t: &TrackInfo) -> Tag {
    let mut tag = tags().get(&track_key(&t.path)).copied().unwrap_or_default();
    tag.known |= t.is_hit;
    tag
}

/// Diario: quantas vezes cada musica foi ouvida e quando foi a ultima (relogio de escuta).
#[derive(Default)]
pub struct Heard {
    map: HashMap<u64, (u32, f64)>,
    file: Option<PathBuf>,
}

impl Heard {
    pub fn load(stations_dir: &Path) -> Self {
        let file = stations_dir.join(HEARD_FILE);
        let raw: HashMap<String, (u32, f64)> = std::fs::read_to_string(&file)
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default();
        let map = raw
            .into_iter()
            .filter_map(|(k, v)| Some((u64::from_str_radix(&k, 16).ok()?, v)))
            .filter(|(_, v)| v.1.is_finite())
            .collect();
        Self { map, file: Some(file) }
    }

    pub fn mark(&mut self, path: &Path, now: f64) {
        let e = self.map.entry(track_key(path)).or_insert((0, 0.0));
        e.0 = e.0.saturating_add(1);
        e.1 = now;
        if let Some(file) = &self.file {
            let out: std::collections::BTreeMap<String, (u32, f64)> =
                self.map.iter().map(|(k, v)| (format!("{k:016x}"), (v.0, v.1.round()))).collect();
            if let Ok(json) = serde_json::to_string(&out) {
                let _ = crate::stations::write_atomic(file, json);
            }
        }
    }

    /// Peso da musica na fila: quanto menor, mais cedo toca.
    fn load_of(&self, path: &Path, now: f64) -> u32 {
        match self.map.get(&track_key(path)) {
            None => 0,
            Some(&(n, last)) => n + u32::from(now - last < RECENT_SECS),
        }
    }
}

/// Poe o grupo em ordem: menos ouvidas primeiro e, entre iguais, artistas bem espalhados.
fn spread(tracks: &[TrackInfo], ids: &[usize], load: &[u32], rng: &mut u64) -> Vec<usize> {
    let mut levels: Vec<u32> = ids.iter().map(|&i| load[i]).collect();
    levels.sort_unstable();
    levels.dedup();
    let mut out = Vec::with_capacity(ids.len());
    for lv in levels {
        let group: Vec<usize> = ids.iter().copied().filter(|&i| load[i] == lv).collect();
        let sub: Vec<TrackInfo> = group
            .iter()
            .map(|&i| TrackInfo { is_hit: false, ..tracks[i].clone() })
            .collect();
        out.extend(build_smart_radio_order(&sub, rng, &[], &[]).into_iter().map(|k| group[k]));
    }
    out
}

/// Proxima da fila: entre as MENOS ouvidas, a que esta mais longe de repetir o artista. So passa na
/// frente delas uma mais ouvida quando a escolha seria repetir artista quase em seguida.
fn take(
    queue: &mut Vec<usize>,
    load: &[u32],
    artists: &[String],
    recent: &[String],
    recent_tracks: &[usize],
) -> usize {
    let window = queue.len().min(16);
    let least = load[queue[0]];
    let level = (0..window).take_while(|&k| load[queue[k]] == least).count().max(1);
    let search = |range: usize, gaps: std::ops::RangeInclusive<usize>| {
        gaps.rev().find_map(|gap| {
            let tail = &recent[recent.len().saturating_sub(gap)..];
            [true, false].into_iter().find_map(|strict| {
                (0..range).find(|&k| {
                    let id = queue[k];
                    !tail.contains(&artists[id]) && !(strict && recent_tracks.contains(&id))
                })
            })
        })
    };
    let k = search(level, 2..=ARTIST_GAP)
        .or_else(|| search(window, 1..=2))
        .unwrap_or(0);
    queue.remove(k)
}

/// Monta a fila de uma radio. Pode repetir conhecidas; toda descoberta e toda conhecida aparece ao
/// menos uma vez (as raras, uma vez a cada duas filas).
pub fn plan(
    tracks: &[TrackInfo],
    heard: &Heard,
    now: f64,
    rng: &mut u64,
    avoid_artists: &[String],
    avoid_tracks: &[usize],
) -> Vec<usize> {
    let real = tracks.iter().filter(|t| t.duration_secs >= 20.0).count();
    // Os sons de teste de 5 s que vem com o mod somem assim que a radio tem musica de verdade.
    let usable = |t: &TrackInfo| real < 5 || t.duration_secs <= 0.0 || t.duration_secs >= 20.0;
    let ids: Vec<usize> = (0..tracks.len()).filter(|&i| usable(&tracks[i])).collect();
    if ids.len() < 3 {
        return (0..tracks.len()).collect();
    }
    let tag: Vec<Tag> = tracks.iter().map(tag_of).collect();
    let mut load: Vec<u32> = tracks.iter().map(|t| heard.load_of(&t.path, now)).collect();
    let artists: Vec<String> =
        tracks.iter().enumerate().map(|(i, t)| primary_artist_key(&t.artist, i)).collect();

    let pick = |f: &dyn Fn(&Tag) -> bool| -> Vec<usize> { ids.iter().copied().filter(|&i| f(&tag[i])).collect() };
    let mut known = spread(tracks, &pick(&|t| t.known), &load, rng);
    let normal = spread(tracks, &pick(&|t| !t.known && !t.rare), &load, rng);
    let mut rare = spread(tracks, &pick(&|t| !t.known && t.rare), &load, rng);
    if !normal.is_empty() {
        rare.truncate(rare.len().div_ceil(2));
    }
    // Raras espalhadas por igual no meio das descobertas.
    let mut found = Vec::with_capacity(normal.len() + rare.len());
    let every = normal.len() as f32 / (rare.len() as f32 + 1.0);
    let mut rares = rare.into_iter();
    let mut due = every;
    for (k, id) in normal.into_iter().enumerate() {
        while k as f32 >= due {
            due += every.max(1.0);
            found.extend(rares.next());
        }
        found.push(id);
    }
    found.extend(rares);

    let (k, d) = (known.len(), found.len());
    let share = if d == 0 {
        1.0
    } else {
        let natural = k as f32 / (k + d) as f32;
        natural.max((k as f32 / KNOWN_MIN_GAP).min(KNOWN_MAX_SHARE))
    };
    let mut recent: Vec<String> = avoid_artists.to_vec();
    let mut order: Vec<usize> = Vec::with_capacity(tracks.len() * 2);
    let mut fresh_known = k;
    let mut credit = 1.0f32; // abre sempre com uma conhecida
    while !found.is_empty() || fresh_known > 0 {
        // A terceira musica e sempre descoberta: quem joga pouco por vez tambem ouve o acervo todo.
        let discover = order.len() == 2 && !found.is_empty();
        let want_known = !known.is_empty() && !discover && (found.is_empty() || credit >= 0.5);
        credit += share - if want_known { 1.0 } else { 0.0 };
        let id = if want_known {
            let id = take(&mut known, &load, &artists, &recent, avoid_tracks);
            fresh_known = fresh_known.saturating_sub(1);
            if !found.is_empty() {
                load[id] += 1;
                known.push(id);
            }
            id
        } else {
            take(&mut found, &load, &artists, &recent, avoid_tracks)
        };
        recent.push(artists[id].clone());
        order.push(id);
    }
    let _ = xorshift64(rng);
    order
}

/// Hora de musica calma: madrugada ou chuva.
pub fn calm_hour(hour: i32, raining: bool) -> bool {
    raining || (0..=5).contains(&hour) || hour >= 22
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tr(artist: &str, title: &str, hit: bool) -> TrackInfo {
        TrackInfo {
            path: PathBuf::from(format!("{artist} - {title}.ogg")),
            title: title.into(),
            artist: artist.into(),
            duration_secs: 200.0,
            is_hit: hit,
        }
    }

    /// Gera as etiquetas a partir da lista local de nomes (que nunca vai para o repositorio):
    /// `VW_NOMES=nomes.txt cargo test --lib gera_etiquetas -- --ignored`
    #[test]
    #[ignore]
    fn gera_etiquetas() {
        let raw = std::fs::read_to_string(std::env::var("VW_NOMES").expect("defina VW_NOMES")).unwrap();
        let mut out: Vec<String> = raw
            .lines()
            .filter_map(|l| l.split_once('\t'))
            .map(|(t, n)| format!("{:016x} {t}", track_key(Path::new(&format!("{n}.ogg")))))
            .collect();
        out.sort();
        out.dedup();
        std::fs::write("src/acervo_tags.txt", out.join("\n") + "\n").unwrap();
    }

    fn library(k: usize, d: usize) -> Vec<TrackInfo> {
        let mut v: Vec<TrackInfo> = (0..k).map(|i| tr(&format!("Famoso {}", i % 30), &format!("k{i}"), true)).collect();
        v.extend((0..d).map(|i| tr(&format!("Novo {}", i % 40), &format!("d{i}"), false)));
        v
    }

    #[test]
    fn conhecidas_espalhadas_e_todas_tocam() {
        for (k, d) in [(12, 67), (45, 34), (3, 60), (80, 10), (0, 50), (40, 0), (2, 1)] {
            let t = library(k, d);
            for seed in 1..=20u64 {
                let mut rng = seed * 7919;
                let o = plan(&t, &Heard::default(), 0.0, &mut rng, &[], &[]);
                let mut seen = vec![0; t.len()];
                o.iter().for_each(|&i| seen[i] += 1);
                assert!(seen.iter().all(|&n| n > 0), "{k}/{d}: ficou musica de fora");
                assert!(seen[k..].iter().all(|&n| n == 1), "{k}/{d}: descoberta repetida");
                if k > 0 {
                    assert!(o[0] < k, "abre com conhecida");
                }
                // Nunca mais que um punhado de desconhecidas seguidas, nem no fim da fila.
                if k >= 12 {
                    let mut run = 0;
                    for &i in &o {
                        run = if i >= k { run + 1 } else { 0 };
                        assert!(run <= 2, "{k}/{d}: {run} desconhecidas seguidas");
                    }
                }
                // Conhecida repetida so com distancia.
                let mut last: HashMap<usize, usize> = HashMap::new();
                for (p, &i) in o.iter().enumerate() {
                    if let Some(q) = last.insert(i, p) {
                        assert!(p - q >= 8, "{k}/{d}: conhecida voltou depois de {}", p - q);
                    }
                    if p > 0 && t.len() > 20 {
                        assert_ne!(t[i].artist, t[o[p - 1]].artist, "{k}/{d}: mesmo artista seguido");
                    }
                }
            }
        }
    }

    /// Sessoes curtas em dias diferentes: o acervo inteiro toca antes de alguem repetir demais.
    #[test]
    fn sessoes_curtas_cobrem_o_acervo() {
        let t = library(40, 60);
        let mut heard = Heard::default();
        let (mut now, mut rng, mut total) = (0.0, 99u64, 0);
        while heard.map.len() < t.len() {
            let o = plan(&t, &heard, now, &mut rng, &[], &[]);
            for &i in o.iter().take(8) {
                heard.mark(&t[i].path, now);
                now += 200.0;
                total += 1;
            }
            assert!(total < 260, "{} de {} em {total} musicas", heard.map.len(), t.len());
        }
        let worst = heard.map.values().map(|v| v.0).max().unwrap();
        assert!(worst <= 5, "uma musica tocou {worst} vezes antes de todas tocarem");
        println!("acervo de {} coberto em {total} musicas, a mais tocada saiu {worst}x", t.len());
    }

    #[test]
    fn som_de_teste_some_quando_ha_musica() {
        let mut t = library(5, 5);
        t.push(TrackInfo { duration_secs: 5.0, ..tr("", "demo", false) });
        let o = plan(&t, &Heard::default(), 0.0, &mut 5, &[], &[]);
        assert!(!o.contains(&10));
        let so_demo = vec![t[10].clone()];
        assert_eq!(plan(&so_demo, &Heard::default(), 0.0, &mut 5, &[], &[]), vec![0]);
    }

    #[test]
    fn diario_sobrevive_e_ignora_extensao() {
        let dir = std::env::temp_dir().join(format!("vw_ouvidas_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut h = Heard::load(&dir);
        h.mark(Path::new("a/Canção - Ação.mp3"), 10.0);
        let h2 = Heard::load(&dir);
        assert_eq!(h2.load_of(Path::new("b/cancao - acao.ogg"), 1e6), 1);
        assert_eq!(h2.load_of(Path::new("b/cancao - acao.ogg"), 20.0), 2);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Antigo contra novo no acervo real (`VW_ACERVO=acervo.tsv`, lista local).
    #[test]
    #[ignore]
    fn compara_no_acervo() {
        let raw = std::fs::read_to_string(std::env::var("VW_ACERVO").expect("defina VW_ACERVO")).unwrap();
        let mut st: std::collections::BTreeMap<String, Vec<TrackInfo>> = Default::default();
        for l in raw.lines() {
            let mut c = l.splitn(3, '\t');
            let (s, h, n) = (c.next().unwrap(), c.next().unwrap(), c.next().unwrap());
            let (a, t) = n.split_once(" - ").unwrap_or(("", n));
            st.entry(s.into()).or_default().push(TrackInfo { path: PathBuf::from(format!("{n}.ogg")), ..tr(a, t, h == "1") });
        }
        for (s, t) in &st {
            let run = |novo: bool| {
                let (mut heard, mut rng, mut now) = (Heard::default(), 77u64, 0.0);
                let mut unknown_run = 0;
                let (mut worst, mut known) = (0, 0);
                let (mut tail, mut n): (Vec<usize>, usize) = (vec![], 0);
                let mut full = 0;
                let mut sess = 0;
                while full == 0 && n < 20000 {
                    let art: Vec<String> = tail.iter().map(|&i| primary_artist_key(&t[i].artist, i)).collect();
                    let o = if novo { plan(t, &heard, now, &mut rng, &art, &tail) } else { build_smart_radio_order(t, &mut rng, &art, &tail) };
                    // sessoes alternando 6 e 20 musicas nesta radio
                    for &i in o.iter().take(if { sess += 1; sess % 2 == 0 } { 6 } else { 20 }) {
                        heard.mark(&t[i].path, now);
                        now += 200.0;
                        n += 1;
                        if tag_of(&t[i]).known { unknown_run = 0; known += 1 } else { unknown_run += 1 }
                        worst = worst.max(unknown_run);
                        tail.push(i);
                        if tail.len() > 8 { tail.remove(0); }
                        if full == 0 && heard.map.len() >= t.len() { full = n; }
                    }
                }
                (full, heard.map.values().map(|v| v.0).max().unwrap(), worst, 100 * known / n)
            };
            let (a, b) = (run(false), run(true));
            println!("{s:24} {:3} | ANTES tudo em {:5} musicas, repete {:3}x, {:2} desconhecidas seguidas, {:3}% conhecidas | AGORA {:4}, {:2}x, {:2}, {:3}%", t.len(), a.0, a.1, a.2, a.3, b.0, b.1, b.2, b.3);
        }
    }
}

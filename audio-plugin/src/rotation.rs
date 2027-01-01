//! Rodizio das musicas: conhecidas o tempo todo, descobertas no meio, e o acervo inteiro tocando ao
//! longo dos dias.
//!
//! O diario (`.vicewaves_ouvidas.json`) guarda o que ja foi ouvido de verdade, entre uma abertura do
//! jogo e outra. A fila anda em voltas:
//!   * primeiro TODAS as que nunca tocaram, sem repetir nenhuma antes disso;
//!   * depois as que estao ha mais tempo sem tocar (em faixas, cada uma embaralhada), entao toda
//!     volta passa de novo pela radio inteira e a recem-ouvida vai para o fim;
//!   * dentro da volta, as conhecidas saem espalhadas por igual entre as descobertas.
//! Hora, chuva e clima so trocam a ordem entre musicas da mesma volta (`apply_mood_to_queue`).
use crate::player::{build_smart_radio_order, fold_query_text, primary_artist_key, xorshift64};
use crate::stations::TrackInfo;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

/// As ja ouvidas se dividem em tantas faixas, da mais antiga para a mais recente.
const AGE_BANDS: usize = 8;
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

    /// Ja foi ouvida alguma vez?
    pub fn has(&self, path: &Path) -> bool {
        self.map.contains_key(&track_key(path))
    }

    /// Volta de cada musica: 0 = nunca ouvida; 1..=AGE_BANDS = ouvida, da mais antiga a mais recente.
    fn bands(&self, tracks: &[TrackInfo]) -> Vec<u32> {
        let last: Vec<Option<f64>> =
            tracks.iter().map(|t| self.map.get(&track_key(&t.path)).map(|v| v.1)).collect();
        let mut old: Vec<usize> = (0..tracks.len()).filter(|&i| last[i].is_some()).collect();
        old.sort_by(|&a, &b| last[a].partial_cmp(&last[b]).unwrap_or(std::cmp::Ordering::Equal));
        let mut out = vec![0; tracks.len()];
        for (rank, &i) in old.iter().enumerate() {
            out[i] = 1 + (rank * AGE_BANDS / old.len()) as u32;
        }
        out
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

/// Monta a fila de uma radio: cada musica aparece exatamente uma vez, as nunca ouvidas antes.
pub fn plan(
    tracks: &[TrackInfo],
    heard: &Heard,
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
    let band = heard.bands(tracks);
    let artists: Vec<String> =
        tracks.iter().enumerate().map(|(i, t)| primary_artist_key(&t.artist, i)).collect();
    let (known, found): (Vec<usize>, Vec<usize>) = ids.iter().copied().partition(|&i| tag_of(&tracks[i]).known);
    let mut known = spread(tracks, &known, &band, rng);
    let mut found = spread(tracks, &found, &band, rng);

    let mut recent: Vec<String> = avoid_artists.to_vec();
    let mut order: Vec<usize> = Vec::with_capacity(ids.len());
    let mut credit = 1.0f32; // abre com uma conhecida, se ainda houver alguma nesta volta
    while !(known.is_empty() && found.is_empty()) {
        let first = |q: &[usize]| q.first().map_or(u32::MAX, |&i| band[i]);
        let lap = first(&known).min(first(&found));
        let left = |q: &[usize]| q.iter().take_while(|&&i| band[i] == lap).count();
        let (k, d) = (left(&known), left(&found));
        let want_known = d == 0 || (k > 0 && credit >= 0.5);
        if k > 0 && d > 0 {
            credit += k as f32 / (k + d) as f32 - if want_known { 1.0 } else { 0.0 };
        }
        let queue = if want_known { &mut known } else { &mut found };
        let id = take(queue, &band, &artists, &recent, avoid_tracks);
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
    fn cada_musica_uma_vez_e_conhecidas_espalhadas() {
        for (k, d) in [(12, 67), (45, 34), (3, 60), (80, 10), (0, 50), (40, 0), (2, 1)] {
            let t = library(k, d);
            for seed in 1..=20u64 {
                let mut rng = seed * 7919;
                let o = plan(&t, &Heard::default(), &mut rng, &[], &[]);
                let mut seen = vec![0; t.len()];
                o.iter().for_each(|&i| seen[i] += 1);
                assert!(seen.iter().all(|&n| n == 1), "{k}/{d}: falta ou repete musica");
                if k > 0 {
                    assert!(o[0] < k, "abre com conhecida");
                }
                // As conhecidas nao se juntam: o vao entre elas fica perto do natural.
                if k >= 12 && d > 0 {
                    let mut run = 0;
                    for &i in &o {
                        run = if i >= k { run + 1 } else { 0 };
                        assert!(run <= d / k + 2, "{k}/{d}: {run} descobertas seguidas");
                    }
                }
                if t.len() > 20 {
                    for w in o.windows(2) {
                        assert_ne!(t[w[0]].artist, t[w[1]].artist, "{k}/{d}: mesmo artista seguido");
                    }
                }
            }
        }
    }

    /// Sessoes curtas, em dias diferentes: a radio inteira toca antes de qualquer repeticao, volta
    /// depois de volta, e o que acabou de tocar demora a voltar.
    #[test]
    fn sessoes_curtas_passam_por_todas_sem_repetir() {
        for (k, d, each) in [(40, 60, 8), (15, 86, 10), (14, 44, 3), (12, 24, 1)] {
            let t = library(k, d);
            let n = t.len();
            let mut heard = Heard::default();
            let (mut rng, mut played) = (99u64, Vec::new());
            while played.len() < n * 4 {
                for &i in plan(&t, &heard, &mut rng, &[], &[]).iter().take(each) {
                    heard.mark(&t[i].path, played.len() as f64 * 200.0);
                    played.push(i);
                }
            }
            let first: std::collections::HashSet<usize> = played[..n].iter().copied().collect();
            assert!(first.len() + 2 >= n, "{k}/{d}: so {} de {n} na primeira volta", first.len());
            let mut last: HashMap<usize, usize> = HashMap::new();
            for (p, &i) in played.iter().enumerate() {
                if let Some(q) = last.insert(i, p) {
                    assert!(p - q >= n / 3, "{k}/{d}: voltou depois de {} musicas", p - q);
                }
            }
            for i in 0..n {
                assert!(played.len() - last[&i] <= n * 3, "{k}/{d}: musica esquecida");
            }
        }
    }

    /// Musica nova na pasta fura a fila uma vez so; nao monopoliza a radio.
    #[test]
    fn musica_nova_toca_logo_e_uma_vez() {
        let mut t = library(10, 30);
        let mut heard = Heard::default();
        for n in 0..5 {
            for (i, x) in t.iter().enumerate() {
                heard.mark(&x.path, f64::from(n * 100) + i as f64);
            }
        }
        t.push(tr("Recem", "chegada", false));
        assert_eq!(plan(&t, &heard, &mut 7, &[], &[])[0], 40);
        heard.mark(&t[40].path, 9999.0);
        let o = plan(&t, &heard, &mut 7, &[], &[]);
        assert!(o.iter().position(|&i| i == 40).unwrap() >= 15);
    }

    #[test]
    fn som_de_teste_some_quando_ha_musica() {
        let mut t = library(5, 5);
        t.push(TrackInfo { duration_secs: 5.0, ..tr("", "demo", false) });
        let o = plan(&t, &Heard::default(), &mut 5, &[], &[]);
        assert!(!o.contains(&10));
        let so_demo = vec![t[10].clone()];
        assert_eq!(plan(&so_demo, &Heard::default(), &mut 5, &[], &[]), vec![0]);
    }

    #[test]
    fn diario_sobrevive_e_ignora_extensao() {
        let dir = std::env::temp_dir().join(format!("vw_ouvidas_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut h = Heard::load(&dir);
        h.mark(Path::new("a/Canção - Ação.mp3"), 10.0);
        let h2 = Heard::load(&dir);
        assert!(h2.has(Path::new("b/cancao - acao.ogg")));
        assert!(!h2.has(Path::new("b/outra.ogg")));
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
                    let o = if novo { plan(t, &heard, &mut rng, &art, &tail) } else { build_smart_radio_order(t, &mut rng, &art, &tail) };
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

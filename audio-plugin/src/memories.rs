//! A musica daquela noite.
//!
//! O mod guarda qual musica tocava num momento forte (o temporal que caiu de noite, a fuga que deu
//! certo, a madrugada na estrada). Dias depois, quando a mesma situacao se repete na mesma radio, ela
//! volta a tocar. Sem aviso: quem viveu, lembra.
//!
//! Regras para nunca virar defeito nem enjoo:
//!   * nada aqui para, corta ou troca o que esta tocando: so escolhe qual e a PROXIMA da fila, na
//!     radio em que o jogador ja esta;
//!   * uma lembranca so volta depois de `MIN_AGE`, e ha no maximo uma volta a cada `RECALL_GAP`;
//!   * so vira lembranca uma musica ouvida de verdade durante o momento, no maximo uma por `MARK_GAP`;
//!   * arquivo estragado, relogio que andou para tras ou musica apagada: ignora e segue.
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

const FILE: &str = ".vicewaves_lembrancas.json";
const HOUR: f64 = 3600.0;
/// Uma lembranca precisa envelhecer: no minimo 20 horas de verdade.
const MIN_AGE: f64 = 20.0 * HOUR;
/// Entre uma volta e outra, de qualquer lembranca.
const RECALL_GAP: f64 = 2.0 * HOUR;
/// A mesma lembranca descansa 4 dias.
const SAME_GAP: f64 = 96.0 * HOUR;
/// Entre guardar uma e outra.
const MARK_GAP: f64 = 0.75 * HOUR;
const MAX_KEPT: usize = 24;
/// Pedido que ninguem usou (o jogador trocou de radio, por exemplo) vence.
const NEXT_EXPIRES: f64 = 900.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Moment {
    /// O temporal que chegou de noite.
    Storm,
    /// Escapou da policia.
    Chase,
    /// Dirigindo sem parar de madrugada.
    Dawn,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct Memory {
    moment: Moment,
    station: String,
    /// So o numero da musica (`rotation::track_key`), nunca o nome.
    key: String,
    made_at: f64,
    #[serde(default)]
    last_recall: f64,
}

#[derive(Default, Serialize, Deserialize)]
struct Diary {
    #[serde(default)]
    memories: Vec<Memory>,
    #[serde(default)]
    last_mark: f64,
    #[serde(default)]
    last_recall: f64,
}

/// O que o jogo mostra agora.
#[derive(Debug, Clone, Copy, Default)]
pub struct Scene {
    pub hour: i32,
    pub raining: bool,
    pub wanted: i32,
    pub driving: bool,
    pub speed_kmh: f32,
}

/// Percebe os momentos. Cada um dispara uma vez por acontecimento.
#[derive(Default)]
struct Watch {
    dry_secs: f64,
    rain_secs: f64,
    storm_done: bool,
    hunted_secs: f64,
    clear_secs: f64,
    drive_secs: f64,
    stopped_secs: f64,
    dawn_done: bool,
}

fn is_night(hour: i32) -> bool {
    hour >= 19 || (0..=5).contains(&hour)
}

impl Watch {
    fn step(&mut self, s: &Scene, dt: f64) -> Option<Moment> {
        let mut hit = None;
        // Temporal: estava seco ha 5 minutos, comecou a chover de noite e a chuva firmou.
        if s.raining {
            self.rain_secs += dt;
            if !self.storm_done && self.rain_secs >= 25.0 {
                self.storm_done = true;
                if self.dry_secs >= 300.0 && is_night(s.hour) {
                    hit = Some(Moment::Storm);
                }
                self.dry_secs = 0.0;
            }
        } else {
            self.dry_secs += dt;
            if self.dry_secs >= 60.0 {
                self.rain_secs = 0.0;
                self.storm_done = false;
            }
        }
        // Fuga: 3 estrelas ou mais por 40 s e depois 6 s limpo.
        if s.wanted >= 3 {
            self.hunted_secs += dt;
            self.clear_secs = 0.0;
        } else if s.wanted == 0 && self.hunted_secs > 0.0 {
            self.clear_secs += dt;
            if self.clear_secs >= 6.0 {
                if self.hunted_secs >= 40.0 {
                    hit = hit.or(Some(Moment::Chase));
                }
                self.hunted_secs = 0.0;
                self.clear_secs = 0.0;
            }
        }
        // Madrugada na estrada: 4 minutos dirigindo entre 2h e 5h, com paradas curtas no maximo.
        if (2..=4).contains(&s.hour) {
            if s.driving && s.speed_kmh >= 30.0 {
                self.drive_secs += dt;
                self.stopped_secs = 0.0;
            } else {
                self.stopped_secs += dt;
                if self.stopped_secs >= 30.0 {
                    self.drive_secs = 0.0;
                }
            }
            if !self.dawn_done && self.drive_secs >= 240.0 {
                self.dawn_done = true;
                hit = hit.or(Some(Moment::Dawn));
            }
        } else {
            self.drive_secs = 0.0;
            self.stopped_secs = 0.0;
            self.dawn_done = false;
        }
        hit
    }
}

#[derive(Default)]
pub struct Memories {
    diary: Diary,
    watch: Watch,
    file: Option<PathBuf>,
    /// (radio, musica, hora em que foi pedida)
    next: Option<(String, u64, f64)>,
}

/// O que esta no ar, para guardar ou para nao repetir.
pub struct OnAir<'a> {
    pub station: &'a str,
    pub key: u64,
    /// Ha quantos segundos toca de verdade.
    pub heard_secs: f64,
}

impl Memories {
    pub fn load(stations_dir: &Path) -> Self {
        let file = stations_dir.join(FILE);
        let mut diary: Diary = std::fs::read_to_string(&file)
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default();
        diary.memories.retain(|m| m.made_at.is_finite() && u64::from_str_radix(&m.key, 16).is_ok());
        Self { diary, file: Some(file), ..Self::default() }
    }

    fn save(&self) {
        if let Some(file) = &self.file {
            if let Ok(json) = serde_json::to_string(&self.diary) {
                let _ = crate::stations::write_atomic(file, json);
            }
        }
    }

    /// Chamado o tempo todo. `on_air` vazio: vinheta, podcast, radio ao vivo ou nada tocando.
    /// `now` e a hora do relogio do PC, em segundos.
    pub fn step(&mut self, scene: &Scene, on_air: Option<OnAir>, dt: f64, now: f64) -> Option<Moment> {
        let moment = self.watch.step(scene, dt.clamp(0.0, 1.0))?;
        let air = on_air?;
        self.heal_clock(now);
        if self.recall(moment, &air, now) {
            return Some(moment);
        }
        self.mark(moment, &air, now);
        None
    }

    /// O relogio do PC andou para tras: sem isto uma data "no futuro" travaria tudo por meses.
    fn heal_clock(&mut self, now: f64) {
        self.diary.last_mark = self.diary.last_mark.min(now);
        self.diary.last_recall = self.diary.last_recall.min(now);
        for m in &mut self.diary.memories {
            m.made_at = m.made_at.min(now);
            m.last_recall = m.last_recall.min(now);
        }
    }

    fn recall(&mut self, moment: Moment, air: &OnAir, now: f64) -> bool {
        if now - self.diary.last_recall < RECALL_GAP {
            return false;
        }
        // A mais antiga primeiro: e a que o jogador menos espera.
        let found = self
            .diary
            .memories
            .iter_mut()
            .filter(|m| m.moment == moment && m.station == air.station)
            .filter(|m| now - m.made_at >= MIN_AGE && now - m.last_recall >= SAME_GAP)
            .filter_map(|m| Some((u64::from_str_radix(&m.key, 16).ok()?, m)))
            .filter(|(key, _)| *key != air.key)
            .min_by(|a, b| (a.1.last_recall, a.1.made_at).partial_cmp(&(b.1.last_recall, b.1.made_at)).unwrap());
        let Some((key, _)) = found else {
            return false;
        };
        self.next = Some((air.station.to_string(), key, now));
        true
    }

    fn mark(&mut self, moment: Moment, air: &OnAir, now: f64) {
        if air.heard_secs < 20.0 || now - self.diary.last_mark < MARK_GAP {
            return;
        }
        let key = format!("{:016x}", air.key);
        // A mesma musica marca um momento so: duas lembrancas iguais viram repeticao.
        if self.diary.memories.iter().any(|m| m.key == key) {
            return;
        }
        if self.diary.memories.len() >= MAX_KEPT {
            self.diary.memories.remove(0);
        }
        self.diary.memories.push(Memory {
            moment,
            station: air.station.to_string(),
            key,
            made_at: now,
            last_recall: 0.0,
        });
        self.diary.last_mark = now;
        self.save();
    }

    /// Na troca natural de musica: a lembranca que deve entrar agora, se for desta radio.
    /// Entrega uma vez so, e so entao conta como tocada.
    pub fn take_next(&mut self, station: &str, now: f64, exists: impl Fn(u64) -> bool) -> Option<u64> {
        let (st, key, asked) = self.next.as_ref()?;
        let expired = !(0.0..NEXT_EXPIRES).contains(&(now - asked));
        if expired {
            self.next = None;
            return None;
        }
        if st != station {
            return None;
        }
        let key = *key;
        self.next = None;
        let hex = format!("{key:016x}");
        if !exists(key) {
            // A musica saiu da pasta: esquece.
            self.diary.memories.retain(|m| m.key != hex);
            self.save();
            return None;
        }
        for m in self.diary.memories.iter_mut().filter(|m| m.key == hex) {
            m.last_recall = now;
        }
        self.diary.last_recall = now;
        self.save();
        Some(key)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DAY: f64 = 86_400.0;

    fn air(station: &str, key: u64) -> Option<OnAir<'_>> {
        Some(OnAir { station, key, heard_secs: 60.0 })
    }
    fn dry(hour: i32) -> Scene {
        Scene { hour, driving: true, speed_kmh: 80.0, ..Scene::default() }
    }
    /// Uma noite: 6 minutos secos e depois chuva por 2 minutos, com `key` no ar.
    fn storm_night(m: &mut Memories, st: &str, key: u64, t: &mut f64) -> Option<Moment> {
        let mut out = None;
        for i in 0..4800 {
            let s = Scene { raining: i >= 3600, ..dry(21) };
            *t += 0.1;
            out = out.or(m.step(&s, air(st, key), 0.1, *t));
        }
        out
    }

    #[test]
    fn a_musica_da_chuva_volta_dias_depois_na_mesma_radio() {
        let mut m = Memories::default();
        let mut t = 1000.0 * DAY;
        assert_eq!(storm_night(&mut m, "a", 7, &mut t), None);
        assert_eq!(m.diary.memories.len(), 1);
        // Uma hora depois, outra chuva: cedo demais.
        t += HOUR;
        assert_eq!(storm_night(&mut m, "a", 8, &mut t), None);
        assert!(m.take_next("a", t, |_| true).is_none());
        // Dois dias depois, em outra radio: nada.
        t += 2.0 * DAY;
        assert_eq!(storm_night(&mut m, "b", 9, &mut t), None);
        // Na mesma radio: volta, uma vez so.
        t += HOUR;
        assert_eq!(storm_night(&mut m, "a", 10, &mut t), Some(Moment::Storm));
        assert_eq!(m.take_next("b", t, |_| true), None, "outra radio nao rouba");
        assert_eq!(m.take_next("a", t, |_| true), Some(7));
        assert_eq!(m.take_next("a", t, |_| true), None);
        // No dia seguinte a mesma lembranca descansa.
        t += DAY;
        let _ = storm_night(&mut m, "a", 11, &mut t);
        assert_ne!(m.take_next("a", t, |_| true), Some(7));
    }

    #[test]
    fn momentos_fracos_nao_contam() {
        let mut m = Memories::default();
        let mut t = 5000.0 * DAY;
        // Chuva de dia, garoa de 10 s, fuga curta, volta curta de madrugada.
        for i in 0..20_000 {
            let raining = (6000..6100).contains(&i);
            let wanted = if (9000..9200).contains(&i) { 4 } else { 0 };
            let hour = if (12_000..14_000).contains(&i) { 3 } else { 13 };
            t += 0.1;
            assert_eq!(m.step(&Scene { raining, wanted, ..dry(hour) }, air("a", 1), 0.1, t), None);
        }
        assert!(m.diary.memories.is_empty());
        // Vinheta, podcast ou radio ao vivo no ar: nao guarda.
        for i in 0..5000 {
            t += 0.1;
            let _ = m.step(&Scene { raining: i > 3600, ..dry(22) }, None, 0.1, t);
        }
        assert!(m.diary.memories.is_empty());
    }

    #[test]
    fn fuga_e_madrugada() {
        let mut m = Memories::default();
        let mut t = 100.0 * DAY;
        for i in 0..900 {
            t += 0.1;
            let wanted = if i < 600 { 3 } else { 0 };
            let _ = m.step(&Scene { wanted, ..dry(15) }, air("a", 1), 0.1, t);
        }
        assert_eq!(m.diary.memories.len(), 1);
        assert_eq!(m.diary.memories[0].moment, Moment::Chase);
        t += HOUR;
        for i in 0..3000 {
            t += 0.1;
            // Semaforo de 10 s no meio nao zera.
            let speed_kmh = if (1000..1100).contains(&i) { 0.0 } else { 90.0 };
            let _ = m.step(&Scene { speed_kmh, ..dry(3) }, air("a", 2), 0.1, t);
        }
        assert_eq!(m.diary.memories.len(), 2);
        assert_eq!(m.diary.memories[1].moment, Moment::Dawn);
    }

    /// Um ano jogando todo dia: nunca enjoa.
    #[test]
    fn um_ano_sem_enjoar() {
        let mut m = Memories::default();
        let mut t = 2000.0 * DAY;
        let (mut key, mut rng) = (0u64, 42u64);
        let mut plays: Vec<(u64, f64)> = vec![];
        for day in 0..365 {
            let start = t;
            for _ in 0..3 {
                key += 1;
                rng = rng.wrapping_mul(6364136223846793005).wrapping_add(1);
                let st = ["a", "b", "c"][(rng >> 40) as usize % 3];
                let _ = storm_night(&mut m, st, key, &mut t);
                if let Some(k) = m.take_next(st, t, |_| true) {
                    plays.push((k, t));
                }
                t += 1200.0;
            }
            t = start + DAY;
            assert!(m.diary.memories.len() <= MAX_KEPT, "dia {day}");
        }
        assert!(plays.len() > 60, "quase nunca volta: {}", plays.len());
        for w in plays.windows(2) {
            assert!(w[1].1 - w[0].1 >= RECALL_GAP);
        }
        for (i, a) in plays.iter().enumerate() {
            for b in &plays[i + 1..] {
                assert!(a.0 != b.0 || b.1 - a.1 >= SAME_GAP, "a mesma voltou cedo");
            }
        }
    }

    #[test]
    fn arquivo_ruim_relogio_torto_e_musica_apagada() {
        let dir = std::env::temp_dir().join(format!("vw_lembr_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join(FILE), "{ isto nao e json").unwrap();
        let mut m = Memories::load(&dir);
        let mut t = 3000.0 * DAY;
        let _ = storm_night(&mut m, "a", 7, &mut t);
        // Fecha e abre o jogo.
        let mut m = Memories::load(&dir);
        assert_eq!(m.diary.memories.len(), 1);
        // O relogio do PC voltou um ano: nao pode travar para sempre.
        t -= 365.0 * DAY;
        let _ = storm_night(&mut m, "a", 8, &mut t);
        t += 2.0 * DAY;
        assert_eq!(storm_night(&mut m, "a", 9, &mut t), Some(Moment::Storm));
        // A musica foi apagada da pasta.
        assert_eq!(m.take_next("a", t, |_| false), None);
        assert!(Memories::load(&dir).diary.memories.iter().all(|x| x.key != format!("{:016x}", 7)));
        // Pedido esquecido vence.
        t += 5.0 * DAY;
        if storm_night(&mut m, "a", 11, &mut t).is_some() {
            assert_eq!(m.take_next("a", t + NEXT_EXPIRES + 1.0, |_| true), None);
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}

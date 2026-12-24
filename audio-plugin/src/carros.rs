//! Radio dos carros ouvido de fora, pelo sistema do proprio jogo.
//!
//! No jogo o carro tem uma fonte de radio so dele (tabela `0x061D94A0`), separada das caixas de som.
//! Ela guarda o veiculo (`+0x3E8`), se o radio esta ligado (`+0x3D7`), o quanto o carro esta aberto
//! (`+0x39C`, de 0 a 1, vindo de portas, vidros e capota) e um bloco de ajustes (`+0x1C8`) com um
//! valor para "fechado" e outro para "aberto". `0x051729D0` mistura os dois; aqui a conta e a mesma.
//! A leitura nao muda nada no jogo; so o volume do radio dos outros desce um pouco (`street_cut_db`). Detalhes em `docs/RAGE_AUDIO_1021_RESEARCH.md`.

use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Mutex, TryLockError};
use std::time::{Duration, Instant};

pub const VT_RVA_VEHICLE: usize = 0x061D_94A0;

/// O radio original no carro dos outros sai este tanto mais baixo. So o volume: os filtros do jogo
/// ficam iguais, entao o grave continua batendo na mesma proporcao.
pub const STREET_CUT_DB: f32 = -4.0;
/// A fonte do carro do jogador (os 32 bits que vao para o script); 0 = ainda nao se sabe.
static OWN_CAR: AtomicU32 = AtomicU32::new(0);

/// O script diz qual dos carros da lista e o do jogador.
pub fn set_own(key: &str) {
    OWN_CAR.store(u32::from_str_radix(key, 16).unwrap_or(0), Ordering::Relaxed);
}

/// Quanto baixar o radio original desta fonte: o carro do jogador nunca muda.
pub fn street_cut_db(vt_rva: usize, emitter: usize) -> f32 {
    if vt_rva == VT_RVA_VEHICLE && emitter as u32 != OWN_CAR.load(Ordering::Relaxed) {
        STREET_CUT_DB
    } else {
        0.0
    }
}

/// Alem disto a curva do jogo ja passou de -45 dB.
const REACH: f32 = 70.0;
const MAX_CARS: usize = 48;
const MAX_SENT: usize = 8;
const EXPIRE: Duration = Duration::from_millis(600);
const EARS_EXPIRE: Duration = Duration::from_secs(4);
const SEND_EVERY: Duration = Duration::from_millis(100);

/// Um filtro pronto: 0 Hz = desligado.
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct Shape {
    pub db: f32,
    pub lpf: u32,
    pub lpf_q: f32,
    pub hpf: u32,
    pub hpf_q: f32,
    pub eq0: (u32, f32, f32),
    pub eq1: (u32, f32, f32),
}

#[derive(Copy, Clone, Debug)]
struct Car {
    id: usize,
    at: Instant,
    pos: [f32; 3],
    station: u32,
    on: bool,
    open: f32,
    scale: f32,
    shape: Shape,
}

struct Tracker {
    cars: Vec<Car>,
    ears: Option<([f32; 3], Instant)>,
    sent_at: Option<Instant>,
    had: bool,
}

static TRACKER: Mutex<Tracker> = Mutex::new(Tracker { cars: Vec::new(), ears: None, sent_at: None, had: false });
/// Quantos carros a fonte do jogo ja mostrou (para o registro dizer se a leitura funciona).
static SEEN: AtomicU32 = AtomicU32::new(0);

fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

/// Frequencia entre "fechado" e "aberto", na escala de oitavas do jogo.
/// `log2(f / 20000) / 11,5134 + 1` misturado reto e desfeito no fim; 0 Hz = filtro desligado.
fn lerp_hz(a: f32, b: f32, t: f32) -> u32 {
    let norm = |f: f32| if f > 0.0 { (f / 20_000.0).log2() / 11.5134 + 1.0 } else { 0.0 };
    let n = lerp(norm(a), norm(b), t);
    if n > 0.0 {
        ((n * 11.5134 - 11.5134).exp2() * 20_000.0) as u32
    } else {
        0
    }
}

/// A mesma mistura de `0x051729D0`. `s` sao os 28 numeros do bloco a partir de `+0x30`.
/// `None` se algum numero nao faz sentido (jogo atualizado, bloco errado).
pub fn shape_of(s: &[f32; 28], open: f32) -> Option<Shape> {
    let t = if open.is_finite() { open.clamp(0.0, 1.0) } else { return None };
    let sane = s.iter().all(|v| v.is_finite() && v.abs() <= 24_000.0)
        && s[0].abs() <= 100.0
        && s[1].abs() <= 100.0
        && [4, 5, 8, 9, 14, 15, 20, 21].iter().all(|&i| s[i] >= 0.0);
    if !sane {
        return None;
    }
    let q = |v: f32| if v > 0.0 { v.clamp(0.07, 10.0) } else { 0.707 };
    let band = |hz: u32, db: f32, w: f32| {
        if (30..=18_000).contains(&hz) && db.abs() >= 0.25 { (hz, db.clamp(-18.0, 12.0), w.clamp(0.25, 10.0)) } else { (0, 0.0, 1.0) }
    };
    let lpf = lerp_hz(s[4], s[5], t);
    Some(Shape {
        db: lerp(s[0], s[1], t).clamp(-100.0, 24.0),
        lpf: if lpf >= 19_500 { 0 } else { lpf.max(100) },
        lpf_q: q(lerp(s[6], s[7], t)),
        hpf: lerp_hz(s[20], s[21], t),
        hpf_q: q(lerp(s[22], s[23], t)),
        eq0: band(lerp_hz(s[8], s[9], t), lerp(s[10], s[11], t), lerp(s[12], s[13], t)),
        eq1: band(lerp_hz(s[14], s[15], t), lerp(s[16], s[17], t), lerp(s[18], s[19], t)),
    })
}

/// O jogo guarda a posicao em pedacos: x, y e z perto do zero e, nos ultimos 4 bytes, o quadrado do
/// mapa (dois numeros de 16 bits, 32 m cada). `0x04DC3790` faz esta mesma conta.
pub fn world_pos(p: [f32; 3], cell: [i16; 2]) -> [f32; 3] {
    [p[0] + f32::from(cell[0]) * 32.0, p[1] + f32::from(cell[1]) * 32.0, p[2]]
}

/// Por que um carro nao entrou na lista: sem veiculo, posicao ruim, sem ouvinte, longe, ajuste estranho.
static SKIPPED: [AtomicU32; 5] = [const { AtomicU32::new(0) }; 5];

fn skip(why: usize) {
    SKIPPED[why].fetch_add(1, Ordering::Relaxed);
}

/// Resumo para o registro, no maximo um a cada cinco minutos (o primeiro depois de um minuto).
pub fn health_line() -> Option<String> {
    static NEXT: Mutex<Option<Instant>> = Mutex::new(None);
    let mut next = NEXT.lock().unwrap_or_else(|p| p.into_inner());
    let now = Instant::now();
    let due = *next.get_or_insert(now + Duration::from_secs(60));
    if now < due {
        return None;
    }
    *next = Some(now + Duration::from_secs(300));
    let n: Vec<String> = SKIPPED.iter().map(|c| c.load(Ordering::Relaxed).to_string()).collect();
    Some(format!(
        "ViceWaves carros (resumo): lidos={} sem_veiculo={} posicao={} sem_ouvinte={} longe={} ajuste={}",
        SEEN.load(Ordering::Relaxed), n[0], n[1], n[2], n[3], n[4]
    ))
}

/// Le a fonte de radio de um carro logo depois de o jogo atualiza-la (mesma thread).
/// `voice_db` e o volume que o jogo pediu para a voz de fora (ja com o giro do motor);
/// `sound` e o objeto de som, de onde sai a escala de alcance.
///
/// # Safety
/// `emitter` precisa ser uma fonte viva com a tabela `VT_RVA_VEHICLE`.
pub unsafe fn observe(emitter: usize, station: u32, voice_db: Option<f32>, sound: usize) {
    let veh = *((emitter + 0x3E8) as *const usize);
    if veh < 0x1_0000 || veh & 7 != 0 {
        skip(0);
        return;
    }
    let pos = world_pos(*((veh + 0x70) as *const [f32; 3]), *((veh + 0x7C) as *const [i16; 2]));
    if !pos.iter().all(|v| v.is_finite()) || pos.iter().map(|v| v * v).sum::<f32>() <= 1.0 {
        skip(1);
        return;
    }
    let mut t = match TRACKER.try_lock() {
        Ok(t) => t,
        Err(TryLockError::Poisoned(p)) => p.into_inner(),
        Err(TryLockError::WouldBlock) => return,
    };
    let now = Instant::now();
    let Some((ears, _)) = t.ears.filter(|e| now.saturating_duration_since(e.1) <= EARS_EXPIRE) else {
        skip(2);
        return;
    };
    if dist2(&pos, &ears) > REACH * REACH {
        skip(3);
        return;
    }
    let open = *((emitter + 0x39C) as *const f32);
    let settings = *((emitter + 0x1C8) as *const usize);
    let shape = if settings >= 0x1_0000 { shape_of(&*((settings + 0x30) as *const [f32; 28]), open) } else { None };
    let Some(mut shape) = shape else {
        skip(4);
        return;
    };
    // Quanto da voz e "de fora" (o jogo cruza com a de dentro ao entrar e sair do carro).
    let weight = *((emitter + 0x3CC) as *const f32);
    if weight.is_finite() && weight > 1e-4 {
        if let Some(db) = voice_db.filter(|v| v.is_finite() && v.abs() <= 100.0) {
            shape.db = db;
        }
        shape.db += 20.0 * weight.min(4.0).log10();
    }
    let scale = if sound >= 0x1_0000 { crate::native_meta::f16_to_f32(*((sound + 0x6C) as *const u16)) } else { 1.0 };
    let car = Car {
        id: emitter,
        at: now,
        pos,
        station,
        on: *((emitter + 0x3D7) as *const u8) == 1,
        open: open.clamp(0.0, 1.0),
        scale: if scale.is_finite() && (0.05..=20.0).contains(&scale) { scale } else { 1.0 },
        shape,
    };
    SEEN.fetch_add(1, Ordering::Relaxed);
    t.put(car, now);
}

fn dist2(a: &[f32; 3], b: &[f32; 3]) -> f32 {
    (0..3).map(|i| (a[i] - b[i]) * (a[i] - b[i])).sum()
}

impl Tracker {
    fn put(&mut self, car: Car, now: Instant) {
        if let Some(c) = self.cars.iter_mut().find(|c| c.id == car.id) {
            *c = car;
            return;
        }
        if self.cars.len() >= MAX_CARS {
            self.cars.retain(|c| now.saturating_duration_since(c.at) <= EXPIRE);
        }
        if self.cars.len() < MAX_CARS {
            self.cars.push(car);
        }
    }

    /// Os carros mais perto (os de radio ligado na frente), no formato que o script le.
    fn line(&mut self, now: Instant) -> Option<String> {
        if self.sent_at.is_some_and(|s| now.saturating_duration_since(s) < SEND_EVERY) {
            return None;
        }
        self.cars.retain(|c| now.saturating_duration_since(c.at) <= EXPIRE);
        let ears = self.ears.map(|e| e.0).unwrap_or_default();
        if self.cars.is_empty() {
            return std::mem::take(&mut self.had).then(String::new);
        }
        self.had = true;
        self.sent_at = Some(now);
        self.cars.sort_by(|a, b| {
            let key = |c: &Car| dist2(&c.pos, &ears).sqrt() + if c.on { 0.0 } else { 25.0 };
            key(a).total_cmp(&key(b))
        });
        let rows: Vec<String> = self
            .cars
            .iter()
            .take(MAX_SENT)
            .map(|c| {
                let s = &c.shape;
                format!(
                    "{:.2}|{:.2}|{:.2}|{}|{}|{:.3}|{:.2}|{}|{:.2}|{}|{:.2}|{}|{:.1}|{:.2}|{}|{:.1}|{:.2}|{:.3}|{:08x}",
                    c.pos[0], c.pos[1], c.pos[2], c.station, u8::from(c.on), c.open, s.db, s.lpf, s.lpf_q, s.hpf, s.hpf_q,
                    s.eq0.0, s.eq0.1, s.eq0.2, s.eq1.0, s.eq1.1, s.eq1.2, c.scale, c.id as u32
                )
            })
            .collect();
        Some(rows.join(";"))
    }
}

/// Onde o jogador esta: so os carros perto dele interessam.
pub fn set_ears(x: f32, y: f32, z: f32) {
    if x.is_finite() && y.is_finite() && z.is_finite() {
        let mut t = TRACKER.lock().unwrap_or_else(|p| p.into_inner());
        t.ears = Some(([x, y, z], Instant::now()));
    }
}

/// Texto para o script, no maximo dez vezes por segundo; vazio uma vez quando os carros acabam.
pub fn take_line() -> Option<String> {
    match TRACKER.try_lock() {
        Ok(mut t) => t.line(Instant::now()),
        Err(TryLockError::Poisoned(p)) => p.into_inner().line(Instant::now()),
        Err(TryLockError::WouldBlock) => None,
    }
}

/// Qual carro da rua o mod esta tocando e em que radio (para ele continuar nela se for pego).
static PLAYING: Mutex<(String, String)> = Mutex::new((String::new(), String::new()));

pub fn set_playing(key: &str, station: &str) {
    *PLAYING.lock().unwrap_or_else(|p| p.into_inner()) = (key.to_string(), station.to_string());
}

/// A mensagem pronta para o script.
pub fn json(cars: &str) -> String {
    let p = PLAYING.lock().unwrap_or_else(|p| p.into_inner());
    serde_json::json!({ "c": cars, "k": p.0, "s": p.1 }).to_string()
}

/// Uma linha no registro na primeira vez que um carro com radio ligado e lido.
pub fn first_seen_line(line: &str) -> Option<String> {
    static SAID: AtomicU32 = AtomicU32::new(0);
    let row = line.split(';').find(|r| r.split('|').nth(4) == Some("1"))?;
    let n = SAID.fetch_add(1, Ordering::Relaxed);
    // As primeiras e depois uma a cada ~30 s: da para conferir os numeros do jogo sem encher o log.
    (n < 3 || n % 300 == 0)
        .then(|| format!("ViceWaves carros (do jogo): lidos={} x|y|z|est|lig|aberto|dB|lpf|q|hpf|q|eq0|eq1|alcance = {row}", SEEN.load(Ordering::Relaxed)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn block() -> [f32; 28] {
        let mut s = [0.0f32; 28];
        (s[0], s[1]) = (-9.0, 0.0);
        (s[4], s[5]) = (400.0, 20_000.0);
        (s[6], s[7]) = (0.7, 0.7);
        (s[8], s[9], s[10], s[11], s[12], s[13]) = (90.0, 90.0, 6.0, 0.0, 1.0, 1.0);
        (s[20], s[21]) = (0.0, 0.0);
        s
    }

    #[test]
    fn so_o_radio_dos_outros_fica_mais_baixo() {
        set_own("54c2d490");
        assert_eq!(street_cut_db(VT_RVA_VEHICLE, 0x1_54c2_d490), 0.0, "o carro do jogador nao muda");
        assert_eq!(street_cut_db(VT_RVA_VEHICLE, 0x1_54c2_cb50), STREET_CUT_DB);
        assert_eq!(street_cut_db(0x1234, 0x1_54c2_cb50), 0.0, "caixa de som nao e carro");
        set_own("");
        assert_eq!(street_cut_db(VT_RVA_VEHICLE, 0x1_54c2_d490), STREET_CUT_DB);
    }

    #[test]
    fn mistura_fechado_e_aberto_igual_ao_jogo() {
        let s = block();
        let closed = shape_of(&s, 0.0).unwrap();
        assert!((closed.db + 9.0).abs() < 1e-4);
        assert!((399..=401).contains(&closed.lpf), "{}", closed.lpf);
        assert!((88..=91).contains(&closed.eq0.0), "{}", closed.eq0.0);
        assert!((closed.eq0.1 - 6.0).abs() < 1e-4 && closed.hpf == 0);
        let open = shape_of(&s, 1.0).unwrap();
        assert_eq!((open.lpf, open.eq0.0), (0, 0), "aberto: sem abafado nem reforco");
        assert!(open.db.abs() < 1e-4);
        // No meio a frequencia anda por oitavas: raiz(400 x 20000), e nao a media reta.
        let half = shape_of(&s, 0.5).unwrap();
        assert!((2_820..=2_835).contains(&half.lpf), "{}", half.lpf);
    }

    #[test]
    fn numero_sem_sentido_nao_vira_som() {
        assert!(shape_of(&block(), f32::NAN).is_none());
        for (i, v) in [(0, f32::NAN), (5, -3.0), (9, 1.0e9), (1, 500.0)] {
            let mut s = block();
            s[i] = v;
            assert!(shape_of(&s, 0.3).is_none(), "{i}");
        }
        assert_eq!(shape_of(&block(), 7.0), shape_of(&block(), 1.0), "aberto nunca passa de 1");
    }

    #[test]
    fn le_uma_fonte_de_carro_montada_na_memoria() {
        let settings: Box<[f32; 64]> = {
            let mut b = Box::new([0.0f32; 64]);
            b[0x30 / 4..0x30 / 4 + 28].copy_from_slice(&block());
            b
        };
        let mut veh = Box::new([0.0f32; 64]);
        // Como no jogo: o carro em (-2253, -5278,5, 5) fica guardado em pedaco + quadrado do mapa.
        (veh[0x70 / 4], veh[0x74 / 4], veh[0x78 / 4]) = (-13.0, 1.5, 5.0);
        veh[0x7C / 4] = f32::from_bits(u32::from((-70i16) as u16) | u32::from((-165i16) as u16) << 16);
        let mut em = Box::new([0u64; 0x420 / 8]);
        let base = em.as_mut_ptr() as usize;
        unsafe {
            *((base + 0x3E8) as *mut usize) = veh.as_ptr() as usize;
            *((base + 0x1C8) as *mut usize) = settings.as_ptr() as usize;
            *((base + 0x39C) as *mut f32) = 0.0;
            *((base + 0x3CC) as *mut f32) = 0.5;
            *((base + 0x3D7) as *mut u8) = 1;
            observe(base, 77, None, 0);
        }
        assert!(TRACKER.lock().unwrap().cars.is_empty(), "sem saber onde o jogador esta, nao guarda nada");
        set_ears(-2256.0, -5278.5, 5.0);
        unsafe { observe(base, 77, Some(-7.0), 0) };
        let line = take_line().expect("um carro perto");
        let f: Vec<&str> = line.split('|').collect();
        assert_eq!(f.len(), 19, "{line}");
        assert_eq!((f[0], f[3], f[4]), ("-2253.00", "77", "1"));
        assert_eq!(f[1], "-5278.50");
        assert_eq!(f[6], "-13.02", "volume da voz (-7) com metade do peso (-6,02)");
        assert!(take_line().is_none(), "no maximo dez por segundo");
        // Longe demais: nao interessa.
        let far = Instant::now() + SEND_EVERY + EXPIRE + Duration::from_millis(1);
        let mut t = TRACKER.lock().unwrap();
        assert_eq!(t.line(far).as_deref(), Some(""), "avisa uma vez que acabou");
        assert!(t.line(far + SEND_EVERY).is_none());
    }

    #[test]
    fn ligado_perto_vem_antes_e_a_lista_tem_teto() {
        let now = Instant::now();
        let mut t = Tracker { cars: Vec::new(), ears: Some(([0.0; 3], now)), sent_at: None, had: false };
        for i in 0..80usize {
            let car = Car { id: i + 1, at: now, pos: [i as f32, 0.0, 0.0], station: i as u32, on: i % 4 == 3, open: 0.0, scale: 1.0, shape: Shape::default() };
            t.put(car, now);
        }
        assert_eq!(t.cars.len(), MAX_CARS);
        let line = t.line(now).unwrap();
        let ids: Vec<&str> = line.split(';').map(|r| r.split('|').nth(3).unwrap()).collect();
        assert_eq!(ids.len(), MAX_SENT);
        assert_eq!(&ids[..3], &["3", "7", "11"]);
    }
}

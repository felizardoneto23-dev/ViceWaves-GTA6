//! Mede o volume percebido (LUFS, ponderacao K da ITU-R BS.1770) do que SAI do PC, gravando a
//! saida padrao do Windows em loopback (sem microfone). Uso:
//!   cargo run --release --example medir_saida -- <segundos> <arquivo.csv>
//! Imprime uma linha por segundo (LUFS de 1 s) e grava o mesmo no CSV.
use rodio::cpal;
use rodio::cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use std::io::Write;
use std::sync::mpsc;
use std::time::{Duration, Instant};

#[derive(Clone, Copy)]
struct Bq {
    b0: f64,
    b1: f64,
    b2: f64,
    a1: f64,
    a2: f64,
    z1: f64,
    z2: f64,
}

impl Bq {
    fn run(&mut self, x: f64) -> f64 {
        let y = self.b0 * x + self.z1;
        self.z1 = self.b1 * x - self.a1 * y + self.z2;
        self.z2 = self.b2 * x - self.a2 * y;
        y
    }
}

/// Coeficientes K para qualquer taxa (mesma derivacao do pyloudnorm).
fn k_filters(fs: f64) -> (Bq, Bq) {
    let (g, q, fc) = (3.999_843_853_973_347, 0.707_175_236_955_419_6, 1_681.974_450_955_533);
    let a = 10f64.powf(g / 40.0);
    let w0 = 2.0 * std::f64::consts::PI * fc / fs;
    let alpha = w0.sin() / (2.0 * q);
    let c = w0.cos();
    let sa = 2.0 * a.sqrt() * alpha;
    let a0 = (a + 1.0) - (a - 1.0) * c + sa;
    let shelf = Bq {
        b0: a * ((a + 1.0) + (a - 1.0) * c + sa) / a0,
        b1: -2.0 * a * ((a - 1.0) + (a + 1.0) * c) / a0,
        b2: a * ((a + 1.0) + (a - 1.0) * c - sa) / a0,
        a1: 2.0 * ((a - 1.0) - (a + 1.0) * c) / a0,
        a2: ((a + 1.0) - (a - 1.0) * c - sa) / a0,
        z1: 0.0,
        z2: 0.0,
    };
    let (q2, fc2) = (0.500_327_037_323_877_3, 38.135_470_876_024_44);
    let w = 2.0 * std::f64::consts::PI * fc2 / fs;
    let al = w.sin() / (2.0 * q2);
    let cw = w.cos();
    let b0 = 1.0 + al;
    let hp = Bq {
        b0: 1.0 / b0,
        b1: -2.0 / b0,
        b2: 1.0 / b0,
        a1: -2.0 * cw / b0,
        a2: (1.0 - al) / b0,
        z1: 0.0,
        z2: 0.0,
    };
    (shelf, hp)
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let secs: u64 = args.get(1).and_then(|s| s.parse().ok()).unwrap_or(120);
    let csv = args.get(2).cloned().unwrap_or_else(|| "medicao.csv".into());

    let host = cpal::default_host();
    let dev = host.default_output_device().expect("sem saida de audio padrao");
    let cfg = dev.default_output_config().expect("sem config da saida");
    let fs = cfg.sample_rate().0 as f64;
    let ch = cfg.channels() as usize;
    eprintln!("Gravando a saida '{}' ({} Hz, {} canais) por {} s", dev.name().unwrap_or_default(), fs, ch, secs);

    let (tx, rx) = mpsc::channel::<Vec<f32>>();
    let err = |e| eprintln!("erro no stream: {e}");
    let stream = match cfg.sample_format() {
        cpal::SampleFormat::F32 => dev.build_input_stream(&cfg.config(), move |d: &[f32], _| { let _ = tx.send(d.to_vec()); }, err, None),
        cpal::SampleFormat::I16 => dev.build_input_stream(&cfg.config(), move |d: &[i16], _| { let _ = tx.send(d.iter().map(|&s| s as f32 / 32768.0).collect()); }, err, None),
        f => panic!("formato nao suportado: {f:?}"),
    }
    .expect("nao abriu o loopback");
    stream.play().expect("nao iniciou");

    let (s0, h0) = k_filters(fs);
    let mut filt: Vec<(Bq, Bq)> = vec![(s0, h0); ch];
    let per_sec = fs as usize;
    let (mut acc, mut n, mut sec) = (0.0f64, 0usize, 0u64);
    let mut out = std::fs::File::create(&csv).expect("csv");
    writeln!(out, "segundo,lufs").ok();
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(secs) {
        let Ok(buf) = rx.recv_timeout(Duration::from_millis(500)) else { continue };
        for frame in buf.chunks(ch) {
            for (c, &x) in frame.iter().enumerate().take(2) {
                let (s, h) = &mut filt[c];
                let y = h.run(s.run(x as f64));
                acc += y * y;
            }
            n += 1;
            if n >= per_sec {
                let ms = acc / n as f64;
                let lufs = if ms > 1e-12 { -0.691 + 10.0 * ms.log10() } else { -99.0 };
                sec += 1;
                println!("{sec:4}s  {lufs:7.2} LUFS");
                writeln!(out, "{sec},{lufs:.2}").ok();
                acc = 0.0;
                n = 0;
            }
        }
    }
    drop(stream);
    eprintln!("Pronto: {csv}");
}

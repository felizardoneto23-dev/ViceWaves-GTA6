//! Renders audio files through the real ViceWaves car-cabin chain and writes 32-bit float WAVs,
//! so their loudness can be measured (EBU R128) exactly as the player hears them in game.
//!
//! Usage: cargo run --release --example medir_loudness -- <out_dir> <volume 0..1> <max_secs> <file>...

use std::fs::File;
use std::io::{BufWriter, Write};
use std::path::{Path, PathBuf};

fn write_wav_f32(path: &Path, data: &[f32], sr: u32) -> std::io::Result<()> {
    let mut w = BufWriter::new(File::create(path)?);
    let ch: u16 = 2;
    let bytes = (data.len() * 4) as u32;
    w.write_all(b"RIFF")?;
    w.write_all(&(36 + bytes).to_le_bytes())?;
    w.write_all(b"WAVEfmt ")?;
    w.write_all(&16u32.to_le_bytes())?;
    w.write_all(&3u16.to_le_bytes())?; // IEEE float
    w.write_all(&ch.to_le_bytes())?;
    w.write_all(&sr.to_le_bytes())?;
    w.write_all(&(sr * ch as u32 * 4).to_le_bytes())?;
    w.write_all(&(ch * 4).to_le_bytes())?;
    w.write_all(&32u16.to_le_bytes())?;
    w.write_all(b"data")?;
    w.write_all(&bytes.to_le_bytes())?;
    for s in data {
        w.write_all(&s.to_le_bytes())?;
    }
    w.flush()
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.len() < 4 {
        eprintln!("uso: medir_loudness <out_dir> <volume> <max_secs> <arquivo>...");
        std::process::exit(2);
    }
    let out_dir = PathBuf::from(&args[0]);
    let volume: f32 = args[1].parse().unwrap_or(0.75);
    let max_secs: f64 = args[2].parse().unwrap_or(90.0);
    std::fs::create_dir_all(&out_dir).expect("criar pasta de saida");
    for (i, f) in args[3..].iter().enumerate() {
        let p = Path::new(f);
        let is_voice = f.to_lowercase().contains("vinheta");
        match vicewaves_audio::player::render_offline_car(p, max_secs, volume, is_voice) {
            Ok((data, sr)) => {
                // Share of samples inside the soft limiter's shoulder (|x| > knee 0.80 before
                // the sink volume): how much of the time the sound is being squashed.
                let vol = vicewaves_audio::player::effective_volume_for(volume).max(1e-6);
                let limited = data.iter().filter(|s| (*s / vol).abs() > 0.80).count();
                let pct = 100.0 * limited as f64 / data.len().max(1) as f64;
                let out = out_dir.join(format!("{i:03}.wav"));
                match write_wav_f32(&out, &data, sr) {
                    Ok(()) => println!("{}\t{}\t{pct:.3}", out.display(), p.display()),
                    Err(e) => eprintln!("ERRO gravando {}: {e}", out.display()),
                }
            }
            Err(e) => eprintln!("ERRO {e}"),
        }
    }
}

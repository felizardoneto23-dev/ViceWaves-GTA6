//! Mede a energia (calma x agitada) das faixas de uma pasta, da mais calma para a mais agitada.
//! Uso: cargo run --release --example medir_energia -- <pasta> [max]
fn main() {
    let mut args = std::env::args().skip(1);
    let dir = args.next().expect("pasta");
    let max: usize = args.next().and_then(|s| s.parse().ok()).unwrap_or(12);
    let mut rows: Vec<(f32, String)> = std::fs::read_dir(&dir)
        .expect("ler pasta")
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.extension().map(|x| x.eq_ignore_ascii_case("mp3")).unwrap_or(false))
        .take(max)
        .filter_map(|p| {
            let e = vicewaves_audio::mood::measure_energy(&p)?;
            Some((e, p.file_stem()?.to_string_lossy().into_owned()))
        })
        .collect();
    rows.sort_by(|a, b| a.0.total_cmp(&b.0));
    for (e, n) in rows {
        println!("{e:.3}  {n}");
    }
}

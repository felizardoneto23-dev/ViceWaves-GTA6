//! Abre os arquivos de musica.
//!
//! O rodio 0.20 entrega o arquivo ao symphonia sem dizer o tamanho dele, e isso quebrava em silencio:
//! M4A comum nem abria, OGG e FLAC nao pulavam para o meio (a musica recomecava do zero) e o MP3 de
//! qualidade variavel caia varios segundos fora do lugar, cortando o fim da musica. O leitor daqui usa
//! o mesmo decodificador (o som sai identico) e acerta o ponto. O rodio fica de reserva, para algum
//! arquivo que o leitor novo recuse.
use rodio::{Decoder as RodioDecoder, Source};
use std::fs::File;
use std::io::{BufReader, Seek, SeekFrom};
use std::path::Path;
use std::time::Duration;
use symphonia::core::audio::SampleBuffer;
use symphonia::core::codecs::{
    CodecParameters, Decoder, DecoderOptions, CODEC_TYPE_MP1, CODEC_TYPE_MP2, CODEC_TYPE_MP3, CODEC_TYPE_NULL,
};
use symphonia::core::errors::Error;
use symphonia::core::formats::{FormatOptions, FormatReader, SeekMode, SeekTo};
use symphonia::core::io::MediaSourceStream;
use symphonia::core::probe::Hint;
use symphonia::core::units::Time;

/// Pacotes ruins seguidos antes de dar a musica por encerrada.
const MAX_BAD_PACKETS: usize = 50;
/// Quantas amostras antes do ponto o MP3 comeca a decodificar.
const MP3_WARMUP: u64 = 1152 * 10;

pub enum MusicFile {
    Rodio(Box<RodioDecoder<BufReader<File>>>),
    Own(Box<OwnReader>),
}

pub struct OwnReader {
    format: Box<dyn FormatReader>,
    decoder: Box<dyn Decoder>,
    params: CodecParameters,
    track: u32,
    /// MP3: o arquivo nao diz onde fica cada segundo; o pulo anda de quadro em quadro.
    walk: bool,
    next_ts: u64,
    channels: u16,
    rate: u32,
    total: Option<Duration>,
    buf: Vec<i16>,
    at: usize,
}

/// Abre a partir de `byte_offset` (so usado para MP3 cortado). Nunca da panic.
pub fn open(path: &Path, byte_offset: u64) -> Result<MusicFile, String> {
    let nome = path.display();
    let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let mut file = File::open(path).map_err(|e| format!("Não abriu {nome}: {e}"))?;
        if byte_offset > 0 {
            file.seek(SeekFrom::Start(byte_offset)).map_err(|e| format!("Não abriu {nome}: {e}"))?;
        } else {
            if let Ok(own) = OwnReader::new(file) {
                return Ok(MusicFile::Own(Box::new(own)));
            }
            file = File::open(path).map_err(|e| format!("Não abriu {nome}: {e}"))?;
        }
        RodioDecoder::new(BufReader::new(file))
            .map(|d| MusicFile::Rodio(Box::new(d)))
            .map_err(|e| format!("Formato inválido em {nome}: {e}"))
    }));
    res.unwrap_or_else(|_| Err(format!("Decodificador falhou em {nome}")))
}

impl MusicFile {
    /// Pula para `secs`. false = nao deu, e o leitor pode ter saido do lugar.
    pub fn jump(&mut self, secs: f64) -> bool {
        if !(secs >= 0.0) {
            return false;
        }
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| match self {
            MusicFile::Rodio(d) => d.try_seek(Duration::from_secs_f64(secs)).is_ok(),
            MusicFile::Own(o) => o.jump(secs),
        }))
        .unwrap_or(false)
    }
}

impl OwnReader {
    fn new(file: File) -> Result<Self, String> {
        let mss = MediaSourceStream::new(Box::new(file), Default::default());
        let opts = FormatOptions { enable_gapless: true, ..Default::default() };
        let probed = symphonia::default::get_probe()
            .format(&Hint::new(), mss, &opts, &Default::default())
            .map_err(|e| e.to_string())?;
        let format = probed.format;
        let t = format
            .tracks()
            .iter()
            .find(|t| t.codec_params.codec != CODEC_TYPE_NULL && t.codec_params.sample_rate.is_some())
            .ok_or("sem faixa de audio")?;
        let track = t.id;
        let walk = matches!(t.codec_params.codec, CODEC_TYPE_MP3 | CODEC_TYPE_MP2 | CODEC_TYPE_MP1);
        let total = t
            .codec_params
            .time_base
            .zip(t.codec_params.n_frames)
            .map(|(b, n)| b.calc_time(n))
            .map(|t| Duration::from_secs_f64(t.seconds as f64 + t.frac));
        let decoder = symphonia::default::get_codecs()
            .make(&t.codec_params, &DecoderOptions::default())
            .map_err(|e| e.to_string())?;
        let params = t.codec_params.clone();
        let mut me = Self { format, decoder, params, track, walk, next_ts: 0, channels: 0, rate: 0, total, buf: Vec::new(), at: 0 };
        // O primeiro pedaco de som diz canais e frequencia de verdade.
        if !me.refill() || me.channels == 0 || me.rate == 0 {
            return Err("sem som".into());
        }
        Ok(me)
    }

    /// Decodifica o proximo pedaco. Devolve false no fim.
    fn refill(&mut self) -> bool {
        self.next_block().is_some()
    }

    /// Como `refill`, mas devolve em que quadro da musica o pedaco comeca.
    fn next_block(&mut self) -> Option<u64> {
        self.buf.clear();
        self.at = 0;
        let mut bad = 0usize;
        loop {
            let packet = self.format.next_packet().ok()?;
            if packet.track_id() != self.track {
                continue;
            }
            self.next_ts = packet.ts() + packet.dur();
            match self.decoder.decode(&packet) {
                Ok(audio) => {
                    if audio.frames() == 0 {
                        continue;
                    }
                    let spec = *audio.spec();
                    let ch = spec.channels.count() as u16;
                    if ch == 0 || (self.rate != 0 && spec.rate != self.rate) {
                        // Pedaco com outra frequencia (arquivo emendado): pula, nunca toca acelerado.
                        bad += 1;
                        if bad > MAX_BAD_PACKETS {
                            return None;
                        }
                        continue;
                    }
                    if self.channels == 0 {
                        self.channels = ch;
                        self.rate = spec.rate;
                    }
                    let mut out = SampleBuffer::<i16>::new(audio.capacity() as u64, spec);
                    out.copy_interleaved_ref(audio);
                    if ch == self.channels {
                        self.buf.extend_from_slice(out.samples());
                    } else {
                        // Mono virando estereo no meio (ou o contrario): mantem os canais do comeco.
                        for frame in out.samples().chunks_exact(ch as usize) {
                            self.buf.extend((0..self.channels as usize).map(|c| frame[c.min(ch as usize - 1)]));
                        }
                    }
                    return Some(packet.ts());
                }
                Err(Error::DecodeError(_) | Error::IoError(_)) if bad < MAX_BAD_PACKETS => {
                    bad += 1;
                    if bad == 3 {
                        // Arquivo emendado: o decodificador fica preso ao primeiro pedaco. Troca por um novo.
                        if let Ok(d) = symphonia::default::get_codecs().make(&self.params, &DecoderOptions::default()) {
                            self.decoder = d;
                        }
                    }
                }
                Err(_) => return None,
            }
        }
    }

    fn jump(&mut self, secs: f64) -> bool {
        let time = if self.walk { 0.0 } else { secs };
        let want = (secs * self.rate as f64) as u64;
        // MP3 andando para a frente continua de onde esta; o resto pede o pulo ao arquivo.
        let start = if self.walk && want >= self.next_ts + MP3_WARMUP {
            None
        } else {
            let to = SeekTo::Time { time: Time::from(time), track_id: Some(self.track) };
            match self.format.seek(SeekMode::Accurate, to) {
                Ok(got) => Some(got.required_ts),
                Err(_) => return false,
            }
        };
        self.decoder.reset();
        let want = if self.walk { want } else { start.unwrap_or(want) };
        if self.walk {
            // So le os cabecalhos ate perto do ponto, sem decodificar. Os ultimos quadros sao
            // decodificados e jogados fora: o MP3 guarda parte de um quadro nos anteriores.
            loop {
                match self.format.next_packet() {
                    Ok(p) if p.track_id() != self.track => {}
                    Ok(p) if p.ts() + p.dur() + MP3_WARMUP >= want => {
                        let _ = self.decoder.decode(&p);
                        break;
                    }
                    Ok(_) => {}
                    Err(_) => return false,
                }
            }
        }
        // O arquivo so pula para o comeco de um pacote: descarta ate o ponto exato.
        let ch = self.channels as usize;
        while let Some(ts) = self.next_block() {
            let frames = (self.buf.len() / ch) as u64;
            if ts + frames > want {
                self.at = want.saturating_sub(ts) as usize * ch;
                return true;
            }
        }
        false
    }
}

impl Iterator for MusicFile {
    type Item = i16;
    #[inline]
    fn next(&mut self) -> Option<i16> {
        match self {
            MusicFile::Rodio(d) => d.next(),
            MusicFile::Own(o) => {
                if o.at >= o.buf.len() && !o.refill() {
                    return None;
                }
                let v = o.buf[o.at];
                o.at += 1;
                Some(v)
            }
        }
    }
}

impl Source for MusicFile {
    fn current_frame_len(&self) -> Option<usize> {
        match self {
            MusicFile::Rodio(d) => d.current_frame_len(),
            MusicFile::Own(_) => None, // canais e frequencia nunca mudam (ver `next_block`)
        }
    }
    fn channels(&self) -> u16 {
        match self {
            MusicFile::Rodio(d) => d.channels(),
            MusicFile::Own(o) => o.channels,
        }
    }
    fn sample_rate(&self) -> u32 {
        match self {
            MusicFile::Rodio(d) => d.sample_rate(),
            MusicFile::Own(o) => o.rate,
        }
    }
    fn total_duration(&self) -> Option<Duration> {
        match self {
            MusicFile::Rodio(d) => d.total_duration(),
            MusicFile::Own(o) => o.total,
        }
    }
    fn try_seek(&mut self, pos: Duration) -> Result<(), rodio::source::SeekError> {
        match self {
            MusicFile::Rodio(d) => d.try_seek(pos),
            MusicFile::Own(o) => {
                if o.jump(pos.as_secs_f64()) {
                    Ok(())
                } else {
                    Err(rodio::source::SeekError::NotSupported { underlying_source: "MusicFile" })
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Os arquivos de `tests/sons` tem 12 s: um tom que muda de nota a cada segundo (300 Hz + 100 Hz
    /// por segundo). Assim da para saber em que ponto da musica o leitor esta so de ouvir.
    fn note(samples: &[i16], rate: u32, ch: u16) -> f64 {
        let mono: Vec<f64> = samples.chunks(ch as usize).map(|c| c[0] as f64).collect();
        let cross = mono.windows(2).filter(|w| w[0] < 0.0 && w[1] >= 0.0).count();
        cross as f64 * rate as f64 / mono.len() as f64
    }

    #[test]
    fn abre_e_pula_em_todos_os_formatos() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/sons");
        for f in ["fim.m4a", "comeco.m4a", "t.ogg", "t.mp3", "t.flac", "t.aac"] {
            let mut d = open(&dir.join(f), 0).unwrap_or_else(|e| panic!("{f}: {e}"));
            let (ch, rate) = (d.channels(), d.sample_rate());
            assert_eq!((ch, rate), (2, 44_100), "{f}");
            if f.ends_with(".m4a") {
                let dur = d.total_duration().unwrap().as_secs_f64();
                assert!((dur - 12.0).abs() < 0.2, "{f}: {dur} s");
            }
            let total = open(&dir.join(f), 0).unwrap().count() as f64 / (ch as f64 * rate as f64);
            assert!((total - 12.0).abs() < 0.2, "{f}: tocou {total} s");
            for sec in [7.0, 2.0, 10.0, 2.0, 3.0] {
                assert!(d.jump(sec + 0.3), "{f}: nao pulou para {sec}");
                let got: Vec<i16> = d.by_ref().take(rate as usize / 2 * ch as usize).collect();
                let hz = note(&got, rate, ch);
                let want = 300.0 + 100.0 * sec;
                assert!((hz - want).abs() < 25.0, "{f}: em {sec}s tocou {hz} Hz, era {want}");
            }
        }
    }

    /// MP3 que comeca mono e vira estereo: continua tocando, na velocidade certa.
    #[test]
    fn mp3_que_muda_de_canais_segue_tocando() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/sons");
        let mut bytes = std::fs::read(dir.join("mono.mp3")).unwrap();
        bytes.extend(std::fs::read(dir.join("t.mp3")).unwrap());
        let p = std::env::temp_dir().join(format!("vw-canais-{}.mp3", std::process::id()));
        std::fs::write(&p, bytes).unwrap();
        let d = open(&p, 0).unwrap();
        let (ch, rate) = (d.channels() as f64, d.sample_rate() as f64);
        let secs = d.count() as f64 / ch / rate;
        let _ = std::fs::remove_file(&p);
        assert!((secs - 15.0).abs() < 0.5, "tocou {secs} s");
    }

    #[test]
    fn arquivo_estragado_nunca_derruba() {
        let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/sons");
        let dir = std::env::temp_dir().join(format!("vw-decode-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut seed = 0x9E37_79B9_7F4A_7C15u64;
        let mut rnd = move || {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            seed as usize
        };
        for f in ["fim.m4a", "comeco.m4a", "t.ogg", "t.mp3", "t.flac", "t.aac"] {
            let good = std::fs::read(src.join(f)).unwrap();
            for k in 0..40 {
                let mut bad = good.clone();
                match k % 4 {
                    0 => bad.truncate(rnd() % good.len()),
                    1 => (0..200).for_each(|_| {
                        let i = rnd() % good.len();
                        bad[i] = rnd() as u8;
                    }),
                    2 => (0..64).for_each(|i| bad[i] = rnd() as u8),
                    _ => bad.clear(),
                }
                let p = dir.join(f);
                std::fs::write(&p, &bad).unwrap();
                if let Ok(mut d) = open(&p, 0) {
                    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                        let _ = d.jump(5.0);
                        assert!(d.by_ref().take(3_000_000).count() <= 3_000_000);
                    }));
                }
            }
        }
        let _ = std::fs::remove_dir_all(dir);
    }
}

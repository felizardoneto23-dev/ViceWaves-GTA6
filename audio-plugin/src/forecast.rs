//! Boletim do tempo: falas gravadas que avisam o que o roteiro do clima vai trazer.
//! Vao dentro do plugin e sao escritas uma vez em `vicewaves_stations/.boletim` (pasta que comeca
//! com ponto: nao vira estacao nem entra no pack).

use std::path::{Path, PathBuf};

const DIR: &str = ".boletim";

macro_rules! clips {
    ($($name:literal),* $(,)?) => {
        &[$(($name, include_bytes!(concat!("../boletim/", $name, ".ogg")) as &[u8])),*]
    };
}

const CLIPS: &[(&str, &[u8])] = clips![
    "manha_praia_1", "manha_praia_2", "manha_nuvens_1", "manha_nuvens_2", "manha_mormaco_1", "manha_mormaco_2",
    "manha_passageira_1", "manha_passageira_2", "manha_noite_de_chuva_1", "manha_noite_de_chuva_2", "manha_cinza_1",
    "manha_manha_de_neblina_1", "manha_noite_de_neblina_1", "manha_furacao_1", "manha_furacao_2",
    "perto_chuva_1", "perto_chuva_2", "perto_chuva_3", "perto_temporal_1", "perto_temporal_2",
    "perto_furacao_1", "perto_neblina_1", "fim_furacao_1",
];

/// As falas de um assunto (`manha_furacao`, `perto_chuva`...), sem o numero do final.
fn matching(topic: &str) -> Vec<&'static (&'static str, &'static [u8])> {
    CLIPS
        .iter()
        .filter(|(n, _)| n.rsplit_once('_').is_some_and(|(t, k)| t == topic && k.parse::<u32>().is_ok()))
        .collect()
}

/// Escolhe uma fala do assunto (sem repetir `last` quando ha outra) e devolve o arquivo dela no disco.
pub fn pick(stations_dir: &Path, topic: &str, roll: u64, last: &str) -> Option<(PathBuf, &'static str)> {
    let mut opts = matching(topic);
    if opts.len() > 1 {
        opts.retain(|(n, _)| *n != last);
    }
    let (name, bytes) = *opts.get((roll % opts.len().max(1) as u64) as usize)?;
    let dir = stations_dir.join(DIR);
    let path = dir.join(format!("{name}.ogg"));
    let same = std::fs::metadata(&path).map(|m| m.len() == bytes.len() as u64).unwrap_or(false);
    if !same {
        std::fs::create_dir_all(&dir).ok()?;
        std::fs::write(&path, bytes).ok()?;
    }
    Some((path, name))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_topic_the_script_asks_for_has_a_voice() {
        let luau = include_str!("../../luau/vicewaves.luau");
        let days = luau.split("Wx.DAY_IDS = {").nth(1).unwrap().split('}').next().unwrap();
        let ids: Vec<&str> = days.split('"').skip(1).step_by(2).collect();
        assert_eq!(ids.len(), 9);
        for id in ids {
            assert!(!matching(&format!("manha_{id}")).is_empty(), "sem boletim para o dia {id}");
        }
        for t in ["perto_chuva", "perto_temporal", "perto_furacao", "perto_neblina", "fim_furacao"] {
            assert!(!matching(t).is_empty(), "{t}");
        }
        assert!(matching("manha").is_empty() && matching("").is_empty());
    }

    #[test]
    fn clips_open_with_the_real_reader_and_do_not_repeat() {
        let tmp = std::env::temp_dir().join(format!("vw_boletim_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        for (name, bytes) in CLIPS {
            let topic = name.rsplit_once('_').unwrap().0;
            let n = matching(topic).len() as u64;
            let (path, _) = (0..n).filter_map(|r| pick(&tmp, topic, r, "")).find(|(_, x)| x == name).unwrap();
            assert_eq!(std::fs::read(&path).unwrap(), *bytes);
            let samples = crate::decode::open(&path, 0).unwrap().count();
            assert!(samples > 24_000 * 3, "{name}: {samples}");
        }
        for r in 0..20 {
            assert_ne!(pick(&tmp, "perto_chuva", r, "perto_chuva_2").unwrap().1, "perto_chuva_2");
            assert_eq!(pick(&tmp, "manha_cinza", r, "manha_cinza_1").unwrap().1, "manha_cinza_1");
        }
        assert!(pick(&tmp, "nao_existe", 3, "").is_none());
        // Arquivo cortado no meio volta inteiro.
        let (p, _) = pick(&tmp, "manha_cinza", 0, "").unwrap();
        std::fs::write(&p, b"x").unwrap();
        pick(&tmp, "manha_cinza", 0, "").unwrap();
        assert!(std::fs::metadata(&p).unwrap().len() > 1000);
        let _ = std::fs::remove_dir_all(&tmp);
    }
}

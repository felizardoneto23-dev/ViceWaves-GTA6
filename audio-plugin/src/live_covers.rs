//! Capas das radios Ao Vivo, embutidas no plugin (236x236, PNG com paleta).
//! Desenhos originais: nome e lugar da radio, nunca o logo oficial dela.
//! Uma `cover.png` posta pelo jogador na estacao continua valendo mais que estas.

use image::RgbaImage;

macro_rules! covers {
    ($($id:literal),* $(,)?) => {
        &[$(($id, include_bytes!(concat!("../assets/live/", $id, ".png")) as &[u8])),*]
    };
}

static COVERS: &[(&str, &[u8])] = covers![
    "live_br_fm_o_dia",
    "live_br_mix_fm",
    "live_br_89_rock",
    "live_br_sertaneja",
    "live_br_band_fm",
    "live_br_jovem_pan_bh",
    "live_br_globo_rj",
    "live_br_itatiaia",
    "live_br_piata",
    "live_br_clube_recife",
    "live_br_jangadeiro",
    "live_br_massa",
    "live_bossa_brazil",
    "live_miami_beach",
    "live_latin_reggaeton",
    "live_latin_salsa",
    "live_kpop_reyfm",
    "live_classical_relax",
    "live_nightride",
    "live_dance_wave",
    "live_hiphop_2000",
    "live_lofi_chillhop",
    "live_reggae_grosse",
    "live_smooth_jazz",
    "live_br_metropolitana",
    "live_metal_grosse",
    "live_kpop_popasia",
    "live_classical_walm",
    "live_latin_los40",
    "live_blues_1fm",
    "live_br_80hits",
    "live_miami_80s",
    "live_miami_hitz",
    "live_somafm_u80s",
    "live_radio_paradise",
    "live_somafm_groove",
    "live_br_antena1",
    "live_br_kiss",
    "live_br_nova_brasil",
    "live_br_transcontinental",
    "live_br_liberdade_bh",
    "live_br_bahia_fm",
    "live_br_liberal",
    "live_br_difusora_am",
];

pub fn has(id: &str) -> bool {
    COVERS.iter().any(|(k, _)| *k == id)
}

/// Capa da radio Ao Vivo, ou `None` se ela nao tem uma (estacao criada pelo jogador).
pub fn load(id: &str) -> Option<RgbaImage> {
    let (_, png) = COVERS.iter().find(|(k, _)| *k == id)?;
    image::load_from_memory_with_format(png, image::ImageFormat::Png)
        .ok()
        .map(|i| i.to_rgba8())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn toda_radio_ao_vivo_tem_capa() {
        let dim = crate::ui_render::TILE_DIM;
        for (id, _) in COVERS {
            let c = load(id).unwrap_or_else(|| panic!("{id} sem capa"));
            assert_eq!((c.width(), c.height()), (dim, dim), "{id}");
        }
        for r in crate::world_radio::default_world_radios() {
            assert!(load(&r.id).is_some(), "{} ({}) sem capa", r.id, r.name);
        }
    }
}

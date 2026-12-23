//! Cada regiao com seu som: que radios os carros dos outros costumam ouvir em cada parte do mapa.
//! As caixas sao grandes de proposito e saem da posicao das lojas de cada regiao.

/// `(x0, x1, y0, y1, radios)`; a primeira caixa que contem o ponto vale. Radio repetida = mais chance.
type Area = (f32, f32, f32, f32, &'static [&'static str]);

const BEACH: &[&str] = &["04_Afterhours", "04_Afterhours", "14_Leonida_305", "14_Leonida_305", "02_Rewind_80_90", "09_Balada_VIP"];
const DOWNTOWN: &[&str] = &["01_CDR_2000", "04_Afterhours", "09_Balada_VIP", "02_Rewind_80_90", "12_MPBrazil"];
const LATIN: &[&str] = &["14_Leonida_305", "14_Leonida_305", "14_Leonida_305", "16_Samba_e_Pagode", "06_Baile_da_Rua"];
const SOUTHSIDE: &[&str] = &["06_Baile_da_Rua", "06_Baile_da_Rua", "06_Baile_da_Rua", "01_CDR_2000", "03_SubZero_140"];
const UPTOWN: &[&str] = &["12_MPBrazil", "02_Rewind_80_90", "01_CDR_2000", "04_Afterhours"];
const COUNTRY: &[&str] = &["10_Forro_e_Sertanejo", "10_Forro_e_Sertanejo", "10_Forro_e_Sertanejo", "15_Forro", "05_Brasilidades_FM"];
const RACETOWN: &[&str] = &["17_Nitro_FM", "17_Nitro_FM", "05_Brasilidades_FM", "05_Brasilidades_FM", "10_Forro_e_Sertanejo", "01_CDR_2000"];
const SWAMP: &[&str] = &["05_Brasilidades_FM", "05_Brasilidades_FM", "10_Forro_e_Sertanejo", "11_Chuva_e_Madrugada"];
const KEYS: &[&str] = &["12_MPBrazil", "12_MPBrazil", "16_Samba_e_Pagode", "02_Rewind_80_90", "14_Leonida_305"];

const AREAS: &[Area] = &[
    (-9500.0, 5000.0, -8000.0, -4950.0, KEYS),       // ilhas do sul
    (550.0, 5000.0, -2000.0, 2600.0, BEACH),         // orla e ilhas da praia
    (-1000.0, 550.0, -2000.0, 2000.0, DOWNTOWN),     // centro, baia e porto
    (-2100.0, 550.0, 2000.0, 5000.0, UPTOWN),        // bairros do norte
    (-2300.0, -1000.0, -4000.0, -1400.0, SOUTHSIDE), // periferia do sul
    (-3000.0, -1000.0, -1400.0, 2000.0, LATIN),      // bairros latinos e aeroporto
    (-9500.0, -5500.0, 1700.0, 5600.0, RACETOWN),    // cidade do litoral oeste e autodromo
    (-3300.0, -2000.0, -4950.0, -2900.0, LATIN),     // cidade agricola do sul
    (-9500.0, -3000.0, -4950.0, 1700.0, SWAMP),      // pantano
    (-9500.0, 5000.0, 1700.0, 9000.0, COUNTRY),      // interior e montanha
];

/// De cada 100 carros, quantos ouvem o som da regiao. O resto ouve qualquer coisa, como na vida real.
pub const LOCAL_SHARE: u64 = 70;

/// Radios tipicas do lugar, da mais para a menos comum. Vazio = lugar sem gosto proprio.
pub fn taste(x: f32, y: f32) -> &'static [&'static str] {
    AREAS
        .iter()
        .find(|(x0, x1, y0, y1, _)| x >= *x0 && x < *x1 && y >= *y0 && y < *y1)
        .map(|a| a.4)
        .unwrap_or(&[])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn known_places_have_their_own_sound() {
        assert_eq!(taste(1400.0, 600.0), BEACH);
        assert_eq!(taste(-676.0, 499.0), DOWNTOWN);
        assert_eq!(taste(-1700.0, 500.0), LATIN);
        assert_eq!(taste(-1700.0, -2500.0), SOUTHSIDE);
        assert_eq!(taste(-900.0, 2500.0), UPTOWN);
        assert_eq!(taste(-3870.0, 4975.0), COUNTRY);
        assert_eq!(taste(-6378.0, 3579.0), RACETOWN);
        assert_eq!(taste(-5000.0, -3500.0), SWAMP);
        assert_eq!(taste(-2500.0, -5700.0), KEYS);
        assert!(taste(9000.0, 0.0).is_empty(), "mar aberto");
        assert!(taste(f32::NAN, 0.0).is_empty());
    }

    #[test]
    fn every_station_named_here_exists_in_the_pack() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../stations");
        for (.., list) in AREAS {
            assert!(!list.is_empty());
            for id in *list {
                assert!(dir.join(id).is_dir(), "{id} nao existe em stations/");
            }
        }
    }
}

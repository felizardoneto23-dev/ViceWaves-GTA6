//! Outros mods do jogador na aba "Extras & Mods" do F3: quais existem, o que fazem e ligar/desligar.
//! Ligar e desligar usa o jeito do proprio VISE: o arquivo vai para `.disabled` e volta. Nada e apagado.
//! Script (`.luau`) entra e sai com o jogo aberto; plugin (`.asi`) so quando o jogo abre de novo.
//! A lista so e lida ao abrir a aba, e os desenhos so sao abertos para pintar os cartoes da tela.

use image::RgbaImage;
use std::path::{Path, PathBuf};

macro_rules! arts {
    ($($id:literal),* $(,)?) => {
        &[$(($id, include_bytes!(concat!("../assets/extras/", $id, ".png")) as &[u8])),*]
    };
}

static ARTS: &[(&str, &[u8])] = arts![
    "clima", "ceu", "calor", "mapa", "login", "grave", "mala", "emotes", "tiro", "surf", "espelho", "teleporte", "mod",
];

/// Desenho do cartao (440x184). Aberto na hora de pintar: nada fica guardado na memoria.
pub fn art(id: &str) -> Option<RgbaImage> {
    let (_, png) = ARTS.iter().find(|(k, _)| *k == id)?;
    Some(image::load_from_memory(png).ok()?.to_rgba8())
}

struct Known {
    /// Comeco do nome dos arquivos do mod, em minusculas.
    scripts: &'static str,
    plugins: &'static str,
    art: &'static str,
    tag: &'static str,
    title: &'static str,
    short: &'static str,
    full: &'static str,
}

const KNOWN: &[Known] = &[
    Known {
        scripts: "vi_emotes",
        plugins: "vi-emotes",
        art: "emotes",
        tag: "DANÇA",
        title: "VI Emotes",
        short: "Danças e gestos numa roda.",
        full: "Abre uma roda de danças e gestos com música. Quem estiver perto pode dançar junto com você.",
    },
    Known {
        scripts: "real_guns",
        plugins: "real_guns",
        art: "tiro",
        tag: "ARMAS",
        title: "Realistic Guns",
        short: "Tiros com som e eco reais.",
        full: "O som do tiro muda com a distância e as paredes, com fumaça no cano e nomes reais nas armas.",
    },
    Known {
        scripts: "surfnida",
        plugins: "surfnida",
        art: "surf",
        tag: "SURF",
        title: "Surfnida",
        short: "Surfe de verdade nas ondas.",
        full: "Ondas grandes, prancha, manobras e outros surfistas nas praias de Leonida.",
    },
    Known {
        scripts: "mirror_tracker",
        plugins: "mirror.asi",
        art: "espelho",
        tag: "VISUAL",
        title: "Mirror Styles",
        short: "Troque o visual no espelho.",
        full: "Cabelo, barba e maquiagem que você já comprou ficam de graça no espelho de casa.",
    },
];

#[derive(Clone, Debug, PartialEq)]
pub struct ModCard {
    pub scripts: String,
    /// Vazio = o mod nao tem plugin.
    pub plugins: String,
    pub art: &'static str,
    pub tag: &'static str,
    pub title: String,
    pub short: String,
    pub full: String,
    pub enabled: bool,
    /// Cor e texto do estado, calculados so ao ler a lista (o F3 repinta varias vezes por segundo).
    pub tone: &'static str,
    pub status: &'static str,
}

/// Arquivos do mod dentro de `dir`. Em script desconhecido `key` e o nome inteiro, entao so casa ele.
fn files(dir: &Path, key: &str, ext: &str) -> Vec<String> {
    if key.is_empty() {
        return Vec::new();
    }
    let Ok(rd) = std::fs::read_dir(dir) else { return Vec::new() };
    let mut out: Vec<String> = rd
        .flatten()
        .filter(|e| e.path().is_file())
        .filter_map(|e| e.file_name().into_string().ok())
        .filter(|n| {
            let l = n.to_lowercase();
            l.starts_with(key) && l.ends_with(ext)
        })
        .collect();
    out.sort();
    out
}

pub fn plugins_dir(scripts_dir: &Path) -> PathBuf {
    scripts_dir.parent().unwrap_or(scripts_dir).join("plugins")
}

/// Plugins de mods que estavam ligados quando o jogo abriu (os unicos que estao mesmo na memoria).
pub fn loaded_plugins(scripts_dir: &Path) -> Vec<String> {
    let dir = plugins_dir(scripts_dir);
    KNOWN.iter().flat_map(|k| files(&dir, k.plugins, ".asi")).collect()
}

/// O proprio ViceWaves e o Smart Trunk (que ja tem cartao) ficam de fora.
fn is_ours(lower: &str) -> bool {
    lower.starts_with("vicewaves") || lower.starts_with("smart_trunk")
}

/// Nome legivel de um mod desconhecido: "meu_teleporte.luau" -> "Meu teleporte".
fn pretty(stem: &str) -> String {
    let s = stem.replace(['_', '-'], " ");
    let mut ch = s.chars();
    match ch.next() {
        Some(c) => c.to_uppercase().collect::<String>() + ch.as_str(),
        None => s,
    }
}

/// Primeira linha de comentario do script, que costuma dizer o que o mod faz.
fn first_comment(path: &Path) -> Option<String> {
    use std::io::Read;
    let mut buf = Vec::new();
    std::fs::File::open(path).ok()?.take(1024).read_to_end(&mut buf).ok()?;
    let text = String::from_utf8_lossy(&buf).into_owned();
    text.lines()
        .map_while(|l| l.trim().strip_prefix("--"))
        .map(|l| l.trim_matches(|c: char| c == '-' || c == '=' || c == '[' || c == ']' || c.is_whitespace()))
        .find(|l| l.chars().count() > 8 && !l.starts_with('!'))
        .map(|l| l.chars().take(170).collect())
}

/// Mods instalados, ligados ou nao, em ordem fixa: primeiro os conhecidos, depois o resto por nome.
pub fn scan(scripts_dir: &Path, loaded: &[String]) -> Vec<ModCard> {
    let (s_on, s_off) = (scripts_dir.to_path_buf(), scripts_dir.join(".disabled"));
    let p_on = plugins_dir(scripts_dir);
    let p_off = p_on.join(".disabled");
    let mut out = Vec::new();
    for k in KNOWN {
        let on = !files(&s_on, k.scripts, ".luau").is_empty() || !files(&p_on, k.plugins, ".asi").is_empty();
        let off = !files(&s_off, k.scripts, ".luau").is_empty() || !files(&p_off, k.plugins, ".asi").is_empty();
        if on || off {
            out.push(ModCard {
                scripts: k.scripts.into(),
                plugins: k.plugins.into(),
                art: k.art,
                tag: k.tag,
                title: k.title.into(),
                short: k.short.into(),
                full: k.full.into(),
                enabled: on,
                tone: "off",
                status: "",
            });
        }
    }
    let mut rest: Vec<ModCard> = Vec::new();
    for (dir, enabled) in [(&s_on, true), (&s_off, false)] {
        let Ok(rd) = std::fs::read_dir(dir) else { continue };
        for e in rd.flatten() {
            let Ok(name) = e.file_name().into_string() else { continue };
            let lower = name.to_lowercase();
            if !lower.ends_with(".luau")
                || !e.path().is_file()
                || is_ours(&lower)
                || KNOWN.iter().any(|k| lower.starts_with(k.scripts))
                || rest.iter().any(|m| m.scripts == lower)
            {
                continue;
            }
            let title = pretty(&name[..name.len() - ".luau".len()]);
            let full = first_comment(&e.path()).unwrap_or_else(|| format!("Mod instalado em scripts/{name}."));
            let pin = lower.contains("telepor");
            rest.push(ModCard {
                scripts: lower,
                plugins: String::new(),
                art: if pin { "teleporte" } else { "mod" },
                tag: if pin { "VIAGEM" } else { "MOD" },
                title,
                short: full.clone(),
                full,
                enabled,
                tone: "off",
                status: "",
            });
        }
    }
    rest.sort_by(|a, b| a.scripts.cmp(&b.scripts));
    out.extend(rest);
    for m in &mut out {
        (m.tone, m.status) = status(m, scripts_dir, loaded);
    }
    out
}

/// Cor e texto do estado no cartao.
fn status(card: &ModCard, scripts_dir: &Path, loaded: &[String]) -> (&'static str, &'static str) {
    let dir = plugins_dir(scripts_dir);
    if card.enabled {
        let waiting = files(&dir, &card.plugins, ".asi").iter().any(|f| !loaded.contains(f));
        return if waiting { ("mid", "Reinicie o jogo") } else { ("on", "Ligado") };
    }
    let only_plugin = files(&scripts_dir.join(".disabled"), &card.scripts, ".luau").is_empty();
    let still_in = files(&dir.join(".disabled"), &card.plugins, ".asi").iter().any(|f| loaded.contains(f));
    if only_plugin && still_in {
        ("mid", "Sai ao reiniciar")
    } else {
        ("off", "Desligado")
    }
}

/// Liga ou desliga movendo os arquivos. Se um falhar, os que ja foram voltam; nunca substitui um arquivo.
pub fn set_enabled(scripts_dir: &Path, card: &ModCard, on: bool) -> Result<(), String> {
    let pairs = [
        (scripts_dir.to_path_buf(), card.scripts.as_str(), ".luau"),
        (plugins_dir(scripts_dir), card.plugins.as_str(), ".asi"),
    ];
    let mut moves: Vec<(PathBuf, PathBuf)> = Vec::new();
    for (dir, key, ext) in pairs {
        let off = dir.join(".disabled");
        let (from, to) = if on { (off, dir) } else { (dir, off) };
        let names = files(&from, key, ext);
        if names.is_empty() {
            continue;
        }
        std::fs::create_dir_all(&to).map_err(|e| e.to_string())?;
        for n in names {
            let dest = to.join(&n);
            if dest.exists() {
                return Err(format!("já existe outro {n}"));
            }
            moves.push((from.join(&n), dest));
        }
    }
    if moves.is_empty() {
        return Err("arquivos do mod não encontrados".into());
    }
    for (i, (a, b)) in moves.iter().enumerate() {
        if let Err(e) = std::fs::rename(a, b) {
            for (x, y) in moves[..i].iter().rev() {
                let _ = std::fs::rename(y, x);
            }
            return Err(e.to_string());
        }
    }
    Ok(())
}

/// Cartoes dos mods conhecidos, para a previa do painel.
#[cfg(test)]
pub fn samples() -> Vec<crate::ui_render::ExtraSpec<'static>> {
    KNOWN
        .iter()
        .map(|k| crate::ui_render::ExtraSpec {
            key: "",
            art: k.art,
            tag: k.tag,
            title: k.title,
            short_desc: k.short,
            full_desc: k.full,
            accent_hex: "#ff2a6d",
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn game(name: &str) -> PathBuf {
        let root = std::env::temp_dir().join(format!("vw_mods_{name}_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("scripts")).unwrap();
        std::fs::create_dir_all(root.join("plugins")).unwrap();
        for (f, t) in [
            ("scripts/vicewaves.luau", "x"),
            ("scripts/smart_trunk.luau", "x"),
            ("scripts/vi_emotes.luau", "x"),
            ("scripts/meu_teleporte.luau", "--!strict\n-- Leva o jogador para a boate\nlocal a = 1"),
            ("scripts/notas.txt", "x"),
            ("plugins/vi-emotes-pose.asi", "x"),
            ("plugins/vise-menu.asi", "x"),
        ] {
            std::fs::write(root.join(f), t).unwrap();
        }
        root.join("scripts")
    }

    #[test]
    fn todo_cartao_tem_desenho() {
        let ids = crate::ui_render::EXTRAS_ITEMS.iter().map(|e| e.art).chain(KNOWN.iter().map(|k| k.art));
        for id in ids.chain(["teleporte", "mod"]) {
            assert_eq!(art(id).unwrap_or_else(|| panic!("sem desenho: {id}")).dimensions(), (440, 184));
        }
    }

    #[test]
    fn lista_so_os_outros_mods() {
        let s = game("lista");
        let l = scan(&s, &[]);
        assert_eq!(l.iter().map(|m| m.title.as_str()).collect::<Vec<_>>(), ["VI Emotes", "Meu teleporte"]);
        assert_eq!(l[1].full, "Leva o jogador para a boate");
        assert!(l.iter().all(|m| m.enabled));
        let _ = std::fs::remove_dir_all(s.parent().unwrap());
    }

    #[test]
    fn desliga_e_liga_sem_perder_nada() {
        let s = game("liga");
        let loaded = loaded_plugins(&s);
        assert_eq!(loaded, ["vi-emotes-pose.asi"]);
        let m = scan(&s, &loaded).remove(0);
        set_enabled(&s, &m, false).unwrap();
        assert!(!s.join("vi_emotes.luau").exists() && s.join(".disabled/vi_emotes.luau").exists());
        assert!(plugins_dir(&s).join("vise-menu.asi").exists());
        let m = scan(&s, &loaded).remove(0);
        assert!(!m.enabled);
        assert_eq!(m.status, "Desligado");
        set_enabled(&s, &m, true).unwrap();
        let m = scan(&s, &loaded).remove(0);
        assert_eq!(m.status, "Ligado");
        assert_eq!(scan(&s, &[]).remove(0).status, "Reinicie o jogo");
        let _ = std::fs::remove_dir_all(s.parent().unwrap());
    }

    #[test]
    fn nunca_substitui_arquivo() {
        let s = game("dobro");
        let loaded = loaded_plugins(&s);
        std::fs::create_dir_all(s.join(".disabled")).unwrap();
        std::fs::write(s.join(".disabled/vi_emotes.luau"), "outro").unwrap();
        let m = scan(&s, &loaded).remove(0);
        assert!(set_enabled(&s, &m, false).is_err());
        assert!(s.join("vi_emotes.luau").exists() && plugins_dir(&s).join("vi-emotes-pose.asi").exists());
        assert_eq!(std::fs::read_to_string(s.join(".disabled/vi_emotes.luau")).unwrap(), "outro");
        let _ = std::fs::remove_dir_all(s.parent().unwrap());
    }
}

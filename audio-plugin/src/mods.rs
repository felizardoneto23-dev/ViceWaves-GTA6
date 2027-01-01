//! Outros mods do jogador na aba "Extras & Mods" do F3: quais existem, o que fazem e ligar/desligar.
//! Ligar e desligar usa o jeito do proprio VISE: o arquivo vai para `.disabled` e volta. Nada e apagado.
//! Script (`.luau`) entra e sai com o jogo aberto; plugin (`.asi`) so quando o jogo abre de novo.
//! Mod que troca arquivos do jogo (`game_files`) leva esses arquivos junto para `mods/.disabled`, que o VISE ignora;
//! sem isso o jogo ficaria mudo, porque quem toca o som novo e o script. Vale quando o jogo abre de novo.
//! A lista so e lida ao abrir a aba, e os desenhos so sao abertos para pintar os cartoes da tela.

use image::RgbaImage;
use std::path::{Path, PathBuf};

macro_rules! arts {
    ($($id:literal),* $(,)?) => {
        &[$(($id, include_bytes!(concat!("../assets/extras/", $id, ".png")) as &[u8])),*]
    };
}

static ARTS: &[(&str, &[u8])] = arts![
    "clima", "ceu", "calor", "mapa", "login", "grave", "mala", "emotes", "tiro", "surf", "espelho", "cabelo", "barba",
    "teleporte", "mod", "cavalo", "carros", "painel", "casal",
];

/// Desenho do cartao (440x184). Aberto na hora de pintar: nada fica guardado na memoria.
pub fn art(id: &str) -> Option<RgbaImage> {
    let (_, png) = ARTS.iter().find(|(k, _)| *k == id)?;
    Some(image::load_from_memory(png).ok()?.to_rgba8())
}

type GameFiles = &'static [(&'static str, &'static str, &'static str)];

struct Known {
    /// Comeco do nome dos arquivos do mod, em minusculas.
    scripts: &'static str,
    plugins: &'static str,
    /// Arquivos do jogo que o mod troca, dentro de `mods/`: (pasta, comeco do nome, final do nome).
    game_files: GameFiles,
    /// Pasta inteira em `packages/` (mod no formato de pacote do VISE).
    package: &'static str,
    /// Nao vazio = nao da para desligar por aqui, e este e o motivo.
    fixed: &'static str,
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
        game_files: &[],
        package: "",
        fixed: "",
        art: "emotes",
        tag: "DANÇA",
        title: "VI Emotes",
        short: "Danças e gestos numa roda.",
        full: "Abre uma roda de danças e gestos com música. Quem estiver perto pode dançar junto com você.",
    },
    Known {
        scripts: "real_guns",
        plugins: "real_guns",
        game_files: &[
            ("audio/sfx/core.resident", "explosions", ".awc"),
            ("audio/sfx/core.resident", "gun_", ".awc"),
            ("audio/sfx/core.weapons", "gun_", ".awc"),
        ],
        package: "",
        fixed: "",
        art: "tiro",
        tag: "ARMAS",
        title: "Realistic Guns",
        short: "Tiros com som e eco reais.",
        full: "O som do tiro muda com a distância e as paredes, com fumaça no cano e nomes reais nas armas.",
    },
    Known {
        scripts: "surf",
        plugins: "surfnida",
        game_files: &[],
        package: "",
        fixed: "",
        art: "surf",
        tag: "SURF",
        title: "Surfnida",
        short: "Surfe de verdade nas ondas.",
        full: "Ondas grandes, prancha, manobras e outros surfistas nas praias de Leonida.",
    },
    Known {
        scripts: "mirror_tracker",
        plugins: "mirror.asi",
        game_files: &[],
        package: "",
        fixed: "",
        art: "espelho",
        tag: "VISUAL",
        title: "Mirror Styles",
        short: "Troque o visual no espelho.",
        full: "Cabelo, barba e maquiagem que você já comprou ficam de graça no espelho de casa.",
    },
    Known {
        scripts: "",
        plugins: "tie_up_hair",
        game_files: &[],
        package: "",
        fixed: "",
        art: "cabelo",
        tag: "CABELO",
        title: "Hair Control",
        short: "Prenda ou solte o cabelo.",
        full: "Prende ou solta o cabelo a qualquer hora, a pé, com uma tecla. O jogo respeita a sua escolha.",
    },
    Known {
        scripts: "naturalgrowth",
        plugins: "",
        game_files: &[],
        package: "",
        fixed: "",
        art: "barba",
        tag: "VISUAL",
        title: "Natural Growth",
        short: "Barba e cabelo crescem.",
        full: "A barba e o cabelo crescem com os dias do jogo. Para aparar, vá ao barbeiro ou ao espelho de casa.",
    },
    Known {
        scripts: "cavalo_vi",
        plugins: "",
        game_files: &[],
        package: "",
        fixed: "",
        art: "cavalo",
        tag: "CAVALO",
        title: "Cavalo",
        short: "Chame, monte e galope.",
        full: "Chame o cavalo com LB + direita e monte com Y. Com LB + apertar o analógico direito ele segue você a pé. No teclado: H, F e J.",
    },
    Known {
        scripts: "gta5cars",
        plugins: "",
        game_files: &[],
        package: "",
        fixed: "venda antes os carros dele que estão na garagem; a retirada é feita com o jogo fechado",
        art: "carros",
        tag: "CARROS",
        title: "V Cars",
        short: "Mais 13 carros nas ruas.",
        full: "Supercarros a mais no trânsito, sem tirar nenhum original. Este fica sempre ligado: desligar pela metade estragaria carro guardado.",
    },
    Known {
        scripts: "vicewaves_painel",
        plugins: "",
        game_files: &[],
        package: "",
        fixed: "",
        art: "painel",
        tag: "PAINEL",
        title: "Painel do carro",
        short: "Giro, marcha e velocidade.",
        full: "Conta-giros, marcha e velocidade com arte de corrida. São quatro estilos, no menu do VISE (Insert).",
    },
    Known {
        scripts: "",
        plugins: "",
        game_files: &[],
        package: "stable-relationship",
        fixed: "",
        art: "casal",
        tag: "CASAL",
        title: "Relacionamento estável",
        short: "A relação cai bem mais devagar.",
        full: "Jason e Lucia perdem 1 ponto por dia do jogo, e não 5 a cada 6 horas. O resto continua igual.",
    },
];

#[derive(Clone, Debug, PartialEq)]
pub struct ModCard {
    pub scripts: String,
    /// Vazio = o mod nao tem plugin.
    pub plugins: String,
    game_files: GameFiles,
    package: &'static str,
    fixed: &'static str,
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

/// Arquivos do jogo trocados pelo mod que existem em `root` (`mods` ou `mods/.disabled`), com a pasta de cada um.
fn replaced(root: &Path, list: GameFiles) -> Vec<String> {
    list.iter()
        .flat_map(|(dir, key, ext)| files(&root.join(dir), key, ext).into_iter().map(move |n| format!("{dir}/{n}")))
        .collect()
}

fn mods_dir(scripts_dir: &Path) -> PathBuf {
    scripts_dir.parent().unwrap_or(scripts_dir).join("mods")
}

fn packages_dir(scripts_dir: &Path) -> PathBuf {
    scripts_dir.parent().unwrap_or(scripts_dir).join("packages")
}

fn has_package(dir: &Path, id: &str) -> bool {
    !id.is_empty() && dir.join(id).join("vise.mod.json").is_file()
}

/// Plugins e arquivos trocados que estavam ligados quando o jogo abriu (os unicos que o jogo usa agora).
pub fn loaded_plugins(scripts_dir: &Path) -> Vec<String> {
    let dir = plugins_dir(scripts_dir);
    let game = mods_dir(scripts_dir);
    KNOWN
        .iter()
        .flat_map(|k| files(&dir, k.plugins, ".asi").into_iter().chain(replaced(&game, k.game_files)))
        .collect()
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
        let on = !files(&s_on, k.scripts, ".luau").is_empty() || !files(&p_on, k.plugins, ".asi").is_empty() || has_package(&packages_dir(scripts_dir), k.package);
        let off = !files(&s_off, k.scripts, ".luau").is_empty() || !files(&p_off, k.plugins, ".asi").is_empty() || has_package(&packages_dir(scripts_dir).join(".disabled"), k.package);
        if on || off {
            out.push(ModCard {
                scripts: k.scripts.into(),
                plugins: k.plugins.into(),
                game_files: k.game_files,
                package: k.package,
                fixed: k.fixed,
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
                || KNOWN.iter().any(|k| !k.scripts.is_empty() && lower.starts_with(k.scripts))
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
                game_files: &[],
                package: "",
                fixed: "",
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
    let (dir, game) = (plugins_dir(scripts_dir), mods_dir(scripts_dir));
    if card.enabled {
        let waiting = files(&dir, &card.plugins, ".asi")
            .iter()
            .chain(&replaced(&game, card.game_files))
            .any(|f| !loaded.contains(f));
        return if waiting { ("mid", "Reinicie o jogo") } else { ("on", "Ligado") };
    }
    let only_plugin = card.package.is_empty() && files(&scripts_dir.join(".disabled"), &card.scripts, ".luau").is_empty();
    let still_in = files(&dir.join(".disabled"), &card.plugins, ".asi").iter().any(|f| loaded.contains(f));
    let sounds_in = replaced(&game.join(".disabled"), card.game_files).iter().any(|f| loaded.contains(f));
    if sounds_in {
        ("mid", "Reinicie o jogo")
    } else if only_plugin && still_in {
        ("mid", "Sai ao reiniciar")
    } else {
        ("off", "Desligado")
    }
}

/// Liga ou desliga movendo os arquivos. Se um falhar, os que ja foram voltam; nunca substitui um arquivo.
pub fn set_enabled(scripts_dir: &Path, card: &ModCard, on: bool) -> Result<(), String> {
    if !card.fixed.is_empty() {
        return Err(card.fixed.into());
    }
    let (plugins, game) = (plugins_dir(scripts_dir), mods_dir(scripts_dir));
    let mut places = vec![
        (scripts_dir.to_path_buf(), scripts_dir.join(".disabled"), card.scripts.as_str(), ".luau"),
        (plugins.clone(), plugins.join(".disabled"), card.plugins.as_str(), ".asi"),
    ];
    places.extend(
        card.game_files.iter().map(|(dir, key, ext)| (game.join(dir), game.join(".disabled").join(dir), *key, *ext)),
    );
    let mut moves: Vec<(PathBuf, PathBuf)> = Vec::new();
    for (dir, off, key, ext) in places {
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
    if !card.package.is_empty() {
        let dir = packages_dir(scripts_dir);
        let off = dir.join(".disabled");
        let (from, to) = if on { (off, dir) } else { (dir, off) };
        if has_package(&from, card.package) {
            std::fs::create_dir_all(&to).map_err(|e| e.to_string())?;
            let dest = to.join(card.package);
            if dest.exists() {
                return Err(format!("já existe outro {}", card.package));
            }
            moves.push((from.join(card.package), dest));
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
    fn surf_e_um_cartao_so_e_cabelo_sem_script() {
        let s = game("surf");
        for f in ["surf.luau", "surf_beach.luau", "surf_crew.luau"] {
            std::fs::write(s.join(f), "x").unwrap();
        }
        for f in ["surfnida-update.asi", "tie_up_hair.asi"] {
            std::fs::write(plugins_dir(&s).join(f), "x").unwrap();
        }
        let loaded = loaded_plugins(&s);
        let titles = |l: &[ModCard]| l.iter().map(|m| m.title.clone()).collect::<Vec<_>>();
        let l = scan(&s, &loaded);
        assert_eq!(titles(&l), ["VI Emotes", "Surfnida", "Hair Control", "Meu teleporte"]);
        set_enabled(&s, &l[1], false).unwrap();
        assert!(s.join(".disabled/surf_crew.luau").exists() && !s.join("surf.luau").exists());
        set_enabled(&s, &l[2], false).unwrap();
        let l = scan(&s, &loaded);
        assert_eq!((l[1].status, l[2].status), ("Desligado", "Sai ao reiniciar"));
        assert!(l[3].enabled && s.join("vicewaves.luau").exists());
        let _ = std::fs::remove_dir_all(s.parent().unwrap());
    }

    #[test]
    fn armas_levam_os_sons_junto() {
        let s = game("armas");
        let sfx = mods_dir(&s).join("audio/sfx/core.weapons");
        std::fs::create_dir_all(&sfx).unwrap();
        std::fs::write(s.join("real_guns.luau"), "x").unwrap();
        std::fs::write(sfx.join("gun_shot.awc"), "tiro").unwrap();
        std::fs::write(sfx.join("outro_mod.awc"), "x").unwrap();
        let loaded = loaded_plugins(&s);
        let find = |loaded: &[String]| scan(&s, loaded).into_iter().find(|m| m.title == "Realistic Guns").unwrap();
        assert_eq!(find(&loaded).status, "Ligado");
        set_enabled(&s, &find(&loaded), false).unwrap();
        let off = mods_dir(&s).join(".disabled/audio/sfx/core.weapons/gun_shot.awc");
        assert!(off.exists() && !sfx.join("gun_shot.awc").exists() && sfx.join("outro_mod.awc").exists());
        assert_eq!(find(&loaded).status, "Reinicie o jogo");
        assert_eq!(find(&[]).status, "Desligado");
        set_enabled(&s, &find(&[]), true).unwrap();
        assert_eq!(std::fs::read_to_string(sfx.join("gun_shot.awc")).unwrap(), "tiro");
        assert_eq!(find(&[]).status, "Reinicie o jogo");
        assert_eq!(find(&loaded).status, "Ligado");
        let _ = std::fs::remove_dir_all(s.parent().unwrap());
    }

    #[test]
    fn pacote_inteiro_vai_e_volta_e_v_cars_nao_desliga() {
        let s = game("pacote");
        let pk = packages_dir(&s).join("stable-relationship");
        std::fs::create_dir_all(pk.join("scripts")).unwrap();
        std::fs::write(pk.join("vise.mod.json"), "{}").unwrap();
        std::fs::write(pk.join("scripts/main.luau"), "x").unwrap();
        for f in ["gta5cars.luau", "cavalo_vi.luau", "vicewaves_painel.luau"] {
            std::fs::write(s.join(f), "x").unwrap();
        }
        let find = |t: &str| scan(&s, &[]).into_iter().find(|m| m.title == t).unwrap();
        for t in ["Cavalo", "Painel do carro", "Relacionamento estável"] {
            assert_eq!(find(t).status, "Ligado", "{t}");
            set_enabled(&s, &find(t), false).unwrap();
            assert_eq!(find(t).status, "Desligado", "{t}");
        }
        assert!(!pk.exists() && packages_dir(&s).join(".disabled/stable-relationship/scripts/main.luau").exists());
        for t in ["Cavalo", "Painel do carro", "Relacionamento estável"] {
            set_enabled(&s, &find(t), true).unwrap();
            assert!(find(t).enabled, "{t}");
        }
        assert!(pk.join("scripts/main.luau").exists());
        assert!(set_enabled(&s, &find("V Cars"), false).is_err());
        assert!(s.join("gta5cars.luau").exists() && find("V Cars").enabled);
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

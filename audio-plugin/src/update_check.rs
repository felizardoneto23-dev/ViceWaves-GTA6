//! Aviso de nova versao do ViceWaves (GitHub Releases) + agendamento da atualizacao.
//!
//! * O plugin NAO tem biblioteca de rede: a consulta usa o `curl.exe` que ja vem no Windows 10/11,
//!   sem janela, em uma thread propria, no maximo 1 vez a cada [`CACHE_TTL_SECS`] (cache em disco).
//! * So consulta a API publica de releases do repositorio do mod. Nenhum dado do jogador e enviado
//!   (a requisicao leva apenas o nome do programa; o GitHub ve o IP, como em qualquer download).
//! * Desligar: criar o arquivo `scripts\vicewaves_sem_verificar_atualizacao.txt` (vazio).
//! * A atualizacao so roda DEPOIS que o jogo fecha (com o jogo aberto o `.asi` fica travado):
//!   um PowerShell oculto espera o processo do jogo terminar e abre o `Atualizar_ViceWaves.bat`.
//! * A musica (pack) nunca e baixada daqui; o link do pack nao fica no GitHub.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const RELEASES_API: &str = "https://api.github.com/repos/felizardoneto23-dev/ViceWaves-GTA6/releases/latest";
const CACHE_TTL_SECS: u64 = 6 * 60 * 60;
const FIRST_CHECK_DELAY: Duration = Duration::from_secs(20);
const OPT_OUT_FILE: &str = "vicewaves_sem_verificar_atualizacao.txt";
const UPDATER_BAT: &str = "Atualizar_ViceWaves.bat";

/// Tag da versao mais nova encontrada (ex.: `v0.4.3`), somente se for MAIOR que a instalada.
static AVAILABLE: Mutex<Option<String>> = Mutex::new(None);
static UPDATE_SCHEDULED: AtomicBool = AtomicBool::new(false);

/// `Some("v0.4.3")` quando existe versao nova no GitHub; `None` caso contrario.
pub fn available_tag() -> Option<String> {
    AVAILABLE.lock().unwrap_or_else(|p| p.into_inner()).clone()
}

fn set_available(tag: Option<String>) {
    *AVAILABLE.lock().unwrap_or_else(|p| p.into_inner()) = tag;
}

/// Aceita `v0.4.2`, `0.4.2`, `0.4.2-beta`, `0.4`: devolve `(maior, menor, correcao)`.
pub fn parse_version(s: &str) -> Option<(u32, u32, u32)> {
    let s = s.trim().trim_start_matches(['v', 'V']);
    let core = s.split(['-', '+', ' ']).next()?;
    let mut it = core.split('.');
    let major = it.next()?.parse().ok()?;
    let minor = it.next().map(|p| p.parse().ok()).unwrap_or(Some(0))?;
    let patch = it.next().map(|p| p.parse().ok()).unwrap_or(Some(0))?;
    Some((major, minor, patch))
}

pub fn is_newer(latest: &str, current: &str) -> bool {
    match (parse_version(latest), parse_version(current)) {
        (Some(l), Some(c)) => l > c,
        _ => false,
    }
}

/// Normaliza para exibir: so `[0-9A-Za-z.-]`, com um unico `v` na frente.
pub fn display_tag(tag: &str) -> String {
    let clean: String = tag
        .trim()
        .trim_start_matches(['v', 'V'])
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '.' || *c == '-')
        .take(16)
        .collect();
    format!("v{clean}")
}

/// Extrai `tag_name` da resposta de `/releases/latest`, ignorando rascunhos e pre-lancamentos.
pub fn latest_from_json(json: &str) -> Option<String> {
    let v: serde_json::Value = serde_json::from_str(json).ok()?;
    if v.get("draft").and_then(|d| d.as_bool()).unwrap_or(false)
        || v.get("prerelease").and_then(|d| d.as_bool()).unwrap_or(false)
    {
        return None;
    }
    let tag = v.get("tag_name")?.as_str()?.trim();
    parse_version(tag)?;
    Some(tag.to_string())
}

fn read_local_version(game_dir: &Path) -> Option<String> {
    let raw = std::fs::read_to_string(game_dir.join("vicewaves-version.txt")).ok()?;
    let line = raw.lines().next()?.trim().to_string();
    parse_version(&line)?;
    Some(line)
}

fn now_secs() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

fn cache_path(scripts_dir: &Path) -> PathBuf {
    scripts_dir.join(".data").join("vicewaves_update.json")
}

/// `(quando_foi_checado, tag)` gravados pela ultima consulta.
fn read_cache(path: &Path) -> Option<(u64, String)> {
    let v: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(path).ok()?).ok()?;
    Some((v.get("checked")?.as_u64()?, v.get("latest")?.as_str()?.to_string()))
}

fn write_cache(path: &Path, latest: &str) {
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let body = serde_json::json!({ "checked": now_secs(), "latest": latest }).to_string();
    // Cache e so otimizacao: se nao gravar, apenas consulta de novo na proxima abertura.
    let _ = std::fs::write(path, body);
}

fn cache_is_fresh(checked: u64, now: u64) -> bool {
    now >= checked && now - checked < CACHE_TTL_SECS
}

#[cfg(windows)]
fn no_window(cmd: &mut std::process::Command) -> &mut std::process::Command {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    cmd.creation_flags(CREATE_NO_WINDOW)
}

#[cfg(not(windows))]
fn no_window(cmd: &mut std::process::Command) -> &mut std::process::Command {
    cmd
}

fn system32(exe: &[&str]) -> PathBuf {
    let root = std::env::var_os("SystemRoot").unwrap_or_else(|| "C:\\Windows".into());
    let mut p = PathBuf::from(root);
    p.push("System32");
    for part in exe {
        p.push(part);
    }
    p
}

/// Pergunta ao GitHub qual e a ultima versao. `None` = sem rede / sem resposta valida (silencioso).
fn fetch_latest_tag() -> Option<String> {
    let mut cmd = std::process::Command::new(system32(&["curl.exe"]));
    cmd.args([
        "-sS",
        "-L",
        "--connect-timeout",
        "6",
        "-m",
        "12",
        "-H",
        "User-Agent: ViceWaves-UpdateCheck",
        "-H",
        "Accept: application/vnd.github+json",
        RELEASES_API,
    ]);
    let out = no_window(&mut cmd).output().ok()?;
    if !out.status.success() || out.stdout.len() > 256 * 1024 {
        return None;
    }
    latest_from_json(&String::from_utf8_lossy(&out.stdout))
}

/// Inicia a checagem em segundo plano (chamada uma vez no carregamento do plugin).
pub fn spawn_background(scripts_dir: &Path) {
    if scripts_dir.join(OPT_OUT_FILE).exists() {
        return;
    }
    let Some(game_dir) = scripts_dir.parent().map(Path::to_path_buf) else {
        return;
    };
    let scripts_dir = scripts_dir.to_path_buf();
    let _ = std::thread::Builder::new()
        .name("vicewaves-update-check".into())
        .spawn(move || {
            let Some(current) = read_local_version(&game_dir) else {
                return; // sem vicewaves-version.txt nao ha com o que comparar
            };
            let cache = cache_path(&scripts_dir);
            // O aviso aparece logo se o cache ja sabe de uma versao nova.
            let mut cached_fresh = false;
            if let Some((checked, latest)) = read_cache(&cache) {
                if is_newer(&latest, &current) {
                    set_available(Some(latest.clone()));
                }
                cached_fresh = cache_is_fresh(checked, now_secs());
            }
            if cached_fresh {
                return;
            }
            std::thread::sleep(FIRST_CHECK_DELAY); // nao disputa CPU/disco com o carregamento do jogo
            match fetch_latest_tag() {
                Some(latest) => {
                    write_cache(&cache, &latest);
                    set_available(if is_newer(&latest, &current) { Some(latest) } else { None });
                }
                None => {
                    // Sem internet ou GitHub fora do ar: tenta de novo na proxima abertura do jogo.
                }
            }
        });
}

fn ps_quote(s: &str) -> String {
    s.replace('\'', "''")
}

/// Agenda a atualizacao para DEPOIS que este jogo fechar. `Ok(true)` = agendada agora,
/// `Ok(false)` = ja estava agendada, `Err` = motivo legivel para mostrar ao jogador.
pub fn schedule_update_after_exit(scripts_dir: &Path) -> Result<bool, String> {
    if UPDATE_SCHEDULED.load(Ordering::Acquire) {
        return Ok(false);
    }
    let game_dir = scripts_dir.parent().ok_or("pasta do jogo nao encontrada")?;
    let bat = game_dir.join(UPDATER_BAT);
    if !bat.is_file() {
        return Err(format!("{UPDATER_BAT} nao encontrado na pasta do jogo"));
    }
    let ps = system32(&["WindowsPowerShell", "v1.0", "powershell.exe"]);
    let script = format!(
        "$p={}; while (Get-Process -Id $p -ErrorAction SilentlyContinue) {{ Start-Sleep -Seconds 2 }}; \
         Start-Sleep -Seconds 3; Start-Process -FilePath '{}' -WorkingDirectory '{}'",
        std::process::id(),
        ps_quote(&bat.to_string_lossy()),
        ps_quote(&game_dir.to_string_lossy()),
    );
    let mut cmd = std::process::Command::new(ps);
    cmd.args(["-NoProfile", "-NonInteractive", "-WindowStyle", "Hidden", "-Command", &script]);
    no_window(&mut cmd)
        .spawn()
        .map_err(|e| format!("nao consegui agendar: {e}"))?;
    UPDATE_SCHEDULED.store(true, Ordering::Release);
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_common_version_shapes() {
        assert_eq!(parse_version("v0.4.2"), Some((0, 4, 2)));
        assert_eq!(parse_version("0.4.2"), Some((0, 4, 2)));
        assert_eq!(parse_version(" V1.2 "), Some((1, 2, 0)));
        assert_eq!(parse_version("0.5.0-beta.1"), Some((0, 5, 0)));
        assert_eq!(parse_version("lixo"), None);
        assert_eq!(parse_version(""), None);
    }

    #[test]
    fn compares_numerically_not_alphabetically() {
        assert!(is_newer("v0.4.3", "0.4.2"));
        assert!(is_newer("v0.10.0", "0.9.9"), "0.10 e maior que 0.9");
        assert!(!is_newer("v0.4.2", "0.4.2"));
        assert!(!is_newer("v0.4.1", "0.4.2"), "versao mais velha nao avisa");
        assert!(!is_newer("???", "0.4.2"));
        assert!(!is_newer("v0.4.3", "???"), "sem versao local nao avisa");
    }

    #[test]
    fn extracts_tag_and_skips_drafts_and_prereleases() {
        assert_eq!(
            latest_from_json(r#"{"tag_name":"v0.4.3","draft":false,"prerelease":false}"#),
            Some("v0.4.3".into())
        );
        assert_eq!(latest_from_json(r#"{"tag_name":"v0.4.3","prerelease":true}"#), None);
        assert_eq!(latest_from_json(r#"{"tag_name":"v0.4.3","draft":true}"#), None);
        assert_eq!(latest_from_json(r#"{"message":"Not Found"}"#), None);
        assert_eq!(latest_from_json(r#"{"tag_name":"nao-e-versao"}"#), None);
        assert_eq!(latest_from_json("<html>erro</html>"), None);
    }

    #[test]
    fn display_tag_is_sanitized() {
        assert_eq!(display_tag("v0.4.3"), "v0.4.3");
        assert_eq!(display_tag("0.4.3"), "v0.4.3");
        assert_eq!(display_tag("v0.4.3|<x>"), "v0.4.3x");
        assert!(display_tag(&"9".repeat(100)).len() <= 17);
    }

    #[test]
    fn cache_expires_after_six_hours() {
        assert!(cache_is_fresh(1000, 1000 + 60));
        assert!(!cache_is_fresh(1000, 1000 + CACHE_TTL_SECS));
        assert!(!cache_is_fresh(5000, 1000), "relogio voltou: refaz a consulta");
    }

    #[test]
    fn powershell_quotes_are_escaped() {
        assert_eq!(ps_quote(r"C:\Jogos\it's here"), r"C:\Jogos\it''s here");
    }

    #[test]
    fn available_tag_roundtrip() {
        set_available(Some("v9.9.9".into()));
        assert_eq!(available_tag().as_deref(), Some("v9.9.9"));
        set_available(None);
        assert_eq!(available_tag(), None);
    }

    #[test]
    fn schedule_fails_cleanly_without_updater_bat() {
        let dir = std::env::temp_dir().join(format!("vw_upd_test_{}", std::process::id()));
        let scripts = dir.join("scripts");
        std::fs::create_dir_all(&scripts).unwrap();
        let err = schedule_update_after_exit(&scripts).unwrap_err();
        assert!(err.contains(UPDATER_BAT));
        let _ = std::fs::remove_dir_all(&dir);
    }
}

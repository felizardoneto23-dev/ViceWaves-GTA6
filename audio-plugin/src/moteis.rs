//! Complemento para o mod Motels em launchers que carregam o jogo fora da lista de modulos do
//! Windows (CNF). O Motels procura o jogo nessa lista e, sem achar, desiste. Aqui so as perguntas
//! que ELE faz ao Windows ganham o jogo na resposta. O arquivo do mod e o jogo nao sao mexidos, e
//! nada acontece quando o Motels nao esta instalado ou quando o jogo ja aparece na lista.

/// Endereco fixo do jogo e a data gravada no cabecalho da versao 1.0.2.1.
const TITLE: usize = 0x1_4000_0000;
const STAMP: u32 = 0x6AF7_83D4;

fn u32_at(b: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(b.get(at..at + 4)?.try_into().ok()?))
}

/// (tamanho da imagem, entrada) se o cabecalho e o do jogo que o Motels conhece.
fn title_header(head: &[u8]) -> Option<(u32, u32)> {
    if head.get(..2)? != b"MZ" {
        return None;
    }
    let pe = u32_at(head, 0x3C)? as usize;
    if pe > 0xE00 || head.get(pe..pe + 4)? != b"PE\0\0" || u32_at(head, pe + 8)? != STAMP {
        return None;
    }
    Some((u32_at(head, pe + 24 + 56)?, u32_at(head, pe + 24 + 16)?))
}

/// Poe o jogo no fim da lista que o Windows devolveu. `len` e `used` em enderecos.
fn add_title(list: &mut [usize], used: usize) -> usize {
    if used >= list.len() || list[..used].contains(&TITLE) {
        return used;
    }
    list[used] = TITLE;
    used + 1
}

#[cfg(windows)]
pub use win::start;

#[cfg(windows)]
mod win {
    use super::*;
    use std::ffi::c_void;
    use std::sync::atomic::{AtomicUsize, Ordering};

    type EnumFn = unsafe extern "system" fn(*mut c_void, *mut usize, u32, *mut u32) -> i32;
    type InfoFn = unsafe extern "system" fn(*mut c_void, usize, *mut ModuleInfo, u32) -> i32;

    #[repr(C)]
    struct ModuleInfo {
        base: usize,
        size: u32,
        entry: usize,
    }

    #[repr(C)]
    struct MemInfo {
        base: usize,
        alloc_base: usize,
        alloc_protect: u32,
        partition: u32,
        size: usize,
        state: u32,
        protect: u32,
        kind: u32,
        pad: u32,
    }

    #[link(name = "kernel32")]
    extern "system" {
        fn GetModuleHandleW(name: *const u16) -> usize;
        fn VirtualQuery(at: usize, info: *mut MemInfo, len: usize) -> usize;
        fn VirtualProtect(at: *mut c_void, size: usize, new: u32, old: *mut u32) -> i32;
        fn GetCurrentProcessId() -> u32;
        fn GetProcessId(process: *mut c_void) -> u32;
    }

    static ENUM: AtomicUsize = AtomicUsize::new(0);
    static INFO: AtomicUsize = AtomicUsize::new(0);

    fn readable(at: usize, len: usize) -> bool {
        let mut m: MemInfo = unsafe { std::mem::zeroed() };
        let got = unsafe { VirtualQuery(at, &mut m, std::mem::size_of::<MemInfo>()) };
        got != 0 && m.state == 0x1000 && m.protect & 0x101 == 0 && m.protect != 0 && at + len <= m.base + m.size
    }

    fn title() -> Option<(u32, u32)> {
        if !readable(TITLE, 0x1000) {
            return None;
        }
        title_header(unsafe { std::slice::from_raw_parts(TITLE as *const u8, 0x1000) })
    }

    unsafe extern "system" fn enum_modules(p: *mut c_void, list: *mut usize, bytes: u32, needed: *mut u32) -> i32 {
        let real: EnumFn = std::mem::transmute(ENUM.load(Ordering::Acquire));
        let ok = real(p, list, bytes, needed);
        if ok != 0 && !list.is_null() && !needed.is_null() && GetProcessId(p) == GetCurrentProcessId() && title().is_some() {
            let room = std::slice::from_raw_parts_mut(list, bytes as usize / 8);
            let used = *needed as usize / 8;
            if used < room.len() {
                *needed = (add_title(room, used) * 8) as u32;
            }
        }
        ok
    }

    unsafe extern "system" fn module_info(p: *mut c_void, module: usize, out: *mut ModuleInfo, bytes: u32) -> i32 {
        let real: InfoFn = std::mem::transmute(INFO.load(Ordering::Acquire));
        let ok = real(p, module, out, bytes);
        if ok != 0 || module != TITLE || out.is_null() || (bytes as usize) < std::mem::size_of::<ModuleInfo>() {
            return ok;
        }
        let Some((size, entry)) = title() else { return ok };
        *out = ModuleInfo { base: TITLE, size, entry: TITLE + entry as usize };
        1
    }

    /// Onde o modulo guarda o endereco de cada funcao do Windows que ele usa.
    unsafe fn slot(module: usize, wanted: &[u8]) -> Option<*mut usize> {
        let rd = |at: usize| *((module + at) as *const u32) as usize;
        let pe = rd(0x3C);
        let mut d = rd(pe + 24 + 112 + 8);
        if d == 0 {
            return None;
        }
        while rd(d + 12) != 0 {
            let (names, addrs) = (if rd(d) != 0 { rd(d) } else { rd(d + 16) }, rd(d + 16));
            let mut i = 0;
            loop {
                let n = *((module + names + i * 8) as *const u64);
                if n == 0 {
                    break;
                }
                if n >> 63 == 0 {
                    let s = std::ffi::CStr::from_ptr((module + n as usize + 2) as *const _);
                    if s.to_bytes() == wanted {
                        return Some((module + addrs + i * 8) as *mut usize);
                    }
                }
                i += 1;
            }
            d += 20;
        }
        None
    }

    unsafe fn swap(slot: *mut usize, new: usize, keep: &AtomicUsize) -> bool {
        keep.store(*slot, Ordering::Release);
        let mut old = 0;
        if VirtualProtect(slot as *mut c_void, 8, 0x04, &mut old) == 0 {
            return false;
        }
        (*(slot as *const AtomicUsize)).store(new, Ordering::Release);
        VirtualProtect(slot as *mut c_void, 8, old, &mut old);
        true
    }

    unsafe fn connect(module: usize) -> bool {
        let (Some(e), Some(i)) = (slot(module, b"K32EnumProcessModules"), slot(module, b"K32GetModuleInformation")) else {
            return false;
        };
        // A informacao primeiro: quem recebe a lista logo pergunta por ela.
        swap(i, module_info as *const () as usize, &INFO) && swap(e, enum_modules as *const () as usize, &ENUM)
    }

    /// Espera o Motels entrar (ele tenta por dois minutos) e o liga ao jogo uma vez.
    pub fn start(say: impl Fn(String) + Send + 'static) {
        let _ = std::thread::Builder::new().name("vicewaves-moteis".into()).spawn(move || {
            let name: Vec<u16> = "Motels.asi\0".encode_utf16().collect();
            for _ in 0..600 {
                let module = unsafe { GetModuleHandleW(name.as_ptr()) };
                if module != 0 {
                    if unsafe { connect(module) } {
                        say("ViceWaves moteis: o Motels agora encontra o jogo neste launcher".into());
                    } else {
                        say("ViceWaves moteis: esta versao do Motels e diferente; nada foi mudado".into());
                    }
                    return;
                }
                std::thread::sleep(std::time::Duration::from_millis(100));
            }
        });
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn finds_and_swaps_a_real_import() {
            let me = unsafe { GetModuleHandleW(std::ptr::null()) };
            let s = unsafe { slot(me, b"VirtualQuery") }.expect("o proprio teste usa VirtualQuery");
            let (before, keep) = (unsafe { *s }, AtomicUsize::new(0));
            assert!(unsafe { swap(s, before, &keep) });
            assert_eq!(keep.load(Ordering::Relaxed), before);
            assert!(unsafe { slot(me, b"NaoExisteMesmo") }.is_none());
            assert!(readable(me, 0x1000) && !readable(0x10, 8));
            assert_eq!(std::mem::size_of::<MemInfo>(), 48);
            assert_eq!(std::mem::size_of::<ModuleInfo>(), 24);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn head(stamp: u32) -> Vec<u8> {
        let mut b = vec![0u8; 0x1000];
        b[..2].copy_from_slice(b"MZ");
        b[0x3C] = 0x80;
        b[0x80..0x84].copy_from_slice(b"PE\0\0");
        b[0x88..0x8C].copy_from_slice(&stamp.to_le_bytes());
        b[0x80 + 24 + 16..0x80 + 24 + 20].copy_from_slice(&0x1234u32.to_le_bytes());
        b[0x80 + 24 + 56..0x80 + 24 + 60].copy_from_slice(&0xB06_E000u32.to_le_bytes());
        b
    }

    #[test]
    fn only_the_known_game_is_shown() {
        assert_eq!(title_header(&head(STAMP)), Some((0xB06_E000, 0x1234)));
        assert_eq!(title_header(&head(1)), None);
        assert_eq!(title_header(&[0; 0x1000]), None);
        let mut far = head(STAMP);
        far[0x3C..0x40].copy_from_slice(&u32::MAX.to_le_bytes());
        assert_eq!(title_header(&far), None);
    }

    #[test]
    fn the_game_enters_the_list_once() {
        let mut l = [7, 8, 0, 0];
        assert_eq!(add_title(&mut l, 2), 3);
        assert_eq!(l, [7, 8, TITLE, 0]);
        assert_eq!(add_title(&mut l, 3), 3);
        let mut full = [1, 2];
        assert_eq!(add_title(&mut full, 2), 2);
    }
}

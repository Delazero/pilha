//! "Iniciar com o Windows", pela chave `Run` do usuário.

use windows::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_SUCCESS, WIN32_ERROR};
use windows::Win32::System::Registry::{
    HKEY_CURRENT_USER, REG_SZ, RRF_RT_REG_BINARY, RRF_RT_REG_SZ, RegDeleteKeyValueW, RegGetValueW,
    RegSetKeyValueW,
};
use windows::core::{Error, HSTRING, Result, w};

const RUN: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";
/// Onde o Gerenciador de Tarefas guarda os apps de inicialização que o usuário desativou.
const APROVADOS: &str =
    "Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\StartupApproved\\Run";

pub fn ligado() -> bool {
    ligado_em(RUN, APROVADOS)
}

pub fn ligar(ligar: bool) -> Result<()> {
    ligar_em(RUN, APROVADOS, ligar)
}

/// Se o executável mudou de pasta, corrige o caminho registrado.
pub fn corrigir_caminho() {
    if ligado() && comando().is_ok_and(|atual| ler_texto(RUN).as_ref() != Some(&atual)) {
        let _ = ligar(true);
    }
}

fn comando() -> Result<String> {
    Ok(format!("\"{}\"", std::env::current_exe()?.display()))
}

fn ligado_em(run: &str, aprovados: &str) -> bool {
    ler_texto(run).is_some() && !desativado(aprovados)
}

fn ligar_em(run: &str, aprovados: &str, ligar: bool) -> Result<()> {
    if !ligar {
        return apagar(run);
    }
    let texto = HSTRING::from(comando()?);
    // O tamanho inclui o zero final.
    let bytes = (texto.len() + 1) * 2;
    let gravado = unsafe {
        RegSetKeyValueW(
            HKEY_CURRENT_USER,
            &HSTRING::from(run),
            w!("Pilha"),
            REG_SZ.0,
            Some(texto.as_ptr() as *const _),
            bytes as u32,
        )
    };
    conferir(gravado)?;
    // Sem isto, uma desativação antiga no Gerenciador de Tarefas continuaria valendo.
    apagar(aprovados)
}

fn apagar(chave: &str) -> Result<()> {
    match unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, &HSTRING::from(chave), w!("Pilha")) } {
        ERROR_FILE_NOT_FOUND => Ok(()),
        resultado => conferir(resultado),
    }
}

fn conferir(resultado: WIN32_ERROR) -> Result<()> {
    if resultado == ERROR_SUCCESS {
        Ok(())
    } else {
        Err(Error::from(resultado))
    }
}

fn ler_texto(chave: &str) -> Option<String> {
    let mut buf = [0u16; 1024];
    let mut tamanho = size_of_val(&buf) as u32;
    let resultado = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            &HSTRING::from(chave),
            w!("Pilha"),
            RRF_RT_REG_SZ,
            None,
            Some(buf.as_mut_ptr() as *mut _),
            Some(&mut tamanho),
        )
    };
    let fim = buf.iter().position(|&c| c == 0)?;
    (resultado == ERROR_SUCCESS).then(|| String::from_utf16_lossy(&buf[..fim]))
}

/// O primeiro byte é ímpar quando o usuário desativou o app no Gerenciador de Tarefas.
fn desativado(chave: &str) -> bool {
    let mut buf = [0u8; 64];
    let mut tamanho = buf.len() as u32;
    let resultado = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            &HSTRING::from(chave),
            w!("Pilha"),
            RRF_RT_REG_BINARY,
            None,
            Some(buf.as_mut_ptr() as *mut _),
            Some(&mut tamanho),
        )
    };
    resultado == ERROR_SUCCESS && buf[0] & 1 == 1
}

#[cfg(test)]
mod testes {
    use super::*;
    use windows::Win32::System::Registry::{REG_BINARY, RegDeleteTreeW};

    #[test]
    fn liga_desliga_e_respeita_o_gerenciador_de_tarefas() {
        // Chaves só do teste: a inicialização real do usuário não é tocada.
        let raiz = format!("Software\\PilhaTeste{}", std::process::id());
        let (run, aprovados) = (format!("{raiz}\\Run"), format!("{raiz}\\Aprovados"));

        assert!(!ligado_em(&run, &aprovados));
        ligar_em(&run, &aprovados, false).unwrap();
        ligar_em(&run, &aprovados, true).unwrap();
        assert!(ligado_em(&run, &aprovados));
        let registrado = ler_texto(&run).unwrap();
        assert!(registrado.starts_with('"') && registrado.ends_with(".exe\""));

        let desativar = [3u8, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
        let gravado = unsafe {
            RegSetKeyValueW(
                HKEY_CURRENT_USER,
                &HSTRING::from(aprovados.as_str()),
                w!("Pilha"),
                REG_BINARY.0,
                Some(desativar.as_ptr() as *const _),
                desativar.len() as u32,
            )
        };
        conferir(gravado).unwrap();
        assert!(!ligado_em(&run, &aprovados));
        ligar_em(&run, &aprovados, true).unwrap();
        assert!(ligado_em(&run, &aprovados));

        ligar_em(&run, &aprovados, false).unwrap();
        assert!(!ligado_em(&run, &aprovados));
        let _ = unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, &HSTRING::from(raiz)) };
    }
}

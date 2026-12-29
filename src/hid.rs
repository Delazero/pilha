//! Enumeração e leitura HID. Este módulo só lê: não há WriteFile nem HidD_SetFeature.
//! Adaptado do BatTray (MIT), ver THIRD_PARTY_LICENSES.md.

use std::ffi::c_void;
use std::io::Error;
use std::mem::{size_of, zeroed};
use std::ptr::{null, null_mut};
use std::time::Duration;

use windows_sys::Win32::Devices::HumanInterfaceDevice::{
    HIDD_ATTRIBUTES, HIDP_CAPS, HIDP_STATUS_SUCCESS, HidD_FlushQueue, HidD_FreePreparsedData,
    HidD_GetAttributes, HidD_GetFeature, HidD_GetHidGuid, HidD_GetPreparsedData, HidP_GetCaps,
};
use windows_sys::Win32::Foundation::{
    CloseHandle, ERROR_IO_PENDING, GENERIC_READ, HANDLE, INVALID_HANDLE_VALUE, WAIT_OBJECT_0,
    WAIT_TIMEOUT,
};
use windows_sys::Win32::Storage::FileSystem::{
    CreateFileW, FILE_FLAG_OVERLAPPED, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING, ReadFile,
};
use windows_sys::Win32::System::IO::{CancelIoEx, GetOverlappedResult, OVERLAPPED};
use windows_sys::Win32::System::Threading::{CreateEventW, WaitForSingleObject};
use windows_sys::core::GUID;

use crate::setupapi;

pub struct ColecaoHid {
    caminho: Vec<u16>,
    /// Caminho em minúsculas, para comparação.
    pub caminho_texto: String,
    pub vid: u16,
    pub pid: u16,
    pub usage_page: u16,
    pub usage: u16,
    pub tamanho_entrada: usize,
    tamanho_feature: usize,
    pub container: Option<String>,
}

pub struct Alca(HANDLE);

impl Alca {
    pub fn abrir(caminho: &[u16], acesso: u32, opcoes: u32) -> Result<Self, Error> {
        debug_assert_eq!(caminho.last(), Some(&0));
        let alca = unsafe {
            CreateFileW(
                caminho.as_ptr(),
                acesso,
                FILE_SHARE_READ | FILE_SHARE_WRITE,
                null(),
                OPEN_EXISTING,
                opcoes,
                null_mut(),
            )
        };
        if alca == INVALID_HANDLE_VALUE {
            return Err(Error::last_os_error());
        }
        Ok(Self(alca))
    }

    pub fn bruta(&self) -> HANDLE {
        self.0
    }
}

impl Drop for Alca {
    fn drop(&mut self) {
        unsafe { CloseHandle(self.0) };
    }
}

pub fn enumerar() -> Vec<ColecaoHid> {
    let mut classe: GUID = unsafe { zeroed() };
    unsafe { HidD_GetHidGuid(&mut classe) };
    setupapi::interfaces(&classe)
        .into_iter()
        .filter_map(|iface| {
            // Acesso 0 lê só metadados e funciona mesmo em mouses e teclados bloqueados.
            let alca = Alca::abrir(&iface.caminho, 0, 0).ok()?;
            let mut atributos: HIDD_ATTRIBUTES = unsafe { zeroed() };
            atributos.Size = size_of::<HIDD_ATTRIBUTES>() as u32;
            if !unsafe { HidD_GetAttributes(alca.0, &mut atributos) } {
                return None;
            }
            let caps = capacidades(&alca)?;
            Some(ColecaoHid {
                caminho_texto: setupapi::texto_utf16(&iface.caminho).to_lowercase(),
                caminho: iface.caminho,
                vid: atributos.VendorID,
                pid: atributos.ProductID,
                usage_page: caps.UsagePage,
                usage: caps.Usage,
                tamanho_entrada: caps.InputReportByteLength as usize,
                tamanho_feature: caps.FeatureReportByteLength as usize,
                container: iface.container,
            })
        })
        .collect()
}

fn capacidades(alca: &Alca) -> Option<HIDP_CAPS> {
    unsafe {
        let mut dados = zeroed();
        if !HidD_GetPreparsedData(alca.0, &mut dados) {
            return None;
        }
        let mut caps: HIDP_CAPS = zeroed();
        let status = HidP_GetCaps(dados, &mut caps);
        HidD_FreePreparsedData(dados);
        (status == HIDP_STATUS_SUCCESS).then_some(caps)
    }
}

impl ColecaoHid {
    pub fn abrir_leitor(&self) -> Result<Leitor, Error> {
        Alca::abrir(&self.caminho, GENERIC_READ, FILE_FLAG_OVERLAPPED).map(Leitor)
    }

    /// Lê um Feature Report. É um pedido de leitura, mas pode mudar o modo do aparelho.
    pub fn ler_feature(&self, id: u8, tamanho_minimo: usize) -> Result<Vec<u8>, Error> {
        let alca = Alca::abrir(&self.caminho, 0, 0)?;
        let mut buf = vec![0u8; self.tamanho_feature.max(tamanho_minimo)];
        buf[0] = id;
        let ok =
            unsafe { HidD_GetFeature(alca.0, buf.as_mut_ptr() as *mut c_void, buf.len() as u32) };
        if ok {
            Ok(buf)
        } else {
            Err(Error::last_os_error())
        }
    }
}

/// Memória de uma leitura em andamento. Fica no heap porque o driver escreve nela.
struct Pedido {
    overlapped: OVERLAPPED,
    buf: Vec<u8>,
}

impl Drop for Pedido {
    fn drop(&mut self) {
        unsafe { CloseHandle(self.overlapped.hEvent) };
    }
}

pub struct Leitor(Alca);

impl Leitor {
    pub fn esvaziar_fila(&self) {
        unsafe { HidD_FlushQueue(self.0.0) };
    }

    /// Lê um relatório de entrada. `Ok(None)` significa que o tempo acabou sem pacote.
    pub fn ler(&self, tamanho: usize, limite: Duration) -> Result<Option<Vec<u8>>, Error> {
        unsafe {
            let evento = CreateEventW(null(), 1, 0, null());
            if evento.is_null() {
                return Err(Error::last_os_error());
            }
            let mut buf = vec![0u8; tamanho];
            let destino = buf.as_mut_ptr();
            let pedido = Box::into_raw(Box::new(Pedido {
                overlapped: OVERLAPPED {
                    hEvent: evento,
                    ..zeroed()
                },
                buf,
            }));
            let overlapped = &raw mut (*pedido).overlapped;

            let imediato = ReadFile(self.0.0, destino, tamanho as u32, null_mut(), overlapped);
            if imediato == 0 {
                let erro = Error::last_os_error();
                if erro.raw_os_error() != Some(ERROR_IO_PENDING as i32) {
                    drop(Box::from_raw(pedido));
                    return Err(erro);
                }
                let espera = WaitForSingleObject(evento, limite.as_millis() as u32);
                if espera != WAIT_OBJECT_0 {
                    let erro = Error::last_os_error();
                    CancelIoEx(self.0.0, overlapped);
                    // Se o driver não confirmar o cancelamento, a memória é abandonada de
                    // propósito: liberá-la deixaria o driver escrever em memória alheia.
                    if WaitForSingleObject(evento, 1000) != WAIT_OBJECT_0 {
                        return Err(Error::other("o driver não respondeu ao cancelamento"));
                    }
                    drop(Box::from_raw(pedido));
                    return if espera == WAIT_TIMEOUT {
                        Ok(None)
                    } else {
                        Err(erro)
                    };
                }
            }

            let mut lidos = 0u32;
            let ok = GetOverlappedResult(self.0.0, overlapped, &mut lidos, 0);
            let erro = Error::last_os_error();
            let mut pedido = Box::from_raw(pedido);
            if ok == 0 {
                return Err(erro);
            }
            let mut buf = std::mem::take(&mut pedido.buf);
            buf.truncate(lidos as usize);
            Ok(Some(buf))
        }
    }
}

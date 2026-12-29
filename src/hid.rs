//! Enumeração e leitura HID. Este módulo só lê: não há WriteFile nem HidD_SetFeature.
//! Adaptado do BatTray (MIT), ver THIRD_PARTY_LICENSES.md.

use std::ffi::c_void;
use std::io::Error;
use std::mem::{size_of, zeroed};
use std::ptr::{null, null_mut};
use std::time::Duration;

use windows_sys::Win32::Devices::HumanInterfaceDevice::{
    HIDD_ATTRIBUTES, HIDP_BUTTON_CAPS, HIDP_CAPS, HIDP_REPORT_TYPE, HIDP_STATUS_SUCCESS,
    HIDP_VALUE_CAPS, HidD_FlushQueue, HidD_FreePreparsedData, HidD_GetAttributes, HidD_GetFeature,
    HidD_GetHidGuid, HidD_GetInputReport, HidD_GetPreparsedData, HidD_GetProductString,
    HidP_Feature, HidP_GetButtonCaps, HidP_GetCaps, HidP_GetUsageValue, HidP_GetUsages,
    HidP_GetValueCaps, HidP_Input, PHIDP_PREPARSED_DATA,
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
            let caps = Descritor::ler(&alca)?.capacidades()?;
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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Relatorio {
    Entrada,
    Feature,
}

impl Relatorio {
    fn bruto(self) -> HIDP_REPORT_TYPE {
        match self {
            Relatorio::Entrada => HidP_Input,
            Relatorio::Feature => HidP_Feature,
        }
    }
}

/// Um valor que o aparelho declara enviar.
#[derive(Debug, Clone)]
pub struct Campo {
    pub tipo: Relatorio,
    pub pagina: u16,
    pub uso: u16,
    /// ID do relatório que traz o campo; 0 quando o aparelho não numera os relatórios.
    pub relatorio: u8,
    /// Coleção interna do descritor onde o campo está.
    pub grupo: u16,
    pub minimo: i32,
    pub maximo: i32,
}

/// Descritor HID já interpretado pelo Windows: diz o que há em cada relatório.
pub struct Descritor(PHIDP_PREPARSED_DATA);

impl Drop for Descritor {
    fn drop(&mut self) {
        unsafe { HidD_FreePreparsedData(self.0) };
    }
}

impl Descritor {
    fn ler(alca: &Alca) -> Option<Self> {
        let mut dados = 0;
        unsafe { HidD_GetPreparsedData(alca.0, &mut dados) }.then_some(Self(dados))
    }

    fn capacidades(&self) -> Option<HIDP_CAPS> {
        let mut caps: HIDP_CAPS = unsafe { zeroed() };
        let status = unsafe { HidP_GetCaps(self.0, &mut caps) };
        (status == HIDP_STATUS_SUCCESS).then_some(caps)
    }

    pub fn valores(&self, tipo: Relatorio) -> Vec<Campo> {
        let Some(caps) = self.capacidades() else {
            return Vec::new();
        };
        let mut total = match tipo {
            Relatorio::Entrada => caps.NumberInputValueCaps,
            Relatorio::Feature => caps.NumberFeatureValueCaps,
        };
        if total == 0 {
            return Vec::new();
        }
        let mut lista = vec![HIDP_VALUE_CAPS::default(); total as usize];
        let status =
            unsafe { HidP_GetValueCaps(tipo.bruto(), lista.as_mut_ptr(), &mut total, self.0) };
        if status != HIDP_STATUS_SUCCESS {
            return Vec::new();
        }
        lista.truncate(total as usize);
        lista
            .iter()
            .flat_map(|c| {
                usos(c.IsRange, unsafe { c.Anonymous.Range.UsageMin }, unsafe {
                    c.Anonymous.Range.UsageMax
                })
                .map(|uso| Campo {
                    tipo,
                    pagina: c.UsagePage,
                    uso,
                    relatorio: c.ReportID,
                    grupo: c.LinkCollection,
                    minimo: c.LogicalMin,
                    maximo: c.LogicalMax,
                })
            })
            .collect()
    }

    /// Valor bruto do campo dentro de um relatório, que começa pelo ID.
    pub fn valor(&self, campo: &Campo, relatorio: &[u8]) -> Option<u32> {
        let mut valor = 0u32;
        let status = unsafe {
            HidP_GetUsageValue(
                campo.tipo.bruto(),
                campo.pagina,
                campo.grupo,
                campo.uso,
                &mut valor,
                self.0,
                relatorio.as_ptr(),
                relatorio.len() as u32,
            )
        };
        (status == HIDP_STATUS_SUCCESS).then_some(valor)
    }

    /// Botões (sinais de um bit) de uma página, no mesmo relatório de `campo`.
    pub fn botoes(&self, campo: &Campo, pagina: u16) -> Vec<u16> {
        let Some(caps) = self.capacidades() else {
            return Vec::new();
        };
        let mut total = match campo.tipo {
            Relatorio::Entrada => caps.NumberInputButtonCaps,
            Relatorio::Feature => caps.NumberFeatureButtonCaps,
        };
        if total == 0 {
            return Vec::new();
        }
        let mut lista = vec![HIDP_BUTTON_CAPS::default(); total as usize];
        let status = unsafe {
            HidP_GetButtonCaps(campo.tipo.bruto(), lista.as_mut_ptr(), &mut total, self.0)
        };
        if status != HIDP_STATUS_SUCCESS {
            return Vec::new();
        }
        lista.truncate(total as usize);
        lista
            .iter()
            .filter(|c| c.UsagePage == pagina && c.ReportID == campo.relatorio)
            .flat_map(|c| {
                usos(c.IsRange, unsafe { c.Anonymous.Range.UsageMin }, unsafe {
                    c.Anonymous.Range.UsageMax
                })
            })
            .collect()
    }

    /// Botões da página que estão ligados no relatório.
    pub fn ligados(&self, campo: &Campo, pagina: u16, relatorio: &mut [u8]) -> Vec<u16> {
        let mut lista = [0u16; 64];
        let mut total = lista.len() as u32;
        let status = unsafe {
            HidP_GetUsages(
                campo.tipo.bruto(),
                pagina,
                0, // todas as coleções
                lista.as_mut_ptr(),
                &mut total,
                self.0,
                relatorio.as_mut_ptr(),
                relatorio.len() as u32,
            )
        };
        if status != HIDP_STATUS_SUCCESS {
            return Vec::new();
        }
        lista[..(total as usize).min(lista.len())].to_vec()
    }
}

/// Sem faixa, o Windows guarda o uso único na mesma posição de `UsageMin`.
fn usos(faixa: bool, minimo: u16, maximo: u16) -> std::ops::RangeInclusive<u16> {
    minimo..=if faixa { maximo } else { minimo }
}

impl ColecaoHid {
    pub fn abrir_leitor(&self) -> Result<Leitor, Error> {
        Alca::abrir(&self.caminho, GENERIC_READ, FILE_FLAG_OVERLAPPED).map(Leitor)
    }

    pub fn por_bluetooth(&self) -> bool {
        // 00001124 é o serviço HID do Bluetooth clássico; 00001812, o do Bluetooth LE.
        ["00001124-", "00001812-", "bth"]
            .iter()
            .any(|parte| self.caminho_texto.contains(parte))
    }

    pub fn nome(&self) -> Option<String> {
        let alca = Alca::abrir(&self.caminho, 0, 0).ok()?;
        let mut buf = [0u16; 127];
        let ok = unsafe {
            HidD_GetProductString(
                alca.0,
                buf.as_mut_ptr() as *mut c_void,
                size_of_val(&buf) as u32,
            )
        };
        Some(setupapi::texto_utf16(&buf)).filter(|nome| ok && !nome.is_empty())
    }

    pub fn descritor(&self) -> Option<Descritor> {
        Descritor::ler(&Alca::abrir(&self.caminho, 0, 0).ok()?)
    }

    /// Pede ao aparelho o relatório atual, sem esperar que ele o envie.
    pub fn pedir(&self, tipo: Relatorio, id: u8) -> Result<Vec<u8>, Error> {
        if tipo == Relatorio::Feature {
            return self.ler_feature(id, 1);
        }
        let alca = Alca::abrir(&self.caminho, 0, 0)?;
        let mut buf = vec![0u8; self.tamanho_entrada.max(1)];
        buf[0] = id;
        let ok = unsafe {
            HidD_GetInputReport(alca.0, buf.as_mut_ptr() as *mut c_void, buf.len() as u32)
        };
        if ok {
            Ok(buf)
        } else {
            Err(Error::last_os_error())
        }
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

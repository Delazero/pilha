//! Acesso à SetupAPI: enumeração de dispositivos e leitura de propriedades.
//! Adaptado do BatTray (MIT), ver THIRD_PARTY_LICENSES.md.

use std::mem::{size_of, zeroed};
use std::ptr::{null, null_mut};

use windows_sys::Win32::Devices::DeviceAndDriverInstallation::{
    DIGCF_ALLCLASSES, DIGCF_DEVICEINTERFACE, DIGCF_PRESENT, HDEVINFO, SP_DEVICE_INTERFACE_DATA,
    SP_DEVICE_INTERFACE_DETAIL_DATA_W, SP_DEVINFO_DATA, SetupDiDestroyDeviceInfoList,
    SetupDiEnumDeviceInfo, SetupDiEnumDeviceInterfaces, SetupDiGetClassDevsW,
    SetupDiGetDeviceInstanceIdW, SetupDiGetDeviceInterfaceDetailW, SetupDiGetDevicePropertyW,
};
use windows_sys::Win32::Devices::Properties::DEVPKEY_Device_ContainerId;
use windows_sys::Win32::Foundation::DEVPROPKEY;
use windows_sys::core::GUID;

/// `{00000000-0000-0000-FFFF-FFFFFFFFFFFF}`
const INTERNO: [u8; 16] = [
    0, 0, 0, 0, 0, 0, 0, 0, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF,
];

pub struct ListaDispositivos(HDEVINFO);

impl Drop for ListaDispositivos {
    fn drop(&mut self) {
        unsafe { SetupDiDestroyDeviceInfoList(self.0) };
    }
}

pub struct Interface {
    /// Caminho em UTF-16, terminado em zero.
    pub caminho: Vec<u16>,
    pub container: Option<String>,
}

impl ListaDispositivos {
    fn abrir(classe: *const GUID, opcoes: u32) -> Option<Self> {
        let lista = unsafe { SetupDiGetClassDevsW(classe, null(), null_mut(), opcoes) };
        (lista != -1).then_some(Self(lista))
    }

    pub fn todos_presentes() -> Option<Self> {
        Self::abrir(null(), DIGCF_PRESENT | DIGCF_ALLCLASSES)
    }

    pub fn dispositivo(&self, indice: u32) -> Option<SP_DEVINFO_DATA> {
        let mut no: SP_DEVINFO_DATA = unsafe { zeroed() };
        no.cbSize = size_of::<SP_DEVINFO_DATA>() as u32;
        (unsafe { SetupDiEnumDeviceInfo(self.0, indice, &mut no) } != 0).then_some(no)
    }

    pub fn id_instancia(&self, no: &SP_DEVINFO_DATA) -> Option<String> {
        let mut buf = [0u16; 512];
        let ok = unsafe {
            SetupDiGetDeviceInstanceIdW(self.0, no, buf.as_mut_ptr(), buf.len() as u32, null_mut())
        };
        (ok != 0).then(|| texto_utf16(&buf))
    }

    /// Devolve os bytes da propriedade, ou `None` se ela não existir.
    fn propriedade(&self, no: &SP_DEVINFO_DATA, chave: &DEVPROPKEY) -> Option<Vec<u8>> {
        let mut buf = vec![0u8; 1024];
        let (mut tipo, mut tamanho) = (0u32, 0u32);
        let ok = unsafe {
            SetupDiGetDevicePropertyW(
                self.0,
                no,
                chave,
                &mut tipo,
                buf.as_mut_ptr(),
                buf.len() as u32,
                &mut tamanho,
                0,
            )
        };
        if ok == 0 {
            return None;
        }
        buf.truncate(tamanho as usize);
        Some(buf)
    }

    pub fn prop_byte(&self, no: &SP_DEVINFO_DATA, chave: &DEVPROPKEY) -> Option<u8> {
        match self.propriedade(no, chave)?.as_slice() {
            [valor] => Some(*valor),
            _ => None,
        }
    }

    pub fn prop_u32(&self, no: &SP_DEVINFO_DATA, chave: &DEVPROPKEY) -> Option<u32> {
        let bytes = self.propriedade(no, chave)?;
        Some(u32::from_le_bytes(bytes.try_into().ok()?))
    }

    pub fn prop_texto(&self, no: &SP_DEVINFO_DATA, chave: &DEVPROPKEY) -> Option<String> {
        let largos: Vec<u16> = self
            .propriedade(no, chave)?
            .chunks_exact(2)
            .map(|par| u16::from_le_bytes([par[0], par[1]]))
            .collect();
        Some(texto_utf16(&largos)).filter(|texto| !texto.is_empty())
    }

    pub fn container(&self, no: &SP_DEVINFO_DATA) -> Option<String> {
        let bytes = self.propriedade(no, &DEVPKEY_Device_ContainerId)?;
        let bytes: [u8; 16] = bytes.try_into().ok()?;
        // Valor que o Windows dá a tudo que é interno do computador: não separa aparelhos.
        if bytes == INTERNO {
            return None;
        }
        Some(bytes.iter().map(|byte| format!("{byte:02x}")).collect())
    }
}

/// Lista as interfaces presentes de uma classe (HID, serviço GATT etc.).
pub fn interfaces(classe: &GUID) -> Vec<Interface> {
    let mut saida = Vec::new();
    let Some(lista) = ListaDispositivos::abrir(classe, DIGCF_PRESENT | DIGCF_DEVICEINTERFACE)
    else {
        return saida;
    };
    for indice in 0.. {
        unsafe {
            let mut iface: SP_DEVICE_INTERFACE_DATA = zeroed();
            iface.cbSize = size_of::<SP_DEVICE_INTERFACE_DATA>() as u32;
            if SetupDiEnumDeviceInterfaces(lista.0, null(), classe, indice, &mut iface) == 0 {
                break;
            }

            let mut tamanho = 0u32;
            SetupDiGetDeviceInterfaceDetailW(
                lista.0,
                &iface,
                null_mut(),
                0,
                &mut tamanho,
                null_mut(),
            );
            if (tamanho as usize) < size_of::<SP_DEVICE_INTERFACE_DETAIL_DATA_W>() {
                continue;
            }

            // Vec<u32> garante o alinhamento exigido pela estrutura.
            let mut bruto = vec![0u32; (tamanho as usize).div_ceil(4)];
            let detalhe = bruto.as_mut_ptr() as *mut SP_DEVICE_INTERFACE_DETAIL_DATA_W;
            (*detalhe).cbSize = size_of::<SP_DEVICE_INTERFACE_DETAIL_DATA_W>() as u32;
            let mut no: SP_DEVINFO_DATA = zeroed();
            no.cbSize = size_of::<SP_DEVINFO_DATA>() as u32;
            if SetupDiGetDeviceInterfaceDetailW(
                lista.0,
                &iface,
                detalhe,
                tamanho,
                null_mut(),
                &mut no,
            ) == 0
            {
                continue;
            }

            // O caminho começa logo depois de cbSize.
            let mut caminho: Vec<u16> = bruto[1..]
                .iter()
                .flat_map(|par| [*par as u16, (*par >> 16) as u16])
                .take_while(|&letra| letra != 0)
                .collect();
            caminho.push(0);
            saida.push(Interface {
                caminho,
                container: lista.container(&no),
            });
        }
    }
    saida
}

pub fn texto_utf16(buf: &[u16]) -> String {
    let fim = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    String::from_utf16_lossy(&buf[..fim]).trim().to_string()
}

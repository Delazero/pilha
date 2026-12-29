//! Aparelhos Bluetooth que informam a bateria ao Windows.
//! Adaptado do BatTray (MIT), ver THIRD_PARTY_LICENSES.md.

use std::collections::BTreeMap;
use std::mem::{offset_of, zeroed};
use std::ptr::{null, null_mut};

use windows_sys::Win32::Devices::Bluetooth::{
    BLUETOOTH_GATT_FLAG_FORCE_READ_FROM_DEVICE, BLUETOOTH_GATT_FLAG_NONE,
    BTH_LE_GATT_CHARACTERISTIC, BTH_LE_GATT_CHARACTERISTIC_VALUE,
    BluetoothGATTGetCharacteristicValue, BluetoothGATTGetCharacteristics,
};
use windows_sys::Win32::Devices::Properties::{
    DEVPKEY_Device_DeviceDesc, DEVPKEY_Device_FriendlyName,
};
use windows_sys::Win32::Foundation::{DEVPROPKEY, GENERIC_READ};
use windows_sys::core::GUID;

use crate::dualsense;
use crate::hid::Alca;
use crate::modelo::{Aparelho, Carga, Conexao, Leitura, Tipo};
use crate::setupapi::{self, ListaDispositivos};

const CHAVE_BATERIA: DEVPROPKEY = DEVPROPKEY {
    fmtid: GUID::from_u128(0x104EA319_6EE2_4701_BD47_8DDBF425BBE5),
    pid: 2,
};
const CHAVE_CONECTADO: DEVPROPKEY = DEVPROPKEY {
    fmtid: GUID::from_u128(0x83DA6326_97A6_4088_9453_A1923F573B29),
    pid: 15,
};
const CHAVE_CLASSE: DEVPROPKEY = DEVPROPKEY {
    fmtid: GUID::from_u128(0x2BD67D8B_8BEB_48D5_87E0_6CDA3428040A),
    pid: 10,
};
const SERVICO_BATERIA: GUID = GUID::from_u128(0x0000180F_0000_1000_8000_00805F9B34FB);
const CARACTERISTICA_BATERIA: u16 = 0x2A19;

/// O que um nó do Windows informa. Um mesmo aparelho tem vários.
#[derive(Default)]
struct No {
    container: String,
    /// Só o nó principal (`DEV_`) traz o nome do aparelho.
    nome: Option<String>,
    conectado: bool,
    bateria: Option<u8>,
    classe: Option<u32>,
}

/// Inclui também os aparelhos sem bateria; quem chama decide o que mostrar.
pub fn ler() -> Vec<Aparelho> {
    let mut grupos = agrupar(ler_nos());
    let falta_gatt = |grupo: &No| grupo.conectado && grupo.bateria.is_none();
    if grupos.iter().any(falta_gatt) {
        for iface in setupapi::interfaces(&SERVICO_BATERIA) {
            let grupo = grupos
                .iter_mut()
                .find(|g| Some(&g.container) == iface.container.as_ref() && falta_gatt(g));
            if let Some(grupo) = grupo {
                grupo.bateria = ler_gatt(&iface.caminho);
            }
        }
    }
    grupos.into_iter().filter_map(converter).collect()
}

/// Junta os nós de mesmo `ContainerId`: a bateria pode estar em um e a conexão em outro.
fn agrupar(nos: Vec<No>) -> Vec<No> {
    let mut grupos: BTreeMap<String, No> = BTreeMap::new();
    for no in nos {
        let grupo = grupos.entry(no.container.clone()).or_default();
        grupo.container = no.container;
        grupo.conectado |= no.conectado;
        grupo.nome = grupo.nome.take().or(no.nome);
        grupo.bateria = grupo.bateria.or(no.bateria);
        grupo.classe = grupo.classe.or(no.classe);
    }
    grupos.into_values().collect()
}

fn converter(grupo: No) -> Option<Aparelho> {
    // Sem o nó principal não é um aparelho pareado.
    let nome_windows = grupo.nome?;
    let mut observacoes = Vec::new();
    if let (false, Some(valor)) = (grupo.conectado, grupo.bateria) {
        observacoes.push(format!(
            "o Windows guarda {valor}% de uma conexão anterior; não é leitura atual"
        ));
    }
    let (id, nome) = match dualsense::pelo_nome(&nome_windows) {
        Some((id, nome)) => (id.to_string(), nome.to_string()),
        None => (format!("bt:{}", grupo.container), nome_windows),
    };
    Some(Aparelho {
        id,
        tipo: classificar(&nome, grupo.classe),
        nome,
        conexao: Conexao::Bluetooth,
        conectado: grupo.conectado,
        leitura: grupo
            .bateria
            .filter(|_| grupo.conectado)
            .map(|porcentagem| Leitura {
                porcentagem,
                carga: Carga::Desconhecida,
            }),
        dormindo: false,
        container: Some(grupo.container),
        bytes: None,
        observacoes,
    })
}

fn ler_nos() -> Vec<No> {
    let Some(lista) = ListaDispositivos::todos_presentes() else {
        return Vec::new();
    };
    (0..)
        .map_while(|indice| lista.dispositivo(indice))
        .filter_map(|no| {
            let id = lista.id_instancia(&no)?.to_uppercase();
            if !["BTHENUM\\", "BTHHFENUM\\", "BTHLE\\", "BTHLEDEVICE\\"]
                .iter()
                .any(|prefixo| id.starts_with(prefixo))
            {
                return None;
            }
            let principal = id.starts_with("BTHENUM\\DEV_") || id.starts_with("BTHLE\\DEV_");
            Some(No {
                container: lista.container(&no)?,
                nome: principal
                    .then(|| {
                        lista
                            .prop_texto(&no, &DEVPKEY_Device_FriendlyName)
                            .or_else(|| lista.prop_texto(&no, &DEVPKEY_Device_DeviceDesc))
                    })
                    .flatten(),
                conectado: lista
                    .prop_byte(&no, &CHAVE_CONECTADO)
                    .is_some_and(|v| v != 0),
                bateria: lista.prop_byte(&no, &CHAVE_BATERIA).filter(|&v| v <= 100),
                classe: lista.prop_u32(&no, &CHAVE_CLASSE).filter(|&c| c != 0),
            })
        })
        .collect()
}

fn classificar(nome: &str, classe: Option<u32>) -> Tipo {
    if let Some(classe) = classe {
        let principal = (classe >> 8) & 0x1F;
        let secundaria = (classe >> 2) & 0x3F;
        match (principal, secundaria) {
            (0x02, _) => return Tipo::Celular,
            (0x04, 0x05) => return Tipo::Caixa,
            (0x04, 0x01 | 0x06) => return Tipo::Fone,
            (0x05, s) if matches!(s & 0x0F, 1 | 2) => return Tipo::Controle,
            (0x05, s) if s >> 4 == 2 => return Tipo::Mouse,
            (0x05, s) if s >> 4 == 1 => return Tipo::Teclado,
            _ => {}
        }
    }
    let nome = nome.to_lowercase();
    let contem = |partes: &[&str]| partes.iter().any(|parte| nome.contains(parte));
    if contem(&["mouse"]) {
        Tipo::Mouse
    } else if contem(&["dualsense", "dualshock", "controller", "gamepad", "xbox"]) {
        Tipo::Controle
    } else if contem(&["keyboard", "teclado"]) {
        Tipo::Teclado
    } else if contem(&[
        "qcy",
        "buds",
        "airpods",
        "headphone",
        "headset",
        "earphone",
        "fone",
    ]) {
        Tipo::Fone
    } else if contem(&[
        "jbl go",
        "jbl flip",
        "jbl clip",
        "jbl charge",
        "speaker",
        "soundbar",
    ]) {
        Tipo::Caixa
    } else {
        Tipo::Outro
    }
}

/// Lê a característica 0x2A19 direto do aparelho, sem usar o valor guardado pelo Windows.
fn ler_gatt(caminho: &[u16]) -> Option<u8> {
    let alca = Alca::abrir(caminho, GENERIC_READ, 0).ok()?;
    unsafe {
        let mut total = 0u16;
        BluetoothGATTGetCharacteristics(
            alca.bruta(),
            null(),
            0,
            null_mut(),
            &mut total,
            BLUETOOTH_GATT_FLAG_NONE,
        );
        if total == 0 {
            return None;
        }
        let mut lista = vec![zeroed::<BTH_LE_GATT_CHARACTERISTIC>(); total as usize];
        let status = BluetoothGATTGetCharacteristics(
            alca.bruta(),
            null(),
            total,
            lista.as_mut_ptr(),
            &mut total,
            BLUETOOTH_GATT_FLAG_NONE,
        );
        if status != 0 {
            return None;
        }
        let bateria = lista.iter().take(total as usize).find(|c| {
            c.CharacteristicUuid.IsShortUuid
                && c.CharacteristicUuid.Value.ShortUuid == CARACTERISTICA_BATERIA
                && c.IsReadable
        })?;

        // Espaço de sobra para a estrutura e o valor; u32 garante o alinhamento.
        let mut buf = [0u32; 32];
        let valor = buf.as_mut_ptr() as *mut BTH_LE_GATT_CHARACTERISTIC_VALUE;
        let status = BluetoothGATTGetCharacteristicValue(
            alca.bruta(),
            bateria,
            size_of_val(&buf) as u32,
            valor,
            null_mut(),
            BLUETOOTH_GATT_FLAG_FORCE_READ_FROM_DEVICE,
        );
        if status != 0 || (*valor).DataSize == 0 {
            return None;
        }
        let byte = *(valor as *const u8).add(offset_of!(BTH_LE_GATT_CHARACTERISTIC_VALUE, Data));
        (byte <= 100).then_some(byte)
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    fn no(container: &str) -> No {
        No {
            container: container.into(),
            ..Default::default()
        }
    }

    fn aparelhos(nos: Vec<No>) -> Vec<Aparelho> {
        agrupar(nos).into_iter().filter_map(converter).collect()
    }

    #[test]
    fn junta_bateria_e_conexao_de_nos_diferentes() {
        let lista = aparelhos(vec![
            No {
                bateria: Some(60),
                ..no("fone")
            },
            No {
                nome: Some("QCY T43".into()),
                conectado: true,
                classe: Some(0x240404),
                ..no("fone")
            },
            No {
                nome: Some("JBL Go".into()),
                conectado: true,
                ..no("caixa")
            },
        ]);
        assert_eq!(lista.len(), 2);
        let caixa = lista.iter().find(|a| a.nome == "JBL Go").unwrap();
        assert_eq!((caixa.tipo, caixa.leitura), (Tipo::Caixa, None));
        let fone = lista.iter().find(|a| a.nome == "QCY T43").unwrap();
        assert_eq!(fone.tipo, Tipo::Fone);
        assert!(fone.conectado);
        assert_eq!(fone.leitura.unwrap().porcentagem, 60);
    }

    #[test]
    fn bateria_guardada_de_desconectado_nao_e_leitura() {
        let lista = aparelhos(vec![No {
            nome: Some("QCY T43".into()),
            bateria: Some(60),
            ..no("fone")
        }]);
        assert!(!lista[0].conectado);
        assert_eq!(lista[0].leitura, None);
    }

    #[test]
    fn grupo_sem_no_principal_e_ignorado() {
        let lista = aparelhos(vec![No {
            conectado: true,
            bateria: Some(60),
            ..no("servico")
        }]);
        assert!(lista.is_empty());
    }
}

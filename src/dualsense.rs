//! DualSense e DualSense Edge, por USB e Bluetooth.
//! Protocolo conforme o BatTray (MIT), ver THIRD_PARTY_LICENSES.md.

use std::io::Error;
use std::time::{Duration, Instant};

use crate::hid::{ColecaoHid, Leitor};
use crate::modelo::{Aparelho, Carga, Conexao, Leitura, Tipo};

const PID_DUALSENSE: u16 = 0x0CE6;
const PID_EDGE: u16 = 0x0DF2;

const PADRAO: (&str, &str) = ("dualsense", "DualSense");
const EDGE: (&str, &str) = ("dualsense-edge", "DualSense Edge");

/// Reconhece o controle pelo nome Bluetooth e devolve o mesmo id e nome da leitura HID.
pub fn pelo_nome(nome: &str) -> Option<(&'static str, &'static str)> {
    let nome = nome.to_lowercase();
    if !nome.contains("dualsense") {
        None
    } else if nome.contains("edge") {
        Some(EDGE)
    } else {
        Some(PADRAO)
    }
}

/// Onde a bateria fica em cada conexão. Os índices contam o ID do relatório como byte 0.
struct Formato {
    id: u8,
    tamanho: usize,
    byte_bateria: usize,
}

const USB: Formato = Formato {
    id: 0x01,
    tamanho: 64,
    byte_bateria: 53,
};
const BLUETOOTH: Formato = Formato {
    id: 0x31,
    tamanho: 78,
    byte_bateria: 54,
};

pub fn reconhece(hid: &ColecaoHid) -> bool {
    hid.vid == 0x054C
        && matches!(hid.pid, PID_DUALSENSE | PID_EDGE)
        && hid.usage_page == 0x0001
        && hid.usage == 0x0005
}

fn decodificar(byte: u8) -> Option<Leitura> {
    let nivel = byte & 0x0F;
    let (porcentagem, carga) = match byte >> 4 {
        2 => (100, Carga::Cheio),
        // Nível acima de 10 não existe no protocolo.
        _ if nivel > 10 => return None,
        estado => (
            (nivel * 10 + 5).min(100),
            match estado {
                0 => Carga::Descarregando,
                1 => Carga::Carregando,
                _ => Carga::Desconhecida,
            },
        ),
    };
    Some(Leitura { porcentagem, carga })
}

fn decodificar_pacote(formato: &Formato, pacote: &[u8]) -> Option<Leitura> {
    if pacote.first() != Some(&formato.id) || pacote.len() < formato.tamanho {
        return None;
    }
    decodificar(pacote[formato.byte_bateria])
}

/// Espera um relatório que traga bateria. Guarda em `ultimo` o que chegar.
fn esperar(
    leitor: &Leitor,
    hid: &ColecaoHid,
    formato: &Formato,
    limite: Duration,
    ultimo: &mut Option<Vec<u8>>,
) -> Result<Option<Leitura>, Error> {
    leitor.esvaziar_fila();
    let fim = Instant::now() + limite;
    loop {
        let resta = fim.saturating_duration_since(Instant::now());
        if resta.is_zero() {
            return Ok(None);
        }
        let Some(pacote) = leitor.ler(hid.tamanho_entrada.max(formato.tamanho), resta)? else {
            return Ok(None);
        };
        let leitura = decodificar_pacote(formato, &pacote);
        *ultimo = Some(pacote);
        if leitura.is_some() {
            return Ok(leitura);
        }
    }
}

pub fn ler(hid: &ColecaoHid) -> Aparelho {
    let bluetooth = hid.caminho_texto.contains("00001124") || hid.caminho_texto.contains("bth");
    let (id, nome) = if hid.pid == PID_EDGE { EDGE } else { PADRAO };
    let mut aparelho = Aparelho {
        id: id.into(),
        nome: nome.into(),
        tipo: Tipo::Controle,
        conexao: if bluetooth {
            Conexao::Bluetooth
        } else {
            Conexao::Usb
        },
        conectado: true,
        leitura: None,
        dormindo: false,
        container: hid.container.clone(),
        bytes: None,
        observacoes: Vec::new(),
    };
    if let Err(erro) = tentar(hid, bluetooth, &mut aparelho) {
        aparelho
            .observacoes
            .push(format!("falha na leitura: {erro}"));
    } else if aparelho.leitura.is_none() {
        aparelho
            .observacoes
            .push("nenhum relatório com bateria chegou".into());
    }
    aparelho
}

fn tentar(hid: &ColecaoHid, bluetooth: bool, aparelho: &mut Aparelho) -> Result<(), Error> {
    let formato = if bluetooth { &BLUETOOTH } else { &USB };
    let leitor = hid.abrir_leitor()?;
    let bytes = &mut aparelho.bytes;
    aparelho.leitura = esperar(&leitor, hid, formato, Duration::from_secs(1), bytes)?;
    if aparelho.leitura.is_some() || !bluetooth {
        return Ok(());
    }

    // Sem relatório 0x31, o controle está no modo simples, que não traz bateria. Ler o Feature
    // Report 0x05 o muda para o modo completo, o que pode afetar jogos: só fazemos se precisar.
    hid.ler_feature(0x05, 41)?;
    aparelho.observacoes.push(
        "o controle estava no modo simples e passou para o modo completo (Feature Report 0x05)"
            .into(),
    );
    aparelho.leitura = esperar(&leitor, hid, formato, Duration::from_secs(2), bytes)?;
    Ok(())
}

#[cfg(test)]
mod testes {
    use super::*;

    fn pacote(formato: &Formato, bateria: u8) -> Vec<u8> {
        let mut pacote = vec![0xFF; formato.tamanho];
        pacote[0] = formato.id;
        pacote[formato.byte_bateria] = bateria;
        pacote
    }

    #[test]
    fn decodifica_por_usb_e_bluetooth() {
        for formato in [&USB, &BLUETOOTH] {
            for (byte, porcentagem, carga) in [
                (0x00, 5, Carga::Descarregando),
                (0x04, 45, Carga::Descarregando),
                (0x0A, 100, Carga::Descarregando),
                (0x18, 85, Carga::Carregando),
                (0x29, 100, Carga::Cheio),
                (0xB3, 35, Carga::Desconhecida),
            ] {
                assert_eq!(
                    decodificar_pacote(formato, &pacote(formato, byte)),
                    Some(Leitura { porcentagem, carga }),
                    "byte {byte:02X}"
                );
            }
        }
    }

    #[test]
    fn recusa_relatorio_simples_curto_ou_com_nivel_invalido() {
        // Relatório simples do Bluetooth, preenchido até o tamanho do completo.
        let mut simples = pacote(&BLUETOOTH, 0x04);
        simples[0] = 0x01;
        assert_eq!(decodificar_pacote(&BLUETOOTH, &simples), None);
        assert_eq!(decodificar_pacote(&BLUETOOTH, &simples[..10]), None);
        assert_eq!(decodificar_pacote(&USB, &pacote(&USB, 4)[..60]), None);
        assert_eq!(decodificar_pacote(&USB, &[]), None);
        assert_eq!(decodificar_pacote(&USB, &pacote(&USB, 0x0B)), None);
    }
}

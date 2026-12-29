//! Attack Shark X11. O receptor envia a bateria sozinho; aqui só escutamos.
//! Protocolo conforme o BatTray (MIT), ver THIRD_PARTY_LICENSES.md.

use std::time::{Duration, Instant};

use crate::hid::ColecaoHid;
use crate::modelo::{Aparelho, Carga, Conexao, Leitura, Tipo};

pub const ID: &str = "attack-shark-x11";
const PID_RECEPTOR: u16 = 0xFA60;
const PID_CABO: u16 = 0xFA55;
const LIMITE: Duration = Duration::from_secs(9);

pub fn reconhece(hid: &ColecaoHid) -> bool {
    hid.vid == 0x1D57
        && matches!(hid.pid, PID_RECEPTOR | PID_CABO)
        && hid.caminho_texto.contains("mi_02&col03")
        && hid.usage_page == 0x000A
        && hid.tamanho_entrada == 5
}

fn decodificar(pacote: &[u8]) -> Option<Leitura> {
    let [0x03, 0x55, 0x40, estado, porcentagem @ 0..=100] = *pacote else {
        return None;
    };
    let carga = match estado {
        1 => Carga::Descarregando,
        2 => Carga::EnergiaExterna,
        3 => Carga::Carregando,
        _ => return None,
    };
    Some(Leitura { porcentagem, carga })
}

/// O X11 pode enviar um 100% falso ao conectar: só vale com duas leituras seguidas iguais.
/// Pacotes fora do formato são ignorados.
#[derive(Default)]
struct Confirmador {
    anterior: Option<Leitura>,
}

impl Confirmador {
    fn receber(&mut self, pacote: &[u8]) -> Option<Leitura> {
        let leitura = decodificar(pacote)?;
        let confirmada = self.anterior == Some(leitura);
        self.anterior = Some(leitura);
        confirmada.then_some(leitura)
    }
}

pub fn ler(hid: &ColecaoHid) -> Aparelho {
    let mut aparelho = Aparelho {
        id: ID.into(),
        nome: "Attack Shark X11".into(),
        tipo: Tipo::Mouse,
        conexao: if hid.pid == PID_RECEPTOR {
            Conexao::Receptor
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
    let leitor = match hid.abrir_leitor() {
        Ok(leitor) => leitor,
        Err(erro) => {
            aparelho
                .observacoes
                .push(format!("não foi possível abrir: {erro}"));
            return aparelho;
        }
    };

    let fim = Instant::now() + LIMITE;
    let mut confirmador = Confirmador::default();
    loop {
        let resta = fim.saturating_duration_since(Instant::now());
        if resta.is_zero() {
            break;
        }
        match leitor.ler(hid.tamanho_entrada, resta) {
            Ok(Some(pacote)) => {
                let leitura = confirmador.receber(&pacote);
                // Um pacote fora do formato só aparece se nenhum válido tiver chegado.
                if confirmador.anterior.is_none() || decodificar(&pacote).is_some() {
                    aparelho.bytes = Some(pacote);
                }
                if leitura.is_some() {
                    aparelho.leitura = leitura;
                    return aparelho;
                }
            }
            Ok(None) => break,
            Err(erro) => {
                aparelho
                    .observacoes
                    .push(format!("falha na leitura: {erro}"));
                return aparelho;
            }
        }
    }
    aparelho.dormindo = aparelho.bytes.is_none() || confirmador.anterior.is_some();
    aparelho.observacoes.push(
        match (&aparelho.bytes, confirmador.anterior) {
            (None, _) => "nenhum pacote em 9 s: mouse dormindo ou desligado. Mexa nele e repita",
            (Some(_), None) => "chegaram pacotes, mas nenhum no formato de bateria do X11",
            (Some(_), Some(_)) => "leitura não confirmada: faltaram duas leituras seguidas iguais",
        }
        .into(),
    );
    aparelho
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn decodifica_os_tres_estados() {
        for (estado, carga) in [
            (1, Carga::Descarregando),
            (2, Carga::EnergiaExterna),
            (3, Carga::Carregando),
        ] {
            let esperado = Leitura {
                porcentagem: 75,
                carga,
            };
            assert_eq!(decodificar(&[3, 0x55, 0x40, estado, 75]), Some(esperado));
        }
    }

    #[test]
    fn ignora_pacotes_invalidos() {
        for pacote in [
            &[][..],
            &[3, 0x55, 0x40, 1],
            &[3, 0x55, 0x40, 1, 75, 0],
            &[2, 0x55, 0x40, 1, 75],
            &[3, 0x10, 0x40, 1, 75],
            &[3, 0x55, 0x41, 1, 75],
            &[3, 0x55, 0x40, 0, 75],
            &[3, 0x55, 0x40, 4, 75],
            &[3, 0x55, 0x40, 1, 101],
        ] {
            assert_eq!(decodificar(pacote), None, "{pacote:02X?}");
        }
    }

    #[test]
    fn descarta_o_100_falso_ao_conectar() {
        let mut confirmador = Confirmador::default();
        assert_eq!(confirmador.receber(&[3, 0x55, 0x40, 1, 100]), None);
        assert_eq!(confirmador.receber(&[3, 0x55, 0x40, 1, 75]), None);
        let leitura = confirmador.receber(&[3, 0x55, 0x40, 1, 75]).unwrap();
        assert_eq!(leitura.porcentagem, 75);
    }

    #[test]
    fn pacote_invalido_nao_conta_como_confirmacao() {
        let mut confirmador = Confirmador::default();
        assert_eq!(confirmador.receber(&[3, 0x55, 0x40, 1, 75]), None);
        assert_eq!(confirmador.receber(&[3, 0x55, 0x41, 1, 75]), None);
        assert!(confirmador.receber(&[3, 0x55, 0x40, 1, 75]).is_some());
    }
}

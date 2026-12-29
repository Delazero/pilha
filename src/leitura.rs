//! Leitura de todos os aparelhos de uma vez.

use std::thread;

use crate::modelo::{Aparelho, Conexao};
use crate::{attack_shark, bluetooth, dualsense, hid};

/// Lê tudo em paralelo. Pode levar até cerca de 10 segundos: nunca chame na thread da interface.
pub fn ler_todos() -> Vec<Aparelho> {
    let colecoes = hid::enumerar();
    let (lidos, bluetooth) = thread::scope(|escopo| {
        let bluetooth = escopo.spawn(bluetooth::ler);
        let leituras: Vec<_> = colecoes
            .iter()
            .filter_map(|colecao| {
                let ler = if attack_shark::reconhece(colecao) {
                    attack_shark::ler
                } else if dualsense::reconhece(colecao) {
                    dualsense::ler
                } else {
                    return None;
                };
                Some(escopo.spawn(move || ler(colecao)))
            })
            .collect();
        let lidos = leituras.into_iter().filter_map(|l| l.join().ok()).collect();
        (lidos, bluetooth.join().unwrap_or_default())
    });
    unir(lidos, bluetooth)
}

/// Junta as leituras HID e Bluetooth sem repetir aparelhos. Todo id devolvido é único.
fn unir(mut lidos: Vec<Aparelho>, bluetooth: Vec<Aparelho>) -> Vec<Aparelho> {
    // Melhor candidato primeiro: com leitura e, no empate, pelo cabo.
    lidos.sort_by_key(|a| {
        (
            a.leitura.is_none(),
            a.conexao != Conexao::Usb,
            a.container.clone(),
        )
    });
    let mut saida: Vec<Aparelho> = Vec::new();
    for mut aparelho in lidos.into_iter().chain(bluetooth) {
        let mesmo_container = saida
            .iter()
            .any(|a| a.container.is_some() && a.container == aparelho.container);
        let mesmo_id = saida.iter().any(|a| a.id == aparelho.id);
        // Desconectado com o id de um conectado é o mesmo DualSense, agora no cabo. E o X11
        // aparece no receptor e no cabo ao mesmo tempo.
        if mesmo_container || (mesmo_id && (!aparelho.conectado || aparelho.id == attack_shark::ID))
        {
            continue;
        }
        if mesmo_id {
            // Dois controles iguais conectados.
            let base = aparelho.id.clone();
            aparelho.id = (2..)
                .map(|n| format!("{base}#{n}"))
                .find(|id| saida.iter().all(|a| a.id != *id))
                .unwrap_or(base);
        }
        saida.push(aparelho);
    }
    saida
}

#[cfg(test)]
mod testes {
    use super::*;
    use crate::modelo::{Carga, Leitura, Tipo};

    fn aparelho(id: &str, conexao: Conexao, container: &str, valor: Option<u8>) -> Aparelho {
        Aparelho {
            id: id.into(),
            nome: id.into(),
            tipo: Tipo::Outro,
            conexao,
            conectado: true,
            leitura: valor.map(|porcentagem| Leitura {
                porcentagem,
                carga: Carga::Descarregando,
            }),
            dormindo: false,
            container: Some(container.into()),
            bytes: None,
            observacoes: Vec::new(),
        }
    }

    #[test]
    fn dualsense_nao_aparece_duas_vezes() {
        let bt = aparelho("dualsense", Conexao::Bluetooth, "b", None);
        // Por Bluetooth: mesmo container nas duas listas.
        let lista = unir(
            vec![aparelho("dualsense", Conexao::Bluetooth, "b", Some(45))],
            vec![bt.clone()],
        );
        assert_eq!(lista.len(), 1);
        assert_eq!(lista[0].leitura.unwrap().porcentagem, 45);
        // No cabo: o pareamento Bluetooth continua na lista, desconectado.
        let desconectado = Aparelho {
            conectado: false,
            ..bt
        };
        let lista = unir(
            vec![aparelho("dualsense", Conexao::Usb, "a", Some(45))],
            vec![desconectado],
        );
        assert_eq!(lista.len(), 1);
        assert!(lista[0].conectado);
    }

    #[test]
    fn dois_controles_ligados_ficam_separados() {
        let lista = unir(
            vec![
                aparelho("dualsense", Conexao::Usb, "a", Some(45)),
                aparelho("dualsense", Conexao::Bluetooth, "b", Some(85)),
            ],
            vec![],
        );
        let ids: Vec<_> = lista.iter().map(|a| a.id.as_str()).collect();
        assert_eq!(ids, ["dualsense", "dualsense#2"]);
    }

    #[test]
    fn mouse_no_cabo_e_no_receptor_vira_um_so() {
        let lista = unir(
            vec![
                aparelho(attack_shark::ID, Conexao::Receptor, "a", None),
                aparelho(attack_shark::ID, Conexao::Usb, "b", Some(75)),
            ],
            vec![],
        );
        assert_eq!(lista.len(), 1);
        assert_eq!(lista[0].conexao, Conexao::Usb);
    }
}

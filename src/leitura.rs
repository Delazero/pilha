//! Leitura de todos os aparelhos de uma vez.

use std::thread;

use crate::hid::ColecaoHid;
use crate::modelo::{Aparelho, Conexao, Tipo};
use crate::{attack_shark, bateria_hid, bluetooth, dualsense, hid};

/// Lê tudo em paralelo. Pode levar até cerca de 10 segundos: nunca chame na thread da interface.
pub fn ler_todos() -> Vec<Aparelho> {
    let colecoes = hid::enumerar();
    let genericas = sem_leitor_proprio(&colecoes);
    let (lidos, mut bluetooth, padrao) = thread::scope(|escopo| {
        let bluetooth = escopo.spawn(bluetooth::ler);
        let padrao = escopo.spawn(|| bateria_hid::ler(&genericas));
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
        (
            lidos,
            bluetooth.join().unwrap_or_default(),
            padrao.join().unwrap_or_default(),
        )
    });
    // Muitos aparelhos Bluetooth não dizem o tipo ao Windows, mas as coleções HID mostram.
    for aparelho in bluetooth.iter_mut().filter(|a| a.tipo == Tipo::Outro) {
        let usos = colecoes
            .iter()
            .filter(|c| c.container.is_some() && c.container == aparelho.container)
            .map(|c| (c.usage_page, c.usage));
        aparelho.tipo = bateria_hid::tipo_pelo_uso(usos);
    }
    completar(unir(lidos, bluetooth), padrao)
}

/// Tira todas as coleções dos aparelhos que têm leitor próprio, para não os ler de outro jeito.
fn sem_leitor_proprio(colecoes: &[ColecaoHid]) -> Vec<&ColecaoHid> {
    let proprias: Vec<_> = colecoes
        .iter()
        .filter(|c| attack_shark::reconhece(c) || dualsense::reconhece(c))
        .collect();
    colecoes
        .iter()
        .filter(|c| {
            !proprias.iter().any(|p| {
                (p.vid, p.pid) == (c.vid, c.pid)
                    || (p.container.is_some() && p.container == c.container)
            })
        })
        .collect()
}

/// Acrescenta as leituras do HID padrão. Se o aparelho já está na lista, só completa a bateria.
fn completar(mut lista: Vec<Aparelho>, padrao: Vec<Aparelho>) -> Vec<Aparelho> {
    for novo in padrao {
        let existente = lista
            .iter_mut()
            .find(|a| a.container.is_some() && a.container == novo.container);
        match existente {
            Some(atual) if atual.conectado && atual.leitura.is_none() => {
                atual.leitura = novo.leitura;
                atual.bytes = novo.bytes;
                atual.observacoes.extend(novo.observacoes);
            }
            Some(_) => {}
            None => acrescentar(&mut lista, novo),
        }
    }
    lista
}

/// Dois aparelhos iguais conectados ao mesmo tempo recebem ids diferentes.
fn acrescentar(lista: &mut Vec<Aparelho>, mut aparelho: Aparelho) {
    if lista.iter().any(|a| a.id == aparelho.id) {
        let base = aparelho.id.clone();
        aparelho.id = (2..)
            .map(|n| format!("{base}#{n}"))
            .find(|id| lista.iter().all(|a| a.id != *id))
            .unwrap_or(base);
    }
    lista.push(aparelho);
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
    for aparelho in lidos.into_iter().chain(bluetooth) {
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
        acrescentar(&mut saida, aparelho);
    }
    saida
}

#[cfg(test)]
mod testes {
    use super::*;
    use crate::modelo::{Carga, Leitura};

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
    fn hid_padrao_completa_ou_acrescenta() {
        let bt = |id: &str, valor| aparelho(id, Conexao::Bluetooth, id, valor);
        let desligado = Aparelho {
            conectado: false,
            ..bt("desligado", None)
        };
        let lista = completar(
            vec![bt("sem", None), bt("com", Some(60)), desligado],
            vec![
                aparelho("hid:a", Conexao::Bluetooth, "sem", Some(40)),
                aparelho("hid:b", Conexao::Bluetooth, "com", Some(41)),
                aparelho("hid:c", Conexao::Bluetooth, "desligado", Some(42)),
                aparelho("hid:d", Conexao::Usb, "x", Some(43)),
                aparelho("hid:d", Conexao::Usb, "y", Some(44)),
            ],
        );
        let vistos: Vec<_> = lista
            .iter()
            .map(|a| (a.id.as_str(), a.leitura.map(|l| l.porcentagem)))
            .collect();
        assert_eq!(
            vistos,
            [
                ("sem", Some(40)),
                ("com", Some(60)),
                ("desligado", None),
                ("hid:d", Some(43)),
                ("hid:d#2", Some(44)),
            ]
        );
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

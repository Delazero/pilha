//! Bateria pelos campos padrão do HID, sem protocolo de fabricante. Vale para qualquer aparelho
//! que declare a bateria no descritor. Só lê: pede o relatório ou espera ele chegar.

use std::time::{Duration, Instant};

use crate::hid::{Campo, ColecaoHid, Descritor, Relatorio};
use crate::modelo::{Aparelho, Carga, Conexao, Leitura, Tipo};

const CONTROLES_GENERICOS: u16 = 0x06;
const NIVEL: u16 = 0x20;

const SISTEMA_BATERIA: u16 = 0x85;
const CARGA_RELATIVA: u16 = 0x64;
const CARGA_ABSOLUTA: u16 = 0x65;
const CARREGANDO: u16 = 0x44;
const DESCARREGANDO: u16 = 0x45;
const CHEIO: u16 = 0x46;

/// Páginas de coleção que não são periféricos sem fio: caneta de tela, nobreak e bateria.
const PAGINAS_IGNORADAS: [u16; 3] = [0x0D, 0x84, 0x85];

const ESPERA: Duration = Duration::from_secs(2);

/// Degraus mínimos da escala. Com menos do que isso, a porcentagem seria inventada.
const DEGRAUS: i32 = 10;

/// Lê os aparelhos que declaram bateria. `colecoes` não deve trazer os que já têm leitor próprio.
pub fn ler(colecoes: &[&ColecaoHid]) -> Vec<Aparelho> {
    let mut saida: Vec<Aparelho> = Vec::new();
    for colecao in colecoes {
        let Some((leitura, bytes)) = ler_colecao(colecao) else {
            continue;
        };
        let irmas = colecoes.iter().filter(|c| mesmo_aparelho(c, colecao));
        let nome = colecao
            .nome()
            .unwrap_or_else(|| format!("Aparelho {:04X}:{:04X}", colecao.vid, colecao.pid));
        let novo = Aparelho {
            id: format!("hid:{:04x}:{:04x}", colecao.vid, colecao.pid),
            tipo: match Tipo::pelo_nome(&nome) {
                Tipo::Outro => tipo_pelo_uso(irmas.map(|c| (c.usage_page, c.usage))),
                tipo => tipo,
            },
            nome,
            conexao: if colecao.por_bluetooth() {
                Conexao::Bluetooth
            } else {
                Conexao::Usb
            },
            conectado: true,
            leitura: Some(leitura),
            dormindo: false,
            container: colecao.container.clone(),
            bytes: Some(bytes),
            observacoes: vec!["bateria lida pelo campo padrão do HID".into()],
        };
        // Um aparelho pode informar mais de uma bateria: fica a mais baixa.
        let repetido = saida.iter_mut().find(|a| {
            a.id == novo.id && (a.container == novo.container || novo.container.is_none())
        });
        match repetido {
            Some(atual) if valor(&novo) < valor(atual) => *atual = novo,
            Some(_) => {}
            None => saida.push(novo),
        }
    }
    saida
}

fn valor(aparelho: &Aparelho) -> Option<u8> {
    aparelho.leitura.map(|leitura| leitura.porcentagem)
}

fn mesmo_aparelho(a: &ColecaoHid, b: &ColecaoHid) -> bool {
    match (&a.container, &b.container) {
        (Some(a), Some(b)) => a == b,
        _ => (a.vid, a.pid) == (b.vid, b.pid),
    }
}

/// Deduz o tipo pelas coleções do aparelho. Receptores de mouse costumam declarar também um
/// teclado, e o contrário: nesse caso não há como saber, e o tipo fica como `Outro`.
pub fn tipo_pelo_uso(usos: impl Iterator<Item = (u16, u16)>) -> Tipo {
    let (mut controle, mut fone, mut mouse, mut teclado) = (false, false, false, false);
    for uso in usos {
        match uso {
            (0x01, 0x04 | 0x05) => controle = true,
            (0x0B, _) => fone = true,
            (0x01, 0x02) => mouse = true,
            (0x01, 0x06) => teclado = true,
            _ => {}
        }
    }
    match (controle, fone, mouse, teclado) {
        (true, ..) => Tipo::Controle,
        (_, true, ..) => Tipo::Fone,
        (_, _, true, false) => Tipo::Mouse,
        (_, _, false, true) => Tipo::Teclado,
        _ => Tipo::Outro,
    }
}

fn ler_colecao(colecao: &ColecaoHid) -> Option<(Leitura, Vec<u8>)> {
    if PAGINAS_IGNORADAS.contains(&colecao.usage_page) {
        return None;
    }
    let controle = colecao.usage_page == 0x01 && matches!(colecao.usage, 0x04 | 0x05);
    let descritor = colecao.descritor()?;
    for tipo in [Relatorio::Entrada, Relatorio::Feature] {
        for campo in descritor.valores(tipo) {
            if !serve(&campo, controle) {
                continue;
            }
            let pedido = colecao.pedir(tipo, campo.relatorio);
            if let Some(lido) = pedido.ok().and_then(|p| interpretar(&descritor, &campo, p)) {
                return Some(lido);
            }
            if tipo == Relatorio::Entrada
                && let Some(lido) = escutar(colecao, &descritor, &campo)
            {
                return Some(lido);
            }
        }
    }
    None
}

/// Alguns aparelhos não respondem ao pedido, mas enviam o relatório por conta própria.
fn escutar(
    colecao: &ColecaoHid,
    descritor: &Descritor,
    campo: &Campo,
) -> Option<(Leitura, Vec<u8>)> {
    // Mouses e teclados são exclusivos do Windows e não abrem para leitura.
    let leitor = colecao.abrir_leitor().ok()?;
    let fim = Instant::now() + ESPERA;
    loop {
        let resta = fim.saturating_duration_since(Instant::now());
        if resta.is_zero() {
            return None;
        }
        let pacote = leitor.ler(colecao.tamanho_entrada, resta).ok()??;
        if pacote.first() == Some(&campo.relatorio)
            && let Some(lido) = interpretar(descritor, campo, pacote)
        {
            return Some(lido);
        }
    }
}

fn interpretar(
    descritor: &Descritor,
    campo: &Campo,
    mut pacote: Vec<u8>,
) -> Option<(Leitura, Vec<u8>)> {
    let bruto = descritor.valor(campo, &pacote)?;
    let porcentagem = porcentagem(campo, bruto)?;
    let declarados = descritor.botoes(campo, SISTEMA_BATERIA);
    let ligados = descritor.ligados(campo, SISTEMA_BATERIA, &mut pacote);
    let carga = carga(&declarados, &ligados);
    Some((Leitura { porcentagem, carga }, pacote))
}

fn serve(campo: &Campo, controle: bool) -> bool {
    match (campo.pagina, campo.uso) {
        // Controles no padrão Xbox usam esse campo de 0 a 255 para guardar sinais, não a carga.
        (CONTROLES_GENERICOS, NIVEL) => {
            campo.minimo >= 0
                && campo.maximo.saturating_sub(campo.minimo) >= DEGRAUS
                && !(controle && campo.maximo == 255)
        }
        (SISTEMA_BATERIA, CARGA_RELATIVA | CARGA_ABSOLUTA) => campo.minimo >= 0,
        _ => false,
    }
}

/// Zero é o que os aparelhos devolvem antes de medir, e um aparelho ligado não está em 0%.
fn porcentagem(campo: &Campo, bruto: u32) -> Option<u8> {
    let bruto = i64::from(bruto);
    let (minimo, maximo) = (i64::from(campo.minimo), i64::from(campo.maximo));
    if !(minimo..=maximo).contains(&bruto) {
        return None;
    }
    let valor = if campo.pagina == SISTEMA_BATERIA {
        bruto // já é uma porcentagem
    } else {
        let faixa = maximo - minimo;
        ((bruto - minimo) * 100 + faixa / 2) / faixa
    };
    u8::try_from(valor).ok().filter(|v| (1..=100).contains(v))
}

fn carga(declarados: &[u16], ligados: &[u16]) -> Carga {
    if ligados.contains(&CHEIO) {
        Carga::Cheio
    } else if ligados.contains(&CARREGANDO) {
        Carga::Carregando
    } else if ligados.contains(&DESCARREGANDO) || declarados.contains(&CARREGANDO) {
        Carga::Descarregando
    } else {
        Carga::Desconhecida
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    fn campo(pagina: u16, uso: u16, minimo: i32, maximo: i32) -> Campo {
        Campo {
            tipo: Relatorio::Entrada,
            pagina,
            uso,
            relatorio: 1,
            grupo: 0,
            minimo,
            maximo,
        }
    }

    #[test]
    fn converte_a_escala_do_aparelho() {
        let nivel = |maximo, bruto| porcentagem(&campo(0x06, 0x20, 0, maximo), bruto);
        assert_eq!(nivel(100, 73), Some(73));
        assert_eq!(nivel(255, 128), Some(50));
        assert_eq!(nivel(255, 255), Some(100));
        assert_eq!(nivel(10, 7), Some(70));
        assert_eq!(nivel(100, 0), None);
        assert_eq!(nivel(100, 101), None);
        let absoluta = |bruto| porcentagem(&campo(0x85, 0x65, 0, 255), bruto);
        assert_eq!(absoluta(73), Some(73));
        assert_eq!(absoluta(200), None);
    }

    #[test]
    fn recusa_campos_que_nao_dao_porcentagem_confiavel() {
        assert!(serve(&campo(0x06, 0x20, 0, 100), true));
        assert!(serve(&campo(0x06, 0x20, 0, 255), false));
        assert!(serve(&campo(0x85, 0x65, 0, 100), false));
        // Sinais do controle Xbox, escala curta, limites inválidos e outro campo qualquer.
        assert!(!serve(&campo(0x06, 0x20, 0, 255), true));
        assert!(!serve(&campo(0x06, 0x20, 0, 4), false));
        assert!(!serve(&campo(0x06, 0x20, 0, -1), false));
        assert!(!serve(&campo(0x06, 0x20, -128, 127), false));
        assert!(!serve(&campo(0x01, 0x30, 0, 255), false));
    }

    #[test]
    fn carga_so_e_informada_quando_o_aparelho_declara() {
        assert_eq!(carga(&[], &[]), Carga::Desconhecida);
        assert_eq!(carga(&[CARREGANDO], &[]), Carga::Descarregando);
        assert_eq!(carga(&[CARREGANDO], &[CARREGANDO]), Carga::Carregando);
        assert_eq!(
            carga(&[CARREGANDO, CHEIO], &[CARREGANDO, CHEIO]),
            Carga::Cheio
        );
    }

    #[test]
    fn tipo_vem_das_colecoes() {
        let tipo = |usos: &[(u16, u16)]| tipo_pelo_uso(usos.iter().copied());
        assert_eq!(tipo(&[(1, 2), (0x0C, 1)]), Tipo::Mouse);
        assert_eq!(tipo(&[(1, 6), (0x0C, 1)]), Tipo::Teclado);
        assert_eq!(tipo(&[(1, 6), (1, 2)]), Tipo::Outro);
        assert_eq!(tipo(&[(1, 5), (1, 2)]), Tipo::Controle);
        assert_eq!(tipo(&[(0x0B, 5), (0x0C, 1)]), Tipo::Fone);
        assert_eq!(tipo(&[(0x0C, 1)]), Tipo::Outro);
    }
}

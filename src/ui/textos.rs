//! Textos da interface.

use windows::Win32::Foundation::FILETIME;
use windows::Win32::System::Time::{
    FileTimeToSystemTime, SystemTimeToFileTime, SystemTimeToTzSpecificLocalTime,
};

use crate::modelo::Tipo;
use crate::nucleo::{Aviso, Item, Situacao};

const DIA: i64 = 24 * 60 * 60;
/// Diferença entre 1601 (FILETIME) e 1970, em segundos.
const EPOCA: i64 = 11_644_473_600;
/// Leitura de aparelho dormindo só é apresentada como antiga depois disso.
const ANTIGA: i64 = 10 * 60;

/// Converte segundos UTC em segundos no relógio local, com o horário de verão da data.
pub fn hora_local(utc: u64) -> i64 {
    let converter = || unsafe {
        let ticks = (utc as i64 + EPOCA) as u64 * 10_000_000;
        let entrada = FILETIME {
            dwLowDateTime: ticks as u32,
            dwHighDateTime: (ticks >> 32) as u32,
        };
        let (mut sistema, mut local) = Default::default();
        let mut saida = FILETIME::default();
        FileTimeToSystemTime(&entrada, &mut sistema)?;
        SystemTimeToTzSpecificLocalTime(None, &sistema, &mut local)?;
        SystemTimeToFileTime(&local, &mut saida)?;
        let ticks = (u64::from(saida.dwHighDateTime) << 32) | u64::from(saida.dwLowDateTime);
        windows::core::Result::Ok((ticks / 10_000_000) as i64 - EPOCA)
    };
    converter().unwrap_or(utc as i64)
}

/// Tempo relativo, a partir de horas locais: "agora", "há 2 h", "ontem".
fn quando(agora: i64, hora: i64) -> String {
    let passou = agora - hora;
    let dias = agora.div_euclid(DIA) - hora.div_euclid(DIA);
    match passou {
        ..60 => "agora".into(),
        60..3600 => format!("há {} min", passou / 60),
        _ => match dias {
            ..1 => format!("há {} h", passou / 3600),
            1 => "ontem".into(),
            _ => format!("há {dias} dias"),
        },
    }
}

pub fn porcentagem(item: &Item) -> String {
    item.leitura
        .map_or_else(|| "–".into(), |leitura| format!("{}%", leitura.porcentagem))
}

/// "há 2 h" quando o aparelho está conectado, mas quieto há um tempo.
fn dormindo(item: &Item, agora: i64) -> Option<String> {
    let hora = hora_local(item.hora?);
    (!item.atual && agora - hora >= ANTIGA).then(|| quando(agora, hora))
}

fn lida(item: &Item, agora: i64) -> String {
    item.hora
        .map_or_else(String::new, |hora| quando(agora, hora_local(hora)))
}

/// Texto de apoio do cartão. `agora` em hora local.
pub fn apoio(item: &Item, agora: i64) -> String {
    let nome = &item.nome;
    match item.situacao {
        Situacao::Baixo => format!("{nome} · carregue logo"),
        Situacao::Carregando => format!("{nome} · carregando"),
        Situacao::Desconectado => format!("{nome} · lida {}", lida(item, agora)),
        Situacao::SemLeitura => format!("{nome} · bateria não informada"),
        Situacao::Normal => match dormindo(item, agora) {
            Some(quando) => format!("{nome} · lida {quando}"),
            None => nome.clone(),
        },
    }
}

/// Complemento discreto ao lado do nome, na lista compacta.
pub fn complemento(item: &Item, agora: i64) -> Option<String> {
    match item.situacao {
        Situacao::Carregando => Some("carregando".into()),
        Situacao::Normal | Situacao::Baixo => dormindo(item, agora),
        _ => None,
    }
}

/// Os dois lados da linha de um desconectado: "JBL Go · desconectada" e "65% ontem".
pub fn linha_desconectado(item: &Item, agora: i64) -> (String, String) {
    let estado = if item.tipo == Tipo::Caixa {
        "desconectada"
    } else {
        "desconectado"
    };
    (
        format!("{} · {estado}", item.nome),
        format!("{} {}", porcentagem(item), lida(item, agora)),
    )
}

/// "Fone", "Mouse"... ou o nome, quando o tipo não diz nada.
fn chamar(tipo: Tipo, nome: &str) -> &str {
    if tipo == Tipo::Outro {
        nome
    } else {
        tipo.texto()
    }
}

/// Dica do ícone. `itens` já vem do menor para o maior.
pub fn dica(itens: &[Item]) -> String {
    let partes: Vec<String> = itens
        .iter()
        .map(|item| format!("{} {}", chamar(item.tipo, &item.nome), porcentagem(item)))
        .collect();
    if partes.is_empty() {
        "Pilha: nenhuma bateria lida".into()
    } else {
        partes.join(" · ")
    }
}

/// Texto da notificação: "Fone com 12%. Carregue logo."
pub fn aviso(avisos: &[Aviso]) -> String {
    let aparelhos: String = avisos
        .iter()
        .map(|aviso| {
            let nome = chamar(aviso.tipo, &aviso.nome);
            format!("{nome} com {}%. ", aviso.porcentagem)
        })
        .collect();
    format!("{aparelhos}Carregue logo.")
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn aviso_junta_os_aparelhos_da_mesma_leitura() {
        let fone = Aviso {
            nome: "QCY T43".into(),
            tipo: Tipo::Fone,
            porcentagem: 12,
        };
        let mouse = Aviso {
            nome: "Attack Shark X11".into(),
            tipo: Tipo::Mouse,
            porcentagem: 9,
        };
        assert_eq!(
            aviso(std::slice::from_ref(&fone)),
            "Fone com 12%. Carregue logo."
        );
        assert_eq!(
            aviso(&[fone.clone(), mouse]),
            "Fone com 12%. Mouse com 9%. Carregue logo."
        );
        let outro = Aviso {
            nome: "Volante".into(),
            tipo: Tipo::Outro,
            ..fone
        };
        assert_eq!(aviso(&[outro]), "Volante com 12%. Carregue logo.");
    }

    #[test]
    fn tempo_relativo_usa_o_dia_local() {
        let meio_dia = 100 * DIA + 12 * 3600;
        for (atras, esperado) in [
            (-5, "agora"),
            (59, "agora"),
            (60, "há 1 min"),
            (3599, "há 59 min"),
            (2 * 3600, "há 2 h"),
            (12 * 3600, "há 12 h"),
            (12 * 3600 + 1, "ontem"),
            (36 * 3600, "ontem"),
            (36 * 3600 + 1, "há 2 dias"),
        ] {
            assert_eq!(quando(meio_dia, meio_dia - atras), esperado);
        }
        // Logo depois da meia-noite, minutos dizem mais do que "ontem".
        assert_eq!(quando(100 * DIA + 600, 100 * DIA - 600), "há 20 min");
    }

    #[test]
    fn hora_local_difere_do_utc_por_menos_de_um_dia() {
        let utc = 1_798_562_004;
        let diferenca = hora_local(utc) - utc as i64;
        assert!(diferenca.abs() <= 14 * 3600 && diferenca % 900 == 0);
    }
}

//! Regras do app, sem acesso ao Windows: estado de cada aparelho e avisos de bateria baixa.

use crate::estado::{Estado, Registro};
use crate::modelo::{Aparelho, Conexao, Leitura, Tipo};

/// Quanto a carga precisa subir acima do limite para liberar um novo aviso.
const FOLGA: u8 = 5;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Situacao {
    Normal,
    Baixo,
    Carregando,
    Desconectado,
    SemLeitura,
}

/// Um aparelho pronto para a interface.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Item {
    pub id: String,
    pub nome: String,
    pub tipo: Tipo,
    pub conexao: Conexao,
    pub situacao: Situacao,
    pub leitura: Option<Leitura>,
    /// Quando `leitura` foi feita, em segundos desde 1970 (UTC).
    pub hora: Option<u64>,
    /// `false` quando `leitura` é antiga: aparelho desconectado ou dormindo.
    pub atual: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Aviso {
    pub nome: String,
    pub tipo: Tipo,
    pub porcentagem: u8,
}

/// Junta as leituras novas ao estado salvo. Devolve o que mostrar e o que avisar.
pub fn aplicar(
    estado: &mut Estado,
    aparelhos: &[Aparelho],
    limite: u8,
    agora: u64,
) -> (Vec<Item>, Vec<Aviso>) {
    let mut itens = Vec::new();
    let mut avisos = Vec::new();

    for aparelho in aparelhos.iter().filter(|a| a.conectado) {
        if let Some(leitura) = aparelho.leitura {
            let mut avisado = estado
                .aparelhos
                .get(&aparelho.id)
                .is_some_and(|registro| registro.avisado);
            if deve_avisar(&mut avisado, leitura, limite) {
                avisos.push(Aviso {
                    nome: aparelho.nome.clone(),
                    tipo: aparelho.tipo,
                    porcentagem: leitura.porcentagem,
                });
            }
            estado.aparelhos.insert(
                aparelho.id.clone(),
                Registro {
                    nome: aparelho.nome.clone(),
                    tipo: aparelho.tipo,
                    conexao: aparelho.conexao,
                    leitura,
                    hora: agora,
                    avisado,
                },
            );
        }

        let anterior = estado.aparelhos.get(&aparelho.id);
        if !aparelho.relevante() && anterior.is_none() {
            continue;
        }
        let registro = anterior.filter(|_| aparelho.leitura.is_some() || aparelho.dormindo);
        itens.push(Item {
            id: aparelho.id.clone(),
            nome: aparelho.nome.clone(),
            tipo: aparelho.tipo,
            conexao: aparelho.conexao,
            situacao: registro.map_or(Situacao::SemLeitura, |r| situacao(r.leitura, limite)),
            leitura: registro.map(|r| r.leitura),
            hora: registro.map(|r| r.hora),
            atual: aparelho.leitura.is_some(),
        });
    }

    // Quem já teve leitura e não está conectado agora aparece como desconectado.
    for (id, registro) in &estado.aparelhos {
        if itens.iter().any(|item| item.id == *id) {
            continue;
        }
        itens.push(Item {
            id: id.clone(),
            nome: registro.nome.clone(),
            tipo: registro.tipo,
            conexao: registro.conexao,
            situacao: Situacao::Desconectado,
            leitura: Some(registro.leitura),
            hora: Some(registro.hora),
            atual: false,
        });
    }
    (itens, avisos)
}

fn situacao(leitura: Leitura, limite: u8) -> Situacao {
    if leitura.carga == crate::modelo::Carga::Carregando {
        Situacao::Carregando
    } else if leitura.porcentagem <= limite && !leitura.carga.na_energia() {
        Situacao::Baixo
    } else {
        Situacao::Normal
    }
}

/// Um aviso por descarga: só libera outro depois de carregar ou subir acima da folga.
fn deve_avisar(avisado: &mut bool, leitura: Leitura, limite: u8) -> bool {
    if leitura.carga.na_energia() || leitura.porcentagem >= limite + FOLGA {
        *avisado = false;
        return false;
    }
    let avisar = !*avisado && leitura.porcentagem <= limite;
    *avisado |= avisar;
    avisar
}

#[cfg(test)]
mod testes {
    use super::*;
    use crate::config::testes::Pasta;
    use crate::modelo::Carga;

    fn fone(porcentagem: Option<u8>, carga: Carga) -> Aparelho {
        Aparelho {
            id: "bt:fone".into(),
            nome: "QCY T43".into(),
            tipo: Tipo::Fone,
            conexao: Conexao::Bluetooth,
            conectado: true,
            leitura: porcentagem.map(|porcentagem| Leitura { porcentagem, carga }),
            dormindo: false,
            container: None,
            bytes: None,
            observacoes: Vec::new(),
        }
    }

    fn avisos(estado: &mut Estado, porcentagem: u8, carga: Carga) -> usize {
        aplicar(estado, &[fone(Some(porcentagem), carga)], 15, 0)
            .1
            .len()
    }

    #[test]
    fn avisa_uma_vez_por_descarga() {
        use Carga::*;
        let mut estado = Estado::default();
        for (porcentagem, carga, esperado) in [
            (16, Descarregando, 0),
            (15, Descarregando, 1),
            (12, Descarregando, 0),
            (19, Descarregando, 0), // subiu só 4 acima do limite
            (14, Descarregando, 0),
            (20, Descarregando, 0), // subiu 5: libera
            (15, Descarregando, 1),
            (15, Carregando, 0), // carregou: libera
            (15, Descarregando, 1),
            (10, Desconhecida, 0),
        ] {
            assert_eq!(
                avisos(&mut estado, porcentagem, carga),
                esperado,
                "{porcentagem}% {carga:?}"
            );
        }
    }

    #[test]
    fn reiniciar_o_app_nao_repete_o_aviso() {
        let pasta = Pasta::nova("estado");
        let mut estado = Estado::carregar(&pasta.0);
        assert_eq!(avisos(&mut estado, 12, Carga::Descarregando), 1);
        estado.salvar(&pasta.0).unwrap();
        let mut estado = Estado::carregar(&pasta.0);
        assert_eq!(avisos(&mut estado, 12, Carga::Descarregando), 0);
        std::fs::write(pasta.0.join("estado.json"), "{lixo").unwrap();
        assert_eq!(Estado::carregar(&pasta.0), Estado::default());
    }

    #[test]
    fn desconectado_mostra_a_ultima_leitura_sem_avisar() {
        let mut estado = Estado::default();
        aplicar(
            &mut estado,
            &[fone(Some(65), Carga::Desconhecida)],
            15,
            1000,
        );
        let desligado = Aparelho {
            conectado: false,
            ..fone(None, Carga::Desconhecida)
        };
        // Pareado e desligado, ou ausente da lista: o resultado é o mesmo. O limite de 80
        // provaria um aviso indevido.
        for lista in [vec![desligado.clone()], vec![]] {
            let (itens, avisos) = aplicar(&mut estado, &lista, 80, 2000);
            assert_eq!(itens.len(), 1);
            assert_eq!(itens[0].situacao, Situacao::Desconectado);
            assert_eq!(itens[0].leitura.unwrap().porcentagem, 65);
            assert_eq!((itens[0].hora, itens[0].atual), (Some(1000), false));
            assert!(avisos.is_empty());
        }
        // Sem leitura anterior não há o que mostrar.
        let (itens, _) = aplicar(&mut Estado::default(), &[desligado], 15, 0);
        assert!(itens.is_empty());
    }

    #[test]
    fn mouse_dormindo_mantem_leitura_e_hora_mas_sem_leitura_nao() {
        let mut estado = Estado::default();
        aplicar(
            &mut estado,
            &[fone(Some(65), Carga::Descarregando)],
            15,
            1000,
        );
        let silencioso = fone(None, Carga::Desconhecida);
        let dormindo = Aparelho {
            dormindo: true,
            ..silencioso.clone()
        };
        let (itens, avisos) = aplicar(&mut estado, &[dormindo], 80, 2000);
        assert_eq!(itens[0].leitura.unwrap().porcentagem, 65);
        assert_eq!((itens[0].hora, itens[0].atual), (Some(1000), false));
        assert!(avisos.is_empty());

        let (itens, _) = aplicar(&mut estado, &[silencioso], 15, 2000);
        assert_eq!(itens[0].situacao, Situacao::SemLeitura);
        assert_eq!(itens[0].leitura, None);
    }

    #[test]
    fn situacao_segue_a_carga_e_o_limite() {
        for (porcentagem, carga, esperada) in [
            (16, Carga::Descarregando, Situacao::Normal),
            (15, Carga::Descarregando, Situacao::Baixo),
            (15, Carga::Carregando, Situacao::Carregando),
            (15, Carga::EnergiaExterna, Situacao::Normal),
        ] {
            assert_eq!(situacao(Leitura { porcentagem, carga }, 15), esperada);
        }
    }

    #[test]
    fn celular_so_aparece_se_informar_bateria() {
        let celular = Aparelho {
            tipo: Tipo::Celular,
            ..fone(None, Carga::Desconhecida)
        };
        let (itens, _) = aplicar(&mut Estado::default(), &[celular], 15, 0);
        assert!(itens.is_empty());
    }
}

//! Desenha os painéis e os ícones com dados de exemplo, para comparar com a referência visual:
//! `cargo run --example captura -- PASTA`. Grava BGRA puro; o nome traz largura e altura.

use std::path::Path;

use pilha::config::{Bandeja, Config, Visual};
use pilha::modelo::{Carga, Conexao, Leitura, Tipo};
use pilha::nucleo::{Item, Situacao};
use pilha::ui::configuracoes::Configuracoes;
use pilha::ui::desenho::{Area, Recursos, Superficie, cores};
use pilha::ui::icone;
use pilha::ui::pagina::{Alvo, Pagina};
use pilha::ui::painel::{Vista, ordenar};

const DIA: u64 = 24 * 60 * 60;
const AGORA: u64 = 20_000 * DIA + 15 * 3600;

fn item(tipo: Tipo, nome: &str, situacao: Situacao, valor: Option<u8>) -> Item {
    Item {
        id: nome.into(),
        nome: nome.into(),
        tipo,
        conexao: Conexao::Bluetooth,
        situacao,
        leitura: valor.map(|porcentagem| Leitura {
            porcentagem,
            carga: Carga::Desconhecida,
        }),
        hora: Some(
            AGORA
                - if situacao == Situacao::Desconectado {
                    DIA
                } else {
                    0
                },
        ),
        atual: situacao != Situacao::Desconectado,
    }
}

fn gravar(pasta: &Path, nome: &str, superficie: &Superficie) {
    let arquivo = format!("{nome}_{}x{}.bgra", superficie.largura, superficie.altura);
    std::fs::write(pasta.join(arquivo), superficie.pixels()).unwrap();
}

fn main() {
    let pasta = std::env::args().nth(1).expect("informe a pasta de saída");
    let pasta = Path::new(&pasta);
    let recursos = Recursos::novos().unwrap();
    let referencia = vec![
        item(Tipo::Mouse, "Attack Shark X11", Situacao::Normal, Some(88)),
        item(Tipo::Controle, "DualSense", Situacao::Normal, Some(40)),
        item(Tipo::Fone, "QCY T43", Situacao::Baixo, Some(12)),
        item(Tipo::Caixa, "JBL Go", Situacao::Desconectado, Some(65)),
    ];
    let mut dormindo = item(Tipo::Mouse, "Attack Shark X11", Situacao::Normal, Some(75));
    dormindo.hora = Some(AGORA - 2 * 3600);
    dormindo.atual = false;
    let variados = vec![
        dormindo,
        item(Tipo::Controle, "DualSense", Situacao::Carregando, Some(100)),
        item(Tipo::Fone, "QCY T43", Situacao::SemLeitura, None),
        item(Tipo::Caixa, "JBL Go", Situacao::Baixo, Some(0)),
        item(
            Tipo::Celular,
            "Um celular com nome muito comprido mesmo",
            Situacao::Normal,
            Some(100),
        ),
    ];
    // A hora de exemplo é UTC; o painel recebe a hora local correspondente.
    let agora = pilha::ui::hora_local(AGORA);

    for (visual, nome) in [
        (Visual::Silhuetas, "silhuetas"),
        (Visual::ListaCompacta, "lista"),
    ] {
        for (caso, itens, limite, foco) in [
            ("referencia", &referencia, f32::MAX, None),
            ("variados", &variados, f32::MAX, Some(Alvo::Configuracoes)),
            ("rolagem", &variados, 240.0, None),
            ("vazio", &vec![], f32::MAX, Some(Alvo::Atualizar)),
        ] {
            let itens = ordenar(visual, itens, true);
            let mut vista = Vista {
                visual,
                itens: &itens,
                lendo: false,
                agora,
                rolagem: 0.0,
                sobre: None,
                foco,
            };
            let (largura, total) = vista.tamanho(&recursos);
            let altura = total.min(limite);
            vista.rolagem = vista.rolagem_maxima(&recursos, altura) / 2.0;
            for escala in [1.0, 1.5] {
                let superficie = recursos
                    .desenhar(
                        (largura * escala).round() as i32,
                        (altura * escala).round() as i32,
                        escala,
                        |tela| vista.desenhar(tela, altura),
                    )
                    .unwrap();
                let nome = format!("{nome}-{caso}-{}", (escala * 100.0) as i32);
                gravar(pasta, &nome, &superficie);
            }
        }
    }

    let referencia_config = Config {
        iniciar_com_windows: true,
        ..Default::default()
    };
    let outra = Config {
        visual: Visual::ListaCompacta,
        bandeja: Bandeja::Barrinhas,
        limite: 30,
        mostrar_desconectados: false,
        ..Default::default()
    };
    for (caso, config, limite, foco, sobre) in [
        ("referencia", &referencia_config, f32::MAX, None, None),
        (
            "outra",
            &outra,
            f32::MAX,
            Some(Alvo::Limite(30)),
            Some(Alvo::Visual(Visual::Silhuetas)),
        ),
        (
            "rolagem",
            &outra,
            300.0,
            Some(Alvo::MostrarDesconectados),
            None,
        ),
    ] {
        let mut pagina = Configuracoes {
            config,
            rolagem: 0.0,
            sobre,
            foco,
        };
        let (largura, total) = pagina.tamanho(&recursos);
        let altura = total.min(limite);
        pagina.rolagem = pagina.rolagem_maxima(&recursos, altura);
        for escala in [1.0, 1.5] {
            let superficie = recursos
                .desenhar(
                    (largura * escala).round() as i32,
                    (altura * escala).round() as i32,
                    escala,
                    |tela| pagina.desenhar(tela, altura),
                )
                .unwrap();
            let nome = format!("config-{caso}-{}", (escala * 100.0) as i32);
            gravar(pasta, &nome, &superficie);
        }
    }

    // Ícone do executável: a bateria do ícone da bandeja sobre o fundo do painel.
    for tamanho in [16, 20, 24, 32, 48, 64, 256] {
        let superficie = recursos
            .desenhar(tamanho, tamanho, tamanho as f32 / 32.0, |tela| {
                let corpo = Area::nova(10.0, 8.0, 12.0, 18.0);
                tela.caixa(Area::nova(0.0, 0.0, 32.0, 32.0), 7.0, cores::FUNDO)?;
                tela.caixa(Area::nova(13.0, 5.0, 6.0, 5.0), 1.5, cores::VAZIO)?;
                tela.caixa(corpo, 3.0, cores::VAZIO)?;
                let carga = Area::nova(10.0, 13.0, 12.0, 13.0);
                tela.recortar(carga, || tela.caixa(corpo, 3.0, cores::CARGA))
            })
            .unwrap();
        gravar(pasta, "app", &superficie);
    }

    let cheio = vec![item(Tipo::Mouse, "Mouse", Situacao::Normal, Some(100))];
    let um_digito = vec![item(Tipo::Mouse, "Mouse", Situacao::Baixo, Some(5))];
    let quatro = [
        referencia[..3].to_vec(),
        vec![item(Tipo::Caixa, "JBL Go", Situacao::Normal, Some(65))],
    ]
    .concat();
    let normal = vec![item(Tipo::Mouse, "Mouse", Situacao::Normal, Some(75))];
    for (caso, itens, modo) in [
        ("a-numero", &referencia, Bandeja::MaisBaixo),
        ("b-normal", &normal, Bandeja::MaisBaixo),
        ("c-digito", &um_digito, Bandeja::MaisBaixo),
        ("d-cheio", &cheio, Bandeja::MaisBaixo),
        ("e-vazio", &vec![], Bandeja::MaisBaixo),
        ("f-barra1", &normal, Bandeja::Barrinhas),
        ("g-barras3", &referencia, Bandeja::Barrinhas),
        ("h-barras4", &quatro, Bandeja::Barrinhas),
    ] {
        for tamanho in [16, 24] {
            for (tema, clara) in [("escura", false), ("clara", true)] {
                let itens = icone::itens_do_icone(itens);
                let superficie = icone::desenhar(&recursos, &itens, modo, tamanho, clara).unwrap();
                gravar(pasta, &format!("icone-{tema}-{caso}"), &superficie);
            }
        }
    }
}

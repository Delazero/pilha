//! Tela de configurações.

use windows::core::Result;

use super::desenho::{Alinhamento, Area, Fonte, Recursos, Tela, cores};
use super::pagina::{Alvo, BOTAO, FONTE_BOTAO, Pagina, barra_rolagem, botao_cheio};
use crate::config::{Bandeja, Config, LIMITES, Visual};

const LARGURA: f32 = 448.0;
const MARGEM: f32 = 20.0;
const TOPO: f32 = 16.0;
const ESPACO: f32 = 18.0;
const DENTRO: f32 = LARGURA - 2.0 * MARGEM;
/// Onde o conteúdo rolável começa. O espaço até aqui já conta como o primeiro `ESPACO`.
const CONTEUDO: f32 = TOPO + BOTAO + ESPACO;

const TITULO: Fonte = Fonte::nova(20.0, 600);
const ROTULO: Fonte = Fonte::nova(14.0, 400);
const OPCAO: Fonte = Fonte::nova(16.0, 400);

const ALTURA_ROTULO: f32 = 18.0;
const ROTULO_ATE_CAMPO: f32 = 8.0;
const CARTAO: f32 = 125.0;
const SELETOR: f32 = BOTAO + 8.0;
const LINHA: f32 = 48.0;

const Y_VISUAL: f32 = CONTEUDO;
const Y_BANDEJA: f32 = Y_VISUAL + ALTURA_ROTULO + ROTULO_ATE_CAMPO + CARTAO + ESPACO;
const Y_LIMITE: f32 = Y_BANDEJA + ALTURA_ROTULO + ROTULO_ATE_CAMPO + SELETOR + ESPACO;
const Y_CHAVES: f32 = Y_LIMITE + ALTURA_ROTULO + ROTULO_ATE_CAMPO + SELETOR + ESPACO;
const FIM: f32 = Y_CHAVES + 2.0 * LINHA;

pub struct Configuracoes<'a> {
    pub config: &'a Config,
    pub rolagem: f32,
    pub sobre: Option<Alvo>,
    pub foco: Option<Alvo>,
}

impl Pagina for Configuracoes<'_> {
    fn tamanho(&self, _: &Recursos) -> (f32, f32) {
        (LARGURA, FIM + MARGEM)
    }

    fn area_rolavel(&self, altura: f32) -> Area {
        // Começa um pouco acima do conteúdo para não cortar o anel de foco.
        let y = CONTEUDO - 4.0;
        Area::nova(0.0, y, LARGURA, altura - y - MARGEM)
    }

    fn alvos(&self) -> Vec<(Alvo, Area)> {
        let campo = |y: f32| y + ALTURA_ROTULO + ROTULO_ATE_CAMPO - self.rolagem;
        let mut alvos = vec![(
            Alvo::VerPainel,
            Area::nova(LARGURA - MARGEM - 99.0, TOPO, 99.0, BOTAO),
        )];

        let largura = (DENTRO - 12.0) / 2.0;
        for (indice, visual) in [Visual::Silhuetas, Visual::ListaCompacta]
            .into_iter()
            .enumerate()
        {
            let x = MARGEM + indice as f32 * (largura + 12.0);
            alvos.push((
                Alvo::Visual(visual),
                Area::nova(x, campo(Y_VISUAL), largura, CARTAO),
            ));
        }
        alvos.extend(botoes(
            campo(Y_BANDEJA),
            &[
                Alvo::Bandeja(Bandeja::MaisBaixo),
                Alvo::Bandeja(Bandeja::Barrinhas),
            ],
        ));
        alvos.extend(botoes(campo(Y_LIMITE), &LIMITES.map(Alvo::Limite)));
        for (indice, alvo) in [Alvo::MostrarDesconectados, Alvo::IniciarComWindows]
            .into_iter()
            .enumerate()
        {
            let y = Y_CHAVES + indice as f32 * LINHA - self.rolagem;
            alvos.push((alvo, Area::nova(MARGEM, y, DENTRO, LINHA)));
        }
        alvos
    }

    fn desenhar(&self, tela: &Tela, altura: f32) -> Result<()> {
        tela.caixa(Area::nova(0.0, 0.0, LARGURA, altura), 20.0, cores::FUNDO)?;
        tela.texto(
            "Configurações",
            MARGEM,
            TITULO.base_centrada(TOPO + BOTAO / 2.0),
            250.0,
            TITULO,
            cores::TEXTO,
            Alinhamento::Esquerda,
        )?;

        let visivel = self.area_rolavel(altura);
        tela.recortar(visivel, || {
            for (texto, y) in [
                ("Visual do painel", Y_VISUAL),
                ("Ao lado do relógio", Y_BANDEJA),
                ("Avisar quando a bateria chegar a", Y_LIMITE),
            ] {
                let y = y - self.rolagem;
                tela.texto(
                    texto,
                    MARGEM,
                    ROTULO.base_centrada(y + ALTURA_ROTULO / 2.0),
                    DENTRO,
                    ROTULO,
                    cores::SECUNDARIO,
                    Alinhamento::Esquerda,
                )?;
                if y != Y_VISUAL - self.rolagem {
                    let campo = y + ALTURA_ROTULO + ROTULO_ATE_CAMPO;
                    let fundo = Area::nova(MARGEM, campo, DENTRO, SELETOR);
                    tela.caixa(fundo, 12.0, cores::CARTAO)?;
                }
            }
            self.alvos()
                .into_iter()
                .filter(|(alvo, _)| *alvo != Alvo::VerPainel)
                .try_for_each(|(alvo, area)| self.alvo(tela, alvo, area))
        })?;
        barra_rolagem(tela, visivel, MARGEM, FIM - visivel.y, self.rolagem)?;

        let (alvo, area) = self.alvos()[0];
        self.alvo(tela, alvo, area)
    }
}

/// Divide um seletor em botões iguais, com 4 de margem e 4 entre eles.
fn botoes(y: f32, alvos: &[Alvo]) -> Vec<(Alvo, Area)> {
    let quantidade = alvos.len() as f32;
    let largura = (DENTRO - 8.0 - 4.0 * (quantidade - 1.0)) / quantidade;
    alvos
        .iter()
        .enumerate()
        .map(|(indice, alvo)| {
            let x = MARGEM + 4.0 + indice as f32 * (largura + 4.0);
            (*alvo, Area::nova(x, y + 4.0, largura, BOTAO))
        })
        .collect()
}

impl Configuracoes<'_> {
    fn alvo(&self, tela: &Tela, alvo: Alvo, area: Area) -> Result<()> {
        let config = self.config;
        // Onde o anel de foco vai e com qual raio.
        let anel = match alvo {
            Alvo::VerPainel => {
                botao_cheio(tela, area, "Ver painel")?;
                (area.recuada(-4.0), 14.0)
            }
            Alvo::Visual(visual) => {
                self.cartao(tela, visual, area)?;
                (area.recuada(-4.0), 18.0)
            }
            Alvo::Bandeja(bandeja) => {
                let texto = match bandeja {
                    Bandeja::MaisBaixo => "Só o mais baixo",
                    Bandeja::Barrinhas => "Todos em barrinhas",
                };
                self.opcao(tela, alvo, area, texto, config.bandeja == bandeja)?;
                (area.recuada(-3.0), 12.0)
            }
            Alvo::Limite(limite) => {
                let texto = format!("{limite}%");
                self.opcao(tela, alvo, area, &texto, config.limite == limite)?;
                (area.recuada(-3.0), 12.0)
            }
            Alvo::MostrarDesconectados => {
                let ligada = config.mostrar_desconectados;
                (chave(tela, area, "Mostrar desconectados", ligada)?, 17.0)
            }
            Alvo::IniciarComWindows => {
                let ligada = config.iniciar_com_windows;
                (chave(tela, area, "Iniciar com o Windows", ligada)?, 17.0)
            }
            Alvo::Configuracoes | Alvo::Atualizar => return Ok(()),
        };
        if self.foco == Some(alvo) {
            // Branco, para se distinguir da borda e do fundo da opção escolhida.
            tela.borda(anel.0, anel.1, 2.0, false, cores::TEXTO)?;
        }
        Ok(())
    }

    fn opcao(
        &self,
        tela: &Tela,
        alvo: Alvo,
        area: Area,
        texto: &str,
        escolhida: bool,
    ) -> Result<()> {
        let cor = if escolhida {
            tela.caixa(area, 9.0, cores::CARGA)?;
            cores::SOBRE_CARGA
        } else {
            if self.sobre == Some(alvo) {
                tela.caixa(area, 9.0, cores::VAZIO)?;
            }
            cores::TEXTO
        };
        tela.texto(
            texto,
            area.x,
            FONTE_BOTAO.base_centrada(area.y + area.altura / 2.0),
            area.largura,
            FONTE_BOTAO,
            cor,
            Alinhamento::Centro,
        )
    }

    fn cartao(&self, tela: &Tela, visual: Visual, area: Area) -> Result<()> {
        tela.caixa(area, 14.0, cores::CARTAO)?;
        if self.config.visual == visual {
            tela.borda(area, 14.0, 2.0, false, cores::CARGA)?;
        } else if self.sobre == Some(Alvo::Visual(visual)) {
            tela.borda(area, 14.0, 2.0, false, cores::DESCONECTADO)?;
        }
        let texto = match visual {
            Visual::Silhuetas => {
                miniatura_silhuetas(tela, area.x + 61.0, area.y + 16.0)?;
                "Silhuetas"
            }
            Visual::ListaCompacta => {
                miniatura_lista(tela, area.x + 49.0, area.y + 20.0)?;
                "Lista compacta"
            }
        };
        tela.texto(
            texto,
            area.x,
            area.y + 105.0,
            area.largura,
            FONTE_BOTAO,
            cores::TEXTO,
            Alinhamento::Centro,
        )
    }
}

fn miniatura_silhuetas(tela: &Tela, x: f32, y: f32) -> Result<()> {
    for (cx, cy) in [(0.0, 0.0), (40.0, 0.0), (0.0, 34.0), (40.0, 34.0)] {
        tela.caixa(Area::nova(x + cx, y + cy, 36.0, 30.0), 5.0, cores::VAZIO)?;
    }
    for (dx, dy, largura, altura, raio, cor) in [
        (12.0, 6.0, 12.0, 18.0, 6.0, cores::CARGA),
        (48.0, 12.0, 20.0, 10.0, 4.0, cores::CARGA),
        (11.0, 41.0, 5.0, 16.0, 2.5, cores::BAIXO_CARGA),
        (20.0, 41.0, 5.0, 16.0, 2.5, cores::BAIXO_CARGA),
        (48.0, 43.0, 20.0, 13.0, 3.0, cores::CARGA),
    ] {
        tela.caixa(Area::nova(x + dx, y + dy, largura, altura), raio, cor)?;
    }
    Ok(())
}

fn miniatura_lista(tela: &Tela, x: f32, y: f32) -> Result<()> {
    for (indice, (largura, cor)) in [
        (14.0, cores::BAIXO_CARGA),
        (42.0, cores::CARGA),
        (88.0, cores::CARGA),
    ]
    .into_iter()
    .enumerate()
    {
        let y = y + indice as f32 * 20.0;
        tela.caixa(Area::nova(x, y, 100.0, 16.0), 4.0, cores::VAZIO)?;
        tela.caixa(Area::nova(x, y, largura, 16.0), 4.0, cor)?;
    }
    Ok(())
}

/// Devolve a área do anel de foco, em volta da chave.
fn chave(tela: &Tela, area: Area, texto: &str, ligada: bool) -> Result<Area> {
    let centro = area.y + area.altura / 2.0;
    tela.texto(
        texto,
        area.x,
        OPCAO.base_centrada(centro),
        area.largura - 60.0,
        OPCAO,
        cores::TEXTO,
        Alinhamento::Esquerda,
    )?;
    let trilho = Area::nova(area.direita() - 46.0, centro - 13.0, 46.0, 26.0);
    let (fundo, botao, x) = if ligada {
        (cores::CARGA, cores::SOBRE_CARGA, trilho.direita() - 23.0)
    } else {
        (cores::DESCONECTADO, cores::CHAVE_DESLIGADA, trilho.x + 3.0)
    };
    tela.caixa(trilho, 13.0, fundo)?;
    tela.caixa(Area::nova(x, trilho.y + 3.0, 20.0, 20.0), 10.0, botao)?;
    Ok(trilho.recuada(-4.0))
}

#[cfg(test)]
mod testes {
    use super::*;

    fn tela(config: &Config, rolagem: f32) -> Configuracoes<'_> {
        Configuracoes {
            config,
            rolagem,
            sobre: None,
            foco: None,
        }
    }

    #[test]
    fn todas_as_opcoes_do_spec_tem_alvo_sem_sobreposicao() {
        let config = Config::default();
        let alvos = tela(&config, 0.0).alvos();
        assert_eq!(alvos.len(), 1 + 2 + 2 + 4 + 2);
        for (i, (_, a)) in alvos.iter().enumerate() {
            assert!(a.altura >= 44.0);
            for (_, b) in &alvos[i + 1..] {
                let separados =
                    a.direita() <= b.x || b.direita() <= a.x || a.base() <= b.y || b.base() <= a.y;
                assert!(separados, "{a:?} {b:?}");
            }
        }
    }

    #[test]
    fn alvo_escondido_pela_rolagem_nao_recebe_clique() {
        let config = Config::default();
        let altura = 300.0;
        let rolada = tela(&config, 100.0);
        // O cartão rolou para baixo do botão "Ver painel" e do título.
        assert_eq!(rolada.alvo_em(380.0, 40.0, altura), Some(Alvo::VerPainel));
        assert_eq!(rolada.alvo_em(60.0, 40.0, altura), None);
        assert_eq!(
            rolada.alvo_em(60.0, 80.0, altura),
            Some(Alvo::Visual(Visual::Silhuetas))
        );
        // O Tab traz a última chave para a vista.
        let ajuste = tela(&config, 0.0).ajuste_para_ver(Alvo::IniciarComWindows, altura);
        let ajustada = tela(&config, ajuste);
        assert_eq!(
            ajustada.ajuste_para_ver(Alvo::IniciarComWindows, altura),
            0.0
        );
    }
}

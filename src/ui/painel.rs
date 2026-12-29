//! Os dois visuais do painel: medidas, ordem e desenho.

use windows::core::Result;

use super::desenho::{Alinhamento, Area, Fonte, Recursos, Tela, cores};
use super::{silhuetas, textos};
use crate::config::Visual;
use crate::modelo::Tipo;
use crate::nucleo::{Item, Situacao};

const BOTAO: f32 = 44.0;
const TITULO: Fonte = Fonte::nova(20.0, 600);
const TITULO_LISTA: Fonte = Fonte::nova(16.0, 600);
const TIPO: Fonte = Fonte::nova(16.0, 500);
const NUMERO: Fonte = Fonte::nova(26.0, 600);
const NUMERO_LISTA: Fonte = Fonte::nova(20.0, 600);
const APOIO: Fonte = Fonte::nova(13.0, 400);
const DESCONECTADO: Fonte = Fonte::nova(14.0, 400);
const MENSAGEM: Fonte = Fonte::nova(14.0, 400);

const COLUNA: f32 = 198.0;
const ESPACO: f32 = 12.0;
/// 14 de margem mais 1 da borda, que na referência existe em todos os cartões.
const RECHEIO: f32 = 15.0;
const SILHUETA: f32 = 112.0;
const CARTAO: f32 = 211.0;

const LINHA: f32 = 48.0;
const LINHA_DESCONECTADO: f32 = 40.0;
const ESPACO_LISTA: f32 = 4.0;

/// Partes clicáveis do painel.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Alvo {
    Configuracoes,
    Atualizar,
}

/// O que o painel mostra em um dado momento.
pub struct Vista<'a> {
    pub visual: Visual,
    /// Já filtrados e ordenados por [`ordenar`].
    pub itens: &'a [Item],
    /// A primeira leitura ainda não terminou.
    pub lendo: bool,
    /// Hora local, em segundos.
    pub agora: i64,
    pub rolagem: f32,
    pub sobre: Option<Alvo>,
    pub foco: Option<Alvo>,
}

pub fn ordenar(visual: Visual, itens: &[Item], mostrar_desconectados: bool) -> Vec<Item> {
    let mut itens: Vec<Item> = itens
        .iter()
        .filter(|item| mostrar_desconectados || item.situacao != Situacao::Desconectado)
        .cloned()
        .collect();
    match visual {
        Visual::Silhuetas => itens.sort_by_key(|item| match item.tipo {
            Tipo::Mouse => 0,
            Tipo::Controle => 1,
            Tipo::Fone => 2,
            Tipo::Caixa => 3,
            _ => 4,
        }),
        Visual::ListaCompacta => itens.sort_by_key(|item| {
            (
                item.situacao == Situacao::Desconectado,
                item.leitura.map_or(u8::MAX, |leitura| leitura.porcentagem),
            )
        }),
    }
    itens
}

struct Medidas {
    largura: f32,
    raio: f32,
    margem: f32,
    topo: f32,
    /// Onde o conteúdo rolável começa.
    conteudo: f32,
}

fn medidas(visual: Visual) -> Medidas {
    match visual {
        Visual::Silhuetas => Medidas {
            largura: 448.0,
            raio: 20.0,
            margem: 20.0,
            topo: 12.0,
            conteudo: 64.0,
        },
        Visual::ListaCompacta => Medidas {
            largura: 320.0,
            raio: 16.0,
            margem: 8.0,
            topo: 4.0,
            conteudo: 52.0,
        },
    }
}

impl Vista<'_> {
    /// Tamanho do painel sem limite de altura.
    pub fn tamanho(&self, recursos: &Recursos) -> (f32, f32) {
        let m = medidas(self.visual);
        (
            m.largura,
            m.conteudo + self.altura_conteudo(recursos) + m.margem,
        )
    }

    /// Quanto dá para rolar quando o painel tem só `altura`.
    pub fn rolagem_maxima(&self, recursos: &Recursos, altura: f32) -> f32 {
        (self.tamanho(recursos).1 - altura).max(0.0)
    }

    fn altura_conteudo(&self, recursos: &Recursos) -> f32 {
        if self.itens.is_empty() {
            let texto = 2.0 * MENSAGEM.altura_linha();
            return if self.lendo {
                texto
            } else {
                texto + ESPACO + BOTAO
            };
        }
        match self.visual {
            Visual::Silhuetas => {
                let linhas = self.itens.len().div_ceil(2) as f32;
                linhas * (self.altura_cartao(recursos) + ESPACO) - ESPACO
            }
            Visual::ListaCompacta => {
                let soma: f32 = self
                    .itens
                    .iter()
                    .map(|item| altura_linha(item) + ESPACO_LISTA)
                    .sum();
                soma - ESPACO_LISTA
            }
        }
    }

    /// Os cartões crescem juntos quando algum texto de apoio precisa de duas linhas.
    fn altura_cartao(&self, recursos: &Recursos) -> f32 {
        CARTAO + (self.linhas_apoio(recursos) - 1) as f32 * APOIO.altura_linha()
    }

    fn linhas_apoio(&self, recursos: &Recursos) -> u32 {
        let cabe = |item: &Item| {
            recursos.largura_texto(&textos::apoio(item, self.agora), APOIO)
                <= COLUNA - 2.0 * RECHEIO
        };
        if self.itens.iter().all(cabe) { 1 } else { 2 }
    }

    /// Partes clicáveis, na ordem do Tab.
    pub fn alvos(&self) -> Vec<(Alvo, Area)> {
        let m = medidas(self.visual);
        // Nas silhuetas, o botão avança na margem para o desenho alinhar com os cartões.
        let x = match self.visual {
            Visual::Silhuetas => m.largura - 10.0 - BOTAO,
            Visual::ListaCompacta => m.largura - m.margem - BOTAO,
        };
        let mut alvos = vec![(Alvo::Configuracoes, Area::nova(x, m.topo, BOTAO, BOTAO))];
        if self.itens.is_empty() && !self.lendo {
            let y = m.conteudo + 2.0 * MENSAGEM.altura_linha() + ESPACO;
            let area = Area::nova(margem_texto(self.visual), y, 104.0, BOTAO);
            alvos.push((Alvo::Atualizar, area));
        }
        alvos
    }

    pub fn alvo_em(&self, x: f32, y: f32) -> Option<Alvo> {
        self.alvos()
            .into_iter()
            .find(|(_, area)| area.contem(x, y))
            .map(|(alvo, _)| alvo)
    }

    pub fn desenhar(&self, tela: &Tela, altura: f32) -> Result<()> {
        let m = medidas(self.visual);
        tela.caixa(
            Area::nova(0.0, 0.0, m.largura, altura),
            m.raio,
            cores::FUNDO,
        )?;

        let titulo = match self.visual {
            Visual::Silhuetas => TITULO,
            Visual::ListaCompacta => TITULO_LISTA,
        };
        tela.texto(
            "Bateria",
            margem_texto(self.visual),
            titulo.base_centrada(m.topo + BOTAO / 2.0),
            200.0,
            titulo,
            cores::TEXTO,
            Alinhamento::Esquerda,
        )?;

        let visivel = Area::nova(0.0, m.conteudo, m.largura, altura - m.conteudo - m.margem);
        tela.recortar(visivel, || self.conteudo(tela, &m))?;
        self.barra_rolagem(tela, &m, visivel)?;
        for (alvo, area) in self.alvos() {
            self.botao(tela, alvo, area)?;
        }
        Ok(())
    }

    fn conteudo(&self, tela: &Tela, m: &Medidas) -> Result<()> {
        let mut y = m.conteudo - self.rolagem;
        if self.itens.is_empty() {
            let texto = if self.lendo {
                "Lendo os aparelhos…"
            } else {
                "Nenhum aparelho encontrado. Conecte um e clique em Atualizar."
            };
            let x = margem_texto(self.visual);
            return tela.texto_em_linhas(
                texto,
                x,
                y + MENSAGEM.tamanho,
                m.largura - 2.0 * x,
                2,
                MENSAGEM,
                cores::SECUNDARIO,
                Alinhamento::Esquerda,
            );
        }
        match self.visual {
            Visual::Silhuetas => {
                let altura = self.altura_cartao(tela.recursos);
                let linhas = self.linhas_apoio(tela.recursos);
                for (indice, item) in self.itens.iter().enumerate() {
                    let area = Area::nova(
                        m.margem + (indice % 2) as f32 * (COLUNA + ESPACO),
                        y + (indice / 2) as f32 * (altura + ESPACO),
                        COLUNA,
                        altura,
                    );
                    self.cartao(tela, item, area, linhas)?;
                }
            }
            Visual::ListaCompacta => {
                for item in self.itens {
                    let altura = altura_linha(item);
                    let area = Area::nova(m.margem, y, m.largura - 2.0 * m.margem, altura);
                    self.linha(tela, item, area)?;
                    y += altura + ESPACO_LISTA;
                }
            }
        }
        Ok(())
    }

    fn cartao(&self, tela: &Tela, item: &Item, area: Area, linhas: u32) -> Result<()> {
        let (carga, vazio, numero, apoio) = match item.situacao {
            Situacao::Baixo => (
                cores::BAIXO_CARGA,
                cores::BAIXO_VAZIO,
                cores::BAIXO_TEXTO,
                cores::BAIXO_TEXTO,
            ),
            Situacao::Desconectado => (
                cores::DESCONECTADO,
                cores::DESCONECTADO_VAZIO,
                cores::SECUNDARIO,
                cores::SECUNDARIO,
            ),
            Situacao::SemLeitura => (
                cores::CARGA,
                cores::VAZIO,
                cores::SECUNDARIO,
                cores::SECUNDARIO,
            ),
            Situacao::Normal | Situacao::Carregando => {
                (cores::CARGA, cores::VAZIO, cores::TEXTO, cores::SECUNDARIO)
            }
        };
        match item.situacao {
            Situacao::Desconectado => {
                tela.borda(area, 14.0, 1.5, true, cores::DESCONECTADO)?;
            }
            Situacao::Baixo => tela.caixa(area, 14.0, cores::BAIXO_FUNDO)?,
            _ => tela.caixa(area, 14.0, cores::CARTAO)?,
        }

        let dentro = area.recuada(RECHEIO);
        silhuetas::desenhar(
            tela,
            item.tipo,
            Area::nova(
                area.x + (area.largura - SILHUETA) / 2.0,
                dentro.y,
                SILHUETA,
                SILHUETA,
            ),
            item.leitura.map(|leitura| leitura.porcentagem),
            carga,
            vazio,
        )?;

        let base = dentro.y + SILHUETA + 10.0 + NUMERO.tamanho;
        let texto = textos::porcentagem(item);
        let ocupado = tela.recursos.largura_texto(&texto, NUMERO) + 8.0;
        tela.texto(
            item.tipo.texto(),
            dentro.x,
            base,
            dentro.largura - ocupado,
            TIPO,
            cores::TEXTO,
            Alinhamento::Esquerda,
        )?;
        tela.texto(
            &texto,
            dentro.x,
            base,
            dentro.largura,
            NUMERO,
            numero,
            Alinhamento::Direita,
        )?;
        tela.texto_em_linhas(
            &textos::apoio(item, self.agora),
            dentro.x,
            base + 0.26 * NUMERO.tamanho + 10.0 + APOIO.tamanho,
            dentro.largura,
            linhas,
            APOIO,
            apoio,
            Alinhamento::Esquerda,
        )
    }

    fn linha(&self, tela: &Tela, item: &Item, area: Area) -> Result<()> {
        let x = area.x + 14.0;
        let largura = area.largura - 28.0;
        let centro = area.y + area.altura / 2.0;

        if item.situacao == Situacao::Desconectado {
            let (nome, valor) = textos::linha_desconectado(item, self.agora);
            let base = DESCONECTADO.base_centrada(centro);
            let ocupado = tela.recursos.largura_texto(&valor, DESCONECTADO) + 12.0;
            tela.texto(
                &nome,
                x,
                base,
                largura - ocupado,
                DESCONECTADO,
                cores::SECUNDARIO,
                Alinhamento::Esquerda,
            )?;
            return tela.texto(
                &valor,
                x,
                base,
                largura,
                DESCONECTADO,
                cores::SECUNDARIO,
                Alinhamento::Direita,
            );
        }

        let (fundo, preenchimento, numero) = match item.situacao {
            Situacao::Baixo => (cores::BAIXO_FUNDO, cores::BAIXO_LINHA, cores::BAIXO_TEXTO),
            Situacao::SemLeitura => (cores::CARTAO, cores::LINHA, cores::SECUNDARIO),
            _ => (cores::CARTAO, cores::LINHA, cores::TEXTO),
        };
        tela.caixa(area, 10.0, fundo)?;
        if let Some(leitura) = item.leitura.filter(|leitura| leitura.porcentagem > 0) {
            let carga = Area {
                largura: area.largura * f32::from(leitura.porcentagem) / 100.0,
                ..area
            };
            tela.recortar(carga, || tela.caixa(area, 10.0, preenchimento))?;
        }

        let valor = textos::porcentagem(item);
        let livre = largura - tela.recursos.largura_texto(&valor, NUMERO_LISTA) - 12.0;
        let base = TIPO.base_centrada(centro);
        tela.texto(
            &item.nome,
            x,
            base,
            livre,
            TIPO,
            cores::TEXTO,
            Alinhamento::Esquerda,
        )?;
        if let Some(complemento) = textos::complemento(item, self.agora) {
            let usado = tela.recursos.largura_texto(&item.nome, TIPO) + 8.0;
            if usado + tela.recursos.largura_texto(&complemento, APOIO) <= livre {
                tela.texto(
                    &complemento,
                    x + usado,
                    base,
                    livre - usado,
                    APOIO,
                    cores::TEXTO,
                    Alinhamento::Esquerda,
                )?;
            }
        }
        tela.texto(
            &valor,
            x,
            NUMERO_LISTA.base_centrada(centro),
            largura,
            NUMERO_LISTA,
            numero,
            Alinhamento::Direita,
        )
    }

    fn barra_rolagem(&self, tela: &Tela, m: &Medidas, visivel: Area) -> Result<()> {
        let total = self.altura_conteudo(tela.recursos);
        if total <= visivel.altura + 0.5 {
            return Ok(());
        }
        let altura = (visivel.altura * visivel.altura / total).max(24.0);
        let caminho = visivel.altura - altura;
        let y = visivel.y + caminho * (self.rolagem / (total - visivel.altura)).clamp(0.0, 1.0);
        let area = Area::nova(m.largura - m.margem / 2.0 - 2.0, y, 4.0, altura);
        tela.caixa(area, 2.0, cores::DESCONECTADO)
    }

    fn botao(&self, tela: &Tela, alvo: Alvo, area: Area) -> Result<()> {
        let sobre = self.sobre == Some(alvo);
        match alvo {
            Alvo::Configuracoes => {
                if sobre {
                    tela.caixa(area, 10.0, cores::CARTAO)?;
                }
                let miolo = if sobre { cores::CARTAO } else { cores::FUNDO };
                let (cx, cy) = (area.x + BOTAO / 2.0, area.y + BOTAO / 2.0);
                // Na lista, o desenho acompanha o título menor.
                let u = match self.visual {
                    Visual::Silhuetas => 1.0,
                    Visual::ListaCompacta => 0.9,
                };
                for (dy, dx) in [(-3.65, 1.85), (3.65, -1.85)] {
                    let y = cy + dy * u;
                    tela.linha(
                        (cx - 7.3 * u, y),
                        (cx + 7.3 * u, y),
                        1.9 * u,
                        cores::SECUNDARIO,
                    )?;
                    tela.anel(
                        (cx + dx * u, y),
                        2.75 * u,
                        1.9 * u,
                        cores::SECUNDARIO,
                        miolo,
                    )?;
                }
            }
            Alvo::Atualizar => {
                let fonte = Fonte::nova(15.0, 500);
                tela.caixa(area, 10.0, cores::CARGA)?;
                tela.texto(
                    "Atualizar",
                    area.x,
                    fonte.base_centrada(area.y + BOTAO / 2.0),
                    area.largura,
                    fonte,
                    cores::SOBRE_CARGA,
                    Alinhamento::Centro,
                )?;
            }
        }
        if self.foco == Some(alvo) {
            // O anel fica dentro do ícone e fora do botão cheio, onde contrasta com o fundo.
            let area = match alvo {
                Alvo::Configuracoes => area.recuada(4.0),
                Alvo::Atualizar => area.recuada(-4.0),
            };
            tela.borda(area, 12.0, 2.0, false, cores::CARGA)?;
        }
        Ok(())
    }
}

fn altura_linha(item: &Item) -> f32 {
    if item.situacao == Situacao::Desconectado {
        LINHA_DESCONECTADO
    } else {
        LINHA
    }
}

/// Alinha o título com o texto das linhas na lista e com os cartões nas silhuetas.
fn margem_texto(visual: Visual) -> f32 {
    match visual {
        Visual::Silhuetas => 20.0,
        Visual::ListaCompacta => 22.0,
    }
}

#[cfg(test)]
mod testes {
    use super::*;
    use crate::modelo::{Carga, Conexao, Leitura};

    fn item(tipo: Tipo, situacao: Situacao, porcentagem: Option<u8>) -> Item {
        Item {
            id: format!("{tipo:?}"),
            nome: format!("{tipo:?}"),
            tipo,
            conexao: Conexao::Bluetooth,
            situacao,
            leitura: porcentagem.map(|porcentagem| Leitura {
                porcentagem,
                carga: Carga::Descarregando,
            }),
            hora: Some(0),
            atual: true,
        }
    }

    fn exemplos() -> Vec<Item> {
        vec![
            item(Tipo::Celular, Situacao::Normal, Some(50)),
            item(Tipo::Caixa, Situacao::Desconectado, Some(5)),
            item(Tipo::Fone, Situacao::SemLeitura, None),
            item(Tipo::Controle, Situacao::Normal, Some(40)),
            item(Tipo::Mouse, Situacao::Normal, Some(88)),
        ]
    }

    fn tipos(visual: Visual, desconectados: bool) -> Vec<Tipo> {
        ordenar(visual, &exemplos(), desconectados)
            .iter()
            .map(|item| item.tipo)
            .collect()
    }

    #[test]
    fn cada_visual_tem_sua_ordem() {
        use Tipo::*;
        assert_eq!(
            tipos(Visual::Silhuetas, true),
            [Mouse, Controle, Fone, Caixa, Celular]
        );
        assert_eq!(
            tipos(Visual::ListaCompacta, true),
            [Controle, Celular, Mouse, Fone, Caixa]
        );
        assert_eq!(
            tipos(Visual::ListaCompacta, false),
            [Controle, Celular, Mouse, Fone]
        );
    }

    #[test]
    fn altura_acompanha_os_itens_e_a_rolagem_cobre_o_resto() {
        let recursos = Recursos::novos().unwrap();
        assert!(recursos.outfit_carregada());
        let itens = ordenar(Visual::ListaCompacta, &exemplos(), true);
        let vista = Vista {
            visual: Visual::ListaCompacta,
            itens: &itens,
            lendo: false,
            agora: 0,
            rolagem: 0.0,
            sobre: None,
            foco: None,
        };
        // 52 de topo, 4 linhas de 48, 1 de 40, 4 espaços de 4 e 8 de margem.
        assert_eq!(vista.tamanho(&recursos), (320.0, 308.0));
        assert_eq!(vista.rolagem_maxima(&recursos, 208.0), 100.0);
        assert_eq!(vista.rolagem_maxima(&recursos, 400.0), 0.0);
    }

    #[test]
    fn painel_vazio_oferece_atualizar() {
        let mut vista = Vista {
            visual: Visual::Silhuetas,
            itens: &[],
            lendo: false,
            agora: 0,
            rolagem: 0.0,
            sobre: None,
            foco: None,
        };
        let (alvo, area) = vista.alvos()[1];
        assert_eq!(alvo, Alvo::Atualizar);
        assert_eq!(vista.alvo_em(area.x + 1.0, area.y + 1.0), Some(alvo));
        vista.lendo = true;
        assert_eq!(vista.alvos().len(), 1);
    }
}

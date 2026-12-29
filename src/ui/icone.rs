//! Desenho do ícone da bandeja.

use windows::core::Result;

use super::desenho::{Alinhamento, Area, Cor, Fonte, Recursos, Superficie, Tela, cores};
use crate::config::Bandeja;
use crate::nucleo::{Item, Situacao};

struct Paleta {
    normal: Cor,
    baixo: Cor,
    /// Trilho das barrinhas.
    trilho: Cor,
    contorno: Cor,
}

const ESCURA: Paleta = Paleta {
    normal: cores::CARGA,
    baixo: cores::BAIXO_CARGA,
    trilho: cores::VAZIO,
    contorno: cores::SECUNDARIO,
};
/// Na barra de tarefas clara, os tons claros do painel sumiriam.
const CLARA: Paleta = Paleta {
    normal: cores::LINHA,
    baixo: cores::BAIXO_LINHA,
    trilho: cores::SECUNDARIO,
    contorno: cores::DESCONECTADO,
};

/// Conectados com leitura, do menor para o maior: é o que o ícone e a dica mostram.
pub fn itens_do_icone(itens: &[Item]) -> Vec<Item> {
    let mut itens: Vec<Item> = itens
        .iter()
        .filter(|item| item.situacao != Situacao::Desconectado && item.leitura.is_some())
        .cloned()
        .collect();
    itens.sort_by_key(|item| item.leitura.map(|leitura| leitura.porcentagem));
    itens
}

/// `itens` vem de [`itens_do_icone`]; `tamanho` é o lado em pixels reais.
pub fn desenhar(
    recursos: &Recursos,
    itens: &[Item],
    modo: Bandeja,
    tamanho: i32,
    barra_clara: bool,
) -> Result<Superficie> {
    let paleta = if barra_clara { &CLARA } else { &ESCURA };
    recursos.desenhar(tamanho, tamanho, 1.0, |tela| {
        let lado = tamanho as f32;
        let Some(menor) = itens.first() else {
            return bateria(tela, lado, paleta.contorno, false);
        };
        if modo == Bandeja::Barrinhas {
            return barrinhas(tela, itens, tamanho, paleta);
        }
        match menor.leitura.map(|leitura| leitura.porcentagem) {
            Some(100) => bateria(tela, lado, cor(menor, paleta), true),
            Some(valor) => numero(tela, valor, lado, cor(menor, paleta)),
            None => Ok(()),
        }
    })
}

fn cor(item: &Item, paleta: &Paleta) -> Cor {
    if item.situacao == Situacao::Baixo {
        paleta.baixo
    } else {
        paleta.normal
    }
}

fn numero(tela: &Tela, valor: u8, lado: f32, cor: Cor) -> Result<()> {
    let texto = valor.to_string();
    let mut fonte = Fonte::nova(lado, 600);
    let largura = tela.recursos.largura_texto(&texto, fonte);
    if largura > lado {
        fonte.tamanho *= lado / largura;
    }
    // Algarismos da Outfit têm 0,7 da altura da fonte.
    let base = ((lado + 0.7 * fonte.tamanho) / 2.0).round();
    tela.texto(
        &texto,
        -lado,
        base,
        lado * 3.0,
        fonte,
        cor,
        Alinhamento::Centro,
    )
}

fn bateria(tela: &Tela, lado: f32, cor: Cor, cheia: bool) -> Result<()> {
    let u = lado / 16.0;
    let corpo = Area::nova(3.0 * u, 3.0 * u, 10.0 * u, 13.0 * u);
    tela.caixa(Area::nova(6.0 * u, u, 4.0 * u, 2.0 * u), 0.5 * u, cor)?;
    if cheia {
        tela.caixa(corpo, 2.0 * u, cor)
    } else {
        tela.borda(corpo, 2.0 * u, 1.5 * u, false, cor)
    }
}

/// Até 4 barras, alinhadas aos pixels para não borrar.
fn barrinhas(tela: &Tela, itens: &[Item], tamanho: i32, paleta: &Paleta) -> Result<()> {
    let itens = &itens[..itens.len().min(4)];
    let quantidade = itens.len() as i32;
    let espaco = (tamanho / if quantidade == 4 { 16 } else { 8 }).max(1);
    let largura = ((tamanho - espaco * (quantidade - 1)) / quantidade).min(tamanho * 3 / 8);
    let ocupado = largura * quantidade + espaco * (quantidade - 1);
    let raio = largura as f32 / 4.0;
    for (indice, item) in itens.iter().enumerate() {
        let x = (tamanho - ocupado) / 2 + indice as i32 * (largura + espaco);
        let barra = Area::nova(x as f32, 0.0, largura as f32, tamanho as f32);
        tela.caixa(barra, raio, paleta.trilho)?;
        let porcentagem = item.leitura.map_or(0, |leitura| leitura.porcentagem);
        if porcentagem == 0 {
            continue;
        }
        let altura = (tamanho as f32 * f32::from(porcentagem) / 100.0)
            .round()
            .max(1.0);
        let carga = Area::nova(barra.x, barra.base() - altura, barra.largura, altura);
        tela.recortar(carga, || tela.caixa(barra, raio, cor(item, paleta)))?;
    }
    Ok(())
}

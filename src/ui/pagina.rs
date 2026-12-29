//! O que o painel e a tela de configurações têm em comum.

use windows::core::Result;

use super::desenho::{Alinhamento, Area, Fonte, Recursos, Tela, cores};
use crate::config::{Bandeja, Visual};

pub const BOTAO: f32 = 44.0;
pub const FONTE_BOTAO: Fonte = Fonte::nova(15.0, 500);

/// Partes clicáveis.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Alvo {
    Configuracoes,
    Atualizar,
    VerPainel,
    Visual(Visual),
    Bandeja(Bandeja),
    Limite(u8),
    MostrarDesconectados,
    IniciarComWindows,
}

impl Alvo {
    /// Fica no conteúdo que rola, e não no topo fixo.
    fn rolavel(self) -> bool {
        !matches!(self, Alvo::Configuracoes | Alvo::VerPainel)
    }
}

/// Todas as medidas são em px a 100%.
pub trait Pagina {
    /// Tamanho sem limite de altura.
    fn tamanho(&self, recursos: &Recursos) -> (f32, f32);

    /// Partes clicáveis, na ordem do Tab, já com a rolagem aplicada.
    fn alvos(&self) -> Vec<(Alvo, Area)>;

    /// Parte rolável, quando a janela tem `altura`.
    fn area_rolavel(&self, altura: f32) -> Area;

    fn desenhar(&self, tela: &Tela, altura: f32) -> Result<()>;

    fn rolagem_maxima(&self, recursos: &Recursos, altura: f32) -> f32 {
        (self.tamanho(recursos).1 - altura).max(0.0)
    }

    fn alvo_em(&self, x: f32, y: f32, altura: f32) -> Option<Alvo> {
        let visivel = self.area_rolavel(altura).contem(x, y);
        self.alvos()
            .into_iter()
            .find(|(alvo, area)| area.contem(x, y) && (visivel || !alvo.rolavel()))
            .map(|(alvo, _)| alvo)
    }

    /// Quanto somar à rolagem para o alvo ficar inteiro à vista.
    fn ajuste_para_ver(&self, alvo: Alvo, altura: f32) -> f32 {
        let visivel = self.area_rolavel(altura);
        let Some((_, area)) = self.alvos().into_iter().find(|(a, _)| *a == alvo) else {
            return 0.0;
        };
        // Espaço para o anel de foco.
        let area = area.recuada(-4.0);
        if !alvo.rolavel() {
            0.0
        } else if area.y < visivel.y {
            area.y - visivel.y
        } else {
            (area.base() - visivel.base()).max(0.0)
        }
    }
}

/// Barra fina à direita, só quando o conteúdo não cabe.
pub fn barra_rolagem(
    tela: &Tela,
    visivel: Area,
    margem: f32,
    total: f32,
    rolagem: f32,
) -> Result<()> {
    if total <= visivel.altura + 0.5 {
        return Ok(());
    }
    let altura = (visivel.altura * visivel.altura / total).max(24.0);
    let caminho = visivel.altura - altura;
    let y = visivel.y + caminho * (rolagem / (total - visivel.altura)).clamp(0.0, 1.0);
    let area = Area::nova(visivel.direita() - margem / 2.0 - 2.0, y, 4.0, altura);
    tela.caixa(area, 2.0, cores::DESCONECTADO)
}

pub fn botao_cheio(tela: &Tela, area: Area, texto: &str) -> Result<()> {
    tela.caixa(area, 10.0, cores::CARGA)?;
    tela.texto(
        texto,
        area.x,
        FONTE_BOTAO.base_centrada(area.y + area.altura / 2.0),
        area.largura,
        FONTE_BOTAO,
        cores::SOBRE_CARGA,
        Alinhamento::Centro,
    )
}

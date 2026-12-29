//! Formas dos aparelhos, em uma área de 100 × 100.

use windows::Win32::Graphics::Direct2D::Common::{
    D2D_SIZE_F, D2D1_BEZIER_SEGMENT, D2D1_FIGURE_BEGIN_FILLED, D2D1_FIGURE_END_CLOSED,
    D2D1_FIGURE_END_OPEN,
};
use windows::Win32::Graphics::Direct2D::{
    D2D1_ARC_SEGMENT, D2D1_ARC_SIZE_LARGE, D2D1_ARC_SIZE_SMALL, D2D1_SWEEP_DIRECTION_CLOCKWISE,
    D2D1_SWEEP_DIRECTION_COUNTER_CLOCKWISE, ID2D1Factory, ID2D1PathGeometry,
};
use windows::core::Result;
use windows_numerics::Vector2;

use super::desenho::{Area, Cor, Tela, cores};
use crate::modelo::Tipo;

struct Silhueta {
    forma: &'static str,
    detalhes: &'static str,
    topo: f32,
    base: f32,
}

const MOUSE: Silhueta = Silhueta {
    forma: "M50 10C30 10 24 26 24 46L24 62C24 80 34 92 50 92C66 92 76 80 76 62L76 46C76 26 70 10 50 10Z",
    detalhes: "M50 24L50 38",
    topo: 10.0,
    base: 92.0,
};
const CONTROLE: Silhueta = Silhueta {
    forma: "M30 28C20 28 15 36 12 52C9 68 8 80 16 82C24 84 28 72 34 66L66 66C72 72 76 84 84 82C92 80 91 68 88 52C85 36 80 28 70 28Z",
    detalhes: "M36 56L40 56M60 56L64 56M27 42L27 42.1M73 42L73 42.1",
    topo: 28.0,
    base: 82.0,
};
const FONE: Silhueta = Silhueta {
    forma: "M22 20C34 16 44 24 44 36C44 44 40 48 36 50L36 78C36 84 26 84 26 78L26 50C16 46 12 40 12 32C12 26 16 22 22 20Z M78 20C66 16 56 24 56 36C56 44 60 48 64 50L64 78C64 84 74 84 74 78L74 50C84 46 88 40 88 32C88 26 84 22 78 20Z",
    detalhes: "",
    topo: 18.0,
    base: 83.0,
};
const CAIXA: Silhueta = Silhueta {
    forma: "M26 26L74 26C82 26 86 30 86 38L86 64C86 72 82 76 74 76L26 76C18 76 14 72 14 64L14 38C14 30 18 26 26 26Z",
    detalhes: "M50 37A14 14 0 0 1 50 65A14 14 0 0 1 50 37",
    topo: 26.0,
    base: 76.0,
};
/// Bateria genérica, para qualquer outro aparelho.
const OUTRO: Silhueta = Silhueta {
    forma: "M43 10L57 10C61 10 63 12 63 16L63 20L66 20C73 20 77 24 77 31L77 79C77 86 73 90 66 90L34 90C27 90 23 86 23 79L23 31C23 24 27 20 34 20L37 20L37 16C37 12 39 10 43 10Z",
    detalhes: "M42 34L58 34",
    topo: 10.0,
    base: 90.0,
};

/// Desenha a silhueta em `area` (quadrada), cheia até `porcentagem`.
pub fn desenhar(
    tela: &Tela,
    tipo: Tipo,
    area: Area,
    porcentagem: Option<u8>,
    carga: Cor,
    vazio: Cor,
) -> Result<()> {
    let silhueta = match tipo {
        Tipo::Mouse => &MOUSE,
        Tipo::Controle => &CONTROLE,
        Tipo::Fone => &FONE,
        Tipo::Caixa => &CAIXA,
        Tipo::Teclado | Tipo::Celular | Tipo::Outro => &OUTRO,
    };
    let forma = geometria(&tela.recursos.d2d, silhueta.forma)?;
    tela.transformar(area.x, area.y, area.largura / 100.0, || {
        tela.preencher(&forma, vazio)?;
        if let Some(porcentagem) = porcentagem {
            let y = nivel(silhueta.topo, silhueta.base, porcentagem);
            // Sobra embaixo para o recorte não suavizar a base da forma.
            tela.recortar(Area::nova(0.0, y, 100.0, 100.0 - y), || {
                tela.preencher(&forma, carga)
            })?;
        }
        if !silhueta.detalhes.is_empty() {
            let detalhes = geometria(&tela.recursos.d2d, silhueta.detalhes)?;
            tela.tracar(&detalhes, 5.0, cores::FUNDO)?;
        }
        Ok(())
    })
}

/// Altura em que a carga começa. Em 0% nada é pintado.
fn nivel(topo: f32, base: f32, porcentagem: u8) -> f32 {
    if porcentagem == 0 {
        return 100.0;
    }
    base - (base - topo) * f32::from(porcentagem) / 100.0
}

/// Separa um caminho SVG em comandos: `M`, `L`, `C`, `A` e `Z`, sempre absolutos.
fn comandos(caminho: &str) -> Vec<(char, Vec<f32>)> {
    let mut saida = Vec::new();
    let mut resto = caminho.trim();
    while let Some(letra) = resto.chars().next() {
        let fim = resto[1..]
            .find(|c: char| c.is_ascii_alphabetic())
            .map_or(resto.len(), |i| i + 1);
        let numeros = resto[1..fim]
            .split_whitespace()
            .filter_map(|n| n.parse().ok())
            .collect();
        saida.push((letra, numeros));
        resto = &resto[fim..];
    }
    saida
}

fn geometria(fabrica: &ID2D1Factory, caminho: &str) -> Result<ID2D1PathGeometry> {
    let ponto = |x: f32, y: f32| Vector2 { X: x, Y: y };
    unsafe {
        let forma = fabrica.CreatePathGeometry()?;
        let destino = forma.Open()?;
        let mut aberta = false;
        for (letra, numeros) in comandos(caminho) {
            match (letra, numeros.as_slice()) {
                ('M', &[x, y]) => {
                    if aberta {
                        destino.EndFigure(D2D1_FIGURE_END_OPEN);
                    }
                    destino.BeginFigure(ponto(x, y), D2D1_FIGURE_BEGIN_FILLED);
                    aberta = true;
                }
                ('L', &[x, y]) => destino.AddLine(ponto(x, y)),
                ('C', &[x1, y1, x2, y2, x, y]) => destino.AddBezier(&D2D1_BEZIER_SEGMENT {
                    point1: ponto(x1, y1),
                    point2: ponto(x2, y2),
                    point3: ponto(x, y),
                }),
                ('A', &[rx, ry, rotacao, grande, horario, x, y]) => {
                    destino.AddArc(&D2D1_ARC_SEGMENT {
                        point: ponto(x, y),
                        size: D2D_SIZE_F {
                            width: rx,
                            height: ry,
                        },
                        rotationAngle: rotacao,
                        sweepDirection: if horario != 0.0 {
                            D2D1_SWEEP_DIRECTION_CLOCKWISE
                        } else {
                            D2D1_SWEEP_DIRECTION_COUNTER_CLOCKWISE
                        },
                        arcSize: if grande != 0.0 {
                            D2D1_ARC_SIZE_LARGE
                        } else {
                            D2D1_ARC_SIZE_SMALL
                        },
                    })
                }
                ('Z', _) => {
                    destino.EndFigure(D2D1_FIGURE_END_CLOSED);
                    aberta = false;
                }
                _ => debug_assert!(false, "comando inválido: {letra} {numeros:?}"),
            }
        }
        if aberta {
            destino.EndFigure(D2D1_FIGURE_END_OPEN);
        }
        destino.Close()?;
        Ok(forma)
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn carga_vai_da_base_ao_topo() {
        assert_eq!(nivel(10.0, 92.0, 100), 10.0);
        assert_eq!(nivel(10.0, 90.0, 50), 50.0);
        assert_eq!(nivel(10.0, 92.0, 0), 100.0);
    }

    #[test]
    fn todos_os_caminhos_usam_comandos_conhecidos() {
        for silhueta in [&MOUSE, &CONTROLE, &FONE, &CAIXA, &OUTRO] {
            for (letra, numeros) in [comandos(silhueta.forma), comandos(silhueta.detalhes)].concat()
            {
                let esperados = match letra {
                    'M' | 'L' => 2,
                    'C' => 6,
                    'A' => 7,
                    'Z' => 0,
                    _ => panic!("comando {letra}"),
                };
                assert_eq!(numeros.len(), esperados);
            }
        }
    }
}

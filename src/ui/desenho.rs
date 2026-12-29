//! Camada fina sobre Direct2D e DirectWrite.
//!
//! O alvo desenha por software em um bitmap na memória: o painel é pequeno e muda pouco, e
//! assim o app não carrega o driver de vídeo.

use std::ffi::c_void;

use windows::Win32::Foundation::{E_FAIL, RECT};
use windows::Win32::Graphics::Direct2D::Common::{
    D2D_RECT_F, D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_COLOR_F, D2D1_PIXEL_FORMAT,
};
use windows::Win32::Graphics::Direct2D::{
    D2D1_ANTIALIAS_MODE_PER_PRIMITIVE, D2D1_CAP_STYLE_FLAT, D2D1_CAP_STYLE_ROUND,
    D2D1_DASH_STYLE_CUSTOM, D2D1_DASH_STYLE_SOLID, D2D1_DRAW_TEXT_OPTIONS_CLIP, D2D1_ELLIPSE,
    D2D1_FACTORY_TYPE_SINGLE_THREADED, D2D1_LINE_JOIN_ROUND, D2D1_RENDER_TARGET_PROPERTIES,
    D2D1_RENDER_TARGET_TYPE_SOFTWARE, D2D1_ROUNDED_RECT, D2D1_STROKE_STYLE_PROPERTIES,
    D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE, D2D1CreateFactory, ID2D1DCRenderTarget, ID2D1Factory,
    ID2D1PathGeometry, ID2D1SolidColorBrush, ID2D1StrokeStyle,
};
use windows::Win32::Graphics::DirectWrite::{
    DWRITE_FACTORY_TYPE_SHARED, DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL,
    DWRITE_FONT_WEIGHT, DWRITE_LINE_METRICS, DWRITE_TEXT_ALIGNMENT_CENTER,
    DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_TEXT_ALIGNMENT_TRAILING, DWRITE_TEXT_METRICS,
    DWRITE_TRIMMING, DWRITE_TRIMMING_GRANULARITY_CHARACTER, DWRITE_WORD_WRAPPING_NO_WRAP,
    DWRITE_WORD_WRAPPING_WRAP, DWriteCreateFactory, IDWriteFactory5, IDWriteFontCollection,
    IDWriteTextLayout,
};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Gdi::{
    BI_RGB, BITMAPINFO, BITMAPINFOHEADER, CreateCompatibleDC, CreateDIBSection, DIB_RGB_COLORS,
    DeleteDC, DeleteObject, GdiFlush, HBITMAP, HDC, HGDIOBJ, SelectObject,
};
use windows::core::{HSTRING, Interface, Result, w};
use windows_numerics::{Matrix3x2, Vector2};

const OUTFIT: &[u8] = include_bytes!("../../assets/Outfit.ttf");

pub type Cor = u32;

/// Cores do SPEC, em 0xRRGGBB.
pub mod cores {
    use super::Cor;
    pub const FUNDO: Cor = 0x111A30;
    pub const CARTAO: Cor = 0x1B2745;
    pub const TEXTO: Cor = 0xF1F5FF;
    pub const SECUNDARIO: Cor = 0xA8B6D6;
    pub const CARGA: Cor = 0x8FB8FF;
    pub const SOBRE_CARGA: Cor = 0x0C1326;
    pub const LINHA: Cor = 0x3F63A6;
    pub const VAZIO: Cor = 0x2C3B63;
    pub const BAIXO_FUNDO: Cor = 0x3A2530;
    pub const BAIXO_CARGA: Cor = 0xFF9A76;
    pub const BAIXO_TEXTO: Cor = 0xFFB79C;
    pub const BAIXO_VAZIO: Cor = 0x61404A;
    pub const BAIXO_LINHA: Cor = 0xB4532F;
    pub const CHAVE_DESLIGADA: Cor = 0xDCE5FA;
    pub const DESCONECTADO: Cor = 0x40507A;
    pub const DESCONECTADO_VAZIO: Cor = 0x1F2B4A;
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Area {
    pub x: f32,
    pub y: f32,
    pub largura: f32,
    pub altura: f32,
}

impl Area {
    pub fn nova(x: f32, y: f32, largura: f32, altura: f32) -> Self {
        Self {
            x,
            y,
            largura,
            altura,
        }
    }

    pub fn direita(self) -> f32 {
        self.x + self.largura
    }

    pub fn base(self) -> f32 {
        self.y + self.altura
    }

    pub fn contem(self, x: f32, y: f32) -> bool {
        (self.x..self.direita()).contains(&x) && (self.y..self.base()).contains(&y)
    }

    /// Reduz (ou aumenta, se negativo) a área igualmente em todos os lados.
    pub fn recuada(self, d: f32) -> Self {
        Self::nova(
            self.x + d,
            self.y + d,
            self.largura - 2.0 * d,
            self.altura - 2.0 * d,
        )
    }

    fn d2d(self) -> D2D_RECT_F {
        D2D_RECT_F {
            left: self.x,
            top: self.y,
            right: self.direita(),
            bottom: self.base(),
        }
    }

    fn arredondada(self, raio: f32) -> D2D1_ROUNDED_RECT {
        D2D1_ROUNDED_RECT {
            rect: self.d2d(),
            radiusX: raio,
            radiusY: raio,
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct Fonte {
    pub tamanho: f32,
    pub peso: i32,
}

impl Fonte {
    pub const fn nova(tamanho: f32, peso: i32) -> Self {
        Self { tamanho, peso }
    }

    /// Linha de base que centraliza o texto em `centro`, com as métricas da Outfit
    /// (1,0 acima e 0,26 abaixo da linha de base).
    pub fn base_centrada(self, centro: f32) -> f32 {
        centro + 0.37 * self.tamanho
    }

    pub fn altura_linha(self) -> f32 {
        1.26 * self.tamanho
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Alinhamento {
    Esquerda,
    Centro,
    Direita,
}

/// Fábricas e estilos criados uma vez por processo.
pub struct Recursos {
    pub(super) d2d: ID2D1Factory,
    escrita: IDWriteFactory5,
    outfit: Option<IDWriteFontCollection>,
    redondo: ID2D1StrokeStyle,
    tracejado: ID2D1StrokeStyle,
}

impl Recursos {
    pub fn novos() -> Result<Self> {
        unsafe {
            let d2d: ID2D1Factory = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
            let escrita: IDWriteFactory5 = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
            let redondo = d2d.CreateStrokeStyle(
                &D2D1_STROKE_STYLE_PROPERTIES {
                    startCap: D2D1_CAP_STYLE_ROUND,
                    endCap: D2D1_CAP_STYLE_ROUND,
                    dashCap: D2D1_CAP_STYLE_ROUND,
                    lineJoin: D2D1_LINE_JOIN_ROUND,
                    miterLimit: 10.0,
                    dashStyle: D2D1_DASH_STYLE_SOLID,
                    dashOffset: 0.0,
                },
                None,
            )?;
            // Com traço de 1,5 px: 3 px cheios e 2 px vazios, como na referência.
            let tracejado = d2d.CreateStrokeStyle(
                &D2D1_STROKE_STYLE_PROPERTIES {
                    startCap: D2D1_CAP_STYLE_FLAT,
                    endCap: D2D1_CAP_STYLE_FLAT,
                    dashCap: D2D1_CAP_STYLE_FLAT,
                    lineJoin: D2D1_LINE_JOIN_ROUND,
                    miterLimit: 10.0,
                    dashStyle: D2D1_DASH_STYLE_CUSTOM,
                    dashOffset: 0.0,
                },
                Some(&[2.0, 4.0 / 3.0]),
            )?;
            let outfit = carregar_outfit(&escrita).ok();
            Ok(Self {
                d2d,
                escrita,
                outfit,
                redondo,
                tracejado,
            })
        }
    }

    pub fn outfit_carregada(&self) -> bool {
        self.outfit.is_some()
    }

    fn layout(
        &self,
        texto: &str,
        fonte: Fonte,
        largura: f32,
        linhas: u32,
        alinhamento: Alinhamento,
    ) -> Result<IDWriteTextLayout> {
        let familia = if self.outfit.is_some() {
            w!("Outfit")
        } else {
            w!("Segoe UI")
        };
        unsafe {
            let formato = self.escrita.CreateTextFormat(
                familia,
                self.outfit.as_ref(),
                DWRITE_FONT_WEIGHT(fonte.peso),
                DWRITE_FONT_STYLE_NORMAL,
                DWRITE_FONT_STRETCH_NORMAL,
                fonte.tamanho,
                w!("pt-BR"),
            )?;
            formato.SetTextAlignment(match alinhamento {
                Alinhamento::Esquerda => DWRITE_TEXT_ALIGNMENT_LEADING,
                Alinhamento::Centro => DWRITE_TEXT_ALIGNMENT_CENTER,
                Alinhamento::Direita => DWRITE_TEXT_ALIGNMENT_TRAILING,
            })?;
            formato.SetWordWrapping(if linhas > 1 {
                DWRITE_WORD_WRAPPING_WRAP
            } else {
                DWRITE_WORD_WRAPPING_NO_WRAP
            })?;
            let reticencias = self.escrita.CreateEllipsisTrimmingSign(&formato)?;
            formato.SetTrimming(
                &DWRITE_TRIMMING {
                    granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER,
                    ..Default::default()
                },
                &reticencias,
            )?;
            let altura = fonte.altura_linha() * linhas as f32 + 1.0;
            self.escrita
                .CreateTextLayout(&HSTRING::from(texto), &formato, largura.max(0.0), altura)
        }
    }

    pub fn largura_texto(&self, texto: &str, fonte: Fonte) -> f32 {
        let medir = || unsafe {
            let layout = self.layout(texto, fonte, 10_000.0, 1, Alinhamento::Esquerda)?;
            let mut medidas = DWRITE_TEXT_METRICS::default();
            layout.GetMetrics(&mut medidas)?;
            Result::Ok(medidas.widthIncludingTrailingWhitespace)
        };
        medir().unwrap_or(0.0)
    }

    /// Desenha em um bitmap novo. `escala` é 1,0 a 100%; as medidas do desenho são em px a 100%.
    pub fn desenhar(
        &self,
        largura: i32,
        altura: i32,
        escala: f32,
        desenho: impl FnOnce(&Tela) -> Result<()>,
    ) -> Result<Superficie> {
        let superficie = Superficie::nova(largura, altura)?;
        unsafe {
            let alvo = self
                .d2d
                .CreateDCRenderTarget(&D2D1_RENDER_TARGET_PROPERTIES {
                    r#type: D2D1_RENDER_TARGET_TYPE_SOFTWARE,
                    pixelFormat: D2D1_PIXEL_FORMAT {
                        format: DXGI_FORMAT_B8G8R8A8_UNORM,
                        alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                    },
                    ..Default::default()
                })?;
            alvo.BindDC(
                superficie.dc,
                &RECT {
                    left: 0,
                    top: 0,
                    right: largura,
                    bottom: altura,
                },
            )?;
            alvo.SetDpi(96.0 * escala, 96.0 * escala);
            // ClearType não funciona sobre fundo transparente.
            alvo.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
            alvo.BeginDraw();
            alvo.Clear(None);
            let tela = Tela {
                recursos: self,
                alvo,
            };
            let resultado = desenho(&tela);
            tela.alvo.EndDraw(None, None)?;
            resultado?;
            let _ = GdiFlush();
        }
        Ok(superficie)
    }
}

fn carregar_outfit(escrita: &IDWriteFactory5) -> Result<IDWriteFontCollection> {
    unsafe {
        let carregador = escrita.CreateInMemoryFontFileLoader()?;
        escrita.RegisterFontFileLoader(&carregador)?;
        let arquivo = carregador.CreateInMemoryFontFileReference(
            escrita,
            OUTFIT.as_ptr() as *const c_void,
            OUTFIT.len() as u32,
            None,
        )?;
        let construtor = escrita.CreateFontSetBuilder()?;
        construtor.AddFontFile(&arquivo)?;
        let colecao = escrita.CreateFontCollectionFromFontSet(&construtor.CreateFontSet()?)?;
        let (mut indice, mut existe) = (0, false.into());
        colecao.FindFamilyName(w!("Outfit"), &mut indice, &mut existe)?;
        if !existe.as_bool() {
            return Err(E_FAIL.into());
        }
        colecao.cast()
    }
}

/// Bitmap de 32 bits (BGRA, alfa pré-multiplicado) ligado a um DC de memória.
pub struct Superficie {
    pub dc: HDC,
    bitmap: HBITMAP,
    anterior: HGDIOBJ,
    bits: *mut u8,
    pub largura: i32,
    pub altura: i32,
}

impl Superficie {
    fn nova(largura: i32, altura: i32) -> Result<Self> {
        unsafe {
            let dc = CreateCompatibleDC(None);
            let info = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: largura,
                    biHeight: -altura, // de cima para baixo
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB.0,
                    ..Default::default()
                },
                ..Default::default()
            };
            let mut bits: *mut c_void = std::ptr::null_mut();
            let bitmap = match CreateDIBSection(Some(dc), &info, DIB_RGB_COLORS, &mut bits, None, 0)
            {
                Ok(bitmap) => bitmap,
                Err(erro) => {
                    let _ = DeleteDC(dc);
                    return Err(erro);
                }
            };
            let anterior = SelectObject(dc, bitmap.into());
            Ok(Self {
                dc,
                bitmap,
                anterior,
                bits: bits as *mut u8,
                largura,
                altura,
            })
        }
    }

    pub fn pixels(&self) -> &[u8] {
        unsafe { std::slice::from_raw_parts(self.bits, (self.largura * self.altura * 4) as usize) }
    }
}

impl Drop for Superficie {
    fn drop(&mut self) {
        unsafe {
            SelectObject(self.dc, self.anterior);
            let _ = DeleteObject(self.bitmap.into());
            let _ = DeleteDC(self.dc);
        }
    }
}

/// Um desenho em andamento.
pub struct Tela<'a> {
    pub recursos: &'a Recursos,
    alvo: ID2D1DCRenderTarget,
}

impl Tela<'_> {
    fn pincel(&self, cor: Cor) -> Result<ID2D1SolidColorBrush> {
        let canal = |desvio: u32| ((cor >> desvio) & 0xFF) as f32 / 255.0;
        let cor = D2D1_COLOR_F {
            r: canal(16),
            g: canal(8),
            b: canal(0),
            a: 1.0,
        };
        unsafe { self.alvo.CreateSolidColorBrush(&cor, None) }
    }

    pub fn caixa(&self, area: Area, raio: f32, cor: Cor) -> Result<()> {
        let pincel = self.pincel(cor)?;
        unsafe {
            self.alvo
                .FillRoundedRectangle(&area.arredondada(raio), &pincel)
        };
        Ok(())
    }

    /// Contorno desenhado por dentro da área, como a borda do CSS.
    pub fn borda(
        &self,
        area: Area,
        raio: f32,
        espessura: f32,
        tracejada: bool,
        cor: Cor,
    ) -> Result<()> {
        let pincel = self.pincel(cor)?;
        let meio = espessura / 2.0;
        let estilo = tracejada.then_some(&self.recursos.tracejado);
        unsafe {
            self.alvo.DrawRoundedRectangle(
                &area.recuada(meio).arredondada(raio - meio),
                &pincel,
                espessura,
                estilo,
            )
        };
        Ok(())
    }

    pub fn linha(&self, de: (f32, f32), ate: (f32, f32), espessura: f32, cor: Cor) -> Result<()> {
        let pincel = self.pincel(cor)?;
        unsafe {
            self.alvo.DrawLine(
                Vector2 { X: de.0, Y: de.1 },
                Vector2 { X: ate.0, Y: ate.1 },
                &pincel,
                espessura,
                &self.recursos.redondo,
            )
        };
        Ok(())
    }

    /// Anel com o miolo pintado.
    pub fn anel(
        &self,
        centro: (f32, f32),
        raio: f32,
        espessura: f32,
        cor: Cor,
        miolo: Cor,
    ) -> Result<()> {
        let elipse = D2D1_ELLIPSE {
            point: Vector2 {
                X: centro.0,
                Y: centro.1,
            },
            radiusX: raio,
            radiusY: raio,
        };
        unsafe {
            self.alvo.FillEllipse(&elipse, &self.pincel(miolo)?);
            self.alvo
                .DrawEllipse(&elipse, &self.pincel(cor)?, espessura, None);
        }
        Ok(())
    }

    pub fn preencher(&self, forma: &ID2D1PathGeometry, cor: Cor) -> Result<()> {
        let pincel = self.pincel(cor)?;
        unsafe { self.alvo.FillGeometry(forma, &pincel, None) };
        Ok(())
    }

    pub fn tracar(&self, forma: &ID2D1PathGeometry, espessura: f32, cor: Cor) -> Result<()> {
        let pincel = self.pincel(cor)?;
        unsafe {
            self.alvo
                .DrawGeometry(forma, &pincel, espessura, &self.recursos.redondo)
        };
        Ok(())
    }

    /// Só o que cair dentro de `area` aparece.
    pub fn recortar(&self, area: Area, desenho: impl FnOnce() -> Result<()>) -> Result<()> {
        unsafe {
            self.alvo
                .PushAxisAlignedClip(&area.d2d(), D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
            let resultado = desenho();
            self.alvo.PopAxisAlignedClip();
            resultado
        }
    }

    /// Desenha com a origem em (`x`, `y`) e ampliado por `fator`.
    pub fn transformar(
        &self,
        x: f32,
        y: f32,
        fator: f32,
        desenho: impl FnOnce() -> Result<()>,
    ) -> Result<()> {
        unsafe {
            let mut antes = Matrix3x2::default();
            self.alvo.GetTransform(&mut antes);
            let local = Matrix3x2 {
                M11: fator,
                M12: 0.0,
                M21: 0.0,
                M22: fator,
                M31: x,
                M32: y,
            };
            self.alvo.SetTransform(&(local * antes));
            let resultado = desenho();
            self.alvo.SetTransform(&antes);
            resultado
        }
    }

    /// Texto em uma linha, cortado com reticências se passar de `largura`.
    #[allow(clippy::too_many_arguments)]
    pub fn texto(
        &self,
        texto: &str,
        x: f32,
        base: f32,
        largura: f32,
        fonte: Fonte,
        cor: Cor,
        alinhamento: Alinhamento,
    ) -> Result<()> {
        self.texto_em_linhas(texto, x, base, largura, 1, fonte, cor, alinhamento)
    }

    /// `base` é a linha de base da primeira linha.
    #[allow(clippy::too_many_arguments)]
    pub fn texto_em_linhas(
        &self,
        texto: &str,
        x: f32,
        base: f32,
        largura: f32,
        linhas: u32,
        fonte: Fonte,
        cor: Cor,
        alinhamento: Alinhamento,
    ) -> Result<()> {
        let layout = self
            .recursos
            .layout(texto, fonte, largura, linhas, alinhamento)?;
        let mut medidas = [DWRITE_LINE_METRICS::default(); 8];
        let mut total = 0;
        unsafe {
            layout.GetLineMetrics(Some(&mut medidas), &mut total)?;
            self.alvo.DrawTextLayout(
                Vector2 {
                    X: x,
                    Y: base - medidas[0].baseline,
                },
                &layout,
                &self.pincel(cor)?,
                D2D1_DRAW_TEXT_OPTIONS_CLIP,
            );
        }
        Ok(())
    }
}

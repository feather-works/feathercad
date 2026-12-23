//! Texto na imagem. Usa uma fonte do sistema (DejaVu, Liberation, Arial…) se achar; sem nenhuma, um
//! alfabeto de traços próprio (dígitos e pontuação), o bastante para as legendas de coordenadas.

use ab_glyph::{point, Font, FontVec, PxScale, ScaleFont};
use tiny_skia::Pixmap;

/// A Liberation primeiro: as letras têm a largura da Helvetica do PDF, então o que se sobrepõe lá se sobrepõe aqui.
const CAMINHOS: [&str; 8] = [
    "/usr/share/fonts/truetype/liberation/LiberationSans-Regular.ttf",
    "/usr/share/fonts/liberation/LiberationSans-Regular.ttf",
    "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
    "/usr/share/fonts/TTF/DejaVuSans.ttf",
    "/usr/share/fonts/dejavu/DejaVuSans.ttf",
    "/System/Library/Fonts/Supplemental/Arial.ttf",
    "/Library/Fonts/Arial.ttf",
    "C:\\Windows\\Fonts\\arial.ttf",
];

pub enum Fonte {
    Sistema(FontVec),
    Basica,
}

/// Procura uma fonte no sistema; sem nenhuma, cai no alfabeto de traços.
pub fn carregar() -> Fonte {
    for c in CAMINHOS {
        if let Ok(bytes) = std::fs::read(c) {
            if let Ok(f) = FontVec::try_from_vec(bytes) {
                return Fonte::Sistema(f);
            }
        }
    }
    Fonte::Basica
}

/// Onde o texto ancora: horizontal (0 esquerda, 1 centro, 2 direita) e vertical (0 linha de base, 1 embaixo, 2 meio, 3 topo).
#[derive(Clone, Copy)]
pub struct Ancora {
    pub h: u8,
    pub v: u8,
}

pub const ESQUERDA_BASE: Ancora = Ancora { h: 0, v: 0 };

/// Mistura um pixel (`rgb`, cobertura 0..1) no fundo opaco.
fn misturar(pix: &mut Pixmap, x: i64, y: i64, rgb: [u8; 3], cobertura: f32) {
    if x < 0 || y < 0 || x >= i64::from(pix.width()) || y >= i64::from(pix.height()) || cobertura <= 0.0 {
        return;
    }
    let i = ((y as u32 * pix.width() + x as u32) * 4) as usize;
    let dados = pix.data_mut();
    for k in 0..3 {
        let antes = f32::from(dados[i + k]);
        dados[i + k] = (antes + (f32::from(rgb[k]) - antes) * cobertura.min(1.0)).round() as u8;
    }
}

/// Quanto da altura da fonte é a maiúscula.
fn parte_da_maiuscula(fonte: &Fonte) -> f32 {
    match fonte {
        Fonte::Sistema(f) => f.outline(f.glyph_id('H')).map_or(0.62, |o| o.bounds.height().abs() / f.height_unscaled()),
        Fonte::Basica => 5.0 / 7.0,
    }
}

/// A altura de fonte (a de [`escrever`]) em que a maiúscula mede `maiuscula`, que é como o CAD mede texto.
pub fn altura_da_fonte(fonte: &Fonte, maiuscula: f32) -> f32 {
    maiuscula / parte_da_maiuscula(fonte)
}

/// Um bloco de pixels de um glifo já medido: origem relativa à âncora e cobertura.
struct Pintado {
    dx: f32,
    dy: f32,
    c: f32,
}

fn glifos_do_sistema(f: &FontVec, texto: &str, altura: f32, largura: f32) -> (Vec<Pintado>, f32) {
    let escala = PxScale { x: altura * largura, y: altura };
    let s = f.as_scaled(escala);
    let mut x = 0.0f32;
    let mut fora = Vec::new();
    for ch in texto.chars() {
        let id = s.glyph_id(ch);
        if let Some(o) = f.outline_glyph(id.with_scale_and_position(escala, point(x, 0.0))) {
            let b = o.px_bounds();
            o.draw(|gx, gy, c| fora.push(Pintado { dx: b.min.x + gx as f32, dy: b.min.y + gy as f32, c }));
        }
        x += s.h_advance(id);
    }
    (fora, x)
}

/// 3×5 pixels por caractere, cada linha em 3 bits.
fn bitmap(ch: char) -> [u8; 5] {
    match ch {
        '0' => [7, 5, 5, 5, 7],
        '1' => [2, 6, 2, 2, 7],
        '2' => [7, 1, 7, 4, 7],
        '3' => [7, 1, 7, 1, 7],
        '4' => [5, 5, 7, 1, 1],
        '5' => [7, 4, 7, 1, 7],
        '6' => [7, 4, 7, 5, 7],
        '7' => [7, 1, 1, 1, 1],
        '8' => [7, 5, 7, 5, 7],
        '9' => [7, 5, 7, 1, 7],
        '.' | ',' => [0, 0, 0, 0, 2],
        '-' => [0, 0, 7, 0, 0],
        '#' => [5, 7, 5, 7, 5],
        ':' => [0, 2, 0, 2, 0],
        'x' | 'X' => [5, 5, 2, 5, 5],
        'y' | 'Y' => [5, 5, 2, 2, 2],
        _ => [0, 0, 0, 0, 0],
    }
}

fn glifos_basicos(texto: &str, altura: f32) -> (Vec<Pintado>, f32) {
    let ampliacao = (altura / 7.0).round().max(1.0);
    let mut fora = Vec::new();
    let mut x = 0.0f32;
    for ch in texto.chars() {
        for (linha, bits) in bitmap(ch).iter().enumerate() {
            for col in 0..3 {
                if bits & (4 >> col) != 0 {
                    for py in 0..ampliacao as i32 {
                        for px in 0..ampliacao as i32 {
                            fora.push(Pintado { dx: x + col as f32 * ampliacao + px as f32, dy: (linha as f32 - 5.0) * ampliacao + py as f32, c: 1.0 });
                        }
                    }
                }
            }
        }
        x += 4.0 * ampliacao;
    }
    (fora, x)
}

/// Escreve `texto` com a âncora em (`x`, `y`) (pixels), `altura` de fonte em pixels e `giro` em radianos
/// (o eixo Y da imagem cresce para baixo). Com `halo`, um contorno branco ajuda a ler sobre o desenho.
#[allow(clippy::too_many_arguments)]
pub fn escrever(pix: &mut Pixmap, fonte: &Fonte, texto: &str, x: f32, y: f32, altura: f32, giro: f32, rgb: [u8; 3], ancora: Ancora, halo: bool) {
    escrever_com_largura(pix, fonte, texto, 1.0, x, y, altura, giro, rgb, ancora, halo);
}

/// Como [`escrever`], com a letra `fator` vezes a largura da fonte (o alfabeto de traços não muda de largura).
#[allow(clippy::too_many_arguments)]
pub fn escrever_com_largura(pix: &mut Pixmap, fonte: &Fonte, texto: &str, fator: f32, x: f32, y: f32, altura: f32, giro: f32, rgb: [u8; 3], ancora: Ancora, halo: bool) {
    let altura = altura.clamp(4.0, 640.0);
    let maiuscula = altura * parte_da_maiuscula(fonte);
    let (glifos, largura) = match fonte {
        Fonte::Sistema(f) => glifos_do_sistema(f, texto, altura, fator.clamp(0.05, 20.0)),
        Fonte::Basica => glifos_basicos(texto, altura),
    };
    let ox = -largura * f32::from(ancora.h) / 2.0;
    let oy = match ancora.v {
        1 => -maiuscula * 0.2,
        2 => maiuscula / 2.0,
        3 => maiuscula,
        _ => 0.0,
    };
    let (s, c) = giro.sin_cos();
    let mut pintar = |dx: f32, dy: f32, cobertura: f32, cor: [u8; 3]| {
        let (u, v) = (dx + ox, dy + oy);
        misturar(pix, (x + u * c - v * s).round() as i64, (y + u * s + v * c).round() as i64, cor, cobertura);
    };
    if halo {
        for g in &glifos {
            for (ax, ay) in [(-1.0, 0.0), (1.0, 0.0), (0.0, -1.0), (0.0, 1.0)] {
                pintar(g.dx + ax, g.dy + ay, g.c * 0.9, [255, 255, 255]);
            }
        }
    }
    for g in &glifos {
        pintar(g.dx, g.dy, g.c, rgb);
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn a_maiuscula_tem_a_altura_pedida_e_fica_onde_a_ancora_manda() {
        let fonte = carregar();
        if matches!(fonte, Fonte::Basica) {
            return; // sem fonte no sistema: o alfabeto de traços só tem tamanhos inteiros
        }
        // (âncora vertical, topo e base esperados com o ponto em y = 50 e altura 20)
        for (v, topo, base) in [(0, 30, 50), (2, 40, 60), (3, 50, 70)] {
            let mut pix = Pixmap::new(100, 100).unwrap();
            pix.fill(tiny_skia::Color::WHITE);
            escrever(&mut pix, &fonte, "H", 40.0, 50.0, altura_da_fonte(&fonte, 20.0), 0.0, [0, 0, 0], Ancora { h: 0, v }, false);
            let com_tinta: Vec<i32> = (0..100).filter(|y| (0..100).any(|x| pix.pixel(x, *y).unwrap().red() < 128)).map(|y| y as i32).collect();
            let (a, b) = (com_tinta[0], com_tinta[com_tinta.len() - 1] + 1);
            assert!((a - topo).abs() <= 1 && (b - base).abs() <= 1, "âncora {v}: {a}..{b}");
        }
    }
}

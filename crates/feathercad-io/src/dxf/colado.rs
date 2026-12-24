//! `OLE2FRAME`: o objeto colado de outro programa. O `310` traz o arquivo OLE inteiro; dele sai a figura que o programa de
//! origem deixou pronta para mostrar: um EMF que só desenha um PNG, com o recorte dele no registro `DrawImagePoints` do EMF+.
//! shortcut: planilha e texto colados (EMF com traços e letras) ficam com o aviso; desenhar o EMF se aparecerem.

use super::Objeto;
use feathercad_core::documento::Geometria;
use feathercad_core::geom::Ponto;

/// A imagem no lugar do objeto; `None` = não é uma figura só, ou não se reconhece.
pub(super) fn imagem(o: &Objeto<'_>) -> Option<Geometria> {
    let ponto = |x, y, z| Some(Ponto::novo3d(o.numero(x)?, o.numero(y)?, o.numero(z).unwrap_or(0.0)));
    let (cima, baixo) = (ponto(10, 20, 30)?, ponto(11, 21, 31)?);
    let (largura, altura) = (baixo.x - cima.x, cima.y - baixo.y);
    if largura <= 0.0 || altura <= 0.0 {
        return None;
    }
    let hex: String = o.tags.iter().filter(|(c, _)| *c == 310).map(|(_, v)| v.trim()).collect();
    let dados: Vec<u8> = hex.as_bytes().chunks(2).map(|p| std::str::from_utf8(p).ok().and_then(|p| u8::from_str_radix(p, 16).ok())).collect::<Option<_>>()?;
    let [x, y, w, h] = recorte(&dados)?;
    let png = achar(&dados, b"\x89PNG\r\n\x1a\n").find_map(|i| image::load_from_memory_with_format(&dados[i..], image::ImageFormat::Png).ok())?;
    let [x0, y0, x1, y1] = [x, y, x + w, y + h].map(f32::round);
    if x0 < 0.0 || y0 < 0.0 || x1 > png.width() as f32 || y1 > png.height() as f32 || x1 - x0 < 1.0 || y1 - y0 < 1.0 {
        return None;
    }
    let figura = png.crop_imm(x0 as u32, y0 as u32, (x1 - x0) as u32, (y1 - y0) as u32);
    Some(Geometria::Imagem { origem: Ponto::novo3d(cima.x, baixo.y, cima.z), u: Ponto::novo(largura, 0.0), v: Ponto::novo(0.0, altura), arquivo: crate::figura::embutir(&figura, Some(&dados))? })
}

/// Os dados do objeto no lugar novo: os quatro cantos dele (de cima à esquerda, no sentido do relógio) vêm logo no começo.
/// `None` = não é o objeto do AutoCAD, com o arquivo OLE depois do cabeçalho de 128 bytes.
pub(super) fn no_lugar(mut dados: Vec<u8>, cima: Ponto, baixo: Ponto) -> Option<Vec<u8>> {
    if !dados.starts_with(&[0x80, 0x55]) || !dados.get(128..)?.starts_with(b"\xD0\xCF\x11\xE0") {
        return None;
    }
    let cantos = [cima, Ponto { x: baixo.x, ..cima }, baixo, Ponto { x: cima.x, ..baixo }];
    let numeros = cantos.iter().flat_map(|p| [p.x, p.y, p.z]).flat_map(f64::to_le_bytes);
    dados[2..98].iter_mut().zip(numeros).for_each(|(d, n)| *d = n);
    Some(dados)
}

fn achar<'a>(b: &'a [u8], marca: &'a [u8]) -> impl Iterator<Item = usize> + 'a {
    b.windows(marca.len()).enumerate().filter(move |(_, j)| *j == marca).map(|(i, _)| i)
}

/// O pedaço do PNG que aparece (x, y, largura, altura, em pontos), só se um único desenho de imagem cobre o EMF todo.
fn recorte(b: &[u8]) -> Option<[f32; 4]> {
    let f = |i: usize| b.get(i..i + 4).map(|p| f32::from_le_bytes([p[0], p[1], p[2], p[3]]));
    let n = |i: usize| b.get(i..i + 4).map(|p| i32::from_le_bytes([p[0], p[1], p[2], p[3]]));
    // O cabeçalho do EMF: o tipo 1, os limites em pontos (8) e a assinatura (40).
    let cabeca = achar(b, b" EMF").filter_map(|i| i.checked_sub(40)).find(|i| n(*i) == Some(1))?;
    let (largura, altura) = ((n(cabeca + 16)? as f32 - n(cabeca + 8)? as f32), (n(cabeca + 20)? as f32 - n(cabeca + 12)? as f32));
    // Tipo 0x401B, tamanho 64 e dados 52; a origem em pontos (unidade 2) e três cantos do destino.
    let mut desenhos = achar(b, b"\x1b\x40").filter(|i| n(i + 4) == Some(64) && n(i + 8) == Some(52) && n(i + 16) == Some(2) && n(i + 36) == Some(3));
    let (Some(i), None) = (desenhos.next(), desenhos.next()) else { return None };
    let (dx, dy) = (f(i + 48)? - f(i + 40)?, f(i + 60)? - f(i + 44)?);
    (dx >= largura * 0.95 && dy >= altura * 0.95).then_some([f(i + 20)?, f(i + 24)?, f(i + 28)?, f(i + 32)?])
}

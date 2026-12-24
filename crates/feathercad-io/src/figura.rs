//! Os bytes de uma `Geometria::Imagem`: de um arquivo em disco ou, na figura colada, de dentro do próprio desenho
//! (o campo `arquivo` é um `data:image/png;base64,…`).

use std::io::{Read as _, Write as _};

use base64::{prelude::BASE64_STANDARD, Engine as _};

const EMBUTIDA: &str = "data:image/png;base64,";

pub fn embutida(arquivo: &str) -> bool {
    arquivo.starts_with(EMBUTIDA)
}

pub fn bytes(arquivo: &str) -> Option<Vec<u8>> {
    match arquivo.strip_prefix(EMBUTIDA) {
        Some(b) => BASE64_STANDARD.decode(b).ok(),
        None => std::fs::read(arquivo).ok(),
    }
}

/// Fecha um PNG que leva o objeto de origem depois do fim (os leitores de PNG param antes): o objeto comprimido, o tamanho
/// dele em 4 bytes e esta marca.
const COM_ORIGEM: &[u8] = b"FCADOLE2";
/// Teto do objeto descomprimido (proteção contra arquivo feito para encher a memória).
const ORIGEM_MAXIMA: u64 = 16 * 1024 * 1024;

/// A figura como PNG embutido, com o objeto de `origem` (o OLE), que o DXF precisa para guardá-la. Se os dois não cabem,
/// vai só a figura.
/// shortcut: até 64 KB de texto, o que o quadro leva por imagem (`u16`); guardar a figura à parte se aparecer maior.
pub fn embutir(figura: &image::DynamicImage, origem: Option<&[u8]>) -> Option<String> {
    let mut png = std::io::Cursor::new(Vec::new());
    figura.write_to(&mut png, image::ImageFormat::Png).ok()?;
    let png = png.into_inner();
    let texto = |b: &[u8]| Some(format!("{EMBUTIDA}{}", BASE64_STANDARD.encode(b))).filter(|t| t.len() <= usize::from(u16::MAX));
    let completa = origem.and_then(|o| {
        let mut z = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::best());
        z.write_all(o).ok()?;
        let z = z.finish().ok()?;
        texto(&[&png, &z[..], &u32::try_from(z.len()).ok()?.to_le_bytes(), COM_ORIGEM].concat())
    });
    completa.or_else(|| texto(&png))
}

/// O objeto de origem de uma figura embutida.
pub fn origem(arquivo: &str) -> Option<Vec<u8>> {
    let b = BASE64_STANDARD.decode(arquivo.strip_prefix(EMBUTIDA)?).ok()?;
    let (resto, tamanho) = b.strip_suffix(COM_ORIGEM)?.split_last_chunk::<4>()?;
    let inicio = resto.len().checked_sub(u32::from_le_bytes(*tamanho) as usize)?;
    let mut o = Vec::new();
    flate2::read::ZlibDecoder::new(&resto[inicio..]).take(ORIGEM_MAXIMA).read_to_end(&mut o).ok()?;
    Some(o)
}

/// Dá para mostrar? Lê só o cabeçalho.
pub fn legivel(arquivo: &str) -> bool {
    let tamanho = |b| image::ImageReader::new(std::io::Cursor::new(b)).with_guessed_format().ok()?.into_dimensions().ok();
    bytes(arquivo).and_then(tamanho).is_some()
}

/// Largura, altura e os pontos em RGBA de 8 bits.
pub fn pontos(arquivo: &str) -> Option<(u32, u32, Vec<u8>)> {
    let i = image::load_from_memory(&bytes(arquivo)?).ok()?.into_rgba8();
    Some((i.width(), i.height(), i.into_raw()))
}

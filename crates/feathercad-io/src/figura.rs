//! Os bytes de uma `Geometria::Imagem`: de um arquivo em disco ou, na figura colada, de dentro do próprio desenho
//! (o campo `arquivo` é um `data:image/png;base64,…`).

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

/// A figura como PNG embutido.
/// shortcut: até 64 KB de texto, o que o quadro leva por imagem (`u16`); guardar a figura à parte se aparecer maior.
pub fn embutir(figura: &image::DynamicImage) -> Option<String> {
    let mut png = std::io::Cursor::new(Vec::new());
    figura.write_to(&mut png, image::ImageFormat::Png).ok()?;
    let texto = format!("{EMBUTIDA}{}", BASE64_STANDARD.encode(png.into_inner()));
    (texto.len() <= usize::from(u16::MAX)).then_some(texto)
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

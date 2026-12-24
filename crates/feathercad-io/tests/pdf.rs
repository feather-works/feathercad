//! Exportar para PDF: uma página por folha, texto com acento, estrutura válida.

use feathercad_core::documento::{AlinhaH, AlinhaV, Documento, Geometria, Mudanca, NovaEntidade, Propriedades, Unidade};
use feathercad_core::geom::{Ponto, Vertice};
use feathercad_io::pdf::{exportar_folhas as exportar_cru, folhas, Opcoes, Orientacao, Papel};

fn retangulo(x: f64, y: f64, w: f64, h: f64) -> Geometria {
    let v = |x, y| Vertice { p: Ponto::novo(x, y), bulge: 0.0 };
    Geometria::Polilinha { vertices: vec![v(x, y), v(x + w, y), v(x + w, y + h), v(x, y + h)], fechada: true }
}

/// Um documento com `n` folhas de 100 x 50, lado a lado, cada uma com moldura interna, uma linha e um texto.
fn com_folhas(n: usize) -> Documento {
    let mut doc = Documento::default().com_unidade(Some(Unidade::Milimetro));
    doc.nova_camada("FOLHA", None).unwrap();
    let folha = doc.camadas().len() - 1;
    doc.definir_camada_atual(folha).unwrap();
    for i in 0..n {
        let x = i as f64 * 150.0;
        doc.adicionar_geometria(retangulo(x, 0.0, 100.0, 50.0));
        doc.adicionar_geometria(retangulo(x + 5.0, 5.0, 90.0, 40.0));
        doc.adicionar_geometria(Geometria::Linha { a: Ponto::novo(x + 10.0, 10.0), b: Ponto::novo(x + 90.0, 40.0) });
        doc.adicionar_geometria(Geometria::Texto { ponto: Ponto::novo(x + 10.0, 25.0), altura: 5.0, rotacao: 0.0, conteudo: "Instalação Ø25 (a\\b)".into(), h: AlinhaH::Esquerda, v: AlinhaV::Base });
    }
    doc
}

fn exportar_folhas_escolhidas(doc: &Documento, indices: Option<&[usize]>, op: &Opcoes) -> Result<Vec<u8>, String> {
    feathercad_io::pdf::exportar_folhas_escolhidas(doc, indices, op).map(|pdf| descomprimir(&pdf))
}

fn exportar_folhas(doc: &Documento, op: &Opcoes) -> Result<Vec<u8>, String> {
    exportar_folhas_escolhidas(doc, None, op)
}

/// O PDF com as páginas descomprimidas, para procurar texto nelas (as posições da tabela deixam de valer).
fn descomprimir(pdf: &[u8]) -> Vec<u8> {
    const MARCA: &[u8] = b" /Filter /FlateDecode >>\nstream\n";
    let (mut saida, mut resto) = (Vec::new(), pdf);
    while let Some(i) = resto.windows(MARCA.len()).position(|w| w == MARCA) {
        let inicio = resto[..i].iter().rposition(|b| *b == b' ').unwrap() + 1;
        let n: usize = std::str::from_utf8(&resto[inicio..i]).unwrap().parse().unwrap();
        let dados = &resto[i + MARCA.len()..][..n];
        saida.extend_from_slice(&resto[..i + MARCA.len()]);
        std::io::Read::read_to_end(&mut flate2::read::ZlibDecoder::new(dados), &mut saida).unwrap();
        resto = &resto[i + MARCA.len() + n..];
        assert!(resto.starts_with(b"\nendstream"), "o /Length bate com o fluxo");
    }
    saida.extend_from_slice(resto);
    saida
}

fn contem(bytes: &[u8], trecho: &[u8]) -> bool {
    bytes.windows(trecho.len()).any(|w| w == trecho)
}

#[test]
fn uma_pagina_por_folha_da_esquerda_para_a_direita() {
    let doc = com_folhas(3);
    let f = folhas(&doc);
    assert_eq!(f.len(), 3, "a moldura de dentro não conta como folha");
    assert!(f.windows(2).all(|p| p[0].0.x < p[1].0.x));
    let pdf = exportar_folhas(&doc, &Opcoes::default()).unwrap();
    assert!(pdf.starts_with(b"%PDF-1.5"));
    assert!(pdf.ends_with(b"%%EOF\n"));
    assert!(contem(&pdf, b"/Count 3"));
    // A3 deitado (folha mais larga que alta): 1190,551 x 841,89 pt.
    assert!(contem(&pdf, b"/MediaBox [0 0 1190.551 841.89]") || contem(&pdf, b"/MediaBox [0 0 1190.551 841.89"), "{}", String::from_utf8_lossy(&pdf[..600.min(pdf.len())]));
}

#[test]
fn texto_com_acento_vai_em_winansi_e_parenteses_sao_escapados() {
    let pdf = exportar_folhas(&com_folhas(1), &Opcoes { papel: Papel::A4, ..Opcoes::default() }).unwrap();
    assert!(contem(&pdf, b"Instala\xE7\xE3o \xD825 \\(a\\\\b\\)"), "ç, ã e Ø saem como um byte só; ( ) e \\ com barra");
    assert!(contem(&pdf, b"/MediaBox [0 0 841.89 595.276]"), "A4 deitado");
}

#[test]
fn reticencias_e_aspas_tem_byte_proprio() {
    let mut doc = com_folhas(1);
    doc.adicionar_geometria(Geometria::Texto { ponto: Ponto::novo(10.0, 40.0), altura: 3.0, rotacao: 0.0, conteudo: "R. das Ferra… “x”".into(), h: AlinhaH::Esquerda, v: AlinhaV::Base });
    let pdf = exportar_folhas(&doc, &Opcoes::default()).unwrap();
    assert!(contem(&pdf, b"Ferra\x85 \x93x\x94"));
}

#[test]
fn a_tabela_de_referencias_aponta_para_os_objetos() {
    let pdf = exportar_cru(&com_folhas(2), &Opcoes::default()).unwrap();
    let texto = String::from_utf8_lossy(&pdf).into_owned();
    let inicio: usize = texto.rsplit("startxref\n").next().unwrap().lines().next().unwrap().parse().unwrap();
    assert!(pdf[inicio..].starts_with(b"xref"));
    let tabela = &texto[texto.find("xref\n").unwrap()..];
    let linhas: Vec<&str> = tabela.lines().skip(3).take_while(|l| l.ends_with(" n ")).collect();
    assert_eq!(linhas.len(), 4 + 2 * 2 + 1, "catálogo, páginas, duas fontes (Helvetica e Symbol), (página + conteúdo) por folha e a camada FOLHA");
    for (i, l) in linhas.iter().enumerate() {
        let onde: usize = l[..10].parse().unwrap();
        assert!(pdf[onde..].starts_with(format!("{} 0 obj", i + 1).as_bytes()), "objeto {} fora do lugar", i + 1);
    }
}

#[test]
fn sem_folhas_sai_o_desenho_inteiro_e_vazio_e_erro() {
    let mut doc = Documento::default().com_unidade(Some(Unidade::Centimetro));
    assert!(exportar_folhas(&doc, &Opcoes::default()).is_err());
    doc.adicionar_geometria(Geometria::Linha { a: Ponto::novo(0.0, 0.0), b: Ponto::novo(400.0, 100.0) });
    assert_eq!(folhas(&doc).len(), 1);
    let pdf = exportar_folhas(&doc, &Opcoes::default()).unwrap();
    assert!(contem(&pdf, b"/Count 1"));
}

#[test]
fn a_orientacao_forca_em_pe_ou_deitado() {
    let doc = com_folhas(1); // folha mais larga que alta: automática seria deitado
    let vertical = exportar_folhas(&doc, &Opcoes { papel: Papel::A4, orientacao: Orientacao::Vertical, ..Opcoes::default() }).unwrap();
    assert!(contem(&vertical, b"/MediaBox [0 0 595.276 841.89]"), "A4 em pé");
    let horizontal = exportar_folhas(&doc, &Opcoes { papel: Papel::A4, orientacao: Orientacao::Horizontal, ..Opcoes::default() }).unwrap();
    assert!(contem(&horizontal, b"/MediaBox [0 0 841.89 595.276]"), "A4 deitado");
}

#[test]
fn so_as_folhas_escolhidas_saem_na_ordem_pedida() {
    let doc = com_folhas(4);
    let pdf = exportar_folhas_escolhidas(&doc, Some(&[2, 0]), &Opcoes::default()).unwrap();
    assert!(contem(&pdf, b"/Count 2"));
    assert!(exportar_folhas_escolhidas(&doc, Some(&[9]), &Opcoes::default()).is_err(), "folha que não existe");
    assert!(exportar_folhas_escolhidas(&doc, Some(&[]), &Opcoes::default()).is_err(), "nenhuma folha");
    assert!(contem(&exportar_folhas_escolhidas(&doc, None, &Opcoes::default()).unwrap(), b"/Count 4"), "sem escolha, todas");
}

#[test]
fn letras_gregas_saem_na_fonte_symbol_e_nao_como_interrogacao() {
    let mut doc = com_folhas(1);
    doc.adicionar_geometria(Geometria::Texto { ponto: Ponto::novo(10.0, 30.0), altura: 3.0, rotacao: 0.0, conteudo: "\u{0394} = 60\u{00b0}, \u{03b8}s \u{2192} R".into(), h: AlinhaH::Esquerda, v: AlinhaV::Base });
    let pdf = exportar_folhas(&doc, &Opcoes::default()).unwrap();
    assert!(contem(&pdf, b"/BaseFont /Symbol"));
    assert!(contem(&pdf, b"/F2 ") && contem(&pdf, b"(D) Tj"), "o delta vai na fonte Symbol");
    assert!(contem(&pdf, b"(q) Tj") && contem(&pdf, b"(\xAE) Tj"), "theta e a seta também");
    assert!(contem(&pdf, b" = 60\xB0, ") && !contem(&pdf, b"(? = 60"), "o resto segue em Helvetica, com o grau");
}

#[test]
fn no_papel_cinza_claro_vira_preto_e_amarelo_escurece_sem_perder_o_tom() {
    let mut doc = Documento::default().com_unidade(Some(Unidade::Centimetro));
    let linha = |y: f64, cor: u32| Mudanca::Novo(NovaEntidade { camada: 0, cor: Some(cor), geometria: Geometria::Linha { a: Ponto::novo(0.0, y), b: Ponto::novo(100.0, y) }, props: Propriedades::default(), espaco: feathercad_core::documento::Espaco::Modelo });
    doc.aplicar_mudancas(vec![linha(0.0, 0xC8C8C8), linha(10.0, 0xFFD84A)]);
    let papel = String::from_utf8_lossy(&exportar_folhas(&doc, &Opcoes::default()).unwrap()).into_owned();
    assert!(papel.contains("0 0 0 RG"), "cinza claro impresso em preto");
    assert!(!papel.contains("1 0.847 0.29 RG"), "o amarelo da tela não vai igual para o papel");
    let escuro = papel.lines().find(|l| l.ends_with(" RG 0 w") && !l.starts_with("0 0 0")).expect("traço colorido");
    let v: Vec<f64> = escuro.split_whitespace().take(3).map(|x| x.parse().unwrap()).collect();
    assert!(v[0] > v[2] * 2.0 && 0.3 * v[0] + 0.6 * v[1] + 0.1 * v[2] < 0.5, "continua amarelo (vermelho e verde altos, azul baixo) e mais escuro: {v:?}");
    let tela = String::from_utf8_lossy(&exportar_folhas(&doc, &Opcoes { modo_papel: false, ..Opcoes::default() }).unwrap()).into_owned();
    assert!(tela.contains("0.784 0.784 0.784 RG"), "com as cores da tela nada muda");
}

#[test]
fn a_linha_fina_e_fio_de_cabelo_para_o_zoom_nao_engrossar() {
    let pdf = exportar_folhas(&com_folhas(1), &Opcoes::default()).unwrap();
    assert!(contem(&pdf, b" RG 0 w"), "1 px de espessura = `0 w`: 1 pixel da tela em qualquer zoom");
}

#[test]
fn circulo_pequeno_sai_redondo_e_nao_como_octogono() {
    let mut doc = Documento::default().com_unidade(Some(Unidade::Centimetro));
    doc.adicionar_geometria(Geometria::Circulo { centro: Ponto::novo(50.0, 50.0), raio: 2.0 });
    doc.adicionar_geometria(Geometria::Linha { a: Ponto::novo(0.0, 0.0), b: Ponto::novo(400.0, 400.0) });
    let pdf = String::from_utf8_lossy(&exportar_folhas(&doc, &Opcoes::default()).unwrap()).into_owned();
    let cordas = pdf.lines().filter(|l| l.ends_with(" l") && l.contains(" m ")).count();
    assert!(cordas >= 20, "o círculo (6 pt de raio) tem que ter pelo menos 20 cordas (antes eram 8, um octógono), tem {cordas}");
}

#[test]
fn miniatura_e_svg_com_tracos_e_desenho_vazio_nao_tem() {
    let svg = feathercad_io::pdf::miniatura_svg(&com_folhas(1), 320.0, 200.0).expect("miniatura");
    assert!(svg.starts_with("<svg") && svg.ends_with("</svg>") && svg.contains("<path"), "{svg}");
    assert!(feathercad_io::pdf::miniatura_svg(&Documento::default(), 320.0, 200.0).is_none());
}

#[test]
fn papeis_acima_do_a0_cabem_no_limite_do_pdf() {
    use feathercad_io::pdf::Papel;
    for nome in ["2A0", "4A0", "8A0", "16A0"] {
        let p = Papel::de_nome(nome).expect(nome);
        assert!(p.altura_mm.max(p.largura_mm) / 25.4 * 72.0 <= 14400.0, "{nome} passa dos 200 pol. do PDF");
    }
    let pdf = exportar_folhas(&com_folhas(1), &Opcoes { papel: Papel::A4A0, ..Opcoes::default() }).unwrap();
    assert!(contem(&pdf, b"MediaBox [0 0 6740.7"), "4A0 deitado = 2378 x 1682 mm (6741 x 4768 pt)");
}

#[test]
fn folha_inserida_pelo_motor_vira_uma_pagina_do_papel_certo() {
    use feathercad_core::folha::Campos;
    use feathercad_io::pdf::Papel;
    let mut doc = Documento::default().com_unidade(Some(Unidade::Metro));
    doc.adicionar_linha(Ponto::novo(0.0, 0.0), Ponto::novo(300.0, 100.0));
    doc.folha_inserir("A1", Some(500.0), &Campos::default()).unwrap();
    doc.folha_inserir("A1", Some(1000.0), &Campos::default()).unwrap();
    let pdf = exportar_folhas(&doc, &Opcoes { papel: Papel::A1, ..Opcoes::default() }).unwrap();
    let texto = String::from_utf8_lossy(&pdf);
    assert_eq!(texto.matches("/Type /Page ").count(), 2, "uma página por folha inserida");
    assert!(contem(&pdf, b"MediaBox [0 0 2383.937 1683.78]"), "A1 deitada");
}

#[test]
fn folhas_inseridas_saem_na_ordem_do_numero_do_carimbo_e_nao_da_posicao() {
    use feathercad_core::folha::Campos;
    let mut doc = Documento::default().com_unidade(Some(Unidade::Metro));
    doc.adicionar_linha(Ponto::novo(0.0, 0.0), Ponto::novo(300.0, 100.0));
    // A primeira criada (à esquerda) é a folha 02; a segunda (à direita) é a 01.
    doc.folha_inserir("A1", Some(1000.0), &Campos { folha: "02/02".into(), ..Campos::default() }).unwrap();
    doc.folha_inserir("A1", Some(1000.0), &Campos { folha: "01/02".into(), ..Campos::default() }).unwrap();
    let info = doc.folhas_inseridas();
    assert!(info[0].min.x < info[1].min.x, "a segunda vai à direita");
    let f = folhas(&doc);
    assert_eq!(f.len(), 2);
    assert_eq!(f[0].0.x, info[1].min.x, "a 01 sai primeiro, mesmo estando à direita");
    assert_eq!(f[1].0.x, info[0].min.x);
}

#[test]
fn folhas_inseridas_sem_numero_saem_na_ordem_de_criacao() {
    use feathercad_core::folha::Campos;
    let mut doc = Documento::default().com_unidade(Some(Unidade::Metro));
    doc.adicionar_linha(Ponto::novo(0.0, 0.0), Ponto::novo(300.0, 100.0));
    for _ in 0..3 {
        doc.folha_inserir("A3", Some(1000.0), &Campos::default()).unwrap();
    }
    let info = doc.folhas_inseridas();
    let f = folhas(&doc);
    assert_eq!(f.iter().map(|c| c.0.x).collect::<Vec<_>>(), info.iter().map(|i| i.min.x).collect::<Vec<_>>());
}

#[test]
fn papel_auto_usa_o_papel_de_cada_folha_inserida() {
    use feathercad_core::folha::Campos;
    use feathercad_io::pdf::Papel;
    let mut doc = Documento::default().com_unidade(Some(Unidade::Metro));
    doc.adicionar_linha(Ponto::novo(0.0, 0.0), Ponto::novo(300.0, 100.0));
    doc.folha_inserir("A0", Some(1000.0), &Campos::default()).unwrap();
    doc.folha_inserir("A1", Some(1000.0), &Campos::default()).unwrap();
    let pdf = exportar_folhas(&doc, &Opcoes { papel: Papel::AUTO, ..Opcoes::default() }).unwrap();
    assert!(contem(&pdf, b"MediaBox [0 0 3370.394 2380.516]"), "A0 deitada (o tamanho da própria folha)");
    assert!(contem(&pdf, b"MediaBox [0 0 2383.937 1683.78]"), "A1 deitada, na mesma PDF");
}

#[test]
fn papel_folha_vale_a_unidade_do_desenho() {
    // A1 1:50 num desenho em metros: a página é a A1, não 42 x 30 mm.
    let mut doc = Documento::default().com_unidade(Some(Unidade::Metro));
    doc.adicionar_linha(Ponto::novo(0.0, 0.0), Ponto::novo(10.0, 8.0));
    doc.folha_inserir("A1", Some(50.0), &feathercad_core::folha::Campos::default()).unwrap();
    let opcoes = Opcoes { papel: Papel::de_nome("FOLHA").unwrap(), ..Opcoes::default() };
    assert!(contem(&exportar_folhas(&doc, &opcoes).unwrap(), b"MediaBox [0 0 2383.937 1683.78]"));
    // Moldura solta de 0,42 x 0,297 m = A3; em milímetros, 420 x 297 também.
    for (u, w, h) in [(Unidade::Metro, 0.42, 0.297), (Unidade::Milimetro, 420.0, 297.0), (Unidade::Polegada, 420.0 / 25.4, 297.0 / 25.4), (Unidade::Pe, 420.0 / 304.8, 297.0 / 304.8)] {
        let mut doc = Documento::default().com_unidade(Some(u));
        let folha = doc.nova_camada("FOLHA", None).unwrap();
        doc.definir_camada_atual(folha).unwrap();
        doc.adicionar_geometria(retangulo(0.0, 0.0, w, h));
        let pdf = exportar_folhas(&doc, &opcoes).unwrap();
        assert!(contem(&pdf, b"MediaBox [0 0 1190.551 841.89]"), "{u:?}");
    }
}

#[test]
fn camadas_viram_camadas_do_pdf_e_a_sem_plotar_azul_vivo_desligada() {
    let mut doc = com_folhas(1);
    let fios = doc.nova_camada("Fiação", None).unwrap();
    doc.definir_camada_atual(fios).unwrap();
    doc.adicionar_geometria(Geometria::Linha { a: Ponto::novo(20.0, 20.0), b: Ponto::novo(80.0, 20.0) });
    let rascunho = doc.nova_camada("Rascunho", None).unwrap();
    doc.definir_camada_atual(rascunho).unwrap();
    doc.adicionar_geometria(Geometria::Linha { a: Ponto::novo(20.0, 30.0), b: Ponto::novo(80.0, 30.0) });
    doc.definir_propriedade_de_camadas(&[rascunho], feathercad_core::camadas::Propriedade::Plotar(false)).unwrap();
    let pdf = exportar_folhas(&doc, &Opcoes::default()).unwrap();
    assert!(contem(&pdf, b"/OCProperties"));
    assert!(contem(&pdf, format!("/OC /L{fios} BDC").as_bytes()));
    // "Fiação" em UTF-16BE: F i a ç ã o
    assert!(contem(&pdf, b"/Name <FEFF00460069006100E700E3006F>"));
    assert!(contem(&pdf, format!("/OC /L{rascunho} BDC").as_bytes()), "camada sem Plotar entra no PDF...");
    assert!(!contem(&pdf, b"/OFF []"), "...mas começa desligada");
}

#[test]
fn a_folha_automatica_cobre_blocos_e_textos_inteiros() {
    use feathercad_core::documento::{AlinhaH, AlinhaV, Bloco, Camada, NovaEntidade};
    let nova = |camada, geometria| NovaEntidade { camada, cor: None, geometria, props: Default::default(), espaco: Default::default() };
    let ins = |bloco, x: f64| Geometria::Insercao { bloco, ponto: Ponto::novo(x, 0.0), escala_x: 2.0, escala_y: 2.0, rotacao: 90.0 };
    let texto = |h, rotacao| Geometria::Texto { ponto: Ponto::novo(0.0, 0.0), altura: 10.0, rotacao, conteudo: "Planta baixa do térreo".into(), h, v: AlinhaV::Base };
    let folha = |camadas: Vec<Camada>, blocos: Vec<Bloco>, pecas| {
        let d = Documento::de_partes_com_blocos(camadas, 0, blocos, pecas);
        folhas(&d)[0]
    };
    let zero = || vec![Camada::nova("0", 0xFF_FF_FF)];
    // Um círculo de raio 100 dentro de um bloco dentro de outro (escala 2 em cada): a folha vai até 400.
    let blocos = vec![
        Bloco { nome: "A".into(), base: Ponto::novo(0.0, 0.0), entidades: vec![nova(0, Geometria::Circulo { centro: Ponto::novo(0.0, 0.0), raio: 100.0 })] },
        Bloco { nome: "B".into(), base: Ponto::novo(0.0, 0.0), entidades: vec![nova(0, ins(0, 0.0)), nova(0, texto(AlinhaH::Direita, 0.0))] },
    ];
    let (min, max) = folha(zero(), blocos, vec![nova(0, ins(1, 0.0))]);
    assert!(min.x <= -400.0 && min.y <= -400.0 && max.x >= 400.0 && max.y >= 400.0, "{min:?} {max:?}");
    assert!(max.x < 440.0, "sem exagero: {max:?}");
    // Texto à direita e girado: ocupa para trás e para cima.
    let (min, max) = folha(zero(), Vec::new(), vec![nova(0, texto(AlinhaH::Direita, 0.0))]);
    assert!(min.x < -100.0 && max.x < 10.0, "{min:?} {max:?}");
    let (_, max) = folha(zero(), Vec::new(), vec![nova(0, texto(AlinhaH::Esquerda, 90.0))]);
    assert!(max.y > 100.0 && max.x < 10.0, "{max:?}");
    // O que está em camada desligada não estica a folha.
    let camadas = vec![Camada::nova("0", 0xFF_FF_FF), Camada { ligada: false, ..Camada::nova("X", 0xFF_FF_FF) }];
    let longe = Geometria::Circulo { centro: Ponto::novo(9000.0, 0.0), raio: 1.0 };
    let (_, max) = folha(camadas, Vec::new(), vec![nova(0, Geometria::Circulo { centro: Ponto::novo(0.0, 0.0), raio: 1.0 }), nova(1, longe)]);
    assert!(max.x < 2.0, "{max:?}");
}

#[test]
fn conta_as_imagens_e_os_textos_que_o_pdf_nao_mostra() {
    use feathercad_core::documento::{AlinhaH, AlinhaV, Bloco, Camada, NovaEntidade};
    let nova = |geometria| NovaEntidade { camada: 0, cor: None, geometria, props: Default::default(), espaco: Default::default() };
    let texto = |s: &str| nova(Geometria::Texto { ponto: Ponto::novo(0.0, 0.0), altura: 1.0, rotacao: 0.0, conteudo: s.into(), h: AlinhaH::Esquerda, v: AlinhaV::Base });
    let imagem = nova(Geometria::Imagem { origem: Ponto::novo(0.0, 0.0), u: Ponto::novo(1.0, 0.0), v: Ponto::novo(0.0, 1.0), arquivo: "a.png".into() });
    let ins = || nova(Geometria::Insercao { bloco: 0, ponto: Ponto::novo(5.0, 0.0), escala_x: 1.0, escala_y: 1.0, rotacao: 0.0 });
    let doc = |blocos, pecas| Documento::de_partes_com_blocos(vec![Camada::nova("0", 0xFF_FF_FF)], 0, blocos, pecas);
    assert_eq!(feathercad_io::pdf::perdas(&doc(Vec::new(), vec![texto("Ação ≥ Ω? “x” ø"), texto("€")])), (0, 0));
    let bloco = Bloco { nome: "B".into(), base: Ponto::novo(0.0, 0.0), entidades: vec![imagem.clone(), texto("łódź")] };
    assert_eq!(feathercad_io::pdf::perdas(&doc(vec![bloco], vec![ins(), ins(), imagem, texto("図面")])), (3, 3));
}

/// Os traços do PDF (`x y m x y l`), em mm, com a origem no canto de baixo da folha.
fn tracos_em_mm(pdf: &[u8]) -> Vec<[f64; 4]> {
    let texto = String::from_utf8_lossy(pdf);
    texto
        .lines()
        .filter_map(|l| {
            let p: Vec<&str> = l.split(' ').collect();
            let [x1, y1, "m", x2, y2, "l"] = p[..] else { return None };
            let mm = |v: &str| v.parse::<f64>().unwrap() * 25.4 / 72.0;
            Some([mm(x1), mm(y1), mm(x2), mm(y2)])
        })
        .collect()
}

/// A régua: o que mede 10 m no Modelo, numa viewport a 1:50, tem 200 mm no papel impresso, no lugar que a moldura manda.
#[test]
fn o_layout_sai_no_papel_e_na_escala_dele_recortado_pela_moldura() {
    let mut d = Documento::default().com_unidade(Some(Unidade::Metro));
    d.adicionar_linha(Ponto::novo(100.0, 50.0), Ponto::novo(110.0, 50.0));
    d.adicionar_linha(Ponto::novo(5000.0, 50.0), Ponto::novo(5001.0, 50.0));
    d.abrir_aba(Some("Layout 1"));
    d.adicionar_linha(Ponto::novo(10.0, 8.0), Ponto::novo(60.0, 8.0));
    let v = &mut d.layouts_mut()[0].viewports[0];
    (v.centro_modelo, v.escala_modelo) = (Ponto::novo(105.0, 50.0), 50.0);
    let nomes = ["Layout 1".to_string(), "Layout 2".to_string()];
    let pdf = descomprimir(&feathercad_io::pdf::exportar_layouts(&d, &nomes[..1], true).unwrap());
    assert!(contem(&pdf, b"/MediaBox [0 0 841.89 595.276]"), "A4 deitado");
    let t = tracos_em_mm(&pdf);
    assert_eq!(t.len(), 2, "o que está fora da moldura não sai: {t:?}");
    let perto = |a: [f64; 4], b: [f64; 4]| a.iter().zip(b).all(|(a, b)| (a - b).abs() < 0.01);
    assert!(perto(t[0], [48.5, 105.0, 248.5, 105.0]), "10 m a 1:50 = 200 mm no meio da folha: {:?}", t[0]);
    assert!(perto(t[1], [10.0, 8.0, 60.0, 8.0]), "o desenhado no papel sai 1:1: {:?}", t[1]);
    assert!(contem(&pdf, b"q 66.614 56.693 708.661 481.89 re W n"), "a moldura recorta");
    // Um por página, na ordem pedida; o Modelo inteiro não ganha nada do papel.
    let pdf = descomprimir(&feathercad_io::pdf::exportar_layouts(&d, &nomes, true).unwrap());
    assert!(contem(&pdf, b"/Count 2"));
    assert!(feathercad_io::pdf::exportar_layouts(&d, &["Nenhum".into()], true).is_err());
    let modelo = exportar_folhas(&d, &Opcoes { papel: Papel::A3, orientacao: Orientacao::Automatica, modo_papel: true }).unwrap();
    assert_eq!(tracos_em_mm(&modelo).len(), 2, "só as duas linhas do Modelo");
}

/// A máscara cobre o que veio antes em qualquer camada e nada do que vem depois; cada pedaço sai na camada dele.
#[test]
fn a_mascara_sai_entre_o_que_cobre_e_o_que_vem_depois_na_camada_dela() {
    use feathercad_core::documento::{Camada, MASCARA};
    let nova = |camada, geometria| NovaEntidade { camada, cor: None, geometria, props: Propriedades::default(), espaco: Default::default() };
    let linha = |y| Geometria::Linha { a: Ponto::novo(0.0, y), b: Ponto::novo(100.0, y) };
    let texto = |s: &str| Geometria::Texto { ponto: Ponto::novo(20.0, 20.0), altura: 5.0, rotacao: 0.0, conteudo: s.into(), h: AlinhaH::Esquerda, v: AlinhaV::Base };
    let Geometria::Polilinha { vertices, .. } = retangulo(10.0, 10.0, 50.0, 50.0) else { unreachable!() };
    let mascara = Geometria::Hachura { contornos: vec![vertices], padrao: Vec::new(), nome: MASCARA.into() };
    let camadas = ["0", "Coberta", "Máscaras"].map(|n| Camada::nova(n, 0xFF_FF_FF)).to_vec();
    let doc = |com: bool| {
        let mut pecas = vec![nova(1, linha(20.0)), nova(1, texto("ANTES")), nova(2, mascara.clone()), nova(1, texto("DEPOIS")), nova(0, linha(30.0))];
        if !com {
            pecas.remove(2);
        }
        Documento::de_partes_com_blocos(camadas.clone(), 0, Vec::new(), pecas)
    };
    let pdf = exportar_folhas(&doc(true), &Opcoes::default()).unwrap();
    let onde = |trecho: &str| pdf.windows(trecho.len()).position(|w| w == trecho.as_bytes()).unwrap_or_else(|| panic!("falta {trecho}"));
    let ordem = [onde("/OC /L1 BDC"), onde("(ANTES)"), onde("/OC /L2 BDC"), onde("1 1 1 rg"), onde("/OC /L0 BDC"), onde("(DEPOIS)")];
    assert!(ordem.windows(2).all(|w| w[0] < w[1]), "{ordem:?}");
    assert!(!contem(&exportar_folhas(&doc(false), &Opcoes::default()).unwrap(), b"/L2 BDC"));
    // A miniatura também: o traço coberto, a máscara opaca na cor do fundo, o de cima.
    let svg = feathercad_io::pdf::miniatura_svg(&doc(true), 100.0, 100.0).unwrap();
    assert_eq!(svg.matches("stroke=").count(), 2);
    assert!(svg.find("stroke=").unwrap() < svg.rfind("fill=\"#1F252C\"").unwrap() && svg.rfind("fill=\"#1F252C\"").unwrap() < svg.rfind("stroke=").unwrap());
}

#[test]
fn preenchimento_claro_so_vira_preto_se_e_simbolo_ou_branco_puro() {
    // A folha de 100 × 50 vira um A3: cada unidade sai com 4,2 mm no papel.
    let retangulo = |lado: f64, alto: f64, cor: u32| {
        let mut doc = com_folhas(1);
        doc.definir_camada_atual(0).unwrap();
        let v = |x, y| Vertice { p: Ponto::novo(30.0 + x, 20.0 + y), bulge: 0.0 };
        let contorno = vec![v(0.0, 0.0), v(lado, 0.0), v(lado, alto), v(0.0, alto)];
        let id = doc.adicionar_geometria(Geometria::Hachura { contornos: vec![contorno], padrao: Vec::new(), nome: "SOLID".into() });
        doc.aplicar_mudancas(vec![Mudanca::Alterar { id, camada: None, cor: Some(Some(cor)), props: None }]);
        exportar_folhas(&doc, &Opcoes::default()).unwrap()
    };
    let quadrado = |lado: f64, cor: u32| retangulo(lado, lado, cor);
    assert!(contem(&retangulo(4.8, 0.2, 0xF0F0F0), b"0 0 0 rg"), "a tira fina fica igual aos pedaços curtos dela");
    assert!(contem(&quadrado(4.8, 0xF0F0F0), b"0.941 0.941 0.941 rg") && contem(&quadrado(4.8, 0xFFFF00), b"1 1 0 rg"), "20 mm: a cor fica");
    assert!(contem(&quadrado(0.48, 0xF0F0F0), b"0 0 0 rg") && contem(&quadrado(4.8, 0xFFFFFF), b"0 0 0 rg"), "símbolo de 2 mm e cor 7");
}

#[test]
fn a_ponta_da_seta_sai_na_cor_da_linha_e_o_fundo_de_peca_clareia() {
    // A folha de 100 × 50 vira um A3: cada unidade sai com 4,2 mm no papel.
    let v = |x, y, bulge| Vertice { p: Ponto::novo(x, y), bulge };
    let cheia = |contorno: Vec<Vertice>| {
        let mut doc = com_folhas(1);
        doc.definir_camada_atual(0).unwrap();
        let id = doc.adicionar_geometria(Geometria::Hachura { contornos: vec![contorno], padrao: Vec::new(), nome: "SOLID".into() });
        doc.aplicar_mudancas(vec![Mudanca::Alterar { id, camada: None, cor: Some(Some(0x0000FF)), props: None }]);
        exportar_folhas(&doc, &Opcoes::default()).unwrap()
    };
    let triangulo = |l: f64| vec![v(30.0, 20.0, 0.0), v(30.0 + l, 20.0, 0.0), v(30.0, 20.0 + l / 3.0, 0.0)];
    let bolinha = |r: f64| vec![v(30.0 - r, 20.0, 1.0), v(30.0 + r, 20.0, 1.0)];
    let quadrado = vec![v(30.0, 20.0, 0.0), v(30.6, 20.0, 0.0), v(30.6, 20.6, 0.0), v(30.0, 20.6, 0.0)];
    let azul_vivo = |pdf: &[u8]| contem(pdf, b"0 0 1 rg");
    assert!(azul_vivo(&cheia(triangulo(0.6))), "a ponta da seta");
    assert!(azul_vivo(&cheia(vec![v(30.0, 20.0, 0.0), v(32.0, 20.35, 0.0), v(32.0, 19.65, 0.0)])), "a seta de cota de 8 mm");
    assert!(azul_vivo(&cheia(bolinha(0.3))), "a bolinha");
    for fundo in [triangulo(10.0), bolinha(5.0), quadrado] {
        assert!(!azul_vivo(&cheia(fundo.clone())), "fundo de peça: {fundo:?}");
    }
}

/// A imagem sai no PDF no lugar dela, por baixo dos traços de todas as camadas, com a transparência; sem o arquivo, conta como perda.
#[test]
fn imagem_sai_no_pdf_por_baixo_do_desenho() {
    use feathercad_core::documento::{Camada, NovaEntidade};
    let nova = |camada, geometria| NovaEntidade { camada, cor: None, geometria, props: Default::default(), espaco: Default::default() };
    let figura = image::DynamicImage::ImageRgba8(image::RgbaImage::from_pixel(2, 1, image::Rgba([9, 8, 7, 6])));
    let arquivo = feathercad_io::figura::embutir(&figura, None).unwrap();
    let imagem = |arquivo: &str| Geometria::Imagem { origem: Ponto::novo(10.0, 10.0), u: Ponto::novo(20.0, 0.0), v: Ponto::novo(0.0, 10.0), arquivo: arquivo.into() };
    let linha = Geometria::Linha { a: Ponto::novo(0.0, 0.0), b: Ponto::novo(100.0, 50.0) };
    let camadas = || vec![Camada::nova("0", 0xFF_FF_FF), Camada::nova("fotos", 0xFF_FF_FF)];
    let d = Documento::de_partes(camadas(), 0, vec![nova(0, linha), nova(1, imagem(&arquivo))]);
    assert_eq!(feathercad_io::pdf::perdas(&d), (0, 0));
    let op = Opcoes { papel: Papel { largura_mm: 100.0, altura_mm: 50.0 }, orientacao: Orientacao::Horizontal, modo_papel: true };
    let pdf = feathercad_io::pdf::exportar(&d, &[(Ponto::novo(0.0, 0.0), Ponto::novo(100.0, 50.0))], &op).unwrap();
    let texto = String::from_utf8_lossy(&descomprimir(&pdf)).into_owned();
    let desenho = texto.lines().find(|l| l.contains(" Do Q")).unwrap();
    let m: Vec<f64> = desenho.split(' ').skip(1).take(6).map(|n| n.parse::<f64>().unwrap() * 25.4 / 72.0).collect();
    for (a, b) in m.iter().zip([20.0, 0.0, 0.0, 10.0, 10.0, 10.0]) {
        assert!((a - b).abs() < 0.02, "{desenho}");
    }
    assert!(texto.find(" Do Q") < texto.find(" l\n"), "a imagem fica por baixo");
    let cru = String::from_utf8_lossy(&pdf);
    assert!(cru.contains("/Width 2 /Height 1") && cru.contains("/SMask"));
    let sumida = Documento::de_partes(camadas(), 0, vec![nova(1, imagem("/nao/existe.png"))]);
    assert_eq!(feathercad_io::pdf::perdas(&sumida).0, 1);
    assert!(feathercad_io::pdf::exportar(&sumida, &[(Ponto::novo(0.0, 0.0), Ponto::novo(100.0, 50.0))], &op).is_ok());
}

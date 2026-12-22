//! Explodir: o desenho na tela é o mesmo antes e depois, e as peças são objetos soltos com a camada certa.

use feathercad_core::documento::{AlinhaH, AlinhaV, Bloco, Camada, Documento, Espaco, Geometria, LinhaDePadrao, NovaEntidade};
use feathercad_core::geom::{distancia_ao_segmento, Ponto, Vertice};
use feathercad_core::quadro::montar_fino;
use feathercad_core::sessao::Sessao;
use feathercad_core::vista::Vista;

fn p(x: f64, y: f64) -> Ponto {
    Ponto::novo(x, y)
}

fn v(x: f64, y: f64, bulge: f64) -> Vertice {
    Vertice { p: p(x, y), bulge }
}

fn nova(camada: usize, geometria: Geometria) -> NovaEntidade {
    NovaEntidade { camada, cor: None, geometria, props: Default::default(), espaco: Espaco::Modelo }
}

fn insercao(bloco: usize, ponto: Ponto, escala_x: f64, escala_y: f64, rotacao: f64) -> Geometria {
    Geometria::Insercao { bloco, ponto, escala_x, escala_y, rotacao }
}

/// Os riscos do quadro, em pixels (com a vista fina, sem simplificar).
fn riscos(d: &Documento) -> Vec<(Ponto, Ponto)> {
    let q = montar_fino(d, &Vista { centro: p(0.0, 0.0), escala: 40.0, largura: 4000.0, altura: 4000.0, rotacao_x: 0.0, rotacao_z: 0.0 }, false, 0.01);
    let n = u32::from_le_bytes(q[12..16].try_into().unwrap()) as usize;
    let f = |i: usize| f64::from(f32::from_le_bytes(q[i..i + 4].try_into().unwrap()));
    (0..n).map(|i| 16 + i * 24).map(|i| (p(f(i), f(i + 4)), p(f(i + 8), f(i + 12)))).collect()
}

fn mesmo_desenho(antes: &[(Ponto, Ponto)], depois: &[(Ponto, Ponto)]) {
    assert!(!antes.is_empty());
    for (de, para) in [(antes, depois), (depois, antes)] {
        for q in de.iter().flat_map(|(a, b)| [*a, *b, p((a.x + b.x) / 2.0, (a.y + b.y) / 2.0)]) {
            let d = para.iter().map(|(a, b)| distancia_ao_segmento(q, *a, *b)).fold(f64::MAX, f64::min);
            assert!(d < 0.3, "{q:?} ficou a {d} px");
        }
    }
}

fn explodir_tudo(d: &mut Documento) -> Sessao {
    let mut s = Sessao::default();
    s.executar(d, "explodir");
    for canto in [p(-1e4, -1e4), p(1e4, 1e4)] {
        s.clique_com(d, canto, 0.1, false);
    }
    s.digitar(d, "");
    s
}

/// Bloco 0 = curvas; bloco 1 = tudo, com o bloco 0 girado dentro.
fn desenho(escala_x: f64, escala_y: f64) -> Documento {
    let curvas = vec![
        nova(0, Geometria::Circulo { centro: p(1.0, 0.0), raio: 1.0 }),
        nova(0, Geometria::Arco { centro: p(0.0, 0.0), raio: 3.0, inicio: 20.0, fim: 140.0 }),
        nova(0, Geometria::Polilinha { vertices: vec![v(0.0, 0.0, 0.5), v(2.0, 1.0, 0.0), v(3.0, 0.0, -0.8)], fechada: true }),
    ];
    let padrao = vec![LinhaDePadrao { angulo: 30.0, base: p(0.1, 0.2), dx: 0.15, dy: 0.4, tracos: vec![0.5, -0.2] }];
    let tudo = vec![
        nova(1, Geometria::Linha { a: p(0.0, 0.0), b: p(4.0, 2.0) }),
        nova(0, Geometria::Hachura { contornos: vec![vec![v(5.0, 0.0, 0.3), v(8.0, 0.0, 0.0), v(8.0, 3.0, 0.0), v(5.0, 3.0, 0.0)]], padrao, nome: "X".into() }),
        nova(0, insercao(0, p(-4.0, 2.0), 1.0, 1.5, 35.0)),
        nova(0, insercao(0, p(4.0, -5.0), -1.0, 1.0, 90.0)),
    ];
    let blocos = vec![Bloco { nome: "CURVAS".into(), base: p(0.5, 0.5), entidades: curvas }, Bloco { nome: "TUDO".into(), base: p(1.0, 1.0), entidades: tudo }];
    let camadas = vec![Camada::nova("0", 0xFF_FF_FF), Camada::nova("PAREDE", 0xFF_00_00), Camada::nova("MOVEL", 0x00_FF_00)];
    Documento::de_partes_com_blocos(camadas, 0, blocos, vec![nova(2, insercao(1, p(3.0, -2.0), escala_x, escala_y, 25.0))])
}

#[test]
fn bloco_explodido_fica_igual_na_tela_com_escala_espelho_e_bloco_dentro() {
    for (ex, ey) in [(1.0, 1.0), (1.5, -1.5), (-1.2, 1.2), (2.5, 1.0), (-0.7, 1.9)] {
        let mut d = desenho(ex, ey);
        let antes = riscos(&d);
        explodir_tudo(&mut d);
        mesmo_desenho(&antes, &riscos(&d));
        let dentro = d.entidades().iter().filter(|e| matches!(e.geometria, Geometria::Insercao { .. })).count();
        if ex.abs() == ey.abs() {
            assert_eq!((d.entidades().len(), dentro), (4, 2), "um nível por vez");
        } else {
            assert_eq!(dentro, 1, "só o que fica inclinado desce mais um nível");
        }
        for _ in 0..2 {
            explodir_tudo(&mut d);
        }
        mesmo_desenho(&antes, &riscos(&d));
        for _ in 0..3 {
            assert!(d.desfazer());
        }
        assert_eq!(d.entidades().len(), 1);
        assert!(!d.pode_desfazer(), "um Ctrl+Z por explodir");
    }
}

#[test]
fn a_peca_guarda_a_camada_do_bloco_e_a_da_cota_fica_na_da_cota() {
    let mut d = desenho(1.0, 1.0);
    explodir_tudo(&mut d);
    assert_eq!(d.entidades().iter().map(|e| (e.camada, e.cor)).collect::<Vec<_>>(), [(1, None), (0, None), (0, None), (0, None)]);

    let mut d = Documento::de_partes(vec![Camada::nova("0", 0), Camada::nova("COTAS", 0xFF)], 1, Vec::new());
    let mut s = Sessao::default();
    s.executar(&mut d, "cota");
    for q in [p(0.0, 0.0), p(10.0, 0.0), p(5.0, 4.0)] {
        s.clique(&mut d, q);
    }
    assert_eq!(d.entidades().len(), 1);
    explodir_tudo(&mut d);
    assert!(d.entidades().len() >= 6 && d.entidades().iter().all(|e| e.camada == 1));
    assert!(d.entidades().iter().any(|e| matches!(&e.geometria, Geometria::Texto { conteudo, .. } if conteudo.starts_with("10"))));
}

#[test]
fn polilinha_e_hachura_viram_linhas_e_arcos_e_o_resto_fica_com_aviso() {
    let texto = Geometria::Texto { ponto: p(0.0, 9.0), altura: 1.0, rotacao: 0.0, conteudo: "a".into(), h: AlinhaH::Esquerda, v: AlinhaV::Base };
    let solida = Geometria::Hachura { contornos: vec![vec![v(20.0, 0.0, 0.0), v(21.0, 0.0, 0.0), v(21.0, 1.0, 0.0)]], padrao: Vec::new(), nome: "SOLID".into() };
    let mut d = Documento::de_partes(Vec::new(), 0, vec![
        nova(0, Geometria::Polilinha { vertices: vec![v(0.0, 0.0, 0.0), v(4.0, 0.0, 1.0), v(4.0, 2.0, 0.0), v(4.0, 2.0, 0.0)], fechada: true }),
        nova(0, texto.clone()),
        nova(0, solida.clone()),
    ]);
    let antes = riscos(&d);
    let s = explodir_tudo(&mut d);
    mesmo_desenho(&antes, &riscos(&d));
    let g: Vec<_> = d.entidades().iter().map(|e| e.geometria.clone()).collect();
    assert_eq!(g[..2], [texto, solida]);
    assert_eq!(g[2], Geometria::Linha { a: p(0.0, 0.0), b: p(4.0, 0.0) });
    assert!(matches!(g[3], Geometria::Arco { centro, raio, .. } if centro.distancia(p(4.0, 1.0)) < 1e-9 && (raio - 1.0).abs() < 1e-9));
    assert_eq!(g.len(), 5, "o trecho nulo não vira nada");
    let fim: Vec<String> = s.historico().iter().rev().take(2).map(|e| format!("{e:?}")).collect();
    assert!(fim[0].contains("explodir.fora") && fim[0].contains("\"2\"") && fim[1].contains("explodir.feito"), "{fim:?}");
}

#[test]
fn camada_bloqueada_nao_explode_e_a_cota_z_da_insercao_vai_junto() {
    let mut d = desenho(1.0, 1.0);
    d.definir_propriedade_de_camadas(&[2], feathercad_core::camadas::Propriedade::Bloqueada(true)).unwrap();
    explodir_tudo(&mut d);
    assert_eq!(d.entidades().len(), 1);

    let bloco = Bloco { nome: "B".into(), base: p(0.0, 0.0), entidades: vec![nova(0, Geometria::Linha { a: p(0.0, 0.0), b: p(1.0, 0.0) })] };
    let mut d = Documento::de_partes_com_blocos(Vec::new(), 0, vec![bloco], vec![nova(0, insercao(0, Ponto::novo3d(5.0, 0.0, 7.0), 1.0, 1.0, 0.0))]);
    explodir_tudo(&mut d);
    assert_eq!(d.entidades()[0].geometria, Geometria::Linha { a: Ponto::novo3d(5.0, 0.0, 7.0), b: Ponto::novo3d(6.0, 0.0, 7.0) });
}
